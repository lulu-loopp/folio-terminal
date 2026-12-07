//! ConPTY ownership and the bounded PTY-to-Term transport from DESIGN.md §1.3.

#![cfg_attr(test, allow(clippy::disallowed_methods))]
// Every `stderr` line goes to the writer that owns where `stderr` points, never written by the
// thread that said it (T-TRACE-SINK-OFF-THE-CALLING-THREAD): `bt-app`'s `diagnostics::stderr_line`, or
// the road `fn main` installs in a crate below it. `stdout` is the same file in a Log run, so no
// product line goes there either. Tests: `clippy.toml`'s `allow-print-in-tests`.
#![deny(clippy::print_stderr)]
#![deny(clippy::print_stdout)]

use std::{
    collections::VecDeque,
    ffi::{OsStr, OsString},
    fs::File,
    io::{Read, Write},
    num::{NonZeroU16, NonZeroUsize},
    path::{Path, PathBuf},
    sync::{
        Arc, Condvar, Mutex, MutexGuard, OnceLock,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    thread::JoinHandle,
    time::{Duration, Instant},
};

use portable_pty::{
    Child, CommandBuilder, ExitStatus, MasterPty, PtySize as BackendSize, native_pty_system,
};
use thiserror::Error;

type EnvironmentPairs = Vec<(OsString, OsString)>;

// The build script's ConPTY sidecar unpacking, compiled here only so its tests run: `build.rs`
// reaches the same file by `#[path]`, and nothing of it ships in this library.
#[cfg(test)]
mod conpty_sidecar;
mod shell;
pub use shell::{
    ResolvedShell, ShellChoice, ShellEnvironment, SystemShellEnvironment, resolve_default_shell,
    resolve_powershell_seven,
};

#[cfg(windows)]
pub use portable_pty::win::{CONPTY_SIDECAR_VERSION, ConPtySource};

/// **A real shell for a test** (T-TEST-SHELL-HYGIENE): the one door every test
/// in the workspace starts a shell through, without the user's startup files
/// and without their history. Tests only — this crate's own, and those of a
/// crate that turns on the `test-shell` feature on its dev-dependency on this
/// one. A build of the shipped program never has it.
#[cfg(any(test, feature = "test-shell"))]
#[doc(hidden)]
pub mod test_shell;

#[cfg(not(windows))]
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ConPtySource {
    NotWindows,
}

#[cfg(not(windows))]
impl std::fmt::Display for ConPtySource {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("not-windows")
    }
}

/// **Name the folder this program's own files are in — where the packaged ConPTY pair is looked
/// for** (G-SWEEP-048, T-EXE-SYMLINK-SIDECARS): once, before the first pseudoconsole, from the
/// program's resolved image (`bt_platform::running_image`, which this crate cannot ask: the
/// shipped `bt-pty` has no edge to `bt-platform`). A process that names none runs on the inbox
/// ConPTY and says so (`conpty_fallback_reason`). `false` when a folder was already named.
#[cfg(windows)]
pub fn use_sidecars_in(folder: Result<PathBuf, String>) -> bool {
    portable_pty::win::use_sidecars_in(folder)
}

/// There is no ConPTY, and so no sidecar, off Windows.
#[cfg(not(windows))]
pub fn use_sidecars_in(_folder: Result<PathBuf, String>) -> bool {
    true
}

/// A test process's sidecar folder, named before its first pseudoconsole: the test executable's
/// own folder, where the build puts the pair (`test_shell::name_the_sidecars`).
#[cfg(any(test, feature = "test-shell"))]
fn sidecars_named() {
    test_shell::name_the_sidecars();
}

/// Resolve the same process-wide ConPTY implementation used by subsequent PTY creation.
#[cfg(windows)]
pub fn conpty_source() -> ConPtySource {
    #[cfg(any(test, feature = "test-shell"))]
    sidecars_named();
    portable_pty::win::conpty_source()
}

#[cfg(not(windows))]
pub fn conpty_source() -> ConPtySource {
    ConPtySource::NotWindows
}

/// Number of UTF-16 code units in the command line the Windows PTY launcher
/// gives `CreateProcessW`, excluding its terminating NUL.
///
/// Kept here beside the launcher rather than copied by a caller: the quoting
/// rule is part of [`CommandBuilder::cmdline`], and a length gate using any
/// other renderer would disagree precisely on spaces, quotes, and trailing
/// backslashes where the Windows limit matters.
#[cfg(windows)]
#[must_use]
pub fn windows_command_line_len(program: &Path, arguments: &[OsString]) -> Option<usize> {
    let mut command = CommandBuilder::new(program);
    command.args(arguments);
    let (_, line) = command.cmdline().ok()?;
    line.len().checked_sub(1)
}

/// There is no `CreateProcessW` command-line ceiling off Windows.
#[cfg(not(windows))]
#[must_use]
pub fn windows_command_line_len(_program: &Path, _arguments: &[OsString]) -> Option<usize> {
    Some(0)
}

/// **Which pseudoconsole a session runs on, in the terms a key encoder needs** (T-KEYBOARD-RECORDS).
///
/// Folio writes win32-input-mode key records only to the ConPTY it ships, whose translation of
/// them is the one pinned (`tests/keyboard_protocol_through_conpty.rs`). The operating system's
/// ConPTY, which a process falls back to on its own when the packaged pair is missing or fails to
/// load, translates many of them differently for a program that reads bytes, and on that path the
/// promise "a program that never asked receives exactly the bytes it received before" holds only
/// without records (coordinator's ruling, 2026-09-29).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ConPtyKind {
    /// The packaged `conpty.dll` + `OpenConsole.exe` beside the executable.
    Shipped,
    /// The operating system's implementation (`kernel32`).
    Inbox,
    /// No ConPTY: another platform, or a pane with no pseudoconsole behind it.
    NotConPty,
}

impl ConPtyKind {
    /// The kind a selected implementation is.
    #[cfg(windows)]
    #[must_use]
    pub fn of(source: &ConPtySource) -> Self {
        match source {
            ConPtySource::Sidecar { .. } => Self::Shipped,
            ConPtySource::System => Self::Inbox,
        }
    }

    /// The kind a selected implementation is.
    #[cfg(not(windows))]
    #[must_use]
    pub fn of(source: &ConPtySource) -> Self {
        let ConPtySource::NotWindows = source;
        Self::NotConPty
    }
}

/// Why this process runs on the operating system's ConPTY, or `None` when it runs on the packaged
/// pair or on no ConPTY at all.
#[cfg(windows)]
#[must_use]
pub fn conpty_fallback_reason() -> Option<String> {
    #[cfg(any(test, feature = "test-shell"))]
    sidecars_named();
    portable_pty::win::conpty_fallback_reason()
}

/// Why this process runs on the operating system's ConPTY: never, off Windows.
#[cfg(not(windows))]
#[must_use]
pub fn conpty_fallback_reason() -> Option<String> {
    None
}

/// DESIGN.md §1.3: each session has exactly one MiB of buffered PTY output.
pub const PTY_RING_BYTES: NonZeroUsize = NonZeroUsize::new(1024 * 1024).unwrap();
/// How much input may pile up behind a child that has stopped reading it — the input side's half
/// of the same capacity contract (DESIGN.md §1.3). One MiB, the output ring's figure, because the
/// question it answers is the same one: how far may this window run ahead of a child before the
/// honest answer is "it is not listening". See [`InputRing`] for what the ceiling does and does
/// not bound — a single write is never refused for its size alone.
pub const PTY_INPUT_RING_BYTES: NonZeroUsize = NonZeroUsize::new(1024 * 1024).unwrap();
/// Matches the serialized Term actor quantum from DESIGN.md §1.3.
///
/// **It is a per-turn ceiling and not a read size** (T-DRAIN-BURST). It says how
/// much of one pane's output a single turn of the window's loop may carry; the
/// turn reaches it a [`TERM_READ_SLICE`] at a time, so that it can look at the
/// clock in between and stop early.
pub const TERM_READ_QUANTUM: NonZeroUsize = NonZeroUsize::new(256 * 1024).unwrap();
/// **The most output one pane is asked for in a single read** (T-DRAIN-BURST).
///
/// [`TERM_READ_QUANTUM`] bounds a turn in bytes and cannot bound it in time,
/// because what a quarter megabyte of VT costs depends entirely on what is in
/// it: a machine's own diagnostics log recorded window-thread holds of 4386,
/// 3112, 2791 and 1862 ms charged to the drain, with the page-fault column near
/// zero beside them — a quantum of ordinary build-log output being parsed,
/// frozen into the transcript and scanned, all of it between one look at the
/// message queue and the next.
///
/// So the quantum is taken in slices and the clock is consulted between them
/// (`DRAIN_TURN_BUDGET` in `bt-app`). This number is therefore **not** a
/// throughput knob — the budget decides how many slices a turn takes — it is
/// the granularity of the overshoot: a turn can run past its deadline by at
/// most the cost of one slice. Eight KiB is a thirty-second of the quantum, so
/// even at the ~0.5 MB/s the worst of those holds implies it is about one
/// 60 Hz frame, and at any healthy parse rate it is a fraction of one.
pub const TERM_READ_SLICE: NonZeroUsize = NonZeroUsize::new(8 * 1024).unwrap();
/// VT input translated by ConPTY to the shell integration's Ctrl+Alt+Shift+F12 resize-anchor chord.
/// On PSReadLine 2.4.x the handler repairs the cached input anchor and render geometry without
/// repainting; older/unproven versions consume the chord as a no-op.
pub const PSREADLINE_INVOKE_PROMPT_INPUT: &[u8] = b"\x1b[24;8~";
/// **Ctrl+V, as the one byte ConPTY turns into that key** — the multi-line paste road for a
/// PowerShell prompt (0.4.4 ticket 03).
///
/// Written *instead of* the pasted text: PSReadLine's default Ctrl+V binding is `Paste`, which
/// reads the Windows clipboard itself and inserts the block into its multi-line edit buffer
/// without accepting it, so nothing runs until the reader presses Enter once. Measured on a
/// clean Windows 11 (2026-09-23 spike) with PowerShell 5.1 + PSReadLine 2.0.0 and 2.4.6 and pwsh
/// 7.6.6 + 2.4.5, on Folio's ConPTY and on the inbox one. `cmd.exe` types it as `^V`, and a
/// PSReadLine outside ConPTY may bind it to nothing, so the caller sends it only to a PowerShell
/// prompt the shell opened in order, on Windows.
pub const PSREADLINE_PASTE_INPUT: &[u8] = b"\x16";

/// Windows PowerShell — the shell that is part of the operating system.
///
/// The floor under every resolution and every fallback in this crate, and named once so that the
/// three places that have to agree on it (the fallback command, the "do not retry what already
/// failed" guard, and the record a fallback leaves behind) cannot drift onto three spellings.
/// A bare name rather than a path, deliberately: it is on `PATH` on every Windows there is, and a
/// composed `%SystemRoot%\System32\WindowsPowerShell\v1.0\powershell.exe` would be this crate
/// guessing at a layout the loader already knows.
pub const WINDOWS_POWERSHELL: &str = "powershell.exe";

/// The shell a recoverable spawn failure retries against, whatever platform this is.
///
/// Every property the paragraph above claims for Windows PowerShell holds of `/bin/sh` off
/// Windows and for the same reason: it is part of the operating system, it is always there, and
/// it is therefore the one answer that has nothing further to fall back to. The three places that
/// have to agree — the fallback command, the "do not retry what already failed" guard, and the
/// record a fallback leaves behind — read this name rather than spelling one of their own.
#[cfg(windows)]
pub const LAST_RESORT_SHELL: &str = WINDOWS_POWERSHELL;
#[cfg(unix)]
pub const LAST_RESORT_SHELL: &str = shell::BOURNE_SHELL;

/// [`LAST_RESORT_SHELL`]'s own arguments: `-NoLogo` for Windows PowerShell, none for `/bin/sh`
/// (a flag `sh` would read as a file to open).
///
/// A caller of [`PtySession::spawn_shell_in`] or [`PtySession::spawn_refreshed`] states the
/// retry's complete argument list itself, because what a caller adds to a PowerShell it starts
/// (the app's process-scoped integration load) is owed to the retry as much as to the program
/// that would not start; a caller with nothing to add passes these.
#[cfg(windows)]
pub const LAST_RESORT_ARGUMENTS: &[&str] = &["-NoLogo"];
#[cfg(unix)]
pub const LAST_RESORT_ARGUMENTS: &[&str] = &[];

/// [`LAST_RESORT_ARGUMENTS`] as an argument list: the retry's arguments for a caller with nothing
/// to add.
#[must_use]
pub fn last_resort_arguments() -> Vec<OsString> {
    LAST_RESORT_ARGUMENTS.iter().map(OsString::from).collect()
}
const READER_CHUNK_BYTES: usize = 16 * 1024;
const PTY_DUMP_ENV: &str = "BT_PTY_DUMP";
/// Explicit opt-in only, including release builds. This records your keystrokes, including
/// anything typed at a password prompt; for a diagnosis you run yourself, never to be shared unread.
const PTY_INPUT_DUMP_ENV: &str = "BT_PTY_INPUT_DUMP";

/// **Which of a pane's two streams are recorded, and where** — the request a spawn is handed, never
/// a variable this crate reads (T-DIAGNOSTIC-DOORS-AT-THE-ENTRY).
///
/// `BT_PTY_DUMP` and `BT_PTY_INPUT_DUMP` are read once, by the program's entry, and the answer
/// travels down to [`PtySession::spawn`] on the [`PtyCommand`] as one of these. A library that read
/// them at the moment of use honoured them in every binary that reached a real pane — a test binary
/// as readily as the product — so a shell that had the switch set for a diagnosis recorded every
/// test's pane into the diagnosis's file. [`PtyRecording::none`] is what every caller that was not
/// asked for a recording passes; a test that wants one names a file of its own.
///
/// The paths are taken as given: the entry has already said which values mean "off" (set but empty
/// is off), and a path here is a recording asked for. The output path is the run's first
/// recording's and later ones take `<path>.2`, `<path>.3`; the input path is recorded to
/// `<path>.in`, `<path>.in.2`, … beside it.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct PtyRecording {
    output: Option<PathBuf>,
    input: Option<PathBuf>,
}

impl PtyRecording {
    /// Record nothing — the answer for every pane nobody asked to record.
    #[must_use]
    pub const fn none() -> Self {
        Self {
            output: None,
            input: None,
        }
    }

    /// Record the received bytes to `output` and the queued input to `input`, either of them
    /// `None` for a stream that is not recorded. **Recording input records keystrokes, including
    /// anything typed at a password prompt.**
    #[must_use]
    pub const fn new(output: Option<PathBuf>, input: Option<PathBuf>) -> Self {
        Self { output, input }
    }

    /// Whether this asks for no recording at all.
    #[must_use]
    pub const fn is_none(&self) -> bool {
        self.output.is_none() && self.input.is_none()
    }
}

/// The name this terminal announces itself under, in `TERM_PROGRAM`.
///
/// **Public because it is half of a handshake, not a private label.** The value
/// crosses into every child process and is read back by the shell integration
/// script, which turns `FORCE_HYPERLINK` on only for sessions it recognises as
/// ours; `scripts/shell-integration/folio.ps1` therefore carries this exact
/// string as a literal, and the two are held equal by
/// `shell_integration::tests::the_integration_script_knows_the_name_this_terminal_announces`.
/// Renaming one alone leaves every PowerShell pane quietly without hyperlinks —
/// a failure whose only symptom is links that used to work and now print as
/// text, which is why the equality is a gate rather than a convention.
///
/// Third-party tools read it too (it is the de-facto terminal identity variable
/// iTerm2 established), so it is the product's name and not an internal id.
pub const TERM_PROGRAM: &str = "Folio";
const TERM_PROGRAM_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Diagnostic-only byte sink for **one** pane stream. Receive recordings are byte-for-byte
/// suitable for `BT_PROBE_INPUT`; their `.chunks` files preserve reader boundaries and timing.
/// Input recordings use the same files, clock and publisher, with labelled write boundaries.
///
/// **One recorder per pane, and therefore one file per pane.** `BT_PTY_DUMP` names a file, and
/// every [`PtySession::spawn`] used to open *that* file with a truncating create — so the moment a
/// run's second pane started, the first pane's recording was cut back to nothing underneath a
/// reader that went on writing past the hole, and the manifest beside it became two runs' lines
/// interleaved with no way to tell which was which. The named path now belongs to the run's
/// **first** recording, so every probe that replays `$BT_PTY_DUMP` keeps reading what it always
/// read, and each further recording takes a name beside it — `<path>.2`, `<path>.3` — announced on
/// stderr as it opens. See [`pty_dump_session_path`].
///
/// **A recording that caught nothing must not look like a recording that never ran.** The byte file
/// is replay input and stays byte-exact, so it has nowhere to say anything and an empty one is
/// genuinely zero bytes; the manifest is where the recording says whose it is ([`PtyDump::create_at`]'s
/// `# SESSION` line: which recording of which process, and when it began) and where it says the
/// stream ended with nothing in hand (`# END`). Both are `#` comments, which every existing
/// manifest parser already skips.
struct PtyDump {
    path: PathBuf,
    bytes: File,
    chunks: File,
    started: Instant,
    ordinal: u64,
    sequence: u64,
    total_bytes: u64,
    /// False once the stream has ended, which is how the publisher thread learns to stop.
    live: Arc<AtomicBool>,
}

/// How stale the size Windows publishes for a **live** recording is allowed to get.
///
/// Writes to a [`File`] are unbuffered, so a killed process loses nothing: the bytes are in the
/// file the instant `write_all` returns, and anything that *opens* the file sees them. What does
/// not happen is the directory entry being brought up to date — `dir`, `Get-ChildItem`,
/// `FileInfo.Length` and Explorer all read that cached entry, and while the writing handle is open
/// and unflushed it goes on saying **0 bytes** about a file that already holds a whole session.
/// That is the whole of the "`BT_PTY_DUMP` sometimes records an empty file" report: the file was
/// never empty, its published size was, and the "sometimes" is whether anyone happened to close a
/// handle to it before you looked.
///
/// Measured on this host, 2026-08-23, one writer per row appending every 500ms while a sampler
/// read only the directory entry once a second:
///
/// ```text
/// write only ........ 0   0   0   0   0    → 150 the moment the writer exits
/// + FlushFileBuffers  30  60  90  120 150
/// + close & reopen .. 15  45  75  105 135
/// ```
///
/// So a flush publishes and nothing else does. It is deliberately **not** done per chunk: chunks
/// arrive every 16 KiB, and a disk round trip inside the loop whose own *timing* this file records
/// would be measuring the recorder. It is done by [`spawn_dump_publisher`] on this fixed interval
/// instead, which costs five flushes a second whether the child is silent or shouting — the case a
/// per-chunk cadence gets wrong is precisely the quiet pane, whose last chunk arrives during the
/// startup burst and whose size would then never be published at all.
const PTY_DUMP_PUBLISH_INTERVAL: Duration = Duration::from_millis(200);

/// How many recordings this process has opened, which is what gives each one its own name.
static PTY_DUMP_RECORDINGS: AtomicU64 = AtomicU64::new(0);

impl PtyDump {
    /// This pane's recordings, as its spawn's [`PtyRecording`] asks for them; a recording that
    /// cannot be opened is said on standard error and left out (G-SWEEP-048).
    fn for_request(recording: &PtyRecording) -> (Option<Self>, Option<Self>) {
        Self::from_paths(
            recording.output.clone(),
            recording.input.clone(),
            || (Instant::now(), unix_millis()),
            &mut |line| crate::say(str::to_owned(line)),
        )
    }

    /// **A debugging switch that names a file this process cannot write records nothing and
    /// stops nothing** (G-SWEEP-048): its one line goes to `report`, and the pane starts as it
    /// would with the switch off. In 0.4.7 a folder that was not there failed the pane's spawn,
    /// and the first pane's took the whole start with it.
    fn from_paths(
        output: Option<PathBuf>,
        input: Option<PathBuf>,
        clock: impl FnOnce() -> (Instant, u128),
        report: &mut dyn FnMut(&str),
    ) -> (Option<Self>, Option<Self>) {
        if output.is_none() && input.is_none() {
            return (None, None);
        }
        let ordinal = PTY_DUMP_RECORDINGS.fetch_add(1, Ordering::Relaxed);
        let (started, started_unix_ms) = clock();
        let mut open = |variable: &str, base: PathBuf| {
            let path = pty_dump_session_path(&base, ordinal);
            Self::create_at(&path, ordinal, started, started_unix_ms)
                .map_err(|error| {
                    report(&format!(
                        "{variable}: {} cannot be written ({error}); this pane is not recorded",
                        path.display()
                    ));
                })
                .ok()
        };
        let output = output.and_then(|base| open(PTY_DUMP_ENV, base));
        // A separate suffix also prevents an input path equal to the output path from truncating it.
        let input = input.and_then(|base| {
            let mut path = base.into_os_string();
            path.push(".in");
            open(PTY_INPUT_DUMP_ENV, PathBuf::from(path))
        });
        (output, input)
    }

    /// Open this run's next recording under `base` — the named path for the first, a name beside
    /// it for every pane after that.
    #[cfg(test)]
    fn open(base: &Path) -> Result<Self, PtyError> {
        let ordinal = PTY_DUMP_RECORDINGS.fetch_add(1, Ordering::Relaxed);
        Self::create(&pty_dump_session_path(base, ordinal), ordinal)
    }

    /// Where this recording's bytes are actually going.
    #[cfg(test)]
    fn path(&self) -> &Path {
        &self.path
    }

    #[cfg(test)]
    fn create(path: &Path, ordinal: u64) -> Result<Self, PtyError> {
        Self::create_at(path, ordinal, Instant::now(), unix_millis())
    }

    fn create_at(
        path: &Path,
        ordinal: u64,
        started: Instant,
        started_unix_ms: u128,
    ) -> Result<Self, PtyError> {
        let bytes = File::create(path)?;
        let mut chunks = File::create(pty_dump_chunks_path(path))?;
        writeln!(chunks, "# BT_PTY_DUMP_CHUNKS_V1 sequence elapsed_us bytes")?;
        // Whose recording this is, said in the file itself: which recording of which process, and
        // when it began on the wall clock the `elapsed_us` column counts from. A dump found on
        // disk long afterwards — or two recorders that were pointed at one path from two
        // processes, which nothing in one process can prevent — can be told apart by this line.
        writeln!(
            chunks,
            "# SESSION ordinal={ordinal} pid={} started_unix_ms={} bytes={}",
            std::process::id(),
            started_unix_ms,
            path.display()
        )?;
        let dump = Self {
            path: path.to_path_buf(),
            bytes,
            chunks,
            started,
            ordinal,
            sequence: 0,
            total_bytes: 0,
            live: Arc::new(AtomicBool::new(true)),
        };
        dump.publish()?;
        spawn_dump_publisher(&dump)?;
        crate::say(format!(
            "BT_PTY_DUMP recording {ordinal} to {}",
            dump.path.display()
        ));
        Ok(dump)
    }

    /// Hand the recording's current size to the operating system, so that the tools which read the
    /// directory entry rather than the file stop reporting zero. See [`PTY_DUMP_PUBLISH_INTERVAL`].
    fn publish(&self) -> std::io::Result<()> {
        self.bytes.sync_data()?;
        self.chunks.sync_data()
    }

    fn write_chunk(&mut self, chunk: &[u8]) -> std::io::Result<()> {
        self.bytes.write_all(chunk)?;
        let elapsed_us = u64::try_from(self.started.elapsed().as_micros()).unwrap_or(u64::MAX);
        writeln!(
            self.chunks,
            "{} {elapsed_us} {}",
            self.sequence,
            chunk.len()
        )?;
        self.sequence = self.sequence.saturating_add(1);
        self.total_bytes = self
            .total_bytes
            .saturating_add(chunk.len().try_into().unwrap_or(u64::MAX));
        Ok(())
    }

    /// One queued input write. The raw sidecar stays byte-exact; the manifest is self-contained.
    fn write_input_at(
        &mut self,
        bytes: &[u8],
        reason: &str,
        elapsed_us: u64,
    ) -> std::io::Result<()> {
        self.bytes.write_all(bytes)?;
        // Assemble a line only when tracing is enabled, avoiding a file syscall per hex digit.
        use std::fmt::Write as _;
        let mut hex = String::with_capacity(bytes.len().saturating_mul(2));
        for byte in bytes {
            write!(hex, "{byte:02x}").expect("writing to a String cannot fail");
        }
        writeln!(
            self.chunks,
            "{} {elapsed_us} {} pane={} reason={reason:?} hex={hex}",
            self.sequence,
            bytes.len(),
            self.ordinal
        )?;
        self.sequence = self.sequence.saturating_add(1);
        self.total_bytes = self.total_bytes.saturating_add(bytes.len() as u64);
        Ok(())
    }

    /// The stream ended. Say so, and say with how much — a recording that caught nothing is a
    /// legal outcome (a pane nobody typed in, a shell that never printed), and this is the line
    /// that separates it from a recording that was killed mid-sentence, which has no `# END` at all.
    fn finish(&mut self) -> std::io::Result<()> {
        let elapsed_us = u64::try_from(self.started.elapsed().as_micros()).unwrap_or(u64::MAX);
        writeln!(
            self.chunks,
            "# END chunks={} bytes={} elapsed_us={elapsed_us}",
            self.sequence, self.total_bytes
        )?;
        self.live.store(false, Ordering::Release);
        self.publish()
    }

    /// Interleave a resize marker with the byte chunks so a replay can apply the new dimensions
    /// at the exact point they took effect. The `#` prefix keeps older manifest parsers working.
    fn write_resize(&mut self, columns: u16, rows: u16) -> std::io::Result<()> {
        let elapsed_us = u64::try_from(self.started.elapsed().as_micros()).unwrap_or(u64::MAX);
        writeln!(self.chunks, "# RESIZE {columns} {rows} {elapsed_us}")
    }
}

impl Drop for PtyDump {
    /// The publisher thread's other way out. [`PtyDump::finish`] is the ordinary one and it runs
    /// when a *stream* ends — but a recording is opened before the pseudoconsole is, so a spawn
    /// that fails between the two (a `BT_SHELL` naming a program that is not there, say) drops a
    /// recording no reader thread ever touched. Without this its publisher would go on flushing a
    /// finished file, and its two duplicated handles would stay open, for the life of the process.
    fn drop(&mut self) {
        self.live.store(false, Ordering::Release);
    }
}

/// Keep a live recording's size honest on disk for as long as it is recording.
///
/// A thread rather than a check inside the write path, and the reason is the pane that goes quiet:
/// a cadence spent on chunk arrivals cannot publish anything after the *last* chunk, so a shell
/// that prints its prompt in the first fifty milliseconds and then waits for a human would sit at
/// a published size of zero for as long as the window is open — which is the exact report this
/// whole ticket came from. It holds duplicates of the two handles rather than the recording's lock,
/// so a flush never stands between the reader and the bytes it is recording, and it lets go the
/// moment [`PtyDump::finish`] says the stream is over.
fn spawn_dump_publisher(dump: &PtyDump) -> std::io::Result<()> {
    let bytes = dump.bytes.try_clone()?;
    let chunks = dump.chunks.try_clone()?;
    let live = Arc::clone(&dump.live);
    std::thread::spawn(move || {
        while live.load(Ordering::Acquire) {
            std::thread::sleep(PTY_DUMP_PUBLISH_INTERVAL);
            if bytes.sync_data().is_err() || chunks.sync_data().is_err() {
                // The write path is the one that reports a broken sink, and it will: this thread
                // only republishes what that path already wrote.
                return;
            }
        }
    });
    Ok(())
}

/// Milliseconds since the Unix epoch, for the one line of a manifest that has to be comparable
/// with clocks outside this process. Everything else in a manifest is measured from
/// [`PtyDump::started`], which is monotonic and therefore cannot be compared with anything.
fn unix_millis() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|since| since.as_millis())
        .unwrap_or_default()
}

/// Which file this process's `ordinal`-th recording writes to.
///
/// The first one is the named path itself: `BT_PTY_DUMP=<file>` means that file, every probe and
/// every replay in this repository reads exactly it, and a scheme that decorated even the first
/// name would break all of them to fix a collision they never hit. The panes after it take the
/// name with an ordinal on the end — `<file>.2`, `<file>.3` — which reads the way the `.chunks`
/// sidecar already reads and sorts next to it in a directory listing.
///
/// The count is per **process**, which is the whole of what one process can promise. Two `folio`
/// runs pointed at one path still land on one file; nothing inside either can see the other, and
/// the honest answer to that is the `# SESSION` line's `pid=`, which makes the collision visible
/// instead of silent.
fn pty_dump_session_path(base: &Path, ordinal: u64) -> PathBuf {
    if ordinal == 0 {
        return base.to_path_buf();
    }
    let mut name = base.as_os_str().to_os_string();
    name.push(format!(".{}", ordinal.saturating_add(1)));
    PathBuf::from(name)
}

fn pty_dump_chunks_path(path: &Path) -> PathBuf {
    let mut chunks = path.as_os_str().to_os_string();
    chunks.push(".chunks");
    PathBuf::from(chunks)
}

/// How long a pane's shutdown waits for a child it has already killed.
///
/// A `TerminateProcess` a healthy process answers in microseconds; what this
/// bounds is the one that is inside a driver call the kernel will not interrupt.
/// Two seconds is long enough that no ordinary shutdown ever reaches the end of
/// it and short enough that a window closing does not look wedged, and reaching
/// the end costs nothing: the child is in a job object whose closing kills it
/// and everything it started.
const CHILD_EXIT_BUDGET: Duration = Duration::from_secs(2);

/// How often the wait above asks.
const CHILD_EXIT_POLL: Duration = Duration::from_millis(2);

/// How long a pane's shutdown waits for its reader thread (T-QUIT-HAS-A-DEADLINE).
///
/// The reader is blocked inside a `read` on the pseudoconsole's output pipe, and what ends that
/// read is the host closing its end of it — which is what closing the ring and then dropping the
/// master does, in that order, a few statements above the join. So this budget is not how long
/// the ordinary case takes; it is what the *un*ordinary one costs, where the host has not let go
/// and the read does not return. Two seconds, for [`CHILD_EXIT_BUDGET`]'s reasons: no healthy
/// close comes near it, and a window closing a pane may not be made to wait on a host.
const READER_EXIT_BUDGET: Duration = Duration::from_secs(2);

/// How often the join above asks.
const READER_EXIT_POLL: Duration = Duration::from_millis(2);

/// What a bounded join found.
///
/// **A reader's panic is not one of the answers** (T-JOINED-PANIC-VALUES). The reader's body is
/// not contained — the shipped `bt-pty` has no edge to `bt-platform`'s `contained_panic`, and the
/// reader pushes into the ring the window thread reads — so under the resident panic hook its
/// panic ends the process from inside the hook, before this join could see it. Where no fatal
/// hook is installed (a test) the join carries the panic on rather than naming a value for it.
#[derive(Debug, Eq, PartialEq)]
enum ReaderExit {
    /// It ended.
    Ended,
    /// It had not ended when the budget ran out, and has been let go.
    StillReading,
}

/// **Join `reader`, and stop waiting after `budget`.**
///
/// The bounded shape of a join (T-QUIT-HAS-A-DEADLINE), written as a function of a handle rather
/// than of a session so the bound itself can be tested with an ordinary thread and no PTY. The
/// handle is consumed either way: past the budget it is dropped, which detaches the thread, and
/// that is the only honest thing to do with one parked inside a read nothing in this process can
/// cancel. What it is holding — a cloned pipe handle and a closed ring — is a handful of bytes
/// that go when the pipe finally does.
fn join_within(budget: Duration, reader: JoinHandle<()>) -> ReaderExit {
    let deadline = Instant::now() + budget;
    loop {
        if reader.is_finished() {
            reader
                .join()
                .expect("the PTY reader panicked, which no fatal panic hook ended here");
            return ReaderExit::Ended;
        }
        if Instant::now() >= deadline {
            return ReaderExit::StillReading;
        }
        std::thread::sleep(READER_EXIT_POLL);
    }
}

/// **What a whole pane teardown is expected to cost** (T-PANE-CLOSE-OFF-THREAD).
///
/// Its two bounded waits, one after the other: [`CHILD_EXIT_BUDGET`] for a child that will not
/// answer a `TerminateProcess`, then [`READER_EXIT_BUDGET`] for a reader that will not come out
/// of its read. Nothing here bounds the `ClosePseudoConsole` between them — that call returns
/// when the host has let go of its clients, which is the node process the reader was talking to
/// winding down — so this is what a teardown is *expected* to fit in rather than a promise that
/// it does. Exceeding it is one line in the log and nothing else: the thread it is spent on is
/// not one anybody is waiting for.
const RETIREMENT_BUDGET: Duration = Duration::from_secs(4);

/// Every pane teardown this process has started and not finished.
///
/// Process-wide because the question is: a quit asks "is any pane still being taken apart" about
/// the process, not about a window — the windows are already hidden by the time it asks, and a
/// pane closed in one of them a moment before the quit is exactly the teardown it must not walk
/// out in front of.
static RETIREMENTS: OnceLock<Retirements> = OnceLock::new();

fn retirements() -> &'static Retirements {
    RETIREMENTS.get_or_init(|| Retirements {
        outstanding: Mutex::new(0),
        finished: Condvar::new(),
    })
}

/// The count, and the way to wait on it reaching zero.
struct Retirements {
    outstanding: Mutex<usize>,
    finished: Condvar,
}

impl Retirements {
    fn begin(&self) {
        if let Ok(mut outstanding) = self.outstanding.lock() {
            *outstanding += 1;
        }
    }

    fn end(&self) {
        if let Ok(mut outstanding) = self.outstanding.lock() {
            *outstanding = outstanding.saturating_sub(1);
        }
        self.finished.notify_all();
    }

    fn outstanding(&self) -> usize {
        self.outstanding
            .lock()
            .map_or(0, |outstanding| *outstanding)
    }

    fn wait_within(&self, budget: Duration) -> usize {
        let Ok(mut outstanding) = self.outstanding.lock() else {
            return 0;
        };
        let deadline = Instant::now() + budget;
        while *outstanding > 0 {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return *outstanding;
            }
            let Ok((held, _)) = self.finished.wait_timeout(outstanding, left) else {
                return 0;
            };
            outstanding = held;
        }
        0
    }
}

/// **Take one pane apart on a thread of its own, and come straight back**
/// (T-PANE-CLOSE-OFF-THREAD).
///
/// Closing a pane or a tab is a click, and a click may not be answered with a teardown: the
/// steps are `kill`, a bounded reap, `ClosePseudoConsole` — which does not return until the
/// host's clients have gone, and a Claude Code pane's node process takes its time about that —
/// the ring's close, the master's drop and the reader's join. Every one of those used to run on
/// the window thread, between the press and the next frame. Measured on the reader's machine
/// 2026-09-17: closing a tab holding one idle Claude Code pane held the window for **ten
/// seconds**, of which the trace's only hold that turn was `mouse_input 2005 ms` — the reader
/// join sitting on its whole bound. The bound was the fix for "for ever"; it was never the fix
/// for "at all".
///
/// So the session is handed over whole and this returns in the time of one `spawn`. The seat is
/// already out of its window's map by then — that is the caller's half of this, and it is what
/// makes the hand-over safe: nothing on the window thread can reach a session that is being
/// taken apart, because nothing on the window thread still has it.
///
/// **This is the door a shell is taken apart through** (T-DROP-DOORS, D-81): *a shell is taken
/// apart only through `retire_within`, never by a drop on the window thread.* Every road that
/// ends a pane in `bt-app` takes the session out of its leaf and hands it here; the session's
/// `Drop` waits for nothing.
pub fn retire_session(session: PtySession) {
    #[cfg(any(test, feature = "test-shell"))]
    let _ = RETIRED_ON_THIS_THREAD.try_with(|retired| retired.set(retired.get() + 1));
    retire_within(RETIREMENT_BUDGET, move || {
        let mut session = session;
        if let Err(error) = session.take_apart() {
            crate::say(format!(
                "a closing pane's child did not go quietly: {error}"
            ));
        }
    });
}

#[cfg(any(test, feature = "test-shell"))]
thread_local! {
    /// The sessions this thread handed to [`retire_session`].
    static RETIRED_ON_THIS_THREAD: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// **How many sessions this thread has handed to [`retire_session`]** — another crate's test's
/// witness that a road which ends a pane's shell takes it through the door rather than dropping it
/// (0.4.11 plan row 19: a hand-back's ended agent), where a stand-in session
/// ([`PtySession::fake_exited`]) holds nothing whose drop would say a skipped door.
#[cfg(any(test, feature = "test-shell"))]
#[doc(hidden)]
#[must_use]
pub fn sessions_retired_on_this_thread() -> u64 {
    RETIRED_ON_THIS_THREAD
        .try_with(std::cell::Cell::get)
        .unwrap_or(0)
}

/// The hand-over itself, as a function of what to run rather than of a session, so that "the
/// window thread does not wait for this" can be tested with an ordinary closure and no PTY.
///
/// A thread that will not start is the one case this cannot honour, and nothing waits for the
/// teardown then either: `spawn` drops the closure it could not take, which drops the session
/// inside it, and [`PtySession`]'s `Drop` does only the part of a teardown that needs no wait —
/// the child killed, the rings closed, the threads let go, the pseudoconsole left to the end of
/// the process — and says so once. A child nobody can see is not left running; a close that
/// would wait on a host is not made on the caller's thread.
fn retire_within(budget: Duration, teardown: impl FnOnce() + Send + 'static) {
    let outstanding = retirements();
    outstanding.begin();
    // Typed where it is bound, so the call graph reads `spawn` as the standard library's and its
    // closure as the worker's (plan row 52: the request-door guard's table of standard spawns).
    let builder: std::thread::Builder =
        std::thread::Builder::new().name("pty-retirement".to_string());
    let handed = builder.spawn(move || {
        let started = Instant::now();
        teardown();
        let spent = started.elapsed();
        if spent > budget {
            crate::say(format!(
                "a pane took {} ms to close, on a thread of its own rather than the window's",
                spent.as_millis()
            ));
        }
        retirements().end();
    });
    if handed.is_err() {
        outstanding.end();
    }
}

/// How many panes are still being taken apart.
#[must_use]
pub fn sessions_retiring() -> usize {
    retirements().outstanding()
}

/// **Wait for every outstanding teardown, and stop waiting after `budget`.** Answers how many
/// were still going.
///
/// The quit's half of the hand-over: the window thread never waits for a pane it closed, but the
/// *process* may not walk out while a child it killed is still being reaped — a shell left alive
/// behind a window that has gone is the outcome the teardown exists to prevent. Bounded for the
/// same reason every other wait on this path is, and what is still going past the bound is left
/// to the job objects that close with the process.
#[must_use]
pub fn wait_for_retirements(budget: Duration) -> usize {
    retirements().wait_within(budget)
}

/// **Ask `reaped` until it answers, and stop asking after `budget`.**
///
/// The bounded shape of a wait on a child (review row R2-6), written as a
/// function of a closure rather than of a `Child` so that the bound itself can
/// be tested without a process: `None` is "it had not ended when the budget ran
/// out", which is a fact the caller acts on rather than an error.
fn reap_within(
    budget: Duration,
    mut reaped: impl FnMut() -> Option<ExitStatus>,
) -> Option<ExitStatus> {
    let deadline = Instant::now() + budget;
    loop {
        if let Some(status) = reaped() {
            return Some(status);
        }
        if Instant::now() >= deadline {
            return None;
        }
        std::thread::sleep(CHILD_EXIT_POLL);
    }
}

fn read_pty_output(
    reader: &mut dyn Read,
    output: &OutputRing,
    wake: &OutputWake,
    dump: Option<Arc<Mutex<PtyDump>>>,
) {
    if let Some(dump) = dump {
        read_pty_output_with_dump(reader, output, wake, dump);
    } else {
        read_pty_output_without_dump(reader, output, wake);
    }
}

/// Keep the normal reader loop free of dump branches, clocks, allocations, and file operations.
fn read_pty_output_without_dump(reader: &mut dyn Read, output: &OutputRing, wake: &OutputWake) {
    let mut buffer = [0_u8; READER_CHUNK_BYTES];
    let mut capped = CappedReads::new(spawned_transport(), buffer.len());
    loop {
        let count = match reader.read(&mut buffer) {
            Ok(0) | Err(_) => break,
            Ok(count) => count,
        };
        let capped = capped.observe(count);
        if output.push_read(buffer[..count].to_vec(), capped).is_err() {
            drain_to_the_end(reader);
            break;
        }
        wake();
    }
}

/// Read what is left on the pipe and **throw it away**, until the pipe ends.
///
/// Called the moment there is nowhere to put the bytes — the ring has been
/// closed, which happens once, at shutdown — and it is not politeness (review
/// row R2-6). A reader that simply stopped would leave the console host's flush
/// with nobody to read it, and `ClosePseudoConsole` does not return until that
/// flush has been consumed: the thread closing the pane would wait on a host
/// waiting on a pipe waiting on this thread. So the pipe goes on being drained,
/// into nothing, until the host closes its end — which is what the pseudoconsole
/// being closed does — and then this returns.
fn drain_to_the_end(reader: &mut dyn Read) {
    let mut buffer = [0_u8; READER_CHUNK_BYTES];
    while let Ok(count) = reader.read(&mut buffer) {
        if count == 0 {
            break;
        }
    }
}

fn read_pty_output_with_dump(
    reader: &mut dyn Read,
    output: &OutputRing,
    wake: &OutputWake,
    dump: Arc<Mutex<PtyDump>>,
) {
    let mut buffer = [0_u8; READER_CHUNK_BYTES];
    let mut capped_reads = CappedReads::new(spawned_transport(), buffer.len());
    loop {
        let count = match reader.read(&mut buffer) {
            Ok(0) | Err(_) => break,
            Ok(count) => count,
        };
        let capped = capped_reads.observe(count);
        let write_result = dump
            .lock()
            .map_err(|_| std::io::Error::other("dump mutex poisoned"))
            .and_then(|mut dump| dump.write_chunk(&buffer[..count]));
        if let Err(error) = write_result {
            crate::say(format!("BT_PTY_DUMP disabled after write failure: {error}"));
            if output.push_read(buffer[..count].to_vec(), capped).is_ok() {
                wake();
                read_pty_output_without_dump(reader, output, wake);
            }
            return;
        }
        if output.push_read(buffer[..count].to_vec(), capped).is_err() {
            drain_to_the_end(reader);
            break;
        }
        wake();
    }
    let closed = dump
        .lock()
        .map_err(|_| std::io::Error::other("dump mutex poisoned"))
        .and_then(|mut dump| dump.finish());
    if let Err(error) = closed {
        crate::say(format!("BT_PTY_DUMP could not close its manifest: {error}"));
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PtySize {
    pub columns: NonZeroU16,
    pub rows: NonZeroU16,
    pub pixel_width: u16,
    pub pixel_height: u16,
}

impl PtySize {
    pub fn cells(columns: NonZeroU16, rows: NonZeroU16) -> Self {
        Self {
            columns,
            rows,
            pixel_width: 0,
            pixel_height: 0,
        }
    }

    fn backend(self) -> BackendSize {
        BackendSize {
            rows: self.rows.get(),
            cols: self.columns.get(),
            pixel_width: self.pixel_width,
            pixel_height: self.pixel_height,
        }
    }

    fn from_backend(size: BackendSize) -> Result<Self, PtyError> {
        Ok(Self {
            columns: NonZeroU16::new(size.cols).ok_or(PtyError::ZeroBackendDimension)?,
            rows: NonZeroU16::new(size.rows).ok_or(PtyError::ZeroBackendDimension)?,
            pixel_width: size.pixel_width,
            pixel_height: size.pixel_height,
        })
    }
}

/// **The variables a pane's child is told by the reservation it was born under** (C1;
/// `docs/plans/design/session-identity-2026-12-03.md` §2.3): each name with the value the child
/// must see, or `None` for a name it must not see at all. Laid over the composed environment last,
/// whatever the account, a launch, this terminal or a profile set — so a profile or an inherited
/// environment naming one of them can never hand a child another child's credentials. Names
/// compare as the platform compares them (case-insensitively on Windows).
pub type PaneVariables = Vec<(OsString, Option<OsString>)>;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PtyCommand {
    pub program: OsString,
    pub arguments: Vec<OsString>,
    pub working_directory: Option<PathBuf>,
    pub environment: Vec<(OsString, OsString)>,
    profile_environment: Vec<(OsString, OsString)>,
    /// The reservation's own variables ([`PaneVariables`]), applied after every other layer.
    pane_variables: PaneVariables,
    environment_refresh: Option<EnvironmentRefresh>,
    declare_color_support: bool,
    /// A command line the program parses for itself, written into the launcher's
    /// command line verbatim — see [`PtyCommand::interpreter_line`]. `None` for
    /// every program that reads argv, which is all of them but a command
    /// interpreter.
    interpreter_line: Option<OsString>,
    /// Which of this child's streams are recorded ([`PtyRecording`]); none unless the caller asks.
    recording: PtyRecording,
}

impl PtyCommand {
    pub fn new(program: impl Into<OsString>) -> Self {
        Self {
            program: program.into(),
            arguments: Vec::new(),
            working_directory: None,
            environment: Vec::new(),
            profile_environment: Vec::new(),
            pane_variables: Vec::new(),
            environment_refresh: None,
            declare_color_support: false,
            interpreter_line: None,
            recording: PtyRecording::none(),
        }
    }

    /// Record this child's streams as `recording` asks — the one way a pane is recorded. A command
    /// nobody calls this on records nothing, whatever the process's environment says.
    #[must_use]
    pub fn recorded(mut self, recording: PtyRecording) -> Self {
        self.recording = recording;
        self
    }

    pub fn arg(mut self, argument: impl Into<OsString>) -> Self {
        self.arguments.push(argument.into());
        self
    }

    /// Hand this program a command line it parses for **itself**, after the
    /// arguments already given.
    ///
    /// The one caller is [`through_the_interpreter`], which quotes a batch
    /// file's line by `cmd.exe`'s rules; the launcher writes it through as it
    /// stands rather than quoting it a second time by argv's, which `cmd` does
    /// not read. See that function for the rule and for what goes wrong without
    /// it (review row R2-8).
    pub fn interpreter_line(mut self, line: impl Into<OsString>) -> Self {
        self.interpreter_line = Some(line.into());
        self
    }

    pub fn working_directory(mut self, directory: PathBuf) -> Self {
        self.working_directory = Some(directory);
        self
    }

    pub fn env(mut self, key: impl Into<OsString>, value: impl Into<OsString>) -> Self {
        upsert_environment(&mut self.environment, key.into(), value.into());
        self
    }

    fn profile_env(mut self, key: impl Into<OsString>, value: impl Into<OsString>) -> Self {
        upsert_environment(&mut self.profile_environment, key.into(), value.into());
        self
    }

    /// Lay this terminal's declarations (`folio_environment`) and then the
    /// profile's final layer (`profile_environment`) onto the command — the one
    /// step the spawn and [`terminal_declarations`] both take.
    fn layered(
        self,
        folio_environment: &[(OsString, OsString)],
        profile_environment: &[(OsString, OsString)],
    ) -> Self {
        let command = folio_environment
            .iter()
            .fold(self, |command, (key, value)| command.env(key, value));
        profile_environment
            .iter()
            .fold(command, |command, (key, value)| {
                command.profile_env(key, value)
            })
    }

    /// Tell the child `variables` ([`PaneVariables`]) over every other layer, in place of any the
    /// command was told before.
    #[must_use]
    pub fn told_by_its_reservation(mut self, variables: &[(OsString, Option<OsString>)]) -> Self {
        self.pane_variables = variables.to_vec();
        self
    }

    /// **The environment the child is started with, all layers composed**: the account's (with a
    /// launch's overrides) under a refresh, or what the spawn leaves of this process's otherwise,
    /// then this terminal's declarations, the profile's layer, and the reservation's variables last.
    /// `removed` names what must be taken off an inherited environment.
    fn composed_environment(&self) -> (EnvironmentPairs, Vec<OsString>) {
        let (folio_environment, profile_environment) = self.resolved_environment_layers();
        let mut environment = match &self.environment_refresh {
            Some(refresh) => spawn_environment(
                &refresh.fresh,
                &refresh.launch_overrides,
                &folio_environment,
                &profile_environment,
            ),
            None => {
                let mut environment = folio_environment;
                for (key, value) in profile_environment {
                    upsert_environment(&mut environment, key, value);
                }
                environment
            }
        };
        let mut removed = Vec::new();
        for (name, value) in &self.pane_variables {
            match value {
                Some(value) => upsert_environment(&mut environment, name.clone(), value.clone()),
                None => {
                    environment.retain(|(held, _)| !environment_key_eq(held, name));
                    removed.push(name.clone());
                }
            }
        }
        (environment, removed)
    }

    fn refresh_environment(mut self, refresh: EnvironmentRefresh) -> Self {
        self.environment_refresh = Some(refresh);
        self
    }

    /// Windows PowerShell as this terminal starts it: interactive, color-capable, `-NoLogo`.
    ///
    /// The one command in this crate that still names an argument, because it is the one command
    /// that names a *specific shell*.
    pub fn powershell() -> Self {
        Self::interactive_shell(WINDOWS_POWERSHELL).arg("-NoLogo")
    }

    /// The shell every recoverable spawn failure retries against, started with `arguments`.
    ///
    /// The program is [`LAST_RESORT_SHELL`] on every path, named once; the arguments are the
    /// caller's whole list — [`LAST_RESORT_ARGUMENTS`] when it has nothing to add, which keeps
    /// `-NoLogo` (a flag `sh` reads as a file to open) on the side of the `cfg` that has a
    /// PowerShell to give it to. This is the only door the fallback path goes through.
    pub fn last_resort_shell(arguments: &[OsString]) -> Self {
        arguments.iter().fold(
            Self::interactive_shell(LAST_RESORT_SHELL),
            |command, argument| command.arg(argument),
        )
    }

    /// An interactive, color-capable shell command for `program` — the `COLORTERM`/`TERM`
    /// declaration policy, and **no arguments**.
    ///
    /// `-NoLogo` used to be welded in here as "the one argument", which was true only while every
    /// shell this terminal could start was a PowerShell. It is a PowerShell flag: `cmd.exe` reads
    /// it as the name of a batch file and `bash` as a file to open, so a terminal that can start
    /// either cannot pass it to both. Arguments are now the caller's — for the app, a profile's
    /// own `args` list — and what this constructor still owns is the thing that is genuinely
    /// common to every interactive shell: that it is one, and that it may emit colour.
    pub fn interactive_shell(program: impl Into<OsString>) -> Self {
        let mut command = Self::new(program);
        command.declare_color_support = true;
        command
    }

    fn command_has_no_color(&self) -> bool {
        self.environment
            .iter()
            .chain(&self.profile_environment)
            .any(|(key, _)| environment_key_eq(key, OsStr::new("NO_COLOR")))
    }

    /// Every child receives terminal identity declarations. Color-capable interactive shells also
    /// receive `COLORTERM`/`TERM`. All declarations are merged with the caller's environment, and
    /// explicit values win. A caller that explicitly sets `NO_COLOR` opts out of the color
    /// declarations. An *inherited* `NO_COLOR` does not suppress them — it is stripped instead,
    /// see `strips_inherited_no_color`.
    fn resolved_environment_layers(&self) -> (EnvironmentPairs, EnvironmentPairs) {
        let command_has_no_color = self.command_has_no_color();
        let mut environment = Vec::with_capacity(self.environment.len() + 4);
        if !self
            .environment
            .iter()
            .chain(&self.profile_environment)
            .any(|(key, _)| environment_key_eq(key, OsStr::new("TERM_PROGRAM")))
        {
            environment.push(("TERM_PROGRAM".into(), TERM_PROGRAM.into()));
        }
        if !self
            .environment
            .iter()
            .chain(&self.profile_environment)
            .any(|(key, _)| environment_key_eq(key, OsStr::new("TERM_PROGRAM_VERSION")))
        {
            environment.push(("TERM_PROGRAM_VERSION".into(), TERM_PROGRAM_VERSION.into()));
        }
        if self.declare_color_support && !command_has_no_color {
            if !self
                .environment
                .iter()
                .chain(&self.profile_environment)
                .any(|(key, _)| environment_key_eq(key, OsStr::new("COLORTERM")))
            {
                environment.push(("COLORTERM".into(), "truecolor".into()));
            }
            if !self
                .environment
                .iter()
                .chain(&self.profile_environment)
                .any(|(key, _)| environment_key_eq(key, OsStr::new("TERM")))
            {
                environment.push(("TERM".into(), "xterm-256color".into()));
            }
        }
        environment.extend(self.environment.iter().cloned());
        (environment, self.profile_environment.clone())
    }

    /// A color-capable interactive shell must not inherit a `NO_COLOR` that was aimed at the
    /// terminal process itself: `NO_COLOR` mutes programs that *emit* ANSI color, but the terminal
    /// *renders* it, so an inherited value is launch noise, not the user's intent for this session.
    /// Strip it so the shell sees a color-capable environment. A caller that explicitly sets
    /// `NO_COLOR`, or the user's own shell profile, still opts out (the profile runs inside the
    /// shell, after this strip, and wins).
    fn strips_inherited_no_color(&self) -> bool {
        self.declare_color_support && !self.command_has_no_color()
    }
}

/// **What this terminal itself gives an interactive shell** started with these
/// two layers: its identity declarations (`TERM_PROGRAM`,
/// `TERM_PROGRAM_VERSION`, and `COLORTERM`/`TERM` unless a layer names
/// `NO_COLOR`), then `folio_environment`, in the order the spawn lays them
/// down — each less every name `profile_environment` sets, because the
/// profile's layer is written last and its row is what the child receives.
///
/// The same composition the spawn makes ([`PtyCommand::resolved_environment_layers`]
/// over the same layering), so a page that lists it cannot disagree with it.
#[must_use]
pub fn terminal_declarations(
    folio_environment: &[(OsString, OsString)],
    profile_environment: &[(OsString, OsString)],
) -> Vec<(OsString, OsString)> {
    let (folio, profile) = PtyCommand::interactive_shell(OsString::new())
        .layered(folio_environment, profile_environment)
        .resolved_environment_layers();
    folio
        .into_iter()
        .filter(|(name, _)| {
            !profile
                .iter()
                .any(|(mine, _)| environment_key_eq(mine, name))
        })
        .collect()
}

/// Whether two environment names are one variable to a child on this platform:
/// case-insensitively on Windows, byte for byte elsewhere — the rule the spawn
/// layers its environment by.
#[must_use]
pub fn same_environment_name(left: &OsStr, right: &OsStr) -> bool {
    environment_key_eq(left, right)
}

/// The two process-level inputs captured by the app's spawn worker.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EnvironmentRefresh {
    fresh: Vec<(OsString, OsString)>,
    launch_overrides: Vec<(OsString, OsString)>,
}

impl EnvironmentRefresh {
    #[must_use]
    pub fn new(
        fresh: Vec<(OsString, OsString)>,
        launch_overrides: Vec<(OsString, OsString)>,
    ) -> Self {
        Self {
            fresh,
            launch_overrides,
        }
    }

    /// The environment a pane receives before Folio and profile declarations are layered.
    ///
    /// Environment-derived declarations must read this block rather than the terminal process's
    /// launch environment, otherwise a declaration computed before the refresh can overwrite the
    /// current account value it was meant to extend.
    #[must_use]
    pub fn before_folio(&self) -> Vec<(OsString, OsString)> {
        spawn_environment(&self.fresh, &self.launch_overrides, &[], &[])
    }
}

/// Compose the complete environment for one child while preserving source order.
#[must_use]
pub fn spawn_environment(
    fresh: &[(OsString, OsString)],
    launch_overrides: &[(OsString, OsString)],
    folio_vars: &[(OsString, OsString)],
    profile_env: &[(OsString, OsString)],
) -> Vec<(OsString, OsString)> {
    let mut environment = fresh.to_vec();
    for (key, value) in launch_overrides.iter().chain(folio_vars).chain(profile_env) {
        upsert_environment(&mut environment, key.clone(), value.clone());
    }
    environment
}

fn upsert_environment(environment: &mut Vec<(OsString, OsString)>, key: OsString, value: OsString) {
    if let Some(existing) = environment
        .iter_mut()
        .find(|(existing_key, _)| environment_key_eq(existing_key, &key))
    {
        *existing = (key, value);
    } else {
        environment.push((key, value));
    }
}

fn environment_key_eq(left: &OsStr, right: &OsStr) -> bool {
    #[cfg(windows)]
    {
        left.to_string_lossy()
            .eq_ignore_ascii_case(&right.to_string_lossy())
    }
    #[cfg(not(windows))]
    {
        left == right
    }
}

#[derive(Debug, Error)]
pub enum PtyError {
    #[error("PTY backend error: {0}")]
    Backend(String),
    #[error("PTY I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("PTY output ring was closed")]
    RingClosed,
    /// The child is not reading its standard input and the ceiling is reached. **Not the
    /// window's error**: see [`PtySession::write`].
    #[error(
        "the shell has not read {queued} queued bytes of input (ceiling {capacity}), so {offered} more were refused"
    )]
    InputRefused {
        offered: usize,
        queued: usize,
        capacity: usize,
    },
    #[error("PTY backend reported a zero cell dimension")]
    ZeroBackendDimension,
}

fn backend(error: impl std::fmt::Display) -> PtyError {
    PtyError::Backend(error.to_string())
}

/// `spawn_default`'s fallback is a single retry against [`LAST_RESORT_SHELL`]: once resolution
/// has already landed on the floor — `WindowsPowerShell` because nothing overrode it and no
/// `pwsh` was found, `BourneShell` because `$SHELL` said nothing usable and no system shell was
/// there — a spawn failure has no further shell left to fall back to, so it propagates instead
/// of retrying the identical command.
///
/// The two arms are one rule read on two platforms, and the arm that does not apply does not
/// exist: [`ShellChoice`]'s PowerShell variants are `#[cfg(windows)]` and its Unix variants are
/// not, so a match that forgot one of them would not compile.
fn shell_spawn_failure_should_fall_back(choice: ShellChoice) -> bool {
    #[cfg(windows)]
    {
        choice != ShellChoice::WindowsPowerShell
    }
    #[cfg(unix)]
    {
        choice != ShellChoice::BourneShell
    }
}

/// **What a named shell's birth may start in place of what it was asked for** —
/// [`PtySession::spawn_shell_in`]'s and [`PtySession::spawn_refreshed`]'s choice.
#[derive(Clone, Copy)]
pub enum StandIns<'a> {
    /// The person's birth: a program that will not start falls back once to
    /// [`LAST_RESORT_SHELL`], started with the arguments this answers, and a folder that is gone
    /// to the process's own — each swap recorded for the window to say.
    Allowed(&'a dyn Fn() -> Vec<OsString>),
    /// **A launch approved as it stands** (an agent's pane, opened on the person's Allow): no
    /// stand-in shell and no stand-in folder — a program that will not start, or a folder that is
    /// gone, fails the spawn.
    None,
}

impl<'a> StandIns<'a> {
    /// The retry a failure of `program` may take, and whether its folder is the only one it may
    /// start in. The retry is skipped when the program is the last-resort shell already.
    fn for_program(self, program: &OsStr) -> (Option<&'a dyn Fn() -> Vec<OsString>>, bool) {
        match self {
            Self::Allowed(fallback_args) => (
                (!program_is_the_last_resort_shell(program)).then_some(fallback_args),
                false,
            ),
            Self::None => (None, true),
        }
    }
}

/// Whether `program` already names the shell the fallback would retry with.
///
/// The named-program half of [`shell_spawn_failure_should_fall_back`]'s rule, and the same rule:
/// retrying a spawn that has just failed with the identical program is not a fallback, it is the
/// same failure twice.
///
/// **The comparison is the platform's own and not one rule bent to fit both.** On Windows it is
/// case-insensitive and by file name, because Windows paths are case-insensitive and
/// `powershell.exe` reaches this both as a bare name (what `resolve_default_shell` returns) and
/// as the System32 path a profile would resolve to. Off Windows it is the exact path, because
/// `/bin/sh` is where the last-resort shell is and `/usr/local/bin/sh` is a different program
/// with the same file name — a rule that folded those two together would refuse the retry that
/// is the whole point of having one.
fn program_is_the_last_resort_shell(program: &OsStr) -> bool {
    #[cfg(windows)]
    {
        Path::new(program)
            .file_name()
            .is_some_and(|name| name.eq_ignore_ascii_case(OsStr::new(LAST_RESORT_SHELL)))
    }
    #[cfg(unix)]
    {
        program == OsStr::new(LAST_RESORT_SHELL)
    }
}

/// One `read(2)`, kept whole in the ring with the one thing only the reader knows about it.
struct Chunk {
    bytes: Vec<u8>,
    /// **The transport had more than it could hand over in this call.** See [`CappedReads`].
    capped: bool,
}

/// What one [`OutputRing::try_pop_slice`] handed out.
///
/// The bytes, and whether **every** `read(2)` in them was one the transport capped — the kernel's
/// own way of saying "there was more". A window that has just fed such a slice and found the ring
/// dry is a window one or two milliseconds ahead of the rest of a burst, and that is the only
/// fact this type exists to carry.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct OutputSlice {
    pub bytes: Vec<u8>,
    /// **Every whole read in this slice was capped, and the slice ends on one of them.**
    ///
    /// An `and` and not "the last one", and the difference was a defect: a one-byte echo
    /// followed in the same pop by a capped read reported capped, and the keystroke waited. A
    /// short read anywhere in a batch is the kernel saying that batch had a quiet moment in it,
    /// and evidence of an interactive arrival is never overwritten by what came after it.
    ///
    /// A slice that stopped in the middle of a chunk is not capped either: the rest of that read
    /// is still in the ring and the caller is coming straight back for it.
    pub ends_capped: bool,
}

impl OutputSlice {
    pub fn is_empty(&self) -> bool {
        self.bytes.is_empty()
    }
}

/// **What kind of thing this reader is reading**, which is what decides how much it may conclude
/// from a read's length.
///
/// Not a platform: a platform is where a transport happens to be found, and the rule below is
/// about the transport. This crate opens exactly one of two, and it knows at `spawn` which.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Transport {
    /// **A Unix pty master.** A line discipline stands between the child and this reader and
    /// hands over at most a fixed number of bytes per `read(2)` — 1024 on macOS — however large
    /// the buffer offered to it. That fixed number is a real thing to learn, and it is the only
    /// transport on which learning it means anything.
    PtyMaster,
    /// **A pipe**, which is what a Windows pseudoconsole writes its output into. A pipe has no
    /// per-read limit of its own: a read returns what happens to be in the pipe, so two reads of
    /// the same length say nothing whatever about a limit, and the only sound "there was more"
    /// is a read that filled the buffer *we* supplied.
    Pipe,
}

/// **The smallest running maximum this rule is willing to call a transfer unit.**
///
/// The number is taken from the terminal input queue POSIX requires — `_POSIX_MAX_INPUT` /
/// `MAX_CANON` = 255 (IEEE Std 1003.1, `<limits.h>`) — because a line discipline that must hold
/// that much at once has no reason to hand over less per read. That is a chosen floor, not a
/// guarantee the standard makes about a pty master's reads, and it is stated as such: what it
/// buys is that a running maximum under it is never taken for a cap — a keystroke's echo, a
/// prompt, a status line that happened to repeat its length — and what it costs is that a transport
/// with a smaller cap, should one exist, simply never coalesces.
///
/// The floor is named after what it is rather than set to any particular system's cap: hard-coding
/// macOS's 1024 would be this rule guessing at a platform instead of reading a transport.
const SMALLEST_CREDIBLE_TRANSFER_UNIT: usize = 256;

/// **Which reads the transport capped, learned from the transport itself.**
///
/// A `read(2)` that returned as much as this transport can return in one call is the kernel
/// saying it had more than it could give; the next bytes of that burst are already written and
/// are a millisecond or two away. A read that returned less is the kernel saying that is all
/// there is. Nothing here inspects a byte: this is a property of the transfer, not of the stream.
///
/// **A read that filled our own buffer is capped on every transport**, and needs no corroboration
/// and no inference: the buffer is ours, and a read that filled it provably had no room for more.
///
/// **Everything else is an inference about a line discipline, so it is drawn only on a
/// [`Transport::PtyMaster`]** — the one transport with a per-read limit of its own. That is where
/// the kernel cap exists, which is why it is the only place this is sound. On a
/// [`Transport::Pipe`] a read returns whatever was in the pipe, so repeated lengths are a
/// coincidence and nothing is learned from them; ordinary 6-9 KiB ConPTY reads are published at
/// once, exactly as they were before this rule existed.
///
/// On a pty master the unit is `min(buffer.len(), the largest count seen on this reader)`, under
/// two conditions that keep an echo from being mistaken for a cap:
///
/// * it is at least [`SMALLEST_CREDIBLE_TRANSFER_UNIT`] — read lengths of `[1, 1]` are two
///   keystrokes and not a one-byte transport; and
/// * **a maximum seen once is indistinguishable from a coincidence**, so it has to come back:
///   `capped` first becomes true on the *second* read that returns the largest length so far.
///
/// **A larger read later raises the maximum**, which retrospectively says the earlier corroborated
/// maximum was not the transport's unit after all. That costs nothing: those chunks are long
/// since consumed, and all their flag ever bought was a bounded wait for bytes that were not
/// coming. The new maximum starts uncorroborated in its turn.
///
/// Measured against the owner's macOS recording of 2026-09-17 (350 reads, 123 of them the pty's
/// 1024-byte cap): **123 reads flagged, 122 of them genuine** — every capped read but the first,
/// which had nothing to corroborate it — and exactly one false positive, a 508-byte length that
/// repeated before any 1024-byte read had raised the maximum. 508 is above the credible floor, so
/// it is a legitimate candidate until something larger arrives; what the floor removes is the
/// keystroke-sized repeat, which no recording of a shell is ever short of. One bounded wait, once,
/// in seven minutes.
pub struct CappedReads {
    transport: Transport,
    buffer_len: usize,
    maximum: usize,
    sightings: u32,
}

impl CappedReads {
    pub fn new(transport: Transport, buffer_len: usize) -> Self {
        Self {
            transport,
            buffer_len,
            maximum: 0,
            sightings: 0,
        }
    }

    pub fn observe(&mut self, count: usize) -> bool {
        if count >= self.buffer_len {
            return true;
        }
        if self.transport != Transport::PtyMaster {
            return false;
        }
        if count > self.maximum {
            self.maximum = count;
            self.sightings = 1;
        } else if count == self.maximum {
            self.sightings = self.sightings.saturating_add(1);
        }
        count == self.maximum && count >= SMALLEST_CREDIBLE_TRANSFER_UNIT && self.sightings >= 2
    }
}

/// **The transport this process's pseudoterminals are.**
///
/// A Windows pseudoconsole writes its output into an anonymous pipe; every other platform this
/// builds for hands back a pty master with a line discipline behind it. The `cfg` names which of
/// the two the backend opened — it is not the rule, which is written against the transport in
/// [`CappedReads`].
const fn spawned_transport() -> Transport {
    if cfg!(windows) {
        Transport::Pipe
    } else {
        Transport::PtyMaster
    }
}

#[derive(Default)]
struct RingState {
    chunks: VecDeque<Chunk>,
    bytes: usize,
    maximum_bytes: usize,
    blocked_pushes: u64,
    closed: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RingStats {
    pub capacity: usize,
    pub current_bytes: usize,
    pub maximum_bytes: usize,
    pub blocked_pushes: u64,
    pub closed: bool,
}

/// Byte-counted bounded transport. The ConPTY reader blocks here instead of dropping VT bytes.
pub struct OutputRing {
    capacity: NonZeroUsize,
    state: Mutex<RingState>,
    changed: Condvar,
    /// Bytes the reader has handed over in this ring's whole lifetime.
    received: AtomicU64,
}

impl OutputRing {
    pub fn new(capacity: NonZeroUsize) -> Self {
        Self {
            capacity,
            state: Mutex::new(RingState::default()),
            changed: Condvar::new(),
            received: AtomicU64::new(0),
        }
    }

    fn state(&self) -> MutexGuard<'_, RingState> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// A push with nothing to say about the transport — the shape every test that only cares
    /// about bytes wants. Production always comes through [`Self::push_read`], which is where
    /// the reader's one extra fact is put on the record.
    #[cfg(test)]
    fn push(&self, chunk: Vec<u8>) -> Result<(), PtyError> {
        self.push_read(chunk, false)
    }

    pub fn push_read(&self, chunk: Vec<u8>, capped: bool) -> Result<(), PtyError> {
        if chunk.len() > self.capacity.get() {
            return Err(PtyError::Backend(format!(
                "reader chunk {} exceeds ring capacity {}",
                chunk.len(),
                self.capacity
            )));
        }
        let mut state = self.state();
        let mut counted = false;
        while !state.closed && state.bytes + chunk.len() > self.capacity.get() {
            if !counted {
                state.blocked_pushes += 1;
                counted = true;
            }
            state = self
                .changed
                .wait(state)
                .unwrap_or_else(|poisoned| poisoned.into_inner());
        }
        if state.closed {
            return Err(PtyError::RingClosed);
        }
        state.bytes += chunk.len();
        state.maximum_bytes = state.maximum_bytes.max(state.bytes);
        self.received.fetch_add(
            u64::try_from(chunk.len()).unwrap_or(u64::MAX),
            Ordering::Relaxed,
        );
        state.chunks.push_back(Chunk {
            bytes: chunk,
            capped,
        });
        self.changed.notify_all();
        Ok(())
    }

    pub fn try_pop(&self, quantum: NonZeroUsize) -> Vec<u8> {
        self.try_pop_slice(quantum).bytes
    }

    pub fn try_pop_slice(&self, quantum: NonZeroUsize) -> OutputSlice {
        let mut state = self.state();
        let mut output = Vec::with_capacity(quantum.get().min(state.bytes));
        // **`and`, across every read in the slice**, and it starts true only once a read has
        // actually been taken. A short read anywhere in the batch is a quiet moment inside it,
        // and that evidence must not be overwritten by a capped read that follows: a one-byte
        // echo popped together with a capped read is still an echo, and waits for nothing.
        let mut ends_capped = false;
        let mut took_a_whole_read = false;
        while output.len() < quantum.get() {
            let Some(mut chunk) = state.chunks.pop_front() else {
                break;
            };
            let remaining = quantum.get() - output.len();
            if chunk.bytes.len() <= remaining {
                state.bytes -= chunk.bytes.len();
                ends_capped = chunk.capped && (!took_a_whole_read || ends_capped);
                took_a_whole_read = true;
                output.extend(chunk.bytes);
            } else {
                let tail = chunk.bytes.split_off(remaining);
                state.bytes -= chunk.bytes.len();
                output.extend(chunk.bytes);
                // The read is not over, so its flag is not spent: it travels with the tail, and
                // this slice ends inside a read rather than on one.
                ends_capped = false;
                state.chunks.push_front(Chunk {
                    bytes: tail,
                    capped: chunk.capped,
                });
            }
        }
        self.changed.notify_all();
        OutputSlice {
            bytes: output,
            ends_capped,
        }
    }

    pub fn close(&self) {
        let mut state = self.state();
        state.closed = true;
        self.changed.notify_all();
    }

    pub fn is_closed_and_drained(&self) -> bool {
        let state = self.state();
        state.closed && state.bytes == 0
    }

    pub fn stats(&self) -> RingStats {
        let state = self.state();
        RingStats {
            capacity: self.capacity.get(),
            current_bytes: state.bytes,
            maximum_bytes: state.maximum_bytes,
            blocked_pushes: state.blocked_pushes,
            closed: state.closed,
        }
    }

    /// How many bytes the child has ever written to this PTY.
    #[must_use]
    pub fn received_bytes(&self) -> u64 {
        self.received.load(Ordering::Relaxed)
    }
}

pub type OutputWake = Arc<dyn Fn() + Send + Sync + 'static>;

#[derive(Default)]
struct InputState {
    writes: VecDeque<Vec<u8>>,
    bytes: usize,
    maximum_bytes: usize,
    refused_writes: u64,
    closed: bool,
}

/// What a caller can read back about the input side without holding its lock open.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct InputRingStats {
    pub capacity: usize,
    /// Bytes handed over and not yet written to the pipe.
    pub current_bytes: usize,
    pub maximum_bytes: usize,
    /// How many writes have been refused for want of room. Non-zero means a child stopped
    /// reading its own standard input.
    pub refused_writes: u64,
    pub closed: bool,
}

/// Bytes on their way to a child, bounded, with nobody waiting on a pipe.
///
/// **The mirror image of [`OutputRing`], and it has to be one.** The output side blocks its
/// *reader thread* on a full ring, which is the backpressure DESIGN §1.3 asks for. The input side
/// had no thread at all: `PtySession::write` was a `write_all` + `flush` straight onto the ConPTY
/// input pipe, called from the window thread by every keystroke, mouse report, IME commit,
/// terminal reply and paste. A pipe write blocks when the pipe is full, and the pipe is full when
/// conhost is not draining it — which is exactly the state a flooding pane puts conhost in, since
/// conhost's own input pump and its output writer contend for one console lock and our reader is
/// asleep on a full `OutputRing` waiting for the window thread that is now asleep on this write.
/// That is not a slow write; it is a cycle, and it has no bound at all.
///
/// So the bound lives here and the waiting lives on a thread of its own:
///
/// - **A write is never split and never partly taken.** [`PtyError::InputRefused`] means zero
///   bytes went, so a caller always knows what the child did not hear.
/// - **Room for one, a ceiling for the rest.** A write is taken when the queue is empty whatever
///   its size, or when it fits under [`PTY_INPUT_RING_BYTES`]. One paste is one write and one
///   gesture the reader asked for, so it goes whole however large the clipboard was; what the
///   ceiling bounds is *accumulation* — a program answering its own `CSI 6 n` storm while
///   refusing to read the replies cannot grow this without end.
/// - **Nobody waits here.** [`Self::take`] is the writer thread's blocking end;
///   [`Self::try_push`] is the window thread's and returns in the time of one lock.
struct InputRing {
    capacity: NonZeroUsize,
    state: Mutex<InputState>,
    changed: Condvar,
}

impl InputRing {
    fn new(capacity: NonZeroUsize) -> Self {
        Self {
            capacity,
            state: Mutex::new(InputState::default()),
            changed: Condvar::new(),
        }
    }

    fn state(&self) -> MutexGuard<'_, InputState> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Hand over one write. Returns without waiting for anything but this ring's own lock.
    fn try_push(&self, bytes: &[u8]) -> Result<(), PtyError> {
        let mut state = self.state();
        if state.closed {
            return Err(PtyError::RingClosed);
        }
        if state.bytes > 0 && state.bytes + bytes.len() > self.capacity.get() {
            state.refused_writes += 1;
            return Err(PtyError::InputRefused {
                offered: bytes.len(),
                queued: state.bytes,
                capacity: self.capacity.get(),
            });
        }
        state.bytes += bytes.len();
        state.maximum_bytes = state.maximum_bytes.max(state.bytes);
        state.writes.push_back(bytes.to_vec());
        self.changed.notify_all();
        Ok(())
    }

    /// The writer thread's end: the next write, or `None` once the session is shutting down.
    ///
    /// A close discards whatever is still queued rather than draining it, and that is the honest
    /// reading of the only thing that closes this: [`PtySession::shutdown`], which is about to
    /// kill the child. Input for a process that will not exist is not owed delivery.
    fn take(&self) -> Option<Vec<u8>> {
        let mut state = self.state();
        loop {
            if state.closed {
                return None;
            }
            if let Some(write) = state.writes.pop_front() {
                state.bytes -= write.len();
                self.changed.notify_all();
                return Some(write);
            }
            state = self
                .changed
                .wait(state)
                .unwrap_or_else(|poisoned| poisoned.into_inner());
        }
    }

    fn close(&self) {
        let mut state = self.state();
        state.closed = true;
        self.changed.notify_all();
    }

    fn stats(&self) -> InputRingStats {
        let state = self.state();
        InputRingStats {
            capacity: self.capacity.get(),
            current_bytes: state.bytes,
            maximum_bytes: state.maximum_bytes,
            refused_writes: state.refused_writes,
            closed: state.closed,
        }
    }
}

/// Carry queued writes onto the pipe, and block here rather than on the window's thread.
///
/// A failed write ends the thread. There is nothing else honest to do with it: the pipe is gone,
/// so every byte after it would fail the same way, and the child's death is already on its way to
/// the window through `try_wait` and through the reader thread's end of the output ring.
fn pump_pty_input(writer: &mut dyn Write, input: &InputRing) {
    while let Some(bytes) = input.take() {
        if writer.write_all(&bytes).is_err() || writer.flush().is_err() {
            break;
        }
    }
}

/// One shell process, one ConPTY, and one bounded thread at each end of it.
pub struct PtySession {
    master: Option<Box<dyn MasterPty + Send>>,
    child: Option<Box<dyn Child + Send + Sync>>,
    /// When this pane's shell was born.
    born_at: Instant,
    /// **How the child ended, once it has.**
    ///
    /// A process ending is a fact about this session, not a message handed to whoever asks first.
    /// The child handle is dropped on the first `Some` so a dead process is not held open, and
    /// without this the next asker is told `None` — which reads as *alive*.
    ///
    /// The window has two askers on every turn and they ask for different reasons: one sweep finds
    /// the panes whose shell died so it can close them, and a second finds the tabs with no live
    /// shell left. A tab with a single pane is deliberately never closed by the first — an empty
    /// tab is not a state — so an exit consumed there and denied to the second left the tab open
    /// with a dead shell in it, and the last tab of a window exiting closed nothing at all.
    exited: Option<ExitStatus>,
    output: Arc<OutputRing>,
    input: Arc<InputRing>,
    reader: Option<JoinHandle<()>>,
    writer: Option<JoinHandle<()>>,
    conpty_source: ConPtySource,
    /// Shared with the reader thread so `resize` can interleave `# RESIZE` markers with chunks.
    dump: Option<Arc<Mutex<PtyDump>>>,
    input_dump: Option<Mutex<PtyDump>>,
    /// Set once, only when a spawn had to fall back to [`LAST_RESORT_SHELL`] after the
    /// resolved shell failed to start. `Runtime` turns it into the pane's first line and resident
    /// diagnostic, then discards it.
    shell_fallback: Option<ShellFallback>,
    /// The last-resort command this session may take if its first child dies before it is usable.
    birth_fallback: Option<BirthFallback>,
}

/// The process id of the shell at the root of one pane's pseudoconsole tree. The PTY remains the
/// process owner; this copy is only the typed address of E8's foreground-program observation.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct ShellProcessId(u32);

impl ShellProcessId {
    #[must_use]
    pub const fn get(self) -> u32 {
        self.0
    }

    /// An address for a test whose door is scripted and never reaches a process.
    #[cfg(any(test, feature = "test-shell"))]
    #[must_use]
    pub const fn for_test(pid: u32) -> Self {
        Self(pid)
    }
}

/// What happened, for the window to say it in its own words.
///
/// **A fact, not a sentence**, and the change is the whole of this ticket's third item. The
/// sentence this used to be was assembled here, out of the only two things this crate knows: the
/// path of the program and the operating system's account of why it would not start. Both are the
/// wrong register for the one place it is printed — the top of the user's own screen, where the
/// shell's first line belongs. The path is not what the user picked (they picked *Git Bash*, not
/// `D:\Kit\Tool\Git\bin\bash.exe`), and the OS's account arrives wrapped in the vendored
/// launcher's debugging: the whole `CreateProcessW` call, the command line `Debug`-quoted with the
/// `NUL` terminator `CreateProcessW` requires still on the end of it, and the working directory
/// again.
///
/// So this crate hands the reason up as a diagnostic fact together with what else it knows to be
/// true: this program did not start, that one did. The crate that knows the **profiles** is the
/// one that can name them, and it is the one that writes the user's line.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ShellFallback {
    /// The program that would not start.
    pub requested: OsString,
    /// The program that did — always [`LAST_RESORT_SHELL`], which is part of the operating
    /// system whichever one this is.
    pub started: &'static str,
    /// The operating system's account of why the requested program did not start.
    pub error: String,
}

/// The one last-resort command retained for a shell that starts and then dies at birth.
#[derive(Debug)]
pub struct BirthFallback {
    requested: OsString,
    command: PtyCommand,
    size: PtySize,
    /// **A fallback a test made is started only through the test's door** (plan row 174): set by
    /// [`PtySession::fake_exited`] and by every session `test_shell` starts, so the product road
    /// ([`BirthFallback::spawn_last_resort`]) refuses it instead of starting the account's own
    /// shell from a test — with its startup files and its environment — and
    /// `test_shell::TestShell::spawn_birth_fallback` is the one road that starts it. Test builds
    /// only: `folio.exe` never has the `test-shell` feature.
    #[cfg(any(test, feature = "test-shell"))]
    made_for_a_test: bool,
}

impl BirthFallback {
    /// The program whose early death made this fallback necessary.
    #[must_use]
    pub fn requested(&self) -> &OsStr {
        &self.requested
    }

    /// Start the retained last-resort command on a birth worker. The session carries the same
    /// [`ShellFallback`] record a spawn-time fallback leaves, with `why` as its reason, so the
    /// caller lands it on the road that already turns that record into the pane's first line.
    ///
    /// **The last resort is a new child, told who it is** (C1; `docs/plans/design/
    /// session-identity-2026-12-03.md` §2.4): `pane_environment` is the new reservation's
    /// [`PaneVariables`], laid over every other layer of the kept command — which was kept without
    /// any — so the shell that falls back never inherits the dead child's credentials.
    ///
    /// The name is this workspace's only `spawn_last_resort`: `bt-source`'s test-shell guard
    /// refuses it in test code by its call shape (`.spawn_last_resort(`) as well as by its path,
    /// which a method call never spells (plan row 174). In a test build a fallback a test made is
    /// refused here and starts nothing; a test starts it through
    /// `test_shell::TestShell::spawn_birth_fallback`.
    pub fn spawn_last_resort(
        self,
        columns: NonZeroU16,
        rows: NonZeroU16,
        wake: OutputWake,
        why: String,
        pane_environment: PaneVariables,
    ) -> Result<PtySession, PtyError> {
        self.last_resort_through(
            columns,
            rows,
            wake,
            why,
            pane_environment,
            PtySession::spawn,
        )
    }

    /// [`Self::spawn_last_resort`] with the one `spawn` it makes handed in: the refusal of a
    /// fallback a test made first, and only then [`Self::spawn_through`], so a test can drive the
    /// product's road against a `spawn` that must never be called.
    pub(crate) fn last_resort_through(
        self,
        columns: NonZeroU16,
        rows: NonZeroU16,
        wake: OutputWake,
        why: String,
        pane_environment: PaneVariables,
        spawn: impl FnOnce(PtyCommand, PtySize, OutputWake) -> Result<PtySession, PtyError>,
    ) -> Result<PtySession, PtyError> {
        if let Some(refusal) = self.refused_outside_the_door() {
            return Err(refusal);
        }
        self.spawn_through(columns, rows, wake, why, pane_environment, spawn)
    }

    /// The product road's refusal of a fallback a test made ([`BIRTH_FALLBACK_OUTSIDE_THE_DOOR`]).
    #[cfg(any(test, feature = "test-shell"))]
    fn refused_outside_the_door(&self) -> Option<PtyError> {
        self.made_for_a_test
            .then(|| PtyError::Backend(BIRTH_FALLBACK_OUTSIDE_THE_DOOR.to_owned()))
    }

    /// Never, in a build without the test shell: no test made anything there.
    #[cfg(not(any(test, feature = "test-shell")))]
    fn refused_outside_the_door(&self) -> Option<PtyError> {
        None
    }

    /// The start both roads share, with the one `spawn` it makes handed in: the size the pane asks
    /// for and the [`ShellFallback`] record, kept once for the product's road
    /// ([`Self::last_resort_through`]) and the test door's.
    pub(crate) fn spawn_through(
        mut self,
        columns: NonZeroU16,
        rows: NonZeroU16,
        wake: OutputWake,
        why: String,
        pane_environment: PaneVariables,
        spawn: impl FnOnce(PtyCommand, PtySize, OutputWake) -> Result<PtySession, PtyError>,
    ) -> Result<PtySession, PtyError> {
        self.size.columns = columns;
        self.size.rows = rows;
        let command = self.command.told_by_its_reservation(&pane_environment);
        let mut session = spawn(command, self.size, wake)?;
        session.shell_fallback = Some(ShellFallback {
            requested: self.requested,
            started: LAST_RESORT_SHELL,
            error: why,
        });
        Ok(session)
    }
}

/// What [`BirthFallback::spawn_last_resort`] answers, in a test build, for a fallback a test made.
#[cfg(any(test, feature = "test-shell"))]
pub const BIRTH_FALLBACK_OUTSIDE_THE_DOOR: &str = "a test's birth fallback is started through \
     bt_pty::test_shell::TestShell::spawn_birth_fallback, never the product's spawn_last_resort";

/// The command interpreter, and the arguments it needs, when `program` is a
/// **batch file** — `None` for everything else, which is nearly everything.
///
/// # Why this is here and not in the table that names the program
///
/// `CreateProcess` starts a PE image. A `.cmd` or a `.bat` is not one: it is a
/// script the *interpreter* runs, and Microsoft's own documentation says so in
/// as many words — "to run a batch file, you must start the command
/// interpreter". So a window that resolved a program to `…\claude.cmd` and
/// handed it straight to the launcher would fail every spawn of it with an
/// error about a bad executable format, on a machine where the user runs
/// `claude` from their own shell all day long.
///
/// That makes this a fact about **starting a program on Windows**, which is what
/// this crate is for, rather than a fact about any one profile. Three things
/// already meet it and they meet it in three different ways: an npm-installed
/// tool is a `.cmd` shim and nothing else (the agent profiles, user ruling
/// 2026-08-28), a user profile can be pointed at a `.cmd` through the editor's
/// own file picker, and `crate::shell`'s note one file over records the sibling
/// case — an `AppExecLink` that `CreateFileW` refuses and `CreateProcess`
/// follows. A rule written beside the profile table would have covered the first
/// of the three.
///
/// **`/c` and not `/k`**: the tab's life is the program's, exactly as it is for
/// every other profile. `/k` would leave a `cmd` prompt sitting in the pane
/// after the program exited, which is a second shell nobody asked for.
///
/// `%ComSpec%` first, because that is the interpreter this machine says it has,
/// and a plain `cmd.exe` after it — resolved by `CreateProcess` off `PATH` —
/// for a machine whose environment has lost the variable.
///
/// # `/s /c` and a line quoted by cmd's rules, not by argv's (review row R2-8)
///
/// What follows `/c` is **not argv**. `cmd.exe` reads the rest of the command
/// line itself, and its rules are its own: a backslash escapes nothing, and
/// `&`, `|`, `<`, `>` and `^` are syntax everywhere except inside a pair of
/// double quotes. The launcher's ordinary quoting adds quotes only around an
/// argument holding a space, a tab or a quote, so a path with none of those and
/// an `&` in it — `C:\tools\a&b.cmd` — arrived at `cmd` as two commands, the
/// second of them whatever stood after the ampersand. The arguments are the
/// reader's own profile rows rather than anybody else's input, which is what
/// keeps this a correctness fault rather than an injection; it is the same
/// class as the batch-file quoting flaw published in 2024.
///
/// So the line is built here, by cmd's rules, and handed through
/// [`PtyCommand::interpreter_line`] so that nothing quotes it a second time:
///
/// * every token — the script and each of its arguments — is wrapped in a pair
///   of double quotes, which is the whole of what makes a metacharacter
///   ordinary to `cmd`. **Not caret escapes**: a `^` inside a quoted region is
///   a literal caret, so caret-escaping what is already quoted would put the
///   caret in the argument.
/// * the whole payload is wrapped in one more pair, and `/s` is passed with
///   `/c`. `cmd /?` documents `/s` as the switch under which the first and last
///   quote characters are stripped and the rest of the line is used as it
///   stands — without it the outcome depends on cmd's "exactly two quote
///   characters and no special character between them" rule, which is a rule
///   about the line a caller happens to have.
/// * a double quote inside a token is doubled, which is how a quoted region
///   spells one.
fn through_the_interpreter(
    program: &OsStr,
    args: &[OsString],
) -> Option<(OsString, Vec<OsString>, OsString)> {
    if !is_interpreted_script(program) {
        return None;
    }
    let interpreter = std::env::var_os("ComSpec").unwrap_or_else(|| OsString::from("cmd.exe"));
    let switches = vec![OsString::from("/s"), OsString::from("/c")];
    Some((interpreter, switches, interpreter_line(program, args)))
}

/// **Whether `program` is a batch file**, which [`through_the_interpreter`] hands to `cmd.exe`:
/// its extension is `.cmd` or `.bat`, either case. Asked by a caller whose arguments are not the
/// reader's own profile rows — an agent's recorded launch words (`bt-app`'s `agent_resume`, 0.4.10
/// plan row 74) — because `cmd` still expands `%…%` inside the quotes this crate puts around each
/// token, and a shim's `%*` splits the words again by rules of its own.
#[must_use]
pub fn is_interpreted_script(program: &OsStr) -> bool {
    Path::new(program).extension().is_some_and(|extension| {
        extension.eq_ignore_ascii_case("cmd") || extension.eq_ignore_ascii_case("bat")
    })
}

/// The line `cmd.exe` is handed after `/s /c`, quoted by cmd's own rules.
///
/// See [`through_the_interpreter`] for why each of the three quoting steps is
/// there. The result always begins and ends with the outer pair `/s` strips.
fn interpreter_line(program: &OsStr, args: &[OsString]) -> OsString {
    let mut line = OsString::from("\"");
    quoted_for_cmd(program, &mut line);
    for argument in args {
        line.push(" ");
        quoted_for_cmd(argument, &mut line);
    }
    line.push("\"");
    line
}

/// One token inside a cmd command line: wrapped in quotes, with any quote of
/// its own doubled.
///
/// Written over the units the operating system actually stores rather than over
/// a `str`, so that a token with no Unicode spelling is quoted by the same rule
/// as every other one instead of being passed through unexamined.
#[cfg(windows)]
fn quoted_for_cmd(token: &OsStr, line: &mut OsString) {
    use std::os::windows::ffi::{OsStrExt, OsStringExt};

    const QUOTE: u16 = b'"' as u16;
    let mut quoted = vec![QUOTE];
    for unit in token.encode_wide() {
        if unit == QUOTE {
            quoted.push(QUOTE);
        }
        quoted.push(unit);
    }
    quoted.push(QUOTE);
    line.push(OsString::from_wide(&quoted));
}

/// The same rule where there is no `cmd.exe` to quote for, so that this module
/// goes on compiling off Windows.
#[cfg(not(windows))]
fn quoted_for_cmd(token: &OsStr, line: &mut OsString) {
    use std::os::unix::ffi::{OsStrExt, OsStringExt};

    let mut quoted = vec![b'"'];
    for byte in token.as_bytes() {
        if *byte == b'"' {
            quoted.push(b'"');
        }
        quoted.push(*byte);
    }
    quoted.push(b'"');
    line.push(OsString::from_vec(quoted));
}

impl PtySession {
    /// A completed PTY with a stable age and byte history for another crate's runtime tests.
    #[cfg(any(test, feature = "test-shell"))]
    #[doc(hidden)]
    pub fn fake_exited(
        age: Duration,
        code: u32,
        output_bytes: &[u8],
        has_birth_fallback: bool,
    ) -> Self {
        let output = Arc::new(OutputRing::new(PTY_RING_BYTES));
        if !output_bytes.is_empty() {
            output
                .push_read(output_bytes.to_vec(), false)
                .expect("the fake output fits the product ring");
            let _ = output.try_pop(TERM_READ_QUANTUM);
        }
        output.close();
        let size = PtySize::cells(
            NonZeroU16::new(80).expect("nonzero"),
            NonZeroU16::new(24).expect("nonzero"),
        );
        Self {
            master: None,
            child: None,
            born_at: Instant::now().checked_sub(age).unwrap_or_else(Instant::now),
            exited: Some(ExitStatus::with_exit_code(code)),
            output,
            input: Arc::new(InputRing::new(PTY_INPUT_RING_BYTES)),
            reader: None,
            writer: None,
            conpty_source: conpty_source(),
            dump: None,
            input_dump: None,
            shell_fallback: None,
            birth_fallback: has_birth_fallback.then(|| BirthFallback {
                requested: OsString::from("preferred-shell"),
                command: PtyCommand::last_resort_shell(&last_resort_arguments()),
                size,
                made_for_a_test: true,
            }),
        }
    }

    /// Shell selection order (rulings 2026-08-04 and 2026-09-12): `BT_SHELL` wins outright on
    /// every platform. On Windows, `pwsh.exe` (PowerShell 7) is used when
    /// [`resolve_default_shell`]'s probe can find an install, and `powershell.exe` (Windows
    /// PowerShell 5.1) is the default. Off Windows, `$SHELL` when it names a program this
    /// machine can start, then the system shells this platform is probed for, then `/bin/sh` —
    /// interactive and non-login. See `docs/shell-integration.md` and `crate::shell` for the
    /// full rationale and the exact `BT_SHELL` semantics.
    ///
    /// If the resolved shell fails to spawn, this falls back to [`LAST_RESORT_SHELL`] once and
    /// records what happened (`take_shell_fallback`) instead of failing the session — a Windows
    /// PowerShell 5.1 install and a `/bin/sh` are each effectively guaranteed on their own
    /// platform, while a `BT_SHELL` override, a `pwsh` resolved from a stale PATH entry or a
    /// `$SHELL` naming a package that has since been removed is not.
    ///
    /// Whichever program resolution picks, it is spawned with **that shell's own arguments**
    /// (`ResolvedShell::args`) plus the terminal's colour-capable environment declarations
    /// (`PtyCommand::interactive_shell`). On Windows that argument list is `-NoLogo` for every
    /// arm, because `BT_SHELL` exists to pick *which* PowerShell-family build runs rather than to
    /// swap in an unrelated shell; off Windows it is empty for every arm, because a shell whose
    /// standard input is a terminal is already interactive.
    ///
    /// `recording` is which of the pane's streams are recorded ([`PtyRecording::none`] for a pane
    /// nobody asked to record).
    pub fn spawn_default(
        size: PtySize,
        wake: OutputWake,
        recording: &PtyRecording,
    ) -> Result<Self, PtyError> {
        Self::spawn_default_with(
            size,
            wake,
            None,
            &SystemShellEnvironment,
            recording,
            Self::spawn,
        )
    }

    /// [`spawn_default`](Self::spawn_default), started in `working_directory`
    /// instead of this process's own.
    ///
    /// `None` means "wherever the terminal itself is standing", which is what
    /// every session did before there was anything else to inherit. The caller
    /// that passes `Some` is the new-tab verb: a new shell opens where the one
    /// you are looking at is standing, and the directory it hands over is the one
    /// that shell reported over OSC 7 — a fact the shell stated, never a guess.
    pub fn spawn_default_in(
        size: PtySize,
        wake: OutputWake,
        working_directory: Option<PathBuf>,
        recording: &PtyRecording,
    ) -> Result<Self, PtyError> {
        Self::spawn_default_with(
            size,
            wake,
            working_directory,
            &SystemShellEnvironment,
            recording,
            Self::spawn,
        )
    }

    /// Start `program` with `args` as this terminal's interactive shell, in `working_directory`,
    /// with `environment` layered over the terminal's own declarations.
    ///
    /// The entry point a **profile** spawns through: the caller has already decided which
    /// executable this is, which flags it takes and which variables it needs, because those are
    /// properties of the profile the user picked and not of "the shell". `spawn_default_in` is the
    /// special case of this where the caller wants the default-shell resolution order instead of a
    /// named program.
    ///
    /// The arguments are `OsString` and not `&str` because a profile's arguments now include
    /// **paths** — the init file a bash-family profile is handed — and a path is not text this
    /// crate is entitled to require be UTF-8.
    ///
    /// `environment` is applied to the resolved program only. The [`LAST_RESORT_SHELL`] retry
    /// below is a *different profile* by the time it runs, and variables that were chosen for the
    /// shell that would not start are not facts about the one that did.
    ///
    /// It keeps the same recoverable-failure contract as `spawn_default`: a program that will not
    /// start falls back once to [`LAST_RESORT_SHELL`] and leaves a record of the swap
    /// (`take_shell_fallback`) rather than failing the session, because a window with no
    /// shell in it is worse than a window with the wrong one *provided the swap is stated*. The
    /// retry is skipped when the program is already that shell, where it would repeat an
    /// identical, already-failed spawn.
    ///
    /// `fallback_args` answers that retry's complete argument list ([`last_resort_arguments`] for
    /// a caller with nothing to add): the variables above belong to the shell that would not
    /// start, but an argument the caller adds to *every* PowerShell it starts belongs to the retry
    /// too. The birth worker asks once and retains the resulting command when the first shell
    /// starts, because that same command is the pane's one fallback if the child dies at birth.
    ///
    /// `recording` is which of the pane's streams are recorded, the retry's included
    /// ([`PtyRecording::none`] for a pane nobody asked to record).
    #[allow(clippy::too_many_arguments)]
    pub fn spawn_shell_in(
        program: impl Into<OsString>,
        args: &[OsString],
        stand_ins: StandIns<'_>,
        environment: &[(OsString, OsString)],
        size: PtySize,
        wake: OutputWake,
        working_directory: Option<PathBuf>,
        recording: &PtyRecording,
        pane_variables: &[(OsString, Option<OsString>)],
    ) -> Result<Self, PtyError> {
        Self::spawn_shell_in_with(
            program,
            args,
            stand_ins,
            environment,
            size,
            wake,
            working_directory,
            recording,
            pane_variables,
            Self::spawn,
        )
    }

    /// [`Self::spawn_shell_in`] with the one `spawn` it makes per attempt handed in — the seam
    /// `test_shell` starts a test's shell through, so a test runs this door's fallback rule
    /// rather than a copy of it.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn spawn_shell_in_with(
        program: impl Into<OsString>,
        args: &[OsString],
        stand_ins: StandIns<'_>,
        environment: &[(OsString, OsString)],
        size: PtySize,
        wake: OutputWake,
        working_directory: Option<PathBuf>,
        recording: &PtyRecording,
        pane_variables: &[(OsString, Option<OsString>)],
        spawn: impl FnMut(PtyCommand, PtySize, OutputWake) -> Result<Self, PtyError>,
    ) -> Result<Self, PtyError> {
        let program = program.into();
        let (fall_back, exact) = stand_ins.for_program(&program);
        Self::spawn_interactive_with(
            program,
            args,
            environment,
            &[],
            None,
            size,
            wake,
            working_directory,
            recording,
            fall_back,
            exact,
            pane_variables,
            spawn,
        )
    }

    /// Start a named shell with the complete Windows refresh inputs supplied by its worker.
    ///
    /// `fallback_args` is the [`LAST_RESORT_SHELL`] retry's complete argument list, as for
    /// [`Self::spawn_shell_in`].
    #[allow(clippy::too_many_arguments)]
    pub fn spawn_refreshed(
        program: impl Into<OsString>,
        args: &[OsString],
        stand_ins: StandIns<'_>,
        folio_environment: &[(OsString, OsString)],
        profile_environment: &[(OsString, OsString)],
        refresh: EnvironmentRefresh,
        size: PtySize,
        wake: OutputWake,
        working_directory: Option<PathBuf>,
        recording: &PtyRecording,
        pane_variables: &[(OsString, Option<OsString>)],
    ) -> Result<Self, PtyError> {
        let program = program.into();
        let (fall_back, exact) = stand_ins.for_program(&program);
        Self::spawn_interactive(
            program,
            args,
            folio_environment,
            profile_environment,
            Some(refresh),
            size,
            wake,
            working_directory,
            recording,
            fall_back,
            exact,
            pane_variables,
        )
    }

    /// The testable core of `spawn_default`: shell resolution goes through the injected
    /// `environment` rather than `std::env`/the real filesystem, so resolution-order and
    /// fallback-on-failure tests are deterministic regardless of what is installed on the host.
    /// `spawn` is the one each attempt makes: [`Self::spawn`] for the product, and `test_shell`'s
    /// for a test, which starts every attempt without the user's startup files or history.
    pub(crate) fn spawn_default_with(
        size: PtySize,
        wake: OutputWake,
        working_directory: Option<PathBuf>,
        environment: &dyn ShellEnvironment,
        recording: &PtyRecording,
        spawn: impl FnMut(PtyCommand, PtySize, OutputWake) -> Result<Self, PtyError>,
    ) -> Result<Self, PtyError> {
        let resolved = resolve_default_shell(environment);
        Self::spawn_interactive_with(
            resolved.program,
            // The resolved shell's own flags, stated by the only code that knows which shell it
            // picked — `-NoLogo` where that is a PowerShell, nothing at all off Windows, and the
            // reasoning for both is in `crate::shell`. Every *named* shell's arguments arrive
            // through `spawn_shell_in` instead, because there the caller picked the program.
            &resolved.args.iter().map(OsString::from).collect::<Vec<_>>(),
            &[],
            &[],
            None,
            size,
            wake,
            working_directory,
            recording,
            shell_spawn_failure_should_fall_back(resolved.choice)
                .then_some(&last_resort_arguments as &dyn Fn() -> Vec<OsString>),
            false,
            &[],
            spawn,
        )
    }

    /// Both spawn doors' shared body: validate the directory, build the interactive command, and
    /// apply the one-shot fallback when the caller says the failure is recoverable.
    ///
    /// One function so the two doors cannot drift on the three things that are not about *which*
    /// shell — that a vanished working directory is survivable, that every shell gets the colour
    /// declarations, and what a fallback leaves behind for the window to say.
    #[allow(clippy::too_many_arguments)]
    fn spawn_interactive(
        program: OsString,
        args: &[OsString],
        folio_environment: &[(OsString, OsString)],
        profile_environment: &[(OsString, OsString)],
        environment_refresh: Option<EnvironmentRefresh>,
        size: PtySize,
        wake: OutputWake,
        working_directory: Option<PathBuf>,
        recording: &PtyRecording,
        fall_back: Option<&dyn Fn() -> Vec<OsString>>,
        exact: bool,
        pane_variables: &[(OsString, Option<OsString>)],
    ) -> Result<Self, PtyError> {
        Self::spawn_interactive_with(
            program,
            args,
            folio_environment,
            profile_environment,
            environment_refresh,
            size,
            wake,
            working_directory,
            recording,
            fall_back,
            exact,
            pane_variables,
            Self::spawn,
        )
    }

    /// [`Self::spawn_interactive`] with the one `spawn` it makes per attempt handed in, so the
    /// command each attempt is made of can be read without starting a process.
    #[allow(clippy::too_many_arguments)]
    fn spawn_interactive_with(
        program: OsString,
        args: &[OsString],
        folio_environment: &[(OsString, OsString)],
        profile_environment: &[(OsString, OsString)],
        environment_refresh: Option<EnvironmentRefresh>,
        size: PtySize,
        wake: OutputWake,
        working_directory: Option<PathBuf>,
        // Which streams are recorded: the first attempt's and the retry's alike.
        recording: &PtyRecording,
        // The retry's complete argument list when a failure is recoverable, `None` when it is not.
        fall_back: Option<&dyn Fn() -> Vec<OsString>>,
        // Whether the folder asked is the only one this birth may start in ([`StandIns::None`]):
        // one that is gone fails the spawn instead of standing in the process's own.
        exact: bool,
        // The reservation's variables ([`PaneVariables`]): the first attempt's and the immediate
        // retry's, which is the same child; never the retained birth fallback's, which is a new
        // child told its own at `BirthFallback::spawn_last_resort`.
        pane_variables: &[(OsString, Option<OsString>)],
        mut spawn: impl FnMut(PtyCommand, PtySize, OutputWake) -> Result<Self, PtyError>,
    ) -> Result<Self, PtyError> {
        // A directory that no longer exists would fail the spawn outright, and a
        // tab that refuses to open because the last one was deleted out from
        // under it is a worse answer than a tab that opens at home. This is the
        // system boundary — the filesystem — so it is checked here and nowhere
        // else.
        let working_directory = match working_directory {
            Some(directory) if directory.is_dir() => directory,
            Some(directory) if exact => {
                return Err(PtyError::Io(std::io::Error::new(
                    std::io::ErrorKind::NotFound,
                    format!("the folder {} is gone", directory.display()),
                )));
            }
            _ => std::env::current_dir().map_err(PtyError::Io)?,
        };
        // **A batch file is a program the user can run and not a program
        // `CreateProcess` can start**, so the one that can is put in front of
        // it. See [`through_the_interpreter`].
        let (started, args, line) = match through_the_interpreter(&program, args) {
            Some((interpreter, switches, line)) => (interpreter, switches, Some(line)),
            None => (program.clone(), args.to_vec(), None),
        };
        let command = args.iter().fold(
            PtyCommand::interactive_shell(started),
            |command, argument| command.arg(argument),
        );
        let command = match line {
            Some(line) => command.interpreter_line(line),
            None => command,
        };
        let command = command
            .layered(folio_environment, profile_environment)
            .told_by_its_reservation(pane_variables)
            .working_directory(working_directory.clone())
            .recorded(recording.clone());
        let command = match environment_refresh.clone() {
            Some(refresh) => command.refresh_environment(refresh),
            None => command,
        };
        match (spawn(command, size, wake.clone()), fall_back) {
            (Ok(mut session), Some(fallback_args)) => {
                let fallback = PtyCommand::last_resort_shell(&fallback_args())
                    .working_directory(working_directory)
                    .recorded(recording.clone());
                let fallback = match environment_refresh {
                    Some(refresh) => fallback.refresh_environment(refresh),
                    None => fallback,
                };
                session.birth_fallback = Some(BirthFallback {
                    requested: program,
                    command: fallback,
                    size,
                    #[cfg(any(test, feature = "test-shell"))]
                    made_for_a_test: false,
                });
                Ok(session)
            }
            (Ok(session), None) => Ok(session),
            (Err(spawn_error), Some(fallback_args)) => {
                // **The stand-in is the same child** (the note's §2.4): none of the variables
                // chosen for the shell that would not start, but the reservation's own, so it
                // is told the capability and endpoint the child was reserved with.
                let fallback = PtyCommand::last_resort_shell(&fallback_args())
                    .told_by_its_reservation(pane_variables)
                    .working_directory(working_directory)
                    .recorded(recording.clone());
                let fallback = match environment_refresh {
                    Some(refresh) => fallback.refresh_environment(refresh),
                    None => fallback,
                };
                let mut session = spawn(fallback, size, wake)?;
                session.shell_fallback = Some(ShellFallback {
                    requested: program,
                    started: LAST_RESORT_SHELL,
                    error: spawn_error.to_string(),
                });
                Ok(session)
            }
            (Err(spawn_error), None) => Err(spawn_error),
        }
    }

    /// Take the one-shot record of a spawn fallback, if there was one. `None` once taken, and
    /// `None` for every session that started its resolved shell cleanly.
    pub fn take_shell_fallback(&mut self) -> Option<ShellFallback> {
        self.shell_fallback.take()
    }

    /// **Whether this session's child is the stand-in** for a program that would not start — the
    /// record [`Self::take_shell_fallback`] takes, read without taking it: a landing tells its
    /// session registry what the child is before the pane is finished from the record.
    #[must_use]
    pub fn shell_fell_back(&self) -> bool {
        self.shell_fallback.is_some()
    }

    /// Take the one delayed fallback available to a shell that dies at birth.
    pub fn take_birth_fallback(&mut self) -> Option<BirthFallback> {
        self.birth_fallback.take()
    }

    /// Mark the session's retained birth fallback, if it has one, as a test's: the session was
    /// started through `test_shell`, whose rule its retained command never went through.
    #[cfg(any(test, feature = "test-shell"))]
    pub(crate) fn mark_birth_fallback_for_a_test(&mut self) {
        if let Some(fallback) = self.birth_fallback.as_mut() {
            fallback.made_for_a_test = true;
        }
    }

    /// Whether this session still has its one delayed birth fallback.
    #[must_use]
    pub fn has_birth_fallback(&self) -> bool {
        self.birth_fallback.is_some()
    }

    /// Start `command` in a pseudoconsole of `size`. Its streams are recorded exactly as its
    /// [`PtyCommand::recorded`] request says, and not at all without one: this crate reads no
    /// environment variable to decide (T-DIAGNOSTIC-DOORS-AT-THE-ENTRY).
    pub fn spawn(command: PtyCommand, size: PtySize, wake: OutputWake) -> Result<Self, PtyError> {
        let (dump, input_dump) = PtyDump::for_request(&command.recording);
        let dump = dump.map(|dump| Arc::new(Mutex::new(dump)));
        let input_dump = input_dump.map(Mutex::new);
        let conpty_source = conpty_source();
        let strip_inherited_no_color = command.strips_inherited_no_color();
        let refreshed = command.environment_refresh.is_some();
        let (environment, removed) = command.composed_environment();
        #[cfg(any(test, feature = "test-shell"))]
        sidecars_named();
        let pair = native_pty_system()
            .openpty(size.backend())
            .map_err(backend)?;
        let mut builder = CommandBuilder::new(command.program);
        for argument in command.arguments {
            builder.arg(argument);
        }
        if let Some(directory) = command.working_directory {
            builder.cwd(directory);
        }
        // Drop an inherited NO_COLOR before layering our declarations so the shell starts in a
        // color-capable environment regardless of how the terminal itself was launched.
        if refreshed {
            builder.env_clear();
        } else {
            if strip_inherited_no_color {
                builder.env_remove("NO_COLOR");
            }
            // A name the reservation says the child must not see is not inherited either.
            for name in removed {
                builder.env_remove(name);
            }
        }
        for (key, value) in environment {
            if strip_inherited_no_color && environment_key_eq(&key, OsStr::new("NO_COLOR")) {
                continue;
            }
            builder.env(key, value);
        }
        #[cfg(windows)]
        if let Some(line) = command.interpreter_line {
            builder.set_interpreter_line(line);
        }
        let child = pair.slave.spawn_command(builder).map_err(backend)?;
        drop(pair.slave);
        let mut writer = pair.master.take_writer().map_err(backend)?;
        let mut reader = pair.master.try_clone_reader().map_err(backend)?;
        let output = Arc::new(OutputRing::new(PTY_RING_BYTES));
        let reader_output = Arc::clone(&output);
        let reader_dump = dump.clone();
        // Named, as every thread this program starts is, so the `BT_PERF_TRACE threads` census
        // (T-IDLE-TURN-COST) counts a pane's two threads as the pane's. `thread::spawn`'s own
        // answer to a refused thread — a panic — is kept.
        let reader_thread = std::thread::Builder::new()
            .name(String::from("bt-pty-reader"))
            .spawn(move || {
                read_pty_output(reader.as_mut(), &reader_output, &wake, reader_dump);
                reader_output.close();
                wake();
            })
            .expect("failed to spawn thread");
        let input = Arc::new(InputRing::new(PTY_INPUT_RING_BYTES));
        let writer_input = Arc::clone(&input);
        // The thread that is allowed to block on the pipe, because it is not the thread the
        // message pump lives on. See [`InputRing`].
        let writer_thread = std::thread::Builder::new()
            .name(String::from("bt-pty-writer"))
            .spawn(move || {
                pump_pty_input(writer.as_mut(), &writer_input);
            })
            .expect("failed to spawn thread");
        Ok(Self {
            master: Some(pair.master),
            child: Some(child),
            born_at: Instant::now(),
            exited: None,
            output,
            input,
            reader: Some(reader_thread),
            writer: Some(writer_thread),
            conpty_source,
            dump,
            input_dump,
            shell_fallback: None,
            birth_fallback: None,
        })
    }

    /// Hand one write to this session's child. **Returns in the time of one lock**, whatever the
    /// child is doing with its standard input — see [`InputRing`] for why that is a correctness
    /// property of the window and not a nicety. Explicit input recording adds diagnostic file
    /// writes; see [`Self::write_with_reason`].
    ///
    /// `&self` rather than `&mut self`, and the change is honest rather than cosmetic: there is
    /// no longer any per-session writer state a caller could race, only a queue with a lock
    /// around it.
    /// An `Err` here is one of two different sentences and a caller has to know which: a broken
    /// or shut pipe is this window's problem, while [`PtyError::InputRefused`] is a fact about
    /// the **child** — it stopped reading its standard input and a ceiling's worth of ours is
    /// already waiting. Ending the process over the second would be answering a wedged shell by
    /// taking every other pane down with it.
    pub fn write(&self, bytes: &[u8]) -> Result<(), PtyError> {
        self.write_with_reason(bytes, "unlabelled input")
    }

    /// Queue input with its caller's diagnostic reason. `BT_PTY_INPUT_DUMP` is off unless
    /// explicitly set; it records your keystrokes, including anything typed at a password
    /// prompt; for a diagnosis you run yourself, never to be shared unread.
    /// A line means queued for the writer, not proof that the child read it. When unset,
    /// instrumentation costs one Option read, with no clock, allocation, lock or file access.
    pub fn write_with_reason(&self, bytes: &[u8], reason: &'static str) -> Result<(), PtyError> {
        self.input.try_push(bytes)?;
        if let Some(dump) = &self.input_dump {
            let mut dump = dump.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
            let elapsed_us = u64::try_from(dump.started.elapsed().as_micros()).unwrap_or(u64::MAX);
            if let Err(error) = dump.write_input_at(bytes, reason, elapsed_us) {
                crate::say(format!("BT_PTY_INPUT_DUMP write failed: {error}"));
            }
        }
        Ok(())
    }

    /// What is queued for the child and how close it is to the ceiling.
    pub fn input_stats(&self) -> InputRingStats {
        self.input.stats()
    }

    pub fn resize(&self, size: PtySize) -> Result<(), PtyError> {
        if let Some(dump) = &self.dump
            && let Ok(mut dump) = dump.lock()
            && let Err(error) = dump.write_resize(size.columns.get(), size.rows.get())
        {
            crate::say(format!("BT_PTY_DUMP resize marker failed: {error}"));
        }
        self.master
            .as_ref()
            .ok_or(PtyError::RingClosed)?
            .resize(size.backend())
            .map_err(backend)
    }

    /// Tell the console host to clear **its own** buffer, keeping the row the cursor is on.
    ///
    /// A terminal on Windows does not own the screen its child is drawing: conhost keeps the
    /// buffer and ConPTY sends this window only the difference against *its* model of what we
    /// show. A clear performed on our side alone therefore desynchronises the two — the host has
    /// no reason to redraw a prompt it believes is already on the screen, so the pane stays blank
    /// until something else forces a repaint. This is the call that keeps the two in step, and it
    /// is what Windows Terminal's own `clearBuffer` spends
    /// (`ConptyClearPseudoConsole(hPC, keepCursorRow)`; the parameter is `conpty.h`'s own).
    ///
    /// `Ok(false)` means the ConPTY this process loaded has no clear call — the operating
    /// system's inbox implementation exports none — and the caller must fall back to clearing only
    /// what it can see. It is not an error and must not be reported as one.
    pub fn clear_host_buffer(&self, keep_cursor_row: bool) -> Result<bool, PtyError> {
        #[cfg(windows)]
        {
            let master = self.master.as_ref().ok_or(PtyError::RingClosed)?;
            portable_pty::win::conpty::clear_host_buffer(master.as_ref(), keep_cursor_row)
                .map_err(backend)
        }
        #[cfg(not(windows))]
        {
            let _ = keep_cursor_row;
            Ok(false)
        }
    }

    pub fn size(&self) -> Result<PtySize, PtyError> {
        PtySize::from_backend(
            self.master
                .as_ref()
                .ok_or(PtyError::RingClosed)?
                .get_size()
                .map_err(backend)?,
        )
    }

    pub fn read_output(&self) -> Vec<u8> {
        self.output.try_pop(TERM_READ_QUANTUM)
    }

    /// One [`TERM_READ_SLICE`] of this pane's output, in order, and nothing
    /// dropped (T-DRAIN-BURST).
    ///
    /// The window thread's door. It is a smaller ask than [`Self::read_output`]
    /// for one reason only: the turn that calls it wants to look at the clock
    /// between slices, and a call it is already inside is a call it cannot stop.
    /// [`OutputRing::try_pop`] splits the chunk it cannot fit and pushes the tail
    /// back on the front, so a slice boundary is a boundary in the byte stream
    /// and nowhere else — the same contract a quantum-sized pop has always had
    /// with the chunks the reader thread happened to deliver.
    ///
    /// The slice carries [`OutputSlice::ends_capped`] because only the reader can see a read
    /// boundary, and it is gone by the time the bytes are here: a pop concatenates whatever the
    /// reader happened to deliver.
    pub fn read_output_slice(&self) -> OutputSlice {
        self.output.try_pop_slice(TERM_READ_SLICE)
    }

    pub fn output_is_drained(&self) -> bool {
        self.output.is_closed_and_drained()
    }

    /// Bytes the child wrote before its output stream ended, including bytes already drained.
    #[must_use]
    pub fn output_bytes_received(&self) -> u64 {
        self.output.received_bytes()
    }

    pub fn ring_stats(&self) -> RingStats {
        self.output.stats()
    }

    pub fn conpty_source(&self) -> &ConPtySource {
        &self.conpty_source
    }

    /// Which pseudoconsole this session runs on, as a key encoder reads it — fixed at spawn.
    pub fn conpty_kind(&self) -> ConPtyKind {
        ConPtyKind::of(&self.conpty_source)
    }

    /// Why this session runs on the operating system's ConPTY, or `None` when it does not.
    pub fn inbox_conpty_reason(&self) -> Option<String> {
        if self.conpty_kind() == ConPtyKind::Inbox {
            conpty_fallback_reason()
        } else {
            None
        }
    }

    pub fn child_id(&self) -> Option<u32> {
        self.child.as_ref().and_then(|child| child.process_id())
    }

    /// The shell process at the root of this pane's process tree.
    #[must_use]
    pub fn shell_process_id(&self) -> Option<ShellProcessId> {
        self.child_id().map(ShellProcessId)
    }

    /// Has the child ended, and how — asked as many times as anyone likes.
    ///
    /// The answer is **remembered** ([`Self::exited`]) rather than handed over: a child that has
    /// ended goes on having ended, so the first ask reaps and records, and every ask after it
    /// reads what was recorded.
    ///
    /// **The child object itself is kept**, and that is the job object's lifetime rather than a
    /// missed tidy-up (review row R2-6): closing it kills whatever the pane started and has not
    /// ended, and the moment a pane's *shell* exits is not the moment the pane is over. So the
    /// handle is let go by [`Self::shutdown`], which is where the pane is.
    pub fn try_wait(&mut self) -> Result<Option<ExitStatus>, PtyError> {
        if let Some(status) = self.exited.as_ref() {
            return Ok(Some(status.clone()));
        }
        let Some(child) = self.child.as_mut() else {
            return Ok(None);
        };
        let status = child.try_wait()?;
        if status.is_some() {
            self.exited = status.clone();
        }
        Ok(status)
    }

    /// How long this pane's shell has existed at `now`.
    #[must_use]
    pub fn age_at(&self, now: Instant) -> Duration {
        now.saturating_duration_since(self.born_at)
    }

    /// **The whole teardown, on the thread [`retire_session`] hands it to**: the input recording
    /// finished (one line and two `sync_data`), then [`Self::shutdown`] (a bounded reap, a bounded
    /// join). The waiting body of the session's door, and of a test shell's end
    /// (`test_shell::TestShell`); after it the session's `Drop` finds nothing left and says
    /// nothing.
    pub(crate) fn take_apart(&mut self) -> Result<Option<ExitStatus>, PtyError> {
        if let Some(dump) = self.input_dump.take() {
            let mut dump = dump
                .into_inner()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if let Err(error) = dump.finish() {
                crate::say(format!("BT_PTY_INPUT_DUMP finish failed: {error}"));
            }
        }
        self.shutdown()
    }

    /// **The part of a teardown that needs no wait**, for a session dropped without its door:
    /// the input ring closed and the writer let go, the child killed without a reap, the output
    /// ring closed, the reader let go, and the pseudoconsole **not** closed — `ClosePseudoConsole`
    /// returns only when the host has let go, which is a wait — but left, with the unfinished input
    /// recording, to the end of the process. Answers whether anything was left to let go.
    fn let_go(&mut self) -> bool {
        let held = self.child.is_some()
            || self.master.is_some()
            || self.reader.is_some()
            || self.writer.is_some()
            || self.input_dump.is_some();
        self.input.close();
        self.writer.take();
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
        }
        self.output.close();
        self.reader.take();
        if let Some(master) = self.master.take() {
            std::mem::forget(master);
        }
        self.input_dump.take();
        held
    }

    pub fn shutdown(&mut self) -> Result<Option<ExitStatus>, PtyError> {
        // Closing the input ring releases the writer thread: it discards whatever is still queued
        // and drops the pipe handle on its way out, which is exactly what taking the writer used
        // to do here, done by the thread that now owns it.
        //
        // **Detached and not joined, and that is this ticket's own rule kept.** The writer can be
        // standing inside a `WriteFile` on a pipe conhost is not draining — the very state this
        // whole change exists because of — and a `join` here would put that unbounded wait back
        // on the window thread at the one moment a window is least able to afford it. It ends on
        // its own: the write fails the moment the pseudoconsole below is torn down, and an idle
        // one is already awake and leaving on the `close`.
        self.input.close();
        self.writer.take();
        // **A reap that fails does not skip the teardown** (crash review C-11). The error is kept
        // and answered at the end: a child that exited of its own accord between the `try_wait`
        // and the `kill`, or any other refusal from the reap, used to return from here with the
        // ring still open, the pseudoconsole still up and the reader thread still standing, and
        // `Drop` calling `shutdown` again was the only thing that ever took them down.
        let mut failure: Option<PtyError> = None;
        let status = if let Some(mut child) = self.child.take() {
            match child.try_wait() {
                Ok(Some(status)) => Some(status),
                Ok(None) => match child.kill() {
                    Err(error) => {
                        failure = Some(error.into());
                        None
                    }
                    Ok(()) => {
                        // **Bounded** (review row R2-6). This used to be
                        // `WaitForSingleObject(…, INFINITE)` on the window's own
                        // thread, one call after a `TerminateProcess` that a child
                        // inside an uninterruptible kernel wait does not have to
                        // answer. A window closing a pane may not be made to wait
                        // for a driver, and the job object below is what makes the
                        // wait's ending safe: what has not exited by then is killed
                        // when the job handle closes.
                        reap_within(CHILD_EXIT_BUDGET, || child.try_wait().ok().flatten())
                    }
                },
                Err(error) => {
                    failure = Some(error.into());
                    None
                }
            }
        } else {
            // Nothing to reap because a `try_wait` already did, and it wrote down what it found:
            // a shutdown after a reap reports how the child ended rather than reporting nothing.
            self.exited.clone()
        };
        // **A budget that ran out does not unlearn an exit.** How the child ended is a fact about
        // this session ([`Self::exited`]), so a reap that was refused or that reached the end of
        // its budget leaves whatever an earlier one wrote down exactly where it was.
        if status.is_some() {
            self.exited = status.clone();
        }
        // **The ring is closed before the pseudoconsole is** (review row R2-6).
        // `ClosePseudoConsole` — which is what dropping the master ends up
        // calling — does not return until the host has flushed its output and
        // somebody has read it, and the only thread reading it is the reader
        // below, which pushes into this ring and *blocks* when the ring is full.
        // A pane closed while a child was flooding a full ring therefore had the
        // window thread waiting on the host, the host waiting on the pipe, and
        // the pipe waiting on a reader that was waiting on the window thread.
        // Closing the ring first releases the reader, which goes on draining the
        // pipe and discarding what it reads (see [`read_pty_output`]) until the
        // pipe ends, so the flush the host is waiting for can finish.
        self.output.close();
        self.master.take();
        // **And the join that follows that order is bounded anyway** (T-QUIT-HAS-A-DEADLINE). The
        // order above is what makes it finish promptly — the ring is closed, so the reader is
        // draining rather than blocked on the window thread, and the master is gone, so the host
        // closes the pipe and the drain ends. What the order cannot promise is a host that lets
        // go: a symbolized hang report of 2026-09-16 put a window thread in this very join for
        // five seconds while a pane was closing, and an unbounded wait here is the last one left
        // on this path now that the writer is detached and the reap is bounded.
        if let Some(reader) = self.reader.take() {
            match join_within(READER_EXIT_BUDGET, reader) {
                ReaderExit::Ended => {}
                ReaderExit::StillReading => {
                    crate::say(
                        "a pane closed while its reader was still inside a read on the \
                         pseudoconsole, and it was left to end with the pipe"
                            .to_owned(),
                    );
                }
            }
        }
        match failure {
            Some(error) => Err(error),
            None => Ok(status),
        }
    }
}

impl Drop for PtySession {
    /// Waits for nothing. After [`retire_session`] — or a [`PtySession::shutdown`] that took
    /// everything apart — there is nothing left; otherwise the part that needs no wait is done
    /// ([`PtySession::let_go`]) and the drop says so once.
    fn drop(&mut self) {
        if self.let_go() {
            door_skipped(
                "a pane's shell (`PtySession`)",
                "`retire_session`",
                "its child was killed without a reap, its threads let go, and its pseudoconsole \
                 and recording are left to the end of the process",
            );
        }
    }
}

thread_local! {
    /// The drops on this thread that found their door uncalled ([`door_skipped`]).
    static DOORS_SKIPPED: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// Where a skipped door is said: the application's diagnostics, once it installs its road
/// ([`say_skipped_doors_through`]).
static SKIPPED_DOOR_ROAD: OnceLock<fn(&str)> = OnceLock::new();

/// **Where this crate's skipped-door line goes from here on** — the same installed-sink shape as
/// `bt_platform::door_skipped::install`, which this crate cannot name (it has no edge to
/// `bt-platform`). `bt-app`'s `main` installs `diagnostics::note`, so the line never takes the
/// console's `Stderr` lock on the window thread — a refused `pty-retirement` thread drops its
/// session on the caller, which can be the window thread (X-7). Installed once; a second install
/// is ignored.
pub fn say_skipped_doors_through(say: fn(&str)) {
    let _ = SKIPPED_DOOR_ROAD.set(say);
}

/// Where this crate's `stderr` lines go: the application's, once it installs its road
/// ([`say_lines_through`]).
static LINE_ROAD: OnceLock<fn(String)> = OnceLock::new();

/// **Where this crate's `stderr` lines go from here on** (T-TRACE-SINK-OFF-THE-CALLING-THREAD,
/// 0.4.9 plan row 51) — the shape of [`say_skipped_doors_through`] and of `bt-platform`'s
/// `stderr_road`, which this crate cannot name. `bt-app`'s `main` installs
/// `diagnostics::stderr_line`, which hands the line to whichever writer owns the run's `stderr`, so
/// a session retired on the window thread writes nothing there. Installed once; a second install
/// is ignored.
pub fn say_lines_through(say: fn(String)) {
    let _ = LINE_ROAD.set(say);
}

/// One line for this run's `stderr`, handed to the installed road ([`say_lines_through`]) — or,
/// in a process that installed none (a test, a tool), to nobody. Never a write on this thread.
pub(crate) fn say(line: String) {
    if let Some(road) = LINE_ROAD.get() {
        road(line);
    }
}

/// **Say once that `what` was dropped without `door`, and what that leaves behind**, through the
/// installed road ([`say_skipped_doors_through`]) — before one is installed, through this crate's
/// line road ([`say`]), which in a process that installed neither (a test, a probe) says it to
/// nobody — and count it on the dropping thread. Never a wait.
fn door_skipped(what: &str, door: &str, left: &str) {
    let _ = DOORS_SKIPPED.try_with(|skipped| skipped.set(skipped.get() + 1));
    let line = format!("{what} was dropped without {door}, and did not wait: {left}");
    match SKIPPED_DOOR_ROAD.get() {
        Some(say) => say(&line),
        None => crate::say(line),
    }
}

/// How many values dropped on this thread found their door uncalled.
#[cfg(test)]
fn doors_skipped_on_this_thread() -> u64 {
    DOORS_SKIPPED.try_with(std::cell::Cell::get).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use std::{
        num::NonZeroU32,
        sync::mpsc,
        time::{Duration, Instant},
    };

    use super::*;
    use bt_source::{Index, ItemQuery};
    use bt_term::{DualPlaneSession, RESIZE_REQUEST_QUIET, TerminalAdapter, TerminalCursor};
    use test_shell::TestShell;

    fn environment(rows: &[(&str, &str)]) -> Vec<(OsString, OsString)> {
        rows.iter()
            .map(|(name, value)| (OsString::from(name), OsString::from(value)))
            .collect()
    }

    fn composed_value<'a>(
        environment: &'a [(OsString, OsString)],
        name: &str,
    ) -> Option<&'a OsStr> {
        environment
            .iter()
            .find(|(key, _)| environment_key_eq(key, OsStr::new(name)))
            .map(|(_, value)| value.as_os_str())
    }

    /// PIN — **a pane's module path is the fresh logon's, not the one Folio's parent session
    /// handed Folio**. A Folio started from a PowerShell 7 session carries 7's `PSModulePath` in
    /// its process environment, but inherited differences are not launcher overrides: Windows
    /// PowerShell therefore gets the current account value and does not load 7's PSReadLine or
    /// `Microsoft.PowerShell.Security`. A value supplied through the explicit override input
    /// still wins.
    ///
    /// RED (mutation: pass the parent's module path as a launcher override).
    #[test]
    fn a_panes_module_path_is_the_fresh_logons_not_folios_parents() {
        let logon = r"C:\Program Files\WindowsPowerShell\Modules;C:\WINDOWS\system32\WindowsPowerShell\v1.0\Modules";
        let seven = r"D:\Documents\PowerShell\Modules;C:\Program Files\PowerShell\7\Modules;C:\Program Files\WindowsPowerShell\Modules";
        let fresh = environment(&[("PSModulePath", logon)]);
        let composed = spawn_environment(&fresh, &[], &[], &[]);
        assert_eq!(
            composed_value(&composed, "PSModulePath"),
            Some(OsStr::new(logon)),
            "the parent-only value {seven:?} is not an input to the compositor"
        );
        let chosen = environment(&[("PSModulePath", r"E:\modules")]);
        let composed = spawn_environment(&fresh, &chosen, &[], &[]);
        assert_eq!(
            composed_value(&composed, "PSModulePath"),
            Some(OsStr::new(r"E:\modules")),
            "an explicit launch override still wins"
        );
    }

    /// Every Windows start road has the same compositor rule. A parent process can be hours old,
    /// and neither an argv word nor a process-environment difference proves that the parent set a
    /// value for this Folio start. Consequently each product road supplies no launch override;
    /// only the explicit override input can replace the current account block.
    ///
    /// RED (mutation `updater_inheritance_is_a_launch_override`: give the update-restart row the
    /// stale parent PATH).
    #[test]
    fn every_start_road_uses_current_account_values_and_only_explicit_overrides() {
        let fresh = environment(&[("PATH", r"C:\Windows;C:\NewTool")]);
        let stale_parent = r"C:\Windows";
        for road in [
            "ordinary cold start",
            "restart to update",
            "applier recovery or trial",
            "launch-wire hand-over receiver",
            "Explorer shell extension",
            "quake hotkey in the resident process",
            "autostart at logon",
            "start from a long-lived terminal",
        ] {
            let composed = spawn_environment(&fresh, &[], &[], &[]);
            assert_eq!(
                composed_value(&composed, "PATH"),
                Some(OsStr::new(r"C:\Windows;C:\NewTool")),
                "{road} must not promote its stale parent PATH {stale_parent:?} into an override"
            );
        }

        let explicit = environment(&[("PATH", r"D:\portable-toolchain")]);
        let composed = spawn_environment(&fresh, &explicit, &[], &[]);
        assert_eq!(
            composed_value(&composed, "PATH"),
            Some(OsStr::new(r"D:\portable-toolchain")),
            "a launcher override is preserved only when a caller identifies it explicitly"
        );
    }

    /// The update hand-off is the sharp start-road instance: its new Folio inherits the old
    /// Folio's stale process environment, but that inherited PATH is not an identified launcher
    /// override and therefore is not an input to a pane birth.
    ///
    /// RED (mutation `updater_inheritance_is_a_launch_override`: supply `stale_parent` as the
    /// compositor's second layer).
    #[test]
    fn a_restart_to_update_does_not_freeze_the_old_folios_path() {
        let fresh = environment(&[("PATH", r"C:\Windows;C:\NewlyInstalled")]);
        let stale_parent = environment(&[("PATH", r"C:\Windows")]);
        let pane = spawn_environment(&fresh, &[], &[], &[]);
        assert_eq!(
            composed_value(&pane, "PATH"),
            Some(OsStr::new(r"C:\Windows;C:\NewlyInstalled"))
        );
        assert_ne!(
            composed_value(&pane, "PATH"),
            composed_value(&stale_parent, "PATH")
        );
    }

    #[cfg(windows)]
    fn powershell_facts(program: &str, module_path: Option<&OsStr>) -> (String, String, String) {
        let hygiene = test_shell::Hygiene::new();
        let mut command = hygiene.command(program, bt_platform::quiet_command);
        match module_path {
            Some(value) => {
                command.env("PSModulePath", value);
            }
            None => {
                command.env_remove("PSModulePath");
            }
        }
        let output = command
            .args([
                "-NonInteractive",
                "-Command",
                "$m=Get-Module -ListAvailable PSReadLine | Sort-Object Version -Descending | Select-Object -First 1; [Console]::Out.WriteLine($env:PSModulePath); [Console]::Out.WriteLine((Get-ExecutionPolicy).ToString()); [Console]::Out.WriteLine($m.Version.ToString())",
            ])
            .output()
            .unwrap_or_else(|error| panic!("{program} starts through the test-shell door: {error}"));
        assert!(
            output.status.success(),
            "{program} resolves its policy and PSReadLine: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let mut lines = String::from_utf8_lossy(&output.stdout)
            .lines()
            .map(str::trim)
            .map(str::to_owned)
            .collect::<Vec<_>>();
        assert_eq!(lines.len(), 3, "{program} reported {lines:?}");
        (lines.remove(0), lines.remove(0), lines.remove(0))
    }

    #[cfg(windows)]
    fn fresh_module_path_for(program: &str) -> Option<OsString> {
        let hygiene = test_shell::Hygiene::new();
        hygiene
            .command(program, bt_platform::quiet_command)
            .get_envs()
            .find(|(key, _)| environment_key_eq(key, OsStr::new("PSModulePath")))
            .and_then(|(_, value)| value.map(OsStr::to_owned))
    }

    /// Each edition starts from the current account's module-path input even when the opposite
    /// edition launched Folio. The real target child then computes its edition-specific path,
    /// resolves `Get-ExecutionPolicy`, and resolves PSReadLine.
    ///
    /// RED (mutations `pwsh7_parent_wins` and `windows_powershell_parent_wins`: put the observed
    /// parent value in the launch-override layer for the corresponding row).
    #[cfg(windows)]
    #[test]
    fn opposite_powershell_launchers_do_not_cross_their_module_paths_into_panes() {
        for (parent, pane) in [
            ("pwsh.exe", "powershell.exe"),
            ("powershell.exe", "pwsh.exe"),
        ] {
            let (parent_path, _, _) =
                powershell_facts(parent, fresh_module_path_for(parent).as_deref());
            let fresh_value = fresh_module_path_for(pane);
            let fresh = fresh_value
                .as_ref()
                .map(|value| vec![(OsString::from("PSModulePath"), value.clone())])
                .unwrap_or_default();
            let composed = spawn_environment(&fresh, &[], &[], &[]);
            let pane_input = composed_value(&composed, "PSModulePath");
            let (actual_path, policy, version) = powershell_facts(pane, pane_input);
            let (expected_path, expected_policy, expected_version) =
                powershell_facts(pane, fresh_value.as_deref());
            // Each observation runs in its own temporary home, and PowerShell 7 puts that home's
            // module folder first: the entries compared are the ones the home does not name.
            let beyond_the_home = |path: &str| {
                path.split(';')
                    .filter(|entry| !entry.contains("folio-test-shell-"))
                    .collect::<Vec<_>>()
                    .join(";")
            };
            let (actual_path, expected_path, parent_path) = (
                beyond_the_home(&actual_path),
                beyond_the_home(&expected_path),
                beyond_the_home(&parent_path),
            );
            assert!(!actual_path.is_empty(), "{pane} reported a module path");
            assert_eq!(actual_path, expected_path, "{parent} -> {pane}");
            assert_eq!(policy, expected_policy, "{parent} -> {pane}");
            assert_eq!(version, expected_version, "{parent} -> {pane}");
            assert!(!policy.is_empty() && !policy.eq_ignore_ascii_case("Unknown"));
            assert!(!version.is_empty(), "{pane} resolves PSReadLine");
            assert_ne!(
                actual_path, parent_path,
                "{pane} must compute its own path instead of inheriting {parent}'s"
            );
        }
    }

    #[test]
    fn fresh_environment_overlay_table() {
        let fresh = environment(&[
            ("PATH", r"C:\Windows"),
            ("APPDATA", r"C:\Users\me\AppData\Roaming"),
            ("FOLIO_LAYER", "fresh"),
            ("PROFILE_LAYER", "fresh"),
            ("CaseName", "fresh"),
        ]);
        let launch_overrides = environment(&[
            ("APPDATA", r"D:\isolated\AppData"),
            ("Δοκιμή", "τιμή=ολόκληρη"),
        ]);
        let folio = environment(&[("FOLIO_LAYER", "folio"), ("casename", "folio-case")]);
        let profile = environment(&[("PROFILE_LAYER", "profile"), ("CASENAME", "profile-case")]);

        let composed = spawn_environment(&fresh, &launch_overrides, &folio, &profile);
        assert_eq!(
            composed_value(&composed, "PATH"),
            Some(OsStr::new(r"C:\Windows")),
            "MUTATION: taking a stale parent PATH hides a command installed after Folio opened"
        );
        assert_eq!(
            composed_value(&composed, "REMOVED"),
            None,
            "MUTATION: taking parent inheritance resurrects a removed account variable"
        );
        assert_eq!(
            composed_value(&composed, "APPDATA"),
            Some(OsStr::new(r"D:\isolated\AppData")),
            "MUTATION: comparing no launch snapshot loses an isolated launch override"
        );
        assert_eq!(
            composed_value(&composed, "FOLIO_LAYER"),
            Some(OsStr::new("folio")),
            "MUTATION: fresh written after Folio declarations wins incorrectly"
        );
        assert_eq!(
            composed_value(&composed, "PROFILE_LAYER"),
            Some(OsStr::new("profile")),
            "MUTATION: profile environment written before fresh loses"
        );
        assert_eq!(
            composed_value(&composed, "CASENAME"),
            Some(OsStr::new("profile-case")),
            "MUTATION: case-sensitive matching on Windows leaves contradictory names"
        );
        assert!(
            composed
                .iter()
                .any(|(key, value)| key == "CASENAME" && value == "profile-case"),
            "the winning source supplies the winning casing"
        );
        assert_eq!(
            composed_value(&composed, "Δοκιμή"),
            Some(OsStr::new("τιμή=ολόκληρη")),
            "MUTATION: parsing or splitting a value at '=' damages Unicode data"
        );
    }

    #[test]
    fn the_spawn_seam_asks_the_compositor_instead_of_using_raw_inherited_environment() {
        let command = PtyCommand::new("shell")
            .env("FOLIO", "yes")
            .refresh_environment(EnvironmentRefresh::new(
                environment(&[("FRESH", "now")]),
                environment(&[("LAUNCH", "chosen")]),
            ));
        let (folio, profile) = command.resolved_environment_layers();
        let refresh = command.environment_refresh.as_ref().expect("refresh seam");
        let composed =
            spawn_environment(&refresh.fresh, &refresh.launch_overrides, &folio, &profile);
        assert_eq!(composed_value(&composed, "FRESH"), Some(OsStr::new("now")));
        assert_eq!(
            composed_value(&composed, "LAUNCH"),
            Some(OsStr::new("chosen"))
        );
        assert_eq!(composed_value(&composed, "FOLIO"), Some(OsStr::new("yes")));
    }

    // ── the resize cursor oracle, which is a PSReadLine measurement ─────────
    //
    // Everything from here to `assert_resize_cursor_outcome_contract` exists for
    // the two `#[cfg(windows)]` tests at the end of this module: they drive a
    // real interactive PowerShell through a real ConPTY resize storm and read
    // where its line editor left the cursor. Off Windows there is no PowerShell,
    // no ConPTY and no line editor to ask, and the scaffolding was ungated — so
    // a `cargo test -p bt-pty` on the Mac compiled fourteen warnings' worth of
    // dead code before it ran a single test (M1-6 counted them; M1-10 is the
    // ticket that moved that command onto `core-macos`'s test line, and dead code
    // that nobody can reach is the first thing a `-D warnings` run would stop on).
    // Each item is gated where its reader is, one at a time rather than by a
    // module of their own: they are interleaved with scaffolding the portable
    // half does use, and moving them would be a rewrite rather than a gate.
    #[cfg(windows)]
    const ORACLE_EMPTY_PROMPT_LINE: &str = concat!(
        "PPPPPPPPPPPPPPPPPPPPPPPPPPPPPPPPPPPPPPPPPPPPPPPPPP",
        "PPPPPPPPPPPPPPPPPPPPPPPPPPPPPPP",
    );
    #[cfg(windows)]
    const ORACLE_PROMPT: &str = concat!(
        "PPPPPPPPPPPPPPPPPPPPPPPPPPPPPPPPPPPPPPPPPPPPPPPPPP",
        "PPPPPPPPPPPPPPPPPPPPPPPPPPPPPPP",
        " ",
    );
    /// How long a probe waits on a child that has gone **silent**, as opposed to one that is
    /// merely slow.
    ///
    /// The two waits this governs used to be five-second *totals*, which quietly made them a
    /// measurement of the machine rather than of ConPTY. The load experiment of 2026-08-20
    /// (recorded in `docs/DESIGN.md`) put twenty-four spinners on this twenty-four-thread host and
    /// ran the resize oracle sixteen times: **twelve of its thirteen failures were these two waits
    /// expiring**, every one of them while `powershell.exe` was still starting up and printing its
    /// eighty-line flood — ordinary work on a busy host, and nothing to do with anything under
    /// test. The same sixteen runs on the same host at rest failed none.
    ///
    /// Restarting the budget on every byte the child produces asks the question the probe actually
    /// means — *has the child stopped?* — and the difference from a total is not cosmetic. A total
    /// grows with how much work the child still has to do, so no value of it is ever right on a
    /// machine whose speed is not known in advance; enlarging one only buys green runs by making
    /// every genuine hang cost that much more to notice. A silence budget does not grow with the
    /// work, because a starved machine delivers the same bytes with the same content, only further
    /// apart. It is a single judgement, and only one: **how long may a live process be denied the
    /// CPU before we are entitled to call it dead?**
    ///
    /// Thirty seconds is that judgement, measured rather than guessed. At the condition the flake
    /// was reported under — this host saturated, twenty-four spinners against twenty-four threads —
    /// the child never once fell quiet for as long as five seconds across eight paired runs. At
    /// sixty-four spinners, two and a half times past that, `powershell.exe`'s own startup was
    /// starved past five seconds in every run (`bt-app`'s twin probe, on a ten-second budget, was
    /// starved past ten). Thirty clears that, and thirty seconds is also the entire price of a
    /// genuinely wedged child — paid once, in a suite where these are the only probes that wait on
    /// a live shell at all.
    const PROBE_SILENCE_BUDGET: Duration = Duration::from_secs(30);

    /// The backstop for the one shape [`PROBE_SILENCE_BUDGET`] cannot catch: a child that talks
    /// forever without ever producing what the probe is waiting for. Deliberately far above any
    /// honest cost, because reaching it means a defect and never a busy afternoon.
    const PROBE_CEILING: Duration = Duration::from_secs(180);

    #[cfg(windows)]
    const ORACLE_HISTORY_COMMAND: &str = "echo BTHT";
    #[cfg(windows)]
    const ORACLE_HISTORY_OUTPUT: &[u8] = b"BTHT";

    /// What `BTHOLD` prints on the way in, so that "the child is now held" is something the probe
    /// **reads** rather than something it assumes after a fixed pause.
    ///
    /// Deliberately not the spelling of the command itself: the typed line is echoed back
    /// keystroke by keystroke, so waiting for `BTHOLD` in the output would match the child
    /// repeating the request rather than the child obeying it.
    #[cfg(windows)]
    const ORACLE_HELD_MARKER: &str = "BTHELD";

    /// A hold on the child that the probe opens itself, standing where a clock used to.
    ///
    /// `Start-Sleep -Seconds 2` used to keep the child busy across the resize storm, and that made
    /// the storm a race against the machine. The sleep is not decoration: it is what stops the line
    /// editor drawing a prompt between the resizes, and every row of the evidence gathered
    /// afterwards is about resizes that arrived with nothing to repaint. But the storm's own cost
    /// is thirty-eight paced pumps — a nominal 152ms that, on the loaded host of 2026-08-20,
    /// dilated past two seconds in **4 runs out of 6**: the child woke mid-storm, answered the rest
    /// of it with a redraw, and the probe went on to measure something it does not mean.
    ///
    /// The window the storm needs was never "two seconds". It is "until the storm is finished", and
    /// the storm is the only thing that knows when that is. So the child spins on a file this
    /// process has deliberately not created, and the probe creates it once the last resize is in:
    /// the same child, held for exactly as long as this machine turns out to need, and released by
    /// an event rather than by a guess about how fast the afternoon is.
    #[cfg(windows)]
    struct ProbeLatch {
        path: PathBuf,
    }

    #[cfg(windows)]
    impl ProbeLatch {
        fn new() -> Self {
            let path = bt_testpath::temp_path("bt-probe-latch");
            // The filesystem is the boundary here and a run that was killed between `release` and
            // `drop` really does leave this name behind. An inherited latch is already open, which
            // would let the child out before the storm had started — the exact failure this type
            // exists to remove, arriving silently.
            let _ = std::fs::remove_file(&path);
            Self { path }
        }

        /// The path as a PowerShell single-quoted literal, for embedding in the startup script.
        fn powershell_literal(&self) -> String {
            format!("'{}'", self.path.display().to_string().replace('\'', "''"))
        }

        /// Let the child out of `BTHOLD`.
        fn release(&self) {
            std::fs::write(&self.path, b"").unwrap();
        }
    }

    #[cfg(windows)]
    impl Drop for ProbeLatch {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.path);
        }
    }
    #[cfg(windows)]
    const ORACLE_EDITING_PREFIX: &str = "typed_XXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXXX";
    #[cfg(windows)]
    const ORACLE_POST_RESIZE_INPUT: &str = "Z";

    #[cfg(windows)]
    #[derive(Debug)]
    struct CursorOracleEvidence {
        synchronization_dsr_requests: usize,
        synchronization_replies: String,
        synchronization_output: String,
        typed_cursor: TerminalCursor,
        typed_line: String,
        recalled_cursor: TerminalCursor,
        recalled_line: String,
        cleared_line: String,
        typed_screen: Vec<String>,
        recalled_screen: Vec<String>,
        cleared_screen: Vec<String>,
    }

    struct InteractiveOracle {
        session: TestShell,
        terminal: TerminalAdapter,
        raw_output: Vec<u8>,
        pty_replies: Vec<u8>,
        /// Every cursor-position report this terminal answered, with the grid it was computed
        /// from. Under the sidecar that answer becomes the child's own cursor, so it is evidence
        /// about *us*, not about ConPTY.
        cpr_log: Vec<CprExchange>,
        /// The width the probe last projected onto the local grid, recorded alongside each reply.
        cpr_columns: u16,
    }

    impl InteractiveOracle {
        /// The resize oracle's child: the tall prompt every row of its evidence is addressed
        /// against, plus the `BTHOLD` latch described on [`ProbeLatch`].
        #[cfg(windows)]
        fn spawn_holding(latch: &ProbeLatch) -> Self {
            let startup = format!(
                "function global:prompt {{ Write-Host ('Q' * 110); (('P' * 81) + ' ') }}; \
                 function global:BTHOLD {{ Write-Host '{}'; \
                 while (-not (Test-Path -LiteralPath {})) {{ Start-Sleep -Milliseconds 20 }} }}",
                ORACLE_HELD_MARKER,
                latch.powershell_literal()
            );
            Self::spawn_with(&startup, 100, 18)
        }

        /// Same live child, but with a caller-chosen startup script and geometry. Probes that care
        /// about absolute row addressing need a short prompt and a wide start width.
        fn spawn_with(startup: &str, columns: u16, rows: u16) -> Self {
            Self::spawn_shell_with("powershell.exe", startup, columns, rows)
        }

        /// The line editor is the component that caches absolute rows, so which shell hosts it is
        /// part of the probe's subject: `bt-app` seats spawn `pwsh.exe`, whose PSReadLine is not
        /// the 2.0.0 that ships inside Windows PowerShell.
        ///
        /// Started through [`TestShell`]: `-NoProfile`, and history refused before the first
        /// prompt (first in `startup`, or where it carries [`test_shell::HYGIENE`]). The host's
        /// real `$PROFILE` chain was once an option here for the corruption hunt; a test running
        /// the user's own profile is what T-TEST-SHELL-HYGIENE removed, so the reconstructions
        /// are what the probes drive.
        fn spawn_shell_with(shell: &str, startup: &str, columns: u16, rows: u16) -> Self {
            let command = declare_probe_module_path(
                PtyCommand::new(shell)
                    .arg("-NoLogo")
                    .arg("-NoExit")
                    .arg("-Command")
                    .arg(startup),
            );
            let session = TestShell::spawn(command, size(columns, rows)).unwrap();
            let terminal = TerminalAdapter::new(nz32(columns), nz32(rows));
            Self {
                session,
                terminal,
                raw_output: Vec::new(),
                pty_replies: Vec::new(),
                cpr_log: Vec::new(),
                cpr_columns: columns,
            }
        }

        fn pump_once(&mut self) -> bool {
            let bytes = self.session.read_output();
            let had_output = !bytes.is_empty();
            if had_output {
                self.raw_output.extend_from_slice(&bytes);
                self.terminal.feed(&bytes);
            }
            for reply in self.terminal.take_pty_writes() {
                if reply.starts_with(b"\x1b[") && reply.ends_with(b"R") {
                    self.cpr_log.push(CprExchange {
                        reply: escaped(&reply),
                        local_columns: self.cpr_columns,
                        cursor: self.terminal.cursor(),
                    });
                }
                self.pty_replies.extend_from_slice(&reply);
                self.session.reply(&reply).unwrap();
            }
            had_output
        }

        fn pump_for(&mut self, duration: Duration) {
            let deadline = Instant::now() + duration;
            while Instant::now() < deadline {
                self.pump_once();
                std::thread::sleep(Duration::from_millis(2));
            }
            self.pump_once();
        }

        fn pump_until_quiet(&mut self, maximum: Duration) {
            let deadline = Instant::now() + maximum;
            let mut quiet_since = Instant::now();
            while Instant::now() < deadline {
                if self.pump_once() {
                    quiet_since = Instant::now();
                } else if quiet_since.elapsed() >= Duration::from_millis(100) {
                    return;
                }
                std::thread::sleep(Duration::from_millis(2));
            }
            panic!(
                "interactive ConPTY output did not become quiet; current line {:?}, screen {:?}",
                self.current_line(),
                self.terminal.visible_text()
            );
        }

        /// Whether [`ORACLE_POST_RESIZE_INPUT`] is anywhere on the screen — the one character that
        /// tells the edited line apart from the recalled one.
        #[cfg(windows)]
        fn showing_edited_input(&self) -> bool {
            self.terminal
                .visible_text()
                .iter()
                .any(|row| row.contains(ORACLE_POST_RESIZE_INPUT))
        }

        /// Wait until the edited input has appeared on the child's screen, or gone from it, and
        /// then let the redraw finish.
        ///
        /// This stands where a flat 300ms pause used to, before each of the three screens the
        /// resize evidence is read from — the last place on that path where a busy host could
        /// change what the probe **measures** rather than merely how long it takes. Sampled early,
        /// the screen holds a half-drawn echo, and the outcome assertions then fail on a difference
        /// that belongs to the machine and not to ConPTY.
        ///
        /// Waiting for the child to fall quiet was tried first and is not enough: the committed
        /// ConPTY resize just above is still repainting when the input is written, so "the child
        /// said something, then paused" was satisfied by the tail of that repaint, and on a starved
        /// host the pause before the echo even started was longer than the quiet window. What the
        /// child was asked for has to be the thing waited for.
        ///
        /// It is deliberately **weaker than the assertions it precedes**, and that is what keeps it
        /// from begging the question: this asks only whether the edited line has taken the input on
        /// or shed it, while the evidence is about *which row* it landed on, where the cursor
        /// finished, and what became of the rows above — none of which this waits for.
        /// [`ORACLE_POST_RESIZE_INPUT`] is the discriminator because it is the one character that
        /// tells the edited line apart from the recalled one.
        #[cfg(windows)]
        fn wait_for_edited_input(&mut self, present: bool) {
            let started = Instant::now();
            let mut last_output = Instant::now();
            loop {
                if self.pump_once() {
                    last_output = Instant::now();
                }
                let silent_for = last_output.elapsed();
                // Reaching the state once is not the same as settling in it. The line editor
                // redraws the whole line more than once for a single edit, so a screen sampled
                // the instant the character first appears can still be mid-repaint. The state
                // therefore has to survive a pause — the same hundred milliseconds
                // [`pump_until_quiet`](Self::pump_until_quiet) calls quiet — before it is the end
                // of the answer. Expressed as a condition on this loop rather than as a nested
                // wait with a deadline of its own, because a deadline here would be exactly the
                // wall-clock total the rest of this probe just stopped using.
                if silent_for >= Duration::from_millis(100)
                    && self.showing_edited_input() == present
                {
                    return;
                }
                if silent_for >= PROBE_SILENCE_BUDGET || started.elapsed() >= PROBE_CEILING {
                    panic!(
                        "the edited line never settled with {:?} {}: gave up after {:?}, the last \
                         {:?} of it with the child silent; current line {:?}, screen {:?}",
                        ORACLE_POST_RESIZE_INPUT,
                        if present { "on it" } else { "gone from it" },
                        started.elapsed(),
                        silent_for,
                        self.current_line(),
                        self.terminal.visible_text()
                    );
                }
                std::thread::sleep(Duration::from_millis(2));
            }
        }

        /// Pump until the child's cursor line reads `expected`, giving up only once the child has
        /// stopped talking for [`PROBE_SILENCE_BUDGET`] — see there for why this is not a total.
        fn wait_for_current_line(&mut self, expected: &str) {
            let started = Instant::now();
            let mut last_output = Instant::now();
            loop {
                if self.pump_once() {
                    last_output = Instant::now();
                }
                if self.current_line() == expected {
                    return;
                }
                let silent_for = last_output.elapsed();
                if silent_for >= PROBE_SILENCE_BUDGET || started.elapsed() >= PROBE_CEILING {
                    panic!(
                        "gave up waiting for current line {expected:?} after {:?}, the last {:?} \
                         of it with the child silent and {} bytes read in all; {}; got {:?}, \
                         screen {:?}",
                        started.elapsed(),
                        silent_for,
                        self.raw_output.len(),
                        self.session.account(),
                        self.current_line(),
                        self.terminal.visible_text()
                    );
                }
                std::thread::sleep(Duration::from_millis(2));
            }
        }

        /// Pump until `expected` appears in everything the child has written since `start`, on the
        /// same silence budget as [`wait_for_current_line`](Self::wait_for_current_line).
        fn wait_for_output_since(&mut self, start: usize, expected: &[u8]) {
            let started = Instant::now();
            let mut last_output = Instant::now();
            loop {
                if self.pump_once() {
                    last_output = Instant::now();
                }
                if self.raw_output[start..]
                    .windows(expected.len())
                    .any(|window| window == expected)
                {
                    return;
                }
                let silent_for = last_output.elapsed();
                if silent_for >= PROBE_SILENCE_BUDGET || started.elapsed() >= PROBE_CEILING {
                    panic!(
                        "gave up waiting for output marker {:?} after {:?}, the last {:?} of it \
                         with the child silent and {} bytes read since the wait began; {}; \
                         current line {:?}, screen {:?}",
                        String::from_utf8_lossy(expected),
                        started.elapsed(),
                        silent_for,
                        self.raw_output.len() - start,
                        self.session.account(),
                        self.current_line(),
                        self.terminal.visible_text()
                    );
                }
                std::thread::sleep(Duration::from_millis(2));
            }
        }

        fn current_line(&self) -> String {
            let cursor = self.terminal.cursor();
            self.terminal
                .visible_text()
                .get(cursor.row as usize)
                .cloned()
                .unwrap_or_default()
        }

        #[cfg(windows)]
        fn current_prompt_text(&self) -> String {
            let cursor_row = self.terminal.cursor().row as usize;
            let rows = self.terminal.visible_text();
            let prompt_row = (0..=cursor_row)
                .rev()
                .find(|row| rows[*row].starts_with(ORACLE_EMPTY_PROMPT_LINE));
            prompt_row
                .map(|start| rows[start..=cursor_row].concat())
                .unwrap_or_default()
        }

        fn write_line(&mut self, command: &str) {
            self.session.write(command.as_bytes()).unwrap();
            self.session.write(b"\r").unwrap();
        }

        fn resize_terminal(&mut self, columns: u16, rows: u16) {
            self.terminal.resize(nz32(columns), nz32(rows));
        }

        fn resize_conpty(&mut self, columns: u16, rows: u16) {
            self.session.resize(size(columns, rows)).unwrap();
        }

        /// The naive staging: resize the local grid and the pseudoconsole and nothing else.
        ///
        /// This is deliberately *not* what the application does, and the difference is the whole
        /// point of stages (F)–(H). Without a resize transaction there is no vendor reconcile, so
        /// the bottom-anchored grid keeps every row the reflow added out of the viewport while
        /// conhost keeps them in it — and the two disagree about which absolute row the prompt is
        /// on. Use `begin_resize_transaction` + `reconcile_resize_transaction_to_viewport` to
        /// reproduce the product; use this only to show what that reconcile is buying.
        fn resize_both(&mut self, columns: u16, rows: u16) {
            self.resize_terminal(columns, rows);
            self.resize_conpty(columns, rows);
        }

        /// Ask the child to read conhost's own text buffer, viewport origin and cursor back to us
        /// (`BTDUMP` is installed by the probe's startup script). On the pinned sidecar this is the
        /// only way to see what a resize did to rows already on screen, because it repaints
        /// nothing; on the inbox implementation it is the independent check that its repaint told
        /// us the truth.
        fn probe_buffer_dump(&mut self, stage: &str, rows: u16) {
            let start = self.raw_output.len();
            self.write_line(&format!("BTDUMP {rows}"));
            self.wait_for_output_since(start, b"BTDUMPEND");
            self.pump_until_quiet(Duration::from_secs(10));
            self.wait_for_current_line("BTP>");
            let emitted = String::from_utf8_lossy(&self.raw_output[start..]).into_owned();
            let dump = emitted
                .rsplit("BTDUMPBEGIN")
                .next()
                .and_then(|tail| tail.split("BTDUMPEND").next())
                .map(|body| body.replace(['\r', '\n'], ""))
                .unwrap_or_default();
            eprintln!("BT_CONPTY_NARROW_PROBE stage={stage}-dump{dump}");
        }
    }

    fn size(columns: u16, rows: u16) -> PtySize {
        PtySize::cells(
            NonZeroU16::new(columns).unwrap(),
            NonZeroU16::new(rows).unwrap(),
        )
    }

    fn no_wake() -> OutputWake {
        Arc::new(|| {})
    }

    fn nz32(value: u16) -> NonZeroU32 {
        NonZeroU32::new(u32::from(value)).unwrap()
    }

    /// `BT_PSREADLINE_MODULE_PATH` names the `PSModulePath` the probed shell starts with, so a
    /// probe can say which PSReadLine it is measuring instead of measuring whichever one happens
    /// to be installed on the machine running it.
    ///
    /// It has to be a declaration on the command rather than an exported variable, and that is the
    /// whole reason it exists: `portable_pty`'s `CommandBuilder` seeds a spawn from this process's
    /// environment and then overlays every variable the machine or user registry defines *from the
    /// registry*, discarding the inherited value, and `PSModulePath` is one of those on a stock
    /// Windows install. Exporting it changes nothing here and says nothing, which is the worst
    /// shape a probe's lever can have — an A/B where both arms silently read the same module and
    /// agree. An explicit declaration outranks the rebuilt value.
    ///
    /// **That sentence is about the spawned child and only about it**, and it was read too widely
    /// once: a run of flaky afternoons was blamed on `PSModulePath` leaking into these probes, and
    /// the interleaved experiment of 2026-08-20 found no such leak — sixteen paired runs, arms
    /// indistinguishable, at rest and under load alike (`docs/DESIGN.md`). Where the variable did
    /// bite was one level up, in `build.rs`, while that launched **Windows PowerShell 5.1** as an
    /// ordinary child process, with no registry rebuild in front of it: a caller running under
    /// PowerShell 7 handed 5.1 a module path whose first entries were 7's, and 5.1 could not
    /// autoload its own `Microsoft.PowerShell.Utility`. The build script unpacks the sidecar in
    /// Rust now and starts no shell at all (`docs/DESIGN.md`, 2026-09-26).
    fn declare_probe_module_path(command: PtyCommand) -> PtyCommand {
        // Set-but-empty is unset (the rule every `BT_` door is read with): declaring
        // `PSModulePath=` would hand the child a module path that finds nothing,
        // which is a stronger statement than the one a cleared variable makes.
        match std::env::var("BT_PSREADLINE_MODULE_PATH") {
            Ok(module_path) if !module_path.is_empty() => command.env("PSModulePath", module_path),
            _ => command,
        }
    }

    #[cfg(windows)]
    fn run_resize_cursor_oracle() -> CursorOracleEvidence {
        let latch = ProbeLatch::new();
        let mut oracle = InteractiveOracle::spawn_holding(&latch);
        oracle.wait_for_current_line(ORACLE_EMPTY_PROMPT_LINE);
        let flood_start = oracle.raw_output.len();
        oracle.write_line(
            "1..80 | ForEach-Object { Write-Output ('BT_FILL_{0:D3}_XXXXXXXXXXXXXXXXXXXXXXXX' -f $_) }",
        );
        oracle.wait_for_output_since(flood_start, b"BT_FILL_080_XXXXXXXXXXXXXXXXXXXXXXXX");
        oracle.pump_until_quiet(Duration::from_secs(3));
        oracle.wait_for_current_line(ORACLE_EMPTY_PROMPT_LINE);
        let synchronization_output_start = oracle.raw_output.len();
        let synchronization_reply_start = oracle.pty_replies.len();
        // Wait for the child to say it is held, rather than pausing and assuming so. The pause
        // this replaces was 100ms, and on a loaded host that was not always long enough for the
        // request to be echoed, submitted and started: the storm then ran against a child still
        // sitting at its prompt, and every resize in it was answered by the redraw the hold exists
        // to prevent. Two clocks stood between this write and the first resize — this pause and the
        // `Start-Sleep` that [`ProbeLatch`] replaced — and neither of them was ever measuring the
        // thing it was standing in for.
        oracle.write_line("BTHOLD");
        oracle.wait_for_output_since(synchronization_output_start, ORACLE_HELD_MARKER.as_bytes());
        let prior_resize_storm = [
            (101, 19),
            (109, 21),
            (118, 23),
            (124, 24),
            (123, 23),
            (99, 19),
            (62, 12),
            (53, 10),
            (52, 10),
            (61, 12),
            (89, 17),
            (96, 18),
            (86, 15),
            (42, 8),
            (29, 7),
            (32, 7),
            (65, 12),
            (83, 15),
            (85, 15),
            (71, 13),
            (26, 6),
            (20, 5),
            (37, 8),
            (98, 17),
            (99, 17),
            (57, 10),
            (23, 6),
            (26, 7),
            (77, 14),
            (104, 17),
            (90, 16),
            (61, 12),
            (40, 9),
            (46, 10),
            (82, 17),
            (114, 22),
            (118, 23),
            (119, 23),
        ];
        oracle.terminal.begin_resize_transaction();
        for (columns, rows) in prior_resize_storm {
            oracle.resize_terminal(columns, rows);
            oracle.pump_for(Duration::from_millis(4));
        }
        // The storm is only the storm this probe means if every resize in it landed with no prompt
        // to repaint, so the precondition [`ProbeLatch`] exists to hold is checked rather than
        // assumed — and checked *here*, where it is still recognisable, instead of surfacing three
        // screens later as evidence nobody can read.
        assert_ne!(
            oracle.current_line(),
            ORACLE_EMPTY_PROMPT_LINE,
            "the child left BTHOLD before the storm was over, so the resizes below were answered \
             by a prompt redraw; the latch is the only thing that ends that wait, so this is a \
             broken latch and not a slow machine. Screen {:?}",
            oracle.terminal.visible_text()
        );
        oracle.resize_conpty(119, 23);
        oracle.terminal.reconcile_resize_transaction_to_viewport();
        // The last resize is in; the child may have its prompt back now.
        latch.release();
        oracle.pump_for(Duration::from_millis(500));
        oracle.pump_until_quiet(Duration::from_secs(3));
        oracle.terminal.finish_resize_transaction();
        oracle.wait_for_current_line(ORACLE_EMPTY_PROMPT_LINE);
        oracle.write_line("Clear-Host");
        oracle.pump_until_quiet(Duration::from_secs(3));
        oracle.wait_for_current_line(ORACLE_EMPTY_PROMPT_LINE);

        let history_start = oracle.raw_output.len();
        oracle.write_line(ORACLE_HISTORY_COMMAND);
        oracle.wait_for_output_since(history_start, ORACLE_HISTORY_OUTPUT);
        oracle.pump_until_quiet(Duration::from_secs(3));
        oracle.wait_for_current_line(ORACLE_EMPTY_PROMPT_LINE);

        let resize_storm = [
            (111, 20),
            (46, 7),
            (12, 1),
            (13, 2),
            (28, 7),
            (71, 15),
            (79, 16),
            (66, 14),
            (22, 7),
            (18, 6),
            (42, 12),
            (98, 21),
            (60, 14),
            (16, 6),
            (27, 9),
            (79, 17),
            (89, 19),
            (85, 18),
            (25, 7),
            (19, 7),
            (51, 11),
            (90, 16),
            (53, 11),
            (11, 5),
            (42, 10),
            (86, 15),
            (85, 15),
            (49, 10),
            (31, 8),
            (64, 13),
            (104, 18),
            (99, 17),
            (46, 10),
            (38, 9),
            (59, 14),
            (117, 21),
            (118, 21),
            (72, 13),
            (33, 9),
            (39, 10),
            (79, 18),
            (92, 20),
            (95, 20),
            (96, 20),
        ];
        for (final_columns, final_rows) in [(96, 20)] {
            oracle.terminal.begin_resize_transaction();
            for (columns, rows) in resize_storm {
                oracle.resize_terminal(columns, rows);
                oracle.pump_for(Duration::from_millis(4));
            }
            oracle.resize_terminal(final_columns, final_rows);
            oracle.resize_conpty(final_columns, final_rows);
            oracle.terminal.reconcile_resize_transaction_to_viewport();
            oracle.terminal.finish_resize_transaction();
        }

        oracle
            .session
            .write(format!("{ORACLE_EDITING_PREFIX}{ORACLE_POST_RESIZE_INPUT}").as_bytes())
            .unwrap();
        oracle.wait_for_edited_input(true);
        let typed_cursor = oracle.terminal.cursor();
        let typed_line = oracle.current_prompt_text();
        let typed_screen = oracle.terminal.visible_text();

        // History recall replaces the edited line, so the input character leaves the screen.
        oracle.session.write(b"\x1b[A").unwrap();
        oracle.wait_for_edited_input(false);
        let recalled_cursor = oracle.terminal.cursor();
        let recalled_line = oracle.current_prompt_text();
        let recalled_screen = oracle.terminal.visible_text();

        // And stepping back down restores it.
        oracle.session.write(b"\x1b[B").unwrap();
        oracle.wait_for_edited_input(true);
        let cleared_line = oracle.current_prompt_text();
        let cleared_screen = oracle.terminal.visible_text();
        let synchronization_dsr_requests = oracle.raw_output[synchronization_output_start..]
            .windows(b"\x1b[6n".len())
            .filter(|window| *window == b"\x1b[6n")
            .count();
        let synchronization_replies =
            String::from_utf8_lossy(&oracle.pty_replies[synchronization_reply_start..])
                .escape_debug()
                .collect();
        let synchronization_output =
            String::from_utf8_lossy(&oracle.raw_output[synchronization_output_start..])
                .escape_debug()
                .collect();

        CursorOracleEvidence {
            synchronization_dsr_requests,
            synchronization_replies,
            synchronization_output,
            typed_cursor,
            typed_line,
            recalled_cursor,
            recalled_line,
            cleared_line,
            typed_screen,
            recalled_screen,
            cleared_screen,
        }
    }

    fn environment_value<'a>(
        environment: &'a [(OsString, OsString)],
        key: &str,
    ) -> Option<&'a std::ffi::OsStr> {
        environment
            .iter()
            .find(|(candidate, _)| environment_key_eq(candidate, OsStr::new(key)))
            .map(|(_, value)| value.as_os_str())
    }

    #[test]
    fn powershell_declares_truecolor_environment_by_default() {
        let command = PtyCommand::powershell();
        assert!(command.strips_inherited_no_color());
        let environment = command.resolved_environment_layers().0;
        assert_eq!(
            environment_value(&environment, "TERM_PROGRAM"),
            Some(std::ffi::OsStr::new("Folio"))
        );
        assert_eq!(
            environment_value(&environment, "TERM_PROGRAM_VERSION"),
            Some(std::ffi::OsStr::new(env!("CARGO_PKG_VERSION")))
        );
        assert_eq!(
            environment_value(&environment, "COLORTERM"),
            Some(std::ffi::OsStr::new("truecolor"))
        );
        assert_eq!(
            environment_value(&environment, "TERM"),
            Some(std::ffi::OsStr::new("xterm-256color"))
        );
    }

    #[test]
    fn plain_command_declares_terminal_identity_but_no_color_capability() {
        let command = PtyCommand::new("some-tool.exe");
        assert!(!command.strips_inherited_no_color());
        let environment = command.resolved_environment_layers().0;
        assert_eq!(
            environment_value(&environment, "TERM_PROGRAM"),
            Some(std::ffi::OsStr::new("Folio"))
        );
        assert_eq!(
            environment_value(&environment, "TERM_PROGRAM_VERSION"),
            Some(std::ffi::OsStr::new(env!("CARGO_PKG_VERSION")))
        );
        assert_eq!(environment_value(&environment, "COLORTERM"), None);
        assert_eq!(environment_value(&environment, "TERM"), None);
    }

    #[test]
    fn explicit_environment_overrides_default_terminal_and_color_declarations() {
        let colorterm_key = if cfg!(windows) {
            "colorterm"
        } else {
            "COLORTERM"
        };
        let term_program_key = if cfg!(windows) {
            "term_program"
        } else {
            "TERM_PROGRAM"
        };
        let environment = PtyCommand::powershell()
            .env(colorterm_key, "24bit")
            .env("TERM", "better-terminal")
            .env(term_program_key, "UserTerminal")
            .env("TERM_PROGRAM_VERSION", "user-version")
            .resolved_environment_layers()
            .0;
        assert_eq!(
            environment_value(&environment, "TERM_PROGRAM"),
            Some(std::ffi::OsStr::new("UserTerminal"))
        );
        assert_eq!(
            environment_value(&environment, "TERM_PROGRAM_VERSION"),
            Some(std::ffi::OsStr::new("user-version"))
        );
        assert_eq!(
            environment_value(&environment, "COLORTERM"),
            Some(std::ffi::OsStr::new("24bit"))
        );
        assert_eq!(
            environment_value(&environment, "TERM"),
            Some(std::ffi::OsStr::new("better-terminal"))
        );
    }

    #[test]
    fn command_no_color_opts_out_while_inherited_is_stripped() {
        // An inherited NO_COLOR no longer suppresses the declarations: it is stripped at spawn
        // and the color-capable shell is declared regardless.
        let interactive = PtyCommand::powershell();
        assert!(interactive.strips_inherited_no_color());
        assert_eq!(
            environment_value(&interactive.resolved_environment_layers().0, "COLORTERM"),
            Some(std::ffi::OsStr::new("truecolor"))
        );

        // An explicit command-level NO_COLOR is a genuine opt-out: nothing is stripped, no
        // declarations are added, and the value passes through to the child unchanged.
        let no_color_key = if cfg!(windows) {
            "no_color"
        } else {
            "NO_COLOR"
        };
        let command_opt_out = PtyCommand::powershell().env(no_color_key, "1");
        assert!(!command_opt_out.strips_inherited_no_color());
        let environment = command_opt_out.resolved_environment_layers().0;
        assert_eq!(environment_value(&environment, "COLORTERM"), None);
        assert_eq!(environment_value(&environment, "TERM"), None);
        assert_eq!(
            environment_value(&environment, "NO_COLOR"),
            Some(std::ffi::OsStr::new("1"))
        );
    }

    #[test]
    fn input_dump_unset_does_not_open_files_or_construct_a_clock() {
        let (output, input) = PtyDump::from_paths(
            None,
            None,
            || panic!("disabled dumps must not even construct their clock"),
            &mut |line| panic!("nothing to say: {line}"),
        );
        assert!(output.is_none());
        assert!(input.is_none());
    }

    /// RED (mutation: a recording that cannot be opened fails the pane's spawn, the 0.4.7 road —
    /// `from_paths` handing the open's error back) — **a debugging switch naming a folder that is
    /// not there says so and records nothing** (G-SWEEP-048): one line per recording, naming
    /// its variable and its file, and the pane is made without them.
    #[test]
    fn a_dump_that_cannot_be_opened_is_said_and_left_out() {
        let missing = bt_testpath::temp_path("bt-dump-没有这个文件夹").join("recording.bin");
        let mut said = Vec::new();
        let (output, input) = PtyDump::from_paths(
            Some(missing.clone()),
            Some(missing.clone()),
            || (Instant::now(), 1),
            &mut |line| said.push(line.to_owned()),
        );
        assert!(output.is_none() && input.is_none());
        assert_eq!(said.len(), 2, "{said:?}");
        assert!(said[0].starts_with("BT_PTY_DUMP: ") && said[0].contains("没有这个文件夹"));
        assert!(said[1].starts_with("BT_PTY_INPUT_DUMP: "), "{said:?}");
        assert!(
            said.iter()
                .all(|line| line.ends_with("this pane is not recorded"))
        );
    }

    #[test]
    fn input_dump_and_output_share_one_pane_and_clock() {
        let path = bt_testpath::temp_path("bt-input-clock");
        let origin = Instant::now();
        let (output, input) = PtyDump::from_paths(
            Some(path.clone()),
            Some(path),
            || (origin, 9876),
            &mut |line| panic!("both open: {line}"),
        );
        let mut output = output.unwrap();
        let mut input = input.unwrap();
        assert_eq!(output.started, origin);
        assert_eq!(input.started, origin);
        assert_eq!(output.ordinal, input.ordinal);
        assert_ne!(output.path, input.path);
        for dump in [&mut output, &mut input] {
            assert!(
                std::fs::read_to_string(pty_dump_chunks_path(&dump.path))
                    .unwrap()
                    .contains("started_unix_ms=9876")
            );
            dump.finish().unwrap();
            std::fs::remove_file(&dump.path).unwrap();
            std::fs::remove_file(pty_dump_chunks_path(&dump.path)).unwrap();
        }
    }

    #[test]
    fn input_dump_off_write_path_has_only_the_option_gate() {
        let index = Index::of_package("bt-pty");
        let body = index
            .body_of(&ItemQuery::method("PtySession", "write_with_reason"))
            .unwrap_or_else(|failure| panic!("{failure}"));
        let (ordinary, enabled) = body
            .split_once("if let Some(dump) = &self.input_dump {")
            .unwrap();
        assert!(ordinary.contains("self.input.try_push(bytes)?;"));
        for work in [
            "elapsed()",
            "lock()",
            "write_input_at",
            "String::",
            "format!",
            "var_os",
        ] {
            assert!(
                !ordinary.contains(work),
                "disabled input dump performed {work}"
            );
        }
        assert!(enabled.contains("dump.write_input_at(bytes, reason, elapsed_us)"));
        let disabled_tail = enabled.rsplit_once("\n        }").unwrap().1.trim();
        assert_eq!(disabled_tail.trim_end_matches('}').trim(), "Ok(())");
    }

    #[test]
    fn input_dump_is_reached_by_labelled_and_plain_session_writes() {
        let path = bt_testpath::temp_path("bt-input-writes");
        let dump = PtyDump::create_at(&path, 3, Instant::now(), 1234).unwrap();
        // No process or pipe: exercise the product queue and recording door with synthetic bytes.
        let session = PtySession {
            master: None,
            child: None,
            born_at: Instant::now(),
            exited: None,
            output: Arc::new(OutputRing::new(NonZeroUsize::new(32).unwrap())),
            input: Arc::new(InputRing::new(NonZeroUsize::new(32).unwrap())),
            reader: None,
            writer: None,
            conpty_source: conpty_source(),
            dump: None,
            input_dump: Some(Mutex::new(dump)),
            shell_fallback: None,
            birth_fallback: None,
        };
        session.write_with_reason(b"a", "keyboard input").unwrap();
        session.write(b"b").unwrap();
        assert!(matches!(
            session.write_with_reason(&[0; 33], "too large"),
            Err(PtyError::InputRefused { .. })
        ));
        assert_eq!(std::fs::read(&path).unwrap(), b"ab");
        let manifest = std::fs::read_to_string(pty_dump_chunks_path(&path)).unwrap();
        let lines: Vec<_> = manifest
            .lines()
            .filter(|line| !line.starts_with('#'))
            .collect();
        assert_eq!(lines.len(), 2);
        for (line, expected) in lines.iter().zip([
            "1 pane=3 reason=\"keyboard input\" hex=61",
            "1 pane=3 reason=\"unlabelled input\" hex=62",
        ]) {
            assert!(line.ends_with(expected));
            assert!(
                line.split_whitespace()
                    .nth(1)
                    .unwrap()
                    .parse::<u64>()
                    .is_ok()
            );
        }
        let mut session = session;
        session.take_apart().unwrap();
        assert!(
            std::fs::read_to_string(pty_dump_chunks_path(&path))
                .unwrap()
                .contains("# END chunks=2 bytes=2")
        );
        std::fs::remove_file(&path).unwrap();
        std::fs::remove_file(pty_dump_chunks_path(&path)).unwrap();
    }

    #[test]
    fn input_dump_records_each_write_with_time_pane_reason_and_exact_bytes() {
        let path = bt_testpath::temp_path("bt-input-dump");
        let mut dump = PtyDump::create_at(&path, 17, Instant::now(), 1234).unwrap();
        dump.write_input_at(b"a\r\n\0\xff", "keyboard input", 42)
            .unwrap();
        dump.write_input_at(b"\x1b[O", "terminal protocol reply", 43)
            .unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"a\r\n\0\xff\x1b[O");
        let manifest = std::fs::read_to_string(pty_dump_chunks_path(&path)).unwrap();
        let lines: Vec<_> = manifest
            .lines()
            .filter(|line| !line.starts_with('#'))
            .collect();
        assert_eq!(
            lines,
            [
                "0 42 5 pane=17 reason=\"keyboard input\" hex=610d0a00ff",
                "1 43 3 pane=17 reason=\"terminal protocol reply\" hex=1b5b4f",
            ]
        );
        assert!(manifest.contains("started_unix_ms=1234"));
        dump.finish().unwrap();
        drop(dump);
        // The publisher owns cloned handles briefly; files permit deletion while open.
        std::fs::remove_file(&path).unwrap();
        std::fs::remove_file(pty_dump_chunks_path(&path)).unwrap();
    }

    #[test]
    fn pty_dump_is_an_exact_byte_sidecar_with_replayable_chunk_metadata() {
        let path =
            std::env::temp_dir().join(format!("{}.vt", bt_testpath::unique_name("bt-pty-dump")));
        let chunks_path = pty_dump_chunks_path(&path);
        let dump = PtyDump::create(&path, 0).unwrap();
        let ring = OutputRing::new(NonZeroUsize::new(64).unwrap());
        let mut reader = std::io::Cursor::new(b"first\x1b[2Jsecond".to_vec());

        read_pty_output(
            &mut reader,
            &ring,
            &no_wake(),
            Some(Arc::new(Mutex::new(dump))),
        );

        assert_eq!(
            ring.try_pop(NonZeroUsize::new(64).unwrap()),
            b"first\x1b[2Jsecond"
        );
        assert_eq!(std::fs::read(&path).unwrap(), b"first\x1b[2Jsecond");
        let manifest = std::fs::read_to_string(&chunks_path).unwrap();
        let record = manifest
            .lines()
            .find(|line| !line.starts_with('#'))
            .unwrap()
            .split_ascii_whitespace()
            .collect::<Vec<_>>();
        assert_eq!(record[0], "0");
        assert_eq!(record[2], b"first\x1b[2Jsecond".len().to_string());

        std::fs::remove_file(path).unwrap();
        std::fs::remove_file(chunks_path).unwrap();
    }

    /// A run has as many recordings as it has panes, and they may not be the same file.
    ///
    /// The named path is the first recording's, so every probe that replays `$BT_PTY_DUMP` keeps
    /// reading what it always read; the second pane of the same run gets a name beside it.
    #[test]
    fn the_second_recording_of_a_run_takes_a_name_of_its_own() {
        let base = std::env::temp_dir().join("bt-pty-dump-naming.vt");
        let beside = |suffix: &str| {
            let mut name = base.as_os_str().to_os_string();
            name.push(suffix);
            PathBuf::from(name)
        };

        assert_eq!(pty_dump_session_path(&base, 0), base);
        assert_eq!(pty_dump_session_path(&base, 1), beside(".2"));
        assert_eq!(pty_dump_session_path(&base, 7), beside(".8"));
    }

    /// The defect this is here for: `BT_PTY_DUMP` is one path, every `PtySession::spawn` opened it
    /// with a truncating create, and so the moment a run's second pane started, the first pane's
    /// recording was cut to nothing under a reader that went on writing past the hole.
    #[test]
    fn a_second_recording_does_not_truncate_the_first_ones_file() {
        let base = std::env::temp_dir().join(format!(
            "{}.vt",
            bt_testpath::unique_name("bt-pty-two-panes")
        ));

        let first = PtyDump::open(&base).unwrap();
        let second = PtyDump::open(&base).unwrap();
        let (first_path, second_path) = (first.path().to_path_buf(), second.path().to_path_buf());
        assert_ne!(first_path, second_path);

        let ring = OutputRing::new(NonZeroUsize::new(64).unwrap());
        read_pty_output(
            &mut std::io::Cursor::new(b"FIRST-PANE".to_vec()),
            &ring,
            &no_wake(),
            Some(Arc::new(Mutex::new(first))),
        );
        let _ = ring.try_pop(NonZeroUsize::new(64).unwrap());
        read_pty_output(
            &mut std::io::Cursor::new(b"SECOND-PANE".to_vec()),
            &ring,
            &no_wake(),
            Some(Arc::new(Mutex::new(second))),
        );

        assert_eq!(std::fs::read(&first_path).unwrap(), b"FIRST-PANE");
        assert_eq!(std::fs::read(&second_path).unwrap(), b"SECOND-PANE");

        for path in [first_path, second_path] {
            std::fs::remove_file(pty_dump_chunks_path(&path)).unwrap();
            std::fs::remove_file(path).unwrap();
        }
    }

    /// The marker a recording test sets on the copy of this test binary that starts its panes: the
    /// folder that test owns. Only that test's child half reads it.
    const RECORDING_TEST_CHILD: &str = "BT_PTY_RECORDING_TEST_CHILD";

    /// Run `selector` — the calling test — again in a copy of this binary of its own, with
    /// `BT_PTY_DUMP` and `BT_PTY_INPUT_DUMP` **set** to files in `folder`, the way a shell that a
    /// diagnosis left them in would hand them on; the child half is told `folder` through
    /// [`RECORDING_TEST_CHILD`]. A process of its own because the environment is the process's, a
    /// test may not write it (`set_var` races every other test of the binary), and the recording
    /// ordinal is the process's too, so the child's first recording is its ordinal 0.
    fn in_a_child_with_the_dump_variables_set(selector: &str, folder: &Path) {
        let listing = bt_platform::quiet_command(std::env::current_exe().unwrap())
            .args(["--exact", selector, "--list"])
            .output()
            .expect("the harness can list its own tests");
        let listed = String::from_utf8_lossy(&listing.stdout);
        let named: Vec<&str> = listed
            .lines()
            .filter_map(|line| line.trim_end().strip_suffix(": test"))
            .collect();
        assert_eq!(
            named,
            [selector],
            "the child selector names one test: {listed}"
        );
        let child = bt_platform::quiet_command(std::env::current_exe().unwrap())
            .args(["--exact", selector, "--nocapture", "--test-threads=1"])
            .env(PTY_DUMP_ENV, folder.join("environment-output.vt"))
            .env(PTY_INPUT_DUMP_ENV, folder.join("environment-input.vt"))
            .env(RECORDING_TEST_CHILD, folder)
            .output()
            .expect("the child half starts");
        assert!(
            child.status.success(),
            "the child half failed: {}\n{}",
            String::from_utf8_lossy(&child.stdout),
            String::from_utf8_lossy(&child.stderr)
        );
    }

    /// Every file in `folder`, by name, sorted.
    fn files_in(folder: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(folder)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    /// RED (T-DIAGNOSTIC-DOORS-AT-THE-ENTRY; before it, `PtySession::spawn` read `BT_PTY_DUMP`
    /// and `BT_PTY_INPUT_DUMP` itself and this child left `environment-output.vt`,
    /// `environment-output.vt.chunks`, `environment-input.vt.in` and its `.chunks` in the folder)
    /// — **a real pane nobody asked to record records nothing, whatever the environment says.**
    /// The child starts a real shell with both variables set to files of this test's folder and
    /// no request; the folder stays empty.
    #[test]
    fn a_real_pane_nobody_asked_to_record_records_nothing_whatever_the_environment_says() {
        const SELECTOR: &str = "tests::a_real_pane_nobody_asked_to_record_records_nothing_whatever_the_environment_says";
        if let Some(folder) = std::env::var_os(RECORDING_TEST_CHILD) {
            assert!(Path::new(&folder).is_dir());
            let mut shell = TestShell::spawn_default(size(40, 8)).expect("a real shell");
            shell.shutdown().expect("the shell shuts down");
            return;
        }
        let folder = bt_testpath::temp_path("bt-pty-unasked");
        std::fs::create_dir_all(&folder).unwrap();
        in_a_child_with_the_dump_variables_set(SELECTOR, &folder);
        assert_eq!(files_in(&folder), Vec::<String>::new());
        std::fs::remove_dir_all(&folder).unwrap();
    }

    /// RED (mutation: drop `.recorded(recording.clone())` from `spawn_interactive_with`'s first
    /// attempt, or have `PtySession::spawn` open its dumps from `PtyRecording::none()` — the
    /// folder holds no `asked.vt`) — **a real pane asked to record records to the files it was
    /// handed, a second one beside the first as `.2`, and the environment's files stay absent.**
    /// The naming (`pty_dump_session_path`) and the manifest are the ones a recording always had.
    #[test]
    fn a_real_pane_asked_to_record_records_to_its_own_files_and_the_second_takes_dot_two() {
        const SELECTOR: &str = "tests::a_real_pane_asked_to_record_records_to_its_own_files_and_the_second_takes_dot_two";
        if let Some(folder) = std::env::var_os(RECORDING_TEST_CHILD) {
            let folder = PathBuf::from(folder);
            let recording = PtyRecording::new(
                Some(folder.join("asked.vt")),
                Some(folder.join("asked-input.vt")),
            );
            for _ in 0..2 {
                let mut shell = TestShell::spawn_default_recorded(size(40, 8), &recording)
                    .expect("a real shell");
                shell.shutdown().expect("the shell shuts down");
            }
            return;
        }
        let folder = bt_testpath::temp_path("bt-pty-asked");
        std::fs::create_dir_all(&folder).unwrap();
        in_a_child_with_the_dump_variables_set(SELECTOR, &folder);
        assert_eq!(
            files_in(&folder),
            [
                "asked-input.vt.in",
                "asked-input.vt.in.2",
                "asked-input.vt.in.2.chunks",
                "asked-input.vt.in.chunks",
                "asked.vt",
                "asked.vt.2",
                "asked.vt.2.chunks",
                "asked.vt.chunks",
            ]
        );
        for (manifest, ordinal) in [("asked.vt.chunks", 0), ("asked.vt.2.chunks", 1)] {
            let manifest = std::fs::read_to_string(folder.join(manifest)).unwrap();
            assert!(
                manifest.contains(&format!("# SESSION ordinal={ordinal} ")),
                "{manifest}"
            );
        }
        std::fs::remove_dir_all(&folder).unwrap();
    }

    /// A recording that caught nothing is a legal outcome — a pane nobody typed in, a shell that
    /// never printed. What it may not be is *indistinguishable from a recording that never ran*,
    /// which is what a bare zero-byte file was. The byte file stays byte-exact (it is replay
    /// input), so the manifest beside it is where the recording says whose it was and when it
    /// began, and says out loud that it reached the end of the stream with nothing in hand.
    #[test]
    fn a_recording_that_caught_nothing_still_says_whose_it_was() {
        let base = bt_testpath::temp_path("bt-pty-silent").with_extension("vt");

        let dump = PtyDump::open(&base).unwrap();
        let path = dump.path().to_path_buf();
        let chunks_path = pty_dump_chunks_path(&path);
        read_pty_output(
            &mut std::io::Cursor::new(Vec::new()),
            &OutputRing::new(NonZeroUsize::new(64).unwrap()),
            &no_wake(),
            Some(Arc::new(Mutex::new(dump))),
        );

        assert!(std::fs::read(&path).unwrap().is_empty());
        let manifest = std::fs::read_to_string(&chunks_path).unwrap();
        let session = manifest
            .lines()
            .find(|line| line.starts_with("# SESSION "))
            .unwrap_or_else(|| panic!("the manifest names no session: {manifest}"));
        assert!(
            session.contains(&format!("pid={}", std::process::id())),
            "the session line does not say which process recorded it: {session}"
        );
        assert!(
            session.contains("started_unix_ms="),
            "the session line does not say when the recording began: {session}"
        );
        assert!(
            manifest
                .lines()
                .any(|line| line.starts_with("# END ") && line.contains("bytes=0")),
            "a stream that ended with nothing in it did not say so: {manifest}"
        );

        std::fs::remove_file(chunks_path).unwrap();
        std::fs::remove_file(path).unwrap();
    }

    /// Windows: the child is `powershell.exe` running `cmd.exe /D /C set`, which is how the
    /// declared environment is read back out of a real spawn. `core-linux` runs the rest of this
    /// suite and cannot run this one; the `conpty` job is where it lives.
    #[cfg(windows)]
    #[test]
    fn real_conpty_child_receives_color_environment_even_under_inherited_no_color() {
        // The terminal strips an inherited NO_COLOR, so this holds regardless of the host's own
        // NO_COLOR (this dev host and many CI runners export NO_COLOR=1) — the child must still
        // come up color-capable and must not see the inherited opt-out.
        let command = PtyCommand::powershell()
            .arg("-NoProfile")
            .arg("-Command")
            .arg("cmd.exe /D /C set");
        let mut session = TestShell::spawn(command, size(80, 20)).unwrap();
        let deadline = Instant::now() + Duration::from_secs(15);
        let mut output = Vec::new();
        let mut child_exited = false;
        while Instant::now() < deadline {
            output.extend(session.read_output());
            child_exited |= session.try_wait().unwrap().is_some();
            if child_exited && session.output_is_drained() {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        output.extend(session.read_output());
        session.shutdown().unwrap();
        // The output is the child's whole environment: a failure says which line is missing and
        // never prints the output.
        let output = String::from_utf8_lossy(&output);
        assert!(
            output
                .lines()
                .any(|line| line.trim() == "COLORTERM=truecolor"),
            "child environment did not contain COLORTERM=truecolor"
        );
        assert!(
            output
                .lines()
                .any(|line| line.trim() == "TERM=xterm-256color"),
            "child environment did not contain TERM=xterm-256color"
        );
        assert!(
            output
                .lines()
                .any(|line| line.trim() == "TERM_PROGRAM=Folio"),
            "child environment did not contain TERM_PROGRAM=Folio"
        );
        let expected_version = format!("TERM_PROGRAM_VERSION={}", env!("CARGO_PKG_VERSION"));
        assert!(
            output.lines().any(|line| line.trim() == expected_version),
            "child environment did not contain {expected_version}"
        );
        assert!(
            !output.lines().any(|line| line
                .trim_start()
                .to_ascii_uppercase()
                .starts_with("NO_COLOR=")),
            "child environment still carried an inherited NO_COLOR"
        );
    }

    #[test]
    fn full_ring_blocks_writer_until_term_drains_bytes() {
        let ring = Arc::new(OutputRing::new(NonZeroUsize::new(4).unwrap()));
        ring.push(vec![1, 2, 3, 4]).unwrap();
        let producer_ring = Arc::clone(&ring);
        let (done_tx, done_rx) = mpsc::channel();
        let producer = std::thread::spawn(move || {
            done_tx.send(producer_ring.push(vec![5])).unwrap();
        });
        // Wait for the producer to *say* it is blocked instead of pausing and assuming it got
        // there. `push` counts the block inside the lock before it waits on the condvar, so
        // `blocked_pushes` reaching 1 is the producer's own report; a 20ms pause that expires says
        // only that this thread slept, which a producer the scheduler has not run at all satisfies
        // equally well. That is not a distinction without a difference — it decides what the test
        // measures. Draining the ring before the producer ever reached `push` leaves it pushing
        // into an empty ring, so it never blocks, and the count asserted at the end stays 0. On
        // this host under load that is exactly what happened, in two runs out of three of this
        // test on its own.
        let blocked_since = Instant::now();
        while ring.stats().blocked_pushes == 0 {
            assert!(
                blocked_since.elapsed() < PROBE_CEILING,
                "the producer never blocked on a ring it cannot fit into: {:?}",
                ring.stats()
            );
            std::thread::yield_now();
        }
        // Blocked is the whole claim, so the push must not have returned.
        assert!(done_rx.try_recv().is_err());
        assert_eq!(
            ring.try_pop(NonZeroUsize::new(4).unwrap()),
            vec![1, 2, 3, 4]
        );
        assert!(
            done_rx
                .recv_timeout(Duration::from_secs(1))
                .unwrap()
                .is_ok()
        );
        producer.join().unwrap();
        assert_eq!(ring.stats().maximum_bytes, 4);
        assert_eq!(ring.stats().blocked_pushes, 1);
    }

    /// The burst a turn is allowed to carry, in the units the window thread spends it in.
    fn slices_per_turn() -> usize {
        TERM_READ_QUANTUM.get() / TERM_READ_SLICE.get()
    }

    /// A burst whose every byte says where in the burst it came from, so that a
    /// concatenation comparing equal is order *and* completeness in one assertion.
    fn identifiable_burst(bytes: usize) -> Vec<u8> {
        (0..bytes).map(|index| (index % 251) as u8).collect()
    }

    /// RED (T-DRAIN-BURST) — **a burst leaves a pane a turn at a time, in order, and the turn
    /// ends while there is still something in the ring.**
    ///
    /// The defect: the window thread spent a whole [`TERM_READ_QUANTUM`] inside one call, and a
    /// quarter megabyte of a build log is seconds of parsing, freezing and scanning — the owner's
    /// diagnostics log for 2026-09-15 has `drain_pty 4386 ms` with the page-fault column near
    /// zero. A turn that long is a keystroke nobody answers. So the quantum is taken a
    /// [`TERM_READ_SLICE`] at a time and the caller looks at its clock in between.
    ///
    /// What that must not cost is a byte or its place: [`OutputRing::try_pop`] splits the chunk it
    /// cannot fit and pushes the tail back on the *front*, so the slicing is a boundary in the
    /// stream and nowhere else.
    ///
    /// Mutation: pop [`TERM_READ_QUANTUM`] in one go and the per-read ceiling goes red on the
    /// first read — which is the point, because a read that big is a call the window thread cannot
    /// look at a clock inside. Split without pushing the tail back and the concatenation stops
    /// matching.
    #[test]
    fn a_two_mib_burst_leaves_a_pane_a_turn_at_a_time_in_order() {
        const BURST_BYTES: usize = 2 * 1024 * 1024;
        let burst = identifiable_burst(BURST_BYTES);
        let ring = OutputRing::new(NonZeroUsize::new(BURST_BYTES).unwrap());
        // As the reader thread delivers it: whatever came back from one read of the pipe, which is
        // never the same size twice and is never aligned to anything this side cares about.
        let mut offset = 0;
        for (step, chunk) in [7_usize, 4096, 65_537, 1, 300_000]
            .iter()
            .cycle()
            .enumerate()
        {
            let end = (offset + chunk).min(BURST_BYTES);
            ring.push(burst[offset..end].to_vec()).unwrap();
            offset = end;
            assert!(step < 10_000, "the burst was never fully pushed");
            if offset == BURST_BYTES {
                break;
            }
        }

        let mut drained: Vec<u8> = Vec::with_capacity(BURST_BYTES);
        let mut turns = 0_usize;
        loop {
            turns += 1;
            let mut carried = 0_usize;
            for _ in 0..slices_per_turn() {
                let slice = ring.try_pop(TERM_READ_SLICE);
                if slice.is_empty() {
                    break;
                }
                assert!(
                    slice.len() <= TERM_READ_SLICE.get(),
                    "a read took {} bytes, more than one slice",
                    slice.len()
                );
                carried += slice.len();
                drained.extend(slice);
            }
            assert!(
                carried <= TERM_READ_QUANTUM.get(),
                "one turn carried {carried} bytes, more than DESIGN.md §1.3's quantum"
            );
            if ring.stats().current_bytes == 0 {
                break;
            }
            // The whole point: the turn is over and the burst is not. This is the moment the
            // window thread is back at the message pump with a keypress waiting in it.
            assert!(
                turns < 1_000,
                "the burst never ran out; {} bytes still in the ring",
                ring.stats().current_bytes
            );
        }

        assert_eq!(
            turns,
            BURST_BYTES / TERM_READ_QUANTUM.get(),
            "two MiB is eight quanta and therefore eight turns at full budget"
        );
        // Reported as a place rather than as two megabytes of hex: a stream that diverges
        // diverges somewhere, and the offset is the only part of it anyone can read.
        assert_eq!(
            drained.len(),
            burst.len(),
            "bytes went missing or were duplicated"
        );
        assert_eq!(
            drained
                .iter()
                .zip(&burst)
                .position(|(got, want)| got != want),
            None,
            "the burst came out in a different order than it went in"
        );
        assert_eq!(
            ring.stats().current_bytes,
            0,
            "and the last turn emptied it"
        );
    }

    /// RED (T-DRAIN-BURST) — **what a child says between two turns queues behind what it said
    /// before them, and none of it is dropped.**
    ///
    /// The bounded turn only works if the leftover is *left*, not skipped: the ring is the order,
    /// and a pane's echo of a keystroke is simply the next thing in it. This is the guarantee the
    /// budget is allowed to lean on.
    ///
    /// Mutation: drop the leftover instead of leaving it (the tail vanishes), or drain the newest
    /// chunk first (the marker arrives early).
    #[test]
    fn what_arrives_between_turns_queues_behind_the_backlog() {
        let backlog = identifiable_burst(3 * TERM_READ_QUANTUM.get());
        let marker = b"\x1b[32mecho\x1b[0m".to_vec();
        let ring = OutputRing::new(NonZeroUsize::new(4 * TERM_READ_QUANTUM.get()).unwrap());
        ring.push(backlog.clone()).unwrap();

        let mut drained: Vec<u8> = Vec::new();
        let one_turn = |ring: &OutputRing, drained: &mut Vec<u8>| {
            for _ in 0..slices_per_turn() {
                let slice = ring.try_pop(TERM_READ_SLICE);
                if slice.is_empty() {
                    break;
                }
                drained.extend(slice);
            }
        };

        one_turn(&ring, &mut drained);
        assert_eq!(drained.len(), TERM_READ_QUANTUM.get());
        // The child spoke again while the window was away.
        ring.push(marker.clone()).unwrap();
        while ring.stats().current_bytes > 0 {
            one_turn(&ring, &mut drained);
        }

        let mut expected = backlog;
        expected.extend(marker);
        assert_eq!(
            drained.len(),
            expected.len(),
            "the backlog and the new words, all of both"
        );
        assert_eq!(
            drained
                .iter()
                .zip(&expected)
                .position(|(got, want)| got != want),
            None,
            "the new words did not queue behind the backlog"
        );
    }

    /// RED — **the window's thread hands input over; it never waits for a child to take it**
    /// (window-thread unbounded-call sweep, 2026-08-24).
    ///
    /// The mirror of the test above, and the asymmetry it repairs is the defect.
    /// [`OutputRing::push`] blocks — on the *reader thread*, which is what makes it backpressure.
    /// The input side had no thread of its own at all: `PtySession::write` was a `write_all` +
    /// `flush` onto the ConPTY input pipe, called from the window thread by every keystroke,
    /// paste, mouse report and terminal reply, and a pipe write blocks when nobody is draining
    /// the pipe. Worse than slow: our reader sleeps on a full `OutputRing` waiting for the
    /// window thread to drain it, conhost's input pump waits on the console lock its output
    /// writer is holding while blocked on our output pipe, and the window thread waits here.
    /// That is a cycle with no bound in it.
    ///
    /// Nothing takes from this ring, which is the one condition under which a blocking
    /// implementation could not return. Red gate: replace the refusal in `InputRing::try_push`
    /// with the condvar `wait` that [`OutputRing::push`] uses and the push never comes back —
    /// the receive below expires and this says so with the ring's own numbers.
    #[test]
    fn a_write_returns_to_the_caller_even_though_nothing_is_taking_it() {
        // Small enough to reach the ceiling in a handful of writes; the ceiling's *value* is a
        // capacity contract and not what this is about.
        let ring = Arc::new(InputRing::new(NonZeroUsize::new(16).unwrap()));
        let caller_ring = Arc::clone(&ring);
        let (done_tx, done_rx) = mpsc::channel();
        // On a thread of its own only so that a blocking implementation fails this test instead
        // of hanging it; the claim is about the caller, whichever thread the caller is.
        let caller = std::thread::spawn(move || {
            for _ in 0..4 {
                done_tx
                    .send(caller_ring.try_push(&[0_u8; 4]).map_err(|e| e.to_string()))
                    .unwrap();
            }
            // The fifth would pass the ceiling with sixteen bytes already queued.
            done_tx
                .send(caller_ring.try_push(&[0_u8; 4]).map_err(|e| e.to_string()))
                .unwrap();
        });
        for write in 0..4 {
            assert_eq!(
                done_rx.recv_timeout(PROBE_CEILING),
                Ok(Ok(())),
                "write {write} into a ring nobody is draining did not come back"
            );
        }
        let refused = done_rx
            .recv_timeout(PROBE_CEILING)
            .expect("the refused write has to come back too — that is the whole property");
        assert_eq!(
            refused,
            Err(PtyError::InputRefused {
                offered: 4,
                queued: 16,
                capacity: 16,
            }
            .to_string()),
            "and it says exactly what did not go"
        );
        caller.join().unwrap();
        let stats = ring.stats();
        assert_eq!(stats.current_bytes, 16, "four writes are queued whole");
        assert_eq!(stats.refused_writes, 1);
    }

    /// **Room for one, a ceiling for the rest** — the rule that keeps a paste honest.
    ///
    /// A ceiling alone would refuse a clipboard larger than it, which is a paste silently cut in
    /// half at a byte the reader never chose. A single write is therefore never refused for its
    /// size: what the ceiling bounds is *accumulation*, which is the thing that can grow without
    /// a human asking — a program answering its own `CSI 6 n` storm while refusing to read the
    /// replies.
    ///
    /// Red gate: drop the `state.bytes > 0` guard and the oversized write is refused; drop the
    /// ceiling and the second one is taken.
    #[test]
    fn one_write_is_never_refused_for_its_size_and_a_second_one_is() {
        let ring = InputRing::new(NonZeroUsize::new(16).unwrap());
        let clipboard = vec![7_u8; 1024];
        assert!(
            ring.try_push(&clipboard).is_ok(),
            "a paste larger than the ceiling is still one thing the reader asked for"
        );
        assert_eq!(ring.stats().current_bytes, 1024);
        assert!(
            matches!(ring.try_push(b"x"), Err(PtyError::InputRefused { .. })),
            "and what it costs is that nothing else is taken until it drains"
        );
        assert_eq!(ring.take(), Some(clipboard), "the write comes back whole");
        assert_eq!(ring.stats().current_bytes, 0);
        assert!(ring.try_push(b"x").is_ok(), "and the door opens again");
    }

    /// A closed ring is a session on its way out: it stops taking, and it releases the thread
    /// that is waiting on it rather than making it drain what a dying child will never read.
    #[test]
    fn closing_the_input_ring_releases_its_thread_and_refuses_what_comes_after() {
        let ring = Arc::new(InputRing::new(NonZeroUsize::new(64).unwrap()));
        ring.try_push(b"never delivered").unwrap();
        let waiting = Arc::clone(&ring);
        let (took_tx, took_rx) = mpsc::channel();
        let thread = std::thread::spawn(move || {
            // The first take finds the queued write; the second waits, and the close is what
            // ends it.
            took_tx.send(waiting.take()).unwrap();
            took_tx.send(waiting.take()).unwrap();
        });
        assert_eq!(
            took_rx.recv_timeout(PROBE_CEILING).unwrap(),
            Some(b"never delivered".to_vec())
        );
        ring.close();
        assert_eq!(
            took_rx.recv_timeout(PROBE_CEILING).unwrap(),
            None,
            "a close is what wakes the writer thread, or a shutdown waits on it forever"
        );
        thread.join().unwrap();
        assert!(matches!(ring.try_push(b"x"), Err(PtyError::RingClosed)));
    }

    /// PIN — **`PtySession::write` does not touch the pipe.**
    ///
    /// The behavioural tests above are about a ring; this is about the one line that decides
    /// whether the window thread ever meets a pipe at all. There is exactly one `write_all` in
    /// this crate's PTY path and it is inside the writer thread's own loop.
    ///
    /// Mutation: put a `write_all` back in `PtySession::write` and both halves go.
    #[test]
    fn the_only_thread_that_meets_the_pipe_is_the_writer_thread() {
        let index = Index::of_package("bt-pty");
        let body = index
            .body_of(&ItemQuery::method("PtySession", "write_with_reason"))
            .unwrap_or_else(|failure| panic!("{failure}"));
        for pipe in ["write_all", "flush"] {
            assert!(
                !body.contains(pipe),
                "`{pipe}` on the window's thread is the wait this whole change exists to move"
            );
        }
        assert!(
            body.contains("input.try_push"),
            "it hands the bytes to the bounded ring and returns"
        );
        let thread_body = index
            .body_of(&ItemQuery::function("pump_pty_input"))
            .unwrap_or_else(|failure| panic!("{failure}"));
        assert!(
            thread_body.contains("write_all") && thread_body.contains("flush"),
            "and the pipe is met there, on a thread no message pump is waiting on"
        );
    }

    /// Windows: `cmd.exe` is the child whose output the ring is measured against.
    #[cfg(windows)]
    #[test]
    fn real_conpty_delivers_command_output_without_exceeding_ring() {
        let command = PtyCommand::new("cmd.exe")
            .arg("/D")
            .arg("/C")
            .arg("echo BT_PTY_OK");
        let mut session = TestShell::spawn(command, size(40, 8)).unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        let mut output = Vec::new();
        let mut answered_cursor_query = false;
        let mut child_exited = false;
        while std::time::Instant::now() < deadline {
            output.extend(session.read_output());
            if !answered_cursor_query && output.windows(4).any(|bytes| bytes == b"\x1b[6n") {
                session.reply(b"\x1b[1;1R").unwrap();
                answered_cursor_query = true;
            }
            child_exited |= session.try_wait().unwrap().is_some();
            if child_exited && session.output_is_drained() {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        output.extend(session.read_output());
        session.shutdown().unwrap();
        assert!(
            String::from_utf8_lossy(&output).contains("BT_PTY_OK"),
            "ConPTY output was {:?}",
            String::from_utf8_lossy(&output)
        );
        assert!(session.ring_stats().maximum_bytes <= PTY_RING_BYTES.get());
    }

    /// RED (review row R5-2) — **a child that has exited goes on having exited**, however many
    /// times the window asks.
    ///
    /// The window asks twice on every turn and for two different reasons: once per pane, to find
    /// the panes whose shell died, and once per tab, to find the tabs with no live shell left. A
    /// reap that hands the exit to the first asker and `None` to the second tells the tab sweep
    /// that a dead shell is alive, so a single-pane tab — which the pane sweep deliberately never
    /// closes, because an empty tab is not a state — is never closed by anybody, and the last tab
    /// in the window exiting never ends the process.
    #[cfg(windows)]
    #[test]
    fn a_child_that_exited_answers_the_second_asker_too() {
        let command = PtyCommand::new("cmd.exe").arg("/D").arg("/C").arg("exit 7");
        let mut session = TestShell::spawn(command, size(40, 8)).unwrap();
        let deadline = Instant::now() + Duration::from_secs(15);
        let first = loop {
            let _ = session.read_output();
            if let Some(status) = session.try_wait().unwrap() {
                break status;
            }
            assert!(Instant::now() < deadline, "the child never exited");
            std::thread::sleep(Duration::from_millis(5));
        };
        assert_eq!(first.exit_code(), 7);
        let second = session
            .try_wait()
            .unwrap()
            .expect("a second asker is told the child exited");
        assert_eq!(
            second.exit_code(),
            first.exit_code(),
            "and is told the same exit the first asker was"
        );
        let third = session
            .shutdown()
            .unwrap()
            .expect("shutdown after a reap still reports how the child ended");
        assert_eq!(third.exit_code(), first.exit_code());
    }

    /// Windows: the child that has to still be running when the resize lands is a
    /// `powershell.exe` sleeping for thirty seconds.
    #[cfg(windows)]
    #[test]
    fn resize_reaches_the_real_conpty_and_shutdown_reaps_child() {
        let command = PtyCommand::new("powershell.exe")
            .arg("-NoLogo")
            .arg("-NoProfile")
            .arg("-Command")
            .arg("Start-Sleep -Seconds 30");
        let mut session = TestShell::spawn(command, size(40, 8)).unwrap();
        session.resize(size(96, 31)).unwrap();
        let actual = session.size().unwrap();
        assert_eq!((actual.columns.get(), actual.rows.get()), (96, 31));
        assert!(session.child_id().is_some());
        assert!(session.shutdown().unwrap().is_some());
        assert!(session.child_id().is_none());
    }

    /// A path that is guaranteed not to exist on the test host, so a spawn attempt against it
    /// deterministically fails regardless of what shells happen to be installed.
    #[cfg(windows)]
    fn nonexistent_program(label: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "{}.exe",
            bt_testpath::unique_name(&format!("bt-pty-missing-{label}"))
        ))
    }

    /// PIN (user ruling 2026-08-28, the agent profiles) — **a batch file is
    /// started through the command interpreter and everything else is not.**
    ///
    /// `CreateProcess` starts a PE image, and a `.cmd` is not one. An
    /// npm-installed tool is a `.cmd` shim and nothing else, so a window that
    /// resolved `claude` and handed the shim straight to the launcher would fail
    /// every spawn of it — on a machine where the user runs `claude` from their
    /// own shell all day. The rule is about starting a program on Windows, which
    /// is what this crate is for, so it lives here rather than beside the
    /// profile table that happened to meet it first.
    ///
    /// MUTATIONS: return `None` unconditionally and the shim fails to spawn;
    /// wrap every program and a `pwsh` tab becomes a `cmd` hosting a `pwsh`,
    /// with an interpreter between the terminal and its shell for no reason.
    #[test]
    fn a_batch_file_is_started_through_the_interpreter_and_a_program_is_not() {
        let interpreter = std::env::var_os("ComSpec").unwrap_or_else(|| OsString::from("cmd.exe"));
        let args = [OsString::from("--resume")];

        for shim in [
            r"C:\Users\dev\AppData\Roaming\npm\claude.cmd",
            r"D:\x\go.BAT",
        ] {
            let (started, switches, line) = through_the_interpreter(OsStr::new(shim), &args)
                .unwrap_or_else(|| panic!("{shim} is a script and needs the interpreter"));
            assert_eq!(started, interpreter);
            assert_eq!(
                switches,
                vec![OsString::from("/s"), OsString::from("/c")],
                "`/c` ends with the program rather than leaving a prompt behind, \
                 and `/s` says how the line after it is quoted"
            );
            assert_eq!(
                line,
                OsString::from(format!("\"\"{shim}\" \"--resume\"\"")),
                "the shim's own arguments follow it, inside the pair `/s` strips"
            );
        }

        for program in [
            r"C:\Program Files\PowerShell\7\pwsh.exe",
            r"C:\WINDOWS\System32\wsl.exe",
            r"C:\Users\dev\.local\bin\claude.exe",
            // No extension at all — an npm shim's bash sibling, which
            // `CreateProcess` cannot start either but which this rule has no
            // business claiming to fix.
            r"C:\Users\dev\AppData\Roaming\npm\claude",
        ] {
            assert!(
                through_the_interpreter(OsStr::new(program), &args).is_none(),
                "{program} is started as itself"
            );
        }
    }

    /// PIN — **a registry string handed to Win32 ends in a NUL** (review row
    /// R2-2).
    ///
    /// `ExpandEnvironmentStringsW` reads its source until a NUL, and what the
    /// registry crate hands the launcher is the value's bytes exactly as
    /// `RegEnumValueW` reported them — with no terminator added and none
    /// guaranteed by the registry, whose own documentation warns that a string
    /// value "may not have been stored with the proper terminating null
    /// characters". Two of those calls happen on every pane spawn.
    ///
    /// The rule lives in the vendored launcher and is pinned here because that
    /// package is a fork rather than a workspace member: nothing inside it is
    /// reached by `cargo test --workspace`.
    ///
    /// MUTATION: drop the terminator and the call reads past the end of the
    /// allocation for every value the registry stored without one.
    #[cfg(windows)]
    #[test]
    fn a_registry_string_is_terminated_before_win32_sees_it() {
        use portable_pty::cmdbuilder::wide_terminated;

        assert_eq!(
            wide_terminated(&[b'A', 0, b'B', 0]),
            vec!['A' as u16, 'B' as u16, 0],
            "a value stored without a terminator gets the one Win32 reads to"
        );
        assert_eq!(
            wide_terminated(&[b'A', 0, 0, 0]),
            vec!['A' as u16, 0],
            "a value that already ends in one is not given a second"
        );
        assert_eq!(
            wide_terminated(&[b'A', 0, 0, 0, b'B', 0]),
            vec!['A' as u16, 0],
            "a NUL ends the string, whatever the registry stored after it"
        );
        assert_eq!(
            wide_terminated(&[b'A', 0, b'B']),
            vec!['A' as u16, 0],
            "a trailing odd byte belongs to no unit"
        );
        assert_eq!(wide_terminated(&[]), vec![0], "an empty value still stops");
    }

    /// PIN — **a pane inherits the environment this window is standing in**
    /// (review row R2-22).
    ///
    /// The launcher reads the machine's two `Environment` registry keys and used
    /// to write them *over* the process's own environment, which made every pane
    /// a child of the machine rather than of this window: the `PATH` the
    /// launching shell exported was discarded, so the program the window
    /// resolved off `PATH` (`crate::shell`, `bt_app::profiles`) and the program
    /// the child found under the same name could be two different files. The
    /// registry is still read — a variable added through System Properties after
    /// this window started belongs in a pane opened afterwards — but it fills
    /// gaps and only gaps.
    ///
    /// MUTATION: `insert` instead of `or_insert` in the launcher's fold and this
    /// is the machine's `PATH` rather than this process's.
    #[cfg(windows)]
    #[test]
    fn a_pane_inherits_the_path_this_process_is_standing_in() {
        let mine = std::env::var_os("PATH").expect("this process has a PATH");
        let base = CommandBuilder::new("dummy");
        assert_eq!(
            base.get_env("PATH").map(OsStr::to_os_string),
            Some(mine),
            "the environment a spawn starts from is this process's own"
        );
    }

    /// PIN — **a name an environment block cannot spell never reaches one**
    /// (review row R2-22).
    ///
    /// A block is a run of `NAME=VALUE` strings with a NUL between them, so the
    /// first `=` is where a name ends and a NUL is where an entry does. A row
    /// named `A=B` therefore does not make a variable of that name: it writes
    /// `A=B=value`, which the child reads as `A` set to `B=value` — a row
    /// overwriting a variable it does not mention. `crate`'s caller refuses the
    /// same spellings at the profile row (`bt_app::shell_integration`); this is
    /// the boundary where the grammar is real.
    ///
    /// MUTATION: write the entry anyway and the assertion below is a profile row
    /// renaming the variable beside it.
    #[cfg(windows)]
    #[test]
    fn an_environment_block_refuses_a_name_it_cannot_spell() {
        use portable_pty::cmdbuilder::a_block_can_carry;

        assert!(a_block_can_carry(OsStr::new("PATH"), OsStr::new("C:\\")));
        assert!(
            a_block_can_carry(OsStr::new("PATH"), OsStr::new("a=b")),
            "a value may carry an equals sign; a great many do"
        );
        assert!(!a_block_can_carry(OsStr::new("A=B"), OsStr::new("v")));
        assert!(!a_block_can_carry(OsStr::new("=C:"), OsStr::new("v")));
        assert!(!a_block_can_carry(OsStr::new(""), OsStr::new("v")));
        assert!(!a_block_can_carry(OsStr::new("A\u{0}B"), OsStr::new("v")));

        let mut builder = CommandBuilder::new("dummy");
        builder.env_clear();
        builder.env("A=B", "renames the next one");
        builder.env("KEPT", "value");
        let written = String::from_utf16_lossy(&builder.environment_block());
        assert!(
            !written.contains("A=B"),
            "the block carries no entry it cannot spell: {written:?}"
        );
        assert!(written.contains("KEPT=value"), "{written:?}");
    }

    /// PIN — **an interpreter's own line reaches the command line verbatim**
    /// (review row R2-8).
    ///
    /// MUTATION: send the line through the launcher's argv quoting and every
    /// quote in it comes out backslash-escaped, which `cmd.exe` does not read as
    /// an escape at all.
    #[cfg(windows)]
    #[test]
    fn an_interpreter_line_reaches_the_command_line_verbatim() {
        let mut builder = CommandBuilder::new("C:\\Windows\\System32\\cmd.exe");
        builder.arg("/s");
        builder.arg("/c");
        builder.set_interpreter_line("\"\"C:\\tools\\a&b.cmd\" \"one\"\"");
        let (_, line) = builder.cmdline().expect("a command line");
        let line = String::from_utf16_lossy(&line[..line.len() - 1]);
        assert_eq!(
            line, "C:\\Windows\\System32\\cmd.exe /s /c \"\"C:\\tools\\a&b.cmd\" \"one\"\"",
            "the switches are quoted the ordinary way and the line after them is not \
             quoted at all"
        );
    }

    /// PIN — **a shell metacharacter in a batch profile's own path is a
    /// character and not syntax** (review row R2-8).
    ///
    /// `cmd.exe` reads the line after `/c` itself, and `&`, `|`, `<`, `>` and
    /// `^` are syntax to it everywhere outside a pair of double quotes. Argv
    /// quoting adds quotes only around a token holding a space, a tab or a
    /// quote, so `C:\tools\a&b.cmd` — a real spelling, and the reader's own
    /// profile row — used to reach `cmd` as two commands: run `C:\tools\a`, then
    /// run `b.cmd`.
    ///
    /// MUTATIONS: drop the outer pair and `cmd`'s documented rule strips the
    /// first quote of the path and the last quote of the line instead, putting
    /// the ampersand back in the open; quote nothing and the path splits at the
    /// ampersand again.
    #[test]
    fn a_metacharacter_in_a_batch_profiles_path_reaches_cmd_quoted() {
        for (program, args, expected) in [
            (r"C:\tools\a&b.cmd", vec![], "\"\"C:\\tools\\a&b.cmd\"\""),
            (
                r"C:\tools\a|b.cmd",
                vec![OsString::from("--flag")],
                "\"\"C:\\tools\\a|b.cmd\" \"--flag\"\"",
            ),
            (
                r"C:\tools\run.cmd",
                vec![OsString::from("a^b"), OsString::from("c>d")],
                "\"\"C:\\tools\\run.cmd\" \"a^b\" \"c>d\"\"",
            ),
            (
                r"C:\tools\run.cmd",
                vec![OsString::from("say \"hi\"")],
                "\"\"C:\\tools\\run.cmd\" \"say \"\"hi\"\"\"\"",
            ),
        ] {
            let (_, _, line) = through_the_interpreter(OsStr::new(program), &args)
                .unwrap_or_else(|| panic!("{program} is a script"));
            assert_eq!(
                line,
                OsString::from(expected),
                "every token of {program}'s line is inside a pair of quotes"
            );
        }
    }

    /// PIN — **a closed ring does not stop the pipe being drained** (review row
    /// R2-6).
    ///
    /// `ClosePseudoConsole` does not return until the console host's last output
    /// has been flushed *and read*, and this thread is the only reader. A pane
    /// shut down while its child was flooding a full ring used to have the ring
    /// closed to release this thread — and this thread then stopped reading, so
    /// the flush had nobody to go to and the window thread waited on the host
    /// for as long as the host waited on the pipe.
    ///
    /// MUTATION: `break` instead of draining, and the bytes left on the pipe
    /// here are the ones the host is waiting to be rid of.
    #[test]
    fn a_closed_ring_does_not_stop_the_pipe_being_drained() {
        struct Pipe {
            left: usize,
        }
        impl Read for Pipe {
            fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
                let count = buffer.len().min(self.left);
                self.left -= count;
                Ok(count)
            }
        }

        let ring = OutputRing::new(NonZeroUsize::new(4096).expect("a ring"));
        ring.close();
        let mut pipe = Pipe {
            left: 8 * READER_CHUNK_BYTES,
        };
        let wake: OutputWake = Arc::new(|| {});
        read_pty_output_without_dump(&mut pipe, &ring, &wake);
        assert_eq!(
            pipe.left, 0,
            "the reader read the pipe to its end rather than leaving the host's \
             flush with nobody to take it"
        );
    }

    /// PIN — **a wait on a child that has been killed ends** (review row R2-6).
    ///
    /// MUTATION: wait without a bound — which is what `Child::wait` does,
    /// `WaitForSingleObject(…, INFINITE)` — and a child inside an
    /// uninterruptible driver call holds the window's own thread for as long as
    /// it likes, one call after the pane was asked to close.
    #[test]
    fn a_shutdown_stops_waiting_for_a_child_that_will_not_end() {
        let started = Instant::now();
        let reaped = reap_within(Duration::from_millis(60), || None);
        let spent = started.elapsed();
        assert!(reaped.is_none(), "it says the child had not ended");
        assert!(
            spent >= Duration::from_millis(60) && spent < Duration::from_secs(5),
            "it waited its budget and then stopped, not {spent:?}"
        );

        let mut asks = 0;
        let reaped = reap_within(Duration::from_secs(30), || {
            asks += 1;
            (asks > 2).then(|| ExitStatus::with_exit_code(3))
        });
        assert_eq!(
            reaped.map(|status| status.exit_code()),
            Some(3),
            "a child that does end is reported the moment it does"
        );
    }

    /// PIN — **a shutdown stops waiting for a reader that does not return**
    /// (T-QUIT-HAS-A-DEADLINE).
    ///
    /// The reader is stood where a real one stands when the host has not closed the pipe: inside
    /// a call that ends when somebody else decides, which here is this test. No PTY and no child
    /// — the bound is written as a function of a handle exactly so it can be asked this.
    ///
    /// MUTATION: put a bare `reader.join()` back in `PtySession::shutdown` and the first half of
    /// this does not go red, it never returns.
    #[test]
    fn a_shutdown_stops_waiting_for_a_reader_that_does_not_return() {
        let (release, released) = mpsc::channel::<()>();
        let reader = std::thread::spawn(move || {
            let _ = released.recv();
        });
        let started = Instant::now();
        let outcome = join_within(Duration::from_millis(60), reader);
        let spent = started.elapsed();
        assert_eq!(
            outcome,
            ReaderExit::StillReading,
            "it says the reader had not come out of its read"
        );
        assert!(
            spent >= Duration::from_millis(60) && spent < Duration::from_secs(5),
            "it waited its budget and then let go, not {spent:?}"
        );
        // And the thread it let go of ends on its own, the moment its own wait does.
        drop(release);

        let reader = std::thread::spawn(|| {});
        assert_eq!(
            join_within(Duration::from_secs(30), reader),
            ReaderExit::Ended,
            "a reader that does end is joined the moment it does"
        );
    }

    /// RED (T-JOINED-PANIC-VALUES) — **a reader's panic is no answer of the bounded join: the
    /// join carries it on.**
    ///
    /// Under the resident panic hook the reader's panic ends the process before any join (its
    /// body is not contained, see [`ReaderExit`]), so a value for it would be a claim Folio does
    /// not keep. Where no fatal hook is installed — here — the thread that joins a panicked reader
    /// panics in turn, and that thread's own join is where this test reads it.
    ///
    /// MUTATION: give the join a value arm again (`Err(_) => ReaderExit::Ended` in `join_within`)
    /// — the joining thread returns that value and `expect_err` goes red.
    #[test]
    fn a_reader_panic_is_carried_on_by_the_join_not_named() {
        let reader = std::thread::spawn(|| {
            std::panic::panic_any("scripted: 读取线程 panicked");
        });
        let joiner = std::thread::spawn(move || join_within(Duration::from_secs(30), reader));
        let carried = joiner
            .join()
            .expect_err("a panicked reader is no `ReaderExit`; the join carries the panic on");
        let said = carried
            .downcast_ref::<String>()
            .expect("`expect` panics with its message and the reader's payload");
        assert!(
            said.contains("the PTY reader panicked"),
            "the carried panic says what panicked: {said}"
        );
    }

    /// **A child that counts what is asked of it**: every `try_wait` (a reap's question) and every
    /// `kill`. It has ended once it has been killed, as a real child ends at a `TerminateProcess`.
    #[derive(Clone, Debug, Default)]
    struct CountedChild {
        asked: Arc<std::sync::atomic::AtomicUsize>,
        killed: Arc<std::sync::atomic::AtomicUsize>,
    }

    impl portable_pty::ChildKiller for CountedChild {
        fn kill(&mut self) -> std::io::Result<()> {
            self.killed
                .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Ok(())
        }

        fn clone_killer(&self) -> Box<dyn portable_pty::ChildKiller + Send + Sync> {
            Box::new(self.clone())
        }
    }

    impl portable_pty::Child for CountedChild {
        fn try_wait(&mut self) -> std::io::Result<Option<ExitStatus>> {
            self.asked.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Ok((self.killed.load(std::sync::atomic::Ordering::SeqCst) > 0)
                .then(|| ExitStatus::with_exit_code(1)))
        }

        fn wait(&mut self) -> std::io::Result<ExitStatus> {
            Err(std::io::Error::other("a counted child is never waited on"))
        }

        fn process_id(&self) -> Option<u32> {
            None
        }

        #[cfg(windows)]
        fn as_raw_handle(&self) -> Option<std::os::windows::io::RawHandle> {
            None
        }
    }

    /// A session holding only `child`: no pseudoconsole, no threads.
    fn a_session_of(child: CountedChild) -> PtySession {
        PtySession {
            master: None,
            child: Some(Box::new(child)),
            born_at: Instant::now(),
            exited: None,
            output: Arc::new(OutputRing::new(NonZeroUsize::new(32).unwrap())),
            input: Arc::new(InputRing::new(NonZeroUsize::new(32).unwrap())),
            reader: None,
            writer: None,
            conpty_source: conpty_source(),
            dump: None,
            input_dump: None,
            shell_fallback: None,
            birth_fallback: None,
        }
    }

    /// What a thread of its own did with `body`, within this suite's patience (ten seconds): its
    /// answer and the skipped doors it said.
    fn alone<T: Send + 'static>(body: impl FnOnce() -> T + Send + 'static) -> (T, u64) {
        let (said, heard) = mpsc::channel();
        std::thread::spawn(move || {
            let answer = body();
            let _ = said.send((answer, doors_skipped_on_this_thread()));
        });
        heard
            .recv_timeout(Duration::from_secs(10))
            .expect("the thread answered within the suite's patience")
    }

    /// RED (T-DROP-DOORS, D-81) — **a shell dropped without its door reaps nothing, and says so
    /// once.**
    ///
    /// The child is a counting stand-in that has not ended: a drop that took the session apart
    /// would ask it (the reap's `try_wait`) until it answered or `CHILD_EXIT_BUDGET` ran out. The
    /// drop kills it — no wait — asks it nothing, and says its skipped door once.
    ///
    /// MUTATION: put `let _ = self.shutdown();` back in `Drop` and the child is asked; take the
    /// saying out and the count is zero.
    #[test]
    fn a_shell_dropped_without_its_door_reaps_nothing_and_says_so_once() {
        let child = CountedChild::default();
        let session = a_session_of(child.clone());
        let ((), skipped) = alone(move || drop(session));
        assert_eq!(
            child.asked.load(std::sync::atomic::Ordering::SeqCst),
            0,
            "the drop reaped: it asked the child whether it had ended"
        );
        assert_eq!(
            child.killed.load(std::sync::atomic::Ordering::SeqCst),
            1,
            "the drop kills the child, which needs no wait"
        );
        assert_eq!(skipped, 1, "the drop says its skipped door once");
    }

    /// RED (T-DROP-DOORS, D-81) — **the door's body takes the shell apart — a reap — and the drop
    /// after it says nothing.**
    ///
    /// MUTATION: skip `shutdown` in `take_apart` and the child is never asked and the drop says a
    /// skipped door.
    #[test]
    fn the_door_takes_a_shell_apart_and_its_drop_then_says_nothing() {
        let child = CountedChild::default();
        let session = a_session_of(child.clone());
        let (ended, skipped) = alone(move || {
            let mut session = session;
            let ended = session.take_apart().map(|status| status.is_some());
            drop(session);
            ended
        });
        assert!(matches!(ended, Ok(true)), "the reap found the child ended");
        assert!(child.asked.load(std::sync::atomic::Ordering::SeqCst) >= 1);
        assert_eq!(child.killed.load(std::sync::atomic::Ordering::SeqCst), 1);
        assert_eq!(
            skipped, 0,
            "a shell taken apart through its door says nothing at its drop"
        );
    }

    /// RED (T-DROP-DOORS, D-81) — **`retire_session` is the road: it takes the shell apart — a
    /// reap — on its own thread.**
    ///
    /// MUTATION: make `retire_session` drop the session instead of taking it apart and the child is
    /// killed but never asked.
    #[test]
    fn retiring_a_shell_reaps_it_on_a_thread_of_its_own() {
        let child = CountedChild::default();
        let ((), _) = alone({
            let child = child.clone();
            move || retire_session(a_session_of(child))
        });
        let asked = Arc::clone(&child.asked);
        let ((), _) = alone(move || {
            while asked.load(std::sync::atomic::Ordering::SeqCst) == 0 {
                std::thread::yield_now();
            }
        });
        assert_eq!(child.killed.load(std::sync::atomic::Ordering::SeqCst), 1);
    }

    /// RED (T-PANE-CLOSE-OFF-THREAD) — **closing a pane does not cost the window thread the
    /// teardown, and two closes do not queue behind each other on it.**
    ///
    /// The teardown is stood where a real one stands when the host will not let go: inside a
    /// call that ends when this test says so. What is asserted is the window thread's side of
    /// it — that `retire_within` comes back in the time of a `spawn` whatever the teardown is
    /// doing, that a second close comes back the same way with the first still going, and that
    /// both are counted so a quit can wait for them where nobody is watching.
    ///
    /// MUTATION: run the teardown on the caller's thread — which is what `pty.shutdown()` at
    /// the close sites used to be — and the first assertion fails by two whole seconds, which
    /// is the reader's ten-second tab close in miniature.
    #[test]
    fn a_pane_is_taken_apart_on_a_thread_of_its_own() {
        let before = sessions_retiring();
        let (release_first, first) = mpsc::channel::<()>();
        let (release_second, second) = mpsc::channel::<()>();

        let started = Instant::now();
        retire_within(Duration::from_secs(30), move || {
            let _ = first.recv();
        });
        retire_within(Duration::from_secs(30), move || {
            let _ = second.recv();
        });
        let spent = started.elapsed();
        assert!(
            spent < Duration::from_millis(500),
            "the window thread handed both over and came back, in {spent:?}"
        );

        // Both are standing at once, which is what "they do not queue behind each other" looks
        // like from here, and both are on the books.
        let waiting_since = Instant::now();
        while sessions_retiring() < before + 2 {
            assert!(
                waiting_since.elapsed() < Duration::from_secs(30),
                "two teardowns were handed over and fewer than two are outstanding"
            );
            std::thread::yield_now();
        }

        // A quit's wait ends on its own budget while they are still going...
        let started = Instant::now();
        let still = wait_for_retirements(Duration::from_millis(60));
        assert!(
            still >= 2 && started.elapsed() >= Duration::from_millis(60),
            "the quit waited its budget and then said how many were still going, not {still}"
        );

        // ...and answers nothing outstanding once they finish.
        drop(release_first);
        drop(release_second);
        assert_eq!(
            wait_for_retirements(Duration::from_secs(30)),
            0,
            "every teardown that was handed over finished on its own thread"
        );
    }

    /// Windows, and the next two with it: `spawn_default` resolves a *PowerShell*, and its
    /// fallback is `powershell.exe`. Off Windows this crate has no default shell to resolve —
    /// remote T2 is where it gets one — so there is nothing here for a Linux runner to assert.
    #[cfg(windows)]
    #[test]
    fn spawn_default_honors_bt_shell_override_when_it_resolves() {
        // `BT_SHELL` set to a real, spawnable shell: the resolved-shell path runs and no fallback
        // notice is left behind. `powershell.exe` is a bare name here deliberately — it exercises
        // the "resolved by the OS at spawn time" half of the documented `BT_SHELL` semantics.
        let environment = shell::FakeShellEnvironment::new().with_var("BT_SHELL", "powershell.exe");
        let mut session = TestShell::spawn_default_with(size(40, 8), &environment).unwrap();
        assert!(session.take_shell_fallback().is_none());
        assert!(session.child_id().is_some());
        session.shutdown().unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn spawn_default_falls_back_to_windows_powershell_when_bt_shell_cannot_start() {
        let missing = nonexistent_program("bt-shell");
        let environment = shell::FakeShellEnvironment::new().with_var("BT_SHELL", &missing);
        let mut session = TestShell::spawn_default_with(size(40, 8), &environment).unwrap();
        // The record is read without taking it first (a landing tells its registry the child is
        // the stand-in), and then taken once.
        assert!(session.shell_fell_back());
        let fallback = session
            .take_shell_fallback()
            .expect("a spawn failure on the resolved shell must leave a record of the fallback");
        assert!(!session.shell_fell_back());
        assert_eq!(fallback.requested, missing.as_os_str());
        assert_eq!(fallback.started, WINDOWS_POWERSHELL);
        assert!(
            session.take_shell_fallback().is_none(),
            "the record is one-shot"
        );
        assert!(session.child_id().is_some());
        session.shutdown().unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn spawn_default_falls_back_to_windows_powershell_when_resolved_pwsh_cannot_start() {
        // No `BT_SHELL`; the fake probe reports a `pwsh.exe` inside a real, existing directory
        // (`std::env::temp_dir()`, so `PATH` search itself is exercised faithfully), but the fake
        // never actually creates that file, so the real spawn attempt genuinely fails with "not
        // found". The resolution order still prefers `pwsh` (`PowerShellCore`), and it is that
        // *spawn* failure that drives the fallback, exactly as an unavailable real install would
        // drive it in production.
        let pwsh_path = std::env::temp_dir().join("pwsh.exe");
        let environment = shell::FakeShellEnvironment::new()
            .with_var(
                "PATH",
                std::env::join_paths([std::env::temp_dir()]).unwrap(),
            )
            .with_file(&pwsh_path);
        let resolved = resolve_default_shell(&environment);
        assert_eq!(resolved.choice, ShellChoice::PowerShellCore);
        assert_eq!(resolved.program, pwsh_path.as_os_str());

        let mut session = TestShell::spawn_default_with(size(40, 8), &environment).unwrap();
        let fallback = session
            .take_shell_fallback()
            .expect("an unresolvable pwsh.exe path must still fall back and leave a record");
        assert_eq!(fallback.requested, pwsh_path.as_os_str());
        assert_eq!(fallback.started, WINDOWS_POWERSHELL);
        assert!(session.child_id().is_some());
        session.shutdown().unwrap();
    }

    /// RED (T-INTEGRATION-INJECT-1 merge, mutation: build the retry from
    /// `LAST_RESORT_ARGUMENTS` instead of the caller's list) — the last-resort retry is started
    /// with exactly the arguments the caller stated for it, so a word the caller adds to every
    /// PowerShell it starts reaches the retry too; the failed program's own arguments and
    /// variables do not. No process is started: the seam records each attempt's command.
    #[test]
    fn the_last_resort_retry_is_started_with_the_callers_fallback_arguments() {
        let fallback_args = [
            OsString::from("-NoLogo"),
            OsString::from("-NoExit"),
            OsString::from("-Command"),
            OsString::from("folio 'load'"),
        ];
        let mut attempts = Vec::new();
        let recording = PtyRecording::new(
            Some(PathBuf::from("asked-output")),
            Some(PathBuf::from("asked-input")),
        );
        let result = PtySession::spawn_interactive_with(
            OsString::from("missing-shell.exe"),
            &[OsString::from("--own")],
            &[(OsString::from("FAILED_PROGRAM_ONLY"), OsString::from("1"))],
            &[],
            None,
            PtySize::cells(NonZeroU16::new(80).unwrap(), NonZeroU16::new(24).unwrap()),
            Arc::new(|| {}),
            None,
            &recording,
            Some(&|| fallback_args.to_vec()),
            false,
            &[],
            |command, _, _| {
                attempts.push(command);
                Err(PtyError::Backend("refused by the test".into()))
            },
        );
        assert!(result.is_err());
        assert_eq!(attempts.len(), 2, "one attempt and one retry");
        assert_eq!(attempts[0].program, OsString::from("missing-shell.exe"));
        assert_eq!(attempts[0].arguments, [OsString::from("--own")]);
        assert_eq!(attempts[1].program, OsString::from(LAST_RESORT_SHELL));
        assert_eq!(attempts[1].arguments, fallback_args);
        assert!(attempts[1].environment.is_empty());
        // The request travels with the pane, to the retry as well as the first attempt.
        assert!(
            attempts
                .iter()
                .all(|attempt| attempt.recording == recording)
        );

        // A failure the caller says is not recoverable is not retried at all.
        let mut tries = 0;
        let refused = PtySession::spawn_interactive_with(
            OsString::from(LAST_RESORT_SHELL),
            &[],
            &[],
            &[],
            None,
            PtySize::cells(NonZeroU16::new(80).unwrap(), NonZeroU16::new(24).unwrap()),
            Arc::new(|| {}),
            None,
            &PtyRecording::none(),
            None,
            false,
            &[],
            |_, _, _| {
                tries += 1;
                Err(PtyError::Backend("refused by the test".into()))
            },
        );
        assert!(refused.is_err());
        assert_eq!(tries, 1);
    }

    /// RED (H2-NITS round 2) — **`terminal_declarations` is the spawn's own table**: for the same
    /// two layers it answers exactly the declarations the command the spawn builds carries, in the
    /// same order, less every name the profile's layer sets — which is what the Profiles page
    /// lists. No process is started: the seam records the command.
    ///
    /// MUTATION: build `terminal_declarations` from a list of its own (the four identity names
    /// followed by the folio layer, without `layered` / `resolved_environment_layers`) — the
    /// `NO_COLOR` profile's `COLORTERM`/`TERM` come back and the assertion goes red.
    #[test]
    fn the_declarations_a_page_lists_are_the_ones_the_spawn_lays_down() {
        let os = |name: &str, value: &str| (OsString::from(name), OsString::from(value));
        let folio = [
            os("BT_SHELL_INTEGRATION", "login"),
            os("FORCE_HYPERLINK", "1"),
            os("FOLIO_ATTENTION_PIPE", "管道"),
        ];
        for profile in [
            vec![os("TERM", "dumb"), os("FORCE_HYPERLINK", "0")],
            vec![os("NO_COLOR", "1"), os("LANG", "zh_CN.UTF-8")],
            Vec::new(),
        ] {
            let mut spawned = Vec::new();
            let _ = PtySession::spawn_interactive_with(
                OsString::from("shell"),
                &[],
                &folio,
                &profile,
                None,
                PtySize::cells(NonZeroU16::new(80).unwrap(), NonZeroU16::new(24).unwrap()),
                Arc::new(|| {}),
                None,
                &PtyRecording::none(),
                None,
                false,
                &[],
                |command, _, _| {
                    spawned.push(command);
                    Err(PtyError::Backend("refused by the test".into()))
                },
            );
            let (laid, profile_laid) = spawned
                .pop()
                .expect("one attempt")
                .resolved_environment_layers();
            let theirs: Vec<(OsString, OsString)> = laid
                .into_iter()
                .filter(|(name, _)| {
                    !profile_laid
                        .iter()
                        .any(|(mine, _)| environment_key_eq(mine, name))
                })
                .collect();
            assert_eq!(
                terminal_declarations(&folio, &profile),
                theirs,
                "{profile:?}"
            );
        }
    }

    /// RED (T-TEST-SHELL-HYGIENE) — **a test's interactive PowerShell loads no history file and
    /// saves no line.**
    ///
    /// The hygiene directory's history file is seeded with one line before the shell starts.
    /// After the first prompt the line editor is asked how many of its history items came from a
    /// file (`HistoryItem.FromHistoryFile`): none — neither the account's file nor the seeded one,
    /// because a line editor told to save nothing before its first prompt loads nothing either.
    /// That question was itself a typed and accepted line, and the seeded file holds only the
    /// seed afterwards: nothing was saved.
    ///
    /// MUTATIONS: drop `-HistorySavePath` from `test_shell::powershell_hygiene` and the gate
    /// refuses to type (it reads back the account's path); change `SaveNothing` to
    /// `SaveIncrementally` there and it refuses too (it reads back the wrong style); make
    /// `TestShell::establish` return at once with that second mutation in place and the line
    /// editor loads the seed (one item from a file) and appends the typed line to it.
    #[cfg(windows)]
    #[test]
    fn a_tests_powershell_loads_no_history_file_and_saves_no_line() {
        const PROMPT: &str = "BTHYGIENE> ";
        const SEED: &str = "Write-Output BT_SEEDED_HISTORY";
        let hygiene = test_shell::Hygiene::new();
        std::fs::write(hygiene.history_file(), format!("{SEED}\r\n")).unwrap();
        let command = PtyCommand::new(WINDOWS_POWERSHELL)
            .arg("-NoLogo")
            .arg("-NoExit")
            .arg("-Command")
            .arg(format!("function global:prompt {{ '{PROMPT}' }}"));
        let session = TestShell::spawn_in(hygiene, command, size(80, 10)).unwrap();
        let mut oracle = InteractiveOracle {
            session,
            terminal: TerminalAdapter::new(nz32(80), nz32(10)),
            raw_output: Vec::new(),
            pty_replies: Vec::new(),
            cpr_log: Vec::new(),
            cpr_columns: 80,
        };
        oracle.wait_for_current_line(PROMPT.trim_end());
        let start = oracle.raw_output.len();
        // Split in the command and joined in the output, so the echo of the typed line is not
        // read as the answer.
        oracle.write_line(
            "Write-Output ('BT_FROM_' + 'FILE=' + @([Microsoft.PowerShell.PSConsoleReadLine]::\
             GetHistoryItems() | Where-Object FromHistoryFile).Count + ' BTFROMFILE' + 'END')",
        );
        oracle.wait_for_output_since(start, b"BTFROMFILEEND");
        oracle.wait_for_current_line(PROMPT.trim_end());
        let said = String::from_utf8_lossy(&oracle.raw_output[start..]).into_owned();
        let from_file = said
            .split("BT_FROM_FILE=")
            .nth(1)
            .and_then(|rest| rest.split_whitespace().next())
            .unwrap_or_default()
            .to_owned();
        assert_eq!(
            from_file, "0",
            "the line editor loaded history from a file; it said {said:?}"
        );
        let history = oracle.session.hygiene().history_file();
        assert_eq!(
            std::fs::read_to_string(&history).unwrap(),
            format!("{SEED}\r\n"),
            "the line editor saved what was typed into {}",
            history.display()
        );
        // And what a give-up message would say names the shell's module path and its line
        // editor (round 6: a shell that went silent on CI said neither).
        let account = oracle.session.account();
        assert!(
            account.contains("reported PSModulePath ") && account.contains("PSReadLine "),
            "the account names the module path and the line editor: {account}"
        );
    }

    /// RED (T-TEST-SHELL-HYGIENE) — **a PowerShell whose history cannot be turned off is not
    /// typed into, and the test says why.**
    ///
    /// The startup script shadows `Set-PSReadLineOption` with a function that throws, before the
    /// history refusal runs; the refusal writes the reason and exits, and the first write panics
    /// with it.
    ///
    /// MUTATION: make `TestShell::establish` return at once and the write succeeds, so the
    /// expected panic never comes.
    #[cfg(windows)]
    #[test]
    #[should_panic(
        expected = "could not turn its history saving off, so nothing was typed into it"
    )]
    fn a_powershell_that_cannot_refuse_history_is_never_typed_into() {
        let command = PtyCommand::new(WINDOWS_POWERSHELL)
            .arg("-NoLogo")
            .arg("-NoExit")
            .arg("-Command")
            .arg(format!(
                "function global:Set-PSReadLineOption {{ throw 'BT_NO_HISTORY_OPTION' }}; {}",
                test_shell::HYGIENE
            ));
        let mut shell = TestShell::spawn(command, size(80, 10)).unwrap();
        shell.write(b"Write-Output never\r").unwrap();
    }

    /// RED (T-TEST-SHELL-HYGIENE, CI run 37221762304) — **a refused shell says why where a
    /// waiting test can see it**: the reason is on the screen, and `TestShell::account` names it.
    ///
    /// On the runner a shell that never drew its prompt left an empty screen and a silence budget
    /// running out, with the refusal (if that was what happened) only in a file nobody read.
    ///
    /// MUTATIONS: drop the console line from `powershell_hygiene`'s `catch` and the wait gives
    /// up on a silent screen; read no refusal file in `TestShell::account` and the last
    /// assertion fails.
    #[cfg(windows)]
    #[test]
    fn a_refused_shell_says_why_on_its_screen_and_in_its_account() {
        let command = PtyCommand::new(WINDOWS_POWERSHELL)
            .arg("-NoLogo")
            .arg("-NoExit")
            .arg("-Command")
            .arg(format!(
                "function global:Set-PSReadLineOption {{ throw 'BT_NO_HISTORY_OPTION' }}; {}",
                test_shell::HYGIENE
            ));
        let session = TestShell::spawn(command, size(120, 10)).unwrap();
        let mut oracle = InteractiveOracle {
            session,
            terminal: TerminalAdapter::new(nz32(120), nz32(10)),
            raw_output: Vec::new(),
            pty_replies: Vec::new(),
            cpr_log: Vec::new(),
            cpr_columns: 120,
        };
        oracle.wait_for_output_since(0, b"the history refusal failed");
        let account = oracle.session.account();
        assert!(
            account.contains("history refusal refused: BT_NO_HISTORY_OPTION"),
            "{account}"
        );
    }

    #[cfg(windows)]
    #[test]
    fn fallback_retry_is_only_attempted_for_a_resolved_shell_other_than_windows_powershell() {
        // Pins the exact condition `spawn_default_with` retries on. A `WindowsPowerShell`
        // resolution is already `powershell.exe`; retrying it on failure would just repeat the
        // identical, already-failed spawn, so `spawn_default` must propagate that error instead
        // of manufacturing an infinite-seeming loop of one.
        assert!(shell_spawn_failure_should_fall_back(ShellChoice::Override));
        assert!(shell_spawn_failure_should_fall_back(
            ShellChoice::PowerShellCore
        ));
        assert!(!shell_spawn_failure_should_fall_back(
            ShellChoice::WindowsPowerShell
        ));
    }

    /// The same rule read on the other platform, and it is the same rule: everything retries once
    /// except the floor, which has nothing under it to retry against.
    ///
    /// Gated rather than written once for both, because [`ShellChoice`]'s arms are gated — a
    /// single test naming all five would not compile on either platform, which is the property
    /// that makes "the PowerShell path is never reached off Windows" checkable instead of
    /// claimed.
    #[cfg(unix)]
    #[test]
    fn fallback_retry_is_only_attempted_for_a_resolved_shell_other_than_the_bourne_shell() {
        assert!(shell_spawn_failure_should_fall_back(ShellChoice::Override));
        assert!(shell_spawn_failure_should_fall_back(ShellChoice::UserShell));
        assert!(shell_spawn_failure_should_fall_back(
            ShellChoice::SystemShell
        ));
        assert!(!shell_spawn_failure_should_fall_back(
            ShellChoice::BourneShell
        ));
        // And the named-program half of the same rule: `/bin/sh` is the retry, and a different
        // program that happens to be called `sh` is not it.
        assert!(program_is_the_last_resort_shell(OsStr::new("/bin/sh")));
        assert!(!program_is_the_last_resort_shell(OsStr::new(
            "/usr/local/bin/sh"
        )));
        assert!(!program_is_the_last_resort_shell(OsStr::new("/bin/zsh")));
    }

    /// RED (T-KEYBOARD-RECORDS, review round 3) — **the packaged pair is `Shipped` and the
    /// operating system's ConPTY is `Inbox`**: the one fact the key encoder reads to decide
    /// whether a pane may be sent win32-input-mode records.
    ///
    /// MUTATION: map `ConPtySource::System` to `ConPtyKind::Shipped`.
    #[cfg(windows)]
    #[test]
    fn the_packaged_conpty_is_shipped_and_the_system_one_is_inbox() {
        assert_eq!(
            ConPtyKind::of(&ConPtySource::Sidecar {
                dll: std::path::PathBuf::from("conpty.dll"),
            }),
            ConPtyKind::Shipped
        );
        assert_eq!(ConPtyKind::of(&ConPtySource::System), ConPtyKind::Inbox);
        // This test executable has the pair beside it, so the process never fell back.
        assert_eq!(conpty_fallback_reason(), None);
    }

    /// Windows: `CONPTY_SIDECAR_VERSION` and `ConPtySource::Sidecar` are
    /// re-exported from `portable_pty::win`, which exists only there. The
    /// crate's own unix arm answers `ConPtySource::NotWindows`, and there is
    /// no sidecar to have a version.
    #[cfg(windows)]
    #[test]
    fn sidecar_resize_keeps_history_navigation_on_a_clean_prompt_line() {
        let source = conpty_source();
        assert_eq!(CONPTY_SIDECAR_VERSION, "1.25.260710002-preview");
        assert!(
            matches!(source, ConPtySource::Sidecar { .. }),
            "test executable must have the pinned ConPTY sidecar beside it; selected {}",
            source
        );
        let evidence = run_resize_cursor_oracle();
        eprintln!("BT_CONPTY_ORACLE {source} evidence={evidence:?}");
        assert_eq!(
            evidence.synchronization_dsr_requests, 2,
            "each of the two committed ConPTY resizes must request one cursor synchronization: {evidence:?}"
        );
        assert!(
            evidence.synchronization_replies.contains('R'),
            "terminal did not answer ConPTY's DSR with a CPR: {evidence:?}"
        );
        assert_resize_cursor_outcome_contract(&evidence);
    }

    /// The outcome every ConPTY implementation owes after a resize storm, independent of *how* it
    /// resynchronizes the cursor. Kept separate from the mechanism assertions because the two
    /// implementations reach this contract by different means: the pinned sidecar asks the terminal
    /// `CSI 6 n` and adopts the reply (`microsoft/terminal#19535`), while the Windows inbox
    /// implementation repaints the whole viewport and places the cursor itself.
    #[cfg(windows)]
    fn assert_resize_cursor_outcome_contract(evidence: &CursorOracleEvidence) {
        assert_eq!(
            evidence.typed_line,
            format!("{ORACLE_PROMPT}{ORACLE_EDITING_PREFIX}{ORACLE_POST_RESIZE_INPUT}"),
            "post-resize relative input was not echoed on the current prompt; screen={:?}: {evidence:?}",
            evidence.typed_screen
        );
        assert_eq!(
            evidence.recalled_line,
            format!("{ORACLE_PROMPT}{ORACLE_HISTORY_COMMAND}"),
            "CSI A mixed history text into the wrong prompt row; screen={:?}, output={:?}: {evidence:?}",
            evidence.recalled_screen,
            evidence.synchronization_output
        );
        let typed_prompt_row = evidence
            .typed_cursor
            .row
            .saturating_sub((evidence.typed_line.chars().count() / 96) as u32);
        let recalled_prompt_row = evidence
            .recalled_cursor
            .row
            .saturating_sub((evidence.recalled_line.chars().count() / 96) as u32);
        assert_eq!(
            recalled_prompt_row, typed_prompt_row,
            "history recall moved to a stale prompt row: {evidence:?}"
        );
        assert_eq!(
            &evidence.recalled_screen[..typed_prompt_row as usize],
            &evidence.typed_screen[..typed_prompt_row as usize],
            "history recall overwrote content above the active prompt row: {evidence:?}"
        );
        assert_eq!(
            evidence.cleared_line,
            format!("{ORACLE_PROMPT}{ORACLE_EDITING_PREFIX}{ORACLE_POST_RESIZE_INPUT}"),
            "CSI B did not restore the post-resize input on its prompt row; screen={:?}: {evidence:?}",
            evidence.cleared_screen
        );
    }

    /// What the Windows inbox implementation does with the same oracle, measured rather than
    /// assumed. This test used to assert the `#18725` failure shape as a known-bad record; on
    /// Windows 11 build 26200 that shape no longer occurs, so asserting it would have pinned a
    /// falsehood. What survives of `#18725` here is a *mechanism* divergence, not an outcome one:
    /// the inbox implementation never asks for a cursor position report, and instead emits an
    /// unsolicited full-viewport repaint terminated by an absolute CUP on every resize (see the
    /// `stage=on-narrow` evidence of `narrow_resize_conpty_reflow_probe` under
    /// `BT_CONPTY_FORCE_SYSTEM=1`).
    ///
    /// The pin therefore no longer rests on this oracle's outcome. It rests on the repaint traffic
    /// that mechanism implies: one full viewport per committed resize, arriving mid-transaction,
    /// which is exactly the traffic `docs/M1.8-resize-visual-stability.md` records the sidecar as
    /// not producing. Anyone proposing to flip the default to the inbox implementation must re-run
    /// the M1.8 resize-stability corpus, not just this oracle.
    #[cfg(windows)]
    #[test]
    #[ignore = "upstream A/B record: drives a real interactive PowerShell through the inbox ConPTY"]
    fn system_conpty_resize_cursor_outcome_matches_the_sidecar_contract() {
        assert!(
            std::env::var_os("BT_CONPTY_FORCE_SYSTEM").is_some(),
            "run in a fresh process with BT_CONPTY_FORCE_SYSTEM=1"
        );
        assert_eq!(conpty_source(), ConPtySource::System);
        let evidence = run_resize_cursor_oracle();
        eprintln!("BT_CONPTY_ORACLE {} evidence={evidence:?}", conpty_source());
        assert_eq!(
            evidence.synchronization_dsr_requests, 0,
            "the inbox implementation is expected to resynchronize by repaint, not by DSR; a nonzero \
             count means it adopted the `#19535` handshake and this record needs revisiting: {evidence:?}"
        );
        assert_resize_cursor_outcome_contract(&evidence);
    }

    /// The 49-column hard-terminated row the narrow-reflow probe writes. Deliberately longer than
    /// the narrow width it is then squeezed into, and self-indexing so a wrap point is readable.
    const NARROW_PROBE_LINE: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvw";
    const NARROW_PROBE_WIDE: u16 = 104;
    const NARROW_PROBE_NARROW: u16 = 45;

    fn escaped(bytes: &[u8]) -> String {
        String::from_utf8_lossy(bytes)
            .chars()
            .map(|c| match c {
                '\x1b' => "<ESC>".to_owned(),
                '\r' => "<CR>".to_owned(),
                '\n' => "<LF>".to_owned(),
                '\x07' => "<BEL>".to_owned(),
                c if (c as u32) < 0x20 => format!("<{:02X}>", c as u32),
                c => c.to_string(),
            })
            .collect()
    }

    fn occupied_rows(rows: &[String]) -> Vec<(usize, String)> {
        rows.iter()
            .enumerate()
            .filter(|(_, row)| !row.trim_end().is_empty())
            .map(|(index, row)| (index, row.trim_end().to_owned()))
            .collect()
    }

    /// Ground-truth probe for narrow-resize reflow (dev-gated; run with `--ignored --nocapture`).
    ///
    /// Question: when a real ConPTY narrows below the length of a *hard-terminated* row that is
    /// already on screen, does conhost re-wrap that row (pushing everything below it down), does it
    /// repaint at all, and where does it then address the prompt with absolute CUP?
    ///
    /// What it answered, on the pinned sidecar ConPTY (`CONPTY_SIDECAR_VERSION`):
    ///
    /// * conhost **does** re-wrap a hard-terminated row that is longer than the new width. A
    ///   49-column row narrowed to 45 becomes two buffer rows (45 + 4) and every row below it moves
    ///   down. The `WRAPLINE`-agnostic split bt-term inherits from the vendored grid is therefore
    ///   the faithful rule, not a divergence. Widening straight back restores the original rows
    ///   exactly, so the reflow is lossless in both directions.
    /// * conhost's viewport origin stays at buffer row 0 across the narrowing: the rows the reflow
    ///   added are absorbed by the blank region at the bottom, nothing scrolls into scrollback.
    /// * the sidecar emits **nothing at all** on resize. It resynchronizes only later, by asking the
    ///   terminal `CSI 6 n` and adopting the answer, which makes this terminal's post-reflow cursor
    ///   row the coordinate the child then renders against.
    /// * the inbox/system ConPTY (`BT_CONPTY_FORCE_SYSTEM=1`) instead repaints the whole viewport
    ///   on resize and places the cursor itself: `CSI ?25l`, `CSI 8;rows;cols t`, `CSI H`, every row
    ///   followed by `EL` and CRLF, then an absolute CUP and `CSI ?25h`. Repaint-on-resize is thus
    ///   ConPTY-implementation dependent; do not build terminal-side rules on the assumption that
    ///   either happens.
    ///
    /// Stages (F)–(H) then ask the question that decides ownership: *is the divergence ours?*
    ///
    /// * Resizing the local grid and the pseudoconsole directly (stages A–E, `resize_both`) does
    ///   diverge. The vendored grid is bottom-anchored — `shrink_columns` pushes every row the
    ///   reflow adds out through the top of the viewport into scrollback — while conhost grows
    ///   downward into the blank tail. After a 104→46 narrowing our viewport was one row short of
    ///   conhost's, and because the sidecar adopts our CPR, conhost's own buffer then took the
    ///   child's next write on the wrong row.
    /// * The application never resizes that way. `resize_at` opens a transaction, the coalesced
    ///   pseudoconsole size is committed by `mark_pty_resize_requested_at`, and the vendor
    ///   reconcile in between (`reconcile_resize_transaction_to_viewport`) re-evaluates height
    ///   after the final-width reflow. Through that path (stages F–H) our viewport is row-for-row
    ///   identical to conhost's buffer, our CPR is the row conhost itself would have chosen, and
    ///   the child's redraw lands on the prompt row — under both implementations, for a single
    ///   resize, for the recording's nine-step drag, pumped or unpumped, for a plain keystroke and
    ///   for a wrapping history recall. The reconcile is the seam that keeps ConPTY's absolute
    ///   addressing meaningful; nothing else in the resize path may be allowed to skip it.
    ///
    /// This is an observation harness, not a behaviour assertion on conhost: the assertions below
    /// only check that the probe actually produced the evidence it claims to produce. Read the
    /// `BT_CONPTY_NARROW_PROBE` lines on stderr for the raw byte and buffer evidence.
    #[test]
    #[ignore = "dev probe: drives a real interactive PowerShell through ConPTY; host-timing sensitive"]
    fn narrow_resize_conpty_reflow_probe() {
        // Each question gets a fresh child: ConPTY re-emits already-visible text when a later write
        // reflows it, so reusing one child would let a stale repaint answer a newer question.

        // (A) Narrow only. What did conhost do to the two over-long hard-terminated rows?
        let mut narrowed = narrow_probe_child();
        let mark = narrowed.raw_output.len();
        narrowed.resize_both(NARROW_PROBE_NARROW, 26);
        narrowed.pump_for(Duration::from_millis(750));
        eprintln!(
            "BT_CONPTY_NARROW_PROBE stage=on-narrow width={NARROW_PROBE_NARROW} emitted={:?}",
            escaped(&narrowed.raw_output[mark..])
        );
        narrowed.probe_buffer_dump("narrow", 6);

        // (B) Narrow, then widen straight back with nothing written in between. Is the clipped tail
        //     restored, and does the buffer return to its original row assignment?
        let mut round_trip = narrow_probe_child();
        round_trip.resize_both(NARROW_PROBE_NARROW, 26);
        round_trip.pump_for(Duration::from_millis(400));
        let mark = round_trip.raw_output.len();
        round_trip.resize_both(NARROW_PROBE_WIDE, 26);
        round_trip.pump_for(Duration::from_millis(750));
        eprintln!(
            "BT_CONPTY_NARROW_PROBE stage=on-widen width={NARROW_PROBE_WIDE} emitted={:?}",
            escaped(&round_trip.raw_output[mark..])
        );
        round_trip.probe_buffer_dump("widened", 6);

        // (C) Narrow, then make the line editor redraw. The absolute CUP row it picks is what our
        //     grid must agree with, because that redraw lands on whatever row we put there.
        let mut edited = narrow_probe_child();
        let wide_rows = edited.terminal.visible_text();
        let wide_cursor = edited.terminal.cursor();
        eprintln!(
            "BT_CONPTY_NARROW_PROBE stage=wide width={NARROW_PROBE_WIDE} cursor={wide_cursor:?} rows={:?}",
            occupied_rows(&wide_rows)
        );
        edited.resize_both(NARROW_PROBE_NARROW, 26);
        edited.pump_for(Duration::from_millis(400));
        let mark = edited.raw_output.len();
        edited.session.write(b"Z").unwrap();
        edited.pump_for(Duration::from_millis(750));
        eprintln!(
            "BT_CONPTY_NARROW_PROBE stage=narrow-keystroke emitted={:?} local_cursor={:?} local_rows={:?}",
            escaped(&edited.raw_output[mark..]),
            edited.terminal.cursor(),
            occupied_rows(&edited.terminal.visible_text())
        );
        edited.session.write(b"").unwrap();
        edited.pump_until_quiet(Duration::from_secs(10));
        edited.probe_buffer_dump("after-keystroke", 6);

        // (D) The recording's exact shape: one hard-terminated 49-column line with the prompt
        //     directly beneath it and nothing above, narrowed to 46 the way the seat gesture did.
        let mut recording = narrow_probe_clean_child();
        eprintln!(
            "BT_CONPTY_NARROW_PROBE stage=recording-wide cursor={:?} rows={:?}",
            recording.terminal.cursor(),
            occupied_rows(&recording.terminal.visible_text())
        );
        recording.resize_both(46, 26);
        recording.pump_for(Duration::from_millis(750));
        eprintln!(
            "BT_CONPTY_NARROW_PROBE stage=recording-narrow local_cursor={:?} local_rows={:?}",
            recording.terminal.cursor(),
            occupied_rows(&recording.terminal.visible_text())
        );
        recording.probe_buffer_dump("recording", 4);

        // (E) The recording's shape *and* the gesture that follows it: one keystroke into
        //     PSReadLine after the narrowing. The line editor redraws its input at an absolute
        //     row it derived from the console it can see; whether that row is the prompt row
        //     this terminal actually has is the whole question.
        let mut recording_edit = narrow_probe_clean_child();
        recording_edit.resize_both(46, 26);
        recording_edit.pump_for(Duration::from_millis(400));
        let mark = recording_edit.raw_output.len();
        recording_edit.session.write(b"Z").unwrap();
        recording_edit.pump_for(Duration::from_millis(750));
        eprintln!(
            "BT_CONPTY_NARROW_PROBE stage=recording-keystroke source={} emitted={:?} local_cursor={:?} local_rows={:?}",
            conpty_source(),
            escaped(&recording_edit.raw_output[mark..]),
            recording_edit.terminal.cursor(),
            occupied_rows(&recording_edit.terminal.visible_text())
        );
        recording_edit.session.write(b"\x03").unwrap();
        recording_edit.pump_until_quiet(Duration::from_secs(10));
        recording_edit.probe_buffer_dump("recording-keystroke", 5);

        // (F) The same shape driven the way the application actually drives it: a resize
        //     transaction around many projected local widths, one committed pseudoconsole size,
        //     and the vendor reconcile in between. This is the only staging whose disagreement
        //     with the `*-dump` line is a real product bug.
        for (label, storm) in [
            ("single", &[46u16][..]),
            (
                "storm",
                &[51, 47, 45, 27, 46, 50, 49, 27, 46, 64, 54, 52, 46][..],
            ),
        ] {
            let mut app = narrow_probe_clean_child();
            app.terminal.begin_resize_transaction();
            for width in storm {
                app.resize_terminal(*width, 26);
                app.pump_for(Duration::from_millis(4));
            }
            app.resize_conpty(46, 26);
            app.terminal.reconcile_resize_transaction_to_viewport();
            app.pump_for(Duration::from_millis(400));
            eprintln!(
                "BT_CONPTY_NARROW_PROBE stage=app-{label}-narrow local_cursor={:?} local_rows={:?}",
                app.terminal.cursor(),
                occupied_rows(&app.terminal.visible_text())
            );
            let mark = app.raw_output.len();
            app.session.write(b"Z").unwrap();
            app.pump_for(Duration::from_millis(750));
            eprintln!(
                "BT_CONPTY_NARROW_PROBE stage=app-{label}-keystroke emitted={:?} local_cursor={:?} local_rows={:?}",
                escaped(&app.raw_output[mark..]),
                app.terminal.cursor(),
                occupied_rows(&app.terminal.visible_text())
            );
            app.session.write(b"\x03").unwrap();
            app.pump_until_quiet(Duration::from_secs(10));
            app.terminal.finish_resize_transaction();
            app.probe_buffer_dump(&format!("app-{label}"), 5);
        }

        // (G) The seat recording replayed as a live child: its 39-column prompt, its drag (each
        //     step resizes the pseudoconsole, exactly as the `# RESIZE` markers record), and then
        //     one keystroke. The line editor's redraw carries an absolute row; whether that row is
        //     the prompt row is the whole user-visible difference between the two ConPTYs.
        let mut seat = narrow_probe_seat_child();
        eprintln!(
            "BT_CONPTY_NARROW_PROBE stage=seat-wide source={} cursor={:?} rows={:?}",
            conpty_source(),
            seat.terminal.cursor(),
            occupied_rows(&seat.terminal.visible_text())
        );
        seat.terminal.begin_resize_transaction();
        for width in [51u16, 47, 45, 27, 46, 50, 49, 27, 46] {
            seat.resize_terminal(width, 26);
            seat.resize_conpty(width, 26);
            seat.terminal.reconcile_resize_transaction_to_viewport();
            seat.pump_for(Duration::from_millis(60));
        }
        eprintln!(
            "BT_CONPTY_NARROW_PROBE stage=seat-narrow local_cursor={:?} local_rows={:?}",
            seat.terminal.cursor(),
            occupied_rows(&seat.terminal.visible_text())
        );
        let mark = seat.raw_output.len();
        seat.session.write(b"Z").unwrap();
        seat.pump_for(Duration::from_millis(750));
        eprintln!(
            "BT_CONPTY_NARROW_PROBE stage=seat-keystroke emitted={:?} local_cursor={:?} local_rows={:?}",
            escaped(&seat.raw_output[mark..]),
            seat.terminal.cursor(),
            occupied_rows(&seat.terminal.visible_text())
        );

        // (H) The same seat drag with the terminal never servicing the pipe in between, so the
        //     keystroke reaches the child in the same wake-up as the resize. On the sidecar the
        //     child's own cursor read then races a cursor-position round trip that has not even
        //     been asked yet; on the inbox implementation there is no round trip to race.
        let mut race = narrow_probe_seat_child();
        race.session.write(SEAT_TYPED.as_bytes()).unwrap();
        race.pump_for(Duration::from_millis(400));
        race.terminal.begin_resize_transaction();
        for width in [51u16, 47, 45, 27, 46, 50, 49, 27, 46] {
            race.resize_terminal(width, 26);
            race.resize_conpty(width, 26);
        }
        race.terminal.reconcile_resize_transaction_to_viewport();
        let mark = race.raw_output.len();
        race.session.write(b"Z").unwrap();
        race.pump_for(Duration::from_millis(1500));
        eprintln!(
            "BT_CONPTY_NARROW_PROBE stage=race-keystroke source={} emitted={:?} local_cursor={:?} local_rows={:?}",
            conpty_source(),
            escaped(&race.raw_output[mark..]),
            race.terminal.cursor(),
            occupied_rows(&race.terminal.visible_text())
        );

        assert!(
            wide_rows
                .iter()
                .any(|row| row.trim_end() == NARROW_PROBE_LINE),
            "probe never got its hard-terminated row on screen: {:?}",
            occupied_rows(&wide_rows)
        );
    }

    /// Startup script shared by the probe children: a short prompt whose absolute row is easy to
    /// read out of a CUP, plus `BTDUMP`, which reads conhost's own buffer and viewport back to us.
    const PROBE_STARTUP_COMMON: &str = concat!(
        "function global:prompt { 'BTP> ' }; ",
        "function global:BTDUMP { param($n) $ui=$Host.UI.RawUI; ",
        "$w=$ui.BufferSize.Width; $bh=$ui.BufferSize.Height; ",
        "$wp=$ui.WindowPosition; $ws=$ui.WindowSize; $cp=$ui.CursorPosition; ",
        "$r=New-Object System.Management.Automation.Host.Rectangle 0,0,($w-1),($n-1); ",
        "$c=$ui.GetBufferContents($r); ",
        "$t=(0..($n-1) | ForEach-Object { $y=$_; ",
        "'R'+$y+'<'+(-join (0..($w-1) | ForEach-Object { $c[$y,$_].Character })).TrimEnd()+'>' ",
        "}) -join ' '; ",
        "Write-Output ('BTDUMPBEGIN w='+$w+' bh='+$bh+' wp='+$wp.X+','+$wp.Y",
        "+' ws='+$ws.Width+'x'+$ws.Height+' cp='+$cp.X+','+$cp.Y+' '+$t+'BTDUMPEND') };",
    );

    /// The seat recording's shape: the over-long hard-terminated row is printed by the startup
    /// script, so the prompt sits directly beneath it with nothing above and no command echo.
    fn narrow_probe_clean_child() -> InteractiveOracle {
        let startup = format!("{PROBE_STARTUP_COMMON} Write-Host '{NARROW_PROBE_LINE}'");
        let mut oracle = InteractiveOracle::spawn_with(&startup, NARROW_PROBE_WIDE, 26);
        oracle.wait_for_current_line("BTP>");
        oracle.pump_until_quiet(Duration::from_secs(10));
        oracle
    }

    /// The seat recording's own geometry: a 39-column prompt (the width of
    /// `(base) PS D:\Developer\lunar-workshop> `) directly beneath one 49-column hard-terminated
    /// row. Prompt width is the variable that decides whether a stale absolute row anchor is
    /// visible: the line editor re-addresses column 39 on whatever row it still believes in.
    const SEAT_PROMPT: &str = "BTSEAT D:\\Developer\\lunar-workshop> ";

    /// Typed at the wide width before the drag, so the line editor enters the resize holding a
    /// non-empty buffer and a previous render — and long enough that re-rendering it past the
    /// 43-column prompt wraps onto a second physical row at the narrow width, which is what the
    /// recording's redraw had to do.
    const SEAT_TYPED: &str = "BT_SEAT_TYPED_INPUT_LONG_ENOUGH_TO_WRAP";

    /// The recording's prompt is not one string: a conda hook writes `(base) ` with `Write-Host`
    /// and the prompt function returns the rest, so the line editor's own idea of the prompt is
    /// shorter than the column its cursor actually starts in. Reproduce that split exactly.
    fn narrow_probe_seat_child() -> InteractiveOracle {
        let startup = format!(
            "function global:prompt {{ Write-Host -NoNewline '(base) '; '{SEAT_PROMPT}' }}; \
             Write-Host '{NARROW_PROBE_LINE}'"
        );
        let mut oracle =
            InteractiveOracle::spawn_shell_with("pwsh.exe", &startup, NARROW_PROBE_WIDE, 26);
        oracle.wait_for_current_line(&format!("(base) {}", SEAT_PROMPT.trim_end()));
        oracle.pump_until_quiet(Duration::from_secs(10));
        oracle
    }

    /// A live child parked at a prompt with one hard-terminated row on screen that is longer than
    /// the width the probe is about to narrow to.
    fn narrow_probe_child() -> InteractiveOracle {
        let mut oracle = InteractiveOracle::spawn_with(PROBE_STARTUP_COMMON, NARROW_PROBE_WIDE, 26);
        oracle.wait_for_current_line("BTP>");
        oracle.pump_until_quiet(Duration::from_secs(10));
        let start = oracle.raw_output.len();
        oracle.write_line(&format!("Write-Output '{NARROW_PROBE_LINE}'"));
        oracle.wait_for_output_since(start, NARROW_PROBE_LINE.as_bytes());
        oracle.pump_until_quiet(Duration::from_secs(10));
        oracle.wait_for_current_line("BTP>");
        oracle
    }

    /// One profile shape the corruption hunt can put a real shell into. The reconstruction shapes
    /// isolate single ingredients; `RealCondaIntegration` runs the host's own conda hook and the
    /// real integration script. The host's own `$PROFILE` chain is no longer a shape: a test does
    /// not run the user's startup files (T-TEST-SHELL-HYGIENE).
    #[derive(Clone, Copy, Debug, Eq, PartialEq)]
    enum ProfileScenario {
        /// A plain one-part prompt, no integration: the control.
        Bare,
        /// A conda-style two-part prompt: a profile function writes its prefix with `Write-Host`
        /// and returns the rest, so the column the cursor starts in is wider than the string the
        /// line editor was handed.
        Conda,
        /// Folio's own OSC 133 / OSC 7 wrappers over a plain prompt.
        Integration,
        /// Both, in the order `$PROFILE` produces them: conda's `profile.ps1` first, our
        /// dot-source from `Microsoft.PowerShell_profile.ps1` second.
        CondaIntegration,
        /// The host's real conda hook plus the real integration script, same order.
        RealCondaIntegration,
    }

    impl ProfileScenario {
        fn label(self) -> &'static str {
            match self {
                Self::Bare => "bare",
                Self::Conda => "conda",
                Self::Integration => "integration",
                Self::CondaIntegration => "conda+integration",
                Self::RealCondaIntegration => "real-conda+real-integration",
            }
        }

        /// Whether the probe can predict the prompt text, or has to read it off the settled screen.
        fn synthetic_prompt(self) -> Option<String> {
            match self {
                Self::Bare | Self::Integration => Some(PROFILE_PROBE_PROMPT.to_owned()),
                Self::Conda | Self::CondaIntegration => {
                    Some(format!("(base) {PROFILE_PROBE_PROMPT}"))
                }
                Self::RealCondaIntegration => None,
            }
        }
    }

    #[derive(Clone, Copy, Debug, Eq, PartialEq)]
    struct ProfileShape {
        scenario: ProfileScenario,
        /// A screen already full of scrollback, some of it long enough to re-wrap at the narrow
        /// width. Reflow then scrolls the prompt, which is what a stale anchor is measured against.
        filled: bool,
    }

    impl ProfileShape {
        fn label(&self) -> String {
            format!("{} filled={}", self.scenario.label(), self.filled)
        }
    }

    /// The reporting host's own prompt, minus the conda prefix that the hook writes separately.
    const PROFILE_PROBE_PROMPT: &str = "PS D:\\Developer\\lunar-workshop> ";
    /// The line the user's screenshot shows being overwritten; it is conda's own startup noise.
    const PROFILE_PROBE_NOISE: &str = "Did not find path entry D:\\Kit\\Base\\anaconda3\\bin";
    /// The command in the user's screenshot: typed, never submitted, and long enough that the
    /// prompt plus the input wraps once the pane narrows.
    const PROFILE_PROBE_TYPED: &str =
        "echo D:\\Developer\\lunar-workshop\\local-images\\sunset.svg";
    /// The same command, long enough that prompt plus input **already** occupies two rows at
    /// `PROFILE_PROBE_WIDE`. This is the one property of the reported gesture that no earlier probe
    /// shape varied: `PROFILE_PROBE_TYPED` is deliberately short enough to fit on one row until the
    /// pane narrows, and a line editor that re-derives its render anchor from the post-resize
    /// cursor is only wrong by the number of rows the input occupied *before* the resize.
    const PROFILE_PROBE_TYPED_WRAPPED: &str =
        "echo D:\\Developer\\lunar-workshop\\local-images\\sunset-wrapped2.svg";
    const PROFILE_PROBE_WIDE: u16 = 100;
    const PROFILE_PROBE_NARROW: u16 = 70;
    const PROFILE_PROBE_ROWS: u16 = 26;

    fn integration_script_path() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("scripts")
            .join("shell-integration")
            .join("folio.ps1")
    }

    /// Rebuild the reporting host's profile in one `-Command` startup: the base prompt, conda's
    /// `Write-Host`-prefixed wrapper around it, then our integration script wrapping *that* — the
    /// same order `$PROFILE` produces, because `profile.ps1` (conda) runs before
    /// `Microsoft.PowerShell_profile.ps1` (our dot-source).
    fn profile_probe_startup(shape: ProfileShape) -> String {
        let mut startup = String::new();
        match shape.scenario {
            ProfileScenario::Bare | ProfileScenario::Integration => {
                startup.push_str(&format!(
                    "function global:prompt {{ '{PROFILE_PROBE_PROMPT}' }}; "
                ));
            }
            ProfileScenario::Conda | ProfileScenario::CondaIntegration => {
                startup.push_str(&format!(
                    "function global:prompt {{ '{PROFILE_PROBE_PROMPT}' }}; "
                ));
                startup.push_str(
                    "$global:BTBASEPROMPT = (Get-Command prompt -CommandType Function).ScriptBlock; \
                     function global:prompt { Write-Host -NoNewline '(base) '; \
                     & $global:BTBASEPROMPT }; ",
                );
            }
            ProfileScenario::RealCondaIntegration => {
                startup.push_str(
                    "$btconda = Get-Command conda.exe -ErrorAction SilentlyContinue; \
                     if ($btconda) { (& $btconda.Source shell.powershell hook) | Out-String | \
                     Invoke-Expression }; ",
                );
            }
        }
        if matches!(
            shape.scenario,
            ProfileScenario::Integration
                | ProfileScenario::CondaIntegration
                | ProfileScenario::RealCondaIntegration
        ) {
            startup.push_str(&format!(". '{}'; ", integration_script_path().display()));
        }
        if shape.filled {
            startup.push_str(
                "0..17 | ForEach-Object { Write-Host (('BTSHORT{0:D2} ' -f $_) + ('s' * 26)) }; \
                 0..2 | ForEach-Object { Write-Host (('BTLONG{0:D2} ' -f $_) + ('L' * 66)) }; ",
            );
        }
        startup.push_str(&format!("Write-Host '{PROFILE_PROBE_NOISE}'"));
        startup
    }

    /// Park a live child at its prompt and report what that prompt's text actually is. A shape the
    /// probe cannot predict (the host's own profile) is read off the settled screen rather than
    /// asserted, so an unexpected prompt is an observation instead of a panic.
    fn profile_probe_child(
        shell: &str,
        shape: ProfileShape,
        columns: u16,
        rows: u16,
    ) -> Option<(InteractiveOracle, String)> {
        let mut oracle = InteractiveOracle::spawn_shell_with(
            shell,
            &profile_probe_startup(shape),
            columns,
            rows,
        );
        let expected = shape.scenario.synthetic_prompt();
        let deadline = Instant::now() + Duration::from_secs(25);
        while Instant::now() < deadline {
            oracle.pump_once();
            let settled = match &expected {
                Some(prompt) => oracle.current_line() == prompt.trim_end(),
                None => oracle.current_line().ends_with('>'),
            };
            if settled {
                oracle.pump_until_quiet(Duration::from_secs(10));
                let line = oracle.current_line();
                let still_settled = match &expected {
                    Some(prompt) => line == prompt.trim_end(),
                    None => line.ends_with('>'),
                };
                if still_settled {
                    // The trailing space a prompt ends with is trimmed out of the grid row, and
                    // every prompt this probe drives ends in one.
                    return Some((oracle, format!("{line} ")));
                }
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        eprintln!(
            "BT_CONPTY_PROFILE_PROBE shell={shell} {} SETUP-FAILED line={:?} rows={:?}",
            shape.label(),
            oracle.current_line(),
            occupied_rows(&oracle.terminal.visible_text())
        );
        None
    }

    #[derive(Debug)]
    struct ProfileProbeOutcome {
        shell: String,
        shape: ProfileShape,
        clean: bool,
        input_line: String,
        expected_input_line: String,
        noise_intact: bool,
        emitted: String,
        before_rows: Vec<(usize, String)>,
        settled_rows: Vec<(usize, String)>,
        final_rows: Vec<(usize, String)>,
        final_cursor: TerminalCursor,
    }

    /// Concatenate the visual rows the prompt's logical line occupies, from the row the prompt
    /// starts on through the cursor row. A stale render anchor shows up here as either a missing
    /// prompt row or a prompt line with foreign text spliced into it.
    fn profile_probe_input_line(oracle: &InteractiveOracle, prompt: &str) -> String {
        let opening = prompt.trim_end();
        let rows = oracle.terminal.visible_text();
        let cursor_row = (oracle.terminal.cursor().row as usize).min(rows.len().saturating_sub(1));
        (0..=cursor_row)
            .rev()
            .find(|row| rows[*row].starts_with(opening))
            .map(|start| rows[start..=cursor_row].concat())
            .unwrap_or_default()
    }

    /// One run of the user's exact gesture: type without submitting, drag the divider narrower by
    /// thirty columns through a resize transaction (many local widths, one committed pseudoconsole
    /// size, the vendor reconcile in between — the product's own path), then one more keystroke.
    fn run_profile_probe(shell: &str, shape: ProfileShape) -> Option<ProfileProbeOutcome> {
        let (mut oracle, prompt) =
            profile_probe_child(shell, shape, PROFILE_PROBE_WIDE, PROFILE_PROBE_ROWS)?;

        oracle
            .session
            .write(PROFILE_PROBE_TYPED.as_bytes())
            .unwrap();
        oracle.pump_for(Duration::from_millis(400));
        let before_rows = occupied_rows(&oracle.terminal.visible_text());

        let drag = [96u16, 91, 87, 84, 80, 77, 74, 72, PROFILE_PROBE_NARROW];
        oracle.terminal.begin_resize_transaction();
        for width in drag {
            oracle.resize_terminal(width, PROFILE_PROBE_ROWS);
            oracle.pump_for(Duration::from_millis(4));
        }
        oracle.resize_conpty(PROFILE_PROBE_NARROW, PROFILE_PROBE_ROWS);
        oracle.terminal.reconcile_resize_transaction_to_viewport();
        oracle.pump_for(Duration::from_millis(500));
        oracle.terminal.finish_resize_transaction();
        let settled_rows = occupied_rows(&oracle.terminal.visible_text());

        let mark = oracle.raw_output.len();
        oracle.session.write(b"Z").unwrap();
        oracle.pump_for(Duration::from_millis(900));

        let input_line = profile_probe_input_line(&oracle, &prompt);
        let expected_input_line = format!("{prompt}{PROFILE_PROBE_TYPED}Z");
        let final_rows = occupied_rows(&oracle.terminal.visible_text());
        let noise_intact = final_rows
            .iter()
            .any(|(_, row)| row.trim_end() == PROFILE_PROBE_NOISE)
            || final_rows
                .windows(2)
                .any(|pair| format!("{}{}", pair[0].1, pair[1].1).contains(PROFILE_PROBE_NOISE));
        Some(ProfileProbeOutcome {
            shell: shell.to_owned(),
            shape,
            clean: input_line == expected_input_line && noise_intact,
            input_line,
            expected_input_line,
            noise_intact,
            emitted: escaped(&oracle.raw_output[mark..]),
            before_rows,
            settled_rows,
            final_rows,
            final_cursor: oracle.terminal.cursor(),
        })
    }

    /// Dev probe for the corruption the user hits every time they narrow a pane mid-edit, run
    /// against the *reporting host's own profile shape* rather than a sterile prompt.
    ///
    /// Read the `BT_CONPTY_PROFILE_PROBE` lines on stderr. Each row of the sweep is one live child;
    /// the shapes isolate whether the conda-style two-part prompt, Folio's own shell
    /// integration, the host's real conda hook, or a screen full of scrollback is what turns a
    /// narrowing resize into a stale render anchor.
    #[test]
    #[ignore = "dev probe: drives real interactive shells through ConPTY; host-timing sensitive"]
    fn profile_shape_narrow_resize_probe() {
        let source = conpty_source();
        let mut outcomes = Vec::new();
        for shell in ["powershell.exe", "pwsh.exe"] {
            for filled in [false, true] {
                for scenario in [
                    ProfileScenario::Bare,
                    ProfileScenario::Conda,
                    ProfileScenario::Integration,
                    ProfileScenario::CondaIntegration,
                    ProfileScenario::RealCondaIntegration,
                ] {
                    let shape = ProfileShape { scenario, filled };
                    let Some(outcome) = run_profile_probe(shell, shape) else {
                        continue;
                    };
                    eprintln!(
                        "BT_CONPTY_PROFILE_PROBE source={source} shell={shell} {} clean={} \
                         input={:?} expected={:?} noise_intact={} cursor={:?}",
                        shape.label(),
                        outcome.clean,
                        outcome.input_line,
                        outcome.expected_input_line,
                        outcome.noise_intact,
                        outcome.final_cursor
                    );
                    eprintln!(
                        "BT_CONPTY_PROFILE_PROBE_DETAIL shell={shell} {} emitted={:?}",
                        shape.label(),
                        outcome.emitted
                    );
                    for (stage, rows) in [
                        ("before", &outcome.before_rows),
                        ("settled", &outcome.settled_rows),
                        ("final", &outcome.final_rows),
                    ] {
                        eprintln!(
                            "BT_CONPTY_PROFILE_PROBE_ROWS shell={shell} {} {stage}={rows:?}",
                            shape.label()
                        );
                    }
                    outcomes.push(outcome);
                }
            }
        }
        eprintln!("BT_CONPTY_PROFILE_PROBE_SUMMARY source={source}");
        for outcome in &outcomes {
            eprintln!(
                "  {:<15} {:<40} -> {}",
                outcome.shell,
                outcome.shape.label(),
                if outcome.clean { "clean" } else { "CORRUPT" }
            );
        }
        assert!(
            !outcomes.is_empty(),
            "the sweep must actually have driven at least one live shell"
        );
    }

    /// One `CSI 6 n` exchange, as this terminal answered it.
    ///
    /// Under the pinned sidecar the answer is not a diagnostic: ConPTY adopts the row we report as
    /// the child's own cursor, so a reply computed from a grid the child does not have yet is a
    /// corruption *this terminal causes*. `local_columns` is the width our grid was on when we
    /// answered; the child was on whatever width the last committed pseudoconsole resize gave it.
    #[derive(Debug)]
    struct CprExchange {
        reply: String,
        local_columns: u16,
        cursor: TerminalCursor,
    }

    #[derive(Debug)]
    struct MistimedCprOutcome {
        shell: String,
        staggered: bool,
        clean: bool,
        input_line: String,
        expected_input_line: String,
        exchanges: Vec<CprExchange>,
        emitted: String,
        final_rows: Vec<(usize, String)>,
    }

    /// The mistimed-CPR hypothesis, tested rather than argued.
    ///
    /// A drag that pauses longer than the app's ConPTY quiet window commits *two* pseudoconsole
    /// resizes. Each one makes the sidecar ask `CSI 6 n`. Nothing makes the child's question arrive
    /// while our grid is still on the width that question was asked about — so if a second drag has
    /// already moved our grid, we answer the first question from the second grid, and the sidecar
    /// writes that stale row into the child. `staggered=false` answers every DSR from the grid the
    /// child actually has; `staggered=true` answers the first one from the next drag's grid, which
    /// is exactly what a two-stage divider drag produces.
    fn run_mistimed_cpr_probe(shell: &str, staggered: bool) -> Option<MistimedCprOutcome> {
        let shape = ProfileShape {
            scenario: ProfileScenario::CondaIntegration,
            filled: true,
        };
        let (mut oracle, prompt) =
            profile_probe_child(shell, shape, PROFILE_PROBE_WIDE, PROFILE_PROBE_ROWS)?;
        oracle
            .session
            .write(PROFILE_PROBE_TYPED.as_bytes())
            .unwrap();
        oracle.pump_for(Duration::from_millis(400));

        const FIRST: u16 = 85;
        const SECOND: u16 = 70;
        oracle.cpr_columns = PROFILE_PROBE_WIDE;

        // Drag one, committed to the pseudoconsole exactly as the app's quiet window would.
        oracle.terminal.begin_resize_transaction();
        for width in [96u16, 92, 88, FIRST] {
            oracle.resize_terminal(width, PROFILE_PROBE_ROWS);
            oracle.cpr_columns = width;
            oracle.pump_for(Duration::from_millis(4));
        }
        oracle.resize_conpty(FIRST, PROFILE_PROBE_ROWS);
        oracle.terminal.reconcile_resize_transaction_to_viewport();
        oracle.terminal.finish_resize_transaction();
        if !staggered {
            // Let the child's question be answered by the grid the child actually has.
            oracle.pump_for(Duration::from_millis(500));
        }

        // Drag two. In the staggered run the first drag's `CSI 6 n` is still unread in the pipe.
        oracle.terminal.begin_resize_transaction();
        for width in [82u16, 78, 74, SECOND] {
            oracle.resize_terminal(width, PROFILE_PROBE_ROWS);
            oracle.cpr_columns = width;
            if staggered {
                oracle.pump_for(Duration::from_millis(4));
            }
        }
        oracle.terminal.reconcile_resize_transaction_to_viewport();
        oracle.pump_for(Duration::from_millis(300));
        oracle.resize_conpty(SECOND, PROFILE_PROBE_ROWS);
        oracle.terminal.reconcile_resize_transaction_to_viewport();
        oracle.pump_for(Duration::from_millis(500));
        oracle.terminal.finish_resize_transaction();

        let mark = oracle.raw_output.len();
        oracle.session.write(b"Z").unwrap();
        oracle.pump_for(Duration::from_millis(900));

        let input_line = profile_probe_input_line(&oracle, &prompt);
        let expected_input_line = format!("{prompt}{PROFILE_PROBE_TYPED}Z");
        Some(MistimedCprOutcome {
            shell: shell.to_owned(),
            staggered,
            clean: input_line == expected_input_line,
            input_line,
            expected_input_line,
            exchanges: std::mem::take(&mut oracle.cpr_log),
            emitted: escaped(&oracle.raw_output[mark..]),
            final_rows: occupied_rows(&oracle.terminal.visible_text()),
        })
    }

    /// Dev probe: does a two-stage drag make *this terminal* hand the sidecar a stale cursor row?
    #[test]
    #[ignore = "dev probe: drives real interactive shells through ConPTY; host-timing sensitive"]
    fn mistimed_cpr_narrow_resize_probe() {
        let source = conpty_source();
        let mut outcomes = Vec::new();
        for shell in ["powershell.exe", "pwsh.exe"] {
            for staggered in [false, true] {
                let Some(outcome) = run_mistimed_cpr_probe(shell, staggered) else {
                    continue;
                };
                eprintln!(
                    "BT_CONPTY_CPR_PROBE source={source} shell={shell} staggered={staggered} \
                     clean={} input={:?} expected={:?}",
                    outcome.clean, outcome.input_line, outcome.expected_input_line
                );
                for exchange in &outcome.exchanges {
                    eprintln!(
                        "BT_CONPTY_CPR_PROBE_EXCHANGE shell={shell} staggered={staggered} \
                         reply={:?} answered_from_columns={} cursor={:?}",
                        exchange.reply, exchange.local_columns, exchange.cursor
                    );
                }
                eprintln!(
                    "BT_CONPTY_CPR_PROBE_EXCHANGE_COUNT shell={shell} staggered={staggered} {}",
                    outcome.exchanges.len()
                );
                eprintln!(
                    "BT_CONPTY_CPR_PROBE_DETAIL shell={shell} staggered={staggered} emitted={:?}",
                    outcome.emitted
                );
                eprintln!(
                    "BT_CONPTY_CPR_PROBE_ROWS shell={shell} staggered={staggered} final={:?}",
                    outcome.final_rows
                );
                outcomes.push(outcome);
            }
        }
        eprintln!("BT_CONPTY_CPR_PROBE_SUMMARY source={source}");
        for outcome in &outcomes {
            eprintln!(
                "  {:<15} staggered={:<5} -> {}",
                outcome.shell,
                outcome.staggered,
                if outcome.clean { "clean" } else { "CORRUPT" }
            );
        }
        assert!(!outcomes.is_empty(), "the probe drove no live shell");
    }

    /// The application's own resize loop, driven against a live child.
    ///
    /// `bt-app` projects every `Resized` onto the terminal immediately (`resize_at`) and commits
    /// only the last size to the pseudoconsole after `RESIZE_REQUEST_QUIET` of pointer silence
    /// (`take_due_pty_resize` -> `PtySession::resize` -> `mark_pty_resize_requested_at`), closing the
    /// transaction only once that request *and* the child's output have both been quiet
    /// (`finish_resize_if_quiescent`). Everything below drives exactly that loop, so a burst shape
    /// which corrupts here corrupts in the product, and the frame it is judged on is the composed
    /// one the user actually reads — frozen transcript, staging and live rows together.
    struct AppResizeOracle {
        pty: TestShell,
        session: DualPlaneSession,
        raw_output: Vec<u8>,
        cpr_log: Vec<AppCprExchange>,
        pending: Option<(u16, u16, Instant)>,
        commits: Vec<(u16, u16)>,
        /// The typed-input ConPTY resize gate (2026-08-04), **retired from the app on 2026-08-16**
        /// once the PSReadLine root cause was fixed. It is reproduced here and nowhere else,
        /// because these probes are the evidence the ruling that retired it was made on: the whole
        /// point of the pair is the before/after, and `false` is the loop exactly as it shipped.
        typed_input_gate: bool,
        /// When that gate started answering "empty" for the queued request. A real child's redraw
        /// arrives in whatever pieces a read returns, so a single "empty" sample is not an empty
        /// buffer — only an unbroken quiet window of them is.
        blank_since: Option<Instant>,
        /// Whether that window is honoured. `false` is the loop as it was before
        /// confirm-then-release, which is what makes the blank-window probe's pair one probe.
        confirm_blank_gate: bool,
        /// Product channel under test: after a successful ConPTY resize, send the shipped private
        /// chord only while the live OSC 133 input region is open.
        invoke_prompt_after_resize: bool,
        /// Green timing: coalesce that chord until the resize transaction closes after child-output
        /// silence. `false` preserves the shipped immediate-after-commit path as a real red arm.
        reanchor_after_resize_quiescence: bool,
        pending_reanchor: bool,
        invoke_prompt_writes: usize,
        /// What our own grid holds, and what the child was last told. They are the same number at
        /// rest; the gate's whole contract is that they stay the same number across a deferral too.
        grid: (u16, u16),
        conpty: (u16, u16),
    }

    impl AppResizeOracle {
        /// Started through [`TestShell`], as [`InteractiveOracle::spawn_shell_with`] is.
        fn spawn(shell: &str, startup: &str, columns: u16, rows: u16) -> Self {
            let command = declare_probe_module_path(
                PtyCommand::new(shell)
                    .arg("-NoLogo")
                    .arg("-NoExit")
                    .arg("-Command")
                    .arg(startup),
            );
            let pty = TestShell::spawn(command, size(columns, rows)).unwrap();
            Self {
                pty,
                session: DualPlaneSession::new(nz32(columns), nz32(rows)),
                raw_output: Vec::new(),
                cpr_log: Vec::new(),
                pending: None,
                commits: Vec::new(),
                typed_input_gate: false,
                blank_since: None,
                confirm_blank_gate: true,
                invoke_prompt_after_resize: false,
                reanchor_after_resize_quiescence: true,
                pending_reanchor: false,
                invoke_prompt_writes: 0,
                grid: (columns, rows),
                conpty: (columns, rows),
            }
        }

        /// The one question the gate asks, or `false` when the probe is running the old loop.
        fn deferring(&self) -> bool {
            self.typed_input_gate && self.session.typed_shell_input_live()
        }

        /// Record this turn's gate answer against the queued request.
        fn sample_gate(&mut self, now: Instant) {
            if self.pending.is_none() {
                return;
            }
            if self.deferring() {
                self.blank_since = None;
            } else {
                self.blank_since.get_or_insert(now);
            }
        }

        /// One turn of the app's event loop.
        fn pump_once(&mut self) -> bool {
            let now = Instant::now();
            let bytes = self.pty.read_output();
            let had_output = !bytes.is_empty();
            if had_output {
                self.raw_output.extend_from_slice(&bytes);
                self.session.feed_at(&bytes, now).unwrap();
            }
            for reply in self.session.take_pty_writes() {
                if reply.starts_with(b"\x1b[") && reply.ends_with(b"R") {
                    self.cpr_log.push(AppCprExchange {
                        reply: escaped(&reply),
                        local_columns: self.grid.0,
                        conpty_columns: self.conpty.0,
                        cursor: self.session.terminal().cursor(),
                    });
                }
                self.pty.reply(&reply).unwrap();
            }
            self.flush_pending_resize(now);
            if self.session.finish_resize_if_quiescent(now).unwrap() && self.pending_reanchor {
                if self.session.shell_prompt_opened_in_order() {
                    self.write_invoke_prompt();
                }
                self.pending_reanchor = false;
            }
            had_output
        }

        /// `bt-app::flush_pending_pty_resize`: the coalesced size reaches ConPTY and the terminal
        /// reconciles to it, both at the quiet boundary and never before.
        fn flush_pending_resize(&mut self, now: Instant) {
            self.sample_gate(now);
            let Some((columns, rows, deadline)) = self.pending else {
                return;
            };
            if now < deadline {
                return;
            }
            // The gate. Held, this returns without taking the pending request, so the request keeps
            // its final size and lands whole once the shell lets go — and letting go means the
            // buffer has read empty for an unbroken quiet window, not for one sample.
            let released = if self.confirm_blank_gate {
                self.blank_since
                    .is_some_and(|since| now >= since + RESIZE_REQUEST_QUIET)
            } else {
                // The pre-fix loop: one sample of the gate is the whole release condition.
                !self.deferring()
            };
            if !released {
                return;
            }
            self.pending = None;
            self.blank_since = None;
            if (columns, rows) != self.grid {
                // The reflow deferral owed from `project_resize`, paid here so our grid and the
                // child's change together rather than drifting apart across the drag.
                self.session
                    .resize_at(nz32(columns), nz32(rows), now)
                    .unwrap();
                self.grid = (columns, rows);
            }
            self.pty.resize(size(columns, rows)).unwrap();
            self.conpty = (columns, rows);
            if self.invoke_prompt_after_resize {
                let reanchor_owed = self.session.shell_prompt_opened_in_order();
                if self.reanchor_after_resize_quiescence {
                    self.pending_reanchor = reanchor_owed;
                } else if reanchor_owed {
                    self.write_invoke_prompt();
                }
            }
            self.session
                .mark_pty_resize_requested_at(nz32(columns), nz32(rows), now);
            self.commits.push((columns, rows));
        }

        fn write_invoke_prompt(&mut self) {
            self.pty.write(PSREADLINE_INVOKE_PROMPT_INPUT).unwrap();
            self.invoke_prompt_writes += 1;
        }

        /// One `WindowEvent::Resized`: projected onto the grid at once, coalesced towards ConPTY.
        fn project_resize(&mut self, columns: u16, rows: u16) {
            let now = Instant::now();
            // A drag that comes back to the size the child already has owes it nothing, so the
            // queued intermediate size is dropped rather than replayed at release.
            self.pending = ((columns, rows) != self.conpty).then_some((
                columns,
                rows,
                now + RESIZE_REQUEST_QUIET,
            ));
            if self.pending.is_none() {
                self.blank_since = None;
            }
            // A pointer frame samples the gate like any other turn, which is what keeps a drag over
            // an idle prompt free of a second quiet window.
            self.sample_gate(now);
            if self.deferring() {
                return;
            }
            self.session
                .resize_at(nz32(columns), nz32(rows), now)
                .unwrap();
            self.grid = (columns, rows);
        }

        fn pump_for(&mut self, duration: Duration) {
            let deadline = Instant::now() + duration;
            while Instant::now() < deadline {
                self.pump_once();
                std::thread::sleep(Duration::from_millis(2));
            }
            self.pump_once();
        }

        /// Pump only until the coalescer's quiet window elapses and the size reaches ConPTY, and
        /// not one millisecond further. The child's answer to that commit — the cursor-position
        /// round trip and the line editor's redraw — is still in flight when this returns, which is
        /// the state a pointer that resumes immediately after the pause finds the session in.
        fn pump_until_committed(&mut self, maximum: Duration) {
            let deadline = Instant::now() + maximum;
            while Instant::now() < deadline {
                self.pump_once();
                if self.pending.is_none() {
                    return;
                }
                std::thread::sleep(Duration::from_millis(1));
            }
        }

        fn pump_until_quiet(&mut self, maximum: Duration) {
            let deadline = Instant::now() + maximum;
            let mut quiet_since = Instant::now();
            while Instant::now() < deadline {
                if self.pump_once() {
                    quiet_since = Instant::now();
                } else if quiet_since.elapsed() >= Duration::from_millis(150) {
                    return;
                }
                std::thread::sleep(Duration::from_millis(2));
            }
        }

        /// Every drawable row of the composed frame, which is what the window presents.
        fn composed_rows(&self) -> Vec<String> {
            let mut projection = self.session.new_projection(self.session.layout_key());
            self.session.refresh_projection(&mut projection);
            let frame = self.session.viewport_frame(&mut projection).unwrap();
            let columns = frame.columns.get() as usize;
            frame
                .cells
                .chunks(columns)
                .take(frame.drawable_rows())
                .map(|row| {
                    row.iter()
                        .map(|cell| cell.text.as_str())
                        .collect::<String>()
                        .trim_end()
                        .to_owned()
                })
                .collect()
        }

        fn current_line(&self) -> String {
            let cursor = self.session.terminal().cursor();
            self.session
                .terminal()
                .visible_text()
                .get(cursor.row as usize)
                .cloned()
                .unwrap_or_default()
        }

        /// The logical input line as composed: from the row the prompt opens on down to the cursor.
        fn composed_input_line(&self, prompt: &str) -> String {
            let opening = prompt.trim_end();
            let rows = self.composed_rows();
            let cursor_row =
                (self.session.terminal().cursor().row as usize).min(rows.len().saturating_sub(1));
            (0..=cursor_row)
                .rev()
                .find(|row| rows[*row].starts_with(opening))
                .map(|start| rows[start..=cursor_row].concat())
                .unwrap_or_default()
        }

        fn settle_at_prompt(&mut self, prompt: &str) -> bool {
            self.settle_at_prompt_matching(&|line| line == prompt.trim_end())
                .is_some()
        }

        /// Park at a prompt the probe matches by a rule rather than by its whole text, and
        /// report the text it settled on, with the trailing space every prompt ends in restored.
        fn settle_at_prompt_matching(&mut self, accept: &dyn Fn(&str) -> bool) -> Option<String> {
            let deadline = Instant::now() + Duration::from_secs(25);
            while Instant::now() < deadline {
                self.pump_once();
                if accept(&self.current_line()) {
                    self.pump_until_quiet(Duration::from_secs(5));
                    let line = self.current_line();
                    if accept(&line) {
                        return Some(format!("{line} "));
                    }
                }
                std::thread::sleep(Duration::from_millis(2));
            }
            None
        }
    }

    #[derive(Debug)]
    struct AppCprExchange {
        reply: String,
        local_columns: u16,
        conpty_columns: u16,
        cursor: TerminalCursor,
    }

    /// One shape of drag, described by what the *pointer* did rather than by what it should produce.
    #[derive(Clone, Copy, Debug)]
    struct BurstShape {
        label: &'static str,
        /// How many times the pointer stops long enough for the coalescer to commit. One is the
        /// gesture every earlier probe drove; a human drag that pauses to look is more than one.
        bursts: usize,
        /// Whether the pane also shortens as it narrows: a window-edge or corner drag, whose
        /// intermediate heights are rows the child never had.
        shortens: bool,
        /// A keystroke sent between two bursts, so the child is mid-write when the drag resumes.
        keystroke_between: bool,
        /// A keystroke sent while the pointer is still moving, which is the user's own report:
        /// narrowing the pane *mid-edit*. The line editor redraws at an absolute row while the grid
        /// is passing through sizes the child was never told about.
        keystroke_mid_burst: bool,
        /// Resume the next burst without letting the child's post-commit redraw arrive first.
        resume_before_settling: bool,
        /// Wake the line editor after the drag with keys that move the cursor but leave the input
        /// buffer identical (Left then Right). The recording's repaint carries no new character, so
        /// whatever woke that editor did not change what it had to draw — and PSReadLine's
        /// unchanged-buffer re-anchor is a different branch from its changed-buffer one.
        wake_without_edit: bool,
        /// Whether the input already wraps onto a second row *before* the pointer moves. Every
        /// earlier shape typed a command that fits on one row until the pane narrows, so the line
        /// editor's post-resize anchor happened to be right; the reported gesture had already
        /// wrapped, and a stale anchor is off by exactly the rows the input occupied.
        wrapped_input: bool,
        /// The pane the gesture happens in, and how much scrollback is behind the prompt. Every
        /// earlier shape drove a full 100x26 screen, where the prompt sits on the bottom row and
        /// reflow scrolls it; the reported gesture happened in a short pane whose prompt was the
        /// second row from the top, where reflow scrolls nothing at all.
        stage: BurstStage,
    }

    /// Pane and scrollback the drag is performed in.
    #[derive(Clone, Copy, Debug)]
    struct BurstStage {
        wide: u16,
        /// Rows the pane has before the drag. The recording states the committed size but not the
        /// one before it, so this is the parameter a sweep has to cover.
        wide_rows: u16,
        narrow: u16,
        rows: u16,
        /// A screen already full of scrollback (the prompt is on the last row), versus a session
        /// that has printed one line (the prompt is the second row, and nothing can scroll).
        filled: bool,
        /// What the typed command is, when the shape asks for input that already wraps at `wide`.
        wrapped_typed: &'static str,
        /// How long the gesture is left alone after the last commit before anything else is sent.
        /// The line editor notices a pseudoconsole resize on its own poll, not on the resize: the
        /// recording's editor repainted 827 ms after the commit, with no keystroke involved, and a
        /// probe that stops pumping 150 ms after the child goes quiet never sees that repaint.
        settle_after_commit: Duration,
    }

    /// The stage every burst shape before the recording was driven on.
    const BURST_STAGE_FULL_SCREEN: BurstStage = BurstStage {
        wide: PROFILE_PROBE_WIDE,
        wide_rows: PROFILE_PROBE_ROWS,
        narrow: PROFILE_PROBE_NARROW,
        rows: PROFILE_PROBE_ROWS,
        filled: true,
        wrapped_typed: PROFILE_PROBE_TYPED_WRAPPED,
        settle_after_commit: Duration::from_millis(0),
    };

    /// The stage `.tmp-repaint-capture/s12-rearm-verify.vt` was recorded on, read off the recording
    /// itself: 74 columns before the drag (the prompt plus the typed command is 76 cells, and the
    /// child placed its cursor at row 3 column 3), 61x17 committed, one printed line above the
    /// prompt, and the user's own command.
    const BURST_STAGE_RECORDED: BurstStage = BurstStage {
        wide: 74,
        wide_rows: 17,
        narrow: 61,
        rows: 17,
        filled: false,
        wrapped_typed: RECORDED_TYPED,
        settle_after_commit: Duration::from_millis(2_500),
    };

    /// The command in the recording, byte for byte. 37 cells after a 39-cell prompt.
    const RECORDED_TYPED: &str = "Write-Output ('BT_APP_' + 'INPUT_OK')";

    impl BurstShape {
        fn typed(self) -> &'static str {
            if self.wrapped_input {
                self.stage.wrapped_typed
            } else {
                PROFILE_PROBE_TYPED
            }
        }
    }

    #[derive(Debug)]
    struct BurstOutcome {
        shell: String,
        label: &'static str,
        clean: bool,
        commits: Vec<(u16, u16)>,
        input_line: String,
        expected_input_line: String,
        noise_intact: bool,
        spliced_rows: Vec<String>,
        /// The composed frame the instant the drag quiesced, before any later keystroke could make
        /// the line editor repaint over the damage.
        settled_clean: bool,
        settled_rows: Vec<String>,
        settled_spliced_rows: Vec<String>,
        composed_rows: Vec<String>,
    }

    /// One pane size the pointer projects, in cells.
    type DragSize = (u16, u16);
    /// One burst of a drag: the sizes the pointer moves through, then the size it comes to rest at
    /// — the only one of them the coalescer commits to the pseudoconsole.
    type DragBurst = (Vec<DragSize>, DragSize);

    /// The drag, as the pointer performs it: `bursts` groups of moving positions, each group ending
    /// where the pointer comes to rest. The resting size is the one the coalescer commits, so only
    /// the final burst rests at the narrow end — an intermediate pause commits an intermediate size,
    /// which is what makes a paused drag more than one pseudoconsole resize.
    fn burst_drag_steps(shape: BurstShape) -> Vec<DragBurst> {
        const STEPS_PER_BURST: usize = 4;
        let width_span = f64::from(shape.stage.wide - shape.stage.narrow);
        let stage_row_span = f64::from(shape.stage.wide_rows) - f64::from(shape.stage.rows);
        let row_span = if shape.shortens {
            stage_row_span.max(8.0)
        } else {
            stage_row_span
        };
        let at = |fraction: f64, wobble: f64| {
            let columns = f64::from(shape.stage.wide) - width_span * fraction + wobble;
            let rows = f64::from(shape.stage.wide_rows) - row_span * fraction + wobble;
            (
                columns.round().max(12.0) as u16,
                rows.round().max(4.0) as u16,
            )
        };
        (0..shape.bursts)
            .map(|burst| {
                let start = burst as f64 / shape.bursts as f64;
                let rest = (burst + 1) as f64 / shape.bursts as f64;
                let moving = (0..STEPS_PER_BURST)
                    .map(|step| {
                        let within = (step + 1) as f64 / (STEPS_PER_BURST + 1) as f64;
                        let fraction = start + (rest - start) * within;
                        // A real pointer overshoots and comes back; the sine makes the projected
                        // sizes differ from the resting one without leaving the drag's range.
                        let wobble = (within * std::f64::consts::PI).sin() * 4.0;
                        at(fraction, wobble)
                    })
                    .collect();
                (moving, at(rest, 0.0))
            })
            .collect()
    }

    fn run_resize_burst_probe(shell: &str, shape: BurstShape) -> Option<BurstOutcome> {
        let profile = ProfileShape {
            scenario: ProfileScenario::CondaIntegration,
            filled: shape.stage.filled,
        };
        let startup = profile_probe_startup(profile);
        let mut oracle =
            AppResizeOracle::spawn(shell, &startup, shape.stage.wide, shape.stage.wide_rows);
        let want = format!("(base) {PROFILE_PROBE_PROMPT}");
        let settled = oracle.settle_at_prompt(&want).then_some(want);
        let Some(prompt) = settled else {
            eprintln!(
                "BT_CONPTY_BURST_PROBE shell={shell} {} SETUP-FAILED line={:?}",
                shape.label,
                oracle.current_line()
            );
            return None;
        };

        oracle.pty.write(shape.typed().as_bytes()).unwrap();
        oracle.pump_for(Duration::from_millis(400));

        // Whether the conda startup line the drag must not destroy is on screen at all: its
        // survival is required only of a stage that printed it.
        let noise_present_before = has_noise(&oracle.composed_rows());
        let mut typed_after = String::new();
        let emit_mark = oracle.raw_output.len();
        let bursts = burst_drag_steps(shape);
        let last_burst = bursts.len().saturating_sub(1);
        for (index, (moving, resting)) in bursts.into_iter().enumerate() {
            for (step, (columns, rows)) in moving.into_iter().enumerate() {
                if shape.keystroke_mid_burst && index == last_burst && step == 1 {
                    oracle.pty.write(b"Z").unwrap();
                    typed_after.push('Z');
                }
                oracle.project_resize(columns, rows);
                // ~60 Hz, the rate winit delivers a live drag at.
                oracle.pump_for(Duration::from_millis(16));
            }
            oracle.project_resize(resting.0, resting.1);
            // The pointer stops: the coalescer's quiet window elapses and the size is committed.
            if shape.resume_before_settling && index != last_burst {
                oracle.pump_until_committed(Duration::from_secs(3));
            } else {
                oracle.pump_for(RESIZE_REQUEST_QUIET + Duration::from_millis(40));
            }
            if index == last_burst {
                break;
            }
            if shape.keystroke_between {
                oracle.pty.write(b"Z").unwrap();
                typed_after.push('Z');
            }
            if !shape.resume_before_settling {
                // Let the child finish answering the commit before the pointer moves again, which
                // is what an unhurried human pause looks like; the transaction stays open either way.
                oracle.pump_for(Duration::from_millis(120));
            }
        }
        oracle.pump_until_quiet(Duration::from_secs(6));
        // The editor's own resize poll fires well after the child's post-commit output goes quiet.
        oracle.pump_for(shape.stage.settle_after_commit);
        oracle.pump_until_quiet(Duration::from_secs(6));
        // What is on screen when the gesture ends. A later keystroke makes the line editor repaint
        // its whole input from a freshly asked cursor position, which can *heal* a corrupted screen,
        // so the damage has to be read here as well as after.
        let settled_rows = oracle.composed_rows();
        let settled_input_line = oracle.composed_input_line(&prompt);
        let settled_expected = format!("{prompt}{}{typed_after}", shape.typed());
        let settled_spliced_rows = spliced_prompt_rows(&settled_rows, &prompt);

        if shape.wake_without_edit {
            oracle.pty.write(b"[D").unwrap();
            oracle.pump_for(Duration::from_millis(300));
            oracle.pty.write(b"[C").unwrap();
            oracle.pump_for(Duration::from_millis(300));
            oracle.pump_until_quiet(Duration::from_secs(6));
        }
        // The trailing keystroke every earlier probe ends with: the line editor redraws its input
        // against whatever row it believes it is on.
        oracle.pty.write(b"Z").unwrap();
        typed_after.push('Z');
        oracle.pump_for(Duration::from_millis(900));
        oracle.pump_until_quiet(Duration::from_secs(6));

        let expected_input_line = format!("{prompt}{}{typed_after}", shape.typed());
        let input_line = oracle.composed_input_line(&prompt);
        let composed_rows = oracle.composed_rows();
        let noise_intact = !noise_present_before || has_noise(&composed_rows);
        let spliced_rows = spliced_prompt_rows(&composed_rows, &prompt);
        if std::env::var_os("BT_BURST_EMIT").is_some() {
            eprintln!(
                "BT_CONPTY_BURST_PROBE_EMIT shell={shell} {} emitted={:?}",
                shape.label,
                escaped(&oracle.raw_output[emit_mark..])
            );
        }
        Some(BurstOutcome {
            shell: shell.to_owned(),
            label: shape.label,
            clean: input_line == expected_input_line && noise_intact && spliced_rows.is_empty(),
            commits: oracle.commits.clone(),
            input_line,
            expected_input_line,
            noise_intact,
            settled_clean: settled_input_line == settled_expected
                && settled_spliced_rows.is_empty(),
            settled_rows,
            settled_spliced_rows,
            spliced_rows,
            composed_rows,
        })
    }

    /// Whether the conda startup line survives on the composed frame, whole or across a wrap.
    fn has_noise(rows: &[String]) -> bool {
        rows.iter().any(|row| row.trim_end() == PROFILE_PROBE_NOISE)
            || rows
                .windows(2)
                .any(|pair| format!("{}{}", pair[0], pair[1]).contains(PROFILE_PROBE_NOISE))
    }

    /// The reported artifact, stated as a property of the composed frame: a prompt that begins
    /// anywhere but at the start of a row is a redraw spliced into a row still holding an older one
    /// — "Did not fi", the typed input and the prompt merged into a single line.
    fn spliced_prompt_rows(rows: &[String], prompt: &str) -> Vec<String> {
        let opening = prompt.trim_end();
        rows.iter()
            .filter(|row| row.contains(opening) && !row.starts_with(opening))
            .cloned()
            .collect()
    }

    fn cursor_addresses(bytes: &[u8]) -> Vec<(u16, u16)> {
        let mut addresses = Vec::new();
        let mut index = 0;
        while index + 3 < bytes.len() {
            if bytes[index] != 0x1b || bytes[index + 1] != b'[' {
                index += 1;
                continue;
            }
            let start = index + 2;
            let Some(end_offset) = bytes[start..]
                .iter()
                .position(|byte| byte.is_ascii_alphabetic())
            else {
                break;
            };
            let end = start + end_offset;
            if matches!(bytes[end], b'H' | b'f')
                && let Some(separator) = bytes[start..end].iter().position(|byte| *byte == b';')
            {
                let separator = start + separator;
                if let (Ok(row), Ok(column)) = (
                    std::str::from_utf8(&bytes[start..separator])
                        .unwrap_or_default()
                        .parse(),
                    std::str::from_utf8(&bytes[separator + 1..end])
                        .unwrap_or_default()
                        .parse(),
                ) {
                    addresses.push((row, column));
                }
            }
            index = end + 1;
        }
        addresses
    }

    fn redraw_addresses(bytes: &[u8]) -> Vec<(u16, u16)> {
        let hide = b"\x1b[?25l";
        bytes
            .windows(hide.len())
            .position(|window| window == hide)
            .map_or_else(Vec::new, |position| {
                cursor_addresses(&bytes[position + hide.len()..])
            })
    }

    fn wrapped_input_line(rows: &[String], cursor_row: u32, prompt: &str, columns: u16) -> String {
        let opening = &prompt[..usize::from(columns).min(prompt.len())];
        let cursor_row = (cursor_row as usize).min(rows.len().saturating_sub(1));
        (0..=cursor_row)
            .rev()
            .find(|row| rows[*row].starts_with(opening))
            .map(|start| rows[start..=cursor_row].concat().trim_end().to_owned())
            .unwrap_or_default()
    }

    fn psreadline_version(bytes: &[u8]) -> String {
        let text = String::from_utf8_lossy(bytes);
        let marker = "BT_PSRL_VERSION=";
        text.find(marker)
            .map(|start| &text[start + marker.len()..])
            .and_then(|tail| tail.split(['\u{7}', '\r', '\n']).next())
            .unwrap_or("unknown")
            .to_owned()
    }

    /// Dev probe: does a drag that commits *more than one* pseudoconsole size corrupt the child's
    /// screen, and which property of the burst is responsible?
    ///
    /// Every earlier narrow-resize probe drove one committed resize, because that is what a single
    /// coalescing window produces. The application's window is 200 ms of pointer silence and its
    /// transaction closes only after the *child* has also been quiet, so an ordinary human drag —
    /// move, pause to look, move again — commits twice or more inside one open transaction. The
    /// shapes below vary exactly one property at a time: the number of commits, whether the pane
    /// also shortens, whether a keystroke lands between the bursts, and whether the pointer resumes
    /// before the child's answer to the previous commit has arrived.
    ///
    /// The recorded shapes come from `.tmp-repaint-capture/s12-rearm-verify.vt`, the reporting
    /// user's own post-fix session: one commit, 74 columns down to 61x17, one printed line above
    /// the prompt, and a typed command that already wraps. That last property is the one no earlier
    /// shape varied, and the recording's own bytes show why it matters — a line editor that
    /// re-derives its anchor from the post-resize cursor is wrong by the rows its input occupied.
    ///
    /// Read the `BT_CONPTY_BURST_PROBE` lines on stderr. `BT_BURST_ONLY=<label>` drives a single
    /// shape (the full matrix is two shells by every shape, which is minutes of live child), and
    /// `BT_BURST_EMIT=1` dumps the child's own bytes for the gesture, which is what a claim about
    /// where the child anchored its redraw has to be read off.
    #[test]
    #[ignore = "dev probe: drives real interactive shells through ConPTY; host-timing sensitive"]
    fn resize_burst_composed_frame_probe() {
        let source = conpty_source();
        // One property varies per row, against the same control.
        let control = BurstShape {
            label: "one-commit",
            bursts: 1,
            shortens: false,
            keystroke_between: false,
            keystroke_mid_burst: false,
            resume_before_settling: false,
            wake_without_edit: false,
            wrapped_input: false,
            stage: BURST_STAGE_FULL_SCREEN,
        };
        let shapes = [
            control,
            BurstShape {
                label: "one-commit-mid-edit",
                keystroke_mid_burst: true,
                ..control
            },
            BurstShape {
                label: "two-commit",
                bursts: 2,
                ..control
            },
            BurstShape {
                label: "two-commit-shortens",
                bursts: 2,
                shortens: true,
                ..control
            },
            BurstShape {
                label: "two-commit-between",
                bursts: 2,
                shortens: true,
                keystroke_between: true,
                ..control
            },
            BurstShape {
                label: "two-commit-unsettled",
                bursts: 2,
                shortens: true,
                resume_before_settling: true,
                ..control
            },
            BurstShape {
                label: "two-commit-mid-edit",
                bursts: 2,
                shortens: true,
                keystroke_mid_burst: true,
                resume_before_settling: true,
                ..control
            },
            BurstShape {
                label: "four-commit-mid-edit",
                bursts: 4,
                shortens: true,
                keystroke_mid_burst: true,
                resume_before_settling: true,
                ..control
            },
            // The reported gesture, isolated: the input already wraps when the drag begins, and
            // nothing else differs from `control`.
            BurstShape {
                label: "one-commit-wrapped",
                wrapped_input: true,
                ..control
            },
            BurstShape {
                label: "two-commit-wrapped",
                bursts: 2,
                wrapped_input: true,
                ..control
            },
            // The recording's own pane, one property at a time: the short, nearly empty screen
            // whose prompt cannot scroll, then that screen with the input already wrapped, which
            // together are the gesture `s12-rearm-verify.vt` captured.
            BurstShape {
                label: "recorded-pane",
                stage: BURST_STAGE_RECORDED,
                ..control
            },
            BurstShape {
                label: "recorded-gesture",
                wrapped_input: true,
                stage: BURST_STAGE_RECORDED,
                ..control
            },
            BurstShape {
                label: "recorded-gesture-woken",
                wrapped_input: true,
                wake_without_edit: true,
                stage: BURST_STAGE_RECORDED,
                ..control
            },
            BurstShape {
                label: "recorded-gesture-taller",
                wrapped_input: true,
                stage: BurstStage {
                    wide_rows: 25,
                    ..BURST_STAGE_RECORDED
                },
                ..control
            },
            BurstShape {
                label: "recorded-gesture-shorter",
                wrapped_input: true,
                stage: BurstStage {
                    wide_rows: 12,
                    ..BURST_STAGE_RECORDED
                },
                ..control
            },
            BurstShape {
                label: "recorded-gesture-filled",
                wrapped_input: true,
                stage: BurstStage {
                    filled: true,
                    ..BURST_STAGE_RECORDED
                },
                ..control
            },
            BurstShape {
                label: "recorded-gesture-two-commit",
                bursts: 2,
                wrapped_input: true,
                stage: BURST_STAGE_RECORDED,
                ..control
            },
        ];
        let only = std::env::var("BT_BURST_ONLY").ok();
        let mut outcomes = Vec::new();
        for shell in ["powershell.exe", "pwsh.exe"] {
            for shape in shapes {
                if only.as_deref().is_some_and(|want| want != shape.label) {
                    continue;
                }
                let Some(outcome) = run_resize_burst_probe(shell, shape) else {
                    continue;
                };
                eprintln!(
                    "BT_CONPTY_BURST_PROBE source={source} shell={shell} {} clean={} \
                     settled_clean={} commits={:?} input={:?} expected={:?} noise_intact={} \
                     spliced={:?} settled_spliced={:?}",
                    outcome.label,
                    outcome.clean,
                    outcome.settled_clean,
                    outcome.commits,
                    outcome.input_line,
                    outcome.expected_input_line,
                    outcome.noise_intact,
                    outcome.spliced_rows,
                    outcome.settled_spliced_rows,
                );
                if !outcome.clean || !outcome.settled_clean {
                    eprintln!(
                        "BT_CONPTY_BURST_PROBE_ROWS shell={shell} {} settled={:?} composed={:?}",
                        outcome.label, outcome.settled_rows, outcome.composed_rows
                    );
                }
                outcomes.push(outcome);
            }
        }
        eprintln!("BT_CONPTY_BURST_PROBE_SUMMARY source={source}");
        for outcome in &outcomes {
            eprintln!(
                "  {:<15} {:<22} commits={} -> settled {:<7} after-keystroke {}",
                outcome.shell,
                outcome.label,
                outcome.commits.len(),
                if outcome.settled_clean {
                    "clean"
                } else {
                    "CORRUPT"
                },
                if outcome.clean { "clean" } else { "CORRUPT" }
            );
        }
        assert!(!outcomes.is_empty(), "the probe drove no live shell");
    }

    /// The 2026-08-04 minimal repro, as geometry.
    ///
    /// The upstream rule the forensic run established: PSReadLine reduces its cached render-anchor
    /// *column* modulo the new width when the pane narrows, and never restores it when the pane
    /// widens again. Narrowing below the prompt's own width is what makes the reduced column land
    /// somewhere the prompt does not reach, and a non-empty buffer across that narrowing is what
    /// makes the stale anchor survive to be re-used. So the prompt is deliberately wide, the narrow
    /// step is deliberately narrower than it, and the widening step deliberately returns.
    const DEFER_PROBE_PROMPT: &str = "BTDEFER D:\\Developer\\lunar-workshop> ";
    /// Long enough that prompt plus input already occupies two rows at `DEFER_PROBE_WIDE`. The
    /// forensic sweep found this to be the decisive property: a line editor that re-derives its
    /// anchor from the post-resize cursor is wrong by exactly the rows its input occupied.
    const DEFER_PROBE_TYPED: &str =
        "echo D:\\Developer\\lunar-workshop\\local-images\\sunset-wrapped2.svg";
    const DEFER_PROBE_NOISE: &str = "BTDEFER_NOISE_ROW_MUST_SURVIVE";
    const DEFER_PROBE_WIDE: u16 = 100;
    const DEFER_PROBE_NARROW: u16 = 24;
    const DEFER_PROBE_ROWS: u16 = 17;
    /// The line editor notices a pseudoconsole resize on its own poll, not on the resize itself:
    /// the reporting user's recording repainted 827 ms after the commit with no keystroke involved,
    /// so a probe that stops pumping when the child goes quiet never sees the repaint that carries
    /// the stale anchor. Same wait, same reason, as `BURST_STAGE_RECORDED`.
    const DEFER_PROBE_SETTLE: Duration = Duration::from_millis(2_500);

    /// The prompt above, then Folio's own shell integration on top of it. The OSC 133 pair
    /// is not decoration here: it *is* the mitigation's information source. Without `A`/`B` the
    /// terminal has never been told where input begins, `typed_shell_input_live` answers `false`,
    /// and the gate correctly declines to act — which is the honest-degradation half of the ruling
    /// and is why this probe dot-sources the script the product ships.
    fn defer_probe_startup() -> String {
        format!(
            "function global:prompt {{ '{DEFER_PROBE_PROMPT}' }}; \
             . '{}'; Write-Host '{DEFER_PROBE_NOISE}'",
            integration_script_path().display()
        )
    }

    #[derive(Debug)]
    struct DeferProbeOutcome {
        gated: bool,
        /// Whether the terminal ever saw an armed input region — the mitigation's precondition.
        armed: bool,
        clean: bool,
        input_line: String,
        expected_input_line: String,
        noise_intact: bool,
        /// The reported artifact itself: a row that contains the prompt but does not begin with it,
        /// which is a redraw spliced into a row still holding an older one.
        spliced_rows: Vec<String>,
        /// The same three judgements taken when the drag quiesced, before the trailing keystroke
        /// could repaint over the damage — a later redraw can *heal* a corrupted screen.
        live_clean: bool,
        live_spliced_rows: Vec<String>,
        live_rows: Vec<(usize, String)>,
        /// Every size the child was actually told about, in order.
        commits: Vec<(u16, u16)>,
        /// Sizes the child heard while its buffer was non-empty. The fault's precondition, counted.
        commits_while_typing: Vec<(u16, u16)>,
        composed_rows: Vec<(usize, String)>,
    }

    /// One run of the minimal repro through the application's own resize loop.
    ///
    /// Type without submitting; drag narrower than the prompt; drag wider again; press a key that
    /// redraws. `gated` is the app policy bit: `false` is the 2026-08-06 production default,
    /// `true` is the reversible retained mitigation, and nothing else about the run changes.
    fn run_deferred_resize_probe(gated: bool) -> Option<DeferProbeOutcome> {
        let mut oracle = AppResizeOracle::spawn(
            "pwsh.exe",
            &defer_probe_startup(),
            DEFER_PROBE_WIDE,
            DEFER_PROBE_ROWS,
        );
        oracle.typed_input_gate = gated;
        if !oracle.settle_at_prompt(DEFER_PROBE_PROMPT) {
            eprintln!(
                "BT_CONPTY_DEFER_PROBE gated={gated} SETUP-FAILED line={:?} rows={:?}",
                oracle.current_line(),
                occupied_rows(&oracle.composed_rows())
            );
            return None;
        }

        oracle.pty.write(DEFER_PROBE_TYPED.as_bytes()).unwrap();
        oracle.pump_for(Duration::from_millis(500));
        let armed = oracle.session.typed_shell_input_live();
        let emit_mark = oracle.raw_output.len();

        // Sizes the child hears while it is holding text. Sampling the gate's own question at each
        // commit is what makes "the child is never told about the narrow width while its buffer is
        // non-empty" a measured fact rather than an inference from the picture.
        let mut commits_while_typing = Vec::new();
        let mut seen_commits = 0usize;
        fn record(oracle: &AppResizeOracle, seen: &mut usize, into: &mut Vec<(u16, u16)>) {
            while *seen < oracle.commits.len() {
                into.push(oracle.commits[*seen]);
                *seen += 1;
            }
        }

        // Two gestures with a pause between them, which is what a hand does: drag narrower, let go,
        // drag wider again. Each pause is long enough for the coalescer's quiet window, so the
        // ungated loop commits each phase's final width — including the narrow one — and long
        // enough after that for the line editor's own resize poll to repaint.
        let mut typed_after = String::new();
        for (phase, keystroke) in [
            ([92_u16, 80, 64, 48, 36, DEFER_PROBE_NARROW], 'X'),
            ([36, 48, 64, 80, 92, DEFER_PROBE_WIDE], 'Z'),
        ] {
            for width in phase {
                oracle.project_resize(width, DEFER_PROBE_ROWS);
                // ~60 Hz, the rate winit delivers a live drag at.
                oracle.pump_for(Duration::from_millis(16));
            }
            oracle.pump_for(RESIZE_REQUEST_QUIET + Duration::from_millis(40));
            oracle.pump_until_quiet(Duration::from_secs(6));
            oracle.pump_for(DEFER_PROBE_SETTLE);
            oracle.pump_until_quiet(Duration::from_secs(6));
            if oracle.session.typed_shell_input_live() {
                record(&oracle, &mut seen_commits, &mut commits_while_typing);
            }
            // The keystroke that makes the editor *render* at the width it has just been given.
            // Rendering is where the reduction happens — PSReadLine folds its cached anchor column
            // modulo the buffer width when it finds the column no longer fits — so a narrowing the
            // editor never renders at is a narrowing it never reduces against. The second one is
            // "press any key that redraws" from the repro: the render that reads the anchor the
            // first one broke, now that the pane is wide again.
            oracle.pty.write(keystroke.to_string().as_bytes()).unwrap();
            typed_after.push(keystroke);
            oracle.pump_for(Duration::from_millis(900));
            oracle.pump_until_quiet(Duration::from_secs(6));
            if oracle.session.typed_shell_input_live() {
                record(&oracle, &mut seen_commits, &mut commits_while_typing);
            }
        }

        // What the composed frame says, and what the *live grid alone* says. The composed frame is
        // the picture the window presents; the live grid is the child's own screen with none of our
        // transcript or staging in it, which is where a splice has to be visible for the claim to
        // be about the child rather than about us.
        let live = oracle.session.terminal().visible_text();
        let live_input_line = oracle.composed_input_line(DEFER_PROBE_PROMPT);
        let live_expected = format!("{DEFER_PROBE_PROMPT}{DEFER_PROBE_TYPED}{typed_after}");
        let live_spliced_rows = spliced_prompt_rows(&live, DEFER_PROBE_PROMPT);

        let input_line = oracle.composed_input_line(DEFER_PROBE_PROMPT);
        let expected_input_line = live_expected.clone();
        let composed = oracle.composed_rows();
        let noise_intact = composed
            .iter()
            .any(|row| row.trim_end() == DEFER_PROBE_NOISE)
            || composed
                .windows(2)
                .any(|pair| format!("{}{}", pair[0], pair[1]).contains(DEFER_PROBE_NOISE));
        let spliced_rows = spliced_prompt_rows(&composed, DEFER_PROBE_PROMPT);
        if std::env::var_os("BT_DEFER_EMIT").is_some() {
            eprintln!(
                "BT_CONPTY_DEFER_PROBE_EMIT gated={gated} emitted={:?}",
                escaped(&oracle.raw_output[emit_mark..])
            );
        }
        Some(DeferProbeOutcome {
            gated,
            armed,
            clean: input_line == expected_input_line && noise_intact && spliced_rows.is_empty(),
            input_line,
            expected_input_line,
            noise_intact,
            spliced_rows,
            live_clean: live_input_line == live_expected && live_spliced_rows.is_empty(),
            live_spliced_rows,
            live_rows: occupied_rows(&live),
            commits: oracle.commits.clone(),
            commits_while_typing,
            composed_rows: occupied_rows(&composed),
        })
    }

    /// TWO-POLICY ACCEPTANCE PROBE for typed-input ConPTY resize behavior (user rulings 2026-08-04
    /// and 2026-08-06).
    ///
    /// The mitigation was shelved once because nobody could reproduce the corruption and therefore
    /// nobody could prove a mitigation worked. This is that proof, both directions in one run
    /// against one real pwsh child through the product's own resize loop:
    ///
    /// * `gated=false` — the current default policy. The child hears widths narrower than its
    ///   prompt while its buffer is non-empty, PSReadLine's reduced anchor column survives the
    ///   widening, and the redraw splices into the prompt row.
    /// * `gated=true` — the retained policy. The same drag, the same keystroke, the same child. The
    ///   buffer is never empty across the narrowing, so the resize never leaves us, and there is no
    ///   stale anchor to splice from.
    ///
    /// Measured on a 37-cell prompt at 100 columns narrowed to 24 (`BT_DEFER_EMIT=1` prints the
    /// child's own bytes). Ungated, the render that follows the narrow commit addresses
    /// `CSI 4;14H` — column 13, and `37 mod 24 == 13`, the upstream rule stated as a number — and
    /// the render after the pane is 100 columns wide again *still* addresses column 13
    /// (`CSI 3;14H`), which is the splice. Gated, both renders address `CSI 2;38H`: column 37, the
    /// prompt's true width, because the child was never told about the 24.
    ///
    /// Read the `BT_CONPTY_DEFER_PROBE` lines on stderr:
    ///   `cargo test -p bt-pty typed_input_resize_deferral -- --ignored --nocapture`
    #[test]
    #[ignore = "dev probe: drives a real interactive PowerShell through ConPTY; host-timing sensitive"]
    fn typed_input_resize_deferral_probe() {
        let source = conpty_source();
        let mut outcomes = Vec::new();
        for gated in [false, true] {
            let Some(outcome) = run_deferred_resize_probe(gated) else {
                continue;
            };
            eprintln!(
                "BT_CONPTY_DEFER_PROBE source={source} gated={} armed={} live_clean={} \
                 clean={} commits={:?} commits_while_typing={:?} noise_intact={} \
                 spliced={:?} live_spliced={:?} input={:?} expected={:?}",
                outcome.gated,
                outcome.armed,
                outcome.live_clean,
                outcome.clean,
                outcome.commits,
                outcome.commits_while_typing,
                outcome.noise_intact,
                outcome.spliced_rows,
                outcome.live_spliced_rows,
                outcome.input_line,
                outcome.expected_input_line,
            );
            if !outcome.clean || !outcome.live_clean {
                eprintln!(
                    "BT_CONPTY_DEFER_PROBE_ROWS gated={} live={:?} composed={:?}",
                    outcome.gated, outcome.live_rows, outcome.composed_rows
                );
            }
            outcomes.push(outcome);
        }
        assert_eq!(outcomes.len(), 2, "the probe drove no live shell");
        let before = &outcomes[0];
        let after = &outcomes[1];
        assert!(
            after.armed,
            "the mitigation cannot be judged unless the shell integration armed the gate"
        );
        assert!(
            after.commits_while_typing.is_empty(),
            "the child must never be told a new size while its buffer is non-empty, got {:?}",
            after.commits_while_typing
        );
        assert!(
            !before.commits_while_typing.is_empty(),
            "the ungated run must reach the fault's own precondition, or it proves nothing"
        );
        assert!(
            !before.clean || !before.live_clean,
            "the ungated run did not reproduce the splice; the pair proves nothing until it does. \
             live={:?} input={:?} expected={:?} rows={:?}",
            before.live_rows,
            before.input_line,
            before.expected_input_line,
            before.composed_rows
        );
        assert!(
            after.live_clean && after.clean,
            "the gated run must present the prompt, the typed text and the keystroke and nothing \
             else. live={:?} input={:?} expected={:?} rows={:?}",
            after.live_rows,
            after.input_line,
            after.expected_input_line,
            after.composed_rows
        );
    }

    /// MACHINERY ACCEPTANCE PROBE for confirm-then-release, against a live child.
    ///
    /// This pins the retained gate machine, not the default policy. Both arms keep the typed-input
    /// gate enabled and vary only single-sample release versus confirmed release.
    ///
    /// The gate reads the grid, and the grid is written by whatever a single `read` returned — the
    /// reader thread hands the loop up to 16 KiB and wakes it per chunk. PSReadLine redraws a line
    /// by parking the cursor on `B`, erasing, and writing the buffer back, so a redraw cut between
    /// two reads leaves a wake where the grid honestly holds nothing while the *buffer* holds a
    /// command the user is still typing. Chunk boundaries are the operating system's to choose, so
    /// this probe does not try to place one: it types a command, never submits it, and hammers the
    /// keystrokes that force redraw after redraw while a narrowing resize sits queued. Every sample
    /// taken in that span is a sample whose ground truth is "non-empty" by construction.
    ///
    /// * `BT_CONPTY_BLANK_WINDOW_PROBE blank_samples=` counts the wakes where the gate read empty
    ///   anyway. Each one is a release the pre-fix loop would have taken.
    /// * `commits` must stay empty across the whole storm — the confirmation window is what makes a
    ///   count above zero harmless — and then carry exactly the dragged size once the command is
    ///   submitted and the line stays empty for `RESIZE_REQUEST_QUIET`.
    ///
    ///   `cargo test -p bt-pty typed_input_gate_blank_window -- --ignored --nocapture`
    #[derive(Debug)]
    struct BlankWindowOutcome {
        confirmed: bool,
        samples: usize,
        blank_samples: usize,
        /// Sizes the child was told about while the buffer provably held 1200 characters.
        commits_while_typing: Vec<(u16, u16)>,
        commits: Vec<(u16, u16)>,
    }

    /// One run of the storm. `confirmed` selects confirm-then-release; nothing else changes.
    fn run_blank_window_probe(confirmed: bool) -> Option<BlankWindowOutcome> {
        let mut oracle = AppResizeOracle::spawn(
            "pwsh.exe",
            &defer_probe_startup(),
            DEFER_PROBE_WIDE,
            DEFER_PROBE_ROWS,
        );
        oracle.typed_input_gate = true;
        oracle.confirm_blank_gate = confirmed;
        if !oracle.settle_at_prompt(DEFER_PROBE_PROMPT) {
            eprintln!(
                "BT_CONPTY_BLANK_WINDOW_PROBE confirmed={confirmed} SETUP-FAILED line={:?}",
                oracle.current_line()
            );
            return None;
        }

        // Narrow the pane first, at an *empty* prompt where the gate has nothing to protect. This
        // is the reporting user's geometry: a pane already narrower than its prompt, so the prompt
        // wraps and every redraw of the input line repaints several rows — which is the payload a
        // 16 KiB read can cut in half.
        oracle.project_resize(DEFER_PROBE_NARROW, DEFER_PROBE_ROWS);
        oracle.pump_for(RESIZE_REQUEST_QUIET + Duration::from_millis(40));
        oracle.pump_until_quiet(Duration::from_secs(6));
        assert_eq!(
            oracle.commits,
            vec![(DEFER_PROBE_NARROW, DEFER_PROBE_ROWS)],
            "an idle prompt must still resize, or the probe never reaches the narrow geometry \
             (confirmed={confirmed})"
        );

        // A command long enough to outgrow the pane: at 24 columns this wraps past the seventeen
        // rows the child has, so every redraw repaints the whole visible window *and* the region's
        // own start scrolls off the top of it. Both halves of the fault live here — the payload big
        // enough for a read to cut, and the start anchor the capture transaction re-seats.
        oracle.pty.write(DEFER_PROBE_TYPED.as_bytes()).unwrap();
        oracle.pty.write("a".repeat(1_200).as_bytes()).unwrap();
        oracle.pump_for(Duration::from_millis(1_500));
        oracle.pump_until_quiet(Duration::from_secs(6));
        assert!(
            oracle.session.typed_shell_input_live(),
            "the shell integration must arm the gate, or the probe measures nothing \
             (confirmed={confirmed})"
        );

        // The drag, queued while the buffer is full.
        oracle.project_resize(DEFER_PROBE_WIDE, DEFER_PROBE_ROWS);
        oracle.pump_for(RESIZE_REQUEST_QUIET + Duration::from_millis(40));

        // The storm. Each keystroke is one erase-and-rewrite of the whole line, and the loop is
        // pumped at its own rate throughout — which is exactly where a split lands.
        let mut samples = 0usize;
        let mut blank_samples = 0usize;
        for index in 0..40 {
            // A character and its backspace: the buffer ends where it started, and every one of the
            // forty keystrokes between is a full redraw of a line taller than the pane.
            let keystroke: &[u8] = if index % 2 == 0 { b"1" } else { b"\x7f" };
            oracle.pty.write(keystroke).unwrap();
            let deadline = Instant::now() + Duration::from_millis(50);
            while Instant::now() < deadline {
                oracle.pump_once();
                samples += 1;
                if !oracle.session.typed_shell_input_live() {
                    blank_samples += 1;
                }
            }
        }
        let commits_while_typing = oracle.commits[1..].to_vec();

        // RELEASE: the command is submitted and the line stays empty through the quiet window.
        oracle.pty.write(b"\r").unwrap();
        oracle.pump_for(RESIZE_REQUEST_QUIET + Duration::from_millis(200));
        oracle.pump_until_quiet(Duration::from_secs(6));

        Some(BlankWindowOutcome {
            confirmed,
            samples,
            blank_samples,
            commits_while_typing,
            commits: oracle.commits.clone(),
        })
    }

    #[test]
    #[ignore = "dev probe: drives a real interactive PowerShell through ConPTY; host-timing sensitive"]
    fn typed_input_gate_blank_window_probe() {
        let source = conpty_source();
        let mut outcomes = Vec::new();
        for confirmed in [false, true] {
            let Some(outcome) = run_blank_window_probe(confirmed) else {
                continue;
            };
            eprintln!(
                "BT_CONPTY_BLANK_WINDOW_PROBE source={source} confirmed={} samples={} \
                 blank_samples={} commits_while_typing={:?} commits={:?}",
                outcome.confirmed,
                outcome.samples,
                outcome.blank_samples,
                outcome.commits_while_typing,
                outcome.commits
            );
            outcomes.push(outcome);
        }
        assert_eq!(outcomes.len(), 2, "the probe drove no live shell");
        let before = &outcomes[0];
        let after = &outcomes[1];
        // RED-CHECK: releasing on one sample really does hand the child a size mid-buffer. The
        // gate has no bypass in it and the buffer is never empty in this span — the release comes
        // from the blank instant of a redraw, which is the whole fault.
        assert!(
            !before.commits_while_typing.is_empty(),
            "releasing on a single blank sample must reach the fault's precondition, or the pair \
             proves nothing: blank_samples={} of {}",
            before.blank_samples,
            before.samples
        );
        assert!(
            after.commits_while_typing.is_empty(),
            "no size may reach the child across the redraw storm, got {:?} (blank_samples={} of \
             {})",
            after.commits_while_typing,
            after.blank_samples,
            after.samples
        );
        assert_eq!(
            after.commits,
            vec![
                (DEFER_PROBE_NARROW, DEFER_PROBE_ROWS),
                (DEFER_PROBE_WIDE, DEFER_PROBE_ROWS)
            ],
            "the queued size lands exactly once, after the submitted line stays empty"
        );
    }

    fn invoke_prompt_probe_startup(prompt: &str) -> String {
        format!(
            "Import-Module PSReadLine; \
             [Console]::Write(([string][char]27) + ']777;BT_PSRL_VERSION=' + \
             (Get-Module PSReadLine).Version + [char]7); {} \
             function global:prompt {{ '{prompt}' }}; . '{}'",
            test_shell::HYGIENE,
            integration_script_path().display()
        )
    }

    /// Dev probe: pins the VT-input spelling that ConPTY translates into the physical key used by
    /// the shell integration's private InvokePrompt binding. The sentinel comes from the handler,
    /// not from the startup script, so observing it proves the complete VT -> ConPTY -> PSReadLine
    /// chord path.
    #[test]
    #[ignore = "dev probe: drives real PSReadLine handlers through ConPTY"]
    fn invoke_prompt_key_translation_probe() {
        let startup = "Import-Module PSReadLine; \
            [Console]::Write(([string][char]27) + ']777;BT_PSRL_VERSION=' + \
            (Get-Module PSReadLine).Version + [char]7); \
            <#folio-test-shell-hygiene#> \
            Set-PSReadLineKeyHandler -Chord F24 -ScriptBlock { \
            [Console]::Write(([string][char]27) + ']777;BT_KEY_F24' + [char]7) }; \
            Set-PSReadLineKeyHandler -Chord Ctrl+Alt+F12 -ScriptBlock { \
            [Console]::Write(([string][char]27) + ']777;BT_KEY_CAF12' + [char]7) }; \
            Set-PSReadLineKeyHandler -Chord Ctrl+Alt+Shift+F12 -ScriptBlock { \
            [Console]::Write(([string][char]27) + ']777;BT_KEY_CASF12' + [char]7) }; \
            function global:prompt { 'BTKEY> ' }";
        let candidates: [(&str, &[u8]); 5] = [
            ("xterm-f24", b"\x1b[45~"),
            ("shift-f12", b"\x1b[24;2~"),
            ("ctrl-alt-f12", b"\x1b[24;7~"),
            ("ctrl-alt-shift-f12", b"\x1b[24;8~"),
            ("ctrl-alt-shift-f4", b"\x1b[1;8S"),
        ];

        for shell in ["pwsh.exe", "powershell.exe"] {
            let mut oracle = InteractiveOracle::spawn_shell_with(shell, startup, 80, 10);
            oracle.wait_for_output_since(0, b"BT_PSRL_VERSION=");
            oracle.pump_until_quiet(Duration::from_secs(6));
            let version = psreadline_version(&oracle.raw_output);
            for (label, input) in candidates {
                let mark = oracle.raw_output.len();
                oracle.session.write(input).unwrap();
                oracle.pump_for(Duration::from_millis(400));
                let output = &oracle.raw_output[mark..];
                eprintln!(
                    "BT_CONPTY_INVOKE_KEY_PROBE source={} shell={shell} psreadline={version} \
                     candidate={label} \
                     input={} output={}",
                    conpty_source(),
                    escaped(input),
                    escaped(output)
                );
                if label == "ctrl-alt-shift-f12" {
                    assert!(
                        output
                            .windows(b"BT_KEY_CASF12".len())
                            .any(|window| { window == b"BT_KEY_CASF12" }),
                        "the shipped VT sequence must reach the private chord on {shell} \
                         PSReadLine {version}"
                    );
                }
                if label == "xterm-f24" {
                    assert!(
                        !output
                            .windows(b"BT_KEY_F24".len())
                            .any(|window| window == b"BT_KEY_F24"),
                        "F24 unexpectedly became usable; reconsider the private chord"
                    );
                }
            }
        }
    }

    #[test]
    #[ignore = "dev probe: compares an empty-prompt resize with and without InvokePrompt"]
    fn empty_prompt_resize_invoke_prompt_pair_probe() {
        const PROMPT: &str = "BTINVOKE 012345678901234567890123456789012> ";
        const HISTORY: &str = "Write-Output BT_INVOKE_HISTORY";
        const HISTORY_OUTPUT: &str = "BT_INVOKE_HISTORY";
        let startup = invoke_prompt_probe_startup(PROMPT);
        let wide_tail = PROMPT[38..].trim_end();
        let expected = format!("{PROMPT}{HISTORY}");
        for shell in ["pwsh.exe", "powershell.exe"] {
            let mut outcomes = Vec::new();
            for invoke in [false, true] {
                let mut oracle = AppResizeOracle::spawn(shell, &startup, 38, 14);
                // The product-timing arm is the version that actually repaints. For 2.0.0, land
                // the resize first and bracket the no-op injection at one stable geometry so the
                // before/after row comparison measures the handler and nothing else.
                oracle.invoke_prompt_after_resize = invoke && shell == "pwsh.exe";
                assert!(
                    oracle
                        .settle_at_prompt_matching(&|line| line == wide_tail)
                        .is_some()
                );
                oracle.pty.write(HISTORY.as_bytes()).unwrap();
                oracle.pty.write(b"\r").unwrap();
                oracle.pump_for(Duration::from_millis(700));
                assert!(
                    oracle
                        .settle_at_prompt_matching(&|line| line == wide_tail)
                        .is_some()
                );
                let mark = oracle.raw_output.len();
                oracle.project_resize(29, 14);
                oracle.pump_for(RESIZE_REQUEST_QUIET + Duration::from_millis(100));
                oracle.pump_for(Duration::from_millis(1_500));
                oracle.pump_until_quiet(Duration::from_secs(6));

                let mut no_op_output = Vec::new();
                if shell == "powershell.exe" && invoke {
                    let before_injection = oracle.session.terminal().visible_text();
                    let injection_mark = oracle.raw_output.len();
                    oracle.write_invoke_prompt();
                    oracle.pump_for(Duration::from_millis(500));
                    oracle.pump_until_quiet(Duration::from_secs(6));
                    no_op_output.extend_from_slice(&oracle.raw_output[injection_mark..]);
                    let after_injection = oracle.session.terminal().visible_text();
                    assert_eq!(
                        after_injection, before_injection,
                        "PSReadLine 2.0.0 no-op must preserve every visible row"
                    );
                    assert!(
                        no_op_output.is_empty(),
                        "the production no-op emits no repaint or literal input: {}",
                        escaped(&no_op_output)
                    );
                    assert!(
                        !after_injection.concat().contains("24;8~"),
                        "the consumed VT chord must not leak into the PSReadLine buffer"
                    );
                }

                let recall_mark = oracle.raw_output.len();
                oracle.pty.write(b"\x1b[A").unwrap();
                oracle.pump_for(Duration::from_millis(900));
                oracle.pump_until_quiet(Duration::from_secs(6));
                let resize_output = &oracle.raw_output[mark..recall_mark];
                let recall_output = &oracle.raw_output[recall_mark..];
                let recall_addresses = redraw_addresses(recall_output);
                let rows = oracle.session.terminal().visible_text();
                let cursor = oracle.session.terminal().cursor();
                let input = wrapped_input_line(&rows, cursor.row, PROMPT, 29);
                let version = psreadline_version(&oracle.raw_output);
                let history_output_survived =
                    rows.iter().any(|row| row.trim_end() == HISTORY_OUTPUT);
                eprintln!(
                    "BT_CONPTY_EMPTY_INVOKE_PAIR source={} shell={shell} psreadline={version} \
                     invoke={invoke} writes={} resize_addresses={:?} recall_addresses={:?} \
                     history_output_survived={history_output_survived} input={input:?} \
                     expected={expected:?} rows={:?} no_op_output={} resize_output={} \
                     recall_output={}",
                    conpty_source(),
                    oracle.invoke_prompt_writes,
                    cursor_addresses(resize_output),
                    recall_addresses,
                    occupied_rows(&rows),
                    escaped(&no_op_output),
                    escaped(resize_output),
                    escaped(recall_output)
                );
                outcomes.push((
                    invoke,
                    oracle.invoke_prompt_writes,
                    recall_addresses,
                    input,
                    history_output_survived,
                ));
            }

            let red = &outcomes[0];
            let green = &outcomes[1];
            assert!(!red.0 && green.0);
            assert_eq!(red.1, 0, "the red arm injects no repaint chord");
            assert_eq!(green.1, 1, "the green arm injects exactly one chord");
            if shell == "pwsh.exe" {
                assert_eq!(
                    red.2.first().map(|address| address.1),
                    Some(7),
                    "red check: history recall must start at the old prompt tail"
                );
                assert_ne!(
                    red.3, expected,
                    "red check: the stale anchor must overwrite the resized prompt tail"
                );
                assert_eq!(
                    green.2.first().map(|address| address.1),
                    Some(16),
                    "InvokePrompt must move history recall to the new prompt tail"
                );
                assert_eq!(
                    green.3, expected,
                    "the pwsh green arm must leave one clean input line"
                );
                assert!(
                    green.4,
                    "InvokePrompt must preserve the command output printed before injection"
                );
            } else {
                assert_eq!(
                    green.3, red.3,
                    "the 2.0.0 no-op must not change the subsequent redraw outcome"
                );
                assert_eq!(green.4, red.4);
            }
        }
    }

    /// Dev probe for the real divider gesture: every stop is long enough to commit, so the
    /// red arm restores the old unconditional InvokePrompt handler; the green arm drives the
    /// shipped empty-buffer re-anchor-only handler. The prompt deliberately wraps at both narrow
    /// widths; any abandoned repaint is therefore visible both as another `BTCHAIN` opening and as
    /// text outside the one expected logical prompt.
    #[test]
    #[ignore = "dev probe: drives a chain of committed resizes through real PSReadLine"]
    fn empty_prompt_committed_resize_chain_reanchor_pair_probe() {
        const PROMPT: &str = "BTCHAIN 012345678901234567890123456789012> ";
        const WIDTHS: [u16; 4] = [100, 29, 100, 29];
        let startup = invoke_prompt_probe_startup(PROMPT);
        let initial_tail = PROMPT[38..].trim_end();
        let mut outcomes = Vec::new();

        for reanchor_only in [false, true] {
            let arm_startup = if reanchor_only {
                startup.clone()
            } else {
                format!(
                    "{startup}; Set-PSReadLineKeyHandler -Chord Ctrl+Alt+Shift+F12 \
                     -ScriptBlock {{ param($key, $arg) \
                     [Microsoft.PowerShell.PSConsoleReadLine]::InvokePrompt($key, $arg) }}"
                )
            };
            let mut oracle = AppResizeOracle::spawn("pwsh.exe", &arm_startup, 38, 24);
            oracle.invoke_prompt_after_resize = true;
            assert!(
                oracle
                    .settle_at_prompt_matching(&|line| line == initial_tail)
                    .is_some()
            );
            let initial_rows = oracle.session.terminal().visible_text();
            let initial_prompt_lines = initial_rows.concat().match_indices("BTCHAIN ").count();
            assert_eq!(initial_prompt_lines, 1);

            for columns in WIDTHS {
                let mark = oracle.raw_output.len();
                oracle.project_resize(columns, 24);
                oracle.pump_for(RESIZE_REQUEST_QUIET * 2 + Duration::from_millis(100));
                oracle.pump_until_quiet(Duration::from_secs(6));
                let rows = oracle.session.terminal().visible_text();
                let prompt_lines = rows.concat().match_indices("BTCHAIN ").count();
                let visible = occupied_rows(&rows);
                let visible_text = visible
                    .iter()
                    .map(|(_, row)| row.as_str())
                    .collect::<String>();
                eprintln!(
                    "BT_CONPTY_EMPTY_CHAIN_STEP source={} psreadline={} \
                     reanchor_only={reanchor_only} \
                     columns={columns} writes={} prompt_lines={prompt_lines} rows={visible:?} \
                     output={}",
                    conpty_source(),
                    psreadline_version(&oracle.raw_output),
                    oracle.invoke_prompt_writes,
                    escaped(&oracle.raw_output[mark..])
                );
                if reanchor_only {
                    assert_eq!(
                        prompt_lines, 1,
                        "every green-arm commit must retain one prompt: {visible:?}"
                    );
                    assert_eq!(
                        visible_text,
                        PROMPT.trim_end(),
                        "every green-arm commit must leave no wrapped fragment: {visible:?}"
                    );
                }
            }

            let rows = oracle.session.terminal().visible_text();
            let visible = occupied_rows(&rows);
            let prompt_lines = rows.concat().match_indices("BTCHAIN ").count();
            let visible_text = visible
                .iter()
                .map(|(_, row)| row.as_str())
                .collect::<String>();
            let clean = prompt_lines == 1 && visible_text == PROMPT.trim_end();
            eprintln!(
                "BT_CONPTY_EMPTY_CHAIN_SUMMARY source={} psreadline={} \
                 reanchor_only={reanchor_only} \
                 writes={} prompt_lines={prompt_lines} clean={clean} rows={visible:?}",
                conpty_source(),
                psreadline_version(&oracle.raw_output),
                oracle.invoke_prompt_writes
            );
            outcomes.push((reanchor_only, prompt_lines, clean, visible));
        }

        let red = &outcomes[0];
        let green = &outcomes[1];
        assert!(!red.0 && green.0);
        assert!(
            red.1 > 1,
            "red arm must reproduce the reported prompt-line growth: {:?}",
            red.3
        );
        assert!(!red.2, "red arm must retain old wrapped prompt fragments");
        assert_eq!(
            green.1, 1,
            "re-anchor arm must retain exactly one visible prompt: {:?}",
            green.3
        );
        assert!(
            green.2,
            "re-anchor arm must leave no old wrapped prompt fragments: {:?}",
            green.3
        );
    }

    #[test]
    #[ignore = "dev probe: proves sessions without OSC 133 receive no private repaint input"]
    fn invoke_prompt_requires_open_osc133_input_region_probe() {
        let startup = "function global:prompt { 'BTNOINTEGRATION> ' }";
        let mut oracle = AppResizeOracle::spawn("pwsh.exe", startup, 50, 10);
        oracle.invoke_prompt_after_resize = true;
        assert!(oracle.settle_at_prompt("BTNOINTEGRATION> "));
        oracle.project_resize(40, 10);
        oracle.pump_for(RESIZE_REQUEST_QUIET + Duration::from_millis(300));
        oracle.pump_until_quiet(Duration::from_secs(6));
        eprintln!(
            "BT_CONPTY_INVOKE_SCOPE source={} shell=pwsh.exe osc133_open={} writes={} commits={:?}",
            conpty_source(),
            oracle.session.shell_prompt_opened_in_order(),
            oracle.invoke_prompt_writes,
            oracle.commits
        );
        assert_eq!(oracle.commits, vec![(40, 10)]);
        assert_eq!(oracle.invoke_prompt_writes, 0);
    }

    #[test]
    #[ignore = "dev probe: proves the shipped PSReadLine 2.0.0 handler consumes the private chord"]
    fn psreadline_2_no_op_handler_consumes_invoke_prompt_chord_probe() {
        const SENTINEL: &[u8] = b"BT_PSREADLINE_NOOP";
        let startup = format!(
            "$env:BT_PSREADLINE_NOOP_PROBE = '1'; {}",
            invoke_prompt_probe_startup("BTNOOP> ")
        );
        let mut oracle = InteractiveOracle::spawn_shell_with("powershell.exe", &startup, 80, 10);
        oracle.wait_for_output_since(0, b"BT_PSRL_VERSION=2.0.0");
        oracle.wait_for_current_line("BTNOOP>");
        oracle.pump_until_quiet(Duration::from_secs(6));
        let before = oracle.terminal.visible_text();
        let mark = oracle.raw_output.len();
        oracle
            .session
            .write(PSREADLINE_INVOKE_PROMPT_INPUT)
            .unwrap();
        oracle.wait_for_output_since(mark, SENTINEL);
        oracle.pump_until_quiet(Duration::from_secs(6));
        let output = &oracle.raw_output[mark..];
        let after = oracle.terminal.visible_text();
        eprintln!(
            "BT_CONPTY_PSREADLINE2_NOOP source={} shell=powershell.exe psreadline=2.0.0 \
             input={} sentinel_seen={} rows_unchanged={} output={}",
            conpty_source(),
            escaped(PSREADLINE_INVOKE_PROMPT_INPUT),
            output
                .windows(SENTINEL.len())
                .any(|window| window == SENTINEL),
            before == after,
            escaped(output)
        );
        assert!(
            output
                .windows(SENTINEL.len())
                .any(|window| window == SENTINEL),
            "the environment-gated sentinel proves the shipped no-op handler ran"
        );
        assert_eq!(after, before, "the no-op must preserve every visible row");
        assert!(
            !output
                .windows(b"\x1b[2J".len())
                .any(|window| window == b"\x1b[2J"),
            "the 2.0.0 branch must never call InvokePrompt's ED 2 path"
        );
        assert!(
            !output
                .windows(b"24;8~".len())
                .any(|window| window == b"24;8~"),
            "the chord was consumed, not inserted as literal input"
        );
    }

    /// RED/GREEN HISTORY-TRANSPARENCY PROBE for the private resize-anchor chord. PSReadLine's
    /// `InputLoop` treats a private script handler like every other editing command: unless its
    /// history counters advance, post-dispatch cleanup clears the active walk and puts
    /// `_currentHistoryIndex` back at the newest end. This drives that exact sequence through real
    /// ConPTY on both private shapes installed on the development machine:
    ///
    /// * non-empty: Up recalls `echo`, the chord lands, and the next Up must continue to the older
    ///   `Write-Output` entry (the red arm incorrectly recalls `echo` again);
    /// * empty: the chord lands at an ordinary empty prompt, where it must not manufacture a
    ///   history session, and a one-step Up must still recall the newest entry.
    ///
    /// Read the `BT_CONPTY_HISTORY_TRANSPARENCY` lines on stderr:
    ///   `cargo test -p bt-pty psreadline_resize_chord_history_transparency -- --ignored --nocapture`
    #[test]
    #[ignore = "dev probe: drives real PSReadLine 2.4.5 and 2.0.0 history through ConPTY"]
    fn psreadline_resize_chord_history_transparency_pair_probe() {
        const PROMPT: &str = "BTHIST> ";
        const OLDER: &str = "Write-Output BT_HISTORY_OLDER";
        const NEWEST: &str = "echo BT_HISTORY_NEWEST";
        const SEEDED: &[u8] = b"BT_HISTORY_TRANSPARENCY_SEEDED";
        const HISTORY_MARKER: &[u8] = b"BT_PSREADLINE_HISTORY=";
        let mut outcomes = Vec::new();

        for shell in ["pwsh.exe", "powershell.exe"] {
            let fallback_arms: &[bool] = if shell == "pwsh.exe" {
                &[false, true]
            } else {
                &[false]
            };
            for &force_fallback in fallback_arms {
                for buffer_nonempty in [true, false] {
                    for red in [true, false] {
                        let arm = if red {
                            "$env:BT_PSREADLINE_HISTORY_TRANSPARENCY_RED_PROBE = '1'; "
                        } else {
                            ""
                        };
                        let fallback = if force_fallback {
                            "$env:BT_PSREADLINE_REANCHOR_PROBE = '1'; \
                         $env:BT_PSREADLINE_REANCHOR_FORCE_FALLBACK_PROBE = '1'; "
                        } else {
                            ""
                        };
                        let startup = format!(
                            "$env:BT_PSREADLINE_HISTORY_PROBE = '1'; {arm}{fallback}{}; \
                         Set-PSReadLineKeyHandler -Chord Ctrl+g -ScriptBlock {{ \
                         [Microsoft.PowerShell.PSConsoleReadLine]::ClearHistory(); \
                         [Microsoft.PowerShell.PSConsoleReadLine]::AddToHistory('{OLDER}'); \
                         [Microsoft.PowerShell.PSConsoleReadLine]::AddToHistory('{NEWEST}'); \
                         [Console]::Write(([string][char]27) + \
                         ']777;BT_HISTORY_TRANSPARENCY_SEEDED' + [char]7) }}",
                            invoke_prompt_probe_startup(PROMPT)
                        );
                        let mut oracle =
                            InteractiveOracle::spawn_shell_with(shell, &startup, 100, 12);
                        oracle.wait_for_output_since(0, b"BT_PSRL_VERSION=");
                        oracle.wait_for_current_line(PROMPT.trim_end());

                        let seed_mark = oracle.raw_output.len();
                        oracle.session.write(b"\x07").unwrap();
                        oracle.wait_for_output_since(seed_mark, SEEDED);
                        oracle.pump_until_quiet(Duration::from_secs(6));

                        if buffer_nonempty {
                            oracle.session.write(b"\x1b[A").unwrap();
                            oracle.wait_for_current_line(&format!("{PROMPT}{NEWEST}"));
                            oracle.pump_until_quiet(Duration::from_secs(6));
                        }

                        let chord_mark = oracle.raw_output.len();
                        oracle
                            .session
                            .write(PSREADLINE_INVOKE_PROMPT_INPUT)
                            .unwrap();
                        oracle.wait_for_output_since(chord_mark, HISTORY_MARKER);
                        oracle.pump_until_quiet(Duration::from_secs(6));

                        oracle.session.write(b"\x1b[A").unwrap();
                        oracle.pump_for(Duration::from_millis(500));
                        oracle.pump_until_quiet(Duration::from_secs(6));
                        let actual = oracle.current_line();
                        let expected = if buffer_nonempty && !red {
                            format!("{PROMPT}{OLDER}")
                        } else {
                            format!("{PROMPT}{NEWEST}")
                        };
                        let version = psreadline_version(&oracle.raw_output);
                        let chord_output = escaped(&oracle.raw_output[chord_mark..]);
                        eprintln!(
                            "BT_CONPTY_HISTORY_TRANSPARENCY source={} shell={shell} \
                         psreadline={version} red={red} force_fallback={force_fallback} \
                         buffer_nonempty={buffer_nonempty} \
                         actual={actual:?} expected={expected:?} chord_output={chord_output}",
                            conpty_source()
                        );
                        assert_eq!(actual, expected);
                        if force_fallback {
                            assert!(
                                chord_output.contains("BT_PSREADLINE_REANCHOR_FALLBACK="),
                                "the forced fallback arm did not enter InvokePrompt: {chord_output}"
                            );
                        }
                        outcomes.push((
                            shell,
                            force_fallback,
                            buffer_nonempty,
                            red,
                            version,
                            actual,
                        ));
                    }
                }
            }
        }

        assert_eq!(
            outcomes.len(),
            12,
            "every repair/fallback/no-op, buffer, and red-green arm must run"
        );
    }

    /// The user's exact non-empty gesture. The red arm reinstalls the retired unconditional
    /// InvokePrompt branch; the green arm uses the shipped zero-repaint anchor repair. Every stop
    /// is allowed through the app's real quiet gate, including a command that was already longer
    /// than the initial pane. A final edit proves the repaired render baseline agrees with B.
    #[test]
    #[ignore = "dev probe: live-resizes non-empty PSReadLine buffers through real ConPTY"]
    fn nonempty_buffer_committed_resize_chain_reanchor_pair_probe() {
        const PROMPT: &str = "BTINVOKE 012345678901234567890123456789012> ";
        const TYPED: &str =
            "Write-Output 012345678901234567890123456789012345678901234567890123456789";
        const WIDTHS: [u16; 3] = [24, 100, 24];
        let startup = invoke_prompt_probe_startup(PROMPT);
        let expected = format!("{PROMPT}{TYPED}");
        let mut outcomes = Vec::new();

        for reanchor_only in [false, true] {
            let arm_startup = if reanchor_only {
                startup.clone()
            } else {
                format!(
                    "{startup}; Set-PSReadLineKeyHandler -Chord Ctrl+Alt+Shift+F12 \
                     -ScriptBlock {{ param($key, $arg) \
                     [Microsoft.PowerShell.PSConsoleReadLine]::InvokePrompt($key, $arg) }}"
                )
            };
            let mut oracle = AppResizeOracle::spawn("pwsh.exe", &arm_startup, 38, 24);
            oracle.invoke_prompt_after_resize = true;
            assert!(
                oracle
                    .settle_at_prompt_matching(&|line| line == PROMPT[38..].trim_end())
                    .is_some()
            );
            oracle.pty.write(TYPED.as_bytes()).unwrap();
            oracle.pump_for(Duration::from_millis(900));
            oracle.pump_until_quiet(Duration::from_secs(6));
            assert!(oracle.session.typed_shell_input_live());
            let version = psreadline_version(&oracle.raw_output);
            assert_eq!(version, "2.4.5");
            let mut maximum_prompt_copies = 1;
            let mut clean_throughout = true;

            for columns in WIDTHS {
                let mark = oracle.raw_output.len();
                let prior_writes = oracle.invoke_prompt_writes;
                oracle.project_resize(columns, 24);
                oracle.pump_for(RESIZE_REQUEST_QUIET * 2 + Duration::from_millis(100));
                oracle.pump_for(Duration::from_millis(1_500));
                oracle.pump_until_quiet(Duration::from_secs(6));
                let emitted = &oracle.raw_output[mark..];
                let rows = oracle.session.terminal().visible_text();
                let cursor = oracle.session.terminal().cursor();
                let input = wrapped_input_line(&rows, cursor.row, PROMPT, columns);
                let prompt_copies = rows.concat().match_indices("BTINVOKE ").count();
                let clean = input == expected && prompt_copies == 1;
                maximum_prompt_copies = maximum_prompt_copies.max(prompt_copies);
                clean_throughout &= clean;
                eprintln!(
                    "BT_CONPTY_NONEMPTY_CHAIN_STEP source={} psreadline={version} \
                     reanchor_only={reanchor_only} columns={columns} writes={} \
                     prompt_copies={prompt_copies} clean={clean} input={input:?} \
                     expected={expected:?} rows={:?} output={}",
                    conpty_source(),
                    oracle.invoke_prompt_writes,
                    occupied_rows(&rows),
                    escaped(emitted)
                );
                assert_eq!(oracle.invoke_prompt_writes, prior_writes + 1);
                if reanchor_only {
                    assert_eq!(prompt_copies, 1, "zero-output repair duplicated the prompt");
                    assert_eq!(
                        input, expected,
                        "zero-output repair moved or copied the input"
                    );
                    assert!(
                        !emitted
                            .windows(b"\x1b]133;A\x07".len())
                            .any(|window| window == b"\x1b]133;A\x07"),
                        "the green handler must not invoke the prompt function"
                    );
                    assert!(
                        !emitted
                            .windows(b"BT_PSREADLINE_REANCHOR_FALLBACK".len())
                            .any(|window| window == b"BT_PSREADLINE_REANCHOR_FALLBACK"),
                        "the green handler unexpectedly used its reflection fallback"
                    );
                }
            }

            let edit_mark = oracle.raw_output.len();
            oracle.pty.write(b"Z").unwrap();
            oracle.pump_for(Duration::from_millis(900));
            oracle.pump_until_quiet(Duration::from_secs(6));
            let rows = oracle.session.terminal().visible_text();
            let cursor = oracle.session.terminal().cursor();
            let input = wrapped_input_line(&rows, cursor.row, PROMPT, 24);
            let expected_after_edit = format!("{expected}Z");
            let prompt_copies = rows.concat().match_indices("BTINVOKE ").count();
            let edit_clean = input == expected_after_edit && prompt_copies == 1;
            clean_throughout &= edit_clean;
            maximum_prompt_copies = maximum_prompt_copies.max(prompt_copies);
            eprintln!(
                "BT_CONPTY_NONEMPTY_CHAIN_SUMMARY source={} psreadline={version} \
                 reanchor_only={reanchor_only} writes={} maximum_prompt_copies={} \
                 clean_throughout={clean_throughout} edit_clean={edit_clean} input={input:?} \
                 expected={expected_after_edit:?} rows={:?} edit_output={}",
                conpty_source(),
                oracle.invoke_prompt_writes,
                maximum_prompt_copies,
                occupied_rows(&rows),
                escaped(&oracle.raw_output[edit_mark..])
            );
            if reanchor_only {
                assert!(
                    edit_clean,
                    "the next character did not land at the repaired cursor"
                );
            }
            outcomes.push((
                reanchor_only,
                maximum_prompt_copies,
                clean_throughout,
                input,
            ));
        }

        let red = &outcomes[0];
        let green = &outcomes[1];
        assert!(!red.0 && green.0);
        assert!(
            red.1 > 1,
            "red InvokePrompt arm must reproduce prompt growth, got {:?}",
            red
        );
        assert!(!red.2, "red InvokePrompt arm unexpectedly stayed clean");
        assert_eq!(green.1, 1, "green arm must retain one prompt");
        assert!(green.2, "green arm must stay clean through the final edit");
        assert_eq!(green.3, format!("{expected}Z"));
    }

    /// Regression for `.tmp-repaint-capture/line-anchor-verify.vt`: prompt plus input is exactly
    /// 108 cells at width 54, so D is the wrap-pending next-row column zero. Widening to 56 retains
    /// that physical D even though the painted input's B stays at column 44. The retired arm trusts
    /// `D - cursor`, installs B at column 48 and the later PSReadLine repaint leaves the old `echo`
    /// in front of the new one. The shipped arm recognizes the exact-edge sentinel and carries B.
    #[test]
    #[ignore = "dev probe: reproduces exact-right-edge widening through real PSReadLine and ConPTY"]
    fn exact_right_edge_widen_reanchor_pair_probe() {
        const PROMPT: &str = "(base) PS D:\\Developer\\lunar-workshop\\dist> ";
        const TYPED: &str = "echo D:\\Developer\\lunar-workshop\\.tmp-repaint-capture\\sunset.svg";
        const INITIAL_COLUMNS: u16 = 54;
        const WIDE_COLUMNS: u16 = 56;
        assert_eq!(PROMPT.len(), 44);
        assert_eq!(TYPED.len(), 64);
        assert_eq!(
            (PROMPT.len() + TYPED.len()) % usize::from(INITIAL_COLUMNS),
            0
        );
        let expected = format!("{PROMPT}{TYPED}");
        let startup = invoke_prompt_probe_startup(PROMPT);
        let mut outcomes = Vec::new();

        for retired_exact_edge in [true, false] {
            let arm_startup = if retired_exact_edge {
                format!(
                    "$env:BT_PSREADLINE_REANCHOR_PROBE = '1'; \
                     $env:BT_PSREADLINE_REANCHOR_EXACT_EDGE_PROBE = '1'; {startup}"
                )
            } else {
                format!("$env:BT_PSREADLINE_REANCHOR_PROBE = '1'; {startup}")
            };
            let mut oracle = AppResizeOracle::spawn("pwsh.exe", &arm_startup, INITIAL_COLUMNS, 20);
            oracle.invoke_prompt_after_resize = true;
            assert!(oracle.settle_at_prompt(PROMPT));
            oracle.pty.write(TYPED.as_bytes()).unwrap();
            oracle.pump_for(Duration::from_millis(900));
            oracle.pump_until_quiet(Duration::from_secs(6));
            assert_eq!(oracle.session.terminal().cursor().column, 0);

            let mark = oracle.raw_output.len();
            oracle.project_resize(WIDE_COLUMNS, 20);
            oracle.pump_for(RESIZE_REQUEST_QUIET * 2 + Duration::from_millis(100));
            oracle.pump_for(Duration::from_millis(1_700));
            oracle.pump_until_quiet(Duration::from_secs(6));
            // The recording's PSReadLine resize poll eventually issued the full repaint on its own.
            // A final edit deterministically asks the same render cache for its next diff, exposing
            // the installed B without relying on that private poll's wall-clock cadence.
            oracle.pty.write(b"Z").unwrap();
            oracle.pump_for(Duration::from_millis(900));
            oracle.pump_until_quiet(Duration::from_secs(6));
            let rows = oracle.composed_rows();
            let cursor = oracle.session.terminal().cursor();
            let input = wrapped_input_line(&rows, cursor.row, PROMPT, WIDE_COLUMNS);
            let output = &oracle.raw_output[mark..];
            let exact_mode = output
                .windows(b"BT_PSREADLINE_REANCHOR=exact-right-edge-widen".len())
                .any(|window| window == b"BT_PSREADLINE_REANCHOR=exact-right-edge-widen");
            let expected_after_edit = format!("{expected}Z");
            let spliced = rows.concat().contains("echoecho") || input != expected_after_edit;
            eprintln!(
                "BT_CONPTY_EXACT_EDGE_PAIR source={} psreadline={} retired_exact_edge={} \
                 spliced={spliced} exact_mode={exact_mode} input={input:?} \
                 expected={expected_after_edit:?} \
                 cursor=({}, {}) rows={:?} output={}",
                conpty_source(),
                psreadline_version(&oracle.raw_output),
                retired_exact_edge,
                cursor.row,
                cursor.column,
                occupied_rows(&rows),
                escaped(output)
            );
            outcomes.push((
                retired_exact_edge,
                spliced,
                exact_mode,
                input,
                expected_after_edit,
            ));
        }

        let red = &outcomes[0];
        let green = &outcomes[1];
        assert!(red.0 && !green.0);
        assert!(
            red.1,
            "the retired physical-D arm must reproduce the splice: {red:?}"
        );
        assert!(!red.2);
        assert!(
            !green.1,
            "the exact-edge guard left the line spliced: {green:?}"
        );
        assert!(
            green.2,
            "the dev marker must prove the exact-edge branch ran"
        );
        assert_eq!(green.3, green.4);
    }

    /// Regression for `.tmp-repaint-capture/render-ledger-verify.vt`: the handler's Console cursor
    /// read emits `CSI 6 n` before the child cursor has settled after a committed resize. The
    /// immediate red arm receives a width-consistent but early CPR at every stop and installs those
    /// intermediate positions into PSReadLine. The green arm retains one repair debt through the
    /// storm and sends it only when the final resize transaction has been quiet after child output.
    #[test]
    #[ignore = "dev probe: races real PSReadLine cursor reads against chained ConPTY resizes"]
    fn reanchor_cursor_cpr_resize_storm_pair_probe() {
        const PROMPT: &str = "(base) PS D:\\Developer\\lunar-workshop\\dist> ";
        const FIRST_HISTORY: &str = "Write-Output ('BT_APP_' + 'INPUT_OK')";
        const SECOND_HISTORY: &str = "echo \"[Image: x]\"";
        const FINAL_COLUMNS: u16 = 54;
        let first_history_literal = FIRST_HISTORY.replace('\'', "''");
        let startup = format!(
            "$env:BT_PSREADLINE_REANCHOR_PROBE = '1'; {}; \
             Set-PSReadLineKeyHandler -Chord Ctrl+g -ScriptBlock {{ \
             if ($global:BT_STORM_HISTORY_STAGE -eq 1) {{ \
             [Microsoft.PowerShell.PSConsoleReadLine]::AddToHistory('{SECOND_HISTORY}') \
             }} else {{ \
             [Microsoft.PowerShell.PSConsoleReadLine]::AddToHistory('{first_history_literal}'); \
             $global:BT_STORM_HISTORY_STAGE = 1 \
             }}; \
             [Console]::Write(([string][char]27) + ']777;BT_STORM_HISTORY_SEEDED' + [char]7) }}",
            invoke_prompt_probe_startup(PROMPT)
        );
        let first_expected = format!("{PROMPT}{FIRST_HISTORY}");
        let second_expected = format!("{PROMPT}{SECOND_HISTORY}");
        let mut outcomes = Vec::new();

        for delayed in [false, true] {
            let arm_startup = if delayed {
                startup.clone()
            } else {
                format!("$env:BT_PSREADLINE_REANCHOR_WHOLE_SCREEN_PROBE = '1'; {startup}")
            };
            let mut oracle = AppResizeOracle::spawn("pwsh.exe", &arm_startup, FINAL_COLUMNS, 20);
            oracle.invoke_prompt_after_resize = true;
            oracle.reanchor_after_resize_quiescence = delayed;
            assert!(oracle.settle_at_prompt(PROMPT));

            oracle.pty.write(b"\x07").unwrap();
            oracle.pump_for(Duration::from_millis(500));
            oracle.pty.write(b"\x1b[A").unwrap();
            oracle.pump_for(Duration::from_millis(900));
            oracle.pump_until_quiet(Duration::from_secs(6));
            let rows = oracle.session.terminal().visible_text();
            let cursor = oracle.session.terminal().cursor();
            assert_eq!(
                wrapped_input_line(&rows, cursor.row, PROMPT, FINAL_COLUMNS),
                first_expected
            );
            // Put the shorter entry at the top without changing the currently displayed first
            // recall. The repair chord itself is a non-history key and PSReadLine resets its
            // history-navigation index, so the final Up deterministically selects this entry.
            oracle.pty.write(b"\x07").unwrap();
            oracle.pump_for(Duration::from_millis(500));

            let resize_mark = oracle.raw_output.len();
            oracle.cpr_log.clear();
            // Each burst is dense projection with no output pump. Stop long enough to commit its
            // final width; the red arm then gets only its immediate handler exchange before the
            // pointer resumes, never the editor's later resize poll/redraw.
            for widths in [
                &[48u16, 40, 33, 27][..],
                &[35u16, 44, 58, 70][..],
                &[66u16, 62, 58, FINAL_COLUMNS][..],
            ] {
                for columns in widths {
                    oracle.project_resize(*columns, 20);
                }
                oracle.pump_until_committed(Duration::from_secs(3));
                // Let this commit's immediate handler complete its DSR/CPR at the committed grid,
                // but resume well before PSReadLine's later resize poll/redraw. This is the capture's
                // three `6n -> CUP` exchanges without the stronger wrong-local-grid fallback case.
                oracle.pump_for(Duration::from_millis(100));
            }
            oracle.pump_for(Duration::from_millis(1_500));
            oracle.pump_until_quiet(Duration::from_secs(6));

            let recall_mark = oracle.raw_output.len();
            oracle.pty.write(b"\x1b[A").unwrap();
            oracle.pump_for(Duration::from_millis(900));
            oracle.pump_until_quiet(Duration::from_secs(6));

            let rows = oracle.session.terminal().visible_text();
            let cursor = oracle.session.terminal().cursor();
            let input = wrapped_input_line(&rows, cursor.row, PROMPT, FINAL_COLUMNS);
            let joined = rows.concat();
            let residue = joined.contains("Write-Output (")
                || joined.contains("BT_APP_")
                || joined.contains("INPUT_OK");
            let prompt_row = (0..=cursor.row as usize)
                .rev()
                .find(|row| rows[*row].starts_with(PROMPT.trim_end()));
            let total_cells = PROMPT.len() + SECOND_HISTORY.len();
            let expected_cursor = prompt_row.map(|row| {
                (
                    row as u32 + (total_cells / usize::from(FINAL_COLUMNS)) as u32,
                    (total_cells % usize::from(FINAL_COLUMNS)) as u32,
                )
            });
            let cursor_correct = expected_cursor == Some((cursor.row, cursor.column));
            eprintln!(
                "BT_CONPTY_REANCHOR_CPR_STORM source={} psreadline={} delayed={delayed} \
                 commits={:?} writes={} residue={residue} cursor_correct={cursor_correct} \
                 cursor=({}, {}) expected_cursor={expected_cursor:?} input={input:?} \
                 expected={second_expected:?} cprs={:?} rows={:?} resize_output={} \
                 recall_output={}",
                conpty_source(),
                psreadline_version(&oracle.raw_output),
                oracle.commits,
                oracle.invoke_prompt_writes,
                cursor.row,
                cursor.column,
                oracle.cpr_log,
                occupied_rows(&rows),
                escaped(&oracle.raw_output[resize_mark..recall_mark]),
                escaped(&oracle.raw_output[recall_mark..])
            );
            outcomes.push((
                delayed,
                oracle.invoke_prompt_writes,
                residue,
                cursor_correct,
                input,
                oracle
                    .cpr_log
                    .iter()
                    .map(|exchange| {
                        (
                            exchange.reply.clone(),
                            exchange.local_columns,
                            exchange.conpty_columns,
                            exchange.cursor.row,
                            exchange.cursor.column,
                        )
                    })
                    .collect::<Vec<_>>(),
            ));
        }

        let red = &outcomes[0];
        let green = &outcomes[1];
        assert!(!red.0 && green.0);
        assert_eq!(red.1, 3, "the red arm injects beside every commit");
        assert!(
            red.2 || !red.3 || red.4 != second_expected,
            "the red arm must reproduce residue, offset drawing, or a wrong cursor: {red:?}"
        );
        assert!(
            red.5.iter().all(|(_, local, conpty, _, _)| local == conpty),
            "the red arm must prove that width-consistent early CPRs are still unsafe: {red:?}"
        );
        assert_eq!(green.1, 1, "the storm must coalesce to one repair");
        assert!(
            !green.2,
            "the delayed arm left old-history residue: {green:?}"
        );
        assert!(green.3, "the delayed arm left a cursor offset: {green:?}");
        assert_eq!(green.4, second_expected);
        assert!(
            green
                .5
                .iter()
                .all(|(_, local, conpty, _, _)| local == conpty),
            "the delayed arm answered CPR from an unsettled grid: {green:?}"
        );
    }

    /// Regression for `.tmp-repaint-capture/silent-reanchor-verify.vt`: after a committed resize,
    /// Up replaces a non-empty line with a shorter, completely different history entry. The
    /// retired arm leaves `_previousRender` at `_initialPrevRender`; the green arm retains its
    /// screen-matching lines and repairs only the cached console geometry.
    #[test]
    #[ignore = "dev probe: verifies shorter history recall through real PSReadLine and ConPTY"]
    fn nonempty_resize_shorter_history_recall_render_memory_pair_probe() {
        const PROMPT: &str = "BTHISTORY 012345678901234567890123456789> ";
        const HISTORY: &str = "Write-Output BT_SHORT";
        const OLD_BUFFER: &str = "echo D:\\Developer\\lunar-workshop\\.tmp-repaint-capture\\BT_OLD_RESIDUE_MUST_DISAPPEAR";
        // Keep the old width an exact multiple of the new one. That isolates render-memory loss:
        // B retains the same column through ConPTY reflow, so the red residue cannot be blamed on
        // the separate anchor-column calculation.
        const INITIAL_COLUMNS: u16 = 104;
        const RESIZED_COLUMNS: u16 = 52;
        let startup = format!(
            "{}; Set-PSReadLineKeyHandler -Chord Ctrl+g -ScriptBlock {{ \
             [Microsoft.PowerShell.PSConsoleReadLine]::AddToHistory('{HISTORY}'); \
             [Console]::Write(([string][char]27) + ']777;BT_HISTORY_SEEDED' + [char]7) }}",
            invoke_prompt_probe_startup(PROMPT)
        );
        let expected = format!("{PROMPT}{HISTORY}");
        let mut outcomes = Vec::new();

        for retired_empty_baseline in [true, false] {
            let arm_startup = if retired_empty_baseline {
                format!("$env:BT_PSREADLINE_REANCHOR_EMPTY_BASELINE_PROBE = '1'; {startup}")
            } else {
                startup.clone()
            };
            let mut oracle = AppResizeOracle::spawn("pwsh.exe", &arm_startup, INITIAL_COLUMNS, 20);
            oracle.invoke_prompt_after_resize = true;
            assert!(oracle.settle_at_prompt(PROMPT));
            let seed_mark = oracle.raw_output.len();
            oracle.pty.write(b"\x07").unwrap();
            oracle.pump_for(Duration::from_millis(500));
            assert!(
                oracle.raw_output[seed_mark..]
                    .windows(b"BT_HISTORY_SEEDED".len())
                    .any(|window| window == b"BT_HISTORY_SEEDED"),
                "the in-editor history seeding handler did not run"
            );
            oracle.pty.write(OLD_BUFFER.as_bytes()).unwrap();
            oracle.pump_for(Duration::from_millis(900));
            oracle.pump_until_quiet(Duration::from_secs(6));
            assert!(oracle.session.typed_shell_input_live());

            let resize_mark = oracle.raw_output.len();
            oracle.project_resize(RESIZED_COLUMNS, 20);
            oracle.pump_for(RESIZE_REQUEST_QUIET * 2 + Duration::from_millis(100));
            oracle.pump_for(Duration::from_millis(1_500));
            oracle.pump_until_quiet(Duration::from_secs(6));
            let recall_mark = oracle.raw_output.len();
            oracle.pty.write(b"\x1b[A").unwrap();
            oracle.pump_for(Duration::from_millis(900));
            oracle.pump_until_quiet(Duration::from_secs(6));

            let rows = oracle.session.terminal().visible_text();
            let cursor = oracle.session.terminal().cursor();
            let input = wrapped_input_line(&rows, cursor.row, PROMPT, RESIZED_COLUMNS);
            let residue = rows.concat().contains("BT_OLD_RESIDUE_MUST_DISAPPEAR");
            let opening = &PROMPT[..usize::from(RESIZED_COLUMNS).min(PROMPT.len())];
            let prompt_row = (0..=cursor.row as usize)
                .rev()
                .find(|row| rows[*row].starts_with(opening));
            let total_cells = PROMPT.len() + HISTORY.len();
            let expected_cursor = prompt_row.map(|row| {
                (
                    row as u32 + (total_cells / usize::from(RESIZED_COLUMNS)) as u32,
                    (total_cells % usize::from(RESIZED_COLUMNS)) as u32,
                )
            });
            let cursor_correct = expected_cursor == Some((cursor.row, cursor.column));
            let recall_output = &oracle.raw_output[recall_mark..];
            eprintln!(
                "BT_CONPTY_SHORTER_HISTORY_PAIR source={} psreadline={} \
                 retired_empty_baseline={retired_empty_baseline} writes={} residue={residue} \
                 cursor_correct={cursor_correct} cursor=({}, {}) expected_cursor={expected_cursor:?} \
                 input={input:?} expected={expected:?} rows={:?} resize_output={} \
                 recall_addresses={:?} recall_output={}",
                conpty_source(),
                psreadline_version(&oracle.raw_output),
                oracle.invoke_prompt_writes,
                cursor.row,
                cursor.column,
                occupied_rows(&rows),
                escaped(&oracle.raw_output[resize_mark..recall_mark]),
                redraw_addresses(recall_output),
                escaped(recall_output)
            );
            outcomes.push((
                retired_empty_baseline,
                residue,
                cursor_correct,
                input,
                (cursor.row, cursor.column),
            ));
        }

        let red = &outcomes[0];
        let green = &outcomes[1];
        assert!(red.0 && !green.0);
        assert!(
            red.1 || red.3 != expected || !red.2,
            "red arm must reproduce residue, an incomplete line, or a wrong cursor: {red:?}"
        );
        assert!(!green.1, "green arm left old-buffer glyphs: {green:?}");
        assert_eq!(
            green.3, expected,
            "green arm did not recall one complete line"
        );
        assert!(
            green.2,
            "green arm left the cursor at the wrong cell: {green:?}"
        );
    }

    /// CJK uses PSReadLine's reflected cell-width routine, not Rust's terminal width or an
    /// integration-local Unicode table. This arm crosses the same three committed geometries and
    /// then edits once more, so a one-cell anchor error cannot hide at the final cursor.
    #[test]
    #[ignore = "dev probe: verifies CJK cell math through real PSReadLine and ConPTY"]
    fn nonempty_cjk_buffer_committed_resize_chain_reanchor_probe() {
        const PROMPT: &str = "BTCJK 012345678901234567890123456789012> ";
        const TYPED: &str =
            "Write-Output '中文宽字符锚点验证中文宽字符锚点验证01234567890123456789'";
        const WIDTHS: [u16; 3] = [24, 100, 24];
        let startup = invoke_prompt_probe_startup(PROMPT);
        let expected = format!("{PROMPT}{TYPED}");
        // The terminal text oracle represents a wide cell's continuation half as a blank. Compare
        // the glyph stream without those placeholders; the probe input itself contains no
        // semantically significant repeated whitespace, and prompt copy count is checked apart.
        let glyphs = |text: &str| text.replace(' ', "");
        let mut oracle = AppResizeOracle::spawn("pwsh.exe", &startup, 38, 24);
        oracle.invoke_prompt_after_resize = true;
        assert!(
            oracle
                .settle_at_prompt_matching(&|line| line == PROMPT[38..].trim_end())
                .is_some()
        );
        oracle.pty.write(TYPED.as_bytes()).unwrap();
        oracle.pump_for(Duration::from_millis(900));
        oracle.pump_until_quiet(Duration::from_secs(6));

        for columns in WIDTHS {
            let mark = oracle.raw_output.len();
            oracle.project_resize(columns, 24);
            oracle.pump_for(RESIZE_REQUEST_QUIET * 2 + Duration::from_millis(100));
            oracle.pump_for(Duration::from_millis(1_500));
            oracle.pump_until_quiet(Duration::from_secs(6));
            let rows = oracle.composed_rows();
            let cursor = oracle.session.terminal().cursor();
            let input = wrapped_input_line(&rows, cursor.row, PROMPT, columns);
            let prompt_copies = rows.concat().match_indices("BTCJK ").count();
            eprintln!(
                "BT_CONPTY_NONEMPTY_CJK_STEP source={} psreadline={} columns={columns} \
                 writes={} prompt_copies={prompt_copies} input={input:?} expected={expected:?} \
                 rows={:?} output={}",
                conpty_source(),
                psreadline_version(&oracle.raw_output),
                oracle.invoke_prompt_writes,
                occupied_rows(&rows),
                escaped(&oracle.raw_output[mark..])
            );
            assert_eq!(prompt_copies, 1);
            assert_eq!(glyphs(&input), glyphs(&expected));
        }

        oracle.pty.write("界".as_bytes()).unwrap();
        oracle.pump_for(Duration::from_millis(900));
        oracle.pump_until_quiet(Duration::from_secs(6));
        let rows = oracle.composed_rows();
        let cursor = oracle.session.terminal().cursor();
        let input = wrapped_input_line(&rows, cursor.row, PROMPT, 24);
        let expected_after_edit = format!("{expected}界");
        let prompt_copies = rows.concat().match_indices("BTCJK ").count();
        eprintln!(
            "BT_CONPTY_NONEMPTY_CJK_SUMMARY source={} psreadline={} writes={} \
             prompt_copies={prompt_copies} input={input:?} expected={expected_after_edit:?} \
             rows={:?}",
            conpty_source(),
            psreadline_version(&oracle.raw_output),
            oracle.invoke_prompt_writes,
            occupied_rows(&rows)
        );
        assert_eq!(prompt_copies, 1);
        assert_eq!(glyphs(&input), glyphs(&expected_after_edit));
    }

    /// The width the 2026-08-17 seat recording's prompt occupies:
    /// `(base) PS `, a folder 70 characters long and `>`, plus
    /// the trailing space PowerShell's default prompt ends with. Synthesised rather than taken
    /// from that folder, because only the cell count is load-bearing and no probe should depend on
    /// one machine's directory tree.
    const NARROW_START_PROMPT_CELLS: u16 = 82;
    /// A width that prompt does *not* fit in, so `ReadLine` starts with it already wrapped.
    const NARROW_START_COLUMNS: u16 = 62;
    /// A width it does fit in. `82 % 62 == 20` is the stale anchor column the widening leaves.
    const NARROW_START_WIDENED_COLUMNS: u16 = 82;

    /// **Who owns the 2026-08-17 report**: a history recall drawn into the middle of a prompt that
    /// fits the pane, leaving the prompt's head and its tail with a blanked span between them.
    ///
    /// It reads like a terminal bug and is not one. `_initialX` is the edit anchor's column *at the
    /// current buffer width* — it is already `PromptCells % width` — and the fork's
    /// `_initialPromptCells` (`2.4.6-bt.anchorfix`) is seeded from it. So when `ReadLine` starts on
    /// a buffer narrower than the prompt, the seed is the reduced column rather than the prompt's
    /// true cell width: the one case the fork's own commit message names as uncovered, and the case
    /// upstream's `_initialX %= BufferWidth` gets wrong identically. Widening restores that reduced
    /// column. Nothing shows while the input is empty, which is why no resize appears to be
    /// involved; the first history recall then draws from column 20 of the prompt's own row, and
    /// the down-arrow blanks exactly that span:
    ///
    /// ```text
    /// PPPPPPPPPPPPPPPPPPPP                                    PPPPPPPPPPPPPPPPPPPPPPPPPP
    /// ```
    ///
    /// What this test pins is *ownership*, against the only witness that is not our own parser:
    /// `BTDUMP` reads the child's own console text buffer through `GetBufferContents`. Every
    /// visible row of that buffer must equal the row this workspace's grid drew from the same
    /// session's VT stream. While it does, the carved prompt is the child's own screen state, no
    /// correct terminal could render anything else, and the grid must not be taught to hide it —
    /// the repair belongs where the anchor is computed. `RecomputeInitialCoords` can derive it
    /// after a reflow from the physical cursor and the rendered text's display offset, which is
    /// exactly what `scripts/shell-integration/folio.ps1` already does by hand for the versions it
    /// repairs through the resize chord.
    ///
    /// Reproduced on both ConPTY implementations and both PowerShell generations; the reasoning
    /// and the two candidate repairs are recorded in `docs/DESIGN.md` §7.1.6c-3b.
    #[test]
    #[ignore = "upstream ownership record: drives a real interactive PowerShell through ConPTY"]
    fn a_recall_carved_into_the_prompt_is_the_child_s_own_console_buffer() {
        let rows = 20_u16;
        // The prompt is one repeated glyph and carries no `>`: the read-back below delimits each
        // row with one, so a prompt that ended in `>` would truncate its own row.
        let startup = format!(
            "{PROBE_STARTUP_COMMON} function global:prompt {{ 'P' * {NARROW_START_PROMPT_CELLS} }}; \
             function global:BTSEED {{ param($cmd) \
             [Microsoft.PowerShell.PSConsoleReadLine]::ClearHistory(); \
             [Microsoft.PowerShell.PSConsoleReadLine]::AddToHistory($cmd) }}; Clear-Host",
        );
        let mut oracle =
            InteractiveOracle::spawn_shell_with("pwsh.exe", &startup, NARROW_START_COLUMNS, rows);
        let prompt_head = "P".repeat(NARROW_START_COLUMNS as usize);
        let deadline = Instant::now() + Duration::from_secs(45);
        while Instant::now() < deadline {
            oracle.pump_once();
            if oracle
                .terminal
                .visible_text()
                .iter()
                .any(|row| row.starts_with(&prompt_head))
            {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        oracle.pump_until_quiet(Duration::from_secs(20));
        oracle.write_line("BTSEED 'SSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSSS'");
        oracle.pump_until_quiet(Duration::from_secs(10));

        // The product's own resize staging: one transaction, one committed pseudoconsole size.
        oracle.terminal.begin_resize_transaction();
        oracle.resize_terminal(NARROW_START_WIDENED_COLUMNS, rows);
        oracle.resize_conpty(NARROW_START_WIDENED_COLUMNS, rows);
        oracle.terminal.reconcile_resize_transaction_to_viewport();
        oracle.pump_for(Duration::from_millis(600));
        oracle.pump_until_quiet(Duration::from_secs(10));
        oracle.terminal.finish_resize_transaction();

        for keys in [b"\x1b[A".as_slice(), b"\x1b[B".as_slice()] {
            let mark = oracle.raw_output.len();
            oracle.session.write(keys).unwrap();
            oracle.pump_for(Duration::from_millis(800));
            eprintln!(
                "BT_PSREADLINE_RECALL keys={} bytes={}",
                escaped(keys),
                escaped(&oracle.raw_output[mark..])
            );
        }

        // Accepting the empty line leaves the recalled span exactly as the down-arrow left it and
        // opens a fresh prompt to type the read-back on. Typing it on the corrupted prompt would
        // draw over the very row this test compares.
        oracle.session.write(b"\r").unwrap();
        oracle.pump_until_quiet(Duration::from_secs(10));
        // Two agreeing snapshots across a quiet pump are the premise this comparison rests on: the
        // child is done drawing. Without it, a screen still settling would be read here and read
        // again by the child a moment later, and the two would differ over timing rather than over
        // anything either of them believes.
        let mut ours = oracle.terminal.visible_text();
        for _ in 0..10 {
            oracle.pump_for(Duration::from_millis(200));
            oracle.pump_until_quiet(Duration::from_secs(10));
            let again = oracle.terminal.visible_text();
            if again == ours {
                break;
            }
            ours = again;
        }
        let ours = ours;
        for (index, row) in ours.iter().enumerate() {
            if !row.is_empty() {
                eprintln!("BT_PSREADLINE_RECALL_GRID r{index}<{row}>");
            }
        }
        let last_written = ours
            .iter()
            .rposition(|row| !row.is_empty())
            .expect("the grid cannot be blank with a prompt on it");

        let start = oracle.raw_output.len();
        oracle.write_line(&format!("BTDUMP {rows}"));
        oracle.wait_for_output_since(start, b"BTDUMPEND");
        oracle.pump_until_quiet(Duration::from_secs(20));
        let emitted = String::from_utf8_lossy(&oracle.raw_output[start..]).into_owned();
        let dump = emitted
            .rsplit("BTDUMPBEGIN")
            .next()
            .and_then(|tail| tail.split("BTDUMPEND").next())
            .map(|body| body.replace(['\r', '\n'], ""))
            .expect("the read-back command must answer");
        eprintln!("BT_PSREADLINE_RECALL_CONHOST <{dump}>");
        oracle.session.shutdown().unwrap();

        // Row indices are only comparable while the child's viewport sits at its buffer's origin,
        // which is what a pseudoconsole gives it. Say so rather than assume it.
        let geometry = format!(
            " w={NARROW_START_WIDENED_COLUMNS} bh={rows} wp=0,0 ws={NARROW_START_WIDENED_COLUMNS}x{rows} "
        );
        assert!(
            dump.contains(&geometry),
            "the read-back geometry is not the pseudoconsole's own; wanted {geometry:?} in {dump}"
        );
        let theirs: Vec<String> = (0..rows)
            .map(|row| {
                let opening = format!("R{row}<");
                let tail = dump
                    .split(&opening)
                    .nth(1)
                    .unwrap_or_else(|| panic!("row {row} is missing from the read-back: {dump}"));
                tail.split('>')
                    .next()
                    .unwrap_or_default()
                    .trim_end()
                    .to_owned()
            })
            .collect();
        // Every row above the prompt the read-back was typed on. That last row is excluded because
        // the child drew the command onto it *after* `ours` was taken, so it is the one row the two
        // are not describing at the same moment.
        for row in 0..last_written {
            assert_eq!(
                ours[row].trim_end(),
                theirs[row],
                "row {row} of this grid is not the row the child's own console buffer holds; \
                 grid={ours:?} conhost={theirs:?}"
            );
        }
    }
    // ── real Unix children (M1-6, and remote T2's "a real-pty test") ─────────────────────────
    //
    // `.github/workflows/ci.yml`'s `core-linux` job used to say of this crate that "nothing here
    // spawns a child yet, because off Windows this crate has no default shell to spawn". These
    // five tests are what retires that sentence. They deliberately go through the crate's own
    // door — `PtyCommand` into `PtySession::spawn` — rather than through `portable_pty`
    // underneath it, because what is under test is *this* crate's account of a Unix pty: that
    // output reaches the ring, that an exit code survives the trip, that a reap happens, that a
    // resize reaches the child, what ends a child that does not want to end, and the one thing
    // the vendored backend does on the way out that has no Windows counterpart at all.

    /// How long these tests wait on a **silent** child before calling it dead.
    ///
    /// The same judgement as `CONPTY_SILENCE_BUDGET` above and for the same reason: a total would
    /// measure the machine rather than the pty, and a starved runner delivers the same bytes
    /// further apart.
    #[cfg(unix)]
    const UNIX_CHILD_SILENCE_BUDGET: Duration = Duration::from_secs(10);

    /// Drain `session` until `needle` has been seen, or until the child has produced nothing at
    /// all for [`UNIX_CHILD_SILENCE_BUDGET`].
    #[cfg(unix)]
    fn read_until(session: &TestShell, needle: &str) -> String {
        let mut seen = String::new();
        let mut last_byte = Instant::now();
        loop {
            let chunk = session.read_output();
            if chunk.is_empty() {
                assert!(
                    last_byte.elapsed() <= UNIX_CHILD_SILENCE_BUDGET,
                    "the child went silent without ever printing {needle:?}; it printed {seen:?}"
                );
                std::thread::sleep(Duration::from_millis(5));
                continue;
            }
            last_byte = Instant::now();
            seen.push_str(&String::from_utf8_lossy(&chunk));
            if seen.contains(needle) {
                return seen;
            }
        }
    }

    /// What the kernel's own process table says about `pid`: `Some` while it still has an entry
    /// for it (alive or a zombie — a child that exited and was never reaped), `None` once it has
    /// forgotten it.
    ///
    /// Asked with `kill(pid, 0)` rather than with `waitpid`, because `waitpid` is the call this
    /// crate has already made by then — asking it again would be asking our own bookkeeping
    /// whether our own bookkeeping is right. The null signal reads the kernel's table and knows
    /// nothing about us: `ESRCH` is the one answer a reaped child gives, and a zombie still
    /// answers `0`. It is not asked of `ps`, which would be a second child built outside
    /// `bt_platform::quiet_command` — the door `no_command_is_built_outside_the_quiet_door`
    /// guards over every shipped source file, this test module included.
    #[cfg(unix)]
    fn process_table_state(pid: u32) -> Option<String> {
        use nix::{errno::Errno, sys::signal::kill, unistd::Pid};
        let pid =
            Pid::from_raw(i32::try_from(pid).expect("a process id the kernel handed out fits"));
        match kill(pid, None) {
            Ok(()) => Some("present".to_owned()),
            Err(Errno::ESRCH) => None,
            // `EPERM` is a live process this user may not signal — still present.
            Err(other) => Some(format!("present (kill answered {other})")),
        }
    }

    /// Poll the process table until it has forgotten `pid`, and say what it still held if it
    /// never does.
    #[cfg(unix)]
    fn wait_until_the_process_table_forgets(pid: u32) {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            match process_table_state(pid) {
                None => return,
                Some(state) => assert!(
                    Instant::now() < deadline,
                    "pid {pid} is still in the process table as {state:?}; \
                     a child that exited and was never reaped stays there as a zombie"
                ),
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// **The whole round trip over a real Unix pty in one child**: it is started through this
    /// crate's own command builder, what it writes reaches the output ring, the exit code it
    /// chose arrives intact rather than flattened to success-or-failure, and the process is
    /// reaped rather than left as a zombie for the lifetime of the window.
    ///
    /// Exit code 3 and not 1: `ExitStatus::from(std::process::ExitStatus)` has an arm that turns
    /// anything it cannot read into `1`, so a test that expected 1 would pass through that arm
    /// without noticing.
    ///
    /// MUTATION: make `PtySession::try_wait` answer `Ok(None)` unconditionally and this fails on
    /// the wait rather than on the code, which is the point — the status has to come from the
    /// reap and not from the test's own optimism.
    #[cfg(unix)]
    #[test]
    fn a_unix_child_is_heard_exits_with_its_own_code_and_is_reaped() {
        let mut session = TestShell::spawn(
            PtyCommand::new("/bin/sh").arg("-c").arg("echo hi; exit 3"),
            size(80, 24),
        )
        .unwrap();
        let pid = session
            .child_id()
            .expect("a child that has just been spawned has a process id");

        read_until(&session, "hi");

        let deadline = Instant::now() + Duration::from_secs(10);
        let status = loop {
            if let Some(status) = session.try_wait().unwrap() {
                break status;
            }
            assert!(
                Instant::now() < deadline,
                "the child printed its line and then never exited"
            );
            std::thread::sleep(Duration::from_millis(5));
        };
        assert_eq!(status.exit_code(), 3, "status was {status}");
        assert_eq!(
            status.signal(),
            None,
            "a child that chose its own exit code was not signalled"
        );
        wait_until_the_process_table_forgets(pid);

        assert!(
            session.shutdown().unwrap().is_some(),
            "a shutdown after a reap reports how the child ended rather than nothing"
        );
    }

    /// **A resize reaches the child**, which is the one thing a terminal's resize is for.
    ///
    /// `PtySession::resize` is `TIOCSWINSZ` on the master fd on this platform
    /// (`portable_pty`'s `PtyFd::resize`), and the child's own `stty size` is the kernel's answer
    /// read back from the other end of the same pty — so the assertion is about the operating
    /// system's state and not about a value this crate remembered.
    ///
    /// The child prints its size, blocks on a line of input, then prints it again; the resize
    /// happens between those two, and the newline that releases it is written *after* the ioctl
    /// has returned. That ordering is what makes the second reading a statement about the resize
    /// rather than a race with it.
    ///
    /// MUTATION: make `PtySession::resize` return `Ok(())` without calling the backend and the
    /// second reading comes back as the first one.
    #[cfg(unix)]
    #[test]
    fn a_resize_reaches_a_unix_child_through_its_controlling_terminal() {
        let mut session = TestShell::spawn(
            PtyCommand::new("/bin/sh")
                .arg("-c")
                .arg("stty size; read reply; stty size"),
            size(80, 24),
        )
        .unwrap();

        // `stty size` prints rows first.
        read_until(&session, "24 80");
        session.resize(size(100, 40)).unwrap();
        session.write(b"\n").unwrap();
        read_until(&session, "40 100");

        session.shutdown().unwrap();
    }

    /// **What ends a pane's child off Windows, stated and pinned.**
    ///
    /// The crate's policy is not "closing the pty hangs the child up". Closing the master does
    /// send `SIGHUP` to the foreground process group, and a child is entitled to ignore it —
    /// every `nohup`-ed program, and anything that inherited a `SIG_IGN` across its `exec`, does.
    /// `shutdown` does not rely on it: it **ends the child and reaps it before the master is
    /// dropped**, in that order. `Drop` is that same `shutdown`, which is why a session that
    /// merely goes out of scope ends its child too.
    ///
    /// **What "ends" is, exactly, because the vendored backend does not spell it the way the name
    /// `kill` suggests.** `portable_pty`'s `ChildKiller for std::process::Child` on Unix sends
    /// `SIGHUP` first, waits up to five 50 ms turns for the child to take the hint, and only then
    /// sends the `SIGKILL` that cannot be declined (`vendor/conpty/portable-pty/src/lib.rs`). So
    /// a well-behaved child gets a quarter of a second to write its history file, and the child
    /// below — which has trapped `HUP` away and then `exec`ed, carrying that `SIG_IGN` with it —
    /// is the one that proves the second signal is really sent.
    ///
    /// `sleep` rather than a shell blocked on `read`, and that is not a detail: see
    /// `shutting_a_session_down_hands_the_child_a_newline_first`. A child reading its terminal is
    /// ended by that newline long before any signal, so it could not tell these two apart.
    ///
    /// **The known limit, written down rather than tested away**: the ending reaches the child and
    /// not the session it leads. `portable_pty` makes the child a session leader (`setsid`), and
    /// off Windows there is no job object to catch what it started in turn, so a grandchild
    /// outlives the pane until it notices its terminal has gone. On Windows the job object closes
    /// with the child handle and takes the whole tree. Closing that gap is the platform's own
    /// work (a process-group kill), and it belongs with the shipped profiles in M1-5 rather than
    /// here, where the claim would be untestable without leaving a stray process on the machine.
    ///
    /// MUTATION: drop the `child.kill()?` from `shutdown` and both halves fail — nothing but the
    /// ignored `SIGHUP` ever reaches this child, so the process table keeps the pid and the
    /// status never arrives.
    #[cfg(unix)]
    #[test]
    fn a_child_that_ignores_sighup_is_ended_anyway_by_the_session_it_belongs_to() {
        // `exec` on purpose: a disposition of `SIG_IGN` survives `execve`, so the process that
        // remains is deaf to `SIGHUP`, reads nothing, and starts nothing of its own — one pid,
        // ended by one signal or not at all. `30` rather than an hour so that a failure here
        // cannot leave anything on the machine for longer than the next test run.
        let deaf_to_hangup = || {
            PtyCommand::new("/bin/sh")
                .arg("-c")
                .arg("trap \"\" HUP; echo ready; exec sleep 30")
        };

        // Dropped, which is the way a closing pane ends one.
        let dropped = TestShell::spawn(deaf_to_hangup(), size(80, 24)).unwrap();
        let dropped_pid = dropped
            .child_id()
            .expect("a spawned child has a process id");
        read_until(&dropped, "ready");
        // The child printed `ready` from inside `exec sleep 30`, so it is alive and not a
        // zombie; the table is asked only to confirm the pid is the one still standing.
        assert!(
            process_table_state(dropped_pid).is_some(),
            "the child has to be in the process table before its ending is evidence"
        );
        drop(dropped);
        wait_until_the_process_table_forgets(dropped_pid);

        // And again through the door `Drop` goes through, so that *how* it ended is readable.
        let mut told = TestShell::spawn(deaf_to_hangup(), size(80, 24)).unwrap();
        let told_pid = told.child_id().expect("a spawned child has a process id");
        read_until(&told, "ready");
        let status = told
            .shutdown()
            .unwrap()
            .expect("shutdown reports how the child ended");
        assert!(
            status.signal().is_some(),
            "a child deaf to SIGHUP and reading nothing can only have been signalled; \
             status was {status}"
        );
        assert!(!status.success(), "status was {status}");
        wait_until_the_process_table_forgets(told_pid);
    }

    /// **Closing a pane types a newline at the child**, and that is the vendored backend's
    /// behaviour rather than this crate's choice — so it is written down here rather than
    /// discovered again by whoever next wonders why a shell in a closing pane ran one more line.
    ///
    /// `shutdown` closes the input ring first, which releases the writer thread, which drops the
    /// master writer — and `UnixMasterWriter::drop` writes `"\n"` followed by the terminal's own
    /// `VEOF` byte (`vendor/conpty/portable-pty/src/unix.rs`), because an end-of-file is only
    /// read at the start of a line. There is no such step on Windows.
    ///
    /// The consequence is visible and worth a reader's attention: a child blocked on `read` is
    /// **not** killed when its pane closes, it is answered, and it then exits of its own accord
    /// with whatever that made it do. This test's child says which of the two happened by
    /// exiting 5 rather than 6, and the status comes back with no signal in it at all.
    ///
    /// **It has to trap `HUP` to show it, and that is the finding rather than a workaround.**
    /// The line and the `SIGHUP` that `ChildKiller::kill` sends are microseconds apart, and
    /// measured on macOS 26.6 the signal wins: the same child without the `trap` comes back
    /// `Terminated by Hangup: 1`, having been hung up before it could act on the line it had
    /// already been given. So which of the two a closing pane's child sees is **not** settled by
    /// this crate — it is settled by whether that child happens to be deaf to a hangup. Both
    /// halves of that are pinned: this test is the deaf one, and the test above is the same fact
    /// read from the other side, which is why its child must not read at all.
    #[cfg(unix)]
    #[test]
    fn shutting_a_session_down_hands_the_child_a_newline_first() {
        let mut session = TestShell::spawn(
            PtyCommand::new("/bin/sh")
                .arg("-c")
                .arg("trap \"\" HUP; echo ready; if read ignored; then exit 5; else exit 6; fi"),
            size(80, 24),
        )
        .unwrap();
        let pid = session
            .child_id()
            .expect("a spawned child has a process id");
        read_until(&session, "ready");

        let status = session
            .shutdown()
            .unwrap()
            .expect("shutdown reports how the child ended");
        assert_eq!(
            status.exit_code(),
            5,
            "6 would mean the read saw end-of-file rather than a line, and a signal would mean \
             the child never got to act on the line at all; status was {status}"
        );
        assert_eq!(status.signal(), None, "status was {status}");
        wait_until_the_process_table_forgets(pid);
    }

    /// The other half of the same platform question, asked of resolution rather than of a
    /// process: **`spawn_default` really does start a shell here**, and it is one of the three
    /// this platform's rule names.
    ///
    /// No fake and no named program: this is the real `SystemShellEnvironment` reading the real
    /// `$SHELL` on the machine running the test, which is the one thing the resolution tests in
    /// `crate::shell` deliberately cannot do.
    #[cfg(unix)]
    #[test]
    fn spawn_default_starts_a_real_shell_on_this_machine() {
        let mut session = TestShell::spawn_default(size(80, 24)).unwrap();
        assert!(
            session.take_shell_fallback().is_none(),
            "the resolved shell started, so there is nothing to report"
        );
        let pid = session
            .child_id()
            .expect("a spawned child has a process id");

        // A shell, and this one: it answers a command typed at it the way an interactive shell on
        // a terminal does, without having been told it is interactive.
        session.write(b"echo folio-$((6*7))\n").unwrap();
        read_until(&session, "folio-42");

        session.shutdown().unwrap();
        wait_until_the_process_table_forgets(pid);
    }

    /// A maximum seen once proves nothing; a maximum that comes back is the transport's unit.
    #[test]
    fn a_capped_read_is_a_repeated_credible_maximum_or_a_filled_buffer() {
        let mut capped = CappedReads::new(Transport::PtyMaster, 16 * 1024);
        // The macOS shape: a 16 KiB buffer the kernel never fills, capping at 1024.
        assert!(!capped.observe(118), "one sighting is a coincidence");
        assert!(!capped.observe(27));
        assert!(
            !capped.observe(1024),
            "the first 1024 has nothing to corroborate it"
        );
        assert!(capped.observe(1024), "the second says 1024 is the unit");
        assert!(capped.observe(1024));
        assert!(
            !capped.observe(508),
            "short of the unit is the kernel saying that is all"
        );
        assert!(capped.observe(1024));

        // Our own buffer needs no corroboration: a read that filled it had no room for more.
        let mut filled = CappedReads::new(Transport::PtyMaster, 64);
        assert!(filled.observe(64));
        let mut pipe = CappedReads::new(Transport::Pipe, 64);
        assert!(
            pipe.observe(64),
            "a filled buffer is capped on every transport"
        );
    }

    /// **A keystroke is not a transport.** Nothing below the POSIX line-discipline floor can be a
    /// transfer unit, however often it repeats.
    #[test]
    fn a_repeated_length_below_the_credible_floor_is_never_a_cap() {
        let mut capped = CappedReads::new(Transport::PtyMaster, 16 * 1024);
        for _ in 0..8 {
            assert!(
                !capped.observe(1),
                "a one-byte echo repeating is two keystrokes, not a one-byte transport"
            );
        }
        assert!(!capped.observe(255), "255 is below the floor");
        assert!(!capped.observe(255));
        assert!(
            !capped.observe(SMALLEST_CREDIBLE_TRANSFER_UNIT),
            "the floor itself still needs corroborating"
        );
        assert!(
            capped.observe(SMALLEST_CREDIBLE_TRANSFER_UNIT),
            "and corroborated at the floor, it is credible"
        );
    }

    /// **A pipe has no per-read limit, so nothing is inferred from one.** Ordinary ConPTY reads
    /// of a repeated size are published at once, exactly as before this rule existed.
    #[test]
    fn a_pipe_transport_concludes_nothing_from_a_repeated_length() {
        let mut pipe = CappedReads::new(Transport::Pipe, 16 * 1024);
        for _ in 0..8 {
            assert!(
                !pipe.observe(8 * 1024),
                "a pipe returns what was in it; twice the same is a coincidence"
            );
        }
        // The same lengths on a pty master are a learned unit. The difference is the transport.
        let mut pty = CappedReads::new(Transport::PtyMaster, 16 * 1024);
        assert!(!pty.observe(8 * 1024));
        assert!(pty.observe(8 * 1024));
    }

    /// A larger read later says the earlier maximum was not the unit. Nothing is owed for it.
    #[test]
    fn a_larger_read_raises_the_unit_and_the_new_one_starts_uncorroborated() {
        let mut capped = CappedReads::new(Transport::PtyMaster, 16 * 1024);
        assert!(!capped.observe(512));
        assert!(
            capped.observe(512),
            "512 looked like the unit, and was flagged"
        );
        assert!(
            !capped.observe(1024),
            "a larger read raises the maximum and starts its own count"
        );
        assert!(
            !capped.observe(512),
            "the old maximum is no longer the maximum"
        );
        assert!(
            capped.observe(1024),
            "the new unit is corroborated in its turn"
        );
    }

    /// **Evidence of a quiet moment is never overwritten.** A slice is capped only when every
    /// whole read in it was, and a slice that stopped inside a read is not capped at all.
    #[test]
    fn a_slice_is_capped_only_when_every_read_in_it_was() {
        let ring = OutputRing::new(NonZeroUsize::new(64).unwrap());
        ring.push_read(vec![b'a'; 10], true).unwrap();
        let whole = ring.try_pop_slice(NonZeroUsize::new(32).unwrap());
        assert_eq!(whole.bytes.len(), 10);
        assert!(whole.ends_capped);

        ring.push_read(vec![b'b'; 10], true).unwrap();
        let head = ring.try_pop_slice(NonZeroUsize::new(4).unwrap());
        assert_eq!(head.bytes.len(), 4);
        assert!(
            !head.ends_capped,
            "the read is not over, so its flag is not spent"
        );
        let tail = ring.try_pop_slice(NonZeroUsize::new(32).unwrap());
        assert_eq!(tail.bytes.len(), 6);
        assert!(
            tail.ends_capped,
            "the tail of a capped read is still capped"
        );

        // A capped read after an uncapped one does not erase it. This is the keystroke.
        ring.push_read(vec![b'c'; 1], false).unwrap();
        ring.push_read(vec![b'd'; 4], true).unwrap();
        let echo_then_burst = ring.try_pop_slice(NonZeroUsize::new(32).unwrap());
        assert_eq!(echo_then_burst.bytes.len(), 5);
        assert!(
            !echo_then_burst.ends_capped,
            "a one-byte echo popped with a capped read is still an echo"
        );

        // And the other order, which the first spelling of this got right by accident.
        ring.push_read(vec![b'e'; 4], true).unwrap();
        ring.push_read(vec![b'f'; 4], false).unwrap();
        let burst_then_echo = ring.try_pop_slice(NonZeroUsize::new(32).unwrap());
        assert_eq!(burst_then_echo.bytes.len(), 8);
        assert!(!burst_then_echo.ends_capped);

        // Two capped reads together are still capped.
        ring.push_read(vec![b'g'; 4], true).unwrap();
        ring.push_read(vec![b'h'; 4], true).unwrap();
        let both_capped = ring.try_pop_slice(NonZeroUsize::new(32).unwrap());
        assert_eq!(both_capped.bytes.len(), 8);
        assert!(both_capped.ends_capped);

        // An empty ring hands out nothing and claims nothing.
        assert_eq!(
            ring.try_pop_slice(NonZeroUsize::new(32).unwrap()),
            OutputSlice::default()
        );
    }
}
