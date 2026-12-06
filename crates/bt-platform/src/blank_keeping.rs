//! **The rule of one Blank browser's keeper** — its record, the browser it keeps,
//! Folio's own connection, its close and its cleanup — written once, against the
//! effects a platform supplies (0.5.0 ticket 6, contract C4;
//! `docs/plans/design/browser-multi-instance-2026-11-30.md`, BMI, §3, §8; the
//! Codex review of the branch, 2026-12-04).
//!
//! The Windows arm (`blank_keeper`) supplies [`KeeperEffects`] and
//! [`KeptProcess`]; the tests supply stand-ins with a clock of their own, so every
//! order of events — a close behind queued work, a send that stalls, a browser
//! that starts after its pane closed, an exit during the endpoint's opening, the
//! window thread letting go — is run here without a browser and without waiting.
//!
//! The keeper's steps (BMI §3, *The close, step by step*):
//!
//! 1. the record is checked to name the folder it is given under the Blank root,
//!    the folder **reserved fresh** (created where nothing was) and only then the
//!    record written **where none was** — all before the environment is asked
//!    for; nothing else is ever deleted, and no record ever names a folder Folio
//!    did not just make (Codex second review of the branch, item 4);
//! 2. the browser arrives **as a kept handle**, opened by the window thread in
//!    the controller's own completion — the earliest moment the engine names it —
//!    never as a number for anyone to open later: the handle goes to the
//!    **ender** ([`end_by_deadline`]), its identity to the keeper, which rewrites
//!    the record with it;
//! 3. with an endpoint: the port is read and checked off this thread (the
//!    opener), Folio's own connection opened, and the endpoint reported only once
//!    the download rule is answered; downloads are then cancelled in every
//!    browser context, and one no context cancels is reported, on which the
//!    window thread closes the browser;
//! 4. the close has **one deadline**, fixed when the close was asked for, and it
//!    is kept by the ender — a thread of its own that holds the handle and does
//!    nothing else — so no work queued on the keeper (a record's rewrite, a
//!    download's deletion) can make the end late (second review, item 5); the
//!    keeper's part is the `Browser.close` it hands its writer; a termination
//!    refused with `ERROR_ACCESS_DENIED` counts as the exit when the kept handle
//!    shows the browser ending or ended, and as left running otherwise
//!    ([`refusal_stands`]; ticket 6c, 2026-12-05);
//! 5. once the window thread has seen `BrowserProcessExited` — or established
//!    that no browser can start — the connection goes, the folder is deleted
//!    (retried) and the record removed last; that, or the window thread letting
//!    go, ends the keeper.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender};
use std::time::{Duration, Instant};

use crate::admission::WorkerCtx;
use crate::{
    BlankDownload, BlankRecord, CdpAction, CdpSession, ProcessIdentity, blank_record_path,
};

/// **How long the browser has, from the moment its close is asked for, to exit
/// on its own** before it is ended through the kept handle (S-1: a clean exit
/// took 170–220 ms). Queued work and the `Browser.close` send fall inside it.
pub const BROWSER_CLOSE_BOUND: Duration = Duration::from_millis(1500);

/// How long Folio's own connection's opening command may go unanswered before the
/// endpoint is refused.
pub const CDP_OPENING_BOUND: Duration = Duration::from_secs(2);

/// The pause between two tries of a folder's deletion.
pub const DELETION_PAUSE: Duration = Duration::from_millis(200);

/// **A process held by a handle opened while it was known to be the browser** —
/// the only authority the keeper has to end it.
pub trait KeptProcess: Send {
    /// Who it is.
    fn identity(&self) -> ProcessIdentity;
    /// Whether it has exited by `deadline`, waiting at most until then.
    fn exited_by(&self, worker: &WorkerCtx, deadline: Instant) -> bool;
    /// End it, through the kept handle. This only starts the termination.
    ///
    /// # Errors
    ///
    /// The system's refusal.
    fn terminate(&self) -> Result<(), TerminationRefused>;
    /// Whether the kept handle says, at this instant, that it is ending or has
    /// ended: the handle signalled, or an exit code already set. Waits on nothing.
    fn ending_or_ended(&self, worker: &WorkerCtx) -> bool;
}

/// **Why a kept process's termination was refused**, in the system's words.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum TerminationRefused {
    /// `ERROR_ACCESS_DENIED`: what Windows answers for a process that is already
    /// ending, and also for one it will not let Folio end. The error alone never
    /// tells the two apart; the kept handle does ([`refusal_stands`]).
    AccessDenied(String),
    /// Any other refusal.
    Other(String),
}

/// **Whether a refused termination leaves the process running**, decided from
/// the kept handle's state, never from the error alone (0.5.0 ticket 6c,
/// 2026-12-05): an `ERROR_ACCESS_DENIED` on a process its handle shows ending
/// or ended is its exit (`None`); any other refusal, or one on a process the
/// handle shows still active, stands, with the system's words.
pub fn refusal_stands<B: KeptProcess>(
    worker: &WorkerCtx,
    process: &B,
    refused: TerminationRefused,
) -> Option<String> {
    match refused {
        TerminationRefused::AccessDenied(_) if process.ending_or_ended(worker) => None,
        TerminationRefused::AccessDenied(why) | TerminationRefused::Other(why) => Some(why),
    }
}

/// **What the window thread, the opener, the reader and the writer tell a
/// keeper.**
#[derive(Debug)]
pub enum KeeperCommand {
    /// The first controller exists, and this is its browser: the handle was opened
    /// in the controller's completion, by the engine's own word, and went to the
    /// ender; this is who it holds.
    Identify {
        /// The kept browser's identity.
        browser: ProcessIdentity,
    },
    /// The environment's close has started: `Browser.close` goes out, and the
    /// ender ends the whole browser by `deadline`.
    Close {
        /// When the kept handle ends it, if it has not exited.
        deadline: Instant,
    },
    /// `BrowserProcessExited` arrived, or no browser can start any more: the
    /// folder may go.
    Exited,
    /// The window thread let go (an orderly stop): what is left is the next
    /// start's, through the record.
    Abandon,
    /// The opener's end: the port, with the connection waiting to be adopted, or
    /// why there is none.
    Opened(Result<u16, String>),
    /// Folio's own connection said this (from its reader).
    Message(String),
    /// Folio's own connection ended (from its reader or its writer).
    ConnectionLost(String),
}

/// **What a keeper tells the window thread**, each once.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum KeeperReport {
    /// The record is written and the folder reserved: the environment may be
    /// created.
    RecordWritten,
    /// The record could not be written or the folder reserved: the environment is
    /// not created.
    RecordRefused(String),
    /// The browser is kept and the record names it.
    Identified(ProcessIdentity),
    /// The browser is kept, but the record could not name it.
    IdentityUnrecorded(String),
    /// The endpoint answered and Folio's own connection holds the download rule.
    EndpointReady {
        /// The identity it was checked for.
        browser: ProcessIdentity,
        /// The port.
        port: u16,
    },
    /// No endpoint: why.
    EndpointRefused(String),
    /// A download's outcome under rule A.
    Download(BlankDownload),
    /// Folio's own connection ended while the browser ran: the rule no longer
    /// holds, so the browser is ended (BMI revision (m)).
    ConnectionLost(String),
    /// The browser exited by its deadline, or was ended through its handle.
    BrowserEnded {
        /// Whether the kept handle's termination was needed.
        terminated: bool,
    },
    /// The browser could not be ended: the termination failed.
    BrowserLeftRunning(String),
    /// The folder and the record are gone.
    Cleaned,
    /// Something is left to the next start, and why.
    CleanupLeft(String),
}

/// **What one keeper is for.**
#[derive(Clone, Debug)]
pub struct KeeperJob {
    /// The record to write first.
    pub record: BlankRecord,
    /// Where it is written: `<root>\<id>.record`, beside the folder.
    pub record_path: PathBuf,
    /// Whether this browser has a debugging endpoint.
    pub endpoint: bool,
    /// Every other profile's folder when this one was admitted, which the folder
    /// must not lie in or around once both are resolved through the file system.
    pub beside: Vec<PathBuf>,
}

/// **What a keeper's wait for its next command came to.**
#[derive(Debug)]
pub enum KeeperNext {
    /// A command.
    Command(KeeperCommand),
    /// The deadline passed with none.
    TimedOut,
    /// Every sender is gone: nobody can tell the keeper anything any more.
    NobodyLeft,
}

/// **What a platform does for a keeper** — every effect that touches the disk, a
/// thread, a socket or the clock.
pub trait KeeperEffects {
    /// Now.
    fn now(&self) -> Instant;
    /// The next command, waiting at most until `deadline` when there is one.
    fn next(
        &mut self,
        worker: &WorkerCtx,
        inbox: &Receiver<KeeperCommand>,
        deadline: Option<Instant>,
    ) -> KeeperNext;
    /// **Reserve the record's folder, then write the record** (Codex second review
    /// of the branch, item 4), in that order so a crash between the two leaves a
    /// folder no record names — never a record naming a folder that was there
    /// before: the folder is created **where nothing was** (one that exists, under
    /// any name, is not this pane's: refused, nothing written), its path first
    /// resolved through the file system and refused when it lies in, or around, one
    /// of `beside` (another profile's folder, resolved the same way: a junction or
    /// a short name is seen through); then the record is created **where none
    /// was** — an existing one, another owner's evidence, is never replaced, and
    /// the empty folder just made is removed again.
    ///
    /// # Errors
    ///
    /// Why the folder or the record could not be.
    fn reserve(
        &mut self,
        worker: &WorkerCtx,
        path: &Path,
        record: &BlankRecord,
        beside: &[PathBuf],
    ) -> Result<(), String>;
    /// Rewrite the record (now naming its browser).
    ///
    /// # Errors
    ///
    /// The file system's refusal.
    fn rewrite_record(
        &mut self,
        worker: &WorkerCtx,
        path: &Path,
        record: &BlankRecord,
    ) -> Result<(), String>;
    /// Start reading and checking the port of the browser on `folder`, off the
    /// keeper's thread; its end arrives as [`KeeperCommand::Opened`].
    ///
    /// # Errors
    ///
    /// The opener could not start.
    fn start_opening(&mut self, worker: &WorkerCtx, folder: &Path) -> Result<(), String>;
    /// Adopt the connection the opener made: its reader and its writer start.
    ///
    /// # Errors
    ///
    /// There is none, or a thread could not start.
    fn connect(&mut self, worker: &WorkerCtx) -> Result<(), String>;
    /// Hand one message to the writer. Never waits on the connection: a failure
    /// comes back as [`KeeperCommand::ConnectionLost`].
    fn send(&mut self, text: String);
    /// Let go of the connection: the opener stopped, the writer told to shut the
    /// socket down after what it holds, the reader left to end on the far side's
    /// answer. The socket is closed by whichever of them lets go of it last, so
    /// never while a receive is in flight.
    fn disconnect(&mut self, worker: &WorkerCtx);
    /// Delete a file a download left.
    ///
    /// # Errors
    ///
    /// Why it is not gone.
    fn remove_download(&mut self, worker: &WorkerCtx, path: &Path) -> Result<(), String>;
    /// Delete the folder.
    ///
    /// # Errors
    ///
    /// Why it is not gone.
    fn delete_folder(&mut self, worker: &WorkerCtx, folder: &Path) -> Result<(), String>;
    /// Pause between two deletion tries.
    fn pause(&mut self, worker: &WorkerCtx, pause: Duration);
    /// Remove the record.
    ///
    /// # Errors
    ///
    /// Why it is not gone.
    fn remove_record(&mut self, worker: &WorkerCtx, path: &Path) -> Result<(), String>;
}

/// Where Folio's own connection is.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Connection {
    /// None asked for, refused, or gone.
    None,
    /// The opener reads and checks the port.
    Opening,
    /// Adopted; the opening command is sent and awaited until `by`.
    Answering { port: u16, by: Instant },
    /// The download rule holds.
    Open,
}

/// Whether the keeper goes on.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Keeping {
    On,
    Done,
}

/// **One keeper**: its job, its effects, what it reports and the state of its
/// browser and connection.
pub struct Keeper<E: KeeperEffects> {
    job: KeeperJob,
    effects: E,
    reports: Sender<KeeperReport>,
    wake: Arc<dyn Fn() + Send + Sync>,
    /// Who the ender holds, once told.
    browser: Option<ProcessIdentity>,
    connection: Connection,
    session: CdpSession,
    /// The close's deadline, once asked for.
    close_by: Option<Instant>,
}

impl<E: KeeperEffects> Keeper<E> {
    /// A keeper for `job`, reporting on `reports`, each report followed by `wake`.
    pub fn new(
        job: KeeperJob,
        effects: E,
        reports: Sender<KeeperReport>,
        wake: Arc<dyn Fn() + Send + Sync>,
    ) -> Self {
        Self {
            job,
            effects,
            reports,
            wake,
            browser: None,
            connection: Connection::None,
            session: CdpSession::new(),
            close_by: None,
        }
    }

    fn report(&self, report: KeeperReport) {
        let _ = self.reports.send(report);
        (self.wake)();
    }

    /// **The keeper's door**: the record and the folder first, then every command
    /// until the browser's folder is gone or the window thread lets go. Answers its
    /// effects, for a caller that looks at what they did.
    pub fn run(mut self, worker: &WorkerCtx, inbox: &Receiver<KeeperCommand>) -> E {
        if let Err(why) = self.reserve(worker) {
            self.report(KeeperReport::RecordRefused(why));
            return self.effects;
        }
        self.report(KeeperReport::RecordWritten);
        loop {
            let deadline = match self.connection {
                Connection::Answering { by, .. } => Some(by),
                _ => None,
            };
            let keeping = match self.effects.next(worker, inbox, deadline) {
                KeeperNext::NobodyLeft => {
                    // Nobody can tell the keeper anything: as an abandon.
                    self.effects.disconnect(worker);
                    Keeping::Done
                }
                KeeperNext::TimedOut => {
                    self.endpoint_refused(
                        worker,
                        "Folio's own connection was not answered in time".to_owned(),
                    );
                    Keeping::On
                }
                KeeperNext::Command(command) => self.on(worker, command),
            };
            if keeping == Keeping::Done {
                return self.effects;
            }
        }
    }

    /// The record names its own folder under the Blank root (Codex review of the
    /// branch, item 4), then the folder is reserved and the record written.
    fn reserve(&mut self, worker: &WorkerCtx) -> Result<(), String> {
        let record = &self.job.record;
        let root = self
            .job
            .record_path
            .parent()
            .ok_or_else(|| "a cleanup record with no folder around it".to_owned())?;
        if self.job.record_path != blank_record_path(root, &record.id)
            || !record.folder_is_its_own(root)
        {
            return Err(format!(
                "the cleanup record {} does not name its own Blank folder ({})",
                self.job.record_path.display(),
                record.folder.display()
            ));
        }
        let path = self.job.record_path.clone();
        let record = record.clone();
        let beside = self.job.beside.clone();
        self.effects.reserve(worker, &path, &record, &beside)
    }

    fn on(&mut self, worker: &WorkerCtx, command: KeeperCommand) -> Keeping {
        match command {
            KeeperCommand::Identify { browser } => self.identify(worker, browser),
            KeeperCommand::Opened(result) => self.opened(worker, result),
            KeeperCommand::Message(text) => self.told(worker, &text),
            KeeperCommand::ConnectionLost(why) => self.lost(worker, why),
            KeeperCommand::Close { deadline } => self.close(worker, deadline),
            KeeperCommand::Exited => {
                self.clean(worker);
                return Keeping::Done;
            }
            KeeperCommand::Abandon => {
                self.effects.disconnect(worker);
                return Keeping::Done;
            }
        }
        Keeping::On
    }

    /// **The browser the ender holds**, named here even when the pane has already
    /// closed: the record is rewritten with it, and — with no close asked for —
    /// its endpoint opened.
    fn identify(&mut self, worker: &WorkerCtx, identity: ProcessIdentity) {
        if self.browser.is_some() {
            return;
        }
        self.browser = Some(identity);
        let mut record = self.job.record.clone();
        record.browser = Some(identity);
        let path = self.job.record_path.clone();
        match self.effects.rewrite_record(worker, &path, &record) {
            Ok(()) => {
                self.job.record = record;
                self.report(KeeperReport::Identified(identity));
            }
            Err(why) => self.report(KeeperReport::IdentityUnrecorded(format!(
                "the cleanup record could not name the browser: {why}"
            ))),
        }
        if self.close_by.is_some() {
            return;
        }
        if self.job.endpoint {
            let folder = self.job.record.folder.clone();
            match self.effects.start_opening(worker, &folder) {
                Ok(()) => self.connection = Connection::Opening,
                Err(why) => self.report(KeeperReport::EndpointRefused(why)),
            }
        }
    }

    fn opened(&mut self, worker: &WorkerCtx, result: Result<u16, String>) {
        if self.connection != Connection::Opening || self.close_by.is_some() {
            // Late: the close or a loss came first. What the opener made goes.
            self.effects.disconnect(worker);
            return;
        }
        let port = match result.and_then(|port| self.effects.connect(worker).map(|()| port)) {
            Ok(port) => port,
            Err(why) => {
                self.endpoint_refused(worker, why);
                return;
            }
        };
        self.effects.send(CdpSession::open_message());
        self.connection = Connection::Answering {
            port,
            by: self.effects.now() + CDP_OPENING_BOUND,
        };
    }

    fn endpoint_refused(&mut self, worker: &WorkerCtx, why: String) {
        self.connection = Connection::None;
        self.effects.disconnect(worker);
        self.report(KeeperReport::EndpointRefused(why));
    }

    /// One message of Folio's own connection.
    fn told(&mut self, worker: &WorkerCtx, text: &str) {
        let actions = match self.session.on_message(text) {
            Ok(actions) => actions,
            Err(why) => {
                self.lost(worker, format!("an unreadable message: {why}"));
                return;
            }
        };
        for action in actions {
            match action {
                CdpAction::Send(message) => self.effects.send(message),
                CdpAction::Opened => {
                    if let (Connection::Answering { port, .. }, Some(browser)) =
                        (self.connection, self.browser)
                    {
                        self.connection = Connection::Open;
                        self.report(KeeperReport::EndpointReady { browser, port });
                    }
                }
                CdpAction::OpenRefused(why) => self.endpoint_refused(
                    worker,
                    format!("the browser refused the download rule: {why}"),
                ),
                CdpAction::RemoveCompleted { guid, path } => {
                    let deleted = self.effects.remove_download(worker, &path);
                    self.report(KeeperReport::Download(BlankDownload::Landed {
                        guid,
                        path: Some(path),
                        deleted,
                    }));
                }
                CdpAction::Download(outcome) => self.report(KeeperReport::Download(outcome)),
            }
        }
    }

    fn lost(&mut self, worker: &WorkerCtx, why: String) {
        match self.connection {
            Connection::Open if self.close_by.is_none() => {
                self.connection = Connection::None;
                self.effects.disconnect(worker);
                // The downloads whose cancel was never answered have an outcome Folio
                // does not know: said before the loss, which closes the browser.
                for guid in self.session.unsettled_downloads() {
                    self.report(KeeperReport::Download(BlankDownload::OutcomeUnknown {
                        guid,
                    }));
                }
                self.report(KeeperReport::ConnectionLost(why));
            }
            Connection::Answering { .. } => self.endpoint_refused(worker, why),
            _ => {
                self.connection = Connection::None;
                self.effects.disconnect(worker);
            }
        }
    }

    /// **The close, on the keeper's side**: `Browser.close` handed to the writer
    /// and the opening let go. The deadline is the ender's, which ends the browser
    /// through the kept handle whatever this thread is doing. Idempotent.
    fn close(&mut self, worker: &WorkerCtx, deadline: Instant) {
        if self.close_by.is_some() {
            return;
        }
        self.close_by = Some(deadline);
        match self.connection {
            Connection::Open | Connection::Answering { .. } => {
                let close = self.session.close_message();
                self.effects.send(close);
            }
            Connection::Opening => {
                self.connection = Connection::None;
                self.effects.disconnect(worker);
            }
            Connection::None => {}
        }
    }

    /// **The browser has exited**: the connection goes, then the folder the keeper
    /// reserved, retried, then the record — last.
    fn clean(&mut self, worker: &WorkerCtx) {
        self.effects.disconnect(worker);
        self.browser = None;
        let folder = self.job.record.folder.clone();
        let mut deleted = Err(String::new());
        for attempt in 0..crate::FOLDER_DELETION_TRIES {
            if attempt > 0 {
                self.effects.pause(worker, DELETION_PAUSE);
            }
            deleted = self.effects.delete_folder(worker, &folder);
            if deleted.is_ok() {
                break;
            }
        }
        if let Err(why) = deleted {
            self.report(KeeperReport::CleanupLeft(format!(
                "{} could not be deleted ({why}); the next start deletes it",
                folder.display()
            )));
            return;
        }
        let path = self.job.record_path.clone();
        match self.effects.remove_record(worker, &path) {
            Ok(()) => self.report(KeeperReport::Cleaned),
            Err(why) => self.report(KeeperReport::CleanupLeft(why)),
        }
    }
}

/// **What the ender is told** — by the window thread, straight: never through the
/// keeper's inbox, so nothing queued there stands before it.
#[derive(Debug)]
pub enum EnderCommand<B> {
    /// The browser, kept: the handle opened in its first controller's completion.
    Keep(B),
    /// The close has started: the browser ends by `deadline`.
    Close {
        /// When the kept handle ends it, if it has not exited.
        deadline: Instant,
    },
}

/// **The ender: the one holder of the kept handle, and the keeper of the close's
/// deadline** (Codex second review of the branch, item 5). A thread of its own,
/// doing nothing else: once it has both the browser and the deadline — in either
/// order — it waits for the exit until the deadline and no longer, then ends the
/// browser through the handle. No rewrite of the record, no deletion of a
/// download, no stalled send on the keeper's thread can make that late. It reports
/// the close's end once ([`KeeperReport::BrowserEnded`],
/// [`KeeperReport::BrowserLeftRunning`]), each report followed by `wake`.
///
/// Nobody left to tell it anything before both have come — the window thread let
/// go, or the browser's exit cleaned the entry — ends it with nothing done: a
/// browser no close was asked for is not ended.
pub fn end_by_deadline<B: KeptProcess>(
    worker: &WorkerCtx,
    inbox: &Receiver<EnderCommand<B>>,
    reports: &Sender<KeeperReport>,
    wake: &(dyn Fn() + Send + Sync),
) {
    let mut browser = None;
    let mut deadline = None;
    let (browser, deadline) = loop {
        match (browser.take(), deadline) {
            (Some(kept), Some(by)) => break (kept, by),
            (kept, _) => browser = kept,
        }
        match inbox.recv() {
            Ok(EnderCommand::Keep(kept)) => {
                browser.get_or_insert(kept);
            }
            Ok(EnderCommand::Close { deadline: by }) => {
                deadline.get_or_insert(by);
            }
            Err(_) => return,
        }
    };
    let report = if browser.exited_by(worker, deadline) {
        KeeperReport::BrowserEnded { terminated: false }
    } else {
        match browser.terminate() {
            Ok(()) => KeeperReport::BrowserEnded { terminated: true },
            Err(refused) => match refusal_stands(worker, &browser, refused) {
                None => KeeperReport::BrowserEnded { terminated: false },
                Some(why) => KeeperReport::BrowserLeftRunning(why),
            },
        }
    };
    let _ = reports.send(report);
    wake();
}

#[cfg(test)]
#[path = "blank_keeping_tests.rs"]
mod tests;
