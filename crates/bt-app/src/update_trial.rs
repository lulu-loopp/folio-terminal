//! **An update's trial writes nothing durable until its transaction is
//! committed, and says it is ready through a receipt the storage worker writes**
//! (`docs/plans/design/self-update-2026-09-16.md` revision (b): F-7, F-14 and
//! §(b).2's health paragraph; 0.4.6 ticket U-13).
//!
//! # The gate (F-7)
//!
//! A start the journal confirmed as a transaction's trial
//! ([`update_startup::trial`], U-12) is N: the new build, started by the
//! applier with a per-trial nonce, running on O's data while the transaction
//! can still roll back. **Everything durable a start would write is held back**
//! — the data folder and its documents, the integration marks, the Explorer and
//! toast registrations, the PSReadLine upgrade and `update-check.json` — so a
//! rollback leaves O's data exactly as O left it. Each writer asks one
//! predicate, [`defer`] (or [`writes_are_deferred`] where the answer only
//! chooses how to read), and the answer is `false` in every start that is not
//! a trial: there the gate is inert and nothing changes. [`Writer`] is the
//! inventory: one variant per writer, each naming its site.
//!
//! A deferred write is **not lost**. [`defer`] records its writer as pending in
//! memory; when the trial's watch reads `Committed` in the journal, the pending
//! writers are **released** — the window thread is woken and runs each of them
//! again ([`take_released`], the application's `release_trial_writes`). What
//! they write then is what the process holds then: the document as it stands,
//! the `$PROFILE` carry as it would run, not a replay of each held-back call.
//!
//! **A person's change held past the trial's end is said, not silently lost**
//! (0.4.8 E4, the clean VM's R3): a trial that ends before its watch reads
//! `Committed` — its window closed while its applier is dead, then a
//! recovery commits from its receipt — never writes what it held, and nothing
//! of the trial is left to merge forward by the time a commit is known (the
//! commit may be written by the older rescue build, and the start that
//! retires it removes the transaction's folder). So once a document a person
//! edits is held ([`Writer::is_a_persons_change`]), the watch marks the
//! transaction's folder (`H\<txn>\unkept`, `update_txn::Home::unkept`). The
//! A writer that commits with no live trial reads the final mark into
//! `Body::unkept`. A live trial's watch first takes the intermediate mark back
//! when it reads the commit and releases the changes, then removes its receipt
//! as the decision acknowledgement; the holder re-reads the mark before
//! retirement. Thus the journal records only the mark left by the final
//! decision, before a macOS retirement can remove the folder. The next start
//! says that the changes made before the commit were not kept
//! (`update_startup`).
//!
//! **The watch** is a worker of its own (`folio-trial-watch`, below normal):
//! one read of `H\journal.json` every [`WATCH_INTERVAL`] through `file_reads`
//! on [`Lane::UpdateJournal`], never a write, until the transaction is decided
//! ([`update_txn::trial_sight`]), from the frozen header alone: `outcome`
//! `committed` releases; a `terminal` class, the journal gone or naming
//! another transaction **drops** the
//! pending writes, and the gate stays shut for the rest of the process: the
//! process runs on, writing nothing, until the applier ends it (F-7's live-child
//! policy; nothing here ends a process). `diagnostics.log` is exempt (F-7), and
//! so are the other diagnostics a run writes about itself — a hang report, the
//! panic log — and the agent action log (`action_log_file`, L2), which are
//! append-only accounts, not state a later run reads.
//!
//! # The watchdog (0.4.7 ticket U-37, design revision (h) H.2 and H.4)
//!
//! A trial whose transaction is still undecided [`WATCHDOG`] (110 s) after its
//! watch began — longer than any lock holder alive takes to decide a trial it
//! watches — is watched by nobody: its applier could not record it or died,
//! or an exit guard started it with a nonce no journal records. It then hands
//! its transaction back — at 110, 220, 440 and 880 s, [`HAND_BACKS`] times at
//! most, never while the recovery it started before still runs: the recovery
//! build is started from the watch worker with the entrance's own line and
//! `--from-trial <pid>:<started>:<ready|unready>` ([`hand_back`]), only when
//! that rescue build is 0.4.7 or later. The recovery records this trial if its
//! receipt names it exactly and commits, ends it if it never became ready, and
//! otherwise defers. **The trial never ends itself.** An unreadable journal is
//! never handed back. A receipt the storage worker could not write is asked
//! again by the watch at each of its turns until it lands — no clock of its
//! own — and no longer once the watchdog is spent, or for U-35's reserved
//! trial once it no longer asks to commit itself (T-TRIAL-RECEIPT-RETRY).
//!
//! # Readiness and the receipt (F-14, (b).2)
//!
//! Only N gives evidence of health, and its evidence is a file,
//! `H\<txn>\health-<nonce>` = [`Receipt`] `{v, txn, nonce, pid, version}`. N is
//! ready once it holds the data directory's claim — taken through `try_claim`
//! and adopted into the claim table before anything asks who writes there
//! ([`take_the_claim`], §C.7) — **and** its first pane text has reached the
//! glass (the window's existing first-text edge). The window thread then asks
//! [`receipt_due`] once and hands the receipt to the **storage worker**, which
//! writes it create-new with `install_txn::durable_create` (flush file, rename
//! that never replaces, flush directory). The window thread never writes it.
//!
//! **The journal has one writer, the lock holder** — with one exception. N
//! writes only its receipt, except U-35's reserved trial (Windows; started
//! because the operating system refused the rescue copy every holder runs):
//! once ready, its watch takes the transaction lock and records `Committed`
//! from its own receipt as it is on disk, which must name this very process
//! (`update_apply::commit_last_trial`). A receipt that lands after the
//! journal says `RollbackIntent` is ignored **by rule** — the lock holder's rule
//! (`update_txn::next` refuses it; U-18/U-21 hold it), not this module's. A
//! rollback that is still `destructive` is therefore not an end here: its
//! trial holds its writes, and the one trial whose receipt can still count —
//! the one a lock holder starts over a `Stuck` transaction whose new bundle is
//! live (U-29b) — writes it and is released if that commits forward.

use std::collections::BTreeSet;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, mpsc};
use std::time::{Duration, Instant};

use bt_platform::file_reads::{self, Lane};
use bt_platform::install_flip::Running;
use bt_platform::install_txn;

use crate::persist;
use crate::update_apply::LastTrialCommit;
use crate::update_startup;
use crate::update_txn::{
    Actor, Effect, Home, Receipt, Role, Sight, TrialSight, TxnId, may, trial_sight,
};

/// **Every durable writer a start makes, each held back by the gate while the
/// start is a trial** — the inventory, one variant per writer and its site.
///
/// The order is the order a release runs them in: the folder before anything
/// written into it, the copies of refused documents before the documents that
/// would replace them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum Writer {
    /// The data folder's one-time move from its old name
    /// (`persist::storage_dir` → `relocate`). A trial keeps using the old
    /// folder, as a start whose move failed does; the move is left to the next
    /// start, because the folder is in use by then.
    DataFolderMove,
    /// The data folder itself, made by the stores that open in it
    /// (`SessionStore::open`, `SettingsStore::open`, `KeybindingsStore::open`,
    /// `ProfilesStore::open`, `PinsStore::open`).
    DataFolder,
    /// The copy of a document the read refused, kept beside it
    /// (`bt_persist`'s keeping, read with [`bt_persist::Keeping::Owed`]).
    RefusedCopies,
    /// `session.json` (`SessionStore::hand_over`) and the crash sentinel
    /// `session.lock` (`SessionStore::open`).
    Session,
    /// `settings.json` (`SettingsStore::write_now`), including the
    /// carry-forward `Runtime::create` makes.
    Settings,
    /// `keybindings.json` (`KeybindingsStore::store`).
    Keybindings,
    /// `profiles.json` (`ProfilesStore::store`).
    Profiles,
    /// `pins.json` (`PinsStore::store`).
    Pins,
    /// `grants.json` (`GrantStore::record_always`, `GrantStore::revoke_grant`; 0.5.0
    /// T-05-CARD): the person's *Always allow* answers and their revocations.
    Grants,
    /// `update-check.json` and its claim file: the check (`update::begin`) and
    /// every change to the file (`OfferState::transact`).
    UpdateCheck,
    /// The integration marks: the carry of Folio's old lines in the PowerShell
    /// profiles and the marks record it keeps — the carry pass's member
    /// `shell_integration::run_profile_lines_step` (0.4.10 plan row 68c; the
    /// startup migration until 0.4.7, the startup's observation until row 68c).
    ProfileMigration,
    /// The bash integration script a starting bash sources, written into the
    /// data folder (`shell_integration::script_path`).
    BashScript,
    /// The zsh integration directory a starting zsh is pointed at
    /// (`shell_integration::zdotdir_path`).
    ZshScripts,
    /// The PowerShell integration script a starting PowerShell loads, in the
    /// data folder (`shell_integration::powershell_script_for_birth`). Held
    /// back, a trial names the durable copy only when it already holds this
    /// build's bytes and otherwise writes its own copy under the system
    /// temporary directory; the release repairs the durable copy on a worker.
    PowerShellScript,
    /// Folio's PSReadLine module a Windows PowerShell pane loads, in the local
    /// data folder, and the launch's removal of the artefacts other builds left
    /// (`shell_integration::psreadline_module_for_birth`,
    /// T-INTEGRATION-INJECT-2-BUILD). Held back, a trial names the durable copy
    /// only when it already holds this build's bytes and otherwise writes its own
    /// under the system temporary directory, and removes nothing; the release
    /// prepares the durable copy on a worker.
    PsReadLineModule,
    /// The carry pass's repair and renewal of the Explorer package registration
    /// (`explorer_menu::run_package_step`; the gate is asked in
    /// `explorer_menu::probe_at_start`, U-25) and its rewrite of the classic verb
    /// (`context_menu::run_classic_step`, 0.4.10 plan row 68b, G6): both registrations name
    /// the old build until the trial is committed. Held back, both are still read and shown;
    /// the release runs the two Explorer members again.
    ExplorerRepair,
    /// The toast sender's identity in the registry (`<NotificationDesk as ToastDoor>::show` →
    /// `bt_platform::Notifier::register_identity`).
    ToastIdentity,
    /// The record of the recovered copies a start has said
    /// (`recovered::ANNOUNCED_RECORD`, written by `recovered::begin`'s worker before its toast):
    /// held back, the question is not asked, and the release asks it.
    RecoveredAnnouncement,
    /// **The system's restart registration** (`RegisterApplicationRestart`, through
    /// `FolioApp::register_for_restart`; T-RESTART-REGISTRATION, the coordinator's ruling of
    /// 2026-10-27 on review F4): not a file, but state the system keeps for this process, and
    /// what it does with it — start a plain Folio after a reboot — is a contender beside the
    /// logon entrance's `--update-recover` while the transaction can still roll back. Held back,
    /// a trial asks for it only once it is committed, and so the person's Folio; the release
    /// asks for it then (`register_restart_now`).
    RestartRegistration,
    /// **The start-time carry pass's repair of agent hooks** (`carry_pass`, its first member
    /// `agent_hooks_step`; the gate is asked on the pass's worker, 0.4.10 plan row 67b): the
    /// Claude Code, Codex and Copilot entries of a copy that is gone, or of this copy in an older
    /// shape, rewritten to this one. Held back, the scan still runs and its classification is
    /// shown; the release runs the pass again, which then writes.
    AgentHooksRepair,
    /// **The carry pass's removal of an update's entrance whose rescue program is gone**
    /// (`update_orphans::run_orphans_step`, 0.4.10 plan row 68b, R5 of 2026-11-04): a Windows
    /// `Run\FolioUpdate-*` value or a macOS update LaunchAgent no copy can answer. Held back,
    /// the entrances are still read and said; the release runs the sweep again. **And the removal
    /// of a macOS update home whose app is gone** (`update_homes::run_update_homes_step`, row 68e):
    /// held back, the recorded homes are still judged and said; the same release runs that member
    /// too.
    OrphanSweep,
    /// **The carry pass's re-pointing of the sign-in entry** (`start_at_sign_in::run_sign_in_step`,
    /// 0.4.10 plan row 22a, R7): the `Run\Folio` value of a copy that moved or is gone, rewritten
    /// to name this one. Held back, the entry is still read and the row shows it; the release runs
    /// the member again, which then writes. The switch's press is a person's and is not held.
    StartAtSignIn,
}

impl Writer {
    /// **Whether this writer holds a document a person edits** — the settings,
    /// the shortcuts, the profiles, the pins (0.4.8 E4): what was changed in
    /// them is lost if the trial ends before its commit. Every other writer is
    /// the start's own, and the next start makes it again.
    pub(crate) fn is_a_persons_change(self) -> bool {
        match self {
            Writer::Settings
            | Writer::Keybindings
            | Writer::Profiles
            | Writer::Pins
            | Writer::Grants => true,
            Writer::DataFolderMove
            | Writer::DataFolder
            | Writer::RefusedCopies
            | Writer::Session
            | Writer::UpdateCheck
            | Writer::ProfileMigration
            | Writer::BashScript
            | Writer::ZshScripts
            | Writer::PowerShellScript
            | Writer::PsReadLineModule
            | Writer::ExplorerRepair
            | Writer::ToastIdentity
            | Writer::RecoveredAnnouncement
            | Writer::RestartRegistration
            | Writer::AgentHooksRepair
            | Writer::OrphanSweep
            | Writer::StartAtSignIn => false,
        }
    }

    /// Every writer, in release order.
    #[cfg(test)]
    pub(crate) const ALL: [Writer; 22] = [
        Writer::DataFolderMove,
        Writer::DataFolder,
        Writer::RefusedCopies,
        Writer::Session,
        Writer::Settings,
        Writer::Keybindings,
        Writer::Profiles,
        Writer::Pins,
        Writer::Grants,
        Writer::UpdateCheck,
        Writer::ProfileMigration,
        Writer::BashScript,
        Writer::ZshScripts,
        Writer::PowerShellScript,
        Writer::PsReadLineModule,
        Writer::ExplorerRepair,
        Writer::ToastIdentity,
        Writer::RecoveredAnnouncement,
        Writer::RestartRegistration,
        Writer::AgentHooksRepair,
        Writer::OrphanSweep,
        Writer::StartAtSignIn,
    ];
}

/// **How often the trial's watch reads the journal** while its transaction is
/// undecided. A quarter of a second against a trial deadline of ninety
/// (`update_txn::TRIAL_DEADLINE_MS`): a commit is seen at once, and the read is
/// one small file.
pub(crate) const WATCH_INTERVAL: Duration = Duration::from_millis(250);

/// **How long a trial asks for the data directory's claim** before it gives up
/// (§C.7): the old build is letting go of it as the trial starts.
pub(crate) const CLAIM_WAIT: Duration = Duration::from_secs(30);

/// How often a trial asks for the claim again inside [`CLAIM_WAIT`].
const CLAIM_RETRY: Duration = Duration::from_millis(100);

/// How the trial's transaction was decided, once it was.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Decided {
    /// `Committed` was read: the pending writes are released.
    Committed,
    /// Decided otherwise, or gone: the pending writes are dropped and the gate
    /// stays shut.
    Ended,
}

/// A document whose refused bytes are owed a copy, and the read that keeps it.
type OwedCopy = (PathBuf, fn(&Path));

/// **The gate's state**, one per process ([`GATE`]); a test builds its own.
pub(crate) struct Gate {
    state: Mutex<GateState>,
}

#[derive(Default)]
struct GateState {
    decided: Option<Decided>,
    /// The writers held back so far, released or dropped together.
    pending: BTreeSet<Writer>,
    /// The documents whose refused bytes are owed a copy, each with the read
    /// that keeps it ([`Writer::RefusedCopies`]).
    owed_copies: Vec<OwedCopy>,
    /// What a commit released of them.
    released_copies: Vec<OwedCopy>,
    /// What a commit released and the window thread has not yet run.
    released: Vec<Writer>,
    /// The trial's claim was adopted into the claim table (§C.7).
    claim_adopted: bool,
    /// The receipt has been handed to the storage worker.
    receipt_handed: bool,
    /// Where the storage worker answers for the receipt; the watch reads it
    /// and says in the log what became of it.
    receipt_answer: Option<mpsc::Receiver<persist::ReceiptWritten>>,
    /// **The receipt as it was handed over** (U-37): what the watch writes
    /// again when the storage worker's write was refused.
    receipt_job: Option<ReceiptJob>,
    /// The storage worker's write was refused and the watch has not yet
    /// written it ([`Gate::write_owed_receipt`]).
    receipt_owed: bool,
    /// **A person's change was held** ([`Writer::is_a_persons_change`]) while
    /// the transaction was undecided: the watch owes the transaction's folder
    /// its mark (0.4.8 E4).
    persons_change_held: bool,
    /// How far the watch's write of that mark got.
    unkept: Unkept,
}

/// **How far the watch's write of the `unkept` mark got** (0.4.8 E4,
/// T-TRIAL-WATCH-REPEATS-BOUND).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Unkept {
    /// Nothing of it is at its name.
    #[default]
    Absent,
    /// **Its bytes are at its name and its folder's flush was refused**: a
    /// durable write refused at the folder's open or flush comes after its
    /// rename. Every reader of the mark reads it as there; what is still owed
    /// is the folder's flush alone.
    AtItsName,
    /// Written durably.
    Durable,
}

/// **What the watch still owes the `unkept` mark** ([`Gate::owes_unkept_mark`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MarkAsk {
    /// Its durable write: the whole order, or — once a refused rename kept its
    /// flushed temporary — that temporary's rename alone.
    Write,
    /// The flush of its folder alone: its bytes are at its name.
    FolderFlush,
}

impl Gate {
    pub(crate) const fn new() -> Self {
        Self {
            state: Mutex::new(GateState {
                decided: None,
                pending: BTreeSet::new(),
                owed_copies: Vec::new(),
                released_copies: Vec::new(),
                released: Vec::new(),
                claim_adopted: false,
                receipt_handed: false,
                receipt_answer: None,
                receipt_job: None,
                receipt_owed: false,
                persons_change_held: false,
                unkept: Unkept::Absent,
            }),
        }
    }

    fn state(&self) -> std::sync::MutexGuard<'_, GateState> {
        // Nothing panics while holding it; a poisoned gate would still hold
        // the right answer, so it is read through rather than propagated.
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Whether writes are held back, for a process that is (`trial`) or is not
    /// a trial.
    pub(crate) fn defers(&self, trial: bool) -> bool {
        trial && self.state().decided != Some(Decided::Committed)
    }

    /// **The one question every writer asks**: `true` — do not write, the
    /// writer is recorded as pending — or `false`, write as always.
    pub(crate) fn defer(&self, trial: bool, writer: Writer) -> bool {
        if !trial {
            return false;
        }
        let mut state = self.state();
        match state.decided {
            Some(Decided::Committed) => false,
            Some(Decided::Ended) => true,
            None => {
                state.pending.insert(writer);
                state.persons_change_held |= writer.is_a_persons_change();
                true
            }
        }
    }

    /// **What the watch owes the transaction's folder of its mark**, while a
    /// person's change is held and the transaction undecided: the whole write
    /// while nothing of it is at its name, its folder's flush alone once its
    /// bytes are; `None` once it is durable, or when nothing is owed.
    fn owes_unkept_mark(&self) -> Option<MarkAsk> {
        let state = self.state();
        if state.decided.is_some() || !state.persons_change_held {
            return None;
        }
        match state.unkept {
            Unkept::Absent => Some(MarkAsk::Write),
            Unkept::AtItsName => Some(MarkAsk::FolderFlush),
            Unkept::Durable => None,
        }
    }

    /// How far the watch's write of the mark got.
    fn mark_unkept(&self, unkept: Unkept) {
        self.state().unkept = unkept;
    }

    /// **Whether the mark is at its name**, durable or not, for the commit to
    /// take it back: every reader reads an unflushed mark as there.
    fn has_marked_unkept(&self) -> bool {
        self.state().unkept != Unkept::Absent
    }

    /// Record what the watch read. `true` when this decided the transaction as
    /// committed, so the caller wakes the window thread.
    fn decide(&self, sight: TrialSight) -> bool {
        let mut state = self.state();
        if state.decided.is_some() {
            return false;
        }
        match sight {
            TrialSight::Undecided => false,
            TrialSight::Committed => {
                state.decided = Some(Decided::Committed);
                let released: Vec<Writer> =
                    std::mem::take(&mut state.pending).into_iter().collect();
                state.released.extend(released);
                let copies = std::mem::take(&mut state.owed_copies);
                state.released_copies.extend(copies);
                true
            }
            TrialSight::Ended => {
                state.decided = Some(Decided::Ended);
                state.pending.clear();
                state.owed_copies.clear();
                false
            }
        }
    }

    /// The writers a commit released, in release order, once.
    pub(crate) fn take_released(&self) -> Vec<Writer> {
        let mut released = std::mem::take(&mut self.state().released);
        released.sort_unstable();
        released.dedup();
        released
    }

    /// A read refused `path` and left its copy owed; `keep` reads it again with
    /// the copy kept. `true` when it was recorded (a trial, undecided).
    fn owe_copy(&self, trial: bool, path: &Path, keep: fn(&Path)) -> bool {
        if !self.defer(trial, Writer::RefusedCopies) {
            return false;
        }
        let mut state = self.state();
        if state.decided.is_none() && !state.owed_copies.iter().any(|(owed, _)| owed == path) {
            state.owed_copies.push((path.to_path_buf(), keep));
        }
        true
    }

    /// The owed copies a commit released, once.
    fn take_released_copies(&self) -> Vec<OwedCopy> {
        std::mem::take(&mut self.state().released_copies)
    }

    /// The writers held back and not yet decided.
    #[cfg(test)]
    pub(crate) fn pending(&self) -> Vec<Writer> {
        self.state().pending.iter().copied().collect()
    }

    /// What the storage worker answered for the receipt, once it has — or, its
    /// answer's channel closed with nothing in it, that it never will: the worker
    /// failed on the write or ended before it (T-STORAGE-WORKER-ON-THE-SEAM).
    fn receipt_answered(&self) -> Option<ReceiptAnswer> {
        let mut state = self.state();
        let answered = match state.receipt_answer.as_ref()?.try_recv() {
            Ok(written) => ReceiptAnswer::Written(written),
            Err(mpsc::TryRecvError::Empty) => return None,
            Err(mpsc::TryRecvError::Disconnected) => ReceiptAnswer::Unanswered,
        };
        state.receipt_answer = None;
        Some(answered)
    }

    fn adopt_claim(&self) {
        self.state().claim_adopted = true;
    }

    /// Where the storage worker answers for the receipt it was handed.
    fn await_receipt(&self, answer: mpsc::Receiver<persist::ReceiptWritten>) {
        self.state().receipt_answer = Some(answer);
    }

    /// **Whether this trial became ready** — its receipt fell due: the claim
    /// adopted and its first pane text on the glass (U-37).
    fn ready(&self) -> bool {
        self.state().receipt_handed
    }

    /// **Ready, for a test's trial in a process of its own**: its claim
    /// adopted and its receipt fallen due, as a trial's first pane text makes
    /// it.
    #[cfg(test)]
    pub(crate) fn ready_for_a_test(&self) {
        self.adopt_claim();
        let _ = self.hand_receipt();
    }

    /// Keep the receipt as handed, for a write the watch owes again.
    fn keep_receipt(&self, job: ReceiptJob) {
        self.state().receipt_job = Some(job);
    }

    /// The storage worker's write of the receipt was refused: the watch owes
    /// it.
    fn owe_receipt(&self) {
        self.state().receipt_owed = true;
    }

    /// **The receipt written again when a write of it was refused** (U-37): a
    /// home that refused it — made read-only, a scanner's handle — may take it
    /// a moment later, and a receipt that never lands is a healthy trial nobody
    /// can commit. One ask: the watch asks at each of its turns ([`watch`]).
    /// `None` when nothing is owed; written by the one rule for what is
    /// already at the receipt's name ([`write_receipt`]).
    fn write_owed_receipt(&self) -> Option<Result<(), String>> {
        let job = {
            let state = self.state();
            if !state.receipt_owed {
                return None;
            }
            state.receipt_job.clone()?
        };
        let written = write_receipt(&job);
        if written.is_ok() {
            self.state().receipt_owed = false;
        }
        Some(written)
    }

    /// **The owed receipt is given up** — the watchdog is spent ([`watch`]).
    /// `true` when one was owed, so the watch says so once.
    fn give_up_owed_receipt(&self) -> bool {
        std::mem::take(&mut self.state().receipt_owed)
    }

    /// `true` once: the claim is adopted, the transaction undecided, and the
    /// receipt not yet handed over.
    fn hand_receipt(&self) -> bool {
        let mut state = self.state();
        let due = state.claim_adopted && state.decided.is_none() && !state.receipt_handed;
        if due {
            state.receipt_handed = true;
        }
        due
    }
}

/// This process's gate.
static GATE: Gate = Gate::new();

/// Whether this process is a trial (U-12's fact).
fn is_trial() -> bool {
    update_startup::trial().is_some()
}

/// **Whether the gate holds this process's writes**: it is a trial, or a start
/// that continues with its writes held because its transaction's rescue build
/// could not be started (`update_startup::is_held`, 0.4.8 E1). A held process
/// has no transaction of its own to wait for: no watch reads one, so nothing
/// it held back is ever released, and its pending writes are dropped when it
/// ends.
fn is_held_back() -> bool {
    is_trial() || update_startup::is_held()
}

/// **Whether this process's durable writes are held back now**: it is a trial
/// whose transaction has not been read as committed, or a held start. Always
/// `false` in any other start.
pub(crate) fn writes_are_deferred() -> bool {
    GATE.defers(is_held_back())
}

/// **Ask before a durable write**: `true` means do not write — the writer is
/// recorded as pending and runs again when the trial is committed (a held
/// start never is). Always `false` in any other start.
pub(crate) fn defer(writer: Writer) -> bool {
    GATE.defer(is_held_back(), writer)
}

/// **The name of a transaction's folder in the system's temporary directory**,
/// `folio-trial-<txn>`: what a trial, or a start holding its writes, stages there
/// in place of a durable write (the PowerShell integration script,
/// `shell_integration::trial_script_directory`). One name for every reader — the
/// writer, the retirement that removes it with its transaction, and the uninstall,
/// which finds the transaction in this copy's journal (0.4.8 G7).
pub(crate) fn temp_folder_name(txn: TxnId) -> String {
    format!("folio-trial-{txn}")
}

/// [`temp_folder_name`] in the temporary directory `temp`.
pub(crate) fn temp_folder(temp: &Path, txn: TxnId) -> PathBuf {
    temp.join(temp_folder_name(txn))
}

/// How a document is read in this process: a refused file's copy is owed while
/// writes are held back ([`Writer::RefusedCopies`]).
pub(crate) fn keeping() -> bt_persist::Keeping {
    if writes_are_deferred() {
        bt_persist::Keeping::Owed
    } else {
        bt_persist::Keeping::Now
    }
}

/// A read with [`keeping`] refused the document at `path` and left its copy
/// owed: record it, with `keep` — the same read with the copy kept — so a
/// commit reads the document again and keeps it before anything replaces it.
pub(crate) fn owe_copy(report: &bt_persist::ReadReport, path: &Path, keep: fn(&Path)) {
    if report.owes_a_copy() {
        GATE.owe_copy(is_held_back(), path, keep);
    }
}

/// **Keep the copies a commit released** — [`Writer::RefusedCopies`]'s
/// release, run before any document that would replace them is written.
pub(crate) fn keep_owed_copies() {
    for (path, keep) in GATE.take_released_copies() {
        keep(&path);
    }
}

/// **The writers a commit released**, for the window thread to run, once.
pub(crate) fn take_released() -> Vec<Writer> {
    GATE.take_released()
}

// ───────────────────────────────── the watch ─────────────────────────────────

/// **Start the trial's watch**, when this process is a trial: a worker reads
/// the journal every [`WATCH_INTERVAL`] until the transaction is decided, and
/// calls `wake` when a commit released the pending writes. Nothing at all
/// outside a trial.
pub(crate) fn begin_watch(wake: impl Fn() + Send + 'static) {
    let (Some((txn, nonce)), Some(home)) = (update_startup::trial(), update_startup::trial_home())
    else {
        return;
    };
    let journal = home.journal();
    let last = update_startup::is_last_trial();
    let started = bt_platform::spawn_at_priority(
        "folio-trial-watch",
        bt_platform::ThreadPriority::BelowNormal,
        move |ctx| {
            let mut commit = |say: &dyn Fn(&str)| {
                crate::update_apply::commit_last_trial(ctx, home, txn, nonce, say)
            };
            let mut hand_back =
                |ready: bool| hand_back(ctx, home, txn, ready, FROM_TRIAL_SINCE, &mut Detached);
            let mut watchdog = Watchdog {
                every: WATCHDOG,
                hand_back: &mut hand_back,
            };
            let own_commit: Option<&mut CommitItself<'_>> =
                if last { Some(&mut commit) } else { None };
            watch(
                &GATE,
                (
                    &journal,
                    Mark::on_disk(&home.unkept(txn)),
                    &home.receipt_path(txn, &nonce),
                ),
                txn,
                Cadence::every(WATCH_INTERVAL),
                Told::to_the_log(&wake),
                own_commit,
                &mut watchdog,
            );
        },
    );
    if let Err(error) = started {
        // No watch, so nothing will ever be released: the run writes nothing,
        // which is what a trial that is never committed does anyway.
        crate::diagnostics::stderr_line(format!(
            "BT_UPDATE_TRIAL no watch on {}: {error}",
            home.journal().display()
        ));
    }
}

/// **How long a trial's transaction may stay undecided before the trial hands
/// it back** (0.4.7 ticket U-37) — and again each time as long, while it stays
/// so. Derived from the road's own budgets: a lock holder that watches a trial
/// decides it by its deadline (`update_txn::TRIAL_DEADLINE_MS`, 90 s from the
/// launch), and has stopped a trial that gave no receipt within the stop's
/// two graces (5 s to quit, 5 s to end, `update_apply::Limits::PRODUCT`), its
/// rollback's declaration asked again for at most
/// `update_apply::JOURNAL_HELD_WITHIN` (10 s) before that. A trial still
/// undecided past their sum — 110 s — is watched by nobody alive: its applier
/// could not record it or died, or it was started by an exit guard with a
/// nonce no journal records (`update_apply::Opens::Trial`). The receipt
/// normally lands within seconds of the launch, so the watchdog is never the
/// way a healthy update ends.
pub(crate) const WATCHDOG: Duration = Duration::from_millis(crate::update_txn::TRIAL_DEADLINE_MS)
    .saturating_add(crate::update_apply::Limits::PRODUCT.quit_within)
    .saturating_add(crate::update_apply::Limits::PRODUCT.end_within)
    .saturating_add(crate::update_apply::JOURNAL_HELD_WITHIN);

/// **How many times a trial hands its transaction back** (design revision
/// (h) H.2): at `every`, 2 × `every`, 4 × `every` and 8 × `every` after its
/// watch began — 110 s, 220 s, 440 s and 880 s in the product — and never
/// again; the next start or logon decides after that.
pub(crate) const HAND_BACKS: u32 = 4;

/// **The trial's watchdog** (U-37, H.2): at each due time of an undecided
/// transaction, `hand_back` is called with whether this trial became ready
/// (its receipt fell due) and answers the recovery it started, if any, by pid
/// and start instant — in the product, [`hand_back`].
pub(crate) struct Watchdog<'a> {
    pub(crate) every: Duration,
    pub(crate) hand_back: &'a mut dyn FnMut(bool) -> Option<Running>,
}

/// **The watch's turn** (H.2 step 4): the pause between two turns, and what
/// runs at the end of each turn before it — nothing in the product
/// ([`Cadence::every`]); in a test, the world's moves between two turns, so the
/// test counts turns rather than time.
pub(crate) struct Cadence<'a> {
    pub(crate) interval: Duration,
    pub(crate) between: Option<&'a mut dyn FnMut()>,
}

impl Cadence<'_> {
    /// A turn every `interval`, with nothing between.
    pub(crate) const fn every(interval: Duration) -> Self {
        Self {
            interval,
            between: None,
        }
    }
}

/// **The `unkept` mark's two asks of the disk** (0.4.8 E4,
/// T-TRIAL-WATCH-REPEATS-BOUND): the mark's durable write, and the last step
/// of one alone — the flush of the folder the mark is in — owed when a write
/// was refused at that step with its bytes already at the mark's name. In the
/// product, [`OnDisk`]; a test counts them.
pub(crate) trait MarkDisk {
    /// **The durable write of `bytes` to `mark`, not yet asked** — in the
    /// product an `install_txn::DurableWrite`, which the watch keeps and asks
    /// at each of its turns until it lands (T-UNKEPT-MARK-ONE-DURABLE-WRITE).
    fn write<'d>(&'d self, mark: &Path, bytes: &[u8]) -> Box<dyn MarkWrite + 'd>;

    /// `install_txn::flush_directory_on_disk` of the folder `mark` is in.
    ///
    /// # Errors
    /// The step it stopped at.
    fn flush_folder(&self, mark: &Path) -> Result<(), install_txn::Failure>;
}

/// **One durable write of the mark, asked again until it lands**
/// (T-UNKEPT-MARK-ONE-DURABLE-WRITE): `install_txn::DurableWrite`'s contract —
/// a refused rename keeps the flushed temporary and the next ask is that rename
/// alone; a write dropped before its rename landed removes its temporary.
pub(crate) trait MarkWrite {
    /// One ask: the whole durable order — a temporary beside the mark, the
    /// bytes, its flush, the rename, the folder's flush — or, after a refused
    /// rename, the kept temporary's rename, then the folder's flush.
    ///
    /// # Errors
    /// The step it stopped at.
    fn ask(&mut self) -> Result<(), install_txn::Failure>;
}

impl MarkWrite for install_txn::DurableWrite {
    fn ask(&mut self) -> Result<(), install_txn::Failure> {
        install_txn::DurableWrite::ask(self)
    }
}

/// The mark asked of the disk itself, through the `install_txn` doors.
pub(crate) struct OnDisk;

impl MarkDisk for OnDisk {
    fn write<'d>(&'d self, mark: &Path, bytes: &[u8]) -> Box<dyn MarkWrite + 'd> {
        Box::new(install_txn::DurableWrite::new(mark, bytes))
    }

    fn flush_folder(&self, mark: &Path) -> Result<(), install_txn::Failure> {
        install_txn::flush_directory_on_disk(install_txn::directory_of(mark))
    }
}

/// **Whether a refused durable write of the mark left its bytes at its name**:
/// refused at its folder's open or flush, which come after its rename.
fn left_at_its_name(failure: &install_txn::Failure) -> bool {
    matches!(
        failure.stage,
        install_txn::Stage::OpenDirectory | install_txn::Stage::FlushDirectory
    )
}

/// **The transaction's `unkept` mark, as the watch asks for it**: where it is
/// (`update_txn::Home::unkept`), the disk it is asked of, and the write the
/// watch keeps asking while nothing of it is at its name.
pub(crate) struct Mark<'a> {
    path: &'a Path,
    disk: &'a dyn MarkDisk,
    /// **The mark's write, made at its first ask and asked again at each turn
    /// until its rename lands or the transaction is decided**
    /// (T-UNKEPT-MARK-ONE-DURABLE-WRITE): while its rename is refused it keeps
    /// its temporary, written and flushed once, so a held turn is one rename.
    /// The watch's own: no reader of the mark sees it — a temporary beside the
    /// mark leaves the mark's name as empty as no write at all.
    staged: Option<Box<dyn MarkWrite + 'a>>,
}

impl<'a> Mark<'a> {
    /// The mark at `path`, asked of the disk itself ([`OnDisk`]).
    pub(crate) const fn on_disk(path: &'a Path) -> Self {
        Self::asked_of(path, &OnDisk)
    }

    /// The mark at `path`, asked of `disk`.
    pub(crate) const fn asked_of(path: &'a Path, disk: &'a dyn MarkDisk) -> Self {
        Self {
            path,
            disk,
            staged: None,
        }
    }

    /// **One ask of the mark's write, naming this build's version** (0.4.8 E5:
    /// what a rollback's card names): the write kept from an earlier turn, or
    /// one made now. Kept while nothing of it is at the mark's name; once its
    /// rename landed — durable, or refused at its folder's open or flush — it
    /// has nothing left to ask, and goes.
    fn ask_write(&mut self) -> Result<(), install_txn::Failure> {
        let (path, disk) = (self.path, self.disk);
        let asked = self
            .staged
            .get_or_insert_with(|| disk.write(path, crate::version::VERSION.as_bytes()))
            .ask();
        if asked.as_ref().map_or_else(left_at_its_name, |()| true) {
            self.staged = None;
        }
        asked
    }

    /// The flush of the folder the mark is in, alone.
    fn flush_folder(&self) -> Result<(), install_txn::Failure> {
        self.disk.flush_folder(self.path)
    }

    /// **The transaction is decided: the mark is asked no more.** A write
    /// whose rename never landed goes, and its kept temporary with it.
    fn decided(&mut self) {
        self.staged = None;
    }
}

/// **What the watch tells**: the window thread, woken when a commit released
/// the held writes, and the log, every line the watch says — in the product
/// `diagnostics.log` through standard error ([`Told::to_the_log`]); a test
/// keeps the lines.
pub(crate) struct Told<'a> {
    pub(crate) wake: &'a dyn Fn(),
    pub(crate) say: &'a dyn Fn(&str),
}

impl<'a> Told<'a> {
    /// `wake`, and every line to standard error.
    pub(crate) const fn to_the_log(wake: &'a dyn Fn()) -> Self {
        Self {
            wake,
            say: &say_to_the_log,
        }
    }
}

/// One line of the watch to standard error, which a run's diagnostics keep.
fn say_to_the_log(line: &str) {
    crate::diagnostics::stderr_line(line.to_string());
}

/// **A repetition's refusals in a row** (C3): the asks refused since the
/// first, and the last refusal. Its first refusal is said, and its end once,
/// with both.
#[derive(Default)]
struct Streak {
    refused: u32,
    last: Option<String>,
}

impl Streak {
    /// An ask was refused: `true` for the streak's first, which is said.
    fn refused(&mut self, refusal: String) -> bool {
        self.refused += 1;
        self.last.replace(refusal).is_none()
    }

    /// Whether a refusal is the last answer.
    fn is_open(&self) -> bool {
        self.last.is_some()
    }

    /// The streak ends: how many asks it refused and the last refusal, once.
    fn end(&mut self) -> Option<(u32, String)> {
        let last = self.last.take()?;
        Some((std::mem::take(&mut self.refused), last))
    }
}

/// A watchdog that does not fire within any test.
#[cfg(test)]
pub(crate) fn watchdog_asleep() -> Watchdog<'static> {
    Watchdog {
        every: Duration::from_secs(3600),
        hand_back: Box::leak(Box::new(|_: bool| None)),
    }
}

/// **U-35's reserved trial asking to commit itself** — in the product
/// `update_apply::commit_last_trial`; a test answers what it is told. What
/// the ask says on its way (a held journal's rounds) goes through the `say`
/// it is handed, which the watch quiets for every ask of a refused streak
/// after its first.
pub(crate) type CommitItself<'a> =
    dyn FnMut(&dyn Fn(&str)) -> Result<crate::update_apply::LastTrialCommit, String> + 'a;

/// **What one read of the journal told the watch** (H.2 step 2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Read {
    /// The header, or no journal at all.
    Seen(TrialSight),
    /// Any other read error: not an answer about the transaction.
    Unreadable,
}

/// **The watch's loop** (design revision (h) H.2, as revision (m) amends step
/// 1), each turn in this order, until the transaction is decided: (1) the
/// receipt — the storage worker's answer taken; a refused receipt asked again,
/// create-new, once at each turn — the watch's own cadence, no clock of its
/// own — while the watchdog is not spent, and given up, said once, when it is:
/// the watchdog's life is the re-ask's declared bound, past which the watch
/// makes no hand-back a landed receipt would commit and the next start or
/// logon decides (T-TRIAL-RECEIPT-RETRY); for U-35's reserved trial, which no
/// holder adopts, the bound is instead the life of `commit_itself`, the one
/// road its receipt pays off on (round 2); (2) the
/// journal read — a header decides, `NotFound` is the end, **any other error
/// is `Unreadable`** and skips neither step 1 nor step 3; (3) the watchdog —
/// at each of its [`HAND_BACKS`] due times, an `Undecided` transaction is
/// handed back, single-flight (not while the recovery an earlier hand-back
/// started still runs, by pid and start instant), and an `Unreadable` one is
/// not (no holder could read it either); (4) the pause, `cadence`. Read-only on the
/// journal — its writer is the lock holder — **except for U-35's reserved
/// trial** (`commit_itself`, U-35 round 2): once this trial is ready (its
/// receipt fell due), between steps 1 and 2 it asks to commit itself on that
/// receipt, each turn until it is `Committed` (released at once), or the
/// journal no longer waits for it (it never asks again) — bounded by the
/// decision alone, because it is the only road to its own commit. It is the
/// one trial no holder can adopt — every holder runs the rescue copy the
/// operating system refused — so without it a healthy trial would keep
/// nothing. A refused ask says its first refusal, with what the ask said on
/// its way; the asks after it in the same streak are quiet — a change of
/// refusal among them is summarised by the streak's end, which names the last
/// — except the ask that ends the streak, which says what it said on its way
/// before the streak's end is said, once (T-TRIAL-WATCH-REPEATS-BOUND). With
/// no decision in this process, both repetitions last as long as the process.
/// **And the mark** (0.4.8
/// E4): after step 1, while a person's change is held and the transaction
/// undecided, `unkept` is written once, naming this build's version (0.4.8
/// E5: what a rollback's card names), asked again at each turn while it is
/// refused, until the decision — no count and no clock: the mark is read only
/// at or after the decision, and the card is lost without it. One write is made
/// and kept across the turns: a refused rename keeps its temporary, written and
/// flushed once, so each held turn is that rename alone, and the decision drops
/// a write that never landed, with its temporary
/// (T-UNKEPT-MARK-ONE-DURABLE-WRITE). A write refused
/// after its rename (at its folder's open or flush) left the bytes at the
/// mark's name: from then on only the folder's flush is asked, never the whole
/// write again (T-TRIAL-WATCH-REPEATS-BOUND). The first refusal is said, the
/// ask whose rename put the bytes at its name is said too, and the streak's
/// end once, naming the last refusal. A commit read takes a mark at its name back, flushed
/// or not, then removes the receipt as the holder's acknowledgement that this
/// decision is final.
pub(crate) fn watch(
    gate: &Gate,
    (journal, mut mark, receipt): (&Path, Mark<'_>, &Path),
    txn: TxnId,
    cadence: Cadence<'_>,
    told: Told<'_>,
    mut commit_itself: Option<&mut CommitItself<'_>>,
    watchdog: &mut Watchdog<'_>,
) {
    let Cadence {
        interval,
        mut between,
    } = cadence;
    let Told { wake, say } = told;
    let unkept = mark.path;
    let begun = Instant::now();
    let mut spent: u32 = 0;
    let mut recovery: Option<Running> = None;
    let mut unreadable_since: Option<Instant> = None;
    // The watch's own asks of a refused receipt, and the last refusal: said
    // once, at the streak's end (C3).
    let mut receipt_asks: u32 = 0;
    let mut receipt_refusal = String::new();
    // U-35's reserved trial: its receipt's re-ask lives as long as its own
    // commit is asked, and its give-up says that commit ended.
    let reserved = commit_itself.is_some();
    // The refusals in a row of the reserved trial's own commit and of the
    // mark: each said at its first and at its end (C3).
    let mut commit_refusals = Streak::default();
    let mut mark_refusals = Streak::default();
    let mut taking_back: Option<Instant> = None;
    let mut acknowledging: Option<Instant> = None;
    loop {
        // A commit was read and the mark is still to be taken back: only
        // that, each turn, until it goes or the window passes (0.4.8 E4).
        'turn: {
            if let Some(until) = taking_back {
                if mark_taken_back(unkept, txn, until, say) {
                    taking_back = None;
                    acknowledging = Some(Instant::now() + crate::update_apply::JOURNAL_HELD_WITHIN);
                } else {
                    break 'turn;
                }
            }
            if let Some(until) = acknowledging {
                if decision_acknowledged(receipt, txn, until, say) {
                    return;
                }
                break 'turn;
            }
            // (1) The receipt. One the storage worker left unanswered — it failed on the write
            // or ended — is owed like a refused one, and asked again below, at this turn and
            // each one after, on the watch's own cadence.
            match gate.receipt_answered() {
                Some(ReceiptAnswer::Written(written)) => match written.result {
                    Ok(()) => say(&format!(
                        "BT_UPDATE_TRIAL receipt of {txn} written by {:?}",
                        written.by
                    )),
                    Err(error) => {
                        say(&format!(
                            "BT_UPDATE_TRIAL receipt of {txn} not written by {:?}: {error}; the watch asks again at each of its turns, while its watchdog runs or, for the reserved trial, while it asks to commit itself",
                            written.by
                        ));
                        receipt_refusal = error;
                        gate.owe_receipt();
                    }
                },
                Some(ReceiptAnswer::Unanswered) => {
                    receipt_refusal = RECEIPT_UNANSWERED.to_owned();
                    say(&format!(
                        "BT_UPDATE_TRIAL receipt of {txn} not written: {receipt_refusal}; the watch asks again at each of its turns, while its watchdog runs or, for the reserved trial, while it asks to commit itself"
                    ));
                    gate.owe_receipt();
                }
                None => {}
            }
            // The bound: the watchdog's life for an ordinary trial, whose
            // landed receipt a holder or a hand-back's recovery adopts; for
            // U-35's reserved trial, which no holder adopts, the life of its
            // own commit — asked while `commit_itself` is.
            if spent < HAND_BACKS || commit_itself.is_some() {
                match gate.write_owed_receipt() {
                    Some(Ok(())) => {
                        receipt_asks += 1;
                        say(&format!(
                            "BT_UPDATE_TRIAL receipt of {txn} written by the trial's watch at its ask {receipt_asks}"
                        ));
                    }
                    Some(Err(refusal)) => {
                        receipt_asks += 1;
                        receipt_refusal = refusal;
                    }
                    None => {}
                }
            } else if gate.give_up_owed_receipt() {
                if reserved {
                    say(&format!(
                        "BT_UPDATE_TRIAL receipt of {txn} still refused after {receipt_asks} asks of the trial's watch: {receipt_refusal}; this trial no longer asks to commit itself, so no receipt can commit it, and it is not asked again"
                    ));
                } else if receipt_asks == 0 {
                    say(&format!(
                        "BT_UPDATE_TRIAL receipt of {txn} refused by the storage worker after the watchdog was spent: {receipt_refusal}; the watch does not ask it again, and the next start or logon decides"
                    ));
                } else {
                    say(&format!(
                        "BT_UPDATE_TRIAL receipt of {txn} still refused after {receipt_asks} asks of the trial's watch: {receipt_refusal}; the watchdog is spent, so it is not asked again, and the next start or logon decides"
                    ));
                }
            }
            // The mark that a person's change is held until the commit: the
            // whole write, or its folder's flush alone once its bytes are at
            // its name.
            if let Some(ask) = gate.owes_unkept_mark() {
                ask_unkept_mark(gate, &mut mark, ask, &mut mark_refusals, txn, say);
            }
            // U-35's reserved trial, once ready: the ordinary readiness edge, and
            // what commits is the receipt as it is on disk, under the lock.
            if gate.ready()
                && let Some(commit) = commit_itself.as_deref_mut()
            {
                // An ask after the first of a refused streak says nothing on
                // its way unless it ends the streak: its refusal is
                // summarised by the streak's end.
                let quiet = commit_refusals.is_open();
                let held_back = std::cell::RefCell::new(Vec::new());
                let answer = commit(&|line: &str| {
                    if quiet {
                        held_back.borrow_mut().push(line.to_owned());
                    } else {
                        say(line);
                    }
                });
                // The ask that ends a refused streak says what it said on its
                // way (the hold it outlasted), then the streak's end.
                if let Ok(answered) = &answer
                    && *answered != LastTrialCommit::Pending
                    && let Some((refused, last)) = commit_refusals.end()
                {
                    for line in held_back.take() {
                        say(&line);
                    }
                    say(&format!(
                        "BT_UPDATE_TRIAL transaction {txn}: its own commit was refused at {refused} asks of the trial's watch, the last: {last}; then it answered {answered:?}"
                    ));
                }
                match answer {
                    Ok(LastTrialCommit::Committed) => {
                        if gate.decide(TrialSight::Committed) {
                            say(&format!(
                                "BT_UPDATE_TRIAL transaction {txn} is committed by its own receipt; its writes are released"
                            ));
                            wake();
                        }
                        mark_decided(&mut mark, &mut mark_refusals, gate, txn, say);
                        if !gate.has_marked_unkept() {
                            acknowledging =
                                Some(Instant::now() + crate::update_apply::JOURNAL_HELD_WITHIN);
                            break 'turn;
                        }
                        taking_back =
                            Some(Instant::now() + crate::update_apply::JOURNAL_HELD_WITHIN);
                        break 'turn;
                    }
                    Ok(LastTrialCommit::Pending) => {}
                    Ok(LastTrialCommit::NotItsOwn) => commit_itself = None,
                    Ok(LastTrialCommit::StoodAside) => {
                        say(&format!(
                            "BT_UPDATE_TRIAL transaction {txn}: the journal is one this build cannot read whole; it is not committed by itself, and the build that wrote it decides"
                        ));
                        commit_itself = None;
                    }
                    Ok(LastTrialCommit::Unprovable) => {
                        say(&format!(
                            "BT_UPDATE_TRIAL transaction {txn}: this process cannot read its own start instant, so its receipt names nobody; it is not committed by itself, and a recovery decides"
                        ));
                        commit_itself = None;
                    }
                    Err(error) => {
                        if commit_refusals.refused(error.clone()) {
                            say(&format!(
                                "BT_UPDATE_TRIAL transaction {txn} could not be committed by its own receipt: {error}; the watch asks again at each of its turns until the transaction is decided"
                            ));
                        }
                    }
                }
            }
            // (2) The journal.
            let read = match file_reads::read(Lane::UpdateJournal, journal) {
                Ok(bytes) => Read::Seen(trial_sight(Some(&bytes), &txn)),
                Err(error) if error.kind() == io::ErrorKind::NotFound => {
                    Read::Seen(trial_sight(None, &txn))
                }
                // Held by its writer for the instant of a rename, or a share that
                // stopped answering: not an answer about the transaction.
                Err(_) => Read::Unreadable,
            };
            if let Read::Seen(TrialSight::Committed | TrialSight::Ended) = read
                && let Some((refused, last)) = commit_refusals.end()
            {
                say(&format!(
                    "BT_UPDATE_TRIAL transaction {txn}: its own commit was refused at {refused} asks of the trial's watch, the last: {last}; the journal decided it"
                ));
            }
            match read {
                Read::Seen(sight @ TrialSight::Committed) => {
                    if gate.decide(sight) {
                        say(&format!(
                            "BT_UPDATE_TRIAL transaction {txn} is committed; its writes are released"
                        ));
                        wake();
                    }
                    mark_decided(&mut mark, &mut mark_refusals, gate, txn, say);
                    if !gate.has_marked_unkept() {
                        acknowledging =
                            Some(Instant::now() + crate::update_apply::JOURNAL_HELD_WITHIN);
                        break 'turn;
                    }
                    taking_back = Some(Instant::now() + crate::update_apply::JOURNAL_HELD_WITHIN);
                    break 'turn;
                }
                Read::Seen(sight @ TrialSight::Ended) => {
                    gate.decide(sight);
                    say(&format!(
                        "BT_UPDATE_TRIAL transaction {txn} ended without a commit; this run writes nothing"
                    ));
                    mark_decided(&mut mark, &mut mark_refusals, gate, txn, say);
                    return;
                }
                Read::Seen(TrialSight::Undecided) => unreadable_since = None,
                Read::Unreadable => {
                    unreadable_since.get_or_insert_with(Instant::now);
                }
            }
            // (3) The watchdog.
            if spent < HAND_BACKS && Instant::now() >= begun + watchdog.every * (1 << spent) {
                spent += 1;
                if let Some(since) = unreadable_since {
                    say(&format!(
                        "BT_UPDATE_TRIAL transaction {txn}: the journal has been unreadable for {} s; it is not handed back",
                        since.elapsed().as_secs()
                    ));
                } else if recovery.is_some_and(bt_platform::install_flip::still_running) {
                    say(&format!(
                        "BT_UPDATE_TRIAL transaction {txn} is undecided; the recovery handed it before still runs"
                    ));
                } else {
                    recovery = (watchdog.hand_back)(gate.ready());
                }
                if spent == HAND_BACKS {
                    say(&format!(
                        "BT_UPDATE_TRIAL transaction {txn}: the watchdog is spent; the next start or logon decides"
                    ));
                }
            }
        }
        // (4) The pause.
        if let Some(between) = between.as_deref_mut() {
            between();
        }
        std::thread::sleep(interval);
    }
}

/// **One ask of the `unkept` mark** (0.4.8 E4, T-TRIAL-WATCH-REPEATS-BOUND):
/// `ask` of `mark` — its write, the one kept across turns while its rename is
/// refused (T-UNKEPT-MARK-ONE-DURABLE-WRITE), or its folder's flush alone.
/// Durable, it is said, with the asks it took after a refusal; refused after
/// its rename — at its folder's open or flush — its bytes are at its name, and
/// what is owed from then on is that flush alone. The streak's first refusal
/// is said.
fn ask_unkept_mark(
    gate: &Gate,
    mark: &mut Mark<'_>,
    ask: MarkAsk,
    refusals: &mut Streak,
    txn: TxnId,
    say: &dyn Fn(&str),
) {
    let asked = match ask {
        MarkAsk::Write => mark.ask_write(),
        MarkAsk::FolderFlush => mark.flush_folder(),
    };
    match asked {
        Ok(()) => {
            gate.mark_unkept(Unkept::Durable);
            let after = refusals.end().map_or(String::new(), |(refused, _)| {
                format!(
                    ", at the watch's ask {} after {refused} refused",
                    refused + 1
                )
            });
            say(&format!(
                "BT_UPDATE_TRIAL transaction {txn}: a change made in this trial is held until the commit; {} says so meanwhile{after}",
                mark.path.display()
            ));
        }
        Err(failure) => {
            let at_its_name = left_at_its_name(&failure);
            if at_its_name {
                gate.mark_unkept(Unkept::AtItsName);
            }
            let refusal = failure.to_string();
            let first = refusals.refused(refusal.clone());
            // Said at the streak's first refusal, and at the ask whose rename
            // put the bytes at the mark's name: what is asked changes then,
            // to its folder's flush alone. Other changes of refusal within a
            // streak are summarised by its end, which names the last.
            if first || (at_its_name && ask == MarkAsk::Write) {
                let next = if at_its_name {
                    "its bytes are at its name, and the watch asks its folder's flush again at each of its turns until the transaction is decided"
                } else {
                    "the watch asks again at each of its turns until the transaction is decided"
                };
                say(&format!(
                    "BT_UPDATE_TRIAL transaction {txn}: a change made in this trial is held and {refusal}; {next}"
                ));
            }
        }
    }
}

/// **The decision ends the mark's asks** — its write, if its rename never
/// landed, goes, and the temporary it kept with it
/// (T-UNKEPT-MARK-ONE-DURABLE-WRITE); and its refusals end, said once when the
/// mark was still refused: where it stands, and what that means for the card.
fn mark_decided(
    mark: &mut Mark<'_>,
    streak: &mut Streak,
    gate: &Gate,
    txn: TxnId,
    say: &dyn Fn(&str),
) {
    mark.decided();
    let Some((refused, last)) = streak.end() else {
        return;
    };
    let stands = if gate.has_marked_unkept() {
        "its bytes are at its name, not known to be durable"
    } else {
        "it was never written, so a rollback does not say that the changes were not kept"
    };
    say(&format!(
        "BT_UPDATE_TRIAL transaction {txn}: the mark that a change is held was refused at {refused} asks of the trial's watch, the last: {last}; the transaction is decided, and {stands}"
    ));
}

/// **The commit was read: the mark that a person's change is held goes**
/// (0.4.8 E4) — the change is released with the rest. One ask; the watch asks
/// again at its next turn while a removal is refused (a scanner still reading
/// the mark it just saw written) and `until` — a journal write's window
/// (`update_apply::JOURNAL_HELD_WITHIN`) after the commit was read — has not
/// passed. `true` when the watch is done: the mark is gone, or it could not
/// be taken back in time, which is said; the mark then outlives the commit,
/// and the start that retires the transaction says the changes were not kept
/// although they were written.
fn mark_taken_back(unkept: &Path, txn: TxnId, until: Instant, say: &dyn Fn(&str)) -> bool {
    match install_txn::durable_remove(unkept) {
        Ok(()) => true,
        Err(_) if Instant::now() < until => false,
        Err(failure) => {
            say(&format!(
                "BT_UPDATE_TRIAL transaction {txn} is committed, and its mark could not be taken back: {failure}"
            ));
            true
        }
    }
}

/// The live trial has made the commit decision and dealt with its mark. Its
/// receipt is no longer evidence another holder needs once `Committed` is
/// durable, so removing it acknowledges that the holder may re-read the mark
/// and retire the transaction. A refused removal is retried for the same
/// window as the mark; if it remains, the holder preserves the transaction
/// rather than guessing.
fn decision_acknowledged(receipt: &Path, txn: TxnId, until: Instant, say: &dyn Fn(&str)) -> bool {
    match install_txn::durable_remove(receipt) {
        Ok(()) => true,
        Err(_) if Instant::now() < until => false,
        Err(failure) => {
            say(&format!(
                "BT_UPDATE_TRIAL transaction {txn} made its commit decision, but could not acknowledge it: {failure}"
            ));
            true
        }
    }
}

// ───────────────────────────── the claim and the receipt ─────────────────────────────

/// **What a start's ask for the data directory's claim came to**
/// ([`take_the_claim`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Claimed {
    /// Not a trial, or a trial whose claim is adopted: the start goes on.
    Ours,
    /// **A stand-in for U-35's reserved trial handed its launch to the Folio
    /// holding the claim** (0.4.8 E3) — that trial took it: the start leaves
    /// with this code.
    HandedOver(i32),
    /// **A stand-in that neither had the claim nor was taken by its holder
    /// within the wait** (0.4.8 E3): it stood down — no trial, its writes
    /// held — and opens its own window; the line is for `diagnostics.log`.
    StoodDown(String),
    /// A trial a holder launched that did not have the claim within the wait
    /// (§C.7): it does not start; the line to say.
    NotHad(String),
}

/// **A trial takes the data directory's claim before anything asks who writes
/// there** (§C.7): `persist::try_claim` every [`CLAIM_RETRY`] for up to
/// [`CLAIM_WAIT`] — the old build is letting go of it — then
/// `persist::adopt_claim`, so `is_writer_of` answers "this process" from the
/// first time it is asked. [`Claimed::Ours`] at once outside a trial.
///
/// **A trial a holder launched** that does not have it within the wait does
/// not start and does not hand itself to the holder ([`Claimed::NotHad`]) —
/// §C.7: the caller leaves with a failure, and the applier, which sees its
/// trial gone without a receipt, rolls back.
///
/// **A person's start that stands in for U-35's reserved trial**
/// (`update_startup::stands_in`, 0.4.8 E3) is a second start when the claim is
/// held: the reserved trial already runs. Each time the claim is refused as
/// held, its launch is offered to that holder (`offer`: the launch wire's
/// hand-over, `launch_wire::hand_over`) — taken, the start leaves
/// ([`Claimed::HandedOver`]); still not taken at the wait's end, it stands
/// down (`update_startup::stand_down`) and opens its own window, not as the
/// trial, its writes held ([`Claimed::StoodDown`]). It never leaves with
/// nothing shown.
pub(crate) fn take_the_claim(storage: &Path, offer: impl FnMut() -> Option<i32>) -> Claimed {
    take_the_claim_for(storage, CLAIM_WAIT, offer)
}

/// [`take_the_claim`] for this process with the wait handed in — the
/// product's is [`CLAIM_WAIT`]; a test's own process waits for nothing.
pub(crate) fn take_the_claim_for(
    storage: &Path,
    wait: Duration,
    offer: impl FnMut() -> Option<i32>,
) -> Claimed {
    if !is_trial() {
        return Claimed::Ours;
    }
    let stand_in = update_startup::stands_in();
    let claimed = take_the_claim_within(&GATE, storage, wait, stand_in, offer);
    if let Claimed::StoodDown(_) = &claimed {
        update_startup::stand_down();
    }
    claimed
}

/// [`take_the_claim`]'s rule over `gate`, `storage` and `wait`, for a start
/// that is (`stand_in`) or is not a stand-in for the reserved trial. Every
/// effect but the claim and the offer is the caller's: it does not stand the
/// process down.
pub(crate) fn take_the_claim_within(
    gate: &Gate,
    storage: &Path,
    wait: Duration,
    stand_in: bool,
    mut offer: impl FnMut() -> Option<i32>,
) -> Claimed {
    let deadline = Instant::now() + wait;
    loop {
        match persist::try_claim(storage) {
            Ok(claim) => {
                persist::adopt_claim(storage, claim);
                gate.adopt_claim();
                return Claimed::Ours;
            }
            Err(refusal) => {
                if stand_in
                    && matches!(refusal, bt_platform::instance::ClaimRefusal::Held)
                    && let Some(code) = offer()
                {
                    return Claimed::HandedOver(code);
                }
                if Instant::now() >= deadline {
                    let not_had = format!(
                        "BT_UPDATE_TRIAL {} was not free within {} s ({refusal:?})",
                        storage.display(),
                        wait.as_secs()
                    );
                    return if stand_in {
                        Claimed::StoodDown(format!(
                            "{not_had}; the update's reserved trial holds it and did not take this launch, so Folio opens a window of its own, not as the trial, its writes held"
                        ))
                    } else {
                        Claimed::NotHad(format!("{not_had}; this trial does not start"))
                    };
                }
                std::thread::sleep(CLAIM_RETRY);
            }
        }
    }
}

/// **The trial's receipt, to be written by the storage worker**: where, the
/// bytes (v1, frozen), and the transaction's journal and id, whose phase at
/// the write is held to the rights table ([`write_receipt`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ReceiptJob {
    pub(crate) path: PathBuf,
    pub(crate) bytes: Vec<u8>,
    pub(crate) journal: PathBuf,
    pub(crate) txn: TxnId,
}

/// **What a receipt already at a trial's own name is to that trial** (U-35
/// round 3) — the one meaning the writer ([`write_receipt`]), U-35's
/// self-commit (`update_apply::commit_last_trial`) and, by the same test, a
/// recovery's survey (`update_apply::survey`, which adopts only a receipt
/// naming a running process exactly) all read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AtItsName {
    /// This very receipt: the same bytes are already there.
    Its,
    /// **An earlier attempt of the same trial**: a receipt of the same
    /// transaction and nonce that names no running process — the process it
    /// names has ended, or its pid now belongs to a process started at
    /// another instant (pid and start instant together, so a reused pid is
    /// never mistaken for it), or it names no start instant and so names
    /// nobody. It is evidence about a process that cannot answer for this
    /// one, and only the trial with that nonce writes there, so this trial
    /// replaces it.
    Earlier,
    /// A receipt naming a running process, a receipt of another transaction
    /// or nonce, or bytes that are no receipt: never written over.
    Kept,
}

/// [`AtItsName`] for `there` — what was read at the name of `mine`'s receipt.
pub(crate) fn at_its_name(there: &Receipt, mine: &Receipt) -> AtItsName {
    if there == mine {
        return AtItsName::Its;
    }
    if there.txn == mine.txn && there.nonce == mine.nonce && !names_a_running_process(there) {
        AtItsName::Earlier
    } else {
        AtItsName::Kept
    }
}

/// **Whether `receipt` names a process that runs now** — by its pid and its
/// start instant together; a receipt without a start instant names nobody.
pub(crate) fn names_a_running_process(receipt: &Receipt) -> bool {
    receipt.started.is_some_and(|started| {
        bt_platform::install_flip::still_running(Running {
            pid: receipt.pid,
            started,
        })
    })
}

/// **Write a trial's receipt** — create-new, through
/// `install_txn::durable_create`; where the name is taken, by [`AtItsName`]:
/// the same receipt is already written; **an earlier attempt of the same trial
/// is replaced whole** by `install_txn::durable_write` (a temporary, a flush,
/// one rename, a flush of the folder), so a ready trial that died before its
/// transaction was decided never stops the next attempt of that trial from
/// proving itself (U-35 round 3, the review's F1); anything else is refused
/// and left byte for byte. Two attempts of one trial can never both be ready:
/// each must first hold the data directory's claim (§C.7).
///
/// **Only where the rights table grants it** (`update_txn::EFFECT_RIGHTS`,
/// 0.4.8 E6): the journal is read at the write, and nothing is written unless
/// it is this transaction's, read whole, in a phase where `Actor::Trial` may
/// `WriteReceipt` ([`receipt_granted`]).
///
/// # Errors
/// The rights table does not grant it, the write failed, or the name holds a
/// receipt that is kept.
pub(crate) fn write_receipt(job: &ReceiptJob) -> Result<(), String> {
    receipt_granted(job)?;
    let failure = match bt_platform::install_txn::durable_create(&job.path, &job.bytes) {
        Ok(()) => return Ok(()),
        Err(failure) if failure.error.kind() == io::ErrorKind::AlreadyExists => failure,
        Err(failure) => return Err(failure.to_string()),
    };
    let mine = Receipt::parse(&job.bytes).map_err(|refusal| refusal.to_string())?;
    let there = crate::update_apply::read_receipt(&job.path).and_then(Result::ok);
    match there.map(|there| at_its_name(&there, &mine)) {
        Some(AtItsName::Its) => Ok(()),
        Some(AtItsName::Earlier) => bt_platform::install_txn::durable_write(&job.path, &job.bytes)
            .map_err(|failure| failure.to_string()),
        Some(AtItsName::Kept) | None => Err(format!("{failure}; the receipt there is kept")),
    }
}

/// **Whether the rights table grants this receipt now**: the journal at
/// `job.journal`, read as [`Role::ReceiptWrite`], is `job.txn`'s, read whole,
/// and its phase is one where `Actor::Trial` may `WriteReceipt`. A journal
/// that is absent, names another transaction, or cannot be read whole grants
/// nothing: that role never accepts what it cannot read.
///
/// The phase granted is the one this read sees — the authorization's moment,
/// not the moment the receipt reaches the disk: the read and
/// `install_txn::durable_create` are not one atomic step, so a lock holder may
/// record `RollbackIntent` between them. A receipt that lands after that is
/// never accepted: `next` takes a receipt only from `Trial` or a `Stuck` with
/// its retrial (and U-35's own commit only from `TrialStarting`), and refuses
/// one in `RollbackIntent` by name.
///
/// # Errors
/// What the journal said instead, as a sentence.
fn receipt_granted(job: &ReceiptJob) -> Result<(), String> {
    let Some(seen) =
        Role::ReceiptWrite.sight_of_read(file_reads::read(Lane::UpdateJournal, &job.journal))
    else {
        return Err(format!(
            "no journal at {}, so no receipt of transaction {} is granted",
            job.journal.display(),
            job.txn
        ));
    };
    let Sight::Known(journal) = seen else {
        return Err(seen.said(Role::ReceiptWrite));
    };
    let phase = journal.body.phase.kind();
    if journal.txn != job.txn {
        Err(format!(
            "the journal is transaction {}'s, not {}'s; no receipt is granted",
            journal.txn, job.txn
        ))
    } else if may(Actor::Trial, Effect::WriteReceipt, phase) {
        Ok(())
    } else {
        Err(format!(
            "transaction {} is {phase:?}, where a trial writes no receipt",
            job.txn
        ))
    }
}

/// **What the watch reads of the storage worker's write of the receipt.**
enum ReceiptAnswer {
    /// The worker wrote it, or the home refused it.
    Written(persist::ReceiptWritten),
    /// The answer's channel closed with nothing in it ([`RECEIPT_UNANSWERED`]).
    Unanswered,
}

/// What the watch says of a receipt the storage worker never answered: it
/// failed on the write — its task panicked, and it went on — or it ended before
/// it. The receipt is owed, as a refused one is.
const RECEIPT_UNANSWERED: &str = "the storage worker failed on it or ended before writing it";

/// **The storage worker has the receipt**: its answer is read by the watch,
/// which says in the log what became of it.
pub(crate) fn receipt_handed(answer: mpsc::Receiver<persist::ReceiptWritten>) {
    GATE.await_receipt(answer);
}

/// **The trial is ready: its receipt, once** — asked by the window thread at
/// the first pane text it puts on the glass. `Some` exactly once in a trial
/// whose claim was adopted and whose transaction is still undecided; `None`
/// in every other start and on every later ask.
pub(crate) fn receipt_due() -> Option<ReceiptJob> {
    let (txn, nonce) = update_startup::trial()?;
    let home = update_startup::trial_home()?;
    GATE.hand_receipt().then(|| {
        let job = ReceiptJob {
            path: home.receipt_path(txn, &nonce),
            journal: home.journal(),
            txn,
            bytes: Receipt {
                txn,
                nonce,
                pid: std::process::id(),
                version: crate::version::VERSION.to_owned(),
                // Its own start instant (H.1): what binds the receipt to
                // this very process for a holder that did not start it.
                started: bt_platform::install_flip::started_of(std::process::id()),
            }
            .encode(),
        };
        GATE.keep_receipt(job.clone());
        job
    })
}

/// **The first version whose recovery build knows `--from-trial`** (design
/// revision (h) H.4, rule A2): a trial hands its transaction back only to a
/// rescue build of this version or later — for every update whose source build
/// is older (0.4.6 to any later version) the watchdog is inert.
pub(crate) const FROM_TRIAL_SINCE: (u16, u16, u16) = (0, 4, 7);

/// **How a hand-back starts the recovery build** — the product's starts it
/// detached through `detached_command`; a test's records the line.
pub(crate) trait Starter {
    /// Start `program` with `line`, detached: the started process's pid.
    ///
    /// # Errors
    /// It could not be started.
    fn start(&mut self, program: &Path, line: &[std::ffi::OsString]) -> io::Result<u32>;
}

/// The product's [`Starter`]: `detached_command` (none of this process's
/// standard streams), the child dropped at once — never waited on or ended.
pub(crate) struct Detached;

impl Starter for Detached {
    fn start(&mut self, program: &Path, line: &[std::ffi::OsString]) -> io::Result<u32> {
        bt_platform::detached_command(program)
            .args(line)
            .spawn()
            .map(|child| child.id())
    }
}

/// **The rescue build's version**, as `(major, minor, patch)`: on Windows the
/// rescue executable's `VERSIONINFO` (`bt_platform::trust::file_version`), on
/// macOS the rescue clone's `CFBundleShortVersionString`
/// (`bt_platform::macos_update::short_version`, on this worker); `None` when it
/// cannot be read.
pub(crate) fn rescue_version(
    worker: &bt_platform::admission::WorkerCtx,
    home: &Home,
    rescue: &str,
) -> Option<(u16, u16, u16)> {
    if home.installed_bundle().is_some() {
        let version = bt_platform::macos_update::short_version(worker, Path::new(rescue)).ok()?;
        let mut parts = version
            .trim()
            .split('.')
            .map(|part| part.parse::<u16>().ok());
        Some((
            parts.next()??,
            parts.next()??,
            parts.next().unwrap_or(Some(0))?,
        ))
    } else {
        let bt_platform::trust::FileVersion([major, minor, patch, _]) =
            bt_platform::trust::file_version(Path::new(rescue)).ok()?;
        Some((major, minor, patch))
    }
}

/// **The trial's watchdog, in the product** (0.4.7 ticket U-37, design revision
/// (h) H.4): this trial's transaction is still undecided at a due time, so
/// nobody alive is deciding it — and it hands the transaction back to the
/// recovery build with the entrance's own line and this trial's exact identity
/// and state, `--from-trial <pid>:<started>:<ready|unready>`
/// (`cli::recover_line_at_logon`, started through `starter` from this worker,
/// never waited on) — **only to a rescue build of `since` or later** (rule A2;
/// the product's is [`FROM_TRIAL_SINCE`]). The recovery, once it holds the
/// transaction, records this trial when its receipt names it and commits; ends
/// it when it never became ready; and otherwise defers while it runs (H.3).
/// **This trial never ends itself** (rule A3): a recovery that dies in the
/// loader, cannot take the lock or refuses the line leaves it running as the
/// window, and the next due time tries again. It shows no card of its own.
/// Answers the recovery it started, by pid and start instant.
pub(crate) fn hand_back(
    worker: &bt_platform::admission::WorkerCtx,
    home: &Home,
    txn: TxnId,
    ready: bool,
    since: (u16, u16, u16),
    starter: &mut dyn Starter,
) -> Option<Running> {
    // A header this build cannot read is handed back to the rescue build its
    // envelope names (`update_txn::Sight::acting_header`, E1).
    let Some(header) = crate::update_txn::Role::TrialHandBack
        .sight_of_read(file_reads::read(Lane::UpdateJournal, home.journal()))
        .and_then(|seen| seen.acting_header())
    else {
        // No journal to read, or nothing of it: the watch reads the end on
        // its next turn, and nobody could take a journal nothing of reads.
        return None;
    };
    let program = home.rescue_program(&header.rescue);
    match rescue_version(worker, home, &header.rescue) {
        Some(version) if version >= since => {}
        other => {
            crate::diagnostics::stderr_line(format!(
                "BT_UPDATE_TRIAL transaction {txn} is undecided; its rescue build ({other:?}) does not take a hand-back"
            ));
            return None;
        }
    }
    let me = std::process::id();
    let process = Running {
        pid: me,
        started: bt_platform::install_flip::started_of(me)?,
    };
    let named = home.installed_bundle().map(|_| home.root());
    let mut line = crate::cli::recover_line_at_logon(named);
    line.push(std::ffi::OsString::from(crate::cli::FROM_TRIAL_FLAG));
    line.push(std::ffi::OsString::from(
        crate::cli::HandedBack { process, ready }.word(),
    ));
    match starter.start(&program, &line) {
        Ok(pid) => {
            crate::diagnostics::stderr_line(format!(
                "BT_UPDATE_TRIAL transaction {txn} is undecided; it is handed back to {} ({})",
                program.display(),
                if ready { "ready" } else { "not ready" }
            ));
            bt_platform::install_flip::started_of(pid).map(|started| Running { pid, started })
        }
        Err(error) => {
            crate::diagnostics::stderr_line(format!(
                "BT_UPDATE_TRIAL transaction {txn} is undecided and {} could not be started: {error}",
                program.display()
            ));
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex, mpsc};
    use std::time::Duration;

    use super::*;
    use crate::update_txn::{
        Body, Home, Inventories, Journal, Layout, Nonce, Outcome, Phase, Receipt, TrialProcess,
        TxnId,
    };

    const TXN: TxnId = TxnId::new([0x5a; 16]);

    fn nonce() -> Nonce {
        Nonce::new([0x3c; 32])
    }

    /// A private folder for one test, empty.
    fn scratch(tag: &str) -> PathBuf {
        let root = bt_testpath::temp_path(&format!("bt-update-trial-{tag}"));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).expect("a private folder for this test");
        // macOS hands out its temporary folder through a link (`/var` →
        // `/private/var`), and the integration marks refuse a path through
        // one; the folder's own name is what a real data folder has.
        if bt_platform::host_platform() == bt_platform::HostPlatform::Windows {
            root
        } else {
            std::fs::canonicalize(&root).expect("the private folder has a real name")
        }
    }

    /// The journal of `txn` in `phase`, as the lock holder encodes it.
    fn journal_bytes(txn: TxnId, phase: Phase) -> Vec<u8> {
        Journal {
            txn,
            rescue: "rescue".to_owned(),
            body: Body {
                adapter: crate::update_txn::Adapter::Ours,
                marker: None,
                unkept: None,
                phase,
                layout: Layout::Members(Inventories {
                    old_shipped: Vec::new(),
                    old_present: Vec::new(),
                    new: Vec::new(),
                }),
            },
        }
        .encode()
    }

    /// The header alone of `phase`'s journal: no body at all.
    fn journal_bytes_header_only(phase: Phase) -> Vec<u8> {
        let bytes = journal_bytes(TXN, phase);
        crate::update_txn::Header::parse(&bytes)
            .expect("a journal's header")
            .encode()
    }

    /// `home`'s journal of [`TXN`] in its recorded `Trial`: where the rights
    /// table grants the trial its receipt.
    fn granting(home: &Home) -> PathBuf {
        std::fs::create_dir_all(home.root()).expect("the home");
        let journal = home.journal();
        std::fs::write(&journal, journal_bytes(TXN, trial_phase())).expect("the journal");
        journal
    }

    fn trial_phase() -> Phase {
        Phase::Trial {
            nonce: nonce(),
            process: TrialProcess {
                pid: 4242,
                started: 7,
            },
            began_ms: 1_700_000_000_000,
        }
    }

    /// RED (U-13, U-29b) — **a trial reads `Committed` only where the journal
    /// says it, reads every retirement without a commit and every
    /// disappearance as an end, and a rollback still `destructive` as not
    /// decided yet.**
    ///
    /// From the frozen header alone (F-8, coordinator ruling 2026-09-27):
    /// `outcome` says committed or rolled back, since the class cannot —
    /// `Trial`, `Committed` and `RollbackIntent` share `destructive`, both
    /// retirements `terminal`. A bare header, with no body at all, decides the
    /// same way. A `Stuck` whose new bundle is live recovers forward on the
    /// receipt of the trial its holder starts over it (U-29b, the
    /// coordinator's ruling 3), so a `destructive` rollback cannot end a
    /// trial's watch: the writes stay held, never written, until the
    /// transaction retires one way or the other.
    ///
    /// MUTATION: in `update_txn::trial_sight`, answer `Ended` for the outcome
    /// `rolled_back` whatever the class.
    #[test]
    fn a_trial_reads_committed_only_where_the_journal_says_it() {
        let cases = [
            (Phase::Moving, TrialSight::Undecided),
            (trial_phase(), TrialSight::Undecided),
            (Phase::Committed, TrialSight::Committed),
            (
                Phase::Retired {
                    outcome: Outcome::Committed,
                    untried: false,
                },
                TrialSight::Committed,
            ),
            (
                Phase::RollbackIntent {
                    trial: Some(TrialProcess { pid: 1, started: 2 }),
                    trial_started: false,
                },
                TrialSight::Undecided,
            ),
            (
                Phase::Stuck {
                    trial: None,
                    trial_started: false,
                    last_error: "held".to_owned(),
                    attempts: 1,
                    retrial: None,
                },
                TrialSight::Undecided,
            ),
            (Phase::RolledBack { untried: false }, TrialSight::Undecided),
            (Phase::Abandoned, TrialSight::Ended),
            (
                Phase::Retired {
                    outcome: Outcome::RolledBack,
                    untried: false,
                },
                TrialSight::Ended,
            ),
        ];
        for (phase, seen) in cases {
            let bytes = journal_bytes(TXN, phase.clone());
            assert_eq!(trial_sight(Some(&bytes), &TXN), seen, "{phase:?}");
        }
        let another = journal_bytes(TxnId::new([0x01; 16]), Phase::Committed);
        assert_eq!(
            trial_sight(Some(&another), &TXN),
            TrialSight::Ended,
            "another transaction's journal: ours is gone"
        );
        assert_eq!(trial_sight(None, &TXN), TrialSight::Ended, "no journal");
        for (phase, seen) in [
            (Phase::Committed, TrialSight::Committed),
            (trial_phase(), TrialSight::Undecided),
            (Phase::Abandoned, TrialSight::Ended),
        ] {
            let header = journal_bytes_header_only(phase.clone());
            assert_eq!(
                trial_sight(Some(&header), &TXN),
                seen,
                "header only: {phase:?}"
            );
        }
        let torn = journal_bytes(TXN, Phase::Committed);
        assert_eq!(
            trial_sight(Some(&torn[..torn.len() / 2]), &TXN),
            TrialSight::Undecided,
            "a journal this build cannot read is not an answer"
        );
    }

    /// RED (U-13) — **outside a trial the gate is inert: every writer writes,
    /// and nothing is recorded.**
    ///
    /// Every start but an update's trial is every start Folio has ever made,
    /// and none of them may change: the gate answers `false` to every writer
    /// and holds nothing.
    ///
    /// MUTATION: drop the `if !trial { return false; }` from `Gate::defer`.
    #[test]
    fn a_start_that_is_no_trial_defers_nothing() {
        let gate = Gate::new();
        for writer in Writer::ALL {
            assert!(!gate.defer(false, writer), "{writer:?}");
        }
        assert!(!gate.defers(false));
        assert!(gate.pending().is_empty());
        assert!(!writes_are_deferred(), "the test process is no trial");
    }

    /// RED (U-13) — **the writes a trial held back are released when its
    /// watch reads `Committed`, and from then on nothing is held back.**
    ///
    /// A fake journal flips from `Trial` to `Committed` under a real watch on a
    /// real file: the wake comes once, the writers held back come out in
    /// release order, and a writer asking afterwards writes at once.
    ///
    /// MUTATION: in `Gate::decide`, leave `pending` in place on `Committed`
    /// (release nothing).
    #[test]
    fn pending_writes_are_released_when_the_watch_reads_committed() {
        let root = scratch("release");
        let journal = root.join("journal.json");
        std::fs::write(&journal, journal_bytes(TXN, trial_phase())).unwrap();
        let gate: &'static Gate = Box::leak(Box::new(Gate::new()));
        assert!(gate.defer(true, Writer::Settings));
        assert!(gate.defer(true, Writer::DataFolder));
        assert!(gate.defer(true, Writer::Settings), "asked twice, held once");
        assert_eq!(gate.pending(), vec![Writer::DataFolder, Writer::Settings]);

        let woken = Arc::new(AtomicUsize::new(0));
        let watch_woken = Arc::clone(&woken);
        let watched = journal.clone();
        let watcher = std::thread::spawn(move || {
            watch(
                gate,
                (
                    &watched,
                    Mark::on_disk(&watched.with_file_name(crate::update_txn::UNKEPT_FILE)),
                    &watched.with_file_name("health-test"),
                ),
                TXN,
                Cadence::every(Duration::from_millis(5)),
                Told::to_the_log(&|| {
                    watch_woken.fetch_add(1, Ordering::SeqCst);
                }),
                None,
                &mut watchdog_asleep(),
            );
        });
        std::thread::sleep(Duration::from_millis(60));
        assert_eq!(woken.load(Ordering::SeqCst), 0, "undecided: nothing yet");
        assert!(gate.defers(true));
        std::fs::write(&journal, journal_bytes(TXN, Phase::Committed)).unwrap();
        watcher
            .join()
            .expect("the watch stops once it has read the commit");

        assert_eq!(woken.load(Ordering::SeqCst), 1, "woken once");
        assert_eq!(
            gate.take_released(),
            vec![Writer::DataFolder, Writer::Settings]
        );
        assert!(gate.take_released().is_empty(), "released once");
        assert!(!gate.defers(true), "a committed trial writes");
        assert!(!gate.defer(true, Writer::Pins), "and records nothing more");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// RED (0.4.8 E4, R3) — **a person's change a trial holds is marked in the
    /// transaction's folder by the watch; a trial whose transaction ends
    /// without its commit leaves the mark for the start that retires a commit
    /// (`update_startup`'s
    /// `a_commit_after_the_trial_ended_says_its_changes_were_not_kept`), and a
    /// commit the watch reads takes the mark back.** Only the documents a
    /// person edits owe it: the start's own writers (the session, the update
    /// check, a migration) are made again by the next start. The watch runs on
    /// this thread to its own end; nothing here waits.
    ///
    /// MUTATIONS: `Gate::owes_unkept_mark` answers `None`; the watch never
    /// writes the mark — the ended trial leaves no mark (the clean VM's
    /// silent loss); the watch writes an empty mark — it names no version, and
    /// a rollback's card has none to say (0.4.8 E5).
    #[test]
    fn a_persons_change_held_by_a_trial_is_marked_until_its_commit() {
        assert!(
            Writer::ALL
                .iter()
                .any(|writer| writer.is_a_persons_change())
        );
        let only_the_starts_own = Gate::new();
        for writer in Writer::ALL
            .into_iter()
            .filter(|writer| !writer.is_a_persons_change())
        {
            assert!(only_the_starts_own.defer(true, writer));
        }
        assert!(
            only_the_starts_own.owes_unkept_mark().is_none(),
            "nothing a person changed"
        );

        let root = scratch("unkept-设置");
        let journal = root.join("journal.json");
        let mark = root.join(crate::update_txn::UNKEPT_FILE);
        for (phase, kept_mark) in [
            // Rolled back before this trial saw a commit: the mark stays.
            (
                Phase::Retired {
                    outcome: Outcome::RolledBack,
                    untried: false,
                },
                true,
            ),
            // Committed: the watch takes it back.
            (Phase::Committed, false),
        ] {
            let _ = std::fs::remove_file(&mark);
            std::fs::write(&journal, journal_bytes(TXN, phase.clone())).unwrap();
            let gate = Gate::new();
            assert!(gate.defer(true, Writer::Session));
            assert!(
                gate.defer(true, Writer::Settings),
                "a setting changed in the trial"
            );
            assert_eq!(gate.owes_unkept_mark(), Some(MarkAsk::Write));
            watch(
                &gate,
                (
                    &journal,
                    Mark::on_disk(&mark),
                    &journal.with_file_name("health-test"),
                ),
                TXN,
                Cadence::every(Duration::from_millis(5)),
                Told::to_the_log(&|| {}),
                None,
                &mut watchdog_asleep(),
            );
            assert!(gate.has_marked_unkept(), "{phase:?}: marked while held");
            assert_eq!(gate.owes_unkept_mark(), None, "{phase:?}: once");
            assert_eq!(mark.exists(), kept_mark, "{phase:?}");
            if kept_mark {
                // The writer's version: what a rollback's card names (0.4.8 E5).
                assert_eq!(
                    std::fs::read(&mark).unwrap(),
                    crate::version::VERSION.as_bytes(),
                    "{phase:?}"
                );
            }
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    /// RED (U-35 round 2, the review's B3) — **U-35's reserved trial asks to
    /// commit itself only once it is ready, asks again while the answer is
    /// `Pending`, and a commit of its own releases what it held back** —
    /// with the journal still saying `TrialStarting` and nobody else writing
    /// it, as when every holder's rescue copy is refused. A trial that is not
    /// ready never asks: its writes stay held.
    ///
    /// The watch's own order is the seam: the watchdog (due at once here)
    /// runs after the own-commit step of a turn, so the first turn sees a
    /// trial that is not ready, and the watchdog's first call makes it ready
    /// for the turns after it. No clock is waited on.
    ///
    /// MUTATION: drop `gate.ready() &&` from the watch's own-commit step (it
    /// asks before readiness); or treat `Pending` as the end of asking.
    #[test]
    fn the_reserved_trial_commits_itself_only_once_ready() {
        let root = scratch("own-commit");
        let journal = root.join("journal.json");
        std::fs::write(
            &journal,
            journal_bytes(
                TXN,
                Phase::TrialStarting {
                    nonce: nonce(),
                    began_ms: 1_700_000_000_000,
                },
            ),
        )
        .unwrap();
        let gate = Gate::new();
        assert!(gate.defer(true, Writer::Settings));
        let (asked, asked_unready, woken) = (
            std::cell::Cell::new(0_usize),
            std::cell::Cell::new(0_usize),
            std::cell::Cell::new(0_usize),
        );
        let mut commit = |_: &dyn Fn(&str)| {
            asked.set(asked.get() + 1);
            if !gate.ready() {
                asked_unready.set(asked_unready.get() + 1);
            }
            // Pending twice — the lock held, the receipt not yet on disk —
            // then committed.
            if asked.get() <= 2 {
                Ok(LastTrialCommit::Pending)
            } else {
                Ok(LastTrialCommit::Committed)
            }
        };
        let mut becomes_ready = |_: bool| {
            gate.ready_for_a_test();
            None
        };
        watch(
            &gate,
            (
                &journal,
                Mark::on_disk(&journal.with_file_name(crate::update_txn::UNKEPT_FILE)),
                &journal.with_file_name("health-test"),
            ),
            TXN,
            Cadence::every(Duration::ZERO),
            Told::to_the_log(&|| woken.set(woken.get() + 1)),
            Some(&mut commit),
            &mut Watchdog {
                every: Duration::ZERO,
                hand_back: &mut becomes_ready,
            },
        );
        assert_eq!(asked_unready.get(), 0, "not ready: never asked");
        assert_eq!(asked.get(), 3, "asked until committed");
        assert_eq!(woken.get(), 1);
        assert_eq!(gate.take_released(), vec![Writer::Settings]);
        assert!(!gate.defers(true));
        let _ = std::fs::remove_dir_all(&root);
    }

    /// RED (U-13) — **a watch that reads an end without a commit stops, wakes
    /// nobody, drops what was held back, and the gate stays shut.**
    ///
    /// F-7: a rollback leaves O's data exactly as O left it, so nothing the
    /// trial held back may ever be written — not at the end, not later.
    ///
    /// MUTATION: in `Gate::decide`, treat `TrialSight::Ended` as `Committed`.
    #[test]
    fn the_watch_stops_on_an_end_without_a_commit_and_drops_the_pending_writes() {
        let root = scratch("ended");
        let journal = root.join("journal.json");
        for ending in [
            Some(journal_bytes(
                TXN,
                Phase::Retired {
                    outcome: Outcome::RolledBack,
                    untried: false,
                },
            )),
            None,
        ] {
            match &ending {
                Some(bytes) => std::fs::write(&journal, bytes).unwrap(),
                None => {
                    let _ = std::fs::remove_file(&journal);
                }
            }
            let gate = Gate::new();
            assert!(gate.defer(true, Writer::Settings));
            let woken = AtomicUsize::new(0);
            watch(
                &gate,
                (
                    &journal,
                    Mark::on_disk(&journal.with_file_name(crate::update_txn::UNKEPT_FILE)),
                    &journal.with_file_name("health-test"),
                ),
                TXN,
                Cadence::every(Duration::from_millis(5)),
                Told::to_the_log(&|| {
                    woken.fetch_add(1, Ordering::SeqCst);
                }),
                None,
                &mut watchdog_asleep(),
            );
            assert_eq!(woken.load(Ordering::SeqCst), 0, "{ending:?}");
            assert!(gate.take_released().is_empty());
            assert!(gate.pending().is_empty(), "dropped");
            assert!(gate.defers(true), "shut for the rest of the process");
            assert!(gate.defer(true, Writer::Session));
            assert!(gate.pending().is_empty(), "and nothing is held for later");
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Watch `journal` on a thread of its own with the watchdog's period
    /// `every`, `hand_back` answering each hand-back; the thread, and every
    /// hand-back's instant (from the watch's start) and `ready` word.
    #[allow(clippy::type_complexity)]
    fn watching(
        gate: &'static Gate,
        journal: &Path,
        every: Duration,
        answer: Option<bt_platform::install_flip::Running>,
        begun: Instant,
    ) -> (
        std::thread::JoinHandle<()>,
        Arc<Mutex<Vec<(Duration, bool)>>>,
    ) {
        let handed: Arc<Mutex<Vec<(Duration, bool)>>> = Arc::default();
        let seen = Arc::clone(&handed);
        let watched = journal.to_path_buf();
        let watcher = std::thread::spawn(move || {
            let mut hand_back = |ready: bool| {
                seen.lock().unwrap().push((begun.elapsed(), ready));
                answer
            };
            let mut watchdog = Watchdog {
                every,
                hand_back: &mut hand_back,
            };
            watch(
                gate,
                (
                    &watched,
                    Mark::on_disk(&watched.with_file_name(crate::update_txn::UNKEPT_FILE)),
                    &watched.with_file_name("health-test"),
                ),
                TXN,
                Cadence::every(Duration::from_millis(5)),
                Told::to_the_log(&|| {}),
                None,
                &mut watchdog,
            );
        });
        (watcher, handed)
    }

    /// RED (U-37, design revision (h) H.2) — **an undecided transaction is
    /// handed back at one, two, four and eight watchdog periods after the
    /// watch began, never more; not while the recovery an earlier hand-back
    /// started still runs; with the trial's readiness as it is at each; and
    /// never once the transaction is decided.**
    ///
    /// Codex's review of `caea1099`, finding 2: the watchdog rearmed every
    /// period for ever, and each hand-back could add a contender. Here with a
    /// 40 ms period: a hand-back that answers no recovery is made four times;
    /// one that answers a recovery still running (this process, by its pid and
    /// start instant) is made once.
    ///
    /// MUTATION: in `watch`, hand back at every due time whatever `spent` and
    /// the earlier recovery say.
    #[test]
    fn an_undecided_trial_hands_back_at_most_four_times_and_one_at_a_time() {
        let root = scratch("watchdog");
        let journal = root.join("journal.json");
        std::fs::write(&journal, journal_bytes(TXN, trial_phase())).unwrap();
        let every = Duration::from_millis(40);

        // Waited for by what happened, never by a window of time: a slow
        // runner only makes it slower.
        let until = |done: &dyn Fn() -> bool| {
            let give_up = Instant::now() + Duration::from_secs(60);
            while !done() {
                assert!(Instant::now() < give_up, "the watch never got there");
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        let gate: &'static Gate = Box::leak(Box::new(Gate::new()));
        let begun = Instant::now();
        let (watcher, handed) = watching(gate, &journal, every, None, begun);
        until(&|| !handed.lock().unwrap().is_empty());
        gate.adopt_claim();
        assert!(gate.hand_receipt(), "the receipt falls due");
        let ready_from = begun.elapsed();
        until(&|| handed.lock().unwrap().len() >= HAND_BACKS as usize);
        std::thread::sleep(every * 4);
        let made = handed.lock().unwrap().clone();
        assert_eq!(made.len(), HAND_BACKS as usize, "never more: {made:?}");
        for (at, (when, ready)) in made.iter().enumerate() {
            assert!(*when >= every * (1 << at), "due {at} at {when:?}");
            if *when > ready_from {
                assert!(*ready, "ready once the receipt fell due: {made:?}");
            }
        }
        assert!(!made[0].1, "not ready at the first: {made:?}");
        std::fs::write(&journal, journal_bytes(TXN, Phase::Committed)).unwrap();
        watcher.join().expect("the watch stops at the commit");

        std::fs::write(&journal, journal_bytes(TXN, trial_phase())).unwrap();
        let gate: &'static Gate = Box::leak(Box::new(Gate::new()));
        let (watcher, handed) = watching(
            gate,
            &journal,
            every,
            Some(crate::update_apply::this_process()),
            Instant::now(),
        );
        until(&|| !handed.lock().unwrap().is_empty());
        // Past every later due time (8 periods from the start): each is spent
        // beside the recovery still running.
        std::thread::sleep(every * 10);
        assert_eq!(
            handed.lock().unwrap().len(),
            1,
            "never beside the recovery it started"
        );
        std::fs::write(&journal, journal_bytes(TXN, Phase::Committed)).unwrap();
        watcher.join().unwrap();
        let _ = std::fs::remove_dir_all(&root);
    }

    /// RED (U-37, H.2) — **a journal that cannot be read is no answer and no
    /// excuse: the refused receipt is still asked again, and nothing is
    /// handed back while it stays unreadable — no holder could read it
    /// either.**
    ///
    /// Codex's review of `caea1099`, finding 2: a read error `continue`d past
    /// the receipt's retry and the watchdog's deadline. Counted in the watch's
    /// own turns (T-TRIAL-RECEIPT-RETRY): every due time of the watchdog falls
    /// in its first four turns, the receipt's ask at the first is refused, and
    /// its ask at the second lands.
    ///
    /// MUTATIONS: in `watch`, read the journal first and end the turn on a
    /// read error (the round-1 order); or hand back an `Unreadable`
    /// transaction as an undecided one.
    #[test]
    fn an_unreadable_journal_still_retries_the_receipt_and_is_never_handed_back() {
        let root = scratch("unreadable");
        let home = Home::at(root.join("home"));
        // A folder where the journal is: every read fails, and not with
        // `NotFound`.
        let journal = root.join("journal.json");
        std::fs::create_dir_all(&journal).unwrap();
        let job = ReceiptJob {
            path: home.receipt_path(TXN, &nonce()),
            bytes: b"{\"v\":1}".to_vec(),
            journal: granting(&home),
            txn: TXN,
        };
        let gate = Gate::new();
        gate.adopt_claim();
        assert!(gate.hand_receipt());
        gate.keep_receipt(job.clone());
        gate.owe_receipt();
        let handed = std::cell::Cell::new(0_usize);
        let mut hand_back = |_: bool| {
            handed.set(handed.get() + 1);
            None
        };
        let (mut turns, mut landed_at) = (0_u32, None);
        let mut between = || {
            turns += 1;
            if landed_at.is_none() && job.path.exists() {
                landed_at = Some(turns);
            }
            match turns {
                // The home takes the receipt from now on.
                1 => std::fs::create_dir_all(home.transaction(TXN)).unwrap(),
                // Past every due time of the watchdog: the journal is read
                // again, and says the commit.
                n if n == HAND_BACKS + 2 => {
                    std::fs::remove_dir_all(&journal).unwrap();
                    std::fs::write(&journal, journal_bytes(TXN, Phase::Committed)).unwrap();
                }
                n => assert!(n < 64, "the watch ends at the commit"),
            }
        };
        watch(
            &gate,
            (
                &journal,
                Mark::on_disk(&journal.with_file_name(crate::update_txn::UNKEPT_FILE)),
                &journal.with_file_name("health-test"),
            ),
            TXN,
            Cadence {
                interval: Duration::ZERO,
                between: Some(&mut between),
            },
            Told::to_the_log(&|| {}),
            None,
            &mut Watchdog {
                every: Duration::ZERO,
                hand_back: &mut hand_back,
            },
        );
        assert_eq!(
            landed_at,
            Some(2),
            "refused at the first turn, asked again at the second"
        );
        assert_eq!(handed.get(), 0, "never handed back");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A trial's watch over `home`'s journal of [`TXN`], with its receipt
    /// `job` owed or awaited as the caller left `gate`: the world's moves
    /// between two turns are `between`'s, given the turn's number and whether
    /// the receipt is on disk; the watchdog's period is `every`, and each
    /// hand-back's `ready` word is recorded; `commit_itself` is U-35's
    /// reserved trial's own commit, or `None` for an ordinary trial. The turns
    /// taken, and the hand-backs.
    fn watch_by_turns(
        gate: &Gate,
        (home, disk): (&Home, &dyn MarkDisk),
        job: &ReceiptJob,
        every: Duration,
        told: Told<'_>,
        commit_itself: Option<&mut CommitItself<'_>>,
        between: &mut dyn FnMut(u32, bool),
    ) -> (u32, Vec<bool>) {
        let mut handed = Vec::new();
        let mut hand_back = |ready: bool| {
            handed.push(ready);
            None
        };
        let mut turns = 0_u32;
        let mut each_turn = || {
            turns += 1;
            assert!(turns < 64, "the watch ends within its turns");
            between(turns, job.path.exists());
        };
        watch(
            gate,
            (
                &home.journal(),
                Mark::asked_of(&home.unkept(TXN), disk),
                &job.path,
            ),
            TXN,
            Cadence {
                interval: Duration::ZERO,
                between: Some(&mut each_turn),
            },
            told,
            commit_itself,
            &mut Watchdog {
                every,
                hand_back: &mut hand_back,
            },
        );
        (turns, handed)
    }

    /// `home`'s receipt of this process for [`TXN`], its journal granting it
    /// and its transaction folder missing, so the home refuses it.
    fn refused_receipt(home: &Home) -> ReceiptJob {
        ReceiptJob {
            path: home.receipt_path(TXN, &nonce()),
            bytes: Receipt {
                txn: TXN,
                nonce: nonce(),
                pid: std::process::id(),
                version: crate::version::VERSION.to_owned(),
                started: None,
            }
            .encode(),
            journal: granting(home),
            txn: TXN,
        }
    }

    /// RED (T-TRIAL-RECEIPT-RETRY, design revision (m)) — **a refused receipt
    /// is asked again at each turn of the watch and on no clock of its own**:
    /// refused at three turns, it lands at the first turn after the home
    /// takes it.
    ///
    /// The doubling pause asked again 250 ms, 750 ms, 1.75 s … after the
    /// refusal, whatever the turns: a refusal that cleared at 62 s waited
    /// until 91.75 s, past a live holder's deadline. Turns here take no time,
    /// so a clock of the receipt's own never comes due within them.
    ///
    /// MUTATION: in `watch`, ask the owed receipt again only once a pause from
    /// 250 ms doubling to 30 s has passed since the last refusal (the doubling
    /// clock restored).
    #[test]
    fn a_refused_receipt_is_asked_again_only_on_the_watchs_own_turn() {
        let root = scratch("receipt-turns");
        let home = Home::at(root.join("home"));
        let job = refused_receipt(&home);
        let gate = Gate::new();
        gate.adopt_claim();
        assert!(gate.hand_receipt());
        gate.keep_receipt(job.clone());
        gate.owe_receipt();
        let mut landed_at = None;
        let (turns, handed) = watch_by_turns(
            &gate,
            (&home, &OnDisk),
            &job,
            watchdog_asleep().every,
            Told::to_the_log(&|| {}),
            None,
            &mut |turn, on_disk| {
                if on_disk && landed_at.is_none() {
                    landed_at = Some(turn);
                    std::fs::write(home.journal(), journal_bytes(TXN, Phase::Committed)).unwrap();
                } else if turn == 3 {
                    std::fs::create_dir_all(home.transaction(TXN)).unwrap();
                }
            },
        );
        assert_eq!(
            landed_at,
            Some(4),
            "asked at each turn: refused at three, then landed"
        );
        assert!(turns > 4 && handed.is_empty(), "{turns} turns, {handed:?}");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// RED (T-STORAGE-WORKER-ON-THE-SEAM, the review's nit 4) — **a receipt the
    /// storage worker left unanswered is asked again by the watch**: the worker
    /// failed on the write (its task panicked, and it went on) or ended before
    /// it, so the receipt's answer channel closes with nothing in it; the watch
    /// owes the receipt as it owes a refused one and writes it at its own turn.
    ///
    /// MUTATION: in `Gate::receipt_answered`, read a closed channel as no answer
    /// yet (`Disconnected` → `return None`) — nothing is owed, and the receipt
    /// never lands.
    #[test]
    fn a_receipt_the_storage_worker_left_unanswered_is_asked_again_by_the_watch() {
        let root = scratch("receipt-unanswered");
        let home = Home::at(root.join("home"));
        let job = refused_receipt(&home);
        std::fs::create_dir_all(home.transaction(TXN)).unwrap();
        let gate = Gate::new();
        gate.adopt_claim();
        assert!(gate.hand_receipt());
        gate.keep_receipt(job.clone());
        let (answer, unanswered) = mpsc::channel::<persist::ReceiptWritten>();
        drop(answer);
        gate.await_receipt(unanswered);
        let mut landed_at = None;
        let (turns, handed) = watch_by_turns(
            &gate,
            (&home, &OnDisk),
            &job,
            watchdog_asleep().every,
            Told::to_the_log(&|| {}),
            None,
            &mut |turn, on_disk| {
                if on_disk && landed_at.is_none() {
                    landed_at = Some(turn);
                    std::fs::write(home.journal(), journal_bytes(TXN, Phase::Committed)).unwrap();
                }
            },
        );
        assert_eq!(
            landed_at,
            Some(1),
            "the watch's first turn reads the closed channel and writes the receipt itself"
        );
        assert!(turns > 1 && handed.is_empty(), "{turns} turns, {handed:?}");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// RED (T-TRIAL-RECEIPT-RETRY) — **a passing refusal of the receipt does
    /// not roll the trial back**: the real storage worker's write is refused
    /// (the transaction folder is missing — the macOS D14 shape), the home
    /// takes writes again a turn later, and the receipt the watch asks again
    /// lands before the lock holder's deadline; the holder commits, and the
    /// trial's held writes are released.
    ///
    /// The holder is played between the watch's turns, its deadline the
    /// second turn's end: it commits on a receipt it finds and rolls back at
    /// the deadline with none — `update_apply::watch_trial`'s rule at
    /// `update_txn::TRIAL_DEADLINE_MS`. The writes held are not a person's
    /// change, so no turn writes the mark that one would.
    ///
    /// MUTATION: the doubling clock restored, as in
    /// `a_refused_receipt_is_asked_again_only_on_the_watchs_own_turn`: the
    /// receipt is not asked before the deadline, the holder rolls back and
    /// nothing is released.
    #[test]
    fn a_transient_receipt_refusal_does_not_roll_the_trial_back() {
        const DEADLINE: u32 = 2;
        let root = scratch("receipt-transient");
        let home = Home::at(root.join("home"));
        let job = refused_receipt(&home);
        let mut store = persist::SessionStore::at(
            root.join("data").join("session.json"),
            root.join("data").join("session.lock"),
        );
        let gate = Gate::new();
        assert!(gate.defer(true, Writer::Session));
        gate.adopt_claim();
        assert!(gate.hand_receipt());
        gate.keep_receipt(job.clone());
        let answer = store.write_receipt(job.clone()).expect("a writer");
        let refused = crate::lane::receive(&answer, "the storage worker's answer for the receipt");
        assert!(refused.result.is_err(), "the home refuses it: {refused:?}");
        let (answered, again) = mpsc::channel();
        answered.send(refused).unwrap();
        gate.await_receipt(again);
        let woken = std::cell::Cell::new(0_usize);
        let mut decided: Option<Phase> = None;
        watch_by_turns(
            &gate,
            (&home, &OnDisk),
            &job,
            watchdog_asleep().every,
            Told::to_the_log(&|| woken.set(woken.get() + 1)),
            None,
            &mut |turn, on_disk| {
                if decided.is_some() {
                    return;
                }
                if on_disk {
                    decided = Some(Phase::Committed);
                } else if turn == DEADLINE {
                    decided = Some(Phase::Retired {
                        outcome: Outcome::RolledBack,
                        untried: false,
                    });
                } else if turn == 1 {
                    std::fs::create_dir_all(home.transaction(TXN)).unwrap();
                }
                if let Some(phase) = &decided {
                    std::fs::write(home.journal(), journal_bytes(TXN, phase.clone())).unwrap();
                }
            },
        );
        assert_eq!(decided, Some(Phase::Committed), "the holder committed");
        assert_eq!(woken.get(), 1, "the commit woke the window thread once");
        assert_eq!(gate.take_released(), vec![Writer::Session]);
        assert!(!gate.defers(true));
        store.close();
        let _ = std::fs::remove_dir_all(&root);
    }

    /// RED (T-TRIAL-RECEIPT-RETRY) — **a receipt the home keeps refusing ends
    /// in the hand-back**: the watch asks for it at each turn while its
    /// watchdog runs, hands the transaction back as a ready trial at each due
    /// time, and once the watchdog is spent asks no more — even when the home
    /// would take it now (the declared bound: the next start or logon
    /// decides). That decision, made here three turns after the last
    /// hand-back, ends the trial: nothing held is written.
    ///
    /// MUTATION: in `watch`, ask the owed receipt again whatever the watchdog
    /// has spent (the bound removed).
    #[test]
    fn a_permanent_receipt_refusal_ends_in_the_hand_back() {
        let root = scratch("receipt-permanent");
        let home = Home::at(root.join("home"));
        let job = refused_receipt(&home);
        let gate = Gate::new();
        assert!(gate.defer(true, Writer::Settings));
        gate.adopt_claim();
        assert!(gate.hand_receipt());
        gate.keep_receipt(job.clone());
        gate.owe_receipt();
        let mut ever_on_disk = false;
        let (turns, handed) = watch_by_turns(
            &gate,
            (&home, &OnDisk),
            &job,
            // Every due time falls in the first four turns.
            Duration::ZERO,
            Told::to_the_log(&|| {}),
            None,
            &mut |turn, on_disk| {
                ever_on_disk |= on_disk;
                if turn == HAND_BACKS {
                    std::fs::create_dir_all(home.transaction(TXN)).unwrap();
                } else if turn == HAND_BACKS + 3 {
                    let ended = Phase::Retired {
                        outcome: Outcome::RolledBack,
                        untried: false,
                    };
                    std::fs::write(home.journal(), journal_bytes(TXN, ended)).unwrap();
                }
            },
        );
        assert_eq!(
            handed,
            vec![true; HAND_BACKS as usize],
            "handed back as a ready trial"
        );
        assert!(!ever_on_disk, "not asked past the watchdog's end");
        assert_eq!(turns, HAND_BACKS + 3);
        assert!(gate.take_released().is_empty());
        assert!(gate.pending().is_empty(), "dropped");
        assert!(gate.defers(true), "shut for the rest of the process");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// RED (T-TRIAL-RECEIPT-RETRY round 2) — **U-35's reserved trial asks
    /// its refused receipt again for as long as it asks to commit itself, past
    /// the watchdog's end**: no holder adopts it, so its hand-backs cannot pay
    /// off and its own commit is the one road its receipt has. Refused past
    /// the fourth due time, the home then takes it: the receipt lands, the
    /// trial commits itself, and its held writes are released.
    ///
    /// The journal is the reserved trial's own, `TrialStarting` at its nonce.
    /// The commit is played as `update_apply::commit_last_trial` answers it —
    /// `Pending` while its receipt is not on disk, `Committed` once it is —
    /// rather than run: the real one takes `H\lock` and needs this process's
    /// receipt to name its own start instant, which the commit's own tests
    /// pin (`update_apply`); the subject here is the watch's re-ask.
    ///
    /// MUTATION: in `watch`, the watchdog's cut applied to the reserved trial
    /// too (ask the owed receipt only while `spent < HAND_BACKS`).
    #[test]
    fn the_reserved_trial_asks_its_receipt_again_for_as_long_as_it_asks_to_commit_itself() {
        let root = scratch("receipt-reserved");
        let home = Home::at(root.join("home"));
        let job = refused_receipt(&home);
        std::fs::write(
            home.journal(),
            journal_bytes(
                TXN,
                Phase::TrialStarting {
                    nonce: nonce(),
                    began_ms: 1_700_000_000_000,
                },
            ),
        )
        .unwrap();
        let gate = Gate::new();
        assert!(gate.defer(true, Writer::Session));
        gate.adopt_claim();
        assert!(gate.hand_receipt());
        gate.keep_receipt(job.clone());
        gate.owe_receipt();
        let woken = std::cell::Cell::new(0_usize);
        let mut commit = |_: &dyn Fn(&str)| {
            Ok(if job.path.exists() {
                LastTrialCommit::Committed
            } else {
                LastTrialCommit::Pending
            })
        };
        let mut writable_at = None;
        let (_, handed) = watch_by_turns(
            &gate,
            (&home, &OnDisk),
            &job,
            // Every due time falls in the first four turns.
            Duration::ZERO,
            Told::to_the_log(&|| woken.set(woken.get() + 1)),
            Some(&mut commit),
            &mut |turn, _| {
                if turn == HAND_BACKS + 2 {
                    std::fs::create_dir_all(home.transaction(TXN)).unwrap();
                    writable_at = Some(turn);
                }
            },
        );
        assert_eq!(
            writable_at,
            Some(HAND_BACKS + 2),
            "refused past the watchdog's end"
        );
        assert_eq!(handed.len(), HAND_BACKS as usize);
        assert_eq!(woken.get(), 1, "committed by itself");
        assert_eq!(gate.take_released(), vec![Writer::Session]);
        assert!(!gate.defers(true));
        let _ = std::fs::remove_dir_all(&root);
    }

    /// **The mark's disk, each ask counted** — the product's write
    /// (`install_txn::DurableWrite`, made by [`OnDisk`]) on the disk itself,
    /// and while `refusing_its_folder_flush`, a folder that will not flush: an
    /// ask of the write still puts the bytes at the mark's name (its rename is
    /// real) and is then answered as refused at its folder's flush, and the
    /// folder's flush alone is refused, as a device that will not flush
    /// answers. `made` counts the writes made, `writes` their asks — after a
    /// refused rename an ask is the kept temporary's rename alone — and
    /// `flushes` the folder flushes asked alone.
    #[derive(Default)]
    struct CountedDisk {
        refusing_its_folder_flush: std::cell::Cell<bool>,
        made: std::cell::Cell<u32>,
        writes: std::cell::Cell<u32>,
        flushes: std::cell::Cell<u32>,
    }

    /// One write [`CountedDisk`] made: the product's, its asks counted.
    struct CountedWrite<'d> {
        disk: &'d CountedDisk,
        mark: PathBuf,
        write: Box<dyn MarkWrite>,
    }

    impl MarkWrite for CountedWrite<'_> {
        fn ask(&mut self) -> Result<(), install_txn::Failure> {
            self.disk.writes.set(self.disk.writes.get() + 1);
            self.write.ask()?;
            if self.disk.refusing_its_folder_flush.get() {
                return Err(CountedDisk::refused_at_the_folder(&self.mark));
            }
            Ok(())
        }
    }

    impl CountedDisk {
        fn refused_at_the_folder(mark: &Path) -> install_txn::Failure {
            install_txn::Failure {
                stage: install_txn::Stage::FlushDirectory,
                path: mark.parent().expect("the mark's folder").to_path_buf(),
                error: io::Error::other("the test's folder refuses its flush"),
            }
        }
    }

    impl MarkDisk for CountedDisk {
        fn write<'d>(&'d self, mark: &Path, bytes: &[u8]) -> Box<dyn MarkWrite + 'd> {
            self.made.set(self.made.get() + 1);
            let on_disk: &'static OnDisk = &OnDisk;
            Box::new(CountedWrite {
                disk: self,
                mark: mark.to_path_buf(),
                write: on_disk.write(mark, bytes),
            })
        }

        fn flush_folder(&self, mark: &Path) -> Result<(), install_txn::Failure> {
            self.flushes.set(self.flushes.get() + 1);
            if self.refusing_its_folder_flush.get() {
                return Err(Self::refused_at_the_folder(mark));
            }
            OnDisk.flush_folder(mark)
        }
    }

    /// How many of `said` hold `part`.
    fn lines_with(said: &[String], part: &str) -> usize {
        said.iter().filter(|line| line.contains(part)).count()
    }

    /// The journal of [`TXN`] retired as rolled back: the decision that keeps
    /// nothing of the trial.
    fn rolled_back(home: &Home) {
        let ended = Phase::Retired {
            outcome: Outcome::RolledBack,
            untried: false,
        };
        std::fs::write(home.journal(), journal_bytes(TXN, ended)).unwrap();
    }

    /// RED (T-TRIAL-WATCH-REPEATS-BOUND) — **a refused `unkept` mark is asked
    /// again at each turn of the watch until the decision, and said once**:
    /// its bound is the decision, not the watchdog — a home that takes writes
    /// again after the watchdog is spent still gets the mark (here three turns
    /// past the fourth hand-back), and the rollback that follows finds this
    /// build's version in it; a home that never takes it is asked at every
    /// turn up to the rollback, and the streak's end says the card is lost.
    /// The refusal is said once either way. A person's change (`pins.json`
    /// and `设置`) is held; the transaction folder is missing, so the home
    /// refuses the mark at its first step.
    ///
    /// MUTATIONS: in `watch`, ask the mark only while the watchdog is not
    /// spent (given up early); say every refused ask (said every turn).
    #[test]
    fn a_refused_unkept_mark_is_asked_again_each_turn_until_the_decision_and_said_once() {
        const WRITABLE: u32 = HAND_BACKS + 3;
        let root = scratch("mark-turns-标记");
        let home = Home::at(root.join("home"));
        let job = refused_receipt(&home);
        let gate = Gate::new();
        assert!(gate.defer(true, Writer::Pins));
        let disk = CountedDisk::default();
        let said = std::cell::RefCell::new(Vec::new());
        let say = |line: &str| said.borrow_mut().push(line.to_owned());
        let (turns, handed) = watch_by_turns(
            &gate,
            (&home, &disk),
            &job,
            // Every due time falls in the first four turns.
            Duration::ZERO,
            Told {
                wake: &|| {},
                say: &say,
            },
            None,
            &mut |turn, _| {
                if turn == WRITABLE {
                    std::fs::create_dir_all(home.transaction(TXN)).unwrap();
                } else if turn == WRITABLE + 2 {
                    rolled_back(&home);
                }
            },
        );
        assert_eq!(handed.len(), HAND_BACKS as usize, "the watchdog is spent");
        assert_eq!(turns, WRITABLE + 2);
        assert_eq!(
            disk.writes.get(),
            WRITABLE + 1,
            "asked at each turn, past the watchdog's end, until it landed"
        );
        assert_eq!(
            std::fs::read(home.unkept(TXN)).unwrap(),
            crate::version::VERSION.as_bytes(),
            "the rollback finds the mark"
        );
        let said = said.take();
        assert_eq!(
            lines_with(&said, "a change made in this trial is held and"),
            1,
            "the refusal is said once: {said:#?}"
        );
        assert_eq!(
            lines_with(
                &said,
                &format!(
                    "at the watch's ask {} after {WRITABLE} refused",
                    WRITABLE + 1
                )
            ),
            1,
            "its landing says the asks it took: {said:#?}"
        );

        // A home that never takes it: one ask a turn up to the decision.
        const DECIDED: u32 = 6;
        let home = Home::at(root.join("refusing"));
        let job = refused_receipt(&home);
        let gate = Gate::new();
        assert!(gate.defer(true, Writer::Settings));
        let disk = CountedDisk::default();
        let said = std::cell::RefCell::new(Vec::new());
        let say = |line: &str| said.borrow_mut().push(line.to_owned());
        let (turns, _) = watch_by_turns(
            &gate,
            (&home, &disk),
            &job,
            watchdog_asleep().every,
            Told {
                wake: &|| {},
                say: &say,
            },
            None,
            &mut |turn, _| {
                if turn == DECIDED {
                    rolled_back(&home);
                }
            },
        );
        assert_eq!(turns, DECIDED);
        assert_eq!(
            disk.writes.get(),
            DECIDED + 1,
            "one ask a turn, then decided"
        );
        assert!(!home.unkept(TXN).exists());
        let said = said.take();
        assert_eq!(
            lines_with(&said, "a change made in this trial is held and"),
            1,
            "{said:#?}"
        );
        assert_eq!(
            lines_with(
                &said,
                &format!("refused at {} asks of the trial's watch", DECIDED + 1)
            ),
            1,
            "the streak's end, once: {said:#?}"
        );
        assert_eq!(
            lines_with(&said, "it was never written, so a rollback does not say"),
            1,
            "{said:#?}"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// RED (T-TRIAL-WATCH-REPEATS-BOUND) — **a home that refuses the mark's
    /// folder flush costs one folder flush a turn, not a whole write**: the
    /// first ask is refused at its first step (the transaction folder is not
    /// there yet); the second's rename puts the bytes at the mark's name and
    /// only its folder's flush is refused — said, because what is asked
    /// changes then — and every later turn asks that flush alone, no second
    /// temporary, file flush and rename over the mark, until it lands; the
    /// rollback then finds the mark.
    ///
    /// MUTATIONS: in `ask_unkept_mark`, answer `MarkAsk::FolderFlush` with the
    /// whole write again; say only a streak's first refusal (the change to the
    /// folder's flush goes unsaid).
    #[test]
    fn a_refusing_home_costs_one_folder_flush_per_turn_not_a_full_write() {
        const FLUSHES_FROM: u32 = 5;
        let root = scratch("mark-folder-flush");
        let home = Home::at(root.join("home"));
        let job = refused_receipt(&home);
        let gate = Gate::new();
        assert!(gate.defer(true, Writer::Keybindings));
        let disk = CountedDisk::default();
        disk.refusing_its_folder_flush.set(true);
        let said = std::cell::RefCell::new(Vec::new());
        let say = |line: &str| said.borrow_mut().push(line.to_owned());
        let (turns, _) = watch_by_turns(
            &gate,
            (&home, &disk),
            &job,
            watchdog_asleep().every,
            Told {
                wake: &|| {},
                say: &say,
            },
            None,
            &mut |turn, _| {
                if turn == 1 {
                    std::fs::create_dir_all(home.transaction(TXN)).unwrap();
                } else if turn == FLUSHES_FROM {
                    disk.refusing_its_folder_flush.set(false);
                } else if turn == FLUSHES_FROM + 2 {
                    rolled_back(&home);
                }
            },
        );
        assert_eq!(turns, FLUSHES_FROM + 2);
        assert_eq!(
            disk.writes.get(),
            2,
            "two whole writes: refused at the create, then at the folder's flush"
        );
        assert_eq!(
            disk.flushes.get(),
            FLUSHES_FROM - 1,
            "then its folder's flush alone, once a turn, until it landed"
        );
        assert_eq!(
            std::fs::read(home.unkept(TXN)).unwrap(),
            crate::version::VERSION.as_bytes()
        );
        let said = said.take();
        assert_eq!(
            lines_with(&said, "a change made in this trial is held and"),
            2,
            "the first refusal, and the ask that left the bytes at its name: {said:#?}"
        );
        assert_eq!(
            lines_with(
                &said,
                "its bytes are at its name, and the watch asks its folder's flush again"
            ),
            1,
            "{said:#?}"
        );
        assert_eq!(
            lines_with(
                &said,
                &format!(
                    "at the watch's ask {} after {FLUSHES_FROM} refused",
                    FLUSHES_FROM + 1
                )
            ),
            1,
            "{said:#?}"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// RED (T-TRIAL-WATCH-REPEATS-BOUND) — **the product's folder flush of the
    /// mark flushes the folder it is in, not the mark**: with the folder there
    /// and the mark not yet, the flush is answered.
    ///
    /// MUTATION: in `OnDisk::flush_folder`, flush `mark` itself.
    #[test]
    fn the_marks_folder_flush_is_its_folders() {
        let root = scratch("mark-folder-of-标记");
        let home = Home::at(root.join("home"));
        std::fs::create_dir_all(home.transaction(TXN)).unwrap();
        let mark = home.unkept(TXN);
        assert!(!mark.exists());
        OnDisk
            .flush_folder(&mark)
            .expect("the mark's folder is flushed");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// RED (T-TRIAL-WATCH-REPEATS-BOUND) — **a mark at its name is taken back
    /// by the commit even though its folder never flushed**: every reader of
    /// the mark reads it as there, so a commit that left it would have the
    /// holder record a not-kept card for changes that were released and
    /// written.
    ///
    /// MUTATION: in `Gate::has_marked_unkept`, count only a durable mark.
    #[test]
    fn a_mark_at_its_name_is_taken_back_by_the_commit_though_its_folder_never_flushed() {
        const COMMITTED: u32 = 3;
        let root = scratch("mark-unflushed-commit");
        let home = Home::at(root.join("home"));
        let job = refused_receipt(&home);
        std::fs::create_dir_all(home.transaction(TXN)).unwrap();
        let gate = Gate::new();
        assert!(gate.defer(true, Writer::Settings));
        let disk = CountedDisk::default();
        disk.refusing_its_folder_flush.set(true);
        let mut at_its_name = false;
        watch_by_turns(
            &gate,
            (&home, &disk),
            &job,
            watchdog_asleep().every,
            Told::to_the_log(&|| {}),
            None,
            &mut |turn, _| {
                at_its_name |= home.unkept(TXN).exists();
                if turn == COMMITTED {
                    std::fs::write(home.journal(), journal_bytes(TXN, Phase::Committed)).unwrap();
                }
            },
        );
        assert!(at_its_name, "the mark was at its name, unflushed");
        assert!(!home.unkept(TXN).exists(), "taken back by the commit");
        assert_eq!(gate.take_released(), vec![Writer::Settings]);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// The temporaries standing beside `home`'s mark of [`TXN`]: the files of
    /// its transaction folder a durable write names `*.tmp`.
    fn temporaries_beside_the_mark(home: &Home) -> BTreeSet<PathBuf> {
        std::fs::read_dir(home.transaction(TXN))
            .unwrap()
            .map(|entry| entry.unwrap())
            .filter(|entry| {
                entry.file_type().unwrap().is_file()
                    && entry.file_name().to_string_lossy().ends_with(".tmp")
            })
            .map(|entry| entry.path())
            .collect()
    }

    /// `home`'s transaction folder of [`TXN`], with a directory standing at the
    /// mark's name: every rename of a written mark over it is refused (Windows
    /// `MoveFileExW` will not replace a directory; macOS `rename(2)` answers
    /// `EISDIR`) — a held rename, on every platform, until the directory goes.
    fn mark_held_by_a_directory(home: &Home) {
        std::fs::create_dir_all(home.unkept(TXN)).unwrap();
    }

    /// RED (T-UNKEPT-MARK-ONE-DURABLE-WRITE) — **a held `unkept` mark writes
    /// and flushes its temporary once, and each held turn is one rename**: the
    /// mark's rename is refused for `HELD` turns, then let go; the watch made
    /// one write, asked it `HELD + 1` times — the first its whole order, each
    /// later one the kept temporary's rename alone — and the same temporary
    /// stood beside the mark at the end of every held turn, so it was written
    /// and flushed once (`install_txn::DurableWrite` flushes a temporary when it
    /// writes it: `bt_platform::install_txn::tests::
    /// a_write_asked_again_after_a_refused_rename_flushes_its_file_once`). The
    /// landed mark names this build's version, no temporary is left, and the
    /// landing says the asks it took.
    ///
    /// MUTATION: in `Mark::ask_write`, make a fresh write at each ask (drop
    /// `staged` first) — `HELD + 1` writes made, a new temporary each turn.
    #[test]
    fn a_held_unkept_mark_flushes_its_temporary_once_and_renames_each_turn() {
        const HELD: u32 = 4;
        let root = scratch("mark-held-标记");
        let home = Home::at(root.join("home"));
        let job = refused_receipt(&home);
        mark_held_by_a_directory(&home);
        let gate = Gate::new();
        assert!(gate.defer(true, Writer::Settings));
        let disk = CountedDisk::default();
        let said = std::cell::RefCell::new(Vec::new());
        let say = |line: &str| said.borrow_mut().push(line.to_owned());
        let mut standing: Vec<BTreeSet<PathBuf>> = Vec::new();
        let (turns, _) = watch_by_turns(
            &gate,
            (&home, &disk),
            &job,
            watchdog_asleep().every,
            Told {
                wake: &|| {},
                say: &say,
            },
            None,
            &mut |turn, _| {
                standing.push(temporaries_beside_the_mark(&home));
                if turn == HELD {
                    std::fs::remove_dir(home.unkept(TXN)).unwrap();
                } else if turn == HELD + 2 {
                    rolled_back(&home);
                }
            },
        );
        assert_eq!(turns, HELD + 2);
        assert_eq!(disk.made.get(), 1, "one write made for the whole hold");
        assert_eq!(
            disk.writes.get(),
            HELD + 1,
            "asked once a turn: the whole order, then a rename a turn until it landed"
        );
        let held = &standing[..HELD as usize];
        assert!(
            held.iter().all(|temporaries| temporaries.len() == 1),
            "one temporary stands beside the held mark: {held:#?}"
        );
        assert!(
            held.windows(2).all(|pair| pair[0] == pair[1]),
            "the same temporary every held turn, written and flushed once: {held:#?}"
        );
        assert!(
            standing[HELD as usize..].iter().all(BTreeSet::is_empty),
            "the landing rename took it: {standing:#?}"
        );
        assert_eq!(
            std::fs::read(home.unkept(TXN)).unwrap(),
            crate::version::VERSION.as_bytes(),
            "the rollback finds the mark"
        );
        assert!(temporaries_beside_the_mark(&home).is_empty());
        let said = said.take();
        assert_eq!(
            lines_with(&said, "a change made in this trial is held and"),
            1,
            "the refusal is said once: {said:#?}"
        );
        assert_eq!(
            lines_with(
                &said,
                &format!("at the watch's ask {} after {HELD} refused", HELD + 1)
            ),
            1,
            "{said:#?}"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// RED (T-UNKEPT-MARK-ONE-DURABLE-WRITE) — **a decided transaction drops
    /// the mark's staged write and leaves no temporary**: the mark's rename is
    /// refused at every turn, so its write keeps a flushed temporary beside it;
    /// at the decision the write goes and its temporary with it — on a commit,
    /// already at the end of the turn that read it, while the watch still has
    /// its receipt to acknowledge; on a rollback, by the watch's end. Nothing
    /// of the mark is at its name either way, so a commit has nothing to take
    /// back and releases the held change.
    ///
    /// MUTATIONS: `install_txn::Rewrite`'s `Drop` does nothing (the temporary
    /// outlives the watch on both roads); in `mark_decided`, drop
    /// `mark.decided()` (the committed watch still holds it after the
    /// decision).
    #[test]
    fn a_decided_transaction_drops_the_marks_staged_write_and_leaves_no_temporary() {
        const DECIDED: u32 = 3;
        let root = scratch("mark-dropped-标记");
        for committed in [true, false] {
            let road = if committed {
                "committed"
            } else {
                "rolled back"
            };
            let home = Home::at(root.join(road));
            let job = refused_receipt(&home);
            mark_held_by_a_directory(&home);
            let gate = Gate::new();
            assert!(gate.defer(true, Writer::Pins));
            let disk = CountedDisk::default();
            let mut standing: Vec<BTreeSet<PathBuf>> = Vec::new();
            let (turns, _) = watch_by_turns(
                &gate,
                (&home, &disk),
                &job,
                watchdog_asleep().every,
                Told::to_the_log(&|| {}),
                None,
                &mut |turn, _| {
                    standing.push(temporaries_beside_the_mark(&home));
                    if turn == DECIDED {
                        if committed {
                            std::fs::write(home.journal(), journal_bytes(TXN, Phase::Committed))
                                .unwrap();
                        } else {
                            rolled_back(&home);
                        }
                    }
                },
            );
            assert_eq!(disk.made.get(), 1, "{road}");
            assert!(
                standing[..DECIDED as usize]
                    .iter()
                    .all(|temporaries| temporaries.len() == 1),
                "{road}: the held write keeps its temporary until the decision: {standing:#?}"
            );
            if committed {
                // The commit read, then a turn acknowledging the receipt.
                assert_eq!(turns, DECIDED + 1, "{road}");
                assert!(
                    standing[DECIDED as usize].is_empty(),
                    "{road}: dropped at the decision, not at the watch's end: {standing:#?}"
                );
                assert_eq!(gate.take_released(), vec![Writer::Pins], "{road}");
            } else {
                assert_eq!(turns, DECIDED, "{road}");
            }
            assert!(
                temporaries_beside_the_mark(&home).is_empty(),
                "{road}: no temporary outlives the watch"
            );
            assert!(!gate.has_marked_unkept(), "{road}");
            assert!(
                home.unkept(TXN).is_dir(),
                "{road}: nothing of the mark at its name"
            );
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    /// RED (T-TRIAL-WATCH-REPEATS-BOUND) — **U-35's reserved trial asks to
    /// commit itself at each turn until the decision, and a refused streak is
    /// said once**: its first refusal, with what that ask said on its way (a
    /// held journal's rounds); the asks after it in the streak — a `Pending`
    /// among them does not end it — say nothing; its end says once how many
    /// asks were refused and the last refusal, whether the trial then commits
    /// itself or the journal decides first; an ask that ends the streak by
    /// committing says what it said on its way (the hold it outlasted) first. Nothing gives the asking up: it
    /// is the trial's one road to its own commit.
    ///
    /// MUTATIONS: in `watch`, give the asking up at a refusal
    /// (`commit_itself = None` on `Err`); let every ask speak (`quiet` always
    /// `false`); drop what the ending ask said on its way.
    #[test]
    fn a_reserved_trials_self_commit_is_asked_until_the_decision_and_said_once_per_streak() {
        const ROUND: &str = "BT_UPDATE_JOURNAL held by another program (the test's round, 日志)";
        const REFUSED: &str = "could not be committed by its own receipt";
        let reserved_trial = |tag: &str| {
            let home = Home::at(scratch(tag).join("home"));
            let job = refused_receipt(&home);
            // Its folder is there: the receipt's removal acknowledges the
            // commit.
            std::fs::create_dir_all(home.transaction(TXN)).unwrap();
            std::fs::write(
                home.journal(),
                journal_bytes(
                    TXN,
                    Phase::TrialStarting {
                        nonce: nonce(),
                        began_ms: 1_700_000_000_000,
                    },
                ),
            )
            .unwrap();
            let gate = Gate::new();
            assert!(gate.defer(true, Writer::Session));
            gate.ready_for_a_test();
            (home, job, gate)
        };

        // Refused at four asks, `Pending` at the fifth, refused at two more,
        // then committed by itself.
        let (home, job, gate) = reserved_trial("own-commit-streak");
        let asked = std::cell::Cell::new(0_u32);
        let mut commit = |say: &dyn Fn(&str)| {
            asked.set(asked.get() + 1);
            say(ROUND);
            match asked.get() {
                5 => Ok(LastTrialCommit::Pending),
                8 => Ok(LastTrialCommit::Committed),
                ask => Err(format!("the journal is held, ask {ask}")),
            }
        };
        let said = std::cell::RefCell::new(Vec::new());
        let say = |line: &str| said.borrow_mut().push(line.to_owned());
        let woken = std::cell::Cell::new(0_u32);
        watch_by_turns(
            &gate,
            (&home, &OnDisk),
            &job,
            watchdog_asleep().every,
            Told {
                wake: &|| woken.set(woken.get() + 1),
                say: &say,
            },
            Some(&mut commit),
            &mut |_, _| {},
        );
        assert_eq!(asked.get(), 8, "asked at each turn until it committed");
        assert_eq!(woken.get(), 1);
        assert_eq!(gate.take_released(), vec![Writer::Session]);
        let said = said.take();
        assert_eq!(
            lines_with(&said, ROUND),
            2,
            "the first ask's rounds and the ending ask's, no others: {said:#?}"
        );
        assert_eq!(lines_with(&said, REFUSED), 1, "{said:#?}");
        assert_eq!(
            lines_with(
                &said,
                "its own commit was refused at 6 asks of the trial's watch, the last: the journal is held, ask 7; then it answered Committed"
            ),
            1,
            "{said:#?}"
        );
        let _ = std::fs::remove_dir_all(home.root().parent().unwrap());

        // Refused at every ask: asked until the journal decides, and the
        // streak's end is said then.
        const DECIDED: u32 = 5;
        let (home, job, gate) = reserved_trial("own-commit-decided");
        let asked = std::cell::Cell::new(0_u32);
        let mut commit = |say: &dyn Fn(&str)| {
            asked.set(asked.get() + 1);
            say(ROUND);
            Err("the journal is held".to_owned())
        };
        let said = std::cell::RefCell::new(Vec::new());
        let say = |line: &str| said.borrow_mut().push(line.to_owned());
        watch_by_turns(
            &gate,
            (&home, &OnDisk),
            &job,
            watchdog_asleep().every,
            Told {
                wake: &|| {},
                say: &say,
            },
            Some(&mut commit),
            &mut |turn, _| {
                if turn == DECIDED {
                    rolled_back(&home);
                }
            },
        );
        assert_eq!(
            asked.get(),
            DECIDED + 1,
            "one ask a turn up to the decision"
        );
        let said = said.take();
        assert_eq!(lines_with(&said, ROUND), 1, "{said:#?}");
        assert_eq!(lines_with(&said, REFUSED), 1, "{said:#?}");
        assert_eq!(
            lines_with(
                &said,
                &format!(
                    "its own commit was refused at {} asks of the trial's watch, the last: the journal is held; the journal decided it",
                    DECIDED + 1
                )
            ),
            1,
            "{said:#?}"
        );
        assert!(gate.pending().is_empty(), "dropped");
        let _ = std::fs::remove_dir_all(home.root().parent().unwrap());
    }

    /// RED (U-37, H.4 rules A1 and A3) — **a trial's watch, in a process of its
    /// own, hands its transaction back to a rescue build that knows the word
    /// with its own exact identity and state — `--from-trial
    /// <pid>:<started>:unready` — and the process does not end itself.**
    ///
    /// The child is a copy of this test binary running the real watch and the
    /// product's `hand_back`, whose start is recorded into a file (the rescue
    /// build's argv); the rescue executable is a real program carrying
    /// `VERSIONINFO` 0.4.7. The parent reads the line through the recovery
    /// door's own grammar and ends the child by its handle. (Withdrawn (g).2
    /// ended a not-ready trial with exit code 3 right after the start.)
    ///
    /// MUTATION: in `update_trial::hand_back`, leave the `--from-trial` word
    /// out of the line.
    #[cfg(windows)]
    #[test]
    fn a_trial_watch_in_a_process_of_its_own_hands_back_its_identity_and_stays() {
        if let Ok(root) = std::env::var("BT_U37_WATCH_CHILD") {
            let root = PathBuf::from(root);
            let home = Home::at(root.join("home"));
            struct IntoAFile(PathBuf);
            impl Starter for IntoAFile {
                fn start(
                    &mut self,
                    program: &Path,
                    line: &[std::ffi::OsString],
                ) -> io::Result<u32> {
                    let mut said = program.display().to_string();
                    for word in line {
                        said.push('\n');
                        said.push_str(&word.to_string_lossy());
                    }
                    std::fs::write(&self.0, said)?;
                    Ok(std::process::id())
                }
            }
            let gate: &'static Gate = Box::leak(Box::new(Gate::new()));
            let spawned = bt_platform::spawn_at_priority(
                "bt-u37-watch-child",
                bt_platform::ThreadPriority::BelowNormal,
                move |ctx| {
                    let mut starter = IntoAFile(root.join("line.txt"));
                    let mut hand_back = |ready: bool| {
                        hand_back(ctx, &home, TXN, ready, FROM_TRIAL_SINCE, &mut starter)
                    };
                    let mut watchdog = Watchdog {
                        every: Duration::from_millis(100),
                        hand_back: &mut hand_back,
                    };
                    watch(
                        gate,
                        (
                            &home.journal(),
                            Mark::on_disk(&home.unkept(TXN)),
                            &home.receipt_path(TXN, &nonce()),
                        ),
                        TXN,
                        Cadence::every(Duration::from_millis(10)),
                        Told::to_the_log(&|| {}),
                        None,
                        &mut watchdog,
                    );
                },
            )
            .unwrap();
            // The child ends by itself, whatever the parent does: its watch
            // never decides, so it is left behind when this returns.
            drop(spawned);
            // The parent ends it by its handle; this only bounds an orphan.
            std::thread::sleep(Duration::from_secs(600));
            return;
        }
        let root = scratch("watch-child");
        let home = Home::at(root.join("home"));
        std::fs::create_dir_all(home.root()).unwrap();
        let rescue = root.join("rescue-folio.exe");
        bt_platform::trust_harness::program(
            &rescue,
            bt_platform::trust::FileVersion([0, 4, 7, 0]),
            bt_platform::trust_harness::Behaviour::Returns,
        )
        .unwrap();
        let mut journal = Journal::parse(&journal_bytes(TXN, trial_phase())).unwrap();
        journal.rescue = rescue.display().to_string();
        std::fs::write(home.journal(), journal.encode()).unwrap();
        let child = bt_platform::quiet_command(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "update_trial::tests::a_trial_watch_in_a_process_of_its_own_hands_back_its_identity_and_stays",
                "--nocapture",
            ])
            .env("BT_U37_WATCH_CHILD", &root)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .unwrap();
        /// Ends the child by its own handle whatever this test does.
        struct Ended(std::process::Child);
        impl Drop for Ended {
            fn drop(&mut self) {
                let _ = self.0.kill();
                let _ = self.0.wait();
            }
        }
        let mut child = Ended(child);
        let line = root.join("line.txt");
        let give_up = Instant::now() + Duration::from_secs(60);
        while !line.exists() {
            assert!(Instant::now() < give_up, "the child hands back");
            std::thread::sleep(Duration::from_millis(20));
        }
        std::thread::sleep(Duration::from_millis(200));
        let said = std::fs::read_to_string(&line).unwrap();
        let mut words = said.lines();
        assert_eq!(words.next(), Some(rescue.display().to_string().as_str()));
        let line: Vec<std::ffi::OsString> = words.map(std::ffi::OsString::from).collect();
        let Some(Ok(crate::cli::UpdateDoor::Recover {
            home: None,
            then_launch: None,
            handed_back: Some(handed),
        })) = crate::cli::update_door(line.clone())
        else {
            panic!("the recovery door's line: {line:?}");
        };
        let pid = child.0.id();
        assert_eq!(
            handed.process,
            bt_platform::install_flip::Running {
                pid,
                started: bt_platform::install_flip::started_of(pid).unwrap(),
            }
        );
        assert!(!handed.ready, "its first text never reached the glass");
        std::thread::sleep(Duration::from_millis(500));
        assert!(
            matches!(child.0.try_wait(), Ok(None)),
            "the trial does not end itself"
        );
        drop(child);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// RED (U-37) — **a receipt whose write the storage worker could not make
    /// is written again by the trial's watch once the home takes it**, create-
    /// new, byte for byte the receipt that was handed over.
    ///
    /// The macOS rehearsal's D14: the home made read-only while the trial
    /// starts refuses its one receipt, and a healthy trial nobody can commit
    /// runs on with its writes held back. The real storage worker is asked
    /// here; its transaction folder is missing, so its write is refused, and
    /// the watch owes it; the folder then appears.
    ///
    /// MUTATION: in `Gate::write_owed_receipt`, answer `None` (never write it
    /// again).
    #[test]
    fn a_refused_receipt_is_written_again_by_the_watch() {
        let root = scratch("receipt-again");
        let home = Home::at(root.join("home"));
        let journal = root.join("journal.json");
        std::fs::write(&journal, journal_bytes(TXN, trial_phase())).unwrap();
        let mut store = persist::SessionStore::at(
            root.join("data").join("session.json"),
            root.join("data").join("session.lock"),
        );
        let job = ReceiptJob {
            path: home.receipt_path(TXN, &nonce()),
            bytes: Receipt {
                txn: TXN,
                nonce: nonce(),
                pid: std::process::id(),
                version: crate::version::VERSION.to_owned(),
                started: None,
            }
            .encode(),
            journal: journal.clone(),
            txn: TXN,
        };
        let gate: &'static Gate = Box::leak(Box::new(Gate::new()));
        gate.adopt_claim();
        assert!(gate.hand_receipt());
        gate.keep_receipt(job.clone());
        gate.await_receipt(store.write_receipt(job.clone()).expect("a writer"));
        let watched = journal.clone();
        let acknowledged = job.path.clone();
        let watcher = std::thread::spawn(move || {
            watch(
                gate,
                (
                    &watched,
                    Mark::on_disk(&watched.with_file_name(crate::update_txn::UNKEPT_FILE)),
                    &acknowledged,
                ),
                TXN,
                Cadence::every(Duration::from_millis(5)),
                Told::to_the_log(&|| {}),
                None,
                &mut watchdog_asleep(),
            );
        });
        std::thread::sleep(Duration::from_millis(150));
        assert!(!job.path.exists(), "the home refuses it for now");
        std::fs::create_dir_all(home.transaction(TXN)).unwrap();
        let give_up = Instant::now() + Duration::from_secs(10);
        while !job.path.exists() {
            assert!(Instant::now() < give_up, "the watch writes it again");
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(std::fs::read(&job.path).unwrap(), job.bytes);
        std::fs::write(&journal, journal_bytes(TXN, Phase::Committed)).unwrap();
        watcher.join().unwrap();
        assert!(!job.path.exists(), "the final decision retires the receipt");
        store.close();
        let _ = std::fs::remove_dir_all(&root);
    }

    /// PIN (U-37) — **the watchdog's period is the road's own budgets summed**:
    /// the trial's deadline, the stop's two graces and the declaration's retry
    /// — past every decision a lock holder alive would make about a trial it
    /// watches, and still under two minutes.
    ///
    /// MUTATION: `WATCHDOG` = the trial's deadline alone (90 s).
    #[test]
    fn the_watchdog_comes_after_every_decision_a_live_holder_makes() {
        let limits = crate::update_apply::Limits::PRODUCT;
        let decided = Duration::from_millis(limits.trial_within_ms)
            + limits.quit_within
            + limits.end_within
            + crate::update_apply::JOURNAL_HELD_WITHIN;
        assert_eq!(WATCHDOG, decided);
        assert!(WATCHDOG < Duration::from_secs(120), "{WATCHDOG:?}");
    }

    /// RED (U-13) — **the receipt is written by the storage worker, never by
    /// the thread that asks for it, and is the frozen receipt of this trial.**
    ///
    /// F-14: the window thread emits readiness and stays runnable; a
    /// storage-lane worker writes the receipt create-new and flushes it. The
    /// store is the product's own, over a private folder; the answer says
    /// which thread wrote.
    ///
    /// MUTATION: in `SessionWriter::send_receipt`, answer
    /// `write_receipt(&job)` on the calling thread instead of sending the job.
    #[test]
    fn the_receipt_is_written_off_the_window_thread() {
        let root = scratch("receipt");
        let home = Home::at(root.join("home"));
        std::fs::create_dir_all(home.transaction(TXN)).unwrap();
        let mut store = persist::SessionStore::at(
            root.join("data").join("session.json"),
            root.join("data").join("session.lock"),
        );
        let receipt = Receipt {
            txn: TXN,
            nonce: nonce(),
            pid: std::process::id(),
            version: crate::version::VERSION.to_owned(),
            started: None,
        };
        let path = home.receipt_path(TXN, &nonce());
        let answer = store
            .write_receipt(ReceiptJob {
                path: path.clone(),
                bytes: receipt.encode(),
                journal: granting(&home),
                txn: TXN,
            })
            .expect("the store has a writer");
        let written = answer
            .recv_timeout(Duration::from_secs(10))
            .expect("the worker answers");
        assert_eq!(written.result, Ok(()));
        assert_eq!(
            written.by,
            bt_platform::admission::Role::Worker("session-writer")
        );
        assert_ne!(bt_platform::admission::role(), written.by);
        assert_eq!(
            Receipt::parse(&std::fs::read(&path).unwrap()).unwrap(),
            receipt
        );
        assert_eq!(
            path.file_name().unwrap().to_string_lossy(),
            format!("health-{}", nonce())
        );
        store.close();
        let _ = std::fs::remove_dir_all(&root);
    }

    /// RED (U-13) — **an existing receipt is not overwritten**: the second
    /// write is refused and the first receipt stays byte for byte.
    ///
    /// MUTATION: write the receipt with `install_txn::durable_write` (which
    /// replaces) in `persist::write_receipt`.
    #[test]
    fn an_existing_receipt_is_not_overwritten() {
        let root = scratch("receipt-once");
        let home = Home::at(root.join("home"));
        std::fs::create_dir_all(home.transaction(TXN)).unwrap();
        granting(&home);
        let path = home.receipt_path(TXN, &nonce());
        let mut store = persist::SessionStore::at(
            root.join("data").join("session.json"),
            root.join("data").join("session.lock"),
        );
        let mut write = |pid: u32| {
            let bytes = Receipt {
                txn: TXN,
                nonce: nonce(),
                pid,
                version: "0.0.1".to_owned(),
                // A process that runs: this test process, by its own start
                // instant; any other pid at that instant names nobody.
                started: bt_platform::install_flip::started_of(std::process::id()),
            }
            .encode();
            store
                .write_receipt(ReceiptJob {
                    path: path.clone(),
                    bytes,
                    journal: home.journal(),
                    txn: TXN,
                })
                .unwrap()
                .recv_timeout(Duration::from_secs(10))
                .unwrap()
                .result
        };
        assert_eq!(write(std::process::id()), Ok(()));
        let first = std::fs::read(&path).unwrap();
        assert!(write(2).is_err(), "the second receipt is refused");
        assert_eq!(std::fs::read(&path).unwrap(), first);
        store.close();
        let _ = std::fs::remove_dir_all(&root);
    }

    /// RED (E1; role #4, the trial's receipt writer: site R1,
    /// `update_apply::read_receipt`, as `write_receipt` reads what stands at
    /// its own name) — **a receipt at the trial's name that this build cannot
    /// read is never written over**: a later receipt version, a v1 receipt
    /// with a word this build does not read, and bytes that are no receipt
    /// are each kept byte for byte, and the write is refused.
    ///
    /// MUTATION: drop the version check from the receipt's read (`versioned`
    /// in `Receipt::parse`): a later receipt of the same trial that names no
    /// running process reads as an earlier attempt and is replaced.
    #[test]
    fn a_receipt_this_build_cannot_read_is_never_written_over() {
        let root = scratch("beyond-receipt");
        let home = Home::at(root.join("home"));
        let path = root.join("health");
        let me = std::process::id();
        let mine = Receipt {
            txn: TXN,
            nonce: nonce(),
            pid: me,
            version: crate::version::VERSION.to_owned(),
            started: bt_platform::install_flip::started_of(me),
        };
        let job = ReceiptJob {
            path: path.clone(),
            bytes: mine.encode(),
            journal: granting(&home),
            txn: TXN,
        };
        let earlier = Receipt {
            pid: 2,
            version: crate::update_txn::LATER_BUILD.to_owned(),
            started: None,
            ..mine
        };
        for (what, there) in crate::update_txn::receipt_beyond_inputs(&earlier) {
            std::fs::write(&path, &there).unwrap();
            let written = write_receipt(&job);
            assert!(written.is_err(), "{what}: {written:?}");
            assert_eq!(std::fs::read(&path).unwrap(), there, "{what}: kept");
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    /// RED (0.4.8 E6) — **a receipt is written only over a journal its
    /// writer reads whole** ([`Role::ReceiptWrite`], which never accepts what
    /// it cannot read): over an unknown header word, an unknown body word,
    /// bytes that are no journal, a journal that cannot be read, no journal,
    /// and another transaction's journal, the write is refused and nothing
    /// is at the receipt's name; over this transaction's `Trial` it is
    /// written.
    ///
    /// MUTATION: in `receipt_granted`, grant a journal that is not read whole
    /// (answer `Ok` for every `Sight` but `Known`).
    #[test]
    fn no_receipt_is_written_over_a_journal_the_writer_cannot_read_whole() {
        let root = scratch("receipt-beyond-journal");
        let home = Home::at(root.join("home"));
        std::fs::create_dir_all(home.transaction(TXN)).unwrap();
        let job = ReceiptJob {
            path: home.receipt_path(TXN, &nonce()),
            bytes: Receipt {
                txn: TXN,
                nonce: nonce(),
                pid: std::process::id(),
                version: crate::version::VERSION.to_owned(),
                started: None,
            }
            .encode(),
            journal: home.journal(),
            txn: TXN,
        };
        let refused = |what: &str| {
            let written = write_receipt(&job);
            assert!(written.is_err(), "{what}: {written:?}");
            assert!(!job.path.exists(), "{what}: no receipt");
        };
        let known = journal_bytes(TXN, trial_phase());
        for (what, bytes) in crate::update_txn::beyond_inputs(&known) {
            std::fs::write(home.journal(), &bytes).unwrap();
            refused(what);
        }
        std::fs::write(
            home.journal(),
            journal_bytes(TxnId::new([0x11; 16]), trial_phase()),
        )
        .unwrap();
        refused("another transaction's journal");
        std::fs::remove_file(home.journal()).unwrap();
        refused("no journal");
        crate::update_txn::a_journal_that_cannot_be_read(&home.journal());
        refused("a journal that cannot be read");
        std::fs::remove_dir_all(home.journal()).unwrap();
        std::fs::write(home.journal(), &known).unwrap();
        assert_eq!(write_receipt(&job), Ok(()));
        assert_eq!(std::fs::read(&job.path).unwrap(), job.bytes);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// RED (U-35 round 3, the review's F1) — **what is already at a trial's
    /// receipt name decides whether its receipt is written there**: the same
    /// receipt is already written; an earlier attempt of the same trial — this
    /// transaction and nonce, naming no running process (its pid at another
    /// start instant, as a reused pid would be, or no start instant at all) —
    /// is replaced; a receipt naming a running process, or one of another
    /// transaction or nonce, is never written over.
    ///
    /// MUTATION: in `at_its_name`, drop `!names_a_running_process(there)` (a
    /// live receipt is replaced); drop the transaction and nonce check (a
    /// foreign one is replaced); or in `write_receipt`, never replace (the
    /// earlier attempt stays).
    #[test]
    fn a_receipt_is_replaced_only_when_it_is_an_earlier_attempt_of_the_same_trial() {
        let root = scratch("receipt-rule");
        let home = Home::at(root.join("home"));
        std::fs::create_dir_all(home.transaction(TXN)).unwrap();
        let path = home.receipt_path(TXN, &nonce());
        let me = std::process::id();
        let now = bt_platform::install_flip::started_of(me);
        let receipt = |txn: TxnId, nonce: Nonce, pid: u32, started: Option<u64>| Receipt {
            txn,
            nonce,
            pid,
            version: "0.4.7".to_owned(),
            started,
        };
        let mine = receipt(TXN, nonce(), me, now);
        let job = ReceiptJob {
            path: path.clone(),
            bytes: mine.encode(),
            journal: granting(&home),
            txn: TXN,
        };
        assert!(now.is_some(), "this process reads its own start instant");
        let other_txn = TxnId::new([0x11; 16]);
        let other_nonce = Nonce::new([0x22; 32]);
        let running = Receipt {
            version: "0.4.6".to_owned(),
            ..mine.clone()
        };
        // (what is there, whether this receipt replaces it)
        for (there, replaced) in [
            // A running process: this one, by its true start instant.
            (running, false),
            // Its pid at another start instant: a reused pid names nobody.
            (receipt(TXN, nonce(), me, now.map(|at| at + 1)), true),
            // No start instant: names nobody.
            (receipt(TXN, nonce(), 4, None), true),
            // Another transaction's, or another nonce's, at this name.
            (receipt(other_txn, nonce(), 4, None), false),
            (receipt(TXN, other_nonce, 4, None), false),
        ] {
            let written_there = there.encode();
            std::fs::write(&path, &written_there).unwrap();
            let answer = write_receipt(&job);
            let on_disk = std::fs::read(&path).unwrap();
            if replaced {
                assert_eq!(answer, Ok(()), "an earlier attempt: {there:?}");
                assert_eq!(on_disk, job.bytes, "replaced: {there:?}");
            } else {
                assert!(answer.is_err(), "kept: {there:?}");
                assert_eq!(on_disk, written_there, "byte for byte: {there:?}");
            }
        }
        // The same receipt already there is written.
        std::fs::write(&path, &job.bytes).unwrap();
        assert_eq!(write_receipt(&job), Ok(()));
        let _ = std::fs::remove_dir_all(&root);
    }

    /// RED (U-35 round 3, the review's F3) — **`Unprovable` is said once and
    /// never asked again**: the trial stays uncommitted, its writes held,
    /// until the journal is decided by somebody else.
    ///
    /// The seam is the watch's own order, as in
    /// `the_reserved_trial_commits_itself_only_once_ready`: the watchdog, due
    /// every turn, makes the trial ready on its first call and writes the
    /// decision a recovery would on its third.
    ///
    /// MUTATION: in the watch, treat `Unprovable` as `Pending` (asked every
    /// turn for ever).
    #[test]
    fn an_unprovable_trial_stops_asking_to_commit_itself() {
        let root = scratch("unprovable");
        let journal = root.join("journal.json");
        std::fs::write(
            &journal,
            journal_bytes(
                TXN,
                Phase::TrialStarting {
                    nonce: nonce(),
                    began_ms: 1_700_000_000_000,
                },
            ),
        )
        .unwrap();
        let gate = Gate::new();
        assert!(gate.defer(true, Writer::Settings));
        let (asked, turns) = (std::cell::Cell::new(0_usize), std::cell::Cell::new(0_usize));
        let mut commit = |_: &dyn Fn(&str)| {
            asked.set(asked.get() + 1);
            Ok(LastTrialCommit::Unprovable)
        };
        let mut watchdog_turn = |_: bool| {
            turns.set(turns.get() + 1);
            match turns.get() {
                1 => gate.ready_for_a_test(),
                3 => std::fs::write(&journal, journal_bytes(TXN, Phase::Committed)).unwrap(),
                _ => {}
            }
            None
        };
        watch(
            &gate,
            (
                &journal,
                Mark::on_disk(&journal.with_file_name(crate::update_txn::UNKEPT_FILE)),
                &journal.with_file_name("health-test"),
            ),
            TXN,
            Cadence::every(Duration::ZERO),
            Told::to_the_log(&|| {}),
            Some(&mut commit),
            &mut Watchdog {
                every: Duration::ZERO,
                hand_back: &mut watchdog_turn,
            },
        );
        assert_eq!(asked.get(), 1, "asked once, then never again");
        assert!(turns.get() >= 3);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// RED (U-13) — **the receipt is due once, only after the trial's claim
    /// was adopted and only while its transaction is undecided.**
    ///
    /// MUTATION: drop `state.claim_adopted &&` from `Gate::hand_receipt`.
    #[test]
    fn the_receipt_is_due_once_after_the_claim_and_before_a_decision() {
        let gate = Gate::new();
        assert!(!gate.hand_receipt(), "no claim adopted yet");
        gate.adopt_claim();
        assert!(gate.hand_receipt());
        assert!(!gate.hand_receipt(), "once");
        let decided = Gate::new();
        decided.adopt_claim();
        decided.decide(TrialSight::Ended);
        assert!(!decided.hand_receipt(), "a rollback wants no receipt");
    }

    /// RED (U-13) — **a trial adopts the data directory's claim, so the claim
    /// table answers "this process" from the first ask; a claim held elsewhere
    /// is asked for until the wait runs out, and then refused by name.**
    ///
    /// MUTATION: drop `persist::adopt_claim(storage, claim);` from
    /// `take_the_claim_within` (the claim is taken and let go).
    #[test]
    fn a_trial_adopts_its_claim_before_anything_asks_who_writes() {
        let root = scratch("claim");
        let free = root.join("free");
        let held = root.join("held");
        std::fs::create_dir_all(&free).unwrap();
        std::fs::create_dir_all(&held).unwrap();
        let gate = Gate::new();
        assert_eq!(
            take_the_claim_within(&gate, &free, Duration::from_secs(2), false, || None),
            Claimed::Ours
        );
        assert!(
            persist::try_claim(&free).is_err(),
            "the claim is still held — by the table it was adopted into"
        );
        assert!(persist::is_writer_of(&free), "adopted: this process writes");
        assert!(gate.hand_receipt(), "and the trial may say it is ready");

        let holder = persist::try_claim(&held).expect("the test holds this one");
        let gate = Gate::new();
        let Claimed::NotHad(refused) =
            take_the_claim_within(&gate, &held, Duration::from_millis(300), false, || {
                panic!("a trial a holder launched never offers its launch")
            })
        else {
            panic!("held elsewhere for the whole wait");
        };
        assert!(refused.contains("does not start"), "{refused}");
        assert!(!gate.hand_receipt(), "no claim, no receipt");
        drop(holder);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// RED (0.4.8 E3, #17) — **a person's start standing in for U-35's
    /// reserved trial, beside that trial already running, hands its launch
    /// over to it or opens its own window — never leaves with nothing
    /// shown**: while the claim is held, each refusal offers the launch to its
    /// holder — taken, the start leaves with the hand-over's code; never taken
    /// by the wait's end, it stands down and opens its own window, the line
    /// saying why. A trial a holder launched offers nothing and does not start
    /// (§C.7).
    ///
    /// MUTATION: in `take_the_claim_within`, answer a stand-in's end of the wait
    /// as a launched trial's (`Claimed::NotHad`, the silent 30 s exit before
    /// E3), or never ask `offer`.
    #[test]
    fn a_start_beside_the_reserved_trial_hands_its_launch_over_or_opens_its_own_window() {
        let root = scratch("beside-the-reserve-预留");
        let held = root.join("held");
        std::fs::create_dir_all(&held).unwrap();
        let holder = persist::try_claim(&held).expect("the reserved trial holds it");

        let mut asked = 0;
        let taken =
            take_the_claim_within(&Gate::new(), &held, Duration::from_secs(600), true, || {
                asked += 1;
                (asked == 2).then_some(0)
            });
        assert_eq!(
            taken,
            Claimed::HandedOver(0),
            "the trial answered the second ask"
        );
        assert_eq!(asked, 2);

        let gate = Gate::new();
        let Claimed::StoodDown(line) =
            take_the_claim_within(&gate, &held, Duration::ZERO, true, || None)
        else {
            panic!("a stand-in the trial never answers opens its own window");
        };
        assert!(line.contains("opens a window of its own"), "{line}");
        assert!(!gate.hand_receipt(), "no claim, no receipt");

        assert!(matches!(
            take_the_claim_within(&Gate::new(), &held, Duration::ZERO, false, || {
                panic!("a trial a holder launched never offers its launch")
            }),
            Claimed::NotHad(_)
        ));
        drop(holder);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// RED (0.4.8 E3, #17) — **a stand-in that stood down is no trial, holds
    /// every write for its life, and its card says the update did not finish
    /// and that this session's changes are not kept**: through the product's
    /// claim step over a claim another holder keeps, in a process of its own —
    /// the same writers over the same folder as a held start's, through each
    /// one's product entry, write nothing.
    ///
    /// MUTATION: in `update_startup::is_held`, ask `HELD` alone (the stood-down
    /// start writes the new build's data over as a non-trial).
    #[test]
    fn a_start_that_stood_down_beside_the_reserved_trial_writes_nothing_durable() {
        const SELECTOR: &str = "update_trial::tests::a_start_that_stood_down_beside_the_reserved_trial_writes_nothing_durable";
        if let Some(root) = child_root(SELECTOR) {
            let home = Home::at(root.join("更新 home"));
            assert!(update_startup::become_stand_in(TXN, nonce(), home.clone()));
            let held = root.join("held by the reserved trial");
            std::fs::create_dir_all(&held).unwrap();
            let _holder = persist::try_claim(&held).expect("the reserved trial holds it");
            assert!(matches!(
                take_the_claim_for(&held, Duration::ZERO, || None),
                Claimed::StoodDown(_)
            ));
            assert_eq!(update_startup::trial(), None, "no trial");
            assert!(!update_startup::is_last_trial());
            assert_eq!(update_startup::held(), Some(TXN));
            assert!(
                !run_the_start_writers(&root),
                "the carry's $PROFILE member ran (ProfileMigration)"
            );
            assert!(writes_are_deferred());
            assert_eq!(receipt_due(), None, "no receipt");
            assert!(take_released().is_empty(), "nothing is released");
            let failure = update_startup::failed().expect("a card");
            assert_eq!(
                failure,
                crate::update_job::Failure::BesideTheTrial {
                    folder: home.root().to_path_buf()
                }
            );
            let paint = crate::update_card::paint(&crate::update_job::State::Failed(None, failure))
                .expect("a failed card");
            assert_eq!(paint.heading.as_deref(), Some("The update did not finish."));
            assert_eq!(
                paint.detail.as_deref(),
                Some("Update incomplete. Changes made in this session are not kept.")
            );
            return;
        }
        let root = scratch("stood-down");
        seed_what_the_old_build_left(&root);
        let before = every_file(&root);
        run_in_a_process_of_its_own(SELECTOR, &root);
        let changed: Vec<String> = changes(&before, &every_file(&root))
            .into_iter()
            .filter(|line| !line.contains(crate::diagnostics::LOG_FILENAME))
            .filter(|line| !line.contains("held by the reserved trial"))
            .collect();
        assert!(
            changed.is_empty(),
            "the start that stood down wrote:\n{}",
            changed.join("\n")
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    // ─────────────────────── a start's writers, in a process of their own ───────────────────────

    /// The variable that makes this test binary's child run one test.
    const CHILD: &str = "BT_UPDATE_TRIAL_TEST_CHILD";
    /// The child's private root, from the parent.
    const CHILD_ROOT: &str = "BT_UPDATE_TRIAL_TEST_ROOT";

    /// **Run `selector` again, alone, in a process whose data folder, local
    /// folder and home are under `root`**, and pass only if it passed there.
    ///
    /// A process of its own because the trial is a fact once per process
    /// (`update_startup::become_trial`) and the data folder is resolved once
    /// per process (`persist::storage_dir`).
    fn run_in_a_process_of_its_own(selector: &str, root: &Path) {
        let output = bt_platform::quiet_command(std::env::current_exe().unwrap())
            .args(["--exact", selector, "--nocapture", "--test-threads=1"])
            .env(CHILD, selector)
            .env(CHILD_ROOT, root)
            .env("APPDATA", root.join("roaming"))
            .env("LOCALAPPDATA", root.join("local"))
            .env("HOME", root.join("home"))
            .env("XDG_DATA_HOME", root.join("xdg"))
            .env("BT_POWERSHELL_PROFILE", root.join("profile.ps1"))
            .output()
            .expect("the harness can run one of its own tests");
        let said = String::from_utf8_lossy(&output.stdout);
        assert!(
            output.status.success() && said.contains("test result: ok. 1 passed"),
            "`{selector}` did not pass in its own process ({}):\n{said}\n{}",
            output.status,
            String::from_utf8_lossy(&output.stderr)
        );
    }

    /// The child's root, when this process is the child running `selector`.
    fn child_root(selector: &str) -> Option<PathBuf> {
        std::env::var_os(CHILD)
            .is_some_and(|named| named == selector)
            .then(|| std::env::var_os(CHILD_ROOT).map(PathBuf::from))
            .flatten()
    }

    /// The data folder a start in `root` finds before it has moved anything:
    /// the old name where the platform had one.
    fn seeded_data_folder(root: &Path) -> PathBuf {
        match bt_platform::host_platform() {
            bt_platform::HostPlatform::Windows => {
                root.join("roaming").join(persist::PREVIOUS_STORAGE_NAME)
            }
            bt_platform::HostPlatform::MacOs => root
                .join("home")
                .join("Library")
                .join("Application Support")
                .join(persist::STORAGE_NAME),
            bt_platform::HostPlatform::OtherUnix => root.join("xdg").join(persist::STORAGE_NAME),
        }
    }

    /// **The folder O left**: a data folder under its old name (where the
    /// platform had one), with a `settings.json` O wrote, a `keybindings.json`
    /// this build cannot read, the integration marks record and the reader's
    /// own profile — and, where this build carries Folio's PSReadLine, the
    /// module artefact another build wrote into the local data folder. Answers
    /// whether that last one stands.
    fn seed_what_the_old_build_left(root: &Path) -> bool {
        let data = seeded_data_folder(root);
        std::fs::create_dir_all(&data).unwrap();
        let settings = bt_persist::SettingsV1::default();
        bt_persist::write_settings_atomic(&data.join(persist::SETTINGS_FILE_NAME), &settings)
            .unwrap();
        std::fs::write(
            data.join(persist::KEYBINDINGS_FILE_NAME),
            "{ not what this build reads",
        )
        .unwrap();
        crate::shell_integration::profile_marks::Marks::default()
            .write(&data)
            .unwrap();
        std::fs::write(root.join("profile.ps1"), "# the reader's own profile\n").unwrap();
        // An edit an earlier stop kept and no start has said yet (T-RECOVERED-FOLDER).
        let recovered = data.join(crate::preview::RECOVERED_FOLDER);
        std::fs::create_dir_all(&recovered).unwrap();
        std::fs::write(
            recovered.join("2026-10-09T120000Z 说明.md"),
            "typed by hand — 手写\n",
        )
        .unwrap();
        // Another build's artefact (T-INTEGRATION-INJECT-2-BUILD): what a launch
        // removes once nothing holds it, and what a trial leaves for the commit.
        if crate::psreadline::module_files().is_empty() {
            return false;
        }
        let other = root
            .join("local")
            .join("Folio")
            .join("psmodules")
            .join("0123456789ab")
            .join("PSReadLine")
            .join("2.4.4");
        std::fs::create_dir_all(&other).unwrap();
        std::fs::write(other.join(crate::psreadline::ASSEMBLY), "another build's").unwrap();
        true
    }

    /// Every file under `root`, with its bytes.
    fn every_file(root: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
        fn walk(root: &Path, at: &Path, into: &mut BTreeMap<PathBuf, Vec<u8>>) {
            for entry in std::fs::read_dir(at).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    walk(root, &path, into);
                } else {
                    let bytes = std::fs::read(&path).unwrap();
                    into.insert(path.strip_prefix(root).unwrap().to_path_buf(), bytes);
                }
            }
        }
        let mut files = BTreeMap::new();
        walk(root, root, &mut files);
        files
    }

    /// Which writer a changed path belongs to, so a red names it.
    fn writer_of(path: &Path) -> &'static str {
        let text = path.to_string_lossy();
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        if text.contains("shell-integration") {
            "BashScript / ZshScripts"
        } else if name.contains(".rejected-") {
            "RefusedCopies"
        } else if name == "session.json" || name == "session.lock" {
            "Session"
        } else if name == persist::SETTINGS_FILE_NAME {
            "Settings"
        } else if name == persist::KEYBINDINGS_FILE_NAME {
            "Keybindings"
        } else if name == persist::PROFILES_FILE_NAME {
            "Profiles"
        } else if name == "pins.json" {
            "Pins"
        } else if name == crate::grant_records::GRANTS_FILE_NAME {
            "Grants"
        } else if name == crate::recovered::ANNOUNCED_RECORD {
            "RecoveredAnnouncement"
        } else if name.starts_with("update-check") {
            "UpdateCheck"
        } else if text.contains("psmodules") {
            "PsReadLineModule"
        } else if name == "profile.ps1" || text.contains("marks") {
            "ProfileMigration"
        } else if text.contains(persist::STORAGE_NAME) {
            "DataFolderMove"
        } else {
            "unknown"
        }
    }

    /// **A start's durable writers, in `Runtime::create`'s order**, each driven
    /// through its own product entry and each asked to write something: the
    /// data folder, the stores and a change to each, the update check's state,
    /// the carry pass's `$PROFILE` member, the shell scripts and Folio's
    /// PSReadLine module (written as a Windows PowerShell birth writes it, with
    /// the launch's removal of other builds' artefacts), and the recovered
    /// folder's record. The registry writers (the
    /// Explorer repair, the toast identity) are not run here: a test that
    /// reached them would change the machine it runs on.
    ///
    /// Answers whether the carry pass's `$PROFILE` member ran — the trial did not hold it back
    /// (`Writer::ProfileMigration`) — run on a worker of its own, as the pass runs it.
    fn run_the_start_writers(root: &Path) -> bool {
        // Settled as `main`'s claim settles it: this is a start's process of its own, under the
        // private `APPDATA` the harness handed it.
        let storage = persist::settle_storage_dir()
            .value()
            .data_folder()
            .to_path_buf();
        let now = std::time::Instant::now();

        let mut session = persist::SessionStore::open();
        let mut document = session.loaded().clone();
        document.cursor_style = bt_persist::SessionCursorStyleV1::Underline;
        session.record(document, now);
        session.flush();

        let mut settings = persist::SettingsStore::open(session.lane());
        let mut changed = settings.loaded().clone();
        changed.update_check = !changed.update_check;
        settings.store(changed);
        // Lands by receipt on the storage worker: waited for, within the suite's patience, so
        // the session's close below finds nothing of the documents still queued.
        settings.settle();

        let mut keybindings = persist::KeybindingsStore::open(session.lane());
        keybindings.store(vec![
            serde_json::from_value(serde_json::json!({ "action": "new-tab", "chord": "Ctrl+T" }))
                .unwrap(),
        ]);
        keybindings.settle();

        let mut profiles = persist::ProfilesStore::open(session.lane());
        profiles.store(bt_persist::ProfilesV1 {
            schema_version: bt_persist::PROFILES_SCHEMA_VERSION,
            profiles: vec![bt_persist::ProfileEntryV1 {
                id: "pwsh".to_owned(),
                ..bt_persist::ProfileEntryV1::default()
            }],
        });
        let _ = profiles.settle();

        let mut pins = crate::pins::PinsStore::open(session.lane());
        pins.store(bt_persist::PinsV1 {
            pins: vec![
                serde_json::from_value(serde_json::json!({ "kind": "folder", "target": root }))
                    .unwrap(),
            ],
            ..bt_persist::PinsV1::default()
        });
        let _ = pins.settle();

        let mut grants = crate::grant_records::GrantStore::open(session.lane());
        grants.record_always(
            &bt_workbench::grant::AlwaysRecord {
                key: bt_workbench::grant::GrantKey {
                    program: bt_workbench::grant::ProgramName::recognised("claude-code")
                        .expect("a family"),
                    root: bt_workbench::grant::ConfigRoot::resolved("C:/Users/someone/.claude")
                        .expect("a root"),
                    resource: bt_workbench::grant::ResourceId::new(
                        bt_workbench::grant::ResourceKind::Mail,
                        "6f1c",
                    )
                    .expect("an id"),
                    class: bt_workbench::grant::OperationClass::Read,
                },
                generation: bt_workbench::grant::Generation::new(1),
            },
            1,
        );
        let _ = grants.document().settle();

        let offers = crate::update::OfferState::load(&storage, true);
        offers.skip("v9.9.9").unwrap();

        let started = bt_platform::spawn_at_priority(
            "update-trial-test-profile-lines",
            bt_platform::ThreadPriority::BelowNormal,
            // As the round after the hooks' first answer asks it (row 68c's N1): what is
            // pinned here is the trial's hold, not that wait.
            |ctx| crate::shell_integration::run_profile_lines_step(ctx, true).is_some(),
        )
        .ok()
        .and_then(|worker| worker.join().ok())
        .unwrap_or(false);

        let _ = crate::shell_integration::script_path();
        let _ = crate::shell_integration::zdotdir_path();

        let _ = crate::shell_integration::psreadline_module_for_birth();

        // And the recovered folder's question, which a start asks at its first frame
        // (T-RECOVERED-FOLDER): its record is written on its worker before it wakes.
        let (announced, announcement) = mpsc::channel();
        crate::recovered::install_wake(move || {
            let _ = announced.send(());
        });
        crate::recovered::begin(&storage);

        let deadline = std::time::Instant::now() + Duration::from_secs(3);
        let _ = announcement
            .recv_timeout(deadline.saturating_duration_since(std::time::Instant::now()));
        // The session's own writer finishes what it was handed, or nothing.
        session.close();
        started
    }

    /// Every path whose bytes differ between `before` and `after`, or that one
    /// of them lacks, each with the writer it belongs to.
    fn changes(
        before: &BTreeMap<PathBuf, Vec<u8>>,
        after: &BTreeMap<PathBuf, Vec<u8>>,
    ) -> Vec<String> {
        after
            .iter()
            .filter(|(path, bytes)| before.get(*path) != Some(*bytes))
            .map(|(path, _)| format!("{} ({})", path.display(), writer_of(path)))
            .chain(
                before
                    .keys()
                    .filter(|path| !after.contains_key(*path))
                    .map(|path| format!("{} removed ({})", path.display(), writer_of(path))),
            )
            .collect()
    }

    /// RED (T-STORE-PWSH-AND-SESSION-BACKUP round 2) — **when a trial's watch
    /// commits before the window thread handles its release event, a session
    /// flush still queues the launch backup ahead of its write.**
    ///
    /// This is the exact inter-thread gap: `Gate::decide(Committed)` has made
    /// `defer(Session)` false, but `SessionStore::release_trial` has not run.
    /// The session receipt proves the writer reached the later FIFO job, so the
    /// backup must already exist when that receipt returns.
    ///
    /// MUTATION: remove `queue_launch_backup()` from the head of
    /// `SessionStore::flush_judged`; the session lands and the backup is absent.
    #[test]
    fn a_flush_in_the_trial_release_gap_keeps_the_launch_backup_first() {
        const SELECTOR: &str =
            "update_trial::tests::a_flush_in_the_trial_release_gap_keeps_the_launch_backup_first";
        if let Some(root) = child_root(SELECTOR) {
            crate::test_support::on_the_window_thread_exiting();
            assert!(update_startup::become_trial(
                TXN,
                nonce(),
                Home::at(root.join("install").join(".folio-update"))
            ));
            let session_path = root.join("session.json");
            let launch = bt_persist::SessionV1 {
                windows: vec![bt_persist::SessionWindowV1 {
                    tabs: vec![crate::test_support::saved_tab(
                        "default",
                        "/试运行/launch",
                        Some("launch"),
                        false,
                    )],
                    ..bt_persist::SessionWindowV1::default()
                }],
                ..bt_persist::SessionV1::default()
            };
            let launch_bytes = bt_persist::serialize_session(&launch).unwrap();
            std::fs::write(&session_path, &launch_bytes).unwrap();

            let mut store =
                persist::SessionStore::launched_at(session_path.clone(), root.join("session.lock"));
            // Two real writes in order are the subject, awaited within the suite's patience.
            store.set_save_budget(crate::lane::PATIENCE);
            assert!(GATE.pending().contains(&Writer::Session));
            assert!(!root.join("session.prev.json").exists());

            assert!(GATE.decide(TrialSight::Committed));
            let current = bt_persist::SessionV1 {
                windows: vec![bt_persist::SessionWindowV1 {
                    tabs: vec![crate::test_support::saved_tab(
                        "default",
                        "/试运行/current",
                        Some("current"),
                        false,
                    )],
                    ..bt_persist::SessionWindowV1::default()
                }],
                ..bt_persist::SessionV1::default()
            };
            store.record(current.clone(), std::time::Instant::now());
            assert_eq!(store.flush_judged(), Ok(()));

            assert_eq!(
                std::fs::read(root.join("session.prev.json")).unwrap(),
                launch_bytes,
                "the launch bytes landed before the session receipt"
            );
            assert_eq!(bt_persist::read_session(&session_path).0, current);
            store.close();
            return;
        }

        let root = scratch("session-release-gap");
        run_in_a_process_of_its_own(SELECTOR, &root);
        let _ = std::fs::remove_dir_all(root);
    }

    /// RED (U-13) — **a trial start writes nothing durable before its
    /// transaction is committed**: after the stores are opened and changed,
    /// the update check's state changed, the `$PROFILE` carry, the scripts and
    /// the PSReadLine upgrade asked for, every file under the start's private
    /// root is byte for byte what the old build left, and nothing was added —
    /// the data folder is not moved, no refused copy is kept, no sentinel is
    /// armed, and the `$PROFILE` carry never runs.
    ///
    /// Run in a process of its own over a private `APPDATA`, local folder and
    /// home, through each writer's product entry. `diagnostics.log` would be
    /// exempt (F-7); nothing here opens it.
    ///
    /// MUTATION: skip the gate in one writer — drop the
    /// `update_trial::defer(Writer::Settings)` from `SettingsStore::write_now`
    /// — and the red names the file and its writer (`settings.json
    /// (Settings)`).
    #[test]
    fn a_trial_start_writes_nothing_durable_before_committed() {
        const SELECTOR: &str =
            "update_trial::tests::a_trial_start_writes_nothing_durable_before_committed";
        if let Some(root) = child_root(SELECTOR) {
            assert!(update_startup::become_trial(
                TXN,
                nonce(),
                Home::at(root.join("install").join(".folio-update"))
            ));
            assert!(
                !run_the_start_writers(&root),
                "the carry's $PROFILE member ran (ProfileMigration)"
            );
            let pending = GATE.pending();
            for writer in [
                Writer::Session,
                Writer::Settings,
                Writer::RefusedCopies,
                Writer::UpdateCheck,
                Writer::ProfileMigration,
                Writer::RecoveredAnnouncement,
            ] {
                assert!(pending.contains(&writer), "{writer:?} in {pending:?}");
            }
            return;
        }
        let root = scratch("trial-start");
        seed_what_the_old_build_left(&root);
        let before = every_file(&root);
        run_in_a_process_of_its_own(SELECTOR, &root);
        let changed: Vec<String> = changes(&before, &every_file(&root))
            .into_iter()
            .filter(|line| !line.contains(crate::diagnostics::LOG_FILENAME))
            .collect();
        assert!(
            changed.is_empty(),
            "the trial wrote before it was committed:\n{}",
            changed.join("\n")
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// RED (E1; the owner's ruling E5 of 2026-10-08) — **a start that
    /// continues with its writes held writes nothing durable, and nothing it
    /// held back is ever released**: every writer of the trial's gate is
    /// held — the same writers over the same folder as a trial's, through
    /// each one's product entry — and the process is no trial: no receipt
    /// falls due, no watch runs, and the gate stays shut.
    ///
    /// Run in a process of its own over a private `APPDATA`, local folder and
    /// home, as the trial's test is.
    ///
    /// MUTATION: in `is_held_back`, ask only `is_trial()` (the held start
    /// writes the new build's data over, as before E1).
    #[test]
    fn a_held_start_writes_nothing_durable() {
        const SELECTOR: &str = "update_trial::tests::a_held_start_writes_nothing_durable";
        if let Some(root) = child_root(SELECTOR) {
            assert!(update_startup::become_held(TXN));
            assert!(
                !run_the_start_writers(&root),
                "the carry's $PROFILE member ran (ProfileMigration)"
            );
            let pending = GATE.pending();
            for writer in [
                Writer::Session,
                Writer::Settings,
                Writer::RefusedCopies,
                Writer::UpdateCheck,
                Writer::ProfileMigration,
                Writer::RecoveredAnnouncement,
            ] {
                assert!(pending.contains(&writer), "{writer:?} in {pending:?}");
            }
            assert!(writes_are_deferred());
            assert_eq!(update_startup::trial(), None, "no trial");
            assert_eq!(receipt_due(), None, "no receipt");
            assert!(take_released().is_empty(), "nothing is released");
            return;
        }
        let root = scratch("held-start");
        seed_what_the_old_build_left(&root);
        let before = every_file(&root);
        run_in_a_process_of_its_own(SELECTOR, &root);
        let changed: Vec<String> = changes(&before, &every_file(&root))
            .into_iter()
            .filter(|line| !line.contains(crate::diagnostics::LOG_FILENAME))
            .collect();
        assert!(
            changed.is_empty(),
            "the held start wrote:\n{}",
            changed.join("\n")
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// PIN (U-13) — **a start that is no trial writes as it always has**: the
    /// same writers over the same folder move the data folder to its new name
    /// (where there was an old one), keep the refused `keybindings.json`, write
    /// the documents and the update check's state, run
    /// the carry's `$PROFILE` member, write the scripts and Folio's PSReadLine module,
    /// and remove the artefact another build left.
    ///
    /// MUTATION: make `Gate::defer` answer `true` whether or not the process
    /// is a trial.
    #[test]
    fn a_start_that_is_no_trial_writes_as_it_always_has() {
        const SELECTOR: &str =
            "update_trial::tests::a_start_that_is_no_trial_writes_as_it_always_has";
        if let Some(root) = child_root(SELECTOR) {
            assert!(run_the_start_writers(&root), "the $PROFILE member runs");
            return;
        }
        let root = scratch("ordinary-start");
        let psreadline = seed_what_the_old_build_left(&root);
        let before = every_file(&root);
        run_in_a_process_of_its_own(SELECTOR, &root);
        let after = every_file(&root);
        let data = match bt_platform::host_platform() {
            bt_platform::HostPlatform::Windows => {
                let moved = root.join("roaming").join(persist::STORAGE_NAME);
                assert!(moved.is_dir(), "the data folder moved to its new name");
                assert!(!seeded_data_folder(&root).exists());
                moved
            }
            _ => seeded_data_folder(&root),
        };
        let data = data.strip_prefix(&root).unwrap().to_path_buf();
        for name in [
            persist::SETTINGS_FILE_NAME,
            persist::KEYBINDINGS_FILE_NAME,
            persist::PROFILES_FILE_NAME,
            "pins.json",
            "session.json",
            "update-check.json",
            crate::recovered::ANNOUNCED_RECORD,
        ] {
            let path = data.join(name);
            assert!(
                after.contains_key(&path) && before.get(&path) != after.get(&path),
                "{name} is written"
            );
        }
        let changed = changes(&before, &after).join("\n");
        for (what, found) in [
            ("the refused keybindings.json is kept", ".rejected-"),
            ("the scripts are written", "shell-integration"),
        ] {
            assert!(changed.contains(found), "{what}:\n{changed}");
        }
        if psreadline {
            assert!(
                changed.contains("cb9390e97332") && changed.contains("PsReadLineModule"),
                "Folio's PSReadLine module is written:\n{changed}"
            );
            assert!(
                changed.contains("0123456789ab") && changed.contains("removed"),
                "the artefact another build left is removed:\n{changed}"
            );
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    /// RED (0.4.10 plan row 68a, the review's N4 and the re-review's R1) — **`Writer::ALL` names
    /// every writer**: the inventory's guard holds every member of `ALL` to a row's carry rule, so
    /// a writer missing from `ALL` would land without saying what it carries. Membership is read
    /// from `Writer::is_a_persons_change`, the product's match over every writer, which has no
    /// wildcard arm, so a new variant does not compile until it has an arm there: the writers
    /// its arms name are the writers `ALL` lists, each once. The order is held by the match below,
    /// which has no wildcard arm either: a writer's place is its index in `ALL`.
    #[test]
    fn writer_all_names_every_variant() {
        let place = |writer: Writer| match writer {
            Writer::DataFolderMove => 0,
            Writer::DataFolder => 1,
            Writer::RefusedCopies => 2,
            Writer::Session => 3,
            Writer::Settings => 4,
            Writer::Keybindings => 5,
            Writer::Profiles => 6,
            Writer::Pins => 7,
            Writer::Grants => 8,
            Writer::UpdateCheck => 9,
            Writer::ProfileMigration => 10,
            Writer::BashScript => 11,
            Writer::ZshScripts => 12,
            Writer::PowerShellScript => 13,
            Writer::PsReadLineModule => 14,
            Writer::ExplorerRepair => 15,
            Writer::ToastIdentity => 16,
            Writer::RecoveredAnnouncement => 17,
            Writer::RestartRegistration => 18,
            Writer::AgentHooksRepair => 19,
            Writer::OrphanSweep => 20,
            Writer::StartAtSignIn => 21,
        };
        for (index, writer) in Writer::ALL.into_iter().enumerate() {
            assert_eq!(
                place(writer),
                index,
                "{writer:?} is not at its place in Writer::ALL"
            );
        }
        let arms_body = crate::test_support::squeezed_body("Writer", "is_a_persons_change");
        assert!(
            !arms_body.contains("_=>"),
            "Writer::is_a_persons_change names every writer, with no wildcard arm: {arms_body}"
        );
        let mut armed: Vec<&str> = arms_body
            .split("Writer::")
            .skip(1)
            .map(|rest| {
                let end = rest
                    .find(|character: char| !character.is_alphanumeric() && character != '_')
                    .unwrap_or(rest.len());
                &rest[..end]
            })
            .collect();
        armed.sort_unstable();
        let mut listed: Vec<String> = Writer::ALL
            .into_iter()
            .map(|writer| format!("{writer:?}"))
            .collect();
        listed.sort_unstable();
        assert_eq!(
            armed, listed,
            "Writer::is_a_persons_change's arms and Writer::ALL name the same writers, once each"
        );
    }
}
