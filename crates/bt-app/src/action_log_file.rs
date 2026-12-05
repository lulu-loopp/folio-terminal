//! **The agent action log's store: one line per tool call, in a file the person can read** (L2,
//! `docs/plans/roadmap-0.5-2026-09-27.md`; C6, `docs/plans/design/folio-mcp-and-connectors-2026-11-30.md`
//! §3, "one log line per action" and "when the log cannot be written"; RS §4.4; 0.5.0
//! T-05-ROUTE-ENVELOPE-LOG).
//!
//! The face (`bt_workbench::tool_face`) decides what a line says and when it is completed; this
//! module keeps the lines. They live in the data folder as [`ACTION_LOG_FILE_NAME`], one line per
//! call, and the person reads them there (a Settings ▸ Agents row later, ticket 26;
//! `diagnostics.log` names the file once a run).
//!
//! - **One writer per data folder.** The writer holds [`ACTION_LOG_LOCK_NAME`] exclusively for as
//!   long as it runs; a second writer of the same folder — another Folio, a second log opened by
//!   mistake — refuses every reservation until it can hold the folder itself. So the budget check,
//!   the rotation and the lines are one writer's, never interleaved.
//! - **Reserved before the call reaches the face, with its room in the log itself**
//!   ([`ActionLogFile::reserve_line`]; the owner's packet Q11, *assumed*: its recommendation, the
//!   tickets' default, written into MCN §3): the writer **lengthens the log by the line's room** —
//!   [`ROOM_PER_LINE`] bytes of [`ROOM_FILLER`] after the last line, written and synced — before it
//!   hands the slot out, so the bytes the line will take already belong to the file that takes
//!   them, and the line later overwrites them in place: whatever the disk's allocation unit, the
//!   line needs nothing the disk has not granted. When one more line's room could take the file
//!   past its budget, the room of every line out is first written into the next file
//!   ([`ACTION_LOG_NEXT_NAME`]), and only then does the current file become the older one and the
//!   next the current — that rename is the rotation's last step; refused, the writer goes on in
//!   the next file and names it before its next reservation. When it cannot — the folder held by
//!   another writer, the folder or a file not writable, the disk full, more lines out than
//!   [`PENDING_LINES_LIMIT`] or than one file's budget has room for (the lower: 2,335 at the
//!   product's budget), more reservations waiting for the writer than [`ACTION_LOG_ORDERS`] — the
//!   reservation is refused, and the transport hands the face the refusal (`ToolFace::call`):
//!   nothing runs. "Logged" means accepted into the file, not durable across a power loss. The
//!   room of the lines out shows as empty lines at the end of the file while they are out.
//! - **Completed once, by the face's guard** — the one reservation's one settlement: the slot this
//!   store hands out is a [`LogSlot`] whose completion is this store's sink, and the face holds it
//!   in its settlement guard (`ReservedAction`), which settles it exactly once, an unwind
//!   included; the store adds no reservation of its own. At completion the line takes the first of
//!   the room: the record with how long the call took after it (` ms=<n>`, from its reservation to
//!   its completion), **whole or not at all** — a write that fails part way is put back to room,
//!   so the file keeps a line boundary, and if even that fails the next line begins on a line of
//!   its own; then what the line did not use goes back to the disk. A slot number completed a
//!   second time, or never reserved, writes nothing. A slot let go without completion — its call
//!   never reached the face — writes nothing, and its room is taken back at the writer's next
//!   reservation (each slot's [`SlotLife`] says whether it is out). Every record that could not be
//!   written whole is counted, and the next line written says how many (`lost=<n>`, MCN §3's
//!   record that could not be completed after its effect), once — a notice that went down whole
//!   before its record failed has said them.
//! - **A writer that ends without its lines** — its thread gone while slots were out, the process
//!   ended with them — leaves their room at the end of the file. The folder's next writer, holding
//!   the folder and before it reserves anything ([`ActionLogWriter::take_the_log_over`]):
//!   finishes or undoes a rotation that was left part way, so exactly one file holds the room of
//!   the lines that were out (the next one when the current name is missing, the current one when
//!   both are there); gives the older file's room back uncounted; and counts each line's room it
//!   finds in the current file as a record lost (a call that may have run is never left out),
//!   **writing the `lost=<n>` line there and then**, over that room, synced, before it gives the
//!   room back — so the count stands in the log even if that writer never writes a line; not
//!   written, nothing is changed and the next reservation tries again. A file ending in a fragment
//!   begins the next line on a line of its own. A writer that ends normally gives every room back
//!   first, so it leaves nothing to count. **The count is exact** but for two cases: a writer gone
//!   in the middle of a line's write, whose record is counted with the rest (it was not written
//!   whole); and room the disk would neither shrink nor overwrite with slack, at most one record
//!   per such double failure. Room a line did not use, when the file will not shrink, is made
//!   [`ROOM_SLACK`], which no later writer counts.
//! - **The reader's contract** (Settings ▸ Agents, ticket 26): a line is a record or a `lost=`
//!   notice; lines that are empty or only spaces are room and slack, to be skipped; and records
//!   are written over room, **in place, before the file's physical end** — a reader that follows
//!   the file must read again from the end of the last whole line it read, not from the end of
//!   the file.
//! - **Bounded, the oldest evicted first** ([`ACTION_LOG_FILE_BYTES`]): each file stays within its
//!   budget — its lines and the room of the lines out — the full one becoming
//!   [`ACTION_LOG_OLDER_NAME`] and replacing the one before it, so the log never holds more than
//!   two budgets, and what goes is always the oldest complete lines. A line is written only once
//!   complete, so nothing evicted was waiting for its outcome.
//! - **What a line holds is the face's** (`bt_workbench::tool_face::action_log`): typed fields
//!   only — never an argument, a result or a secret. This store adds nothing but the duration and
//!   the count of lost lines.
//! - **Removed by `--uninstall-cleanup --purge`** with the data folder, and by no ordinary
//!   uninstall (RS §4; MCN §9): the inventory's data rows name this writer's writes. An update's
//!   trial does not hold it back: like `diagnostics.log` it is an account, not state a later run
//!   reads (`update_trial`'s F-7 exemption).
//!
//! **Its thread** is a worker of its own, `folio-action-log`, below normal, so no file is touched
//! on the window thread: the window thread's half only hands orders over and never waits — a
//! reservation is answered on the worker, through the answer it was given, and a completion is an
//! order handed over. The queue takes every completion (one per slot handed out, so they are
//! bounded by [`PENDING_LINES_LIMIT`]); only reservations are counted against
//! [`ACTION_LOG_ORDERS`]. Nothing here is a `Drop` that hands an order over.

use std::collections::HashMap;
use std::fs::{File, OpenOptions, TryLockError};
use std::io::{self, Read as _, Seek as _, SeekFrom, Write as _};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Weak};
use std::thread::JoinHandle;
use std::time::Instant;

use bt_platform::admission::WorkerCtx;
use bt_workbench::tool_face::action_log::{ACTION_RECORD_BOUND, LogSlot, LogUnavailable};

/// The log's file in the data folder.
pub(crate) const ACTION_LOG_FILE_NAME: &str = "agent-actions.log";

/// The file the log's older half is kept in, once the current one is full.
pub(crate) const ACTION_LOG_OLDER_NAME: &str = "agent-actions.1.log";

/// **The file the writer holds the folder by**, exclusively, for as long as it runs.
pub(crate) const ACTION_LOG_LOCK_NAME: &str = "agent-actions.lock";

/// **The next file, while a rotation makes it**: the room of every line out, written and synced
/// before it becomes the current file. One left by a writer that ended part way is removed.
pub(crate) const ACTION_LOG_NEXT_NAME: &str = "agent-actions.next.log";

/// **The byte budget of one file** — the log holds at most two of them, about 5,000 lines of
/// calls in each at their usual length.
pub(crate) const ACTION_LOG_FILE_BYTES: u64 = 1024 * 1024;

/// **The most lines reserved and not yet completed** — calls waiting on a person or a server. Past
/// it, or past the lines one file's budget has room for — [`ACTION_LOG_FILE_BYTES`] /
/// [`ROOM_PER_LINE`], 2,335, since the room of every line out stays in the current file; the lower
/// of the two is the bound — a reservation is refused: the bound reached with nothing evictable
/// (MCN §3).
pub(crate) const PENDING_LINES_LIMIT: usize = 4_096;

/// **How many reservations may wait for the writer** before the next is refused: the writer
/// stalled.
const ACTION_LOG_ORDERS: usize = 256;

/// The longest lost-lines notice, its line break included (`<seconds> lost=<count>`).
const LOST_NOTICE_BOUND: usize = 64;

/// **The room one reserved line holds in the log**, in bytes: the most one write can put down —
/// the record with its duration, a lost-lines notice before it, and the line break a torn tail
/// needs.
pub(crate) const ROOM_PER_LINE: u64 = (ACTION_RECORD_BOUND + LOST_NOTICE_BOUND + 1) as u64;

/// **What a line's room is made of** until the line takes it: line breaks, so a reader sees empty
/// lines, and the end of the last line is the last byte that is not one.
pub(crate) const ROOM_FILLER: u8 = b'\n';

/// **What room no line holds any more is made of** when the file will not shrink — after the room
/// of the lines out, at the file's very end: spaces, so a reader sees a line of spaces, and a
/// writer taking the folder over tells it from room that was out and does not count it.
pub(crate) const ROOM_SLACK: u8 = b' ';

/// **A slot's life**: held by the slot until its line is handed over, then by the order that hands
/// it — so the writer, holding only its weak half, tells a slot still out or whose line is on its
/// way from one let go uncompleted.
type SlotLife = Arc<()>;

/// The answer a reservation is given, called once on the writer's thread with the slot's number
/// and life.
type SlotAnswer = Box<dyn FnOnce(Result<(u64, SlotLife), LogUnavailable>) + Send>;

/// One order for the writer.
enum LogOrder {
    Reserve(SlotAnswer),
    Settle {
        slot: u64,
        line: String,
        /// Kept until the writer has taken the line.
        life: SlotLife,
    },
}

/// **The writer's bounds**: one file's byte budget, and the most lines open at once.
#[derive(Clone, Copy, Debug)]
struct LogBounds {
    file_bytes: u64,
    pending_lines: usize,
}

/// **The log, as the rest of the process holds it**: where orders go, and how many reservations
/// wait for the writer. Every method returns at once.
pub(crate) struct ActionLogFile {
    orders: Sender<LogOrder>,
    queued: Arc<AtomicUsize>,
}

impl ActionLogFile {
    /// **The log of the data folder `folder`, its writer started.**
    ///
    /// # Errors
    ///
    /// The system's refusal of the writer's thread: then there is no log, and every call is
    /// refused for want of one.
    #[allow(
        dead_code,
        reason = "T-05-MCP-PANE-TOOLS until 2027-01-31: Folio's side of the tool endpoint (ticket 24) opens the log beside the tool face and reserves each call's line"
    )]
    pub(crate) fn start(folder: PathBuf) -> io::Result<Self> {
        let bounds = LogBounds {
            file_bytes: ACTION_LOG_FILE_BYTES,
            pending_lines: PENDING_LINES_LIMIT,
        };
        Self::start_on_disk(folder, bounds, SystemDisk).map(|(log, _)| log)
    }

    /// [`Self::start`], with the writer's thread: for a test that must see the folder's files
    /// closed (join it once the log and its slots are let go).
    #[cfg(test)]
    pub(crate) fn start_joinable(folder: PathBuf) -> io::Result<(Self, JoinHandle<()>)> {
        let bounds = LogBounds {
            file_bytes: ACTION_LOG_FILE_BYTES,
            pending_lines: PENDING_LINES_LIMIT,
        };
        Self::start_on_disk(folder, bounds, SystemDisk)
    }

    /// [`Self::start`], within `bounds`, reaching its files through `disk`; with the writer's
    /// thread, which ends once the log and every slot it handed out are let go.
    fn start_on_disk<D: ActionLogDisk>(
        folder: PathBuf,
        bounds: LogBounds,
        disk: D,
    ) -> io::Result<(Self, JoinHandle<()>)> {
        let (orders, taken) = channel();
        let queued = Arc::new(AtomicUsize::new(0));
        let writer = ActionLogWriter {
            folder,
            bounds,
            disk,
            held: None,
            issued: 0,
            pending: HashMap::new(),
            unwritten: 0,
            tail_torn: false,
            queued: Arc::clone(&queued),
            fault_noted: false,
            said_where: false,
        };
        let thread = bt_platform::spawn_at_priority(
            "folio-action-log",
            bt_platform::ThreadPriority::BelowNormal,
            move |ctx| writer.serve(ctx, &taken),
        )?;
        Ok((Self { orders, queued }, thread))
    }

    /// **Reserve one line for a call that has not reached the face yet**: `answer` is called once,
    /// on the writer's thread, with the slot — its room held in the log, completed through this
    /// log, and its room taken back if it is let go uncompleted — or with the refusal when the log
    /// cannot take a line. Returns at once.
    ///
    /// # Errors
    ///
    /// [`ACTION_LOG_ORDERS`] reservations already wait for the writer, or the writer has gone:
    /// refused now, and `answer` is never called.
    #[allow(
        dead_code,
        reason = "T-05-MCP-PANE-TOOLS until 2027-01-31: Folio's side of the tool endpoint (ticket 24) reserves each call's line before it hands the call to the face"
    )]
    pub(crate) fn reserve_line(
        &self,
        answer: impl FnOnce(Result<LogSlot, LogUnavailable>) + Send + 'static,
    ) -> Result<(), LogUnavailable> {
        if self.queued.fetch_add(1, Ordering::AcqRel) >= ACTION_LOG_ORDERS {
            self.queued.fetch_sub(1, Ordering::AcqRel);
            return Err(LogUnavailable);
        }
        let orders = self.orders.clone();
        let order = LogOrder::Reserve(Box::new(
            move |reserved: Result<(u64, SlotLife), LogUnavailable>| {
                answer(reserved.map(|(slot, life)| line_slot(orders, slot, life)));
            },
        ));
        self.orders.send(order).map_err(|_| {
            self.queued.fetch_sub(1, Ordering::AcqRel);
            LogUnavailable
        })
    }
}

/// **Slot `slot` as the face holds it**: its completion hands the line, and the slot's life with
/// it, to the writer without waiting — it never panics, since it may run while a panic unwinds. A
/// completion that cannot be handed over — the writer's thread has ended, which it does on its own
/// only by a panic — has nobody to take it in this writer; its room stays at the end of the file,
/// and the folder's next writer counts it lost.
fn line_slot(orders: Sender<LogOrder>, slot: u64, life: SlotLife) -> LogSlot {
    LogSlot::new(slot, move |line| {
        let _ = orders.send(LogOrder::Settle { slot, line, life });
    })
}

/// **How the writer reaches its files**: the disk ([`SystemDisk`]), or a test's disk that fails
/// on cue.
trait ActionLogDisk: Send + 'static {
    type File: ActionLogFileOps + Send;

    /// **The file at `path`**, created if missing, opened to read and write: the writer reads the
    /// end of a log it takes over, and writes lines into room it made before.
    fn open_log_file(&mut self, path: &Path) -> io::Result<Self::File>;

    /// **`from` given the name `to`**, replacing a file of that name — a rotation's step, a wait
    /// for the disk, so a worker's.
    fn rename_file(&mut self, worker: &WorkerCtx, from: &Path, to: &Path) -> io::Result<()>;
}

/// **One of the writer's files, as the writer writes it.**
trait ActionLogFileOps {
    /// Its length now, in bytes.
    fn bytes_now(&mut self) -> io::Result<u64>;

    /// **One write at `offset`**, of some prefix of `bytes`: how many it took.
    fn write_at(&mut self, offset: u64, bytes: &[u8]) -> io::Result<usize>;

    /// **One read at `offset`**, into some prefix of `into`: how many it read.
    fn read_at(&mut self, offset: u64, into: &mut [u8]) -> io::Result<usize>;

    /// Cut to its first `length` bytes.
    fn cut_back_to(&mut self, length: u64) -> io::Result<()>;

    /// Its data on the disk — a wait for the disk, so a worker's.
    fn sync_to_disk(&mut self, worker: &WorkerCtx) -> io::Result<()>;

    /// **Whether this handle now holds the file exclusively** — until it is closed — or another
    /// does.
    fn hold_exclusively(&mut self) -> io::Result<bool>;
}

/// The disk itself.
struct SystemDisk;

impl ActionLogDisk for SystemDisk {
    type File = File;

    fn open_log_file(&mut self, path: &Path) -> io::Result<File> {
        OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .truncate(false)
            .open(path)
    }

    fn rename_file(&mut self, _worker: &WorkerCtx, from: &Path, to: &Path) -> io::Result<()> {
        std::fs::rename(from, to)
    }
}

impl ActionLogFileOps for File {
    fn bytes_now(&mut self) -> io::Result<u64> {
        Ok(self.metadata()?.len())
    }

    fn write_at(&mut self, offset: u64, bytes: &[u8]) -> io::Result<usize> {
        self.seek(SeekFrom::Start(offset))?;
        self.write(bytes)
    }

    fn read_at(&mut self, offset: u64, into: &mut [u8]) -> io::Result<usize> {
        self.seek(SeekFrom::Start(offset))?;
        self.read(into)
    }

    fn cut_back_to(&mut self, length: u64) -> io::Result<()> {
        self.set_len(length)
    }

    fn sync_to_disk(&mut self, _worker: &WorkerCtx) -> io::Result<()> {
        self.sync_data()
    }

    fn hold_exclusively(&mut self) -> io::Result<bool> {
        match self.try_lock() {
            Ok(()) => Ok(true),
            Err(TryLockError::WouldBlock) => Ok(false),
            Err(TryLockError::Error(error)) => Err(error),
        }
    }
}

/// **`bytes` at `offset` of `file`, whole**: or how many went down before the write failed, and
/// why.
fn write_all_at(
    file: &mut impl ActionLogFileOps,
    offset: u64,
    bytes: &[u8],
) -> Result<(), (usize, io::Error)> {
    let mut written = 0;
    while written < bytes.len() {
        match file.write_at(offset + written as u64, &bytes[written..]) {
            Ok(0) => return Err((written, io::Error::from(io::ErrorKind::WriteZero))),
            Ok(taken) => written += taken,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err((written, error)),
        }
    }
    Ok(())
}

/// **`into` filled from `offset` of `file`.**
fn read_all_at(file: &mut impl ActionLogFileOps, offset: u64, into: &mut [u8]) -> io::Result<()> {
    let mut read = 0;
    while read < into.len() {
        match file.read_at(offset + read as u64, &mut into[read..]) {
            Ok(0) => return Err(io::Error::from(io::ErrorKind::UnexpectedEof)),
            Ok(taken) => read += taken,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

/// `length` bytes of `byte`.
fn run_of(byte: u8, length: u64) -> io::Result<Vec<u8>> {
    Ok(vec![
        byte;
        usize::try_from(length).map_err(io::Error::other)?
    ])
}

/// **A line that did not go down whole**: why, and what of it stands in the file — its first
/// `kept` bytes, of which the first `filled` were put back to room.
struct WriteFault {
    error: io::Error,
    kept: usize,
    filled: usize,
}

impl WriteFault {
    /// **How many whole lines of `text` stand in the file**: each one written to its line break
    /// and not put back to room.
    fn whole_lines(&self, text: &[u8]) -> usize {
        let mut start = 0;
        let mut whole = 0;
        for (at, byte) in text[..self.kept].iter().enumerate() {
            if *byte == b'\n' {
                if start >= self.filled && at > start {
                    whole += 1;
                }
                start = at + 1;
            }
        }
        whole
    }

    /// **The bytes of `text` that stand in the file**, room put back included: what the file's
    /// lines now end after.
    fn standing(&self) -> u64 {
        if self.kept > self.filled {
            self.kept as u64
        } else {
            0
        }
    }

    /// **The file now ends in a fragment**: what stands of `text` does not end at a line break.
    fn torn(&self, text: &[u8]) -> bool {
        self.kept > self.filled && text[self.kept - 1] != b'\n'
    }
}

/// **`text` into the room at `offset` of `file`, whole or not at all**: a write that fails part
/// way puts the bytes it wrote back to room, so the file keeps its last line boundary; the fault
/// says what of it still stands when even that fails.
fn write_line_whole(
    file: &mut impl ActionLogFileOps,
    offset: u64,
    text: &[u8],
) -> Result<(), WriteFault> {
    match write_all_at(file, offset, text) {
        Ok(()) => Ok(()),
        Err((kept, error)) => {
            let filled = match write_all_at(file, offset, &vec![ROOM_FILLER; kept]) {
                Ok(()) => kept,
                Err((filled, _)) => filled,
            };
            Err(WriteFault {
                error,
                kept,
                filled,
            })
        }
    }
}

/// **The end of a log as a writer finds it**: where its last line ends, whether the file ends in
/// a fragment instead, how many bytes of room — lines that were out — follow the last line, and
/// how many bytes of slack follow those.
struct LogTail {
    end: u64,
    torn: bool,
    room: u64,
}

/// **Read the end of `file`**, back from its last byte: past the slack, past the room, to the
/// last byte that is neither.
fn log_tail(file: &mut impl ActionLogFileOps) -> io::Result<LogTail> {
    let length = file.bytes_now()?;
    let mut chunk = [0_u8; 4096];
    let mut before = length;
    // The slack first (`None` until the first byte that is not slack), then the room.
    let mut room_from: Option<u64> = None;
    while before > 0 {
        let from = before.saturating_sub(chunk.len() as u64);
        let read = &mut chunk[..usize::try_from(before - from).map_err(io::Error::other)?];
        read_all_at(file, from, read)?;
        for (at, byte) in read.iter().enumerate().rev() {
            let at = from + at as u64;
            let room_end = match room_from {
                Some(room_end) => room_end,
                None if *byte == ROOM_SLACK => continue,
                None => *room_from.insert(at + 1),
            };
            if *byte == ROOM_FILLER {
                continue;
            }
            // `at` is the last byte of the last line, or of a fragment.
            return Ok(if at + 1 == room_end {
                LogTail {
                    end: room_end,
                    torn: true,
                    room: 0,
                }
            } else {
                LogTail {
                    end: at + 2,
                    torn: false,
                    room: room_end - at - 2,
                }
            });
        }
        before = from;
    }
    Ok(LogTail {
        end: 0,
        torn: false,
        room: room_from.unwrap_or(0),
    })
}

/// **The folder, held**: the lock file this writer holds it by — kept open, never read, since the
/// hold ends when it closes — and the current log: its lines end at `end`, the room of the
/// `room_lines` lines out follows them up to `room_end`, and slack up to the file's end.
/// `next_unnamed`: the file is the next one a rotation made, which has not taken the log's name
/// yet.
struct HeldFolder<F> {
    _lock: F,
    log: F,
    end: u64,
    room_end: u64,
    room_lines: usize,
    next_unnamed: bool,
}

/// **The writer**, on its own thread: the folder it holds, the slots it handed out and when, and
/// the lines it could not write.
struct ActionLogWriter<D: ActionLogDisk> {
    folder: PathBuf,
    bounds: LogBounds,
    disk: D,
    held: Option<HeldFolder<D::File>>,
    issued: u64,
    /// Each slot out: when it was reserved, and its life's weak half.
    pending: HashMap<u64, (Instant, Weak<()>)>,
    /// Records this writer could not write whole and has not said yet.
    unwritten: u64,
    /// The current file may end in a fragment: the next line begins on a line of its own.
    tail_torn: bool,
    /// Reservations handed over and not yet taken, counted by the window thread's half.
    queued: Arc<AtomicUsize>,
    /// The log's fault has been said in `diagnostics.log` and not yet its recovery.
    fault_noted: bool,
    /// `diagnostics.log` has named the file this run.
    said_where: bool,
}

impl<D: ActionLogDisk> ActionLogWriter<D> {
    /// **The writer's whole body**: each order in the order it was handed over, until every
    /// holder of the log has let it go — then every room is given back, so a writer that ends
    /// normally leaves nothing for the next to count.
    fn serve(mut self, ctx: &WorkerCtx, taken: &Receiver<LogOrder>) {
        while let Ok(order) = taken.recv() {
            match order {
                LogOrder::Reserve(answer) => {
                    self.queued.fetch_sub(1, Ordering::AcqRel);
                    answer(self.reserve(ctx));
                }
                LogOrder::Settle { slot, line, life } => {
                    self.settle(ctx, slot, &line);
                    drop(life);
                }
            }
        }
        let _ = self.hold_room(ctx, 0);
    }

    /// **A slot's number and life**, once the folder is held and the line's room is in the log —
    /// or the refusal. The slots let go uncompleted give their room back first.
    fn reserve(&mut self, ctx: &WorkerCtx) -> Result<(u64, SlotLife), LogUnavailable> {
        self.pending.retain(|_, (_, life)| life.strong_count() > 0);
        let lines = self.pending.len() + 1;
        if lines > self.bounds.pending_lines
            || lines as u64 * ROOM_PER_LINE > self.bounds.file_bytes
        {
            return Err(LogUnavailable);
        }
        match self
            .hold_folder(ctx)
            .and_then(|()| self.name_the_next(ctx))
            .and_then(|()| self.room_for(ctx, lines))
        {
            Ok(()) => {
                self.recovered();
                self.issued += 1;
                let life = SlotLife::default();
                self.pending
                    .insert(self.issued, (Instant::now(), Arc::downgrade(&life)));
                Ok((self.issued, life))
            }
            Err(error) => {
                self.failed(&error);
                Err(LogUnavailable)
            }
        }
    }

    /// **Slot `slot`'s line, with its duration**, put down whole in the room it held; nothing for
    /// a slot not reserved or completed before. What the line did not use goes back to the disk.
    fn settle(&mut self, ctx: &WorkerCtx, slot: u64, line: &str) {
        let Some((reserved, _)) = self.pending.remove(&slot) else {
            return;
        };
        let took = reserved.elapsed().as_millis();
        let lost = self.unwritten;
        let mut text = String::with_capacity(line.len() + LOST_NOTICE_BOUND + 16);
        if self.tail_torn {
            text.push('\n');
        }
        if lost > 0 {
            text.push_str(&lost_records_line(lost));
            text.push('\n');
        }
        text.push_str(line);
        text.push_str(" ms=");
        text.push_str(&took.to_string());
        text.push('\n');
        match self.append_action_record(text.as_bytes()) {
            Ok(()) => {
                self.unwritten = 0;
                self.tail_torn = false;
                self.recovered();
            }
            Err(fault) => {
                // The notice is the only line before the record; standing whole, it has said them.
                let said = if lost > 0 && fault.whole_lines(text.as_bytes()) > 0 {
                    lost
                } else {
                    0
                };
                self.unwritten = lost - said + 1;
                if fault.standing() > 0 {
                    self.tail_torn = fault.torn(text.as_bytes());
                }
                self.failed(&fault.error);
            }
        }
        let _ = self.hold_room(ctx, self.pending.len());
    }

    /// **The folder held by this writer**: made, its lock file held exclusively — refused while
    /// another writer holds it — then taken over ([`Self::take_the_log_over`]). Held once, for the
    /// writer's life.
    fn hold_folder(&mut self, ctx: &WorkerCtx) -> io::Result<()> {
        if self.held.is_some() {
            return Ok(());
        }
        std::fs::create_dir_all(&self.folder)?;
        let mut lock = self
            .disk
            .open_log_file(&self.folder.join(ACTION_LOG_LOCK_NAME))?;
        if !lock.hold_exclusively()? {
            return Err(io::Error::new(
                io::ErrorKind::ResourceBusy,
                "another writer holds the agent action log's folder",
            ));
        }
        let (log, tail) = self.take_the_log_over(ctx)?;
        self.tail_torn = tail.torn;
        self.held = Some(HeldFolder {
            _lock: lock,
            log,
            end: tail.end,
            room_end: tail.end,
            room_lines: 0,
            next_unnamed: false,
        });
        self.say_where();
        Ok(())
    }

    /// **The log as the writer before left it, made this writer's** — under the folder's lock,
    /// before any line is reserved:
    ///
    /// 1. **A rotation it left part way is finished or undone**: with no current file and a next
    ///    one, the next one — the room of every line that was out — takes the current name; with
    ///    both, the next one was never the log, and is removed. So exactly one file holds the
    ///    room of the lines that were out.
    /// 2. **The older file's room and slack go back to the disk**, never counted: its lines were
    ///    out in the next file too.
    /// 3. **The room the lines out left in the current file is said**: each line's room counted
    ///    as a record lost, in a `lost=<n>` line written over that room and synced, the rest of
    ///    the room made slack — and only then cut back. Not written, nothing is changed, and the
    ///    folder is not held: the next reservation tries again, so the count is never dropped.
    fn take_the_log_over(&mut self, ctx: &WorkerCtx) -> io::Result<(D::File, LogTail)> {
        let current = self.folder.join(ACTION_LOG_FILE_NAME);
        let next = self.folder.join(ACTION_LOG_NEXT_NAME);
        if next.exists() {
            if current.exists() {
                std::fs::remove_file(&next)?;
            } else {
                self.disk.rename_file(ctx, &next, &current)?;
            }
        }
        let older = self.folder.join(ACTION_LOG_OLDER_NAME);
        if older.exists()
            && let Ok(mut older) = self.disk.open_log_file(&older)
            && let Ok(tail) = log_tail(&mut older)
        {
            let _ = older.cut_back_to(tail.end);
        }
        let mut log = self.disk.open_log_file(&current)?;
        let mut tail = log_tail(&mut log)?;
        if tail.room > 0 {
            let lost = tail.room.div_ceil(ROOM_PER_LINE);
            let mut said = lost_records_line(lost).into_bytes();
            said.push(b'\n');
            let spoken = said.len() as u64;
            said.extend(run_of(ROOM_SLACK, tail.room.saturating_sub(spoken))?);
            write_line_whole(&mut log, tail.end, &said).map_err(|fault| fault.error)?;
            log.sync_to_disk(ctx)?;
            tail.end += spoken;
            tail.room = 0;
        }
        let _ = log.cut_back_to(tail.end);
        Ok((log, tail))
    }

    /// **The next file a rotation made given the log's name**, if a rename refused before has
    /// left it unnamed: until it has the name, no line is reserved.
    fn name_the_next(&mut self, ctx: &WorkerCtx) -> io::Result<()> {
        let Some(held) = self.held.as_mut() else {
            return Ok(());
        };
        if held.next_unnamed {
            self.disk.rename_file(
                ctx,
                &self.folder.join(ACTION_LOG_NEXT_NAME),
                &self.folder.join(ACTION_LOG_FILE_NAME),
            )?;
            held.next_unnamed = false;
        }
        Ok(())
    }

    /// **The room of `lines` lines out**, in the current file when they fit its budget, or else
    /// in the next one, which then becomes the current.
    fn room_for(&mut self, ctx: &WorkerCtx, lines: usize) -> io::Result<()> {
        let end = self.held.as_ref().map_or(0, |held| held.end);
        if end + lines as u64 * ROOM_PER_LINE <= self.bounds.file_bytes {
            self.hold_room(ctx, lines)
        } else {
            self.rotate_with_room(ctx, lines)
        }
    }

    /// **The room of `lines` lines out held in the log**, right after its last line:
    ///
    /// - **more**: room written over the slack and past the file's end, and synced — so the bytes
    ///   are the file's before a slot is issued; refused, the slack is put back and the file cut
    ///   back to what it was;
    /// - **fewer**: the file cut back to the room still out — or, when it will not shrink, the
    ///   room no line holds any more made slack, in place, so no later writer takes it for a line
    ///   that was out.
    ///
    /// Nothing to do before the folder is held: no line is out then.
    fn hold_room(&mut self, ctx: &WorkerCtx, lines: usize) -> io::Result<()> {
        let Some(held) = self.held.as_mut() else {
            return Ok(());
        };
        let target = held.end + lines as u64 * ROOM_PER_LINE;
        let from = held.room_end.max(held.end);
        if target > from {
            let now = held.log.bytes_now()?;
            let made = write_all_at(&mut held.log, from, &run_of(ROOM_FILLER, target - from)?)
                .map_err(|(_, error)| error)
                .and_then(|()| held.log.sync_to_disk(ctx));
            if let Err(error) = made {
                if now > from {
                    let _ = write_all_at(&mut held.log, from, &run_of(ROOM_SLACK, now - from)?);
                }
                let _ = held.log.cut_back_to(now.max(from));
                held.room_end = from;
                return Err(error);
            }
            held.room_end = target;
        } else if target < from {
            if held.log.cut_back_to(target).is_ok()
                || write_all_at(&mut held.log, target, &run_of(ROOM_SLACK, from - target)?).is_ok()
            {
                held.room_end = target;
            } else {
                held.room_end = from;
            }
        } else {
            held.room_end = target;
        }
        held.room_lines = lines;
        Ok(())
    }

    /// **A new current file, with the room of `lines` lines out in it**: the room is written and
    /// synced in the next file first — refused, nothing has moved — then the current file becomes
    /// the older one, replacing the one before it; from that rename on, the next file is the one
    /// that holds the room of the lines out, and its own rename to the log's name is the last
    /// step — refused, the writer goes on in it, unnamed, and names it before the next reservation
    /// ([`Self::name_the_next`]). The room the old file held goes back to the disk.
    fn rotate_with_room(&mut self, ctx: &WorkerCtx, lines: usize) -> io::Result<()> {
        let next_path = self.folder.join(ACTION_LOG_NEXT_NAME);
        let current = self.folder.join(ACTION_LOG_FILE_NAME);
        let mut next = self.disk.open_log_file(&next_path)?;
        let moved = next
            .cut_back_to(0)
            .and_then(|()| {
                let room = run_of(ROOM_FILLER, lines as u64 * ROOM_PER_LINE)?;
                write_all_at(&mut next, 0, &room).map_err(|(_, error)| error)
            })
            .and_then(|()| next.sync_to_disk(ctx))
            .and_then(|()| rotate_action_log(ctx, &mut self.disk, &self.folder));
        if let Err(error) = moved {
            drop(next);
            let _ = std::fs::remove_file(&next_path);
            return Err(error);
        }
        let named = self.disk.rename_file(ctx, &next_path, &current).is_ok();
        if let Some(held) = self.held.as_mut() {
            let mut older = std::mem::replace(&mut held.log, next);
            let _ = older.cut_back_to(held.end);
            held.end = 0;
            held.room_end = lines as u64 * ROOM_PER_LINE;
            held.room_lines = lines;
            held.next_unnamed = !named;
        }
        self.tail_torn = false;
        Ok(())
    }

    /// **Put `text` down whole** at the end of the current file's lines, in the room held for it —
    /// on a line of its own when the file may end in a fragment, which `text` begins with — and
    /// the lines' end moved past what stands of it.
    fn append_action_record(&mut self, text: &[u8]) -> Result<(), WriteFault> {
        let Some(held) = self.held.as_mut() else {
            return Err(WriteFault {
                error: io::Error::from(io::ErrorKind::NotFound),
                kept: 0,
                filled: 0,
            });
        };
        let written = write_line_whole(&mut held.log, held.end, text);
        held.end += match &written {
            Ok(()) => text.len() as u64,
            Err(fault) => fault.standing(),
        };
        held.room_end = held.room_end.max(held.end);
        written
    }

    /// `diagnostics.log` names the file, once a run, when it is first held.
    fn say_where(&mut self) {
        if !self.said_where {
            self.said_where = true;
            crate::diagnostics::note(&format!(
                "Folio: agent tool calls are logged in {ACTION_LOG_FILE_NAME} in the data folder"
            ));
        }
    }

    /// The log could not take a line: said once until it can again.
    fn failed(&mut self, error: &io::Error) {
        if !self.fault_noted {
            self.fault_noted = true;
            crate::diagnostics::note(&format!(
                "Folio: the agent action log cannot be written ({:?}); agent tool calls are refused until it can",
                error.kind()
            ));
        }
    }

    /// The log took a line, or held one's room, again after a fault.
    fn recovered(&mut self) {
        if self.fault_noted {
            self.fault_noted = false;
            crate::diagnostics::note("Folio: the agent action log can be written again");
        }
    }
}

/// **The current file becomes the older one** — the older one it replaces is the log's oldest
/// complete lines, evicted first. Only this folder's one writer moves them (it holds the folder),
/// so a file that is not there is one that was never begun.
fn rotate_action_log<D: ActionLogDisk>(
    ctx: &WorkerCtx,
    disk: &mut D,
    folder: &Path,
) -> io::Result<()> {
    let older = folder.join(ACTION_LOG_OLDER_NAME);
    match std::fs::remove_file(&older) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
        _ => {}
    }
    match disk.rename_file(ctx, &folder.join(ACTION_LOG_FILE_NAME), &older) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// The line that says how many records before it could not be written.
fn lost_records_line(lost: u64) -> String {
    let when = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs());
    format!("{when} lost={lost}")
}

#[cfg(test)]
#[path = "action_log_file_tests.rs"]
mod action_log_file_tests;
