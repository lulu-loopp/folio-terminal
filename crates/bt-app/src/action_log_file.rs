//! **The agent action log's store: one line per tool call, in a file the person can read** (L2,
//! `docs/plans/roadmap-0.5-2026-09-27.md`; C6, `docs/plans/design/folio-mcp-and-connectors-2026-11-30.md`
//! §3, "one log line per action" and "when the log cannot be written"; RS §4.4; 0.5.0
//! T-05-ROUTE-ENVELOPE-LOG).
//!
//! The face (`bt_workbench::tool_face`) decides what a line says and when it is completed; this
//! module keeps the lines. They live in the data folder as [`ACTION_LOG_FILE_NAME`], one line per
//! call, appended and never rewritten, and the person reads them there (a Settings ▸ Agents row
//! later, ticket 26; `diagnostics.log` names the file once a run).
//!
//! - **One writer per data folder.** The writer holds [`ACTION_LOG_LOCK_NAME`] exclusively for as
//!   long as it runs; a second writer of the same folder — another Folio, a second log opened by
//!   mistake — refuses every reservation until it can hold the folder itself. So the budget check,
//!   the rotation and the lines are one writer's, never interleaved.
//! - **Reserved before the call reaches the face, with its room on the disk**
//!   ([`ActionLogFile::reserve_line`]; the owner's packet Q11, *assumed*: its recommendation, the
//!   tickets' default, written into MCN §3): the writer opens the log — moving it to the older
//!   name first when one more line could take it past its budget — and then **holds the line's
//!   room**: [`ROOM_PER_LINE`] bytes more of [`ACTION_LOG_ROOM_NAME`], written and synced to the
//!   disk, so the space a line will take is the log's before its slot is issued. Only then is the
//!   slot handed out. When it cannot — the folder held by another writer, the folder or a file not
//!   writable, the disk full, more lines reserved and not completed than [`PENDING_LINES_LIMIT`],
//!   more reservations waiting for the writer than [`ACTION_LOG_ORDERS`] — the reservation is
//!   refused, and the transport hands the face the refusal (`ToolFace::call`): nothing runs.
//!   "Logged" means accepted into the file, not durable across a power loss.
//! - **Completed once, by the face's guard** — the one reservation's one settlement: the slot this
//!   store hands out is a [`LogSlot`] whose completion is this store's sink, and the face holds it
//!   in its settlement guard (`ReservedAction`), which settles it exactly once, an unwind
//!   included; the store adds no reservation of its own. At completion the line's room is given
//!   back to the disk and the line takes it: the record with how long the call took after it
//!   (` ms=<n>`, from its reservation to its completion), **whole or not at all** — a write that
//!   fails part way is cut back to the length the file had, so the file keeps a line boundary, and
//!   if even the cut fails the next line begins on a line of its own. A slot number completed a
//!   second time, or never reserved, writes nothing. A slot let go without completion — its call
//!   never reached the face — writes nothing, and its room is taken back at the writer's next
//!   reservation (each slot's [`SlotLife`] says whether it is out). Every record that could not be
//!   written whole is counted, and the next line written says how many (`lost=<n>`, MCN §3's
//!   record that could not be completed after its effect), once.
//! - **Bounded, the oldest evicted first** ([`ACTION_LOG_FILE_BYTES`]): when the bytes a write
//!   will put down — the record, the lost-lines notice before it, the line break a torn tail
//!   needs — could take the file past its budget, the file becomes [`ACTION_LOG_OLDER_NAME`],
//!   replacing the one before it, and a new file is begun — so the log never holds more than two
//!   budgets, and what goes is always the oldest complete lines. A line is written only once
//!   complete, so nothing evicted was waiting for its outcome.
//! - **What a line holds is the face's** (`bt_workbench::tool_face::action_log`): typed fields
//!   only — never an argument, a result or a secret. This store adds nothing but the duration and
//!   the count of lost lines.
//! - **Removed by `--uninstall-cleanup --purge`** with the data folder, and by no ordinary
//!   uninstall (RS §4; MCN §9): the inventory's data rows name this writer's three writes. An
//!   update's trial does not hold it back: like `diagnostics.log` it is an append-only account,
//!   not state a later run reads (`update_trial`'s F-7 exemption).
//!
//! **Its thread** is a worker of its own, `folio-action-log`, below normal, so no file is touched
//! on the window thread: the window thread's half only hands orders over and never waits — a
//! reservation is answered on the worker, through the answer it was given, and a completion is an
//! order handed over. The queue takes every completion (one per slot handed out, so they are
//! bounded by [`PENDING_LINES_LIMIT`]); only reservations are counted against
//! [`ACTION_LOG_ORDERS`]. Nothing here is a `Drop` that hands an order over.

use std::collections::HashMap;
use std::fs::{File, OpenOptions, TryLockError};
use std::io::{self, Seek as _, SeekFrom, Write as _};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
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

/// **The file that holds the room of the lines reserved and not yet written**: [`ROOM_PER_LINE`]
/// bytes for each, written and synced, given back as each line is written.
pub(crate) const ACTION_LOG_ROOM_NAME: &str = "agent-actions.room";

/// **The byte budget of one file** — the log holds at most two of them, about 5,000 lines of
/// calls in each at their usual length.
pub(crate) const ACTION_LOG_FILE_BYTES: u64 = 1024 * 1024;

/// **The most lines reserved and not yet completed** — calls waiting on a person or a server. Past
/// it a reservation is refused: the bound reached with nothing evictable (MCN §3).
pub(crate) const PENDING_LINES_LIMIT: usize = 4_096;

/// **How many reservations may wait for the writer** before the next is refused: the writer
/// stalled.
const ACTION_LOG_ORDERS: usize = 256;

/// The longest lost-lines notice, its line break included (`<seconds> lost=<count>`).
const LOST_NOTICE_BOUND: usize = 64;

/// **The room one reserved line holds on the disk**, in bytes: the most one write can put down —
/// the record with its duration, a lost-lines notice before it, and the line break a torn tail
/// needs.
pub(crate) const ROOM_PER_LINE: u64 = (ACTION_RECORD_BOUND + LOST_NOTICE_BOUND + 1) as u64;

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

/// **The log, as the rest of the process holds it**: where orders go, how many reservations wait
/// for the writer, and the completions that could not be handed over. Every method returns at
/// once.
pub(crate) struct ActionLogFile {
    orders: Sender<LogOrder>,
    queued: Arc<AtomicUsize>,
    unsent_lines: Arc<AtomicU64>,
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
        let unsent_lines = Arc::new(AtomicU64::new(0));
        let writer = ActionLogWriter {
            folder,
            bounds,
            disk,
            held: None,
            issued: 0,
            pending: HashMap::new(),
            unwritten: 0,
            tail_torn: false,
            unsent_lines: Arc::clone(&unsent_lines),
            queued: Arc::clone(&queued),
            fault_noted: false,
            said_where: false,
        };
        let thread = bt_platform::spawn_at_priority(
            "folio-action-log",
            bt_platform::ThreadPriority::BelowNormal,
            move |ctx| writer.serve(ctx, &taken),
        )?;
        Ok((
            Self {
                orders,
                queued,
                unsent_lines,
            },
            thread,
        ))
    }

    /// **Reserve one line for a call that has not reached the face yet**: `answer` is called once,
    /// on the writer's thread, with the slot — its room held on the disk, completed through this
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
        let unsent_lines = Arc::clone(&self.unsent_lines);
        let order = LogOrder::Reserve(Box::new(
            move |reserved: Result<(u64, SlotLife), LogUnavailable>| {
                answer(reserved.map(|(slot, life)| line_slot(orders, unsent_lines, slot, life)));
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
/// only by a panic — is counted in `unsent_lines`, which the writer adds to its next `lost=` count.
fn line_slot(
    orders: Sender<LogOrder>,
    unsent_lines: Arc<AtomicU64>,
    slot: u64,
    life: SlotLife,
) -> LogSlot {
    LogSlot::new(slot, move |line| {
        if orders.send(LogOrder::Settle { slot, line, life }).is_err() {
            unsent_lines.fetch_add(1, Ordering::AcqRel);
        }
    })
}

/// **How the writer reaches its files**: the disk ([`SystemDisk`]), or a test's disk that fails
/// on cue.
trait ActionLogDisk: Send + 'static {
    type File: ActionLogFileOps + Send;

    /// **The file at `path`**, created if missing, opened to write — never only to append: the
    /// writer cuts a torn tail back, which an append-only handle may not.
    fn open_log_file(&mut self, path: &Path) -> io::Result<Self::File>;
}

/// **One of the writer's files, as the writer writes it.**
trait ActionLogFileOps {
    /// Its length now, in bytes.
    fn bytes_now(&mut self) -> io::Result<u64>;

    /// **One write at its end**, of some prefix of `bytes`: how many it took.
    fn write_at_end(&mut self, bytes: &[u8]) -> io::Result<usize>;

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
            .write(true)
            .truncate(false)
            .open(path)
    }
}

impl ActionLogFileOps for File {
    fn bytes_now(&mut self) -> io::Result<u64> {
        Ok(self.metadata()?.len())
    }

    fn write_at_end(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.seek(SeekFrom::End(0))?;
        self.write(bytes)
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

/// **A write that did not go down whole**: why, and whether the file may now end in a fragment
/// (the cut back failed too).
struct WriteFault {
    error: io::Error,
    torn: bool,
}

/// **`bytes` at the end of `file`, whole or not at all**: `good` is the file's length before; a
/// write that fails part way is cut back to it, so the file keeps its last line boundary.
fn append_whole(
    file: &mut impl ActionLogFileOps,
    good: u64,
    bytes: &[u8],
) -> Result<(), WriteFault> {
    let mut written = 0;
    while written < bytes.len() {
        let failure = match file.write_at_end(&bytes[written..]) {
            Ok(0) => io::Error::from(io::ErrorKind::WriteZero),
            Ok(taken) => {
                written += taken;
                continue;
            }
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => error,
        };
        let torn = written > 0 && file.cut_back_to(good).is_err();
        return Err(WriteFault {
            error: failure,
            torn,
        });
    }
    Ok(())
}

/// **The folder, held**: the lock file this writer holds it by — kept open, never read, since the
/// hold ends when it closes — and the room file with the room of `room_lines` lines in it.
struct HeldFolder<F> {
    _lock: F,
    room: F,
    room_lines: usize,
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
    /// Records the writer could not write whole since its last line.
    unwritten: u64,
    /// The current file may end in a fragment: the next line begins on a line of its own.
    tail_torn: bool,
    /// Completions the window thread's half could not hand over.
    unsent_lines: Arc<AtomicU64>,
    /// Reservations handed over and not yet taken, counted by the window thread's half.
    queued: Arc<AtomicUsize>,
    /// The log's fault has been said in `diagnostics.log` and not yet its recovery.
    fault_noted: bool,
    /// `diagnostics.log` has named the file this run.
    said_where: bool,
}

impl<D: ActionLogDisk> ActionLogWriter<D> {
    /// **The writer's whole body**: each order in the order it was handed over, until every
    /// holder of the log has let it go.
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
    }

    /// **A slot's number and life**, once the folder is held, the log open with room for a line
    /// and the line's room held on the disk — or the refusal. The slots let go uncompleted give
    /// their room back first.
    fn reserve(&mut self, ctx: &WorkerCtx) -> Result<(u64, SlotLife), LogUnavailable> {
        self.pending.retain(|_, (_, life)| life.strong_count() > 0);
        if self.pending.len() >= self.bounds.pending_lines {
            return Err(LogUnavailable);
        }
        let accepted = self
            .hold_folder(ctx)
            .and_then(|()| self.open_for_a_record(ctx, ROOM_PER_LINE))
            .and_then(|_| self.hold_room(ctx, self.pending.len() + 1));
        match accepted {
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
    /// a slot not reserved or completed before.
    fn settle(&mut self, ctx: &WorkerCtx, slot: u64, line: &str) {
        let Some((reserved, _)) = self.pending.remove(&slot) else {
            return;
        };
        // The line's room goes back to the disk just before the line takes it. A room file that
        // will not shrink keeps more held than is out, which the next change of room puts right.
        let _ = self.hold_room(ctx, self.pending.len());
        let took = reserved.elapsed().as_millis();
        let lost = self.unwritten + self.unsent_lines.swap(0, Ordering::AcqRel);
        let mut text = String::with_capacity(line.len() + LOST_NOTICE_BOUND + 16);
        if lost > 0 {
            text.push_str(&lost_records_line(lost));
            text.push('\n');
        }
        text.push_str(line);
        text.push_str(" ms=");
        text.push_str(&took.to_string());
        text.push('\n');
        match self.append_action_record(ctx, text.as_bytes()) {
            Ok(()) => {
                self.unwritten = 0;
                self.recovered();
            }
            Err(fault) => {
                self.unwritten = lost + 1;
                self.tail_torn |= fault.torn;
                self.failed(&fault.error);
            }
        }
    }

    /// **The folder held by this writer**: made, its lock file held exclusively — refused while
    /// another writer holds it — and its room file begun empty (a room file left by a writer that
    /// ended holds nothing that is out). Held once, for the writer's life.
    fn hold_folder(&mut self, ctx: &WorkerCtx) -> io::Result<()> {
        let _ = ctx;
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
        let mut room = self
            .disk
            .open_log_file(&self.folder.join(ACTION_LOG_ROOM_NAME))?;
        room.cut_back_to(0)?;
        self.held = Some(HeldFolder {
            _lock: lock,
            room,
            room_lines: 0,
        });
        Ok(())
    }

    /// **Room for `lines` reserved lines held on the disk**: the room file grown by bytes written
    /// and synced — so the space is the log's before a slot is issued — or cut back when fewer are
    /// out. A growth that fails is cut back to what was held. Nothing to do before the folder is
    /// held: no line is out then.
    fn hold_room(&mut self, ctx: &WorkerCtx, lines: usize) -> io::Result<()> {
        let Some(held) = self.held.as_mut() else {
            return Ok(());
        };
        let had = held.room_lines as u64 * ROOM_PER_LINE;
        let target = lines as u64 * ROOM_PER_LINE;
        if target <= had {
            held.room.cut_back_to(target)?;
            held.room_lines = lines;
            return Ok(());
        }
        let growth = vec![0_u8; usize::try_from(target - had).map_err(io::Error::other)?];
        append_whole(&mut held.room, had, &growth).map_err(|fault| fault.error)?;
        if let Err(error) = held.room.sync_to_disk(ctx) {
            let _ = held.room.cut_back_to(had);
            return Err(error);
        }
        held.room_lines = lines;
        Ok(())
    }

    /// **The log, open, with room in its budget for `need` more bytes**: moved to the older name —
    /// replacing the older one — when they could take it past its budget.
    fn open_for_a_record(&mut self, ctx: &WorkerCtx, need: u64) -> io::Result<D::File> {
        let path = self.folder.join(ACTION_LOG_FILE_NAME);
        let mut file = self.disk.open_log_file(&path)?;
        if file.bytes_now()? + need <= self.bounds.file_bytes {
            self.say_where();
            return Ok(file);
        }
        drop(file);
        rotate_action_log(ctx, &self.folder)?;
        self.tail_torn = false;
        let file = self.disk.open_log_file(&path)?;
        self.say_where();
        Ok(file)
    }

    /// **Append `text` whole**, to a file with room in its budget for it — on a line of its own
    /// when the file may end in a fragment.
    fn append_action_record(&mut self, ctx: &WorkerCtx, text: &[u8]) -> Result<(), WriteFault> {
        let unfaulted = |error| WriteFault { error, torn: false };
        let need = text.len() as u64 + u64::from(self.tail_torn);
        let mut file = self.open_for_a_record(ctx, need).map_err(unfaulted)?;
        let good = file.bytes_now().map_err(unfaulted)?;
        if self.tail_torn && good > 0 {
            let mut whole = Vec::with_capacity(text.len() + 1);
            whole.push(b'\n');
            whole.extend_from_slice(text);
            append_whole(&mut file, good, &whole)?;
        } else {
            append_whole(&mut file, good, text)?;
        }
        self.tail_torn = false;
        Ok(())
    }

    /// `diagnostics.log` names the file, once a run, when it is first open.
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
fn rotate_action_log(ctx: &WorkerCtx, folder: &Path) -> io::Result<()> {
    let _ = ctx;
    let older = folder.join(ACTION_LOG_OLDER_NAME);
    match std::fs::remove_file(&older) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
        _ => {}
    }
    match std::fs::rename(folder.join(ACTION_LOG_FILE_NAME), &older) {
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
