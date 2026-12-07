//! **The clipboard lane** — every read and write of the clipboard runs here, never on the window
//! thread (`docs/ARCHITECTURE.md` §5.1; `docs/DESIGN.md`, 2026-10-17 — *the clipboard is asked on
//! its own lane*; registry row 26, repaid).
//!
//! Windows' clipboard is one lock for the whole session: while another program holds it open,
//! `OpenClipboard` fails, and the door asks again with 5, 10, 20 and 40 ms between five attempts —
//! up to 75 ms that used to stall the window's frame. The doors in `bt_platform` keep that one
//! declared contention wait (the side-effects contract's C5 rule 3) and take a worker's capability,
//! so this module's worker is the one place they are called from; the window hears each answer
//! through its event loop.
//!
//! **Built on the completion seam** (`crate::lane`; the side-effects contract's C1–C7 and its
//! revision (c)4; S-7): the worker is started by a [`crate::lane::Executor`] (the thread door's in
//! the product, the suite's scripted one under test), every identity is minted by a
//! [`crate::lane::Ledger`], each request runs inside [`crate::lane::task`], and every request ends
//! through the ledger's hooks. It is the seam's first lane to end a request `Cancelled`.
//!
//! # The contract
//!
//! * **Identity.** Every admitted request gets a [`ClipboardId`] minted by the lane's ledger,
//!   unique for the life of the lane (one per process). The window that asked holds the request in
//!   its [`ClipboardAsks`], which is the target incarnation: a window that closes takes its
//!   requests with it, and their terminals go to the lane's sink.
//! * **What a request is.** A paste's read — the payload a terminal paste spells
//!   ([`Ask::Payload`]), or the text a one-line field or the quick edit takes ([`Ask::Text`]) —
//!   aimed where the gesture was ([`PasteInto`]: the pane, by tab, seat and incarnation; the field;
//!   the page); or a copy's write, carrying its bytes ([`Ask::Write`]) and what the window says once
//!   it has landed (`ClipboardWriteEffect`).
//! * **Ordering.** One thread, one FIFO queue (`lane::Queue`): requests run, and end, in the
//!   order they were minted, so a copy and the paste after it read what was copied. They are
//!   answered in that order too, across every window, copies and pastes together: the
//!   application reads the earliest request still owed ([`ClipboardLane::drain_mark`]) once,
//!   each window takes the answers its requests hold below it ([`ClipboardAsks::answered`]), and
//!   they are put back in the order the ledger minted them before any is answered
//!   (`lane::in_admission_order`; `FolioApp::answer_clipboard`). A request that ends while the
//!   windows are being read waits for the next drain, so no later answer is taken before it,
//!   however slow the drain is beside the worker. A copy a newer one replaces keeps its terminal
//!   in the asks for that drain ([`OwedCopy::ended`]), and a paste is marked ended only when its
//!   own answer comes up ([`Answered::Paste`]), so no answer is spent on another's turn.
//! * **Start.** The worker is started by the first request; a start the thread door refuses
//!   refuses that request alone, at the door ([`Declined::NotStarted`], said once by the ledger),
//!   and the next request starts it again.
//! * **Capacity.** A window owes at most [`PASTES_OWED`] pastes (its desk: a paste past it is
//!   refused on the window, said once). A paste reads the clipboard as it stood at its press, so
//!   a newer copy replaces an older one still owed ([`ClipboardLane::supersede`]: the clipboard
//!   ends holding the newer either way) only when no paste was asked after the older one, in any
//!   window ([`ClipboardLane::a_paste_was_asked_after`]); otherwise it queues behind that paste. A
//!   paste is never replaced by a later one: the later one queues behind it, and both read the
//!   clipboard in order. Copies queue only behind pastes, so they count against the ledger's
//!   bound beside them. The ledger owes at most [`BOUND`] identities at once — a full desk and a copy in the
//!   window the person is in, and the same in the window they have just left: a paste is owed no
//!   longer than [`PASTE_DEADLINE`], and the person is in one window at a time, so only a worker
//!   stuck inside the platform (a program that does not answer `WM_DESTROYCLIPBOARD`, a source
//!   that never renders its delayed format) lets a third window's request find the ledger full.
//!   That one is refused at the door, synchronously, with [`LANE_FULL`], and no identity is minted
//!   for it (revision (b)3); a request after the worker has ended is refused the same way with
//!   [`LANE_GONE`]. The gesture says the refusal once. A request withdrawn or replaced leaves the
//!   worker's line with its terminal (`lane::Queue::withdraw`), so the line is bounded as the
//!   ledger is.
//! * **Completion.** Every admitted request ends exactly once: `Done` with the clipboard's answer;
//!   `Failed` when the door refused — the five opens spent, no text on the clipboard, a write the
//!   system refused — or the work panicked, which its task catches (the worker goes on, and the
//!   ledger says the failure in `diagnostics.log` once); `Superseded { by }` when the window's
//!   newer copy replaced it before it was answered; `Cancelled` when the window withdrew
//!   it ([`ClipboardLane::withdraw`]): its pane closed or was restarted, its tab left the front,
//!   its field let the keyboard go, or it outlived [`PASTE_DEADLINE`] or the held-input cap; or
//!   `WorkerGone` for every request still owed when the worker's thread ends, which leaves the lane
//!   faulted — the seam's terminal, not a cancel: the window then releases a paste's held input,
//!   in order, and says the read-failed notice once.
//! * **Withdrawal** (`Cancelled`, its first adopter on the seam). The window withdraws a request by
//!   ending it `Cancelled` and letting it go, so its terminal goes to the lane's sink and never to a
//!   surface; a request withdrawn before the worker reached it leaves the line unrun
//!   (`lane::Queue::withdraw`), and one the worker has just taken is dropped before its work
//!   ([`Ledger::owes`](crate::lane::Ledger::owes)) — "the lane dropped the request before its work
//!   was done, at its requester's word". `Superseded` is the other word for the same act by the
//!   same asker with a newer request in hand: the older's terminal names it.
//! * **Abandonment.** An answer is raised only in the window whose [`ClipboardAsks`] holds its
//!   request. A closed window's requests go to the lane's sink (C6), which lets them go: a success
//!   has nobody left to tell, and a failure was said by the ledger.
//! * **Wake.** The worker publishes the terminal first and then wakes the loop
//!   (`AppEvent::ClipboardAnswered`); the ledger wakes it the same way when the worker ends, after
//!   every owed request has its terminal. The loop takes the answers without waiting and never
//!   blocks on the lane, on the wake's turn and only there: a window's own turn takes none, so no
//!   window answers ahead of the others; it keeps the paste's deadline. An answer whose wake was
//!   lost is taken by the next wake's drain.
//!
//! **Between a paste's press and its answer** the pane it was aimed at holds the person's input
//! ([`PasteHold`]: keys, input-method commits, mouse reports, another paste or a dropped path),
//! and releases it, in the order it was offered, right after the paste's bytes — or, for a paste
//! that ends with nothing to write, at once; each write is offered as the write it was. A paste
//! that waits for the multi-line card keeps the hold until the card is answered. The hold is
//! bounded by [`PASTE_DEADLINE`] and by `bt_pty::PTY_INPUT_RING_BYTES`: past either the paste is
//! withdrawn and the held input goes to the shell in its order. A program in mouse mode therefore
//! gets the clicks made while a paste is owed up to a second late, in order. A one-line field and
//! the quick edit hold nothing: a key typed into one between the press and the answer lands before
//! the pasted text.
//!
//! **One road on every platform** (T-CLIPBOARD-LANE judgement 4): the same requests, the same
//! terminals and the same hold everywhere; only the door differs. On Windows the worker opens the
//! clipboard itself; on macOS the door hands the pasteboard's calls to the main thread and waits
//! there, because the owner's ruling of 2026-10-11 (Q2) keeps `NSPasteboard` on the owner thread
//! until experiment E-2 says otherwise (`bt_platform`'s `macos_clipboard`).
//!
//! **The picture a paste reads stays on its own road** (`Runtime::save_clipboard_picture`, the
//! `clipboard-picture` worker): the bytes come off the clipboard here, and their encode to a file
//! is a different resource with its own generation, ceiling and answer.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::sync::Arc;
use std::time::{Duration, Instant};

use std::path::Path;

use bt_platform::admission::WorkerCtx;
use bt_platform::clipboard_promise::{PromiseRefused, RenderProgress, RenderedPromise};
use bt_platform::{ClipboardPayload, ClipboardRead, ClipboardSequence, PromisedEntry};

use crate::lane::{self, Executor, Ledger, Owed, Queue, Refused, Relation, Saying, Terminal};
use crate::{ClipboardWriteEffect, PasteTarget, PreviewSurface, TextFieldSeat};

/// **How many pastes one window may owe at once** — its desk: past it, a paste is refused on the
/// window, said once, before it reaches the lane. A paste is a deliberate press (`Ctrl+V`'s key
/// repeat is not one: the keystroke ladder answers only a first press), each owed at most
/// [`PASTE_DEADLINE`], so eight is more presses than a hand makes in that second and as many as a
/// macro or a remote session's burst is given room for before the clipboard has answered once.
pub(crate) const PASTES_OWED: usize = 8;

/// **How many identities the lane's ledger owes at once** — see the module's *Capacity*: a full
/// desk of pastes ([`PASTES_OWED`]) and one copy, in each of two windows.
pub(crate) const BOUND: usize = 2 * (PASTES_OWED + 1);

/// **How long a paste may be owed** — from its admission to its terminal answer, the side-effects
/// contract's revision (c)4: the worker's backlog, the 75 ms of contention the door waits through
/// and the source program's delayed rendering inside `GetClipboardData`, which has no bound of its
/// own. A clock read on the window's turn and never a wait: past it the paste is withdrawn and the
/// keys held behind it are released.
pub(crate) const PASTE_DEADLINE: Duration = Duration::from_secs(1);

/// The refusal a request meets when the ledger already owes [`BOUND`] requests.
pub(crate) const LANE_FULL: &str = "the clipboard lane is full";

/// The refusal a request meets when the lane's thread is gone.
pub(crate) const LANE_GONE: &str = "the clipboard lane has stopped";

/// The lane's name in the lines its ledger says.
const LANE: &str = "the clipboard lane";

/// **One clipboard request's name**, minted by the lane's ledger and unique for the life of the
/// lane.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash, Ord, PartialOrd)]
pub(crate) struct ClipboardId(u64);

impl From<u64> for ClipboardId {
    fn from(minted: u64) -> Self {
        Self(minted)
    }
}

impl ClipboardId {
    /// The number the ledger minted, for the suite's tally.
    #[cfg(test)]
    pub(crate) fn number(self) -> u64 {
        self.0
    }
}

/// **What one request asks of the clipboard.**
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Ask {
    /// The text on it, for a one-line field or the quick edit (`bt_platform::clipboard_text`).
    Text,
    /// Whatever it holds, as a terminal paste reads it (`bt_platform::clipboard_payload`).
    Payload,
    /// Put this text on it (`bt_platform::set_clipboard_text`).
    Write(String),
}

/// **What the clipboard answered**, for the ask it answers.
///
/// Its `Debug` says how long a text is and never what it says (Codex review of T-05-11b, P1):
/// the text may be a password on its way into the mail form. The text is a [`ClipText`], which
/// overwrites itself wherever the reply ends: in the field it was read for, or in the lane's sink
/// when the window that asked has closed (Codex second pass of T-05-11b, P1).
#[derive(Clone, Eq, PartialEq)]
pub(crate) enum Reply {
    Text(ClipText),
    /// What a terminal paste reads, and the clipboard's own count of its changes at the read
    /// (plan row 81): the number the refusal line says, so the read line and the refusal line
    /// can be matched in `diagnostics.log`.
    Payload {
        sequence: Option<ClipboardSequence>,
        payload: ClipboardPayload,
    },
    Written,
}

/// **A text the clipboard answered, overwritten where it lives when it goes**
/// ([`crate::text_field::wipe_string`]): the owner of a paste's text from the worker's read to
/// wherever the reply is dropped, so a password pasted into the mail form leaves no ordinary copy
/// behind whether it lands, is refused, or is abandoned with its window. Every text reply is one,
/// since the lane does not know what a field holds.
#[derive(Eq, PartialEq)]
pub(crate) struct ClipText(String);

impl ClipText {
    /// The text the clipboard answered.
    pub(crate) fn of_clipboard(text: String) -> Self {
        Self(text)
    }

    /// The text.
    pub(crate) fn clip_str(&self) -> &str {
        &self.0
    }
}

impl Clone for ClipText {
    /// A copy of its own, overwritten as it goes too.
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl Drop for ClipText {
    fn drop(&mut self) {
        crate::text_field::wipe_string(&mut self.0);
    }
}

impl std::fmt::Debug for Reply {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Text(text) => write!(f, "Text(<{} bytes>)", text.clip_str().len()),
            Self::Payload { sequence, payload } => f
                .debug_struct("Payload")
                .field("sequence", sequence)
                .field("payload", payload)
                .finish(),
            Self::Written => f.write_str("Written"),
        }
    }
}

/// How one request ended: the clipboard's answer when it was done; the door's refusal, in its own
/// words, or a panic in the work, when it failed.
pub(crate) type ClipboardTerminal = Terminal<ClipboardId, Reply, String>;

/// **The door the worker serves a request through** — the platform's clipboard
/// ([`PlatformClipboard`]) in the product, a scripted one under test. Handed to the lane with each
/// request by the asking window's `WindowHost::clipboard`, so a headless window's requests reach
/// its own clipboard and never the machine's.
pub(crate) trait ClipboardDoor: Send + Sync {
    fn serve(&self, worker: &WorkerCtx, ask: &Ask) -> Result<Reply, String>;
    /// **Render a promise the clipboard offered into `into`** (plan row 81) — on the promise's
    /// render thread (`worker`), never this lane's, and called only from
    /// `clipboard_picture::stage_promise`: the door asks the source for the files `offer` lists,
    /// the clipboard's own descriptor read again and compared, each step advancing `progress`. A
    /// door whose clipboard answers no promise renders none.
    fn render_promised_files(
        &self,
        worker: &WorkerCtx,
        offer: &[PromisedEntry],
        into: &Path,
        progress: &RenderProgress,
    ) -> Result<RenderedPromise, PromiseRefused> {
        let _ = (worker, offer, into, progress);
        Err(PromiseRefused::NotRendered(None))
    }

    /// **How long a render may go without a step before it is given up** (review N14):
    /// [`crate::clipboard_picture::STALL_BOUND`]; a test's door says a shorter one.
    fn stall_bound(&self) -> Duration {
        crate::clipboard_picture::STALL_BOUND
    }
}

/// **The machine's clipboard**: `bt_platform`'s three worker-only doors, one per ask.
pub(crate) struct PlatformClipboard;

impl ClipboardDoor for PlatformClipboard {
    /// The worker-only door bodies (`window_waits.tsv`'s worker-door effect row): the capability is
    /// made only by the thread door, and the contention wait is inside the entrances named here.
    fn serve(&self, worker: &WorkerCtx, ask: &Ask) -> Result<Reply, String> {
        match ask {
            Ask::Text => bt_platform::clipboard_text(worker)
                .map(|text| Reply::Text(ClipText::of_clipboard(text))),
            Ask::Payload => {
                let read = bt_platform::clipboard_payload(worker);
                crate::diagnostics::note(&clipboard_read_line(&read));
                let sequence = read.sequence;
                read.answer
                    .map(|payload| Reply::Payload { sequence, payload })
            }
            Ask::Write(text) => {
                bt_platform::set_clipboard_text(worker, text).map(|()| Reply::Written)
            }
        }
    }

    fn render_promised_files(
        &self,
        worker: &WorkerCtx,
        offer: &[PromisedEntry],
        into: &Path,
        progress: &RenderProgress,
    ) -> Result<RenderedPromise, PromiseRefused> {
        bt_platform::render_clipboard_promise(worker, offer, into, progress)
    }
}

/// **The read line** (plan row 81): what one terminal paste's read of the clipboard answered,
/// written on the worker after the read, whatever it answered —
/// `clipboard read: sequence=<N|none> answered=<files(k)|text|picture(enc)|promise(k)|
/// promise(unsupported)|nothing|failed>[; offered: <names>]`. The format names are listed only
/// when the answer was nothing or a promise; names, never content: no text, no file name, no
/// reason a failure gave (the lane's ledger says that).
pub(crate) fn clipboard_read_line(read: &ClipboardRead) -> String {
    let sequence = read
        .sequence
        .map_or_else(|| "none".to_owned(), |sequence| sequence.0.to_string());
    let answered = match &read.answer {
        Ok(ClipboardPayload::Files(files)) => format!("files({})", files.len()),
        Ok(ClipboardPayload::Text(_)) => "text".to_owned(),
        Ok(ClipboardPayload::Picture(pictures)) => match pictures.first() {
            Some(picture) => format!("picture({})", picture_word(picture.encoding)),
            None => "picture".to_owned(),
        },
        Ok(ClipboardPayload::Promise(promise)) => format!("promise({})", promise.entries.len()),
        Ok(ClipboardPayload::Refused(bt_platform::UnsupportedKind::Promise { .. })) => {
            "promise(unsupported)".to_owned()
        }
        Ok(ClipboardPayload::Nothing) => "nothing".to_owned(),
        Err(_) => "failed".to_owned(),
    };
    if read.offered.is_empty() {
        format!("clipboard read: sequence={sequence} answered={answered}")
    } else {
        format!(
            "clipboard read: sequence={sequence} answered={answered}; offered: {}",
            read.offered.join(", ")
        )
    }
}

/// A picture encoding's word in the read line.
fn picture_word(encoding: bt_platform::PictureEncoding) -> &'static str {
    match encoding {
        bt_platform::PictureEncoding::Png => "png",
        bt_platform::PictureEncoding::Tiff => "tiff",
        bt_platform::PictureEncoding::Bitmap => "bitmap",
        bt_platform::PictureEncoding::DibV5 => "dibv5",
        bt_platform::PictureEncoding::Dib => "dib",
    }
}

/// The lane's sink for the abandoned and the withdrawn, shared by every request it admits.
type Sink = Arc<dyn Fn(ClipboardId, ClipboardTerminal) + Send + Sync>;

/// **What a request is owed when its window has gone, or has withdrawn it** (C6): the lane's sink,
/// which outlives every window.
pub(crate) struct Abandoned(Sink);

impl Owed<ClipboardId> for Abandoned {
    type Answer = Reply;
    type Error = String;

    fn sink(self, id: ClipboardId, terminal: ClipboardTerminal) {
        (self.0)(id, terminal);
    }
}

/// One admitted request, held by the window that asked: its terminal is taken once, and a window
/// that drops it leaves the terminal to the sink.
pub(crate) type ClipboardRequest = lane::Request<ClipboardId, Abandoned>;

/// What the window thread puts on the queue: what the request asks, and the door it is served
/// through. Its name is the queue's (`lane::Queue`).
struct Job {
    ask: Ask,
    door: Arc<dyn ClipboardDoor>,
}

/// **Why a request was refused at the door**, as a value.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Declined {
    /// The lane's ledger already owed [`BOUND`] requests (said [`LANE_FULL`]).
    LaneFull,
    /// The lane's worker had ended (said [`LANE_GONE`]).
    LaneGone,
    /// The thread door would not start the lane's worker for this request, in its words; the lane
    /// is not in fault, and the next request starts it again (revision (b)5, rule 1).
    NotStarted(String),
}

impl Declined {
    /// The refusal's own words.
    pub(crate) fn reason(&self) -> &str {
        match self {
            Self::LaneFull => LANE_FULL,
            Self::LaneGone => LANE_GONE,
            Self::NotStarted(words) => words,
        }
    }
}

/// **The lane's owner, held by the application** — the one first-in-first-out queue on the seam
/// (`lane::Queue`, whose ledger mints and ends every request), the executor its worker is started
/// by, the wake, and the sink a closed window's requests are owed.
pub(crate) struct ClipboardLane {
    queue: Arc<Queue<ClipboardId, Abandoned, Job>>,
    executor: Executor,
    wake: Arc<dyn Fn() + Send + Sync>,
    sink: Sink,
    /// The last paste this lane admitted, from any window — what decides whether a newer copy may
    /// replace an older one ([`Self::a_paste_was_asked_after`]).
    last_paste: std::sync::Mutex<Option<ClipboardId>>,
}

impl ClipboardLane {
    /// **The lane** — one thread, `bt-clipboard`, in the workers' band (somebody is waiting for
    /// this with a hand on the keyboard), started through the thread door by the first request;
    /// its ledger's lines said in `diagnostics.log`, and what reaches its sink let go.
    pub(crate) fn spawn(wake: impl Fn() + Send + Sync + 'static) -> Self {
        Self::start(
            &Executor::thread_door(bt_platform::ThreadPriority::Normal),
            wake,
            crate::diagnostics::note,
            |_, _| {},
        )
    }

    /// The lane whose worker `executor` starts — the production one above, or the suite's
    /// scripted one — at its first request. `say` is where the ledger's lines go, and `sink` what
    /// a closed window's or a withdrawn request ends in.
    pub(crate) fn start(
        executor: &Executor,
        wake: impl Fn() + Send + Sync + 'static,
        say: impl Fn(&str) + Send + Sync + 'static,
        sink: impl Fn(ClipboardId, ClipboardTerminal) + Send + Sync + 'static,
    ) -> Self {
        let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(wake);
        let ledger_wake = Arc::clone(&wake);
        let ledger = Ledger::new(LANE, Some(BOUND), Saying::PerRequest, say, move || {
            ledger_wake()
        });
        Self {
            queue: Arc::new(Queue::new(ledger)),
            executor: executor.clone(),
            wake,
            sink: Arc::new(sink),
            last_paste: std::sync::Mutex::new(None),
        }
    }

    /// **Put one request on the lane and return at once** with it — starting the worker if no
    /// request has yet — or refuse it at the door: [`Declined::LaneFull`] past [`BOUND`],
    /// [`Declined::LaneGone`] once the worker has ended, [`Declined::NotStarted`] when the thread
    /// door would not start it. A refused request mints no identity. `door` is what the worker
    /// serves it through.
    pub(crate) fn submit(
        &self,
        door: Arc<dyn ClipboardDoor>,
        ask: Ask,
    ) -> Result<ClipboardRequest, Declined> {
        let queue = Arc::clone(&self.queue);
        let wake = Arc::clone(&self.wake);
        let paste = !matches!(ask, Ask::Write(_));
        let admitted = self
            .queue
            .ask(
                Job { ask, door },
                Abandoned(Arc::clone(&self.sink)),
                // Nothing is coalesced by the lane: a window's newer request replaces its older
                // one by its own act (`Self::supersede`).
                |_waiting, _asked| Relation::Other,
                |ran| {
                    self.executor.start_worker("bt-clipboard", ran, move |ctx| {
                        run_clipboard_lane(ctx, &queue, &*wake);
                    })
                },
            )
            .map_err(|(refused, _)| match refused {
                Refused::Full { .. } => Declined::LaneFull,
                Refused::Faulted(_) => Declined::LaneGone,
                Refused::NotStarted(words) => Declined::NotStarted(words),
                Refused::TwinEnded => unreachable!("the clipboard lane joins nothing"),
            })?;
        if paste {
            *self
                .last_paste
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(admitted.id());
        }
        Ok(admitted)
    }

    /// **Whether a paste was admitted after `copy`**, in any window. A paste reads the clipboard
    /// as it stood at its press, so a copy still waiting with a paste behind it may not be replaced
    /// by a newer copy: the newer one queues behind the paste instead.
    pub(crate) fn a_paste_was_asked_after(&self, copy: ClipboardId) -> bool {
        self.last_paste
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .is_some_and(|paste| paste > copy)
    }

    /// **The drain's mark** ([`lane::Mark`]): the earliest request still owed a terminal — every
    /// request below it has ended, because the one worker ends them in the order they were minted
    /// (and its end ends the rest). The application reads it once for a whole drain, before any
    /// window takes its answers ([`ClipboardAsks::answered`]).
    pub(crate) fn drain_mark(&self) -> lane::Mark<ClipboardId> {
        self.queue.ledger().drain_mark()
    }

    /// **The asker withdraws `request`** (`Cancelled`): it is ended `Cancelled` — unless its
    /// terminal came first, which then stands — and let go, so whichever terminal it has goes to the
    /// lane's sink and never to a surface. A request the worker has not reached yet is dropped by the
    /// worker unrun. Answers whether it was this call that ended it.
    pub(crate) fn withdraw(&self, request: ClipboardRequest) -> bool {
        let cancelled = self.queue.withdraw(request.id(), Terminal::Cancelled);
        drop(request);
        cancelled
    }

    /// **The asker's newer request `by` replaces `older`** (`Superseded { by }`): `older` is ended
    /// so — unless its terminal came first — and its terminal taken, here, by the asker that holds
    /// it; it reaches no surface. A request the worker has not reached yet is dropped unrun.
    pub(crate) fn supersede(&self, older: ClipboardRequest, by: ClipboardId) -> ClipboardTerminal {
        self.queue.supersede_and_take(older, by)
    }
}

#[cfg(test)]
impl ClipboardLane {
    /// How many requests wait in the worker's line (`lane::Queue::in_line`).
    pub(crate) fn in_line(&self) -> usize {
        self.queue.in_line()
    }
}

impl Drop for ClipboardLane {
    /// The lane let go: its worker runs what is in line, and returns.
    fn drop(&mut self) {
        self.queue.close();
    }
}

/// **The lane's body**: one request at a time, its door inside its task, its terminal published,
/// then the wake — `lane::Queue::serve`'s shape, with one question more: a request already ended
/// — withdrawn or replaced by its asker — is dropped here before its work, which is what its
/// `Cancelled` or `Superseded` says.
fn run_clipboard_lane(
    worker: &WorkerCtx,
    queue: &Queue<ClipboardId, Abandoned, Job>,
    wake: &dyn Fn(),
) {
    while let Some((id, Job { ask, door })) = queue.next(worker) {
        if !queue.ledger().owes(id) {
            continue;
        }
        let terminal = match lane::task(worker, |ctx| door.serve(ctx, &ask)) {
            Ok(reply) => Terminal::Done(reply),
            Err(failure) => Terminal::Failed(failure),
        };
        queue.ledger().publish(id, terminal);
        wake();
    }
}

/// **Where a paste was aimed when its gesture was made.**
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum PasteInto {
    /// A terminal pane, by tab, seat and incarnation: its pty holds the person's input meanwhile.
    Terminal(PasteTarget),
    /// The one-line field that held the keyboard — for a question's field, with the question's
    /// operation, so the paste lands in that question's line or nowhere.
    Field(TextFieldSeat, Option<bt_workbench::tool_face::OperationId>),
    /// The quick edit's page that held the keyboard.
    Preview(PreviewSurface),
}

/// **A paste a window is owed**: its identity, its request until its terminal is taken, where it
/// goes, and when it was asked (the deadline's clock). `ended` is set when the drain answers it in
/// its turn (`Runtime::answer_clipboard_request`), or when the window withdraws it. A terminal
/// paste's answer is spent only when it reaches the front of its pane's [`PasteHold`], so an
/// answer can be in hand and wait behind an earlier paste of the same pane.
pub(crate) struct OwedPaste {
    pub(crate) id: ClipboardId,
    pub(crate) request: Option<ClipboardRequest>,
    pub(crate) ended: Option<ClipboardTerminal>,
    pub(crate) into: PasteInto,
    pub(crate) asked_at: Instant,
}

impl OwedPaste {
    /// The instant this paste is withdrawn if it is still owed ([`PASTE_DEADLINE`]).
    pub(crate) fn deadline(&self) -> Instant {
        self.asked_at + PASTE_DEADLINE
    }
}

/// **A copy a window is owed**: its identity, its request until a newer copy replaces it, the
/// terminal that replacement found ([`ClipboardLane::supersede`]: `Superseded`, or its own when it
/// had ended first) — answered by the drain in its turn like every other, never on the press —
/// and what the window says once it has landed.
pub(crate) struct OwedCopy {
    pub(crate) id: ClipboardId,
    pub(crate) request: Option<ClipboardRequest>,
    pub(crate) ended: Option<ClipboardTerminal>,
    pub(crate) effect: ClipboardWriteEffect,
}

impl OwedCopy {
    /// A copy just admitted: owed, with `effect` to apply once it has landed.
    pub(crate) fn asked(request: ClipboardRequest, effect: ClipboardWriteEffect) -> Self {
        Self {
            id: request.id(),
            request: Some(request),
            ended: None,
            effect,
        }
    }
}

/// **What one window owes the clipboard's answers** — its pastes and its copies, each in the
/// order they were asked (at most [`PASTES_OWED`] pastes; a copy replaces the copy before it
/// unless a paste was asked between them — the module's *Capacity*). Held by the window, so that
/// closing it is what abandons them.
#[derive(Default)]
pub(crate) struct ClipboardAsks {
    pub(crate) pastes: Vec<OwedPaste>,
    pub(crate) copies: Vec<OwedCopy>,
}

impl ClipboardAsks {
    /// The instant the window's turn must come round by to withdraw a paste, if one is owed.
    pub(crate) fn deadline(&self) -> Option<Instant> {
        self.pastes
            .iter()
            .filter(|owed| owed.ended.is_none())
            .map(OwedPaste::deadline)
            .min()
    }

    /// Whether the window owes nothing: no paste, and no copy.
    #[cfg(test)]
    pub(crate) fn is_empty(&self) -> bool {
        self.pastes.is_empty() && self.copies.is_empty()
    }

    /// **Take every answer below `mark`** — the lane's [`ClipboardLane::drain_mark`], read once
    /// for every window of one drain — in the order the lane minted the requests, copies and
    /// pastes together, without waiting for one; each request's terminal taken once. A copy's
    /// leaves the asks with what the window says once it has landed; a paste's goes with its
    /// answer, and the paste stays owed until that answer is handled in its turn, so an earlier
    /// paste's answer does not spend it from its pane's hold ahead of a request between them. A
    /// request at or past `mark` is left for the next drain even when it has ended since, so that
    /// no window takes an answer before an earlier one another window has not been asked for yet.
    pub(crate) fn answered(
        &mut self,
        mark: &lane::Mark<ClipboardId>,
    ) -> Vec<(ClipboardId, Answered)> {
        let mut taken = Vec::new();
        let mut at = 0;
        while at < self.copies.len() {
            let copy = &mut self.copies[at];
            let id = copy.id;
            let ended = if !mark.below(id) {
                None
            } else if copy.ended.is_some() {
                copy.ended.take()
            } else {
                copy.request.as_mut().and_then(|request| request.take(mark))
            };
            let Some(ended) = ended else {
                at += 1;
                continue;
            };
            let OwedCopy { effect, .. } = self.copies.remove(at);
            taken.push((id, Answered::Copy { effect, ended }));
        }
        for paste in &mut self.pastes {
            if paste.ended.is_none()
                && let Some(ended) = paste
                    .request
                    .as_mut()
                    .and_then(|request| request.take(mark))
            {
                paste.request = None;
                taken.push((paste.id, Answered::Paste { ended }));
            }
        }
        taken.sort_by_key(|(id, _)| *id);
        taken
    }
}

/// **One answer a window took from the lane** ([`ClipboardAsks::answered`]), for the application
/// to answer in admission order across the windows (`lane::in_admission_order`).
pub(crate) enum Answered {
    /// A copy's terminal, and what the window says once the copy has landed.
    Copy {
        effect: ClipboardWriteEffect,
        ended: ClipboardTerminal,
    },
    /// A paste's terminal, put in its [`OwedPaste::ended`] when it is answered and spent where
    /// the paste was aimed — a terminal's from the front of its pane's hold.
    Paste { ended: ClipboardTerminal },
}

/// One thing a pane holds, in the order the person offered it.
#[derive(Debug)]
pub(crate) enum Held {
    /// A paste the window asked for this pane: what it writes goes here, when it has answered.
    Paste(ClipboardId),
    /// One write of the person's, kept as the write it was.
    Typed(Vec<u8>),
}

/// **The person's input to one pane, held behind the pastes it is owed** (the side-effects
/// contract's revision (b)9: keys typed after a paste are held behind it in the pane's input order,
/// the way a pane in birth holds them). One queue per pane: each paste asked for it takes its
/// place ([`Held::Paste`]), and every write offered after it waits behind it as the write it was
/// ([`Held::Typed`]), so `Ctrl+V`, `k`, `Ctrl+V` reaches the shell as the first paste, `k`, the
/// second. Held on the pane's `ShellSession`, so a pane that closes takes what it held with it.
#[derive(Debug, Default)]
pub(crate) struct PasteHold {
    items: RefCell<VecDeque<Held>>,
    /// Whether a write was offered that took what is typed here past what the pane's input ring
    /// holds ([`Self::over_the_cap`]).
    crossed: Cell<bool>,
}

impl PasteHold {
    /// A paste asked for this pane takes its place behind everything held.
    pub(crate) fn queue_paste(&self, id: ClipboardId) {
        self.items.borrow_mut().push_back(Held::Paste(id));
    }

    /// Keep one write, behind whatever is held. Taken whole, as the write it was: the cap is the
    /// window's to enforce ([`Self::over_the_cap`]), on the turn the write was offered, by
    /// withdrawing the pastes held here and releasing everything, this write included, in its
    /// order — each write offered as it was typed.
    pub(crate) fn hold(&self, bytes: &[u8]) {
        let typed: usize = self
            .items
            .borrow()
            .iter()
            .map(|held| match held {
                Held::Typed(bytes) => bytes.len(),
                Held::Paste(_) => 0,
            })
            .sum();
        if typed > 0 && typed + bytes.len() > bt_pty::PTY_INPUT_RING_BYTES.get() {
            self.crossed.set(true);
        }
        self.items
            .borrow_mut()
            .push_back(Held::Typed(bytes.to_vec()));
    }

    /// Whether a write offered here would have taken what is held past the pane's input ring's
    /// capacity (`bt_pty::PTY_INPUT_RING_BYTES`, what a pane in birth holds) — the side-effects
    /// contract's (c)4: such a write withdraws the pastes held here.
    pub(crate) fn over_the_cap(&self) -> bool {
        self.crossed.get()
    }

    /// The first thing held, taken off.
    pub(crate) fn pop_front(&self) -> Option<Held> {
        self.items.borrow_mut().pop_front()
    }

    /// Put `held` back at the front.
    pub(crate) fn push_front(&self, held: Held) {
        self.items.borrow_mut().push_front(held);
    }

    /// The pastes whose places this holds.
    pub(crate) fn pastes(&self) -> Vec<ClipboardId> {
        self.items
            .borrow()
            .iter()
            .filter_map(|held| match held {
                Held::Paste(id) => Some(*id),
                Held::Typed(_) => None,
            })
            .collect()
    }
}

/// **The lane contract's adapter** (`crate::lane`, `lane_contract_tests`): the real lane — its
/// ledger, its queue, its worker body and its sink, and each window's [`ClipboardAsks`]-shaped
/// holding of its requests — with the suite's scripted [`crate::lane::Executor`] starting the
/// worker, so the suite's [`crate::lane::Gate`] holds each request, ends the worker or fails a
/// read, and its [`crate::lane::WakeProbe`] stands for the loop's wake. Only the door is a
/// stand-in; nothing of the lane is copied.
#[cfg(test)]
pub(crate) mod contract_adapter {
    use std::collections::{BTreeMap, HashMap};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex, PoisonError};

    use bt_platform::admission::WorkerCtx;

    use super::{
        Answered, Ask, ClipboardAsks, ClipboardDoor, ClipboardId, ClipboardLane, ClipboardTerminal,
        OwedCopy, Reply,
    };
    use crate::ClipboardWriteEffect;
    use crate::lane::{
        self, Admission, CLIPBOARD, Contract, Delivered, Executor, Gate, LaneUnderTest, Outcome,
        Terminal, WakeProbe,
    };

    /// The text a question is written as, so the door can say which one it runs.
    const PREFIX: &str = "剪贴板 question ";

    fn question_of(ask: &Ask) -> Option<u64> {
        match ask {
            Ask::Write(text) => text.strip_prefix(PREFIX)?.parse().ok(),
            Ask::Text | Ask::Payload => None,
        }
    }

    /// The door the suite's gate is told about: every question is a write, and the gate learns
    /// which one runs; a planted panic is the gate's.
    struct GateDoor(Arc<Gate>);

    impl ClipboardDoor for GateDoor {
        fn serve(&self, _worker: &WorkerCtx, ask: &Ask) -> Result<Reply, String> {
            // The suite's file, held while the door runs.
            let held = question_of(ask).map(|question| self.0.execute(question));
            drop(held);
            Ok(Reply::Written)
        }
    }

    pub(crate) fn outcome(terminal: &ClipboardTerminal) -> Outcome {
        match terminal {
            Terminal::Done(_) => Outcome::Answered,
            Terminal::Failed(failure) => Outcome::Failed(failure.to_string()),
            Terminal::Cancelled => Outcome::Cancelled,
            Terminal::Superseded { by } => Outcome::Superseded { by: by.number() },
            Terminal::Joined {
                with,
                outcome: carried,
            } => Outcome::Joined {
                with: with.number(),
                carried: Box::new(outcome(carried)),
            },
            Terminal::WorkerGone => Outcome::WorkerGone,
        }
    }

    struct ClipboardAdapter {
        lane: ClipboardLane,
        door: Arc<dyn ClipboardDoor>,
        gate: Arc<Gate>,
        probe: Arc<WakeProbe>,
        /// One window's [`ClipboardAsks`] per open target — every question is a copy, held as
        /// `Runtime::submit_clipboard_write` holds one; a closed window's are dropped, as
        /// `WindowRuntime`'s are.
        windows: BTreeMap<u32, ClipboardAsks>,
        /// The suite's own record of which question each id carried, for its tally.
        questions: HashMap<ClipboardId, u64>,
        /// What the lane's sink has been handed and the suite not yet read.
        sunk: Arc<Mutex<Vec<(ClipboardId, ClipboardTerminal)>>>,
        /// The lines the ledger said, counted through its `say`.
        said: Arc<AtomicUsize>,
    }

    /// A fresh lane, its `bt-clipboard` worker started by the suite's executor.
    pub(crate) fn make() -> Box<dyn LaneUnderTest> {
        let gate = Arc::new(Gate::default());
        let probe = Arc::new(WakeProbe::default());
        let sunk = Arc::new(Mutex::new(Vec::new()));
        let said = Arc::new(AtomicUsize::new(0));
        let wake = Arc::clone(&probe);
        let (kept, counted) = (Arc::clone(&sunk), Arc::clone(&said));
        let lane = ClipboardLane::start(
            &Executor::scripted(Arc::clone(&gate)),
            move || wake.woke(),
            move |_line: &str| {
                counted.fetch_add(1, Ordering::SeqCst);
            },
            move |id, terminal| {
                kept.lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .push((id, terminal));
            },
        );
        Box::new(ClipboardAdapter {
            lane,
            door: Arc::new(GateDoor(Arc::clone(&gate))),
            gate,
            probe,
            windows: BTreeMap::new(),
            questions: HashMap::new(),
            sunk,
            said,
        })
    }

    impl LaneUnderTest for ClipboardAdapter {
        fn contract(&self) -> &'static Contract {
            &CLIPBOARD
        }

        fn gate(&self) -> &Gate {
            &self.gate
        }

        fn probe(&self) -> &WakeProbe {
            &self.probe
        }

        /// `WindowHost::clipboard`: the lane's own admission, the request held in the asking
        /// window's asks, or the refusal at the door as the gesture's terminal.
        fn submit(&mut self, target: u32, question: u64) -> Admission {
            match self.lane.submit(
                Arc::clone(&self.door),
                Ask::Write(format!("{PREFIX}{question}")),
            ) {
                Ok(request) => {
                    let id = request.id();
                    self.questions.insert(id, question);
                    self.windows
                        .entry(target)
                        .or_default()
                        .copies
                        .push(OwedCopy::asked(request, ClipboardWriteEffect::None));
                    Admission {
                        ticket: Some(id.number()),
                        question,
                        refused: None,
                    }
                }
                Err(declined) => Admission {
                    ticket: None,
                    question,
                    refused: Some(declined.reason().to_owned()),
                },
            }
        }

        fn close_target(&mut self, target: u32) {
            self.windows.remove(&target);
        }

        /// `Runtime::withdraw_paste`: the window takes the request out of its asks and withdraws
        /// it.
        fn withdraw(&mut self, target: u32, ticket: u64) {
            let copies = &mut self
                .windows
                .get_mut(&target)
                .expect("the suite withdraws a request it holds")
                .copies;
            let at = copies
                .iter()
                .position(|copy| copy.id == ClipboardId(ticket))
                .expect("the suite withdraws a request it holds");
            let request = copies.remove(at).request;
            self.lane
                .withdraw(request.expect("the suite withdraws a copy still owed"));
        }

        /// `FolioApp::answer_clipboard`: the lane's earliest request still owed, read once; every
        /// open window takes its answers below it ([`ClipboardAsks::answered`]); and they are
        /// answered in admission order across the windows (`lane::in_admission_order`).
        fn drain(&mut self) -> Vec<Delivered> {
            let owed = self.lane.drain_mark();
            let held: Vec<(u32, Vec<(ClipboardId, Answered)>)> = self
                .windows
                .iter_mut()
                .map(|(window, asks)| (*window, asks.answered(&owed)))
                .collect();
            lane::in_admission_order(held)
                .into_iter()
                .map(|(window, id, answered)| {
                    let Answered::Copy { ended, .. } = answered else {
                        unreachable!("the suite asks the clipboard lane only for writes")
                    };
                    Delivered {
                        target: Some(window),
                        ticket: Some(id.number()),
                        question: self.questions.get(&id).copied(),
                        outcome: outcome(&ended),
                    }
                })
                .collect()
        }

        fn offer_stale(&mut self, _ticket: u64) {
            unreachable!("the clipboard lane's target is the asking window, not the application");
        }

        fn in_line(&self) -> Option<usize> {
            Some(self.lane.in_line())
        }

        fn sunk(&mut self) -> Vec<Delivered> {
            let sunk =
                std::mem::take(&mut *self.sunk.lock().unwrap_or_else(PoisonError::into_inner));
            sunk.into_iter()
                .map(|(id, terminal)| Delivered {
                    target: None,
                    ticket: Some(id.number()),
                    question: self.questions.get(&id).copied(),
                    outcome: outcome(&terminal),
                })
                .collect()
        }

        fn said(&self) -> Option<usize> {
            Some(self.said.load(Ordering::SeqCst))
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex, PoisonError};

    use bt_platform::admission::WorkerCtx;

    use super::*;
    use crate::lane::{Gate, wait_for_a_wake, wait_until, wake_channel};

    /// A door that refuses every read in the words the platform's door uses when five opens were
    /// refused, and counts what it was asked.
    struct Busy(Arc<AtomicUsize>);

    const FIVE_OPENS: &str =
        "OpenClipboard failed after 5 attempts (retry wait capped at 75 ms): Access is denied.";

    impl ClipboardDoor for Busy {
        fn serve(&self, _worker: &WorkerCtx, _ask: &Ask) -> Result<Reply, String> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Err(FIVE_OPENS.to_owned())
        }
    }

    /// RED (T-CLIPBOARD-LANE) — **a read the door refused is that request's `Failed`, said once in
    /// the ledger's words, and the worker goes on** to the next request.
    ///
    /// MUTATION: publish `Done(Reply::Text(String::new()))` for a door's `Err` in
    /// `run_clipboard_lane` — the refusal reads as an empty clipboard and nothing is said.
    #[test]
    fn a_refused_read_is_its_requests_failure_said_once_and_the_worker_goes_on() {
        let (wake, wakes) = wake_channel();
        let said = Arc::new(Mutex::new(Vec::new()));
        let heard = Arc::clone(&said);
        let lane = ClipboardLane::start(
            &Executor::scripted(Arc::new(Gate::default())),
            wake,
            move |line: &str| {
                heard
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .push(line.to_owned());
            },
            |_, _| {},
        );
        let asked = Arc::new(AtomicUsize::new(0));
        let door: Arc<dyn ClipboardDoor> = Arc::new(Busy(Arc::clone(&asked)));
        let mut first = lane
            .submit(Arc::clone(&door), Ask::Payload)
            .expect("admitted");
        let mut second = lane.submit(door, Ask::Text).expect("admitted");
        wait_for_a_wake(&wakes, "the first refusal");
        wait_until("both requests' terminals", || {
            asked.load(Ordering::SeqCst) == 2
        });
        let take = |request: &mut ClipboardRequest| {
            let mut ended = None;
            wait_until("a terminal", || {
                ended = request.take(&lane::Mark::unmarked_for_a_test());
                ended.is_some()
            });
            ended.expect("taken")
        };
        for request in [&mut first, &mut second] {
            match take(request) {
                Terminal::Failed(failure) => assert_eq!(failure.to_string(), FIVE_OPENS),
                other => panic!("a refused read is its request's failure, not {other:?}"),
            }
        }
        let said = said.lock().unwrap_or_else(PoisonError::into_inner).clone();
        assert_eq!(said.len(), 2, "each failure said once: {said:?}");
        assert!(
            said.iter().all(|line| line.contains(FIVE_OPENS)),
            "{said:?}"
        );
    }

    /// RED (T-CLIPBOARD-LANE) — **a request withdrawn before the worker reached it is never run**:
    /// its terminal is `Cancelled`, it goes to the sink, and the door never hears it.
    ///
    /// MUTATION: leave the withdrawn job in line (drop the `remove` in `lane::Queue::withdraw`) and
    /// drop the `queue.ledger().owes(id)` question in `run_clipboard_lane` — the withdrawn write
    /// reaches the door. Either alone keeps it from the door: the line is the first guard, the
    /// worker's question the second, for a job it took just as it was withdrawn.
    #[test]
    fn a_withdrawn_request_is_dropped_unrun_and_its_cancel_reaches_the_sink() {
        let gate = Arc::new(Gate::default());
        let (wake, wakes) = wake_channel();
        let sunk = Arc::new(Mutex::new(Vec::new()));
        let kept = Arc::clone(&sunk);
        let lane = ClipboardLane::start(
            &Executor::scripted(Arc::clone(&gate)),
            wake,
            |_: &str| {},
            move |id, terminal| {
                kept.lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .push((id, terminal));
            },
        );
        let ran = Arc::new(Mutex::new(Vec::new()));
        struct Record(Arc<Mutex<Vec<String>>>);
        impl ClipboardDoor for Record {
            fn serve(&self, _worker: &WorkerCtx, ask: &Ask) -> Result<Reply, String> {
                if let Ask::Write(text) = ask {
                    self.0
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .push(text.clone());
                }
                Ok(Reply::Written)
            }
        }
        let door: Arc<dyn ClipboardDoor> = Arc::new(Record(Arc::clone(&ran)));
        gate.hold();
        let mut running = lane
            .submit(Arc::clone(&door), Ask::Write("第一 first".to_owned()))
            .expect("admitted");
        assert!(gate.wait_entered(1), "the first write is on the worker");
        let withdrawn = lane
            .submit(Arc::clone(&door), Ask::Write("撤回 withdrawn".to_owned()))
            .expect("admitted");
        let withdrawn_id = withdrawn.id();
        let mut after = lane
            .submit(door, Ask::Write("之后 after".to_owned()))
            .expect("admitted");
        assert!(lane.withdraw(withdrawn), "the withdrawal ends it");
        gate.release();
        wait_for_a_wake(&wakes, "the first write's answer");
        for request in [&mut running, &mut after] {
            let mut ended = None;
            wait_until("a write's answer", || {
                ended = request.take(&lane::Mark::unmarked_for_a_test());
                ended.is_some()
            });
            assert_eq!(ended, Some(Terminal::Done(Reply::Written)));
        }
        assert_eq!(
            *ran.lock().unwrap_or_else(PoisonError::into_inner),
            ["第一 first".to_owned(), "之后 after".to_owned()],
            "the withdrawn write never reached the door"
        );
        assert_eq!(
            *sunk.lock().unwrap_or_else(PoisonError::into_inner),
            [(withdrawn_id, Terminal::Cancelled)],
            "its one terminal went to the sink"
        );
    }

    /// A door that writes nothing anywhere and says each write landed.
    struct Lands;

    impl ClipboardDoor for Lands {
        fn serve(&self, _worker: &WorkerCtx, _ask: &Ask) -> Result<Reply, String> {
            Ok(Reply::Written)
        }
    }

    /// RED (T-CLIPBOARD-ORDER-HOLDS-BY-SPEED, plan row 72) — **an answer that ends while the
    /// windows are read waits for the next drain**, so admission order holds across drains, not
    /// only inside one, however slow the drain is beside the worker.
    ///
    /// Window A asked copies 1, 3 and 5, window B 2, 4 and 6. With 1–3 answered and the worker
    /// held on 4, a drain reads the earliest request still owed (4), then A takes its answers; the
    /// worker is let go and answers 4, 5 and 6 before B is read — the moment a slow drain gives a
    /// fast worker. B takes only 2, below the mark, so the first drain answers 1, 2, 3 and the next
    /// 4, 5, 6. Read without the mark, B would take 2, 4 and 6 at once and A's 5 would come after
    /// 6 (`lane_contract_tests` saw that as `OrderBroken` 4 runs in 6 at opt-level 0, 2026-10-26).
    /// No timing decides it: the worker is moved between the two windows' reads by the test.
    ///
    /// MUTATION: take every ended answer whatever the mark (drop the `mark.below` check in
    /// [`ClipboardAsks::answered`] and `lane::Request::take_if`'s refusal at or past the mark, the second layer since T-LANE-DRAIN-MARK-GUARD; both
    /// dropped, observed red 2026-10-31), and 6 is answered before 5.
    #[test]
    fn an_answer_that_ends_while_the_windows_are_read_waits_for_the_next_drain() {
        let gate = Arc::new(Gate::default());
        let (wake, wakes) = wake_channel();
        let lane = ClipboardLane::start(
            &Executor::scripted(Arc::clone(&gate)),
            wake,
            |_: &str| {},
            |_, _| {},
        );
        let door: Arc<dyn ClipboardDoor> = Arc::new(Lands);
        let mut a = ClipboardAsks::default();
        let mut b = ClipboardAsks::default();
        let mut copy = |into_a: bool| {
            let request = lane
                .submit(Arc::clone(&door), Ask::Write("复制 copied".to_owned()))
                .expect("the lane admits it");
            let id = request.id();
            let owed = OwedCopy::asked(request, ClipboardWriteEffect::None);
            if into_a {
                a.copies.push(owed);
            } else {
                b.copies.push(owed);
            }
            id
        };
        let mut ids = vec![copy(true), copy(false), copy(true)];
        for at in 0..3 {
            wait_for_a_wake(&wakes, &format!("answer {} of 3", at + 1));
        }
        gate.hold();
        ids.push(copy(false));
        assert!(gate.wait_entered(4), "the worker holds the fourth copy");
        ids.push(copy(true));
        ids.push(copy(false));

        let answered = |drain: Vec<(u32, ClipboardId, Answered)>| -> Vec<ClipboardId> {
            drain
                .into_iter()
                .map(|(_, id, answered)| {
                    assert!(
                        matches!(
                            answered,
                            Answered::Copy {
                                ended: Terminal::Done(Reply::Written),
                                ..
                            }
                        ),
                        "every copy landed"
                    );
                    id
                })
                .collect()
        };
        let owed = lane.drain_mark();
        assert_eq!(
            owed.owed(),
            Some(ids[3]),
            "the fourth is the earliest still owed"
        );
        let first_a = a.answered(&owed);
        gate.release();
        for at in 3..6 {
            wait_for_a_wake(&wakes, &format!("answer {} of 6", at + 1));
        }
        let first_b = b.answered(&owed);
        let first = answered(lane::in_admission_order([(0, first_a), (1, first_b)]));
        let owed = lane.drain_mark();
        let second = answered(lane::in_admission_order([
            (0, a.answered(&owed)),
            (1, b.answered(&owed)),
        ]));
        assert_eq!(
            first,
            ids[..3],
            "the first drain answers what ended before it"
        );
        assert_eq!(
            second,
            ids[3..],
            "and the next drain the rest, in admission order"
        );
        assert!(a.is_empty() && b.is_empty(), "nothing is left owed");
    }

    /// PIN (plan row 81, T-PASTE-REFUSAL-SAYS-WHY) — **the read line says what the read answered,
    /// at which sequence, and the format names only when the answer was nothing or a promise**:
    /// never the text, a file's name or a failure's words.
    ///
    /// MUTATION: write `nothing` for a promise in `clipboard_read_line`, or leave the offered
    /// names out — the promise's row goes red.
    #[test]
    fn the_read_line_says_what_the_read_answered_and_names_only_formats() {
        use bt_platform::{
            ClipboardPayload, ClipboardRead, ClipboardSequence, PictureBytes, PictureEncoding,
            PromisedEntry, PromisedFiles, UnsupportedKind,
        };
        let read =
            |sequence: Option<u64>, offered: &[&str], answer: Result<ClipboardPayload, String>| {
                super::clipboard_read_line(&ClipboardRead {
                    sequence: sequence.map(ClipboardSequence),
                    offered: offered.iter().map(|name| (*name).to_owned()).collect(),
                    answer,
                })
            };
        let picture = |encoding| {
            ClipboardPayload::Picture(vec![PictureBytes {
                encoding,
                bytes: vec![1, 2, 3],
            }])
        };
        for (encoding, word) in [
            (PictureEncoding::Png, "png"),
            (PictureEncoding::Bitmap, "bitmap"),
            (PictureEncoding::DibV5, "dibv5"),
            (PictureEncoding::Dib, "dib"),
            (PictureEncoding::Tiff, "tiff"),
        ] {
            assert_eq!(
                read(Some(1663), &[], Ok(picture(encoding))),
                format!("clipboard read: sequence=1663 answered=picture({word})")
            );
        }
        assert_eq!(
            read(
                Some(1720),
                &[],
                Ok(ClipboardPayload::Text("secret 秘密".to_owned()))
            ),
            "clipboard read: sequence=1720 answered=text"
        );
        assert_eq!(
            read(
                Some(1694),
                &[],
                Ok(ClipboardPayload::Files(vec![
                    "a.txt".into(),
                    "秘密.txt".into()
                ]))
            ),
            "clipboard read: sequence=1694 answered=files(2)"
        );
        assert_eq!(
            read(
                Some(1756),
                &["FileGroupDescriptorW", "FileContents", "PNG"],
                Ok(ClipboardPayload::Promise(PromisedFiles {
                    entries: vec![PromisedEntry {
                        name: "report 报告.pdf".to_owned(),
                        size: Some(9),
                        folder: false,
                    }],
                    picture_passed_over: true,
                }))
            ),
            "clipboard read: sequence=1756 answered=promise(1); offered: FileGroupDescriptorW, FileContents, PNG"
        );
        assert_eq!(
            read(
                Some(412),
                &["NSFilesPromisePboardType"],
                Ok(ClipboardPayload::Refused(UnsupportedKind::Promise {
                    picture_passed_over: false
                }))
            ),
            "clipboard read: sequence=412 answered=promise(unsupported); offered: NSFilesPromisePboardType"
        );
        assert_eq!(
            read(
                Some(1801),
                &["Rich Text Format", "Locale"],
                Ok(ClipboardPayload::Nothing)
            ),
            "clipboard read: sequence=1801 answered=nothing; offered: Rich Text Format, Locale"
        );
        assert_eq!(
            read(None, &[], Err("OpenClipboard failed for 秘密".to_owned())),
            "clipboard read: sequence=none answered=failed"
        );
    }

    /// PIN — **every read the machine's clipboard answers a terminal paste writes its line, to the
    /// file** (plan row 81, R10): on the worker, through `diagnostics::note`, so a Console run keeps
    /// it as a GUI run does, and before the answer leaves for the window.
    ///
    /// MUTATION: drop the `note` from `PlatformClipboard::serve`, or write the line to stderr — red.
    #[test]
    fn the_machines_clipboard_writes_its_read_line_on_the_worker() {
        let serve = crate::test_support::squeezed(crate::test_support::item_body(
            &bt_source::ItemQuery::method("PlatformClipboard", "serve").of_trait("ClipboardDoor"),
        ));
        assert!(
            serve.contains(
                "letread=bt_platform::clipboard_payload(worker);crate::diagnostics::note(&clipboard_read_line(&read));"
            ),
            "{serve}"
        );
    }

    /// RED (Codex review of T-05-11b, P1) — **a clipboard reply's `Debug` says how long its text
    /// is and never what it says**: the text may be a password on its way into the mail form.
    #[test]
    fn a_replys_debug_never_says_its_text() {
        let said = format!(
            "{:?}",
            Reply::Text(ClipText::of_clipboard("zqxw plnt pass word".to_owned()))
        );
        assert_eq!(said, "Text(<19 bytes>)");
    }

    /// RED (Codex second pass of T-05-11b, P1) — **a reply's text is overwritten wherever the
    /// reply is dropped**: in the field it was read for, and in the lane's sink when the window
    /// that asked has closed (the product's sink lets the terminal go). The text's owner is the
    /// reply, so no road out of the lane leaves the password a paste carried.
    ///
    /// MUTATION: hold the text as a `String` (as first built) — an abandoned paste's text goes
    /// back unwiped.
    #[test]
    fn a_replys_text_is_overwritten_wherever_the_reply_is_dropped() {
        let text = String::from("zqxw plnt pass word");
        let at = text.as_ptr();
        let terminal: ClipboardTerminal = Terminal::Done(Reply::Text(ClipText::of_clipboard(text)));
        let mark = crate::test_support::wipes_so_far();
        // What the product's sink does with a closed window's terminal.
        let product_sink = |_: ClipboardTerminal| {};
        product_sink(terminal);
        assert!(crate::test_support::wiped_since(mark, at));
    }
}
