//! **A real shell for a test, started so that it cannot reach the account it runs
//! under** (T-TEST-SHELL-HYGIENE, 2026-10-04).
//!
//! The account's PSReadLine history held five copies of
//! `Write-Output ('BT_APP_' + 'INPUT_OK')`: `bt-app`'s
//! `real_powershell_input_reaches_a_viewport_owned_frame` started the default
//! shell the way a pane starts it, so the user's own `$PROFILE` ran and the
//! line it typed was appended to the user's own history file, once per full
//! test run. Other tests had each written their own `-NoProfile` and their own
//! `Set-PSReadLineOption -HistorySaveStyle SaveNothing`, which is a rule kept
//! by everybody remembering it. This module is the rule kept by construction:
//! every real shell a test starts goes through here, and
//! `crates/bt-source/tests/test_shells.rs` is red for one that does not.
//!
//! # The rule, per shell family
//!
//! Every family runs with this test's own [`Hygiene`] directory standing in
//! for every place a shell keeps per-user state that is found through the
//! environment: `HOME`, the four `XDG_*_HOME`s and, on Windows, `APPDATA` and
//! `LOCALAPPDATA`. A test that sets one of these itself must point it inside
//! that directory; anything else is refused before a process starts.
//!
//! * **PowerShell** (`powershell.exe`, `pwsh`). `-NoProfile`, always — the
//!   user's `$PROFILE` is found through the Documents known folder, which no
//!   environment variable moves, so the flag is the only way it is not run.
//!   An *interactive* PowerShell (one that will draw a prompt: `-NoExit`, or no
//!   script at all) is a line editor that appends every accepted line to a
//!   history file the user owns, and that file is also found through a known
//!   folder. So before anything the test wrote can be read as a line, the
//!   startup script ([`powershell_hygiene`]) sets `HistorySaveStyle
//!   SaveNothing` *and* points `HistorySavePath` into the hygiene directory —
//!   the second so that the line editor does not even load the user's history
//!   — reads both back, and writes what it read to a proof file; if either
//!   step fails it writes why and exits. [`TestShell::write`] does not type
//!   until the proof is there and says exactly that, and fails the test with
//!   the shell's own reason otherwise. The script runs before the first prompt
//!   because `-Command` runs before the first prompt; the gate is what turns a
//!   shell that could not establish it into a test that says so, rather than a
//!   test that waits for a prompt it was never going to get. The module
//!   analysis cache is the tests' own, one per edition and warmed once before
//!   the first child ([`warmed_module_analysis_cache`]), and `pwsh`'s
//!   telemetry and update check are off. A one-shot PowerShell
//!   (`-Command`, `-EncodedCommand` or `-File` without `-NoExit`) never runs a
//!   line editor, so it has no history to refuse.
//! * **cmd** — `/D`, so the `AutoRun` commands in the user's registry are not
//!   run. `cmd` keeps its history in memory only.
//! * **POSIX shells** (`sh`, `bash`, `dash`, `ksh`, `mksh`, `zsh`, `fish`) —
//!   every startup file a user owns is found through `HOME`, `ZDOTDIR`,
//!   `XDG_CONFIG_HOME` or `ENV`/`BASH_ENV`, and every history file through
//!   `HISTFILE`, `HOME` or `XDG_DATA_HOME`; all of them are the hygiene
//!   directory's (`ENV` and `BASH_ENV` empty), so the user's files are neither
//!   read nor written. On top of that `bash` is given `--norc --noprofile`,
//!   `zsh` `-f` and `fish` `--no-config` — unless the test's subject *is* the
//!   startup files ([`Hygiene::reading_startup_files`]), in which case the ones
//!   it reads are the ones it wrote into its own temporary `HOME`.
//! * **`wsl`** is refused: it starts a shell inside a distribution, under the
//!   distribution's own home directory, which nothing on this side can move.
//! * **Anything else** (`node`, `git`, a test's own program) gets the
//!   environment alone.
//!
//! Every family also starts **without the variables Folio announces to a pane**
//! ([`PANE_ANNOUNCEMENTS`]), unless the test sets one itself: a test run from a
//! shell inside a Folio pane inherits `TERM_PROGRAM=Folio`, `FORCE_HYPERLINK`
//! and the rest, and a CI runner does not, so a gate that passes only because
//! its child inherited them passes for a reason CI does not have. A child on a
//! pseudoconsole still gets what `bt-pty` itself declares to every child
//! (`TERM_PROGRAM`, `TERM_PROGRAM_VERSION`, `COLORTERM`, `TERM`) — the
//! product's declaration, the same on every machine.
//!
//! Process starts that are not on a pseudoconsole — a one-shot script, a shell
//! fed on a pipe — take the same rule through [`Hygiene::command`].
//!
//! Tests only: this crate's own, and those of a crate that turns on the
//! `test-shell` feature on its dev-dependency on this one. A build of the
//! shipped program never has it.

use std::{
    ffi::{OsStr, OsString},
    num::NonZeroU16,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

use portable_pty::ExitStatus;

use crate::{
    BirthFallback, OutputWake, PtyCommand, PtyError, PtyRecording, PtySession, PtySize, RingStats,
    ShellEnvironment, ShellFallback, SystemShellEnvironment, upsert_environment,
};

/// Where a test's PowerShell startup script wants the history refusal, when not
/// first.
///
/// A PowerShell block comment, so a script that carries it is valid whether or
/// not it is replaced. The refusal goes where this stands, exactly once, or
/// first when the script does not carry it — which is right for every startup
/// script except one that must load a particular PSReadLine before anything
/// asks for one (`Import-Module` first, the refusal after it).
pub const HYGIENE: &str = "<#folio-test-shell-hygiene#>";

/// The exit code a PowerShell leaves with when its history refusal could not be
/// established.
pub const REFUSED_EXIT_CODE: u32 = 75;

/// How long [`TestShell::write`] waits for a PowerShell to say its history is
/// off. Not a measure of anything: the startup script either finishes, fails
/// (and the shell exits), or the shell exits — every one of those ends the
/// wait. This is the backstop for a shell that does none of them, set where the
/// tests' own ceilings are (`bt-app`'s `real_powershell_input_reaches_a_viewport_owned_frame`).
const ESTABLISH_CEILING: Duration = Duration::from_secs(180);
const ESTABLISH_POLL: Duration = Duration::from_millis(10);

/// **The variables Folio announces to a pane by name** — the ones a process
/// started from inside a Folio pane inherits and a CI runner does not.
///
/// `bt-pty`'s own declarations to every child (`PtyCommand`'s environment
/// layers: [`crate::TERM_PROGRAM`]'s variable, its version, `COLORTERM`,
/// `TERM`) and `bt-app`'s per-pane ones: the hyperlink capability, the
/// attention wire's three, the command number every spawn takes off (and a shell's
/// integration sets per command), and the shell-integration marker and zsh bridge.
/// `bt-app` pins its names to this list
/// (`shell_integration::tests::every_pane_announcement_is_one_the_test_shell_strips`).
/// A `WSLENV` entry that forwards one of these is an announcement too, and is
/// dropped from the list it stands in. Values Folio derives from the user's own
/// (`PROMPT`, `WSLENV`'s other entries, the locale, `ZDOTDIR`) are the user's,
/// and are left as they are.
pub const PANE_ANNOUNCEMENTS: [&str; 11] = [
    "TERM_PROGRAM",
    "TERM_PROGRAM_VERSION",
    "COLORTERM",
    "TERM",
    "FORCE_HYPERLINK",
    "FOLIO_PANE",
    "FOLIO_ATTENTION",
    "FOLIO_ATTENTION_PIPE",
    "FOLIO_COMMAND",
    "BT_SHELL_INTEGRATION",
    "BT_USER_ZDOTDIR",
];

/// The variable a PowerShell finds its modules through.
const MODULE_PATH: &str = "PSModulePath";

/// **The module path a PowerShell test child starts with: the one a pane gets** — the current
/// user's fresh logon block's (`bt_platform::environment::fresh_logon_environment`, the block a
/// pane is composed from on Windows), from which each edition then computes its own (Windows
/// PowerShell adds the account's Documents path; PowerShell 7 puts its own directories first).
///
/// Not the session's: PowerShell 7 rewrites `PSModulePath` for every process it starts, so a
/// test run from a PowerShell 7 session — every CI step here is one — hands a Windows PowerShell
/// child 7's directories, and the child loads 7's `Microsoft.PowerShell.Security` (and
/// `Get-ExecutionPolicy` is not found) and 7's PSReadLine, which no Windows PowerShell pane loads.
/// Measured 2026-10-05 (T-INTEGRATION-INJECT-4 round 6).
///
/// `None` where the platform has no fresh logon block: a pane inherits there, and so does the
/// child. `Some(None)` where the block names no module path. Asked once per test process.
fn fresh_module_path() -> Option<Option<OsString>> {
    static FRESH: std::sync::OnceLock<Option<Option<OsString>>> = std::sync::OnceLock::new();
    FRESH
        .get_or_init(|| {
            let worker = bt_platform::spawn_at_priority(
                "bt-test-shell-logon",
                bt_platform::ThreadPriority::BelowNormal,
                bt_platform::environment::fresh_logon_environment,
            )
            .unwrap_or_else(|error| panic!("the test shell's logon worker cannot start: {error}"));
            let block = worker
                .join()
                .expect("the test shell's logon worker panicked")
                .unwrap_or_else(|error| {
                    panic!("the current user's fresh logon block cannot be read: {error}")
                });
            block.map(|block| {
                block
                    .into_iter()
                    .find(|(key, _)| crate::environment_key_eq(key, OsStr::new(MODULE_PATH)))
                    .map(|(_, value)| value)
            })
        })
        .clone()
}

/// **A test process names its ConPTY sidecar folder as the program does** (G-SWEEP-048): the
/// folder of its own resolved image (`bt_platform::running_image`), where the build puts the
/// packaged pair beside every test executable. Asked before each first use of the loader; only the
/// first naming is kept.
pub(crate) fn name_the_sidecars() {
    crate::use_sidecars_in(bt_platform::own_files_folder());
}

/// The variable a PowerShell keeps its module analysis cache under — a file path.
const MODULE_ANALYSIS_CACHE: &str = "PSModuleAnalysisCachePath";

/// **The module analysis cache a PowerShell test child starts with: one per edition, shared by
/// every test child, and proven warm** (T-INTEGRATION-INJECT-4 round 7; WARMUP 2026-10-05).
///
/// A PowerShell's first command lookup analyses every module on its path that its analysis cache
/// does not already describe. A real account's cache (`%LOCALAPPDATA%\Microsoft\Windows\
/// PowerShell\ModuleAnalysisCache`) is warm after its first session; a cache made empty for
/// every test child is a machine nobody has ever used. Measured on the CI runner (run
/// 37259729917): its machine module path lists 103 Az modules (`C:\Modules\az_15.6.1`) ahead of
/// Windows PowerShell's own, and a 5.1 child with an empty cache took 23 s (the fresh logon's
/// module path) to 46 s (the variable absent) to reach its first command — `Set-PSReadLineOption`
/// in the history refusal — past every test's wait; with a warm cache the same child reached its
/// prompt in 0.4 s. So the cache is the tests' own (under the temporary directory, never the
/// account's), one per edition because the editions write different files, and it is warmed
/// once per test process, before the first child of that edition, by lookups of a command that
/// does not exist — which analyse every module on the path, as the slow first lookup would have
/// — until a fresh process's lookup analyses nothing ([`complete_analysis_cache`]). Children
/// started meanwhile wait for the warm-up rather than race it.
fn warmed_module_analysis_cache(program: &OsStr) -> PathBuf {
    static WARMED: std::sync::Mutex<Vec<PathBuf>> = std::sync::Mutex::new(Vec::new());
    let edition = program_name(program).unwrap_or_else(|| "powershell".to_owned());
    let root = std::env::temp_dir()
        .join("folio-test-shell-module-analysis")
        .join(&edition);
    let cache = root.join("ModuleAnalysisCache");
    let mut warmed = WARMED
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    // **A warm-up never fails a test** (review of round 7, item 2). When it cannot finish — the
    // program cannot start (a fallback test's missing `pwsh.exe`), the folder or the copy is
    // refused, the lookups do not come to one that analyses nothing — the edition stays cold,
    // the next child of that edition tries again, and this child runs on whatever cache there
    // is: slower at worst, and its give-up message names the warm-up's outcome
    // ([`TestShell::account`]).
    let outcome = if warmed.contains(&cache) {
        return cache;
    } else {
        warm_module_analysis_cache(program, &root, &cache)
    };
    let done = outcome.is_ok();
    WARM_UP
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .push(match outcome {
            Ok(said) | Err(said) => said,
        });
    if done {
        warmed.push(cache.clone());
    }
    cache
}

/// The warm-up that makes `cache` what a pane's is: **the account's own analysis cache, copied,
/// then completed for the module path a test child gets** ([`fresh_module_path`]). `Ok` with what
/// it did and what proved it when it finished; `Err` with why when it did not.
///
/// A pane's PowerShell uses the account's cache, which its sessions keep warm; the copy gives a
/// test child that same start without a test ever writing the account's file. The edition is
/// asked where that file is ([`account_analysis_cache`]) — PowerShell 7 names it with a hash
/// only it knows. The copy is written under a scratch name of its own (`bt_testpath`) and renamed into
/// place, so two test processes warming at once each put a whole file there and neither reads
/// half of the other's. An account with no cache yet (a CI runner whose job has not started a
/// Windows PowerShell before) leaves the whole analysis to [`complete_analysis_cache`].
fn warm_module_analysis_cache(
    program: &OsStr,
    root: &Path,
    cache: &Path,
) -> Result<String, String> {
    let shown = Path::new(program).display();
    std::fs::create_dir_all(root).map_err(|error| {
        format!(
            "{shown} not warmed: the folder {} cannot be made: {error}",
            root.display()
        )
    })?;
    let started = Instant::now();
    let copied = match account_analysis_cache(program) {
        Some(account) if account.is_file() => {
            let staging = root.join(bt_testpath::unique_name("ModuleAnalysisCache.copy"));
            match std::fs::copy(&account, &staging).and_then(|_| std::fs::rename(&staging, cache)) {
                Ok(()) => format!("copied the account's {}", account.display()),
                Err(error) => {
                    let _ = std::fs::remove_file(&staging);
                    format!(
                        "the account's {} was not copied ({error}); completing what is there",
                        account.display()
                    )
                }
            }
        }
        Some(account) => format!("the account has no cache at {} yet", account.display()),
        None => "the edition did not say where the account's cache is".to_owned(),
    };
    match complete_analysis_cache(program, root, cache) {
        Ok(lookups) => Ok(format!(
            "{shown} warmed {} in {:?} ({copied}; {lookups})",
            cache.display(),
            started.elapsed()
        )),
        Err(why) => Err(format!("{shown} not warmed: {why} ({copied})")),
    }
}

/// How many lookups [`complete_analysis_cache`] makes before it says the cache cannot be
/// completed: the first analyses what the cache lacks and stays until its save is on disk, the
/// second finds nothing left; one more covers what a save dropped (see there) or another test
/// process wrote over meanwhile.
const ANALYSIS_LOOKUPS: usize = 3;

/// How long one lookup's process stays for PowerShell's own save of what it analysed.
/// PowerShell writes 10 s after the first change and then once nothing has changed for 3 s
/// (13–14 s, measured on both editions, 2026-10-05); a save that has not ended a minute after the
/// lookup is not coming.
const ANALYSIS_SAVE_WAIT: Duration = Duration::from_secs(60);

/// What one lookup of a command that does not exist did to the analysis cache it started from.
#[derive(Debug, PartialEq, Eq)]
enum AnalysisLookup {
    /// The cache described every module on the path: nothing was analysed, nothing was or will
    /// be saved. The lookup's own time, in milliseconds.
    AnalysedNothing(u64),
    /// Modules were analysed, and PowerShell's save of them has ended.
    Saved(u64),
    /// Modules were analysed, and the save had not ended within [`ANALYSIS_SAVE_WAIT`].
    SaveNotEnded(u64),
}

/// What a lookup's process reports about itself ([`analysis_lookup`]'s script): its lookup's
/// time; how many changes were waiting to be saved when the lookup returned; whether the cache
/// file was written while the lookup ran; and whether the count then came back to 0 within
/// [`ANALYSIS_SAVE_WAIT`] (true when it already was).
#[derive(Debug, Clone, Copy)]
struct LookupFacts {
    milliseconds: u64,
    queued: u64,
    written_during: bool,
    save_ended: bool,
}

/// **A lookup analysed nothing only when nothing was waiting to be saved and nothing was saved
/// while it ran.** The count alone is not enough: a save sets it back to 0 when it ends, and a
/// module analysed while that save was being written is dropped with it — on disk neither then
/// nor later (measured here: a module analysed while a 35.7 MB save was at 2.4 MB left the count
/// at 0 after the save and no save came in the next 25 s; a fresh process analysed it again). A
/// lookup long enough to be saved half-way (every from-nothing lookup on the CI runner was: a
/// 293,527-byte save at 13–18 s, scratch runs 37336349718 and 37339927076) is therefore never
/// the proof, whatever the count says after it; the next lookup is.
fn judged_lookup(facts: LookupFacts) -> AnalysisLookup {
    if facts.queued == 0 && !facts.written_during {
        AnalysisLookup::AnalysedNothing(facts.milliseconds)
    } else if facts.save_ended {
        AnalysisLookup::Saved(facts.milliseconds)
    } else {
        AnalysisLookup::SaveNotEnded(facts.milliseconds)
    }
}

/// **Lookups of a command that does not exist, each in a fresh process on `cache`, until one
/// analyses nothing** ([`judged_lookup`]) — the proof that a child starting on `cache` has
/// nothing left to analyse. `Ok` names every lookup and what it did; `Err` says why there was no
/// such lookup.
///
/// **Why a fresh lookup is the proof, and the file is not** (WARMUP, CI run 37318864463: from an
/// account with no cache, the warm-up said "warmed" after 47 s and three Windows PowerShell
/// children then sat silent for 30 s at their first lookup). PowerShell saves the cache from a
/// background task, 10 s after the first change and then once nothing has changed for 3 s; the
/// warm-up of rounds 7–8 stopped at the first sign of a save after its lookup, or after 30 s
/// without one, and called whatever file there was warm. Two ways that file is short of what
/// the lookup analysed, both measured here and both open to that warm-up:
///
/// * **The process ends during the save.** It does not wait for the background task, and the
///   file's write time passes the lookup's end at the save's first byte, not its last: a 17.67 MB
///   cache was left at 4.46 MB in one run of three, and a fresh process on it analysed every
///   module again (528 changes). On the CI runner one save of the 1.65 MB cache took 1.44 s from
///   its first visible byte to its last (scratch run 37332806509).
/// * **The save drops what was analysed while it was written** ([`judged_lookup`]). When that is
///   the end of the analysis, no later save comes; the warm-up waited out its 30 s and took the
///   half-way file.
///
/// Neither was caught on the CI runner itself: ten runs of the old command from nothing (three at
/// once, six under eight spinning threads) each left a whole file. What the runner does show is
/// what makes both possible — a save in the middle of every from-nothing lookup and a save that
/// spans more than a second. So the proof is PowerShell's own state, read by reflection like
/// [`account_analysis_cache`]'s location: the count of changes waiting to be saved
/// (`_saveCacheToDiskQueued`), which a save sets back to 0 only after its last byte (measured on
/// both editions), and the file's write time around the lookup. A lookup that analysed something
/// stays until its save has ended, and the next lookup, in a fresh process, checks. An edition
/// that does not show the count cannot prove a warm cache, and the warm-up says so instead of
/// claiming one.
fn complete_analysis_cache(program: &OsStr, root: &Path, cache: &Path) -> Result<String, String> {
    const CEILING: Duration = Duration::from_secs(300);
    let started = Instant::now();
    let mut lookups = Vec::new();
    for _ in 0..ANALYSIS_LOOKUPS {
        let budget = CEILING
            .checked_sub(started.elapsed())
            .ok_or_else(|| format!("the lookups did not end within {CEILING:?}"))?;
        let number = lookups.len() + 1;
        match judged_lookup(analysis_lookup(program, root, cache, budget)?) {
            AnalysisLookup::AnalysedNothing(milliseconds) => {
                lookups.push(format!(
                    "lookup {number} analysed nothing and took {milliseconds} ms"
                ));
                return Ok(lookups.join(", "));
            }
            AnalysisLookup::Saved(milliseconds) => lookups.push(format!(
                "lookup {number} analysed for {milliseconds} ms and its save ended"
            )),
            AnalysisLookup::SaveNotEnded(milliseconds) => lookups.push(format!(
                "lookup {number} analysed for {milliseconds} ms and its save had not ended \
                 {ANALYSIS_SAVE_WAIT:?} later"
            )),
        }
    }
    Err(format!(
        "every one of {ANALYSIS_LOOKUPS} lookups analysed modules the cache did not describe ({})",
        lookups.join(", ")
    ))
}

/// One lookup for [`complete_analysis_cache`], in a one-shot `program` on `cache` with the
/// module path a test child gets, the pane announcements removed and the per-user data folders
/// pointed into `root`, so it writes nothing but the cache. Ended at `budget`. The file's write
/// time is read through .NET, not `Get-Item`, so that reading it looks up no command.
fn analysis_lookup(
    program: &OsStr,
    root: &Path,
    cache: &Path,
    budget: Duration,
) -> Result<LookupFacts, String> {
    let save_wait = ANALYSIS_SAVE_WAIT.as_secs();
    let mut command = bt_platform::quiet_command(program);
    command
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            &format!(
                "$p = $env:{MODULE_ANALYSIS_CACHE}; $before = [IO.File]::GetLastWriteTimeUtc($p); \
                 $w = [Diagnostics.Stopwatch]::StartNew(); Get-Command -Name \
                 '__folio_test_shell_warm__' -ErrorAction SilentlyContinue | Out-Null; $ms = \
                 $w.ElapsedMilliseconds; $written = [int]([IO.File]::GetLastWriteTimeUtc($p) -ne \
                 $before); $d = $null; $t = [psobject].Assembly.GetType(\
                 'System.Management.Automation.AnalysisCache'); foreach ($n in 's_cacheData', \
                 'cacheData') {{ $f = $t.GetField($n, [Reflection.BindingFlags]'NonPublic,Static'); \
                 if ($f) {{ $d = $f.GetValue($null); break }} }}; $q = $null; if ($d) {{ $q = \
                 $d.GetType().GetField('_saveCacheToDiskQueued', \
                 [Reflection.BindingFlags]'NonPublic,Instance') }}; if (-not $q) {{ \
                 [Console]::Out.Write('unknown ' + $ms); exit }}; $queued = $q.GetValue($d); \
                 $until = [DateTime]::UtcNow.AddSeconds({save_wait}); while ($q.GetValue($d) -ne 0 \
                 -and [DateTime]::UtcNow -lt $until) {{ Start-Sleep -Milliseconds 50 }}; \
                 [Console]::Out.Write('facts ' + $ms + ' ' + $queued + ' ' + $written + ' ' + \
                 [int]($q.GetValue($d) -eq 0))"
            ),
        ])
        .env(MODULE_ANALYSIS_CACHE, cache)
        .env("APPDATA", root.join("appdata"))
        .env("LOCALAPPDATA", root.join("appdata"))
        .env("POWERSHELL_TELEMETRY_OPTOUT", "1")
        .env("POWERSHELL_UPDATECHECK", "Off")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null());
    for name in PANE_ANNOUNCEMENTS {
        command.env_remove(name);
    }
    match fresh_module_path() {
        Some(Some(value)) => {
            command.env(MODULE_PATH, value);
        }
        Some(None) => {
            command.env_remove(MODULE_PATH);
        }
        None => {}
    }
    std::fs::create_dir_all(root.join("appdata"))
        .map_err(|error| format!("the folder {} cannot be made: {error}", root.display()))?;
    let started = Instant::now();
    let mut child = command
        .spawn()
        .map_err(|error| format!("it could not be started ({error})"))?;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if started.elapsed() > budget => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("a lookup did not end within {budget:?}"));
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(50)),
            Err(error) => return Err(format!("a lookup could not be waited for ({error})")),
        }
    }
    // A few words: the pipe holds them whole, so reading after the exit cannot block the child.
    let mut said = String::new();
    if let Some(mut stdout) = child.stdout.take() {
        use std::io::Read;
        let _ = stdout.read_to_string(&mut said);
    }
    let words = said.split_whitespace().collect::<Vec<_>>();
    let number = |index: usize| words.get(index).and_then(|word| word.parse::<u64>().ok());
    match (
        words.first().copied(),
        number(1),
        number(2),
        number(3),
        number(4),
    ) {
        (Some("facts"), Some(milliseconds), Some(queued), Some(written), Some(ended)) => {
            Ok(LookupFacts {
                milliseconds,
                queued,
                written_during: written == 1,
                save_ended: ended == 1,
            })
        }
        (Some("unknown"), Some(milliseconds), ..) => Err(format!(
            "the edition does not show whether its lookup ({milliseconds} ms) analysed anything, \
             so a warm cache cannot be proven"
        )),
        _ => Err(format!("a lookup said {said:?}")),
    }
}

/// **Where `program` keeps the account's own module analysis cache**, asked of the edition in a
/// process that names no cache of its own: Windows PowerShell's `cacheStoreLocation`, PowerShell
/// 7's `s_cacheStoreLocation` (by reflection; both internal). Read only — the file is copied,
/// never written. `None` when the edition does not say.
fn account_analysis_cache(program: &OsStr) -> Option<PathBuf> {
    let output = bt_platform::quiet_command(program)
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            "$t = [psobject].Assembly.GetType('System.Management.Automation.AnalysisCacheData'); \
             foreach ($n in 's_cacheStoreLocation', 'cacheStoreLocation') { $f = \
             $t.GetField($n, [Reflection.BindingFlags]'NonPublic,Static'); if ($f) { \
             [Console]::Out.Write([string]$f.GetValue($null)); break } }",
        ])
        .env_remove(MODULE_ANALYSIS_CACHE)
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
        .ok()?;
    let said = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    (!said.is_empty()).then(|| PathBuf::from(said))
}

/// What each warm-up took, for [`TestShell::account`].
static WARM_UP: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

/// `block` with its module path replaced by the fresh logon's, for a PowerShell child.
fn with_fresh_module_path(mut block: Vec<(OsString, OsString)>) -> Vec<(OsString, OsString)> {
    if let Some(fresh) = fresh_module_path() {
        block.retain(|(key, _)| !crate::environment_key_eq(key, OsStr::new(MODULE_PATH)));
        if let Some(value) = fresh {
            block.push((MODULE_PATH.into(), value));
        }
    }
    block
}

fn is_pane_announcement(key: &OsStr) -> bool {
    PANE_ANNOUNCEMENTS
        .iter()
        .any(|name| crate::environment_key_eq(key, OsStr::new(name)))
}

/// `WSLENV` with every entry that forwards a pane announcement removed; `None`
/// when nothing is left.
fn wslenv_without_announcements(value: &OsStr) -> Option<OsString> {
    let value = value.to_string_lossy();
    let kept = value
        .split(':')
        .filter(|entry| {
            let name = entry.split('/').next().unwrap_or_default();
            !name.is_empty() && !is_pane_announcement(OsStr::new(name))
        })
        .collect::<Vec<_>>();
    (!kept.is_empty()).then(|| kept.join(":").into())
}

/// `environment` as a CI runner would hand it on: without the pane
/// announcements, and with `WSLENV` no longer forwarding them.
pub fn without_pane_announcements(
    environment: impl IntoIterator<Item = (OsString, OsString)>,
) -> Vec<(OsString, OsString)> {
    environment
        .into_iter()
        .filter(|(key, _)| !is_pane_announcement(key))
        .filter_map(|(key, value)| {
            if crate::environment_key_eq(&key, OsStr::new("WSLENV")) {
                wslenv_without_announcements(&value).map(|value| (key, value))
            } else {
                Some((key, value))
            }
        })
        .collect()
}

/// The family a program belongs to, by its file name.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Family {
    PowerShell,
    Cmd,
    Posix(Posix),
    /// A program that is not a shell: it gets the environment alone.
    Program,
}

/// Which POSIX shell, for the one flag each has that skips its startup files.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Posix {
    Bash,
    Zsh,
    Fish,
    /// `sh`, `dash`, `ksh`, `mksh`: no such flag, and nothing to find but `ENV`.
    Bourne,
}

impl Family {
    /// The family of `program`, read off its name ([`program_name`]); `wsl` is
    /// refused here, with the reason.
    #[must_use]
    pub fn of(program: &OsStr) -> Self {
        let stem = program_name(program);
        match stem.as_deref() {
            Some("powershell" | "pwsh") => Self::PowerShell,
            Some("cmd") => Self::Cmd,
            Some("bash") => Self::Posix(Posix::Bash),
            Some("zsh") => Self::Posix(Posix::Zsh),
            Some("fish") => Self::Posix(Posix::Fish),
            Some("sh" | "dash" | "ksh" | "mksh") => Self::Posix(Posix::Bourne),
            Some("wsl") => panic!(
                "a test cannot start {}: WSL runs a shell inside a distribution, under that \
                 distribution's own home directory, and nothing on this side can give it a \
                 temporary one — so its startup files and its history would be the user's",
                Path::new(program).display()
            ),
            _ => Self::Program,
        }
    }

    /// The flags that skip the user's startup files, for a family that has
    /// them. Empty for one whose isolation is the environment alone.
    fn startup_flags(self) -> &'static [&'static str] {
        match self {
            Self::PowerShell => &["-NoProfile"],
            Self::Cmd => &["/D"],
            Self::Posix(Posix::Bash) => &["--norc", "--noprofile"],
            Self::Posix(Posix::Zsh) => &["-f"],
            Self::Posix(Posix::Fish) => &["--no-config"],
            Self::Posix(Posix::Bourne) | Self::Program => &[],
        }
    }
}

/// **The name a program is known by**, the same on every platform: the last
/// component of its spelling with either separator — `/` or `\` — taken as
/// one, without its extension, lower-cased.
///
/// Not `Path::file_stem`: off Windows a backslash is an ordinary file-name
/// character, so `C:\Windows\System32\wsl.exe` would be one name there and
/// `wsl` here, and the helper's contract — what it refuses, what flags it
/// gives — is about the program a test names, not about the host reading the
/// name (CI run 37221762304: refused on Windows, admitted on macOS and Linux).
#[must_use]
pub fn program_name(program: &OsStr) -> Option<String> {
    let spelled = program.to_string_lossy();
    let last = spelled.rsplit(['/', '\\']).next()?;
    let stem = match last.rsplit_once('.') {
        Some((stem, _)) if !stem.is_empty() => stem,
        _ => last,
    };
    (!stem.is_empty()).then(|| stem.to_ascii_lowercase())
}

/// **This test's stand-in for the account**: a temporary directory that holds
/// every per-user location a shell would write to, removed when it is dropped.
#[derive(Debug)]
pub struct Hygiene {
    root: PathBuf,
    reads_startup_files: bool,
    powershell_shape: Option<PowerShellShape>,
    never_typed: bool,
}

/// **A PowerShell command line's shape, as an authoritative classifier read it** — for a test
/// whose subject is the argv itself (a product-composed row), so the helper does not read the
/// argv a second, different way.
///
/// `bt-app`'s `shell_integration::classify_powershell_arguments` reads each edition's own
/// option table, abbreviations included (`-noe -c`, the genuine Visual Studio row); this
/// crate's reading ([`Hygiene::prepare`] without a shape) knows the full names and the
/// documented aliases and refuses an abbreviation. A test that has the better reading hands
/// it over here ([`Hygiene::with_powershell_shape`]) rather than keeping two.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PowerShellShape {
    /// The shell will draw a prompt — `-NoExit`, or no script at all — so a line editor will
    /// read what is typed and the history refusal is owed. `false` is a one-shot: no refusal,
    /// no gate, the argv as given.
    pub draws_a_prompt: bool,
    /// The index (in the argv as the test gives it) of the startup text the refusal goes into:
    /// where it carries [`HYGIENE`], or first. `None` for a startup the argv names but does not
    /// spell — a `-File` row — which must then carry [`powershell_hygiene`] itself (the test
    /// writes that file); the argv stays exactly as given, and [`TestShell::write`] still types
    /// nothing until the proof is there.
    pub startup_text: Option<usize>,
    /// The argv already says `-NoProfile`, in any spelling; when it does not, `-NoProfile` is
    /// put first.
    pub has_no_profile: bool,
}

impl Default for Hygiene {
    fn default() -> Self {
        Self::new()
    }
}

impl Hygiene {
    /// A fresh directory, with every location below it already made.
    #[must_use]
    pub fn new() -> Self {
        let root = bt_testpath::temp_path("folio-test-shell");
        // The filesystem is the boundary: a run killed before its `Drop` leaves
        // this name behind, and what it left must not be read as this run's.
        let _ = std::fs::remove_dir_all(&root);
        let hygiene = Self {
            root,
            reads_startup_files: false,
            powershell_shape: None,
            never_typed: false,
        };
        for directory in hygiene.directories() {
            std::fs::create_dir_all(&directory).unwrap_or_else(|error| {
                panic!(
                    "the test shell's directory {} cannot be made: {error}",
                    directory.display()
                )
            });
        }
        hygiene
    }

    /// For a test whose subject is a POSIX shell's startup files: the shell is
    /// not told to skip them, and the ones it finds are the ones the test wrote
    /// under [`Self::home`] — `HOME`, `ZDOTDIR` and `XDG_CONFIG_HOME` are still
    /// this directory's. PowerShell's `-NoProfile` and cmd's `/D` stay: the
    /// startup files they skip are found where no test can put its own.
    #[must_use]
    pub fn reading_startup_files(mut self) -> Self {
        self.reads_startup_files = true;
        self
    }

    /// For a PowerShell whose command line a test has classified itself: the helper takes
    /// `shape` instead of reading the argv ([`PowerShellShape`]).
    #[must_use]
    pub fn with_powershell_shape(mut self, shape: PowerShellShape) -> Self {
        self.powershell_shape = Some(shape);
        self
    }

    /// For a shell **nobody types into** (plan row 174, ruling R2): every flag and every location
    /// of the rule is kept — the startup files are still skipped, the account's folders are still
    /// this directory's, and a PowerShell's history refusal is still in its startup script — but
    /// nothing waits for what only typing needs. A PowerShell's module analysis cache is this
    /// directory's own, cold, instead of the shared one warmed before the edition's first child
    /// (`warmed_module_analysis_cache`): the warm-up buys a fast first command, and no command is
    /// ever given. Whoever starts such a shell does not read its history refusal back either
    /// ([`TestShell::spawn_birth_fallback`]).
    #[must_use]
    pub fn never_typed(mut self) -> Self {
        self.never_typed = true;
        self
    }

    /// The directory itself. A test that places files a shell will read puts
    /// them below it.
    #[must_use]
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// `HOME`, and `ZDOTDIR`.
    #[must_use]
    pub fn home(&self) -> PathBuf {
        self.root.join("home")
    }

    /// The history file a POSIX shell is handed and the path PSReadLine is
    /// pointed at. Nothing writes it unless a test asks a shell to.
    #[must_use]
    pub fn history_file(&self) -> PathBuf {
        self.root.join("history")
    }

    fn proof_file(&self) -> PathBuf {
        self.root.join("history-refusal.proof")
    }

    fn refusal_file(&self) -> PathBuf {
        self.root.join("history-refusal.failed")
    }

    /// What the shell said about itself before anything was typed: its module path and the
    /// PSReadLine it loaded ([`powershell_hygiene`] writes it; [`TestShell::account`] reads it).
    fn facts_file(&self) -> PathBuf {
        self.root.join("shell-facts")
    }

    fn directories(&self) -> Vec<PathBuf> {
        let mut directories = vec![self.home()];
        directories.extend(self.xdg().into_iter().map(|(_, path)| path));
        directories.extend(self.application_data().into_iter().map(|(_, path)| path));
        directories
    }

    fn xdg(&self) -> [(&'static str, PathBuf); 4] {
        let xdg = self.root.join("xdg");
        [
            ("XDG_CONFIG_HOME", xdg.join("config")),
            ("XDG_DATA_HOME", xdg.join("data")),
            ("XDG_STATE_HOME", xdg.join("state")),
            ("XDG_CACHE_HOME", xdg.join("cache")),
        ]
    }

    /// Windows' two per-user data directories, as far as a program finds them
    /// through the environment. Off Windows nothing reads these names.
    fn application_data(&self) -> Vec<(&'static str, PathBuf)> {
        if cfg!(windows) {
            let data = self.root.join("appdata");
            vec![
                ("APPDATA", data.join("roaming")),
                ("LOCALAPPDATA", data.join("local")),
            ]
        } else {
            Vec::new()
        }
    }

    /// Every variable this family is started with, and whether a test may set
    /// it itself (to a path inside [`Self::root`]) — `false` for the values
    /// that are not locations.
    fn environment(&self, program: &OsStr, family: Family) -> Vec<(&'static str, OsString, bool)> {
        let mut environment: Vec<(&'static str, OsString, bool)> =
            vec![("HOME", self.home().into_os_string(), true)];
        if cfg!(windows) {
            // What a Windows program that does not read `HOME` finds a home by (Git, Node,
            // a profile row's own scripts). PowerShell's `$PROFILE` is not among them: that is a
            // known folder no variable moves, which is why `-NoProfile` stays.
            environment.push(("USERPROFILE", self.home().into_os_string(), true));
        }
        environment.extend(
            self.xdg()
                .into_iter()
                .chain(self.application_data())
                .map(|(key, path)| (key, path.into_os_string(), true)),
        );
        match family {
            Family::PowerShell => {
                let cache = if self.never_typed {
                    self.root.join("ModuleAnalysisCache")
                } else {
                    warmed_module_analysis_cache(program)
                };
                environment.push((MODULE_ANALYSIS_CACHE, cache.into_os_string(), false));
                environment.push(("POWERSHELL_TELEMETRY_OPTOUT", "1".into(), false));
                environment.push(("POWERSHELL_UPDATECHECK", "Off".into(), false));
            }
            Family::Posix(_) => {
                environment.push(("ZDOTDIR", self.home().into_os_string(), true));
                environment.push(("HISTFILE", self.history_file().into_os_string(), true));
                environment.push(("ENV", OsString::new(), true));
                environment.push(("BASH_ENV", OsString::new(), true));
            }
            Family::Cmd | Family::Program => {}
        }
        environment
    }

    /// Whether a value a test chose for one of the hygiene's own variables keeps
    /// it inside this test: a location below [`Self::root`], or nothing at all.
    fn keeps_inside(&self, value: &OsStr) -> bool {
        value.is_empty() || Path::new(value).starts_with(&self.root)
    }

    /// `arguments` with this family's startup flags in front, each only if the
    /// caller did not already write it.
    fn flagged(&self, family: Family, arguments: Vec<OsString>) -> Vec<OsString> {
        let skips_startup =
            matches!(family, Family::PowerShell | Family::Cmd) || !self.reads_startup_files;
        let mut flagged: Vec<OsString> = if skips_startup {
            family
                .startup_flags()
                .iter()
                .filter(|flag| match family {
                    Family::PowerShell => !match self.powershell_shape {
                        Some(shape) => shape.has_no_profile,
                        None => {
                            powershell_switches(&arguments).contains(&PowerShellSwitch::NoProfile)
                        }
                    },
                    _ => !arguments
                        .iter()
                        .any(|argument| argument.to_string_lossy().eq_ignore_ascii_case(flag)),
                })
                .map(OsString::from)
                .collect()
        } else {
            Vec::new()
        };
        flagged.extend(arguments);
        flagged
    }

    /// `command`, rewritten to the rule for its program's family, and what has to
    /// be established before anything is typed into it.
    fn prepare(&self, mut command: PtyCommand) -> (PtyCommand, Gate) {
        let family = Family::of(&command.program);
        let given = command.arguments.len();
        let arguments = self.flagged(family, std::mem::take(&mut command.arguments));
        let flags = arguments.len() - given;
        let (arguments, gate) = match family {
            Family::PowerShell => match self.powershell_shape {
                Some(shape) => self.shaped_powershell_arguments(arguments, shape, flags),
                None => self.powershell_arguments(arguments),
            },
            Family::Cmd | Family::Posix(_) | Family::Program => (arguments, Gate::Open),
        };
        command.arguments = arguments;
        // The child's base block is this process's, without the pane announcements: through the
        // refresh seam `PtySession::spawn` clears the inherited block and starts from this one,
        // then lays the command's own declarations — and so anything the test set — over it.
        command.environment_refresh = Some(match command.environment_refresh.take() {
            Some(refresh) => crate::EnvironmentRefresh::new(
                without_pane_announcements(refresh.fresh),
                without_pane_announcements(refresh.launch_overrides),
            ),
            None => {
                let inherited = without_pane_announcements(std::env::vars_os());
                crate::EnvironmentRefresh::new(inherited, Vec::new())
            }
        });
        if family == Family::PowerShell
            && let Some(refresh) = command.environment_refresh.as_mut()
        {
            for list in [&mut refresh.fresh, &mut refresh.launch_overrides] {
                *list = with_fresh_module_path(std::mem::take(list));
            }
        }
        let program = command.program.clone();
        for (key, value, settable) in self.environment(&program, family) {
            let chosen = command
                .environment
                .iter()
                .chain(&command.profile_environment)
                .find(|(existing, _)| crate::environment_key_eq(existing, OsStr::new(key)))
                .map(|(_, value)| value.clone());
            match chosen {
                Some(chosen) if settable && self.keeps_inside(&chosen) => {}
                Some(chosen) if settable => panic!(
                    "a test's shell may not be started with {key}={}: that is a place the shell \
                     keeps per-user state, and it has to be inside the test's own directory {}",
                    Path::new(&chosen).display(),
                    self.root.display()
                ),
                Some(_) | None => upsert_environment(&mut command.environment, key.into(), value),
            }
        }
        (command, gate)
    }

    /// [`Self::powershell_arguments`] for a command line the test classified itself: the argv
    /// as given (after any `-NoProfile` put first, `flags` words), with the refusal in the
    /// startup text the shape names.
    fn shaped_powershell_arguments(
        &self,
        mut arguments: Vec<OsString>,
        shape: PowerShellShape,
        flags: usize,
    ) -> (Vec<OsString>, Gate) {
        if !shape.draws_a_prompt {
            return (arguments, Gate::Open);
        }
        if let Some(at) = shape.startup_text {
            let at = at + flags;
            let script = arguments[at].to_string_lossy().into_owned();
            arguments[at] = with_refusal(&script, &powershell_hygiene(self)).into();
        }
        (arguments, self.powershell_gate())
    }

    fn powershell_gate(&self) -> Gate {
        Gate::PowerShell {
            proof: self.proof_file(),
            refusal: self.refusal_file(),
            history: self.history_file(),
            established: false,
        }
    }

    /// A PowerShell's argument list with the history refusal in its startup
    /// script, when it is a PowerShell that will draw a prompt.
    fn powershell_arguments(&self, mut arguments: Vec<OsString>) -> (Vec<OsString>, Gate) {
        let switches = powershell_switches(&arguments);
        let stays_open = switches.contains(&PowerShellSwitch::NoExit);
        let script = switches.iter().position(|switch| {
            matches!(
                switch,
                PowerShellSwitch::Command
                    | PowerShellSwitch::EncodedCommand
                    | PowerShellSwitch::File
            )
        });
        let refusal = powershell_hygiene(self);
        match script {
            // A one-shot: no prompt, so no line editor and no history.
            Some(_) if !stays_open => return (arguments, Gate::Open),
            None => {
                if !stays_open {
                    arguments.push("-NoExit".into());
                }
                arguments.push("-Command".into());
                arguments.push(refusal.into());
            }
            Some(at) if switches[at] == PowerShellSwitch::Command => {
                assert_eq!(
                    arguments.len(),
                    at + 2,
                    "a test's interactive PowerShell takes its startup script as the one \
                     argument after -Command, so the history refusal has one place to go"
                );
                let script = arguments[at + 1].to_string_lossy().into_owned();
                arguments[at + 1] = with_refusal(&script, &refusal).into();
            }
            Some(at) => panic!(
                "an interactive PowerShell started with {} has no startup script the history \
                 refusal can be put in front of: write the startup as -Command",
                arguments[at].to_string_lossy()
            ),
        }
        (arguments, self.powershell_gate())
    }

    /// A process started off a pseudoconsole — a one-shot script, a shell fed on
    /// a pipe — under the same rule: `program`, made by `new`, with its family's
    /// startup flags already given and the hygiene environment. The caller adds
    /// its own arguments after them. The directory must outlive the child.
    ///
    /// `new` is the caller's own door: `std::process::Command::new` from an
    /// integration test, `bt_platform::quiet_command` from a test inside `src/`,
    /// where that is the only door (`no_command_is_built_outside_the_quiet_door`).
    /// This module builds no child of its own.
    ///
    /// No PowerShell history refusal is put in front of anything here: a
    /// PowerShell that draws a prompt is started on a pseudoconsole
    /// ([`TestShell`]), and one that does not has no line editor to save a line.
    /// A POSIX shell made interactive on a pipe (`bash -i`) does keep a history,
    /// and writes it to the `HISTFILE` this sets.
    pub fn command(
        &self,
        program: impl AsRef<OsStr>,
        new: impl FnOnce(OsString) -> std::process::Command,
    ) -> std::process::Command {
        let program = program.as_ref();
        let family = Family::of(program);
        let mut command = new(program.to_os_string());
        command.args(self.flagged(family, Vec::new()));
        // Without the pane announcements; a test that wants one sets it after this, and wins.
        for name in PANE_ANNOUNCEMENTS {
            command.env_remove(name);
        }
        if family == Family::PowerShell {
            match fresh_module_path() {
                Some(Some(value)) => {
                    command.env(MODULE_PATH, value);
                }
                Some(None) => {
                    command.env_remove(MODULE_PATH);
                }
                None => {}
            }
        }
        match std::env::var_os("WSLENV") {
            Some(listed) => match wslenv_without_announcements(&listed) {
                Some(kept) => command.env("WSLENV", kept),
                None => command.env_remove("WSLENV"),
            },
            None => &mut command,
        };
        for (key, value, _) in self.environment(program, family) {
            command.env(key, value);
        }
        command
    }
}

impl Drop for TestShell {
    /// **A test's shell is taken apart where the test stands**, before its directory goes: the
    /// session's own `Drop` waits for nothing (T-DROP-DOORS, D-81), and a test may wait — so the
    /// teardown the product hands to `retire_session` runs here, on the test's thread, and the
    /// child is reaped before [`Hygiene`] removes the folder it may still be writing into. A shell
    /// given away by [`TestShell::into_session`] is its new holder's to end.
    fn drop(&mut self) {
        if let Some(session) = self.session.as_mut() {
            let _ = session.take_apart();
        }
        self.session.take();
        self.hygiene.take();
    }
}

impl Drop for Hygiene {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

/// The switches a PowerShell command line's shape depends on.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum PowerShellSwitch {
    NoExit,
    NoProfile,
    Command,
    EncodedCommand,
    File,
    /// Any other switch, or a switch's value.
    Other,
}

/// Each argument of a PowerShell command line as a switch, up to and including the one that
/// starts its script (`-Command`, `-EncodedCommand`, `-File`) — what follows that is the
/// script's, not PowerShell's.
///
/// Read the way PowerShell reads them: a `-`, `--` or `/` in front, any case, the full name or
/// one of the documented aliases (`-c`, `-e`, `-ec`, `-f`). PowerShell also takes any
/// unambiguous abbreviation (`-noe`, `-noprof`, `-comm`); an abbreviation of one of the five
/// switches that decide whether this shell will draw a prompt, or has a profile, is refused
/// here rather than guessed at, because a misread one would open the history gate on a shell
/// that draws a prompt.
fn powershell_switches(arguments: &[OsString]) -> Vec<PowerShellSwitch> {
    const NAMED: [(&str, PowerShellSwitch); 9] = [
        ("noexit", PowerShellSwitch::NoExit),
        ("noprofile", PowerShellSwitch::NoProfile),
        ("command", PowerShellSwitch::Command),
        ("c", PowerShellSwitch::Command),
        ("encodedcommand", PowerShellSwitch::EncodedCommand),
        ("e", PowerShellSwitch::EncodedCommand),
        ("ec", PowerShellSwitch::EncodedCommand),
        ("file", PowerShellSwitch::File),
        ("f", PowerShellSwitch::File),
    ];
    let mut switches = Vec::new();
    for argument in arguments {
        let spelled = argument.to_string_lossy();
        let name = spelled
            .strip_prefix("--")
            .or_else(|| spelled.strip_prefix('-'))
            .or_else(|| spelled.strip_prefix('/'))
            .map(str::to_ascii_lowercase);
        let switch = match name {
            Some(name) if !name.is_empty() => match NAMED.iter().find(|(full, _)| *full == name) {
                Some((_, switch)) => *switch,
                None => {
                    if let Some((full, _)) = NAMED
                        .iter()
                        .find(|(full, _)| full.len() > 2 && full.starts_with(name.as_str()))
                    {
                        panic!(
                            "a test's PowerShell is started with {spelled:?}, which PowerShell \
                             reads as an abbreviation of -{full}: spell it in full, so the \
                             helper reads the command line the way PowerShell does"
                        );
                    }
                    PowerShellSwitch::Other
                }
            },
            _ => PowerShellSwitch::Other,
        };
        switches.push(switch);
        if matches!(
            switch,
            PowerShellSwitch::Command | PowerShellSwitch::EncodedCommand | PowerShellSwitch::File
        ) {
            break;
        }
    }
    switches
}

/// `script` with the history refusal where it carries [`HYGIENE`], or first.
fn with_refusal(script: &str, refusal: &str) -> String {
    match script.matches(HYGIENE).count() {
        0 => format!("{refusal} {script}"),
        1 => script.replacen(HYGIENE, refusal, 1),
        many => panic!(
            "the startup script names HYGIENE {many} times; the history refusal goes in one place"
        ),
    }
}

/// `text` as a PowerShell single-quoted literal. PowerShell reads the four
/// typographic single quotes as quotes too, so each of them is doubled as well.
fn powershell_literal(text: &str) -> String {
    let mut literal = String::from("'");
    for character in text.chars() {
        if matches!(
            character,
            '\'' | '\u{2018}' | '\u{2019}' | '\u{201a}' | '\u{201b}'
        ) {
            literal.push(character);
        }
        literal.push(character);
    }
    literal.push('\'');
    literal
}

/// The history refusal a test's interactive PowerShell runs before its first
/// prompt: history saving off and its file inside the hygiene directory, both
/// read back and written to the proof file — or, when any step fails, the
/// reason written to the refusal file and then to the console, and the shell gone.
///
/// The console line is what a test sees when it is waiting for a prompt that
/// will never come: written only to a file, a refusal is an empty screen and a
/// silence budget running out (CI run 37221762304), and the reason is lost.
///
/// Only the PSReadLine cmdlets the old startup scripts already called, and the
/// .NET file calls, in a full language mode — no other module command, so the
/// refusal adds no module load to the shell it runs in; the `Set-Content` /
/// `Move-Item` arm is for a constrained language mode, where a .NET call is
/// refused. Single quotes only, because Windows PowerShell's own command-line
/// parsing mangles a double quote inside `-Command`. The proof is written beside
/// its name and moved into place, so a reader never sees half of it.
#[must_use]
pub fn powershell_hygiene(hygiene: &Hygiene) -> String {
    // **The shell says what it is made of**, in both outcomes, so a give-up message carries the
    // module path it ran with and the line editor it loaded (round 6: a Windows PowerShell went
    // silent on CI after its module path changed, and nothing said which PSReadLine it had).
    let facts = powershell_literal(&hygiene.facts_file().to_string_lossy());
    let tell = format!(
        "try {{ Set-Content -LiteralPath {facts} -Encoding UTF8 -ErrorAction Stop -Value \
         ('PSModulePath ' + $env:PSModulePath + [char]10 + 'PSReadLine ' + (@(Get-Module \
         PSReadLine | ForEach-Object {{ [string]$_.Version + ' at ' + $_.ModuleBase }}) -join ', ')) \
         }} catch {{ }};"
    );
    let history = powershell_literal(&hygiene.history_file().to_string_lossy());
    let proof = hygiene.proof_file();
    let partial = powershell_literal(&format!("{}.part", proof.to_string_lossy()));
    let proof = powershell_literal(&proof.to_string_lossy());
    let refusal = powershell_literal(&hygiene.refusal_file().to_string_lossy());
    format!(
        "try {{ Set-PSReadLineOption -HistorySaveStyle SaveNothing -HistorySavePath {history} \
         -ErrorAction Stop; $__FolioTestShell = Get-PSReadLineOption -ErrorAction Stop; \
         $__FolioTestShell = ([string]$__FolioTestShell.HistorySaveStyle) + [char]10 + \
         [string]$__FolioTestShell.HistorySavePath; \
         if ($ExecutionContext.SessionState.LanguageMode -eq 'FullLanguage') {{ \
         [IO.File]::WriteAllText({partial}, $__FolioTestShell); [IO.File]::Move({partial}, {proof}) \
         }} else {{ Set-Content -LiteralPath {partial} -Value $__FolioTestShell -NoNewline \
         -Encoding UTF8 -ErrorAction Stop; Move-Item -LiteralPath {partial} -Destination {proof} \
         -Force -ErrorAction Stop }}; $__FolioTestShell = $null; {tell} }} catch {{ {tell} \
         if ($ExecutionContext.SessionState.LanguageMode -eq 'FullLanguage') {{ \
         [IO.File]::WriteAllText({refusal}, [string]$_) }} else {{ Set-Content -LiteralPath \
         {refusal} -Value ([string]$_) -Encoding UTF8 -ErrorAction SilentlyContinue }}; \
         'folio test shell: the history refusal failed, so this shell will not be typed into: ' + \
         [string]$_; exit {REFUSED_EXIT_CODE} }};"
    )
}

/// What has to be true before a test may type.
#[derive(Debug)]
enum Gate {
    /// Nothing: no line editor here keeps a history the user owns.
    Open,
    /// A PowerShell that will draw a prompt: its history refusal, read back.
    PowerShell {
        proof: PathBuf,
        refusal: PathBuf,
        history: PathBuf,
        established: bool,
    },
}

/// Two spellings of one file: the same directory, as the file system resolves
/// it, and the same name.
fn same_file_location(left: &Path, right: &Path) -> bool {
    let resolve = |path: &Path| {
        let directory = path.parent()?.canonicalize().ok()?;
        Some((directory, path.file_name()?.to_os_string()))
    };
    matches!((resolve(left), resolve(right)), (Some(left), Some(right)) if left == right)
}

/// **The one door a test starts a real shell on a pseudoconsole through.**
///
/// The session is not handed out: [`Self::write`] is typing and waits for the
/// history refusal, [`Self::reply`] is a terminal's answer to a query and does
/// not, and everything else a test asks of the session is forwarded.
pub struct TestShell {
    // Ended first (this type's `Drop`), so the child is reaped before the directory it may still
    // be writing into is removed. Both are `Some` until `into_session` gives them away.
    session: Option<PtySession>,
    gate: Gate,
    program: OsString,
    hygiene: Option<Hygiene>,
}

/// A process-starting door with the one `spawn` it makes per attempt handed in.
type Door<'a> = dyn FnOnce(
        &mut dyn FnMut(PtyCommand, PtySize, OutputWake) -> Result<PtySession, PtyError>,
    ) -> Result<PtySession, PtyError>
    + 'a;

impl TestShell {
    /// `command`, rewritten to the rule for its family, started in a fresh
    /// [`Hygiene`].
    pub fn spawn(command: PtyCommand, size: PtySize) -> Result<Self, PtyError> {
        Self::spawn_in(Hygiene::new(), command, size)
    }

    /// [`Self::spawn`] in a [`Hygiene`] the test prepared — files of its own
    /// placed below it, or [`Hygiene::reading_startup_files`].
    pub fn spawn_in(
        hygiene: Hygiene,
        command: PtyCommand,
        size: PtySize,
    ) -> Result<Self, PtyError> {
        Self::through(
            hygiene,
            Box::new(move |spawn| spawn(command, size, quiet())),
        )
    }

    /// The default shell, resolved and started the way
    /// [`PtySession::spawn_default`] does it — the fallback included — with every
    /// attempt under the rule.
    pub fn spawn_default(size: PtySize) -> Result<Self, PtyError> {
        Self::spawn_default_with(size, &SystemShellEnvironment)
    }

    /// [`Self::spawn_default`], its streams recorded as `recording` asks — a test that wants a
    /// recording names files of its own; every other test shell records nothing.
    pub fn spawn_default_recorded(
        size: PtySize,
        recording: &PtyRecording,
    ) -> Result<Self, PtyError> {
        Self::spawn_default_resolved(size, &SystemShellEnvironment, recording)
    }

    /// [`Self::spawn_default`] with the resolution's environment handed in.
    pub(crate) fn spawn_default_with(
        size: PtySize,
        environment: &dyn ShellEnvironment,
    ) -> Result<Self, PtyError> {
        Self::spawn_default_resolved(size, environment, &PtyRecording::none())
    }

    fn spawn_default_resolved(
        size: PtySize,
        environment: &dyn ShellEnvironment,
        recording: &PtyRecording,
    ) -> Result<Self, PtyError> {
        Self::through(
            Hygiene::new(),
            Box::new(move |spawn| {
                PtySession::spawn_default_with(size, quiet(), None, environment, recording, spawn)
            }),
        )
    }

    /// `program` with `arguments` and `environment`, started the way
    /// [`PtySession::spawn_shell_in`] does it — the fallback to the last-resort
    /// shell included — with every attempt under the rule.
    pub fn spawn_shell_in(
        hygiene: Hygiene,
        program: impl Into<OsString>,
        arguments: &[OsString],
        fallback_arguments: &dyn Fn() -> Vec<OsString>,
        environment: &[(OsString, OsString)],
        size: PtySize,
        working_directory: Option<PathBuf>,
    ) -> Result<Self, PtyError> {
        Self::spawn_shell_in_waking(
            hygiene,
            program,
            arguments,
            fallback_arguments,
            environment,
            size,
            working_directory,
            quiet(),
        )
    }

    /// [`Self::spawn_shell_in`] with the wake the session's reader calls after each chunk it
    /// queues — what a test waits on instead of polling the ring on a clock.
    #[allow(clippy::too_many_arguments)]
    pub fn spawn_shell_in_waking(
        hygiene: Hygiene,
        program: impl Into<OsString>,
        arguments: &[OsString],
        fallback_arguments: &dyn Fn() -> Vec<OsString>,
        environment: &[(OsString, OsString)],
        size: PtySize,
        working_directory: Option<PathBuf>,
        wake: OutputWake,
    ) -> Result<Self, PtyError> {
        let program = program.into();
        Self::through(
            hygiene,
            Box::new(move |spawn| {
                PtySession::spawn_shell_in_with(
                    program,
                    arguments,
                    crate::StandIns::Allowed(fallback_arguments),
                    environment,
                    size,
                    wake,
                    working_directory,
                    &PtyRecording::none(),
                    &[],
                    spawn,
                )
            }),
        )
    }

    fn through(hygiene: Hygiene, door: Box<Door<'_>>) -> Result<Self, PtyError> {
        let mut started = None;
        let mut session = door(&mut |command, size, wake| {
            let (command, gate) = hygiene.prepare(command);
            let program = command.program.clone();
            let session = PtySession::spawn(command, size, wake)?;
            started = Some((gate, program));
            Ok(session)
        })?;
        // The door's own fallback retry went through the rule above, but the last-resort command
        // it retains for a birth death was built beside it and never did: the product's road
        // refuses it from here on, and only [`Self::spawn_birth_fallback`] starts it (plan row
        // 174's L2).
        session.mark_birth_fallback_for_a_test();
        let (gate, program) = started.expect("a door that answered a session spawned one");
        Ok(Self {
            session: Some(session),
            gate,
            program,
            hygiene: Some(hygiene),
        })
    }

    /// **A retained birth fallback, started under the rule** (plan row 174) — the test's road to
    /// what [`BirthFallback::spawn_last_resort`] starts for a pane, which refuses a fallback a
    /// test made: the same command, size and [`ShellFallback`] record
    /// (`BirthFallback::spawn_through`), with the command rewritten by a fresh
    /// [`Hygiene::never_typed`] first.
    ///
    /// For a test whose claim is that the retained last-resort command is what starts and lands,
    /// and which types nothing into it: the session is handed over at once, without waiting for a
    /// PowerShell's history refusal to be read back, so its answer is its `CreateProcess`. Drop
    /// the [`Hygiene`] after the session, so the child is ended before its directory is removed.
    pub fn spawn_birth_fallback(
        fallback: BirthFallback,
        columns: NonZeroU16,
        rows: NonZeroU16,
        wake: OutputWake,
        why: String,
        pane_environment: crate::PaneVariables,
    ) -> Result<(PtySession, Hygiene), PtyError> {
        birth_fallback_through(
            fallback,
            columns,
            rows,
            wake,
            why,
            pane_environment,
            PtySession::spawn,
        )
    }

    /// The program that was started, after any fallback.
    #[must_use]
    pub fn program(&self) -> &OsStr {
        &self.program
    }

    /// The directory standing in for the account.
    #[must_use]
    pub fn hygiene(&self) -> &Hygiene {
        self.hygiene
            .as_ref()
            .expect("a test shell holds its hygiene until it gives it away")
    }

    /// **Type** `bytes` into the shell — once its history refusal is
    /// established, and never otherwise.
    ///
    /// # Panics
    ///
    /// When the shell said it could not refuse history, read back something
    /// other than what it was told, or ended without saying anything: nothing is
    /// typed, and the message says which.
    pub fn write(&mut self, bytes: &[u8]) -> Result<(), PtyError> {
        self.establish();
        self.held().write(bytes)
    }

    /// A terminal's **answer** to something the child asked — a cursor report,
    /// a colour report — which the child may be waiting on before it can reach
    /// the point where its history refusal is established. Never typing.
    pub fn reply(&self, bytes: &[u8]) -> Result<(), PtyError> {
        self.held().write(bytes)
    }

    /// The session itself, for a product function that takes one — under the
    /// same condition as [`Self::write`], because whoever holds it can type.
    pub fn session_mut(&mut self) -> &mut PtySession {
        self.establish();
        self.held_mut()
    }

    /// **The session itself, given away** — for a test whose subject takes a [`PtySession`] by
    /// value and keeps it (`bt-app`'s pane birth), under the same condition as [`Self::write`]:
    /// a PowerShell's history refusal is established first. The [`Hygiene`] comes with it and must
    /// be dropped after the session, so the child is ended before its directory is removed.
    pub fn into_session(mut self) -> (PtySession, Hygiene) {
        self.establish();
        (
            self.session
                .take()
                .expect("a test shell holds its session until it gives it away"),
            self.hygiene
                .take()
                .expect("a test shell holds its hygiene until it gives it away"),
        )
    }

    /// The session, held until [`Self::into_session`] gives it away.
    fn held(&self) -> &PtySession {
        self.session
            .as_ref()
            .expect("a test shell holds its session until it gives it away")
    }

    /// [`Self::held`], to change.
    fn held_mut(&mut self) -> &mut PtySession {
        self.session
            .as_mut()
            .expect("a test shell holds its session until it gives it away")
    }

    fn establish(&mut self) {
        let Gate::PowerShell {
            proof,
            refusal,
            history,
            established,
        } = &mut self.gate
        else {
            return;
        };
        if *established {
            return;
        }
        let program = Path::new(&self.program).display().to_string();
        let started = Instant::now();
        loop {
            if let Ok(said) = std::fs::read_to_string(&*proof) {
                let said = said.trim_start_matches('\u{feff}');
                let (style, path) = said.split_once('\n').unwrap_or((said, ""));
                assert!(
                    style == "SaveNothing" && same_file_location(Path::new(path), history),
                    "{program} was told to save no history and to keep its history file at {}, \
                     and read back style {style:?} and file {path:?}; nothing was typed into it",
                    history.display()
                );
                *established = true;
                return;
            }
            if let Ok(reason) = std::fs::read_to_string(&*refusal) {
                panic!(
                    "{program} could not turn its history saving off, so nothing was typed into \
                     it; it said: {}",
                    reason.trim_start_matches('\u{feff}').trim()
                );
            }
            match self.session.as_mut().map_or(Ok(None), PtySession::try_wait) {
                Ok(Some(status)) => panic!(
                    "{program} ended ({status:?}) before it said its history saving was off, so \
                     nothing was typed into it"
                ),
                Ok(None) => {}
                Err(error) => panic!(
                    "{program} could not be asked whether it is still running ({error}) before \
                     it said its history saving was off, so nothing was typed into it"
                ),
            }
            assert!(
                started.elapsed() < ESTABLISH_CEILING,
                "{program} neither said its history saving was off nor ended within {:?}, so \
                 nothing was typed into it",
                ESTABLISH_CEILING
            );
            std::thread::sleep(ESTABLISH_POLL);
        }
    }

    /// **What the shell's hygiene and the shell itself have come to**, for a test's message
    /// when it gives up waiting: whether the history refusal was established, what the proof
    /// says, or the reason the shell gave for refusing; and whether the shell has ended, with
    /// its exit code. A wait that ran out on an empty screen says nothing else.
    pub fn account(&mut self) -> String {
        let program = Path::new(&self.program).display().to_string();
        let refusal = match &self.gate {
            Gate::Open => "not owed (no line editor here keeps a history)".to_owned(),
            Gate::PowerShell {
                established: true, ..
            } => "established".to_owned(),
            Gate::PowerShell { proof, refusal, .. } => {
                if let Ok(reason) = std::fs::read_to_string(refusal) {
                    format!("refused: {}", reason.trim_start_matches('\u{feff}').trim())
                } else if let Ok(said) = std::fs::read_to_string(proof) {
                    format!("written, reading {:?}", said.trim_start_matches('\u{feff}'))
                } else {
                    "not yet written (the startup script has not reached it)".to_owned()
                }
            }
        };
        let child = match self.held_mut().try_wait() {
            Ok(Some(status)) if status.exit_code() == REFUSED_EXIT_CODE => {
                format!("ended with exit code {REFUSED_EXIT_CODE}, the history refusal's own")
            }
            Ok(Some(status)) => format!("ended with exit code {}", status.exit_code()),
            Ok(None) => "is still running".to_owned(),
            Err(error) => format!("cannot be asked whether it is running ({error})"),
        };
        let facts = match std::fs::read_to_string(self.hygiene().facts_file()) {
            Ok(facts) => format!(
                "reported {}",
                facts
                    .trim_start_matches('\u{feff}')
                    .trim()
                    .replace("\r\n", "; ")
                    .replace('\n', "; ")
            ),
            Err(_) => "reported nothing about its module path or line editor".to_owned(),
        };
        let warm = WARM_UP
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let facts = if warm.is_empty() {
            facts
        } else {
            format!("{facts}; module analysis: {}", warm.join(", "))
        };
        format!("{program}: history refusal {refusal}; the shell {child}; it {facts}")
    }

    pub fn read_output(&self) -> Vec<u8> {
        self.held().read_output()
    }

    pub fn output_is_drained(&self) -> bool {
        self.held().output_is_drained()
    }

    pub fn resize(&self, size: PtySize) -> Result<(), PtyError> {
        self.held().resize(size)
    }

    pub fn size(&self) -> Result<PtySize, PtyError> {
        self.held().size()
    }

    pub fn clear_host_buffer(&self, keep_cursor_row: bool) -> Result<bool, PtyError> {
        self.held().clear_host_buffer(keep_cursor_row)
    }

    pub fn ring_stats(&self) -> RingStats {
        self.held().ring_stats()
    }

    #[must_use]
    pub fn child_id(&self) -> Option<u32> {
        self.held().child_id()
    }

    /// **The shell's exit signal, to wait on after a shutdown** (T-INTEGRATION-INJECT-2-BUILD
    /// round 4). [`Self::shutdown`] reaps within the product's bounded budget and may return with
    /// the child still ending; a test that must act only once the process has really gone takes
    /// this while the child is alive and waits on it ([`bt_platform::exit_witness::ExitWitness`]).
    #[cfg(windows)]
    #[must_use]
    pub fn exit_witness(&self) -> Option<bt_platform::exit_witness::ExitWitness> {
        bt_platform::exit_witness::ExitWitness::of(self.child_id()?).ok()
    }

    pub fn try_wait(&mut self) -> Result<Option<ExitStatus>, PtyError> {
        self.held_mut().try_wait()
    }

    pub fn shutdown(&mut self) -> Result<Option<ExitStatus>, PtyError> {
        self.held_mut().shutdown()
    }

    pub fn take_shell_fallback(&mut self) -> Option<ShellFallback> {
        self.held_mut().take_shell_fallback()
    }

    #[must_use]
    pub fn shell_fell_back(&self) -> bool {
        self.held().shell_fell_back()
    }

    #[must_use]
    pub fn conpty_kind(&self) -> crate::ConPtyKind {
        self.held().conpty_kind()
    }

    #[must_use]
    pub fn inbox_conpty_reason(&self) -> Option<String> {
        self.held().inbox_conpty_reason()
    }
}

/// [`TestShell::spawn_birth_fallback`] with the one `spawn` it makes handed in, so the command the
/// rule made of the fallback, and the door's own [`Hygiene`], can be read without starting a
/// process.
fn birth_fallback_through(
    fallback: BirthFallback,
    columns: NonZeroU16,
    rows: NonZeroU16,
    wake: OutputWake,
    why: String,
    pane_environment: crate::PaneVariables,
    spawn: impl FnOnce(PtyCommand, PtySize, OutputWake) -> Result<PtySession, PtyError>,
) -> Result<(PtySession, Hygiene), PtyError> {
    let hygiene = Hygiene::new().never_typed();
    let session = fallback.spawn_through(
        columns,
        rows,
        wake,
        why,
        pane_environment,
        |command, size, wake| {
            // No gate: nothing is typed into this shell (`Hygiene::never_typed`).
            let (command, _gate) = hygiene.prepare(command);
            spawn(command, size, wake)
        },
    )?;
    Ok((session, hygiene))
}

/// A test reads its child's output by asking; nothing is woken.
fn quiet() -> OutputWake {
    Arc::new(|| {})
}

#[cfg(test)]
mod tests {
    use super::*;

    fn arguments(command: &PtyCommand) -> Vec<String> {
        command
            .arguments
            .iter()
            .map(|argument| argument.to_string_lossy().into_owned())
            .collect()
    }

    fn value(command: &PtyCommand, key: &str) -> Option<OsString> {
        command
            .environment
            .iter()
            .find(|(name, _)| name == key)
            .map(|(_, value)| value.clone())
    }

    /// PIN — **a test shell starts as a CI runner would, not as a Folio pane
    /// would**: the pane announcements are gone from every block it is started
    /// from, `WSLENV` no longer forwards them, and what a test sets itself is
    /// kept.
    ///
    /// RED (mutations: `is_pane_announcement` answers `false`; `Hygiene::command`
    /// removes nothing; `prepare` leaves `environment_refresh` as it found it;
    /// `command` leaves the session's `PSModulePath` in place).
    #[test]
    fn a_test_shell_does_not_inherit_what_folio_announces_to_its_pane() {
        let block = |pairs: &[(&str, &str)]| {
            pairs
                .iter()
                .map(|(key, value)| (OsString::from(key), OsString::from(value)))
                .collect::<Vec<_>>()
        };
        let inherited = block(&[
            ("TERM_PROGRAM", "Folio"),
            ("TERM_PROGRAM_VERSION", "0.4.6"),
            ("COLORTERM", "truecolor"),
            ("TERM", "xterm-256color"),
            ("FORCE_HYPERLINK", "1"),
            ("FOLIO_PANE", "1.1"),
            ("FOLIO_ATTENTION", "capability"),
            ("FOLIO_ATTENTION_PIPE", "pipe"),
            ("BT_SHELL_INTEGRATION", "marker"),
            ("BT_USER_ZDOTDIR", "/zsh"),
            ("WSLENV", "USERPROFILE/p:TERM_PROGRAM/u:FORCE_HYPERLINK/u"),
            ("PATH", "kept"),
        ]);
        assert_eq!(
            without_pane_announcements(inherited),
            block(&[("WSLENV", "USERPROFILE/p"), ("PATH", "kept")])
        );
        assert_eq!(
            without_pane_announcements(block(&[("WSLENV", "TERM_PROGRAM/u")])),
            block(&[])
        );

        let hygiene = Hygiene::new();
        let command = hygiene.command("powershell.exe", std::process::Command::new);
        let removed = command
            .get_envs()
            .filter(|(_, value)| value.is_none())
            .map(|(key, _)| key.to_owned())
            .collect::<Vec<_>>();
        for name in PANE_ANNOUNCEMENTS {
            assert!(
                removed
                    .iter()
                    .any(|key| crate::environment_key_eq(key, OsStr::new(name))),
                "{name} is removed from a child off a pseudoconsole"
            );
        }
        // And a PowerShell child's module path is the fresh logon's, as a pane's is.
        let module_path = command
            .get_envs()
            .find(|(key, _)| crate::environment_key_eq(key, OsStr::new(MODULE_PATH)))
            .map(|(_, value)| value.map(OsStr::to_owned));
        match fresh_module_path() {
            Some(fresh) => assert_eq!(
                module_path,
                Some(fresh),
                "a PowerShell child starts with the fresh logon's module path"
            ),
            None => assert_eq!(
                module_path, None,
                "where a pane inherits, so does the child"
            ),
        }

        let (prepared, _) = hygiene.prepare(
            PtyCommand::new("powershell.exe")
                .arg("-NoProfile")
                .arg("-Command")
                .arg("exit")
                .env("TERM_PROGRAM", "a test's own"),
        );
        let refresh = prepared
            .environment_refresh
            .as_ref()
            .expect("a test shell starts from a cleaned block");
        for list in [&refresh.fresh, &refresh.launch_overrides] {
            // The block is this process's environment: a failure names the announcements it
            // kept, never a value.
            let kept: Vec<&OsStr> = list
                .iter()
                .map(|(key, _)| key.as_os_str())
                .filter(|key| is_pane_announcement(key))
                .collect();
            assert!(kept.is_empty(), "announcements kept: {kept:?}");
        }
        assert_eq!(
            value(&prepared, "TERM_PROGRAM").as_deref(),
            Some(OsStr::new("a test's own")),
            "what the test sets itself is kept"
        );
    }

    /// RED (T-TEST-SHELL-HYGIENE) — **each family is started without the user's startup files,
    /// with the hygiene directory standing in for every per-user location.**
    ///
    /// MUTATIONS: return `arguments` unflagged from `Hygiene::flagged` and the flags are missing;
    /// skip the environment loop in `Hygiene::prepare` and `HOME` is the account's.
    #[test]
    fn every_family_is_started_without_the_users_startup_files() {
        let hygiene = Hygiene::new();
        let inside = |key: &str, command: &PtyCommand| {
            let value = value(command, key).unwrap_or_else(|| panic!("{key} is set"));
            assert!(
                Path::new(&value).starts_with(hygiene.root()),
                "{key}={value:?} is outside {}",
                hygiene.root().display()
            );
        };

        let (cmd, gate) = hygiene.prepare(PtyCommand::new("cmd.exe").arg("/C").arg("echo hi"));
        assert_eq!(arguments(&cmd), ["/D", "/C", "echo hi"]);
        assert!(matches!(gate, Gate::Open));
        inside("HOME", &cmd);

        let (bash, _) = hygiene.prepare(PtyCommand::new("/usr/bin/bash").arg("-c").arg("true"));
        assert_eq!(arguments(&bash), ["--norc", "--noprofile", "-c", "true"]);
        for key in [
            "HOME",
            "ZDOTDIR",
            "HISTFILE",
            "XDG_CONFIG_HOME",
            "XDG_DATA_HOME",
        ] {
            inside(key, &bash);
        }
        assert_eq!(value(&bash, "ENV"), Some(OsString::new()));
        assert_eq!(value(&bash, "BASH_ENV"), Some(OsString::new()));

        let (zsh, _) = hygiene.prepare(PtyCommand::new("/bin/zsh"));
        assert_eq!(arguments(&zsh), ["-f"]);

        let (sh, _) = hygiene.prepare(PtyCommand::new("/bin/sh").arg("-c").arg("true"));
        assert_eq!(
            arguments(&sh),
            ["-c", "true"],
            "a Bourne shell has no such flag"
        );
        inside("HISTFILE", &sh);

        let (node, gate) = hygiene.prepare(PtyCommand::new("node").arg("-e").arg("0"));
        assert_eq!(arguments(&node), ["-e", "0"]);
        assert!(matches!(gate, Gate::Open));
        inside("HOME", &node);
        if cfg!(windows) {
            inside("APPDATA", &node);
            inside("LOCALAPPDATA", &node);
        }
    }

    /// RED (T-TEST-SHELL-HYGIENE) — **an interactive PowerShell has its history refusal first in
    /// its startup script, or where the script asks; a one-shot has none and needs none.**
    ///
    /// MUTATION: answer `Gate::Open` for every PowerShell in `Hygiene::powershell_arguments` and
    /// the interactive ones are not gated.
    #[test]
    fn an_interactive_powershell_refuses_history_before_its_startup_script() {
        let hygiene = Hygiene::new();
        let refusal = powershell_hygiene(&hygiene);

        let (bare, gate) = hygiene.prepare(PtyCommand::new("powershell.exe").arg("-NoLogo"));
        assert_eq!(
            arguments(&bare),
            [
                "-NoProfile",
                "-NoLogo",
                "-NoExit",
                "-Command",
                refusal.as_str()
            ]
        );
        assert!(matches!(gate, Gate::PowerShell { .. }));

        let (first, _) = hygiene.prepare(
            PtyCommand::new("pwsh")
                .arg("-NoExit")
                .arg("-Command")
                .arg("function global:prompt { 'P> ' }"),
        );
        assert_eq!(
            arguments(&first)[3],
            format!("{refusal} function global:prompt {{ 'P> ' }}")
        );

        let (placed, _) = hygiene.prepare(
            PtyCommand::new("powershell.exe")
                .arg("-NoProfile")
                .arg("-NoExit")
                .arg("-Command")
                .arg(format!("Import-Module PSReadLine; {HYGIENE} Write-Host x")),
        );
        assert_eq!(
            arguments(&placed),
            [
                "-NoProfile".to_owned(),
                "-NoExit".to_owned(),
                "-Command".to_owned(),
                format!("Import-Module PSReadLine; {refusal} Write-Host x"),
            ],
            "-NoProfile is not given twice, and the refusal stands where the script put it"
        );

        let (one_shot, gate) = hygiene.prepare(
            PtyCommand::new("powershell.exe")
                .arg("-Command")
                .arg("Start-Sleep 1"),
        );
        assert_eq!(
            arguments(&one_shot),
            ["-NoProfile", "-Command", "Start-Sleep 1"]
        );
        assert!(matches!(gate, Gate::Open));
        assert!(value(&one_shot, "PSModuleAnalysisCachePath").is_some());
    }

    /// PIN — **every PowerShell test child of one edition shares one module analysis cache, and
    /// it has been warmed before the first child starts** (T-INTEGRATION-INJECT-4 round 7). The
    /// runner's evidence is in [`warmed_module_analysis_cache`]: an empty cache per child cost each
    /// 5.1 child 23–46 s before its first command. Two tests' children name the same cache; the
    /// two editions do not; and this process's warm-up has run and left the cache written.
    ///
    /// RED (mutations: a cache under each test's own directory, as before round 7 — the two
    /// children differ; skip `warm_module_analysis_cache` — no warm-up is recorded).
    #[cfg(windows)]
    #[test]
    fn a_powershell_child_starts_with_the_shared_warm_analysis_cache() {
        let cache_of = |program: &str| {
            let hygiene = Hygiene::new();
            let (prepared, _) = hygiene.prepare(
                PtyCommand::new(program)
                    .arg("-NoProfile")
                    .arg("-Command")
                    .arg("exit"),
            );
            value(&prepared, MODULE_ANALYSIS_CACHE).expect("a PowerShell child is given a cache")
        };
        let first = cache_of("powershell.exe");
        assert_eq!(first, cache_of("powershell.exe"), "one cache per edition");
        assert_ne!(
            first,
            cache_of("pwsh.exe"),
            "the editions write different caches"
        );
        assert!(
            Path::new(&first).is_file(),
            "the warm-up wrote the cache {} before the first child",
            Path::new(&first).display()
        );
        // The file outlives a test process, so it alone does not show that this process warmed
        // it: the warm-up's own record does.
        let warmed = WARM_UP
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone();
        assert!(
            warmed
                .iter()
                .any(|line| line.starts_with("powershell.exe warmed ")
                    && line.contains(" analysed nothing and took ")),
            "this process warmed the Windows PowerShell cache before its first child, and a \
             fresh lookup on it analysed nothing: {warmed:?}"
        );
    }

    /// RED (WARMUP) — **a lookup analysed nothing only when nothing was waiting to be saved and
    /// nothing was saved while it ran.** A save that ends sets the count back to 0 and drops what
    /// was analysed while it was being written, so a count of 0 after a lookup that was saved
    /// half-way proves nothing; a lookup whose save has ended is never the proof either.
    ///
    /// RED (mutations: judge by the count alone — the half-way save is taken for a warm cache;
    /// take an ended save for nothing analysed — a lookup that analysed is taken for the proof).
    #[test]
    fn a_lookup_analysed_nothing_only_when_nothing_was_waiting_and_nothing_was_saved() {
        let facts = |queued, written_during, save_ended| LookupFacts {
            milliseconds: 7,
            queued,
            written_during,
            save_ended,
        };
        for (queued, written_during, save_ended, judged) in [
            (0, false, true, AnalysisLookup::AnalysedNothing(7)),
            (0, true, true, AnalysisLookup::Saved(7)),
            (528, false, true, AnalysisLookup::Saved(7)),
            (528, true, true, AnalysisLookup::Saved(7)),
            (528, false, false, AnalysisLookup::SaveNotEnded(7)),
            (1, true, false, AnalysisLookup::SaveNotEnded(7)),
        ] {
            assert_eq!(
                judged_lookup(facts(queued, written_during, save_ended)),
                judged,
                "queued {queued}, written while it ran {written_during}, save ended {save_ended}"
            );
        }
    }

    /// RED (WARMUP) — **a cache cut short is completed, and only a fresh lookup that analyses
    /// nothing calls it warm.** CI run 37318864463: the warm-up of rounds 7–8 ended its process at
    /// the first byte of PowerShell's background save, left a cut-off file, said "warmed", and
    /// every Windows PowerShell child of the run analysed the whole module path again. Half of a
    /// whole cache stands for that file here.
    ///
    /// RED (mutations: count a lookup whose save ended as the last one — no lookup that analysed
    /// nothing is named; leave a lookup's process as soon as it has analysed, without waiting for
    /// its save — no lookup ever finds the cache whole, and the completion fails).
    #[cfg(windows)]
    #[test]
    fn a_cache_cut_short_is_completed_and_only_a_lookup_that_analyses_nothing_proves_it() {
        let program = OsStr::new("powershell.exe");
        let shared = warmed_module_analysis_cache(program);
        let whole = std::fs::read(&shared).unwrap_or_else(|error| {
            panic!(
                "the shared cache {} is not there: {error}",
                shared.display()
            )
        });
        let hygiene = Hygiene::new();
        let root = hygiene.root().join("analysis");
        std::fs::create_dir_all(&root).unwrap();
        let cache = root.join("ModuleAnalysisCache");
        std::fs::write(&cache, &whole[..whole.len() / 2]).unwrap();

        let completed = complete_analysis_cache(program, &root, &cache)
            .unwrap_or_else(|why| panic!("the cut cache was not completed: {why}"));
        assert!(
            completed.starts_with("lookup 1 analysed for "),
            "the first lookup analysed what the cut file had lost: {completed}"
        );
        assert!(
            completed
                .rsplit(", ")
                .next()
                .is_some_and(|last| last.contains(" analysed nothing and took ")),
            "the last lookup, in a fresh process, analysed nothing: {completed}"
        );
        let again = complete_analysis_cache(program, &root, &cache)
            .unwrap_or_else(|why| panic!("the completed cache was not found whole: {why}"));
        assert!(
            again.starts_with("lookup 1 analysed nothing and took "),
            "the completed file is whole on disk: {again}"
        );
    }

    /// PIN — **a warm-up that cannot finish never fails a test, and leaves its edition cold**
    /// (review of round 7, item 2). A program that cannot be started is the cheapest of those
    /// outcomes to make here; the others take the same road (`Err` → recorded, not marked
    /// warmed). The child is still handed the cache path, the outcome is on record for the
    /// give-up message, and the next child of that edition tries again.
    ///
    /// RED (mutations: panic on a warm-up `Err`; mark the edition warmed whatever the outcome —
    /// the second child does not try again).
    #[test]
    fn a_warm_up_that_cannot_finish_leaves_the_edition_cold_and_the_test_running() {
        let program = OsStr::new(r"C:\folio-test-shell\missing\pwsh-not-here.exe");
        let attempts = || {
            WARM_UP
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .iter()
                .filter(|line| line.contains("pwsh-not-here.exe not warmed"))
                .count()
        };
        let before = attempts();
        let first = warmed_module_analysis_cache(program);
        assert_eq!(attempts(), before + 1, "the failed warm-up is on record");
        let second = warmed_module_analysis_cache(program);
        assert_eq!(first, second);
        assert_eq!(
            attempts(),
            before + 2,
            "the edition stayed cold, so it was tried again"
        );
    }

    /// RED (T-TEST-SHELL-HYGIENE) — **a location a test chooses itself must be inside its own
    /// directory.**
    ///
    /// MUTATION: accept every caller-chosen value in `Hygiene::prepare` and no panic comes.
    #[test]
    #[should_panic(expected = "a test's shell may not be started with HOME=")]
    fn a_home_outside_the_test_is_refused() {
        let hygiene = Hygiene::new();
        let outside = hygiene.root().parent().unwrap().to_path_buf();
        let _ = hygiene.prepare(PtyCommand::new("/bin/sh").env("HOME", outside));
    }

    /// RED (T-TEST-SHELL-HYGIENE) — **and one inside it is kept**: a test whose subject is the
    /// startup files puts them in its own `HOME`, and is not told to skip them.
    ///
    /// MUTATION: ignore `reads_startup_files` in `Hygiene::flagged` and `--norc` comes back.
    #[test]
    fn startup_files_a_test_wrote_into_its_own_home_are_read() {
        let hygiene = Hygiene::new().reading_startup_files();
        let home = hygiene.home();
        let zdotdir = hygiene.root().join("zdotdir");
        let (login, _) = hygiene.prepare(
            PtyCommand::new("/bin/bash")
                .arg("-l")
                .env("HOME", &home)
                .env("ZDOTDIR", &zdotdir),
        );
        assert_eq!(arguments(&login), ["-l"]);
        assert_eq!(value(&login, "HOME"), Some(home.into_os_string()));
        assert_eq!(value(&login, "ZDOTDIR"), Some(zdotdir.into_os_string()));
        let (powershell, _) =
            hygiene.prepare(PtyCommand::new("powershell.exe").arg("-Command").arg("1"));
        assert_eq!(
            arguments(&powershell)[0],
            "-NoProfile",
            "a profile is never a test's"
        );
    }

    /// RED (T-TEST-SHELL-HYGIENE) — **WSL is refused**, by its name, on every platform: its
    /// shell's home is the distribution's. Spelled as a Windows path on purpose: off Windows a
    /// backslash is a file-name character, and CI run 37221762304 admitted this spelling on
    /// macOS and Linux while refusing it on Windows.
    ///
    /// MUTATIONS: map `wsl` to `Family::Program` and no panic comes; name the program with
    /// `Path::file_stem` in `program_name` and no panic comes off Windows.
    #[test]
    #[should_panic(expected = "WSL runs a shell inside a distribution")]
    fn wsl_has_no_hygienic_form() {
        let _ = Family::of(OsStr::new(r"C:\Windows\System32\wsl.exe"));
    }

    /// RED (T-TEST-SHELL-HYGIENE) — **a program is named by its spelling, the same on every
    /// platform**: the last component under either separator, without its extension, in any
    /// case.
    ///
    /// MUTATIONS: name the program with `Path::file_stem` and the backslash rows fail off
    /// Windows; drop the lower-casing and the upper-case rows fail everywhere.
    #[test]
    fn a_program_is_named_the_same_on_every_platform() {
        for (spelled, name) in [
            (r"C:\Windows\System32\wsl.exe", "wsl"),
            ("/mnt/c/Windows/System32/WSL.EXE", "wsl"),
            (r"C:\Program Files\PowerShell\7\pwsh.exe", "pwsh"),
            ("/opt/microsoft/powershell/7/pwsh", "pwsh"),
            ("PowerShell.exe", "powershell"),
            (r"C:\WINDOWS\system32\CMD.EXE", "cmd"),
            ("/bin/zsh", "zsh"),
            ("bash", "bash"),
        ] {
            assert_eq!(
                program_name(OsStr::new(spelled)).as_deref(),
                Some(name),
                "{spelled}"
            );
        }
        assert_eq!(
            Family::of(OsStr::new(r"C:\Program Files\Git\bin\bash.exe")),
            Family::Posix(Posix::Bash)
        );
        assert_eq!(
            Family::of(OsStr::new(r"C:\WINDOWS\system32\CMD.EXE")),
            Family::Cmd
        );
    }

    /// RED (T-TEST-SHELL-HYGIENE review) — **a PowerShell switch is read in every spelling
    /// PowerShell reads it**: `/NoExit`, `--noexit`, `-NOEXIT` make a shell that draws a prompt,
    /// and `/NoProfile` is not given twice.
    ///
    /// MUTATION: strip only a leading `-` in `powershell_switches` and `/NoExit` reads as a
    /// one-shot whose gate is open.
    #[test]
    fn every_spelling_of_no_exit_is_an_interactive_powershell() {
        let hygiene = Hygiene::new();
        for spelled in ["/NoExit", "--noexit", "-NOEXIT"] {
            let (command, gate) = hygiene.prepare(
                PtyCommand::new("powershell.exe")
                    .arg(spelled)
                    .arg("/Command")
                    .arg("function global:prompt { 'P> ' }"),
            );
            assert!(
                matches!(gate, Gate::PowerShell { .. }),
                "{spelled} is a shell that draws a prompt"
            );
            assert!(
                arguments(&command)
                    .last()
                    .is_some_and(|script| script.starts_with("try {")),
                "{spelled}: the refusal is first in the script"
            );
        }
        let (command, _) = hygiene.prepare(
            PtyCommand::new("pwsh")
                .arg("/NoProfile")
                .arg("-Command")
                .arg("1"),
        );
        assert_eq!(arguments(&command), ["/NoProfile", "-Command", "1"]);
    }

    /// RED (T-TEST-SHELL-HYGIENE, merge with T-INTEGRATION-INJECT-3) — **a command line a test
    /// classified itself is taken as classified**: the genuine `-noe -c` row is not refused,
    /// the refusal goes where its startup text carries `HYGIENE`, a `-File` row's argv is left
    /// exactly as given yet still gated, a one-shot is untouched and ungated, and a missing
    /// `-NoProfile` is put first with the startup text's index moved past it.
    ///
    /// MUTATIONS: ignore the shape in `Hygiene::prepare` and `-noe` is refused as an
    /// abbreviation; drop the `flags` offset in `shaped_powershell_arguments` and the refusal
    /// lands in `-c` instead of its text.
    #[test]
    fn a_classified_command_line_is_taken_as_classified() {
        let shaped = |draws_a_prompt, startup_text, has_no_profile| {
            Hygiene::new().with_powershell_shape(PowerShellShape {
                draws_a_prompt,
                startup_text,
                has_no_profile,
            })
        };
        let hygiene = shaped(true, Some(3), true);
        let refusal = powershell_hygiene(&hygiene);
        let (command, gate) = hygiene.prepare(
            PtyCommand::new("powershell.exe")
                .arg("-NoProfile")
                .arg("-noe")
                .arg("-c")
                .arg(format!("{HYGIENE} Write-Output ready\r\nloader")),
        );
        assert_eq!(
            arguments(&command),
            [
                "-NoProfile".to_owned(),
                "-noe".to_owned(),
                "-c".to_owned(),
                format!("{refusal} Write-Output ready\r\nloader"),
            ]
        );
        assert!(matches!(gate, Gate::PowerShell { .. }));

        let hygiene = shaped(true, None, true);
        let row = ["-NoProfile", "-NoExit", "-File", "row.ps1"];
        let (command, gate) = hygiene.prepare(
            row.iter()
                .fold(PtyCommand::new("pwsh.exe"), |c, a| c.arg(a)),
        );
        assert_eq!(arguments(&command), row, "a -File row stays as written");
        assert!(
            matches!(gate, Gate::PowerShell { .. }),
            "and is still gated"
        );

        let hygiene = shaped(false, Some(2), true);
        let row = ["-NoProfile", "-Command", "Write-Output once"];
        let (command, gate) = hygiene.prepare(
            row.iter()
                .fold(PtyCommand::new("pwsh.exe"), |c, a| c.arg(a)),
        );
        assert_eq!(arguments(&command), row);
        assert!(matches!(gate, Gate::Open));

        let hygiene = shaped(true, Some(2), false);
        let refusal = powershell_hygiene(&hygiene);
        let (command, _) = hygiene.prepare(
            PtyCommand::new("powershell.exe")
                .arg("-noe")
                .arg("-c")
                .arg("Write-Output ready"),
        );
        assert_eq!(
            arguments(&command),
            [
                "-NoProfile".to_owned(),
                "-noe".to_owned(),
                "-c".to_owned(),
                format!("{refusal} Write-Output ready"),
            ]
        );
    }

    /// RED (T-TEST-SHELL-HYGIENE review) — **an abbreviated switch is refused, not guessed**:
    /// PowerShell reads `-noe` as `-NoExit`, and a helper that did not would open the gate on a
    /// shell that draws a prompt.
    ///
    /// MUTATION: drop the abbreviation check in `powershell_switches` and `-noe` reads as
    /// another switch, so no panic comes.
    #[test]
    #[should_panic(expected = "reads as an abbreviation of -noexit")]
    fn an_abbreviated_no_exit_is_refused() {
        let _ = Hygiene::new().prepare(
            PtyCommand::new("powershell.exe")
                .arg("-noe")
                .arg("-Command")
                .arg("1"),
        );
    }

    /// RED (T-TEST-SHELL-HYGIENE) — **off a pseudoconsole, the family's flags come first and the
    /// environment is the hygiene's.** Nothing is started.
    ///
    /// MUTATION: drop the `args` call in `Hygiene::command` and `-NoProfile` is gone.
    #[test]
    fn a_command_off_a_pseudoconsole_takes_the_same_rule() {
        let hygiene = Hygiene::new();
        let command = hygiene.command("powershell.exe", std::process::Command::new);
        let words: Vec<_> = command.get_args().collect();
        assert_eq!(words, ["-NoProfile"]);
        let home = command
            .get_envs()
            .find(|(key, _)| *key == "HOME")
            .and_then(|(_, value)| value)
            .expect("HOME is set");
        assert!(Path::new(home).starts_with(hygiene.root()));
    }

    fn cells(count: u16) -> NonZeroU16 {
        NonZeroU16::new(count).expect("a nonzero count")
    }

    /// The last-resort command a fake birth death retains, as a test's runtime holds it.
    fn fallback_a_test_made() -> BirthFallback {
        let mut pty = PtySession::fake_exited(Duration::ZERO, 23, b"", true);
        pty.take_birth_fallback()
            .expect("the fake retains its one last-resort command")
    }

    /// The variables `command` hands its child, every layer composed: each name with every value
    /// it is given (more than one would be a name set twice), and the names taken off an inherited
    /// environment.
    fn told(command: &PtyCommand, name: &str) -> (Vec<OsString>, bool) {
        let (environment, removed) = command.composed_environment();
        let named = |held: &OsStr| crate::same_environment_name(held, OsStr::new(name));
        (
            environment
                .iter()
                .filter(|(held, _)| named(held))
                .map(|(_, value)| value.clone())
                .collect(),
            removed.iter().any(|held| named(held)),
        )
    }

    /// RED (T-05-SESSION-REGISTRY, the note's case 12, `bt-pty`'s half) — **the last resort is told
    /// the replacement pane variables, not the dead child's**: the reservation's variables are laid
    /// over every layer of the kept command — its own, a profile's — a name it must not see is
    /// taken off, and a name the reservation does not own is untouched. The shared start both roads
    /// take (`spawn_through`), driven against a scripted `spawn`, so nothing is started.
    ///
    /// MUTATION (plant-05-05-P4): leave the kept command's environment as it was and the dead
    /// child's capability is what the scripted spawn is handed.
    #[test]
    fn the_last_resort_is_told_the_replacement_pane_variables() {
        let mut fallback = fallback_a_test_made();
        fallback.command = fallback
            .command
            .env("FOLIO_ATTENTION", "dead")
            .env("FOLIO_PANE", "1.1")
            .env("KEPT", "yes")
            .profile_env("FOLIO_ATTENTION", "profile's");
        let mut started = None;
        let _session = fallback
            .spawn_through(
                cells(80),
                cells(24),
                quiet(),
                "exited".to_owned(),
                vec![
                    (
                        OsString::from("FOLIO_ATTENTION"),
                        Some(OsString::from("born")),
                    ),
                    (
                        OsString::from("FOLIO_ENDPOINT"),
                        Some(OsString::from("pipe")),
                    ),
                    (OsString::from("FOLIO_PANE"), None),
                ],
                |command, _, _| {
                    started = Some(command);
                    Ok(PtySession::fake_exited(Duration::ZERO, 0, b"", false))
                },
            )
            .expect("the scripted spawn's answer");
        let command = started.expect("one spawn");
        assert_eq!(
            told(&command, "FOLIO_ATTENTION"),
            (vec![OsString::from("born")], false)
        );
        assert_eq!(
            told(&command, "FOLIO_ENDPOINT"),
            (vec![OsString::from("pipe")], false)
        );
        assert_eq!(
            told(&command, "FOLIO_PANE"),
            (Vec::new(), true),
            "a name the reservation says nothing for is taken off"
        );
        assert_eq!(
            told(&command, "KEPT"),
            (vec![OsString::from("yes")], false),
            "untouched"
        );
    }

    /// The reservation a scripted first spawn below is made under: a capability, an endpoint, and
    /// a pane name the child must not see.
    fn reserved() -> crate::PaneVariables {
        vec![
            (
                OsString::from("FOLIO_ATTENTION"),
                Some(OsString::from("reserved")),
            ),
            (
                OsString::from("FOLIO_ENDPOINT"),
                Some(OsString::from("endpoint")),
            ),
            (OsString::from("FOLIO_PANE"), None),
        ]
    }

    /// Every command the spawn door makes of one birth, the first `failures` of them refused.
    fn attempts_of(
        folio: &[(OsString, OsString)],
        profile: &[(OsString, OsString)],
        refresh: Option<crate::EnvironmentRefresh>,
        failures: usize,
    ) -> Vec<PtyCommand> {
        let mut attempts = Vec::new();
        let _ = PtySession::spawn_interactive_with(
            OsString::from("missing-shell.exe"),
            &[],
            folio,
            profile,
            refresh,
            PtySize::cells(cells(80), cells(24)),
            quiet(),
            None,
            &PtyRecording::none(),
            Some(&crate::last_resort_arguments),
            false,
            &reserved(),
            |command, _, _| {
                attempts.push(command);
                if attempts.len() <= failures {
                    Err(PtyError::Backend("refused by the test".into()))
                } else {
                    Ok(PtySession::fake_exited(Duration::ZERO, 0, b"", false))
                }
            },
        );
        attempts
    }

    /// RED (T-05-SESSION-REGISTRY fix round, review item 4) — **the stand-in for a shell that
    /// would not start is the same child, told the same reservation**: the immediate retry carries
    /// the reservation's capability and endpoint, keeps a name the reservation removes off, and
    /// none of the variables chosen for the program that failed.
    ///
    /// MUTATION (plant-05-05-P7): build the immediate retry without
    /// `told_by_its_reservation` — the retry is told no capability.
    #[test]
    fn the_immediate_stand_in_is_told_the_reservation() {
        let os = |name: &str, value: &str| (OsString::from(name), OsString::from(value));
        let attempts = attempts_of(&[os("FAILED_PROGRAM_ONLY", "1")], &[], None, 1);
        assert_eq!(attempts.len(), 2, "one attempt and its stand-in");
        for attempt in &attempts {
            assert_eq!(
                told(attempt, "FOLIO_ATTENTION"),
                (vec![OsString::from("reserved")], false)
            );
            assert_eq!(
                told(attempt, "FOLIO_ENDPOINT"),
                (vec![OsString::from("endpoint")], false)
            );
            assert_eq!(told(attempt, "FOLIO_PANE"), (Vec::new(), true));
        }
        assert_eq!(
            told(&attempts[1], "FAILED_PROGRAM_ONLY"),
            (Vec::new(), false),
            "the failed program's own variables stay with it"
        );
    }

    /// RED (T-05-SESSION-REGISTRY fix round, review item 5) — **the reservation's variables are the
    /// last word**, on both composition roads: over an account environment refreshed at the spawn,
    /// and over the inherited one, a profile — or the account, or this terminal's own layer —
    /// naming a reserved variable never reaches the child; on Windows a name spelled in another
    /// case is the same variable and is replaced too.
    ///
    /// MUTATION (plant-05-05-P8): apply the profile's layer after the reservation's in
    /// `PtyCommand::composed_environment` — the profile's capability reaches the child.
    #[test]
    fn a_profile_naming_a_reserved_variable_never_reaches_the_child() {
        let os = |name: &str, value: &str| (OsString::from(name), OsString::from(value));
        let spelled = if cfg!(windows) {
            "folio_attention"
        } else {
            "FOLIO_ATTENTION"
        };
        let profile = [
            os(spelled, "the profile's"),
            os("FOLIO_ENDPOINT", "the profile's"),
            os("FOLIO_PANE", "the profile's"),
        ];
        let folio = [os("FOLIO_ATTENTION", "an old child's")];
        let account = crate::EnvironmentRefresh::new(
            vec![
                os("FOLIO_ATTENTION", "the account's"),
                os("FOLIO_PANE", "the account's"),
            ],
            vec![os("FOLIO_ENDPOINT", "a launch's")],
        );
        for (road, refresh) in [("refreshed", Some(account)), ("inherited", None)] {
            let attempts = attempts_of(&folio, &profile, refresh, 0);
            let [attempt] = attempts.as_slice() else {
                panic!("{road}: one attempt, which started");
            };
            assert_eq!(
                told(attempt, "FOLIO_ATTENTION"),
                (vec![OsString::from("reserved")], false),
                "{road}"
            );
            assert_eq!(
                told(attempt, "FOLIO_ENDPOINT"),
                (vec![OsString::from("endpoint")], false),
                "{road}"
            );
            assert_eq!(told(attempt, "FOLIO_PANE"), (Vec::new(), true), "{road}");
        }
    }

    /// What the product's road answers `fallback`: `BirthFallback::last_resort_through`, which
    /// [`BirthFallback::spawn_last_resort`] is with `PtySession::spawn`, driven against a scripted
    /// `spawn` that must never be called — the road refuses a fallback a test made before it
    /// spawns anything. Nothing is started, whatever the road does.
    fn the_product_roads_answer(fallback: BirthFallback) -> Result<(), PtyError> {
        let mut spawned = false;
        let answer = fallback
            .last_resort_through(
                cells(80),
                cells(24),
                quiet(),
                "exited".to_owned(),
                Vec::new(),
                |_, _, _| {
                    spawned = true;
                    Ok(PtySession::fake_exited(Duration::ZERO, 0, b"", false))
                },
            )
            .map(drop);
        assert!(
            !spawned,
            "the product's road spawned a fallback a test made: {answer:?}"
        );
        answer
    }

    /// RED (plan row 174, ruling R3) — **a birth fallback a test made is refused by the product's
    /// road**: [`BirthFallback::spawn_last_resort`] answers it with the door's name before it
    /// spawns anything, so a test's reaper (or a test that skipped the door) lands a refusal
    /// instead of the account's own shell. Nothing is started here.
    ///
    /// MUTATION: `refused_outside_the_door` answering `None`, or `fake_exited` retaining its
    /// command with `made_for_a_test: false` — no refusal (`plant-174-marker-not-read.py`); the
    /// refusal dropped from `last_resort_through`, or moved after its spawn — the scripted spawn
    /// is called (`plant-174-refusal-after-spawn.py`).
    #[test]
    fn a_birth_fallback_made_for_a_test_is_refused_outside_the_door() {
        let answer = the_product_roads_answer(fallback_a_test_made());
        assert!(
            matches!(
                &answer,
                Err(PtyError::Backend(said)) if said == crate::BIRTH_FALLBACK_OUTSIDE_THE_DOOR
            ),
            "{answer:?}"
        );
    }

    /// RED (plan row 174, L2) — **a shell the door started retains a fallback only the door
    /// starts**: the last-resort command `spawn_interactive_with` retains beside the door's
    /// attempt never went through the rule, so the door marks it and the product's road refuses
    /// it. A quiet shell (`cmd /D`; `cat` elsewhere), born at once.
    ///
    /// MUTATION: drop `session.mark_birth_fallback_for_a_test()` from `TestShell::through` — the
    /// retained command is the product's to start (`plant-174-marker-not-read.py` covers the read).
    #[test]
    fn a_shell_the_door_started_retains_a_fallback_only_the_door_starts() {
        let (program, arguments): (&str, Vec<OsString>) = if cfg!(windows) {
            ("cmd.exe", vec![OsString::from("/D")])
        } else {
            ("/bin/cat", Vec::new())
        };
        let mut shell = TestShell::spawn_shell_in(
            Hygiene::new(),
            program,
            &arguments,
            &crate::last_resort_arguments,
            &[],
            PtySize::cells(cells(40), cells(4)),
            None,
        )
        .expect("a quiet shell through the door");
        let fallback = shell
            .session_mut()
            .take_birth_fallback()
            .expect("a program other than the last resort retains it");
        assert!(
            the_product_roads_answer(fallback).is_err(),
            "the door's retained fallback is refused by the product's road"
        );
    }

    /// RED (plan row 174, ruling R2) — **a birth fallback through the door starts under the rule
    /// and waits for nothing**: the retained command, its size and its record are the product's
    /// (`BirthFallback::spawn_through`), the command rewritten by a never-typed [`Hygiene`] —
    /// `-NoProfile`, the account's folders this directory's, and a PowerShell's module analysis
    /// cache its own cold one rather than the shared warm-up. Nothing is started.
    ///
    /// MUTATION: hand `birth_fallback_through`'s spawn the command unprepared — no `HOME` of the
    /// test's (`plant-174-hygiene-skipped.py`); drop `.never_typed()` from the door, or
    /// `never_typed`'s arm in `environment` — the door's hygiene owes a warm-up, its cache the
    /// shared warmed one.
    #[test]
    fn a_birth_fallback_through_the_door_starts_under_the_rule_and_waits_for_nothing() {
        let mut started = None;
        let (mut session, hygiene) = birth_fallback_through(
            fallback_a_test_made(),
            cells(57),
            cells(9),
            quiet(),
            "exited at birth".to_owned(),
            Vec::new(),
            |command, size, _| {
                started = Some((command, size));
                Ok(PtySession::fake_exited(Duration::ZERO, 0, b"", false))
            },
        )
        .expect("the scripted spawn's answer is the door's");
        assert!(
            hygiene.never_typed,
            "the door's hygiene is a never-typed one: no proof to wait for, no warm-up"
        );
        let record = session
            .take_shell_fallback()
            .expect("the door's session carries the product's fallback record");
        assert_eq!(
            (record.started, record.error.as_str()),
            (crate::LAST_RESORT_SHELL, "exited at birth")
        );
        drop(session);
        let (command, size) = started.expect("the door made its one spawn");
        assert_eq!(command.program, OsString::from(crate::LAST_RESORT_SHELL));
        assert_eq!((size.columns, size.rows), (cells(57), cells(9)));
        let home = value(&command, "HOME").expect("HOME is the test's");
        assert!(Path::new(&home).starts_with(hygiene.root()), "{home:?}");
        if cfg!(windows) {
            let words = arguments(&command);
            assert!(
                words.iter().any(|word| word == "-NoProfile")
                    && words.iter().any(|word| word == "-NoLogo"),
                "{words:?}"
            );
            let data = value(&command, "APPDATA").expect("APPDATA is the test's");
            assert!(Path::new(&data).starts_with(hygiene.root()), "{data:?}");
            assert_eq!(
                value(&command, MODULE_ANALYSIS_CACHE).map(PathBuf::from),
                Some(hygiene.root().join("ModuleAnalysisCache")),
                "a shell nobody types into owes no warm-up"
            );
        }
    }
}
