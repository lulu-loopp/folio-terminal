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
//! - **Reserved before the call reaches the face** ([`ActionLogFile::reserve_line`]; the owner's
//!   packet Q11, *assumed*: its recommendation, the tickets' default, written into MCN §3): the
//!   writer opens the file for appending — making room first when the file is full — and only
//!   then hands out a slot. When it cannot — the folder or the file not writable, the file held,
//!   room not made, more lines reserved and not completed than [`PENDING_LINES_LIMIT`], more
//!   reservations waiting for the writer than [`ACTION_LOG_ORDERS`] — the reservation is refused,
//!   and the transport refuses the call (`ToolFace::unlogged_refusal`): nothing runs. "Logged"
//!   means accepted into the file, not durable across a power loss.
//! - **Completed once, by the face's guard** — the one reservation's one settlement: the slot this
//!   store hands out is a [`LogSlot`] whose completion is this store's sink, and the face holds it
//!   in its settlement guard (`ReservedAction`), which settles it exactly once, an unwind
//!   included; the store adds no reservation of its own. The record's line is written with how
//!   long the call took after it (` ms=<n>`, from its reservation to its completion), in one
//!   write. A slot number completed a second time, or never reserved, writes nothing. A slot let
//!   go without completion — its call never reached the face — writes nothing, and its room is
//!   taken back when the writer next needs it (each slot's [`SlotLife`] says whether it is out). A
//!   line that could not be written — the write refused — is counted and said by the next line
//!   that is written (`lost=<n>`), as MCN §3 asks of a record that could not be completed after
//!   its effect.
//! - **Bounded, the oldest evicted first** ([`ACTION_LOG_FILE_BYTES`]): when the next line could
//!   take the file past its budget, the file becomes [`ACTION_LOG_OLDER_NAME`], replacing the one
//!   before it, and a new file is begun — so the log never holds more than two budgets, and what
//!   goes is always the oldest complete lines. A line is written only once complete, so nothing
//!   evicted was waiting for its outcome.
//! - **What a line holds is the face's** (`bt_workbench::tool_face::action_log`): typed fields
//!   only — never an argument, a result or a secret. This store adds nothing but the duration and
//!   the count of lost lines.
//! - **Removed by `--uninstall-cleanup --purge`** with the data folder, and by no ordinary
//!   uninstall (RS §4; MCN §9): the inventory's data rows name this writer. An update's trial does
//!   not hold it back: like `diagnostics.log` it is an append-only account, not state a later run
//!   reads (`update_trial`'s F-7 exemption).
//!
//! **Its thread** is a worker of its own, `folio-action-log`, below normal, so no file is touched
//! on the window thread: the window thread's half only hands orders over and never waits — a
//! reservation is answered on the worker, through the answer it was given, and a completion is an
//! order handed over. The queue takes every completion (one per slot handed out, so they are
//! bounded by [`PENDING_LINES_LIMIT`]); only reservations are counted against
//! [`ACTION_LOG_ORDERS`]. Nothing here is a `Drop` that hands an order over.

use std::collections::HashMap;
use std::fs::{File, OpenOptions};
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Weak};
use std::time::Instant;

use bt_platform::admission::WorkerCtx;
use bt_workbench::tool_face::action_log::{LogSlot, LogUnavailable};

/// The log's file in the data folder.
pub(crate) const ACTION_LOG_FILE_NAME: &str = "agent-actions.log";

/// The file the log's older half is kept in, once the current one is full.
pub(crate) const ACTION_LOG_OLDER_NAME: &str = "agent-actions.1.log";

/// **The byte budget of one file** — the log holds at most two of them, about 5,000 lines of
/// calls in each at their usual length.
pub(crate) const ACTION_LOG_FILE_BYTES: u64 = 1024 * 1024;

/// **The most lines reserved and not yet completed** — calls waiting on a person or a server. Past
/// it a reservation is refused: the bound reached with nothing evictable (MCN §3).
pub(crate) const PENDING_LINES_LIMIT: usize = 4_096;

/// **How many reservations may wait for the writer** before the next is refused: the writer
/// stalled.
const ACTION_LOG_ORDERS: usize = 256;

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
        reason = "T-05-MCP-SERVER until 2027-01-31: the tool endpoint's wire (ticket 23) opens the log beside the tool face and reserves each call's line"
    )]
    pub(crate) fn start(folder: PathBuf) -> io::Result<Self> {
        Self::start_with_budget(folder, ACTION_LOG_FILE_BYTES)
    }

    /// [`Self::start`], with each file's budget `file_bytes`.
    fn start_with_budget(folder: PathBuf, file_bytes: u64) -> io::Result<Self> {
        let (orders, taken) = channel();
        let queued = Arc::new(AtomicUsize::new(0));
        let writer = ActionLogWriter {
            folder,
            file_bytes,
            issued: 0,
            pending: HashMap::new(),
            unwritten: 0,
            queued: Arc::clone(&queued),
            fault_noted: false,
            said_where: false,
        };
        bt_platform::spawn_at_priority(
            "folio-action-log",
            bt_platform::ThreadPriority::BelowNormal,
            move |ctx| writer.serve(ctx, &taken),
        )?;
        Ok(Self { orders, queued })
    }

    /// **Reserve one line for a call that has not reached the face yet**: `answer` is called once,
    /// on the writer's thread, with the slot — completed through this log, and released if it is
    /// let go uncompleted — or with the refusal when the file cannot take a line. Returns at once.
    ///
    /// # Errors
    ///
    /// [`ACTION_LOG_ORDERS`] reservations already wait for the writer, or the writer has gone:
    /// refused now, and `answer` is never called.
    #[allow(
        dead_code,
        reason = "T-05-MCP-SERVER until 2027-01-31: the tool endpoint's wire (ticket 23) reserves each call's line before it hands the call to the face"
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
/// writer that has gone keeps nothing.
fn line_slot(orders: Sender<LogOrder>, slot: u64, life: SlotLife) -> LogSlot {
    LogSlot::new(slot, move |line| {
        let _ = orders.send(LogOrder::Settle { slot, line, life });
    })
}

/// **The writer**, on its own thread: the slots it handed out and when, and the lines it could
/// not write.
struct ActionLogWriter {
    folder: PathBuf,
    file_bytes: u64,
    issued: u64,
    /// Each slot out: when it was reserved, and its life's weak half.
    pending: HashMap<u64, (Instant, Weak<()>)>,
    /// Lines the writer could not write since its last line.
    unwritten: u64,
    /// Reservations handed over and not yet taken, counted by the window thread's half.
    queued: Arc<AtomicUsize>,
    /// The file's fault has been said in `diagnostics.log` and not yet its recovery.
    fault_noted: bool,
    /// `diagnostics.log` has named the file this run.
    said_where: bool,
}

impl ActionLogWriter {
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

    /// A slot's number and life, once the file is open for a line — or the refusal. At the bound,
    /// the slots let go uncompleted give their room back first.
    fn reserve(&mut self, ctx: &WorkerCtx) -> Result<(u64, SlotLife), LogUnavailable> {
        if self.pending.len() >= PENDING_LINES_LIMIT {
            self.pending.retain(|_, (_, life)| life.strong_count() > 0);
        }
        if self.pending.len() >= PENDING_LINES_LIMIT {
            return Err(LogUnavailable);
        }
        match self.open_for_a_record(ctx) {
            Ok(_) => {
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

    /// Slot `slot`'s line, with its duration; nothing for a slot not reserved or completed before.
    fn settle(&mut self, ctx: &WorkerCtx, slot: u64, line: &str) {
        let Some((reserved, _)) = self.pending.remove(&slot) else {
            return;
        };
        let took = reserved.elapsed().as_millis();
        let lost = self.unwritten;
        let mut text = String::with_capacity(line.len() + 32);
        if lost > 0 {
            text.push_str(&lost_records_line(lost));
            text.push('\n');
        }
        text.push_str(line);
        text.push_str(" ms=");
        text.push_str(&took.to_string());
        text.push('\n');
        match self.append_action_record(ctx, &text) {
            Ok(()) => {
                self.unwritten = 0;
                self.recovered();
            }
            Err(error) => {
                self.unwritten = lost + 1;
                self.failed(&error);
            }
        }
    }

    /// **The file, open to append, with room for one more line**: the folder made, and the file
    /// moved to the older name — replacing the older one — when one more line could take it past
    /// its budget.
    fn open_for_a_record(&mut self, ctx: &WorkerCtx) -> io::Result<File> {
        let _ = ctx;
        std::fs::create_dir_all(&self.folder)?;
        let path = self.folder.join(ACTION_LOG_FILE_NAME);
        let file = open_to_append(&path)?;
        let room = bt_workbench::tool_face::action_log::ACTION_RECORD_BOUND as u64;
        if file.metadata()?.len() + room <= self.file_bytes {
            self.say_where();
            return Ok(file);
        }
        drop(file);
        rotate_action_log(ctx, &self.folder)?;
        let file = open_to_append(&path)?;
        self.say_where();
        Ok(file)
    }

    /// **Append `text`**, one write, to a file with room for it.
    fn append_action_record(&mut self, ctx: &WorkerCtx, text: &str) -> io::Result<()> {
        let mut file = self.open_for_a_record(ctx)?;
        file.write_all(text.as_bytes())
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

    /// The file could not take a line: said once until it can again.
    fn failed(&mut self, error: &io::Error) {
        if !self.fault_noted {
            self.fault_noted = true;
            crate::diagnostics::note(&format!(
                "Folio: the agent action log cannot be written ({:?}); agent tool calls are refused until it can",
                error.kind()
            ));
        }
    }

    /// The file took a line again after a fault.
    fn recovered(&mut self) {
        if self.fault_noted {
            self.fault_noted = false;
            crate::diagnostics::note("Folio: the agent action log can be written again");
        }
    }
}

/// The file at `path`, created if missing, opened to append.
fn open_to_append(path: &Path) -> io::Result<File> {
    OpenOptions::new().create(true).append(true).open(path)
}

/// **The current file becomes the older one** — the older one it replaces is the log's oldest
/// complete lines, evicted first. A file another writer of the folder moved already is no fault.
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

/// The line that says how many lines before it could not be written.
fn lost_records_line(lost: u64) -> String {
    let when = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs());
    format!("{when} lost={lost}")
}

#[cfg(test)]
#[path = "action_log_file_tests.rs"]
mod action_log_file_tests;
