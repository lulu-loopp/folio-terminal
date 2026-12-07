//! WebView2 in **composition hosting**: the engine's own visual tree spliced
//! into the window's, with every event the plan names attached before anything
//! navigates.
//!
//! # What this module is and is not
//!
//! It is the unsafe half. Every COM call the web preview makes is here, and
//! nothing here decides anything: which URL to go to, whether a chord belongs to
//! the window, when to rebuild after a crash and where the seat is on screen are
//! all questions `bt_app::webhost` answers. What crosses the boundary is plain
//! data — [`WebEvent`] out, [`WebChord`] and a minted target in — so the state
//! machine that drives all of this can be tested without a browser, which is the
//! whole reason it is a state machine.
//!
//! # One thread, no locks
//!
//! WebView2 delivers every callback on the thread that created the environment,
//! and that is the thread that owns the message pump, the window and the visual
//! tree. So the queue is an `Rc<RefCell<_>>` rather than a channel — the same
//! shape, and for the same reason, as the W0′ probe's evidence table
//! (`docs/plans/web-preview/w0-evidence.md`).
//!
//! # Nothing here blocks
//!
//! The probe could sit in its own message pump waiting for a creation callback.
//! A window cannot: the pump belongs to winit, and a nested one would run the
//! whole application re-entrantly. So creation is genuinely asynchronous here —
//! the callbacks push an event and ask the event loop for a turn, and the
//! generation token in `bt_app::webhost::WebMachine` is what makes that safe,
//! because a callback cannot be cancelled and will arrive for a pane that has
//! already gone.
//!
//! # One subscription per environment event
//!
//! Measured on 2026-12-05, WebView2 runtime 158.0.4370.61 (0.5.0 ticket 6b):
//! taking **one** `BrowserProcessExited` handler off an environment silences the
//! event for **every** handler on that environment, those added before it and
//! after it alike. A pane that took its own handler off in its close left the
//! window thread deaf to the browser's exit, so a Blank's folder was never
//! deleted and a named profile never became removable. So the environment's
//! owner puts exactly one `BrowserProcessExited` and one
//! `NewBrowserVersionAvailable` handler on each environment it adopts, and takes
//! them off only when the owner is done watching that environment; the panes on
//! it are listeners the owner tells ([`crate::ExitWatches`]), and a pane's close
//! removes no handler from the environment.
//!
//! The owner is done watching, and a handler comes off, at exactly these points,
//! none of them a pane's and none while a pane listens on that environment:
//! [`watch_exits`] taking its own exit handler off again when the version handler
//! cannot be added (the environment is refused, never adopted);
//! [`environment_arrived`] for an arrival the map does not take; [`exit_heard`]
//! for a retiring watch once its exit is heard; [`settle_watches`] for a retiring
//! watch no browser can be heard on any more; [`erase_blank`] for a Blank's entry
//! once its browser is gone; [`retire_browser_profile`] for a named profile
//! retired for its removal; and [`forget_web_environment`] when the window thread
//! lets every environment go. All but the first go through [`unwatch`].

// **The data half of this file is compiled everywhere and the engine half is
// not** (M1-1). `bt-app`'s `webhost.rs` names thirteen items from this module
// and twelve of them are plain data — a chord, an event, a verdict, the two
// ends of a rehost — which describe what a window wants from a page rather than
// what WebView2 does about it. Those stay ungated and are the same types on
// both platforms, exactly as `docs/plans/port/backend-inventory-2026-09-12.md`
// §6 ② asks: the macOS name set is decided here, before the module is split,
// rather than after. The thirteenth is `WebHost`, and off Windows it is
// `webview_portable.rs` at the bottom of this file.
#[cfg(windows)]
use std::cell::RefCell;
#[cfg(windows)]
use std::collections::VecDeque;
#[cfg(windows)]
use std::path::Path;
#[cfg(windows)]
use std::rc::Rc;

use crate::NativeWindow;
#[cfg(windows)]
use webview2_com::Microsoft::Web::WebView2::Win32::*;
// Named one by one rather than globbed: `webview2_com` exports a `Result` alias
// of its own, and a glob here would quietly make every `Result<(), String>` in
// this file mean something else.
#[cfg(windows)]
use webview2_com::{
    AcceleratorKeyPressedEventHandler, BrowserProcessExitedEventHandler,
    CapturePreviewCompletedHandler, CoreWebView2EnvironmentOptions,
    CreateCoreWebView2CompositionControllerCompletedHandler,
    CreateCoreWebView2EnvironmentCompletedHandler, CursorChangedEventHandler,
    DocumentTitleChangedEventHandler, DownloadStartingEventHandler, FaviconChangedEventHandler,
    FindActiveMatchIndexChangedEventHandler, FindMatchCountChangedEventHandler,
    FindStartCompletedHandler, FocusChangedEventHandler, GetFaviconCompletedHandler,
    HistoryChangedEventHandler, IsDocumentPlayingAudioChangedEventHandler,
    LaunchingExternalUriSchemeEventHandler, MoveFocusRequestedEventHandler,
    NavigationCompletedEventHandler, NavigationStartingEventHandler,
    NewBrowserVersionAvailableEventHandler, NewWindowRequestedEventHandler,
    PermissionRequestedEventHandler, ProcessFailedEventHandler, ScriptDialogOpeningEventHandler,
    SourceChangedEventHandler, StatusBarTextChangedEventHandler, WebResourceRequestedEventHandler,
    WebResourceResponseReceivedEventHandler, take_pwstr,
};
#[cfg(windows)]
use windows::Win32::Foundation::{HWND, POINT, RECT};
#[cfg(windows)]
use windows::core::{BOOL, HSTRING, IUnknown, Interface as _, PCWSTR, PWSTR};

use super::PageVisual;
use crate::Compositor;
#[cfg(windows)]
use crate::admission::{WaitToken, doors};
#[cfg(windows)]
use crate::{
    BrowserProfile, ControllerSlots, EnvironmentAnswer, EnvironmentLife, EnvironmentMap,
    EnvironmentRefusal, EnvironmentRequest, EnvironmentTicket, Invalidated, MapAsk, PaneLeft,
    RemovalRefusal, WebWarmUp,
};

// ── Reading out-parameters ─────────────────────────────────────────────────
//
// Every WebView2 getter is `fn(&self, *mut T) -> Result<()>`. Reading one at
// each call site would bury the fact being read in five lines of ceremony, so
// the ceremony lives here once. A getter that fails yields the type's default,
// which for every field below reads as "the engine did not say".

#[cfg(windows)]
fn read<T: Default>(getter: impl FnOnce(*mut T) -> windows::core::Result<()>) -> T {
    let mut value = T::default();
    let _ = getter(&mut value);
    value
}

#[cfg(windows)]
fn read_bool(getter: impl FnOnce(*mut BOOL) -> windows::core::Result<()>) -> bool {
    read::<BOOL>(getter).as_bool()
}

#[cfg(windows)]
fn read_string(getter: impl FnOnce(*mut PWSTR) -> windows::core::Result<()>) -> String {
    let mut value = PWSTR::null();
    match getter(&mut value) {
        Ok(()) => take_pwstr(value),
        Err(_) => String::new(),
    }
}

/// **One call of the host's own channel to its engine** (`ICoreWebView2::CallDevToolsProtocolMethod`;
/// 0.5.0 T-05-BROWSER-TOOLS): `method` with `parameters`, its JSON answer — or why there is none —
/// handed to `then` once, on the window thread, when the engine answers. Not a debugging endpoint:
/// nothing listens, and no other program can reach it.
#[cfg(windows)]
fn call_devtools(
    webview: &ICoreWebView2,
    method: &'static str,
    parameters: &str,
    then: Box<dyn FnOnce(Result<String, String>)>,
) -> Result<(), String> {
    let handler = webview2_com::CallDevToolsProtocolMethodCompletedHandler::create(Box::new(
        move |result: windows::core::Result<()>, json: String| {
            then(
                result
                    .map(|()| json)
                    .map_err(|error| failure(method, &error)),
            );
            Ok(())
        },
    ));
    unsafe {
        webview.CallDevToolsProtocolMethod(
            &HSTRING::from(method),
            &HSTRING::from(parameters),
            &handler,
        )
    }
    .map_err(|error| failure("CallDevToolsProtocolMethod", &error))
}

/// **Where Folio's isolated world for one document is** (0.5.0 T-05-BROWSER-TOOLS): the main
/// frame, its document's loader, and the world's execution context.
#[cfg(windows)]
type ToolWorld = Rc<RefCell<Option<(String, String, u64)>>>;

/// **Make Folio's isolated world in `document`'s main frame, keep it for the document, and
/// evaluate `expression` there** (0.5.0 T-05-BROWSER-TOOLS).
#[cfg(windows)]
fn make_world_and_evaluate(
    view: &ICoreWebView2,
    document: (String, String),
    world: ToolWorld,
    expression: Rc<str>,
    tell: Rc<dyn Fn(Result<String, String>)>,
) -> Result<(), String> {
    let inner = view.clone();
    let told = Rc::clone(&tell);
    call_devtools(
        view,
        "Page.createIsolatedWorld",
        &crate::page_tools::isolated_world_parameters(&document.0),
        Box::new(move |answer| {
            let context =
                match answer.and_then(|json| crate::page_tools::isolated_context_of(&json)) {
                    Ok(context) => context,
                    Err(why) => return told(Err(why)),
                };
            *world.borrow_mut() = Some((document.0, document.1, context));
            if let Err(why) =
                evaluate_in_world(&inner, context, &expression, None, Rc::clone(&told))
            {
                told(Err(why));
            }
        }),
    )
}

/// **Evaluate `expression` in Folio's world `context`** (0.5.0 T-05-BROWSER-TOOLS). `again` is
/// the document a kept world was asked for: should the engine no longer know that context — the
/// document went between the frame tree's answer and this — the world is made afresh for it once,
/// and the script, finding nothing kept there, refuses an act as the page it is.
#[cfg(windows)]
fn evaluate_in_world(
    view: &ICoreWebView2,
    context: u64,
    expression: &Rc<str>,
    again: Option<((String, String), ToolWorld)>,
    tell: Rc<dyn Fn(Result<String, String>)>,
) -> Result<(), String> {
    let inner = view.clone();
    let retry_with = Rc::clone(expression);
    call_devtools(
        view,
        "Runtime.evaluate",
        &crate::page_tools::evaluate_parameters(expression, context),
        Box::new(move |answer| match (answer, again) {
            (Err(_), Some((document, world))) => {
                *world.borrow_mut() = None;
                if let Err(why) =
                    make_world_and_evaluate(&inner, document, world, retry_with, Rc::clone(&tell))
                {
                    tell(Err(why));
                }
            }
            (answer, _) => {
                tell(answer.and_then(|json| crate::page_tools::evaluated_string(&json)));
            }
        }),
    )
}

#[cfg(windows)]
fn failure(step: &str, error: &windows::core::Error) -> String {
    format!(
        "{step} failed: {} (0x{:08X})",
        error.message(),
        error.code().0 as u32
    )
}

// ── The plain data that crosses the boundary ───────────────────────────────

/// A chord the window claims from a focused page.
///
/// A Win32 virtual key and four booleans, because that is the vocabulary
/// `AcceleratorKeyPressed` speaks and there is no second one. Translating the
/// product's own table into this is `bt_app::webhost::claimable_chords`.
///
/// **`command` is macOS's, and it is data before it is routing** (M1-1, for
/// M1-7). The plan's §4.4 ② names this struct as a signature that encodes
/// Windows without saying so: three modifiers is not a missing field on
/// Windows, it is the complete set, and on macOS the modifier that carries
/// every application shortcut — `Cmd+C`, `Cmd+T`, `Cmd+W` — had nowhere to go,
/// so a Command chord over a focused page degraded to an unmodified key
/// (`webhost.rs` copied three booleans and the fourth did not exist to copy).
/// The field is added here, now, so that the type is the same on both
/// platforms before anything is written against it; **what fills it and what
/// it means for `BINDINGS` is M1-7**, and the Windows arm leaves it `false`
/// because Win32's accelerator callback has no such modifier to report.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct WebChord {
    pub virtual_key: u16,
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
    /// The macOS Command modifier. Always `false` on Windows — see the type's
    /// own note.
    pub command: bool,
}

/// One key, as the accelerator callback saw it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct WebKey {
    pub chord: WebChord,
    /// `false` for the key-up half. The callback fires for both — measured, 30
    /// rows out of 30 (`w0p-evidence.md` §2.2, the `kind` column) — so the
    /// window can hold a chord and let go of it.
    pub down: bool,
}

/// Everything the engine says, in the window's own vocabulary.
#[derive(Clone, Debug, PartialEq)]
pub enum WebEvent {
    /// The environment callback for this generation came back.
    Environment {
        generation: u64,
        error: Option<String>,
    },
    /// The composition controller callback for this generation came back.
    Controller {
        generation: u64,
        error: Option<String>,
    },
    NavigationStarting {
        uri: String,
        cancelled: bool,
        /// **Which of this host's own navigations this is** (0.5.0 T-05-BROWSER-TOOLS): the
        /// number [`WebHost::navigate`] gave it ([`WebHost::issued_navigations`]), carried by its
        /// redirects and by a rewrite's substitute; `None` for a navigation the host did not ask
        /// for — the page's own, a reload, the history.
        issued: Option<u64>,
    },
    /// **One of this host's navigations will never be begun** (0.5.0 T-05-BROWSER-TOOLS): a
    /// later one displaced it while it waited for the page's rules (WebKit) — its number, said once,
    /// so its caller is answered.
    NavigationSuperseded {
        issued: u64,
    },
    /// **One of this host's navigations moved the page within its document** (0.5.0
    /// T-05-BROWSER-TOOLS, Codex's fifth review, P1-c): WebView2 raised no start for it — a
    /// fragment of the same document — and the address changed while its number waited. Its page
    /// is there: the same document, at `uri`.
    NavigationWithinDocument {
        uri: String,
        issued: u64,
    },
    /// **One of this host's navigations failed in the engine** (Codex's fifth review, P1-d): its
    /// call, its rewrite's substitute, its load or its rules failed, and it will never start or
    /// complete — said once, with the engine's own words.
    NavigationFailed {
        issued: u64,
        error: String,
    },
    NavigationCompleted {
        uri: String,
        success: bool,
        status: i32,
        /// **Which of this host's own navigations this completes**, as for
        /// [`WebEvent::NavigationStarting`]'s.
        issued: Option<u64>,
        /// **The HTTP status the server answered this navigation with**, when one answered
        /// (T-WEB-404-SAYS-UNKNOWN, ruling 2026-10-09) — [`http_status_of`] over WebView2's
        /// `HttpStatusCode` (`ICoreWebView2NavigationCompletedEventArgs2`) or the main-frame
        /// `NSHTTPURLResponse` WebKit showed this navigation. `None` when nothing was reached: a
        /// name that did not resolve, a connection refused or cut before a response, a scheme
        /// that is not HTTP.
        ///
        /// WebView2 completes a 404 or a 500 with `IsSuccess == false` and `WebErrorStatus`
        /// `Unknown` while it draws the page the server sent; this is what tells that page from a
        /// load that reached nothing.
        http_status: Option<u16>,
    },
    /// A process under this WebView died. `kind` is
    /// `COREWEBVIEW2_PROCESS_FAILED_KIND`: `0` is the browser process, `1` the
    /// renderer, and the two mean entirely different things to the state
    /// machine.
    ProcessFailed {
        kind: i32,
        description: String,
    },
    /// The browser process is gone and the user data folder is nobody's.
    BrowserProcessExited {
        kind: i32,
    },
    /// Evergreen installed a newer build under a running process.
    NewBrowserVersionAvailable,
    AcceleratorKey {
        key: WebKey,
        /// Whether the host took it. Decided inside the callback, because
        /// `SetHandled` cannot be decided later.
        handled: bool,
    },
    /// Tab walked off the end of the page's own controls.
    MoveFocusRequested {
        /// `COREWEBVIEW2_MOVE_FOCUS_REASON`: 1 is next, 2 is previous.
        reason: i32,
    },
    GotFocus,
    LostFocus,
    /// The page wants a different mouse cursor. The number is a Win32
    /// `IDC_*` — 32512 arrow, 32513 I-beam, 32649 hand.
    CursorChanged {
        system_cursor_id: u32,
    },
    /// The navigation stack moved: a page was pushed onto it, popped off it, or
    /// replaced through the history API.
    ///
    /// **The two booleans ride on the event and are never polled** (slice ④; the
    /// W1 report names this: "`CanGoBack`/`CanGoForward` 要以引擎为准,不要照抄
    /// 小样的 420ms 假节拍"). They are read inside `HistoryChanged`, which is the
    /// only moment the engine promises they are settled — a getter called on the
    /// window's own clock would be sampling a value that changes on somebody
    /// else's.
    HistoryChanged {
        can_go_back: bool,
        can_go_forward: bool,
    },
    /// The document said what it is called. This is what the head's name cell
    /// shows, and it arrives separately from the URL because a page can rename
    /// itself without navigating.
    DocumentTitleChanged {
        title: String,
    },
    /// The committed URL changed — a navigation, a redirect, or a `pushState`.
    ///
    /// Distinct from [`Self::NavigationCompleted`] on purpose: the history API
    /// changes the address without completing a navigation, and an address field
    /// that only followed completions would sit on a stale URL for the whole of
    /// a single-page application.
    SourceChanged {
        uri: String,
    },
    /// **What the server said the main frame's document is** — the response's
    /// `Content-Type`, as sent, for the navigation in flight (T-PDF-CONTENT-TYPE).
    ///
    /// `uri` is the address the response answered — after any redirect, without a
    /// fragment — so the caller can tell the document it is about from the one
    /// still on the glass: on Windows it arrives through `WebResourceResponseReceived`,
    /// whose order against [`Self::SourceChanged`] the engine does not promise, and on
    /// the Mac through `decidePolicyForNavigationResponse:`, before the commit. Only
    /// a main-frame response that is not a redirect, and on the Mac only one the
    /// engine will draw, is told; a response without the header is not told at all.
    DocumentServed {
        uri: String,
        content_type: String,
    },
    /// What a browser would put in its status bubble — the target of whatever
    /// the pointer is over, or empty when it is over nothing.
    ///
    /// The engine's own bar is switched off (`SetIsStatusBarEnabled(false)`);
    /// this is the text it would have drawn, handed over so the preview's foot
    /// can be the one band that says both things (§7.7 ③).
    StatusBarTextChanged {
        text: String,
    },
    /// A download started and was cancelled. `uri` is where it was coming from
    /// and `file_name` is what it would have been called.
    ///
    /// Cancelled in the callback and not by the caller, because
    /// `ICoreWebView2DownloadStartingEventArgs::SetCancel` cannot be decided
    /// later — the same shape as `AcceleratorKeyPressed`'s `SetHandled`. What
    /// the caller decides is what happens *instead*, which is a hand-off or a
    /// card (§7.7 ④).
    DownloadStarting {
        uri: String,
        file_name: String,
    },
    /// The find session's tally: how many matches the page holds, and which one
    /// is current (1-based; `0` while there is no current one).
    FindMatches {
        count: i32,
        active: i32,
    },
    /// **A `CapturePreview` finished** — the encoded PNG of the page's viewport,
    /// or `None` if the engine refused or the stream could not be read
    /// (W2 slice ⑥).
    ///
    /// It arrives as an event rather than as a return value for the reason every
    /// other line of this file does: the answer comes back tens of milliseconds
    /// later on the engine's own clock, and the window has a frame to finish.
    /// The `Option` is the whole of the failure vocabulary, because a picture
    /// that did not arrive has exactly one consequence for the caller — the seat
    /// still shows the last one it had.
    Captured {
        png: Option<Vec<u8>>,
    },
    /// **The page now wears a different icon** — `uri` is where that icon lives,
    /// or empty when the page has none (the favicon slice, `docs/DESIGN.md` §7.13, §7.7 ②).
    ///
    /// The address and not the bytes, because `FaviconChanged` carries neither:
    /// the engine says *that* it changed and the picture is a second, asynchronous
    /// ask ([`WebHost::get_favicon`]). Handing the caller the empty string rather
    /// than swallowing it is the whole of the "site with no icon" case — a page
    /// that navigates from one that had an icon to one that has not fires this
    /// with nothing in it, and a caller that never heard would leave the previous
    /// site's drawing standing.
    FaviconChanged {
        uri: String,
    },
    /// **A `GetFavicon` finished** — the icon as PNG, or `None` if the engine
    /// refused or the stream could not be read.
    ///
    /// The same shape and the same `Option` as [`Self::Captured`], for the same
    /// reason: the answer arrives tens of milliseconds later on the engine's own
    /// clock, and a picture that did not arrive has exactly one consequence,
    /// which is that the seat goes on wearing what it already wore.
    Favicon {
        png: Option<Vec<u8>>,
    },
    /// **The document on this seat started or stopped making a sound**
    /// (`ICoreWebView2_8::DocumentPlayingAudioChanged`; user ruling 2026-08-27,
    /// `docs/DESIGN.md` §7.23 ⑩).
    ///
    /// The engine's own reading of its document, forwarded rather than inferred:
    /// a host that concluded "a video was opened, therefore there is a sound"
    /// would put a mark on a tab whose video is paused, is muted, or has run to
    /// its end, and would miss a page that makes a noise without this window
    /// having opened a video at all.
    ///
    /// **A level and not an edge.** The engine fires the change and the boolean
    /// travels with it, so a caller never has to keep a count of how many times
    /// it has been told — the last thing it heard is the truth, which is what
    /// makes a rebuilt browser's silence correct without anybody resetting
    /// anything.
    PlayingAudioChanged {
        playing: bool,
    },
    /// **A page asked for a modal dialog and did not get one** (R1-21).
    ///
    /// `kind` is `COREWEBVIEW2_SCRIPT_DIALOG_KIND`: 0 alert, 1 confirm, 2
    /// prompt, 3 the one a page raises on its way out. The engine's own dialogs
    /// are off, so this is the whole of what happens — the ask is answered as a
    /// dismissal inside the callback, because `ICoreWebView2ScriptDialogOpeningEventArgs::Accept`
    /// cannot be decided later, and what the seat does with the news is say so
    /// on its foot.
    ScriptDialogDismissed {
        kind: i32,
    },
    /// **A frame or a subresource this seat would not fetch** (R1-10).
    ///
    /// Not a [`Self::NavigationStarting`] with `cancelled` set: that one is
    /// about where the seat itself was going, and the caller answers it with a
    /// card and a loading state. This is about something inside a document that
    /// is already on the glass, and the answer to it is the request being
    /// refused — which has already happened by the time this is queued. It
    /// travels so that a page missing a picture is a line in the trace rather
    /// than a mystery.
    RequestRefused {
        uri: String,
    },
    /// **A page asked for a window of its own** — a `target=_blank` link, `window.open`, a form
    /// aimed at a new window (F-SWEEP-048, issue #27).
    ///
    /// The engine opens nothing: the request is answered as handled inside the callback
    /// ([`new_window_answer`]), because `SetHandled` — and WebKit's `nil` — cannot be decided
    /// later. What happens instead is the caller's: the address is asked of the same door a typed
    /// address is, and a new page is opened, or the refusal said, by the window. `user_initiated`
    /// is the engine's own reading of whether a gesture is behind the request.
    NewWindowRequested {
        uri: String,
        user_initiated: bool,
    },
    /// **What became of the agent's Blank browser this pane is on** (0.5.0 ticket 6;
    /// the Codex review of the branch, item 9): a download's outcome under rule A,
    /// or Folio's own connection lost — on which, as on a download no context
    /// would cancel, the browser is being closed. Ticket 20's reply and action log
    /// read it; nothing here acts on it.
    BlankBrowser(crate::BlankBrowserEvent),
    /// **A page tool's script answered** (0.5.0 T-05-BROWSER-TOOLS): the JSON text it said, or
    /// why it said nothing, for the ask [`WebHost::run_page_tool`] was made under. Said by the
    /// controller it was asked of; a page rebuilt since never hears it.
    PageTool {
        ask: u64,
        answer: Result<String, String>,
    },
    /// **A picture a page tool asked for** (0.5.0 T-05-BROWSER-TOOLS): the viewport, encoded as
    /// it was asked, or `None` when the engine took none, for the ask
    /// [`WebHost::take_page_picture`] was made under — apart from [`Self::Captured`], which is the
    /// thumbnails'.
    PagePicture {
        ask: u64,
        bytes: Option<Vec<u8>>,
    },
}

impl WebEvent {
    /// **An answer to something the host asked for** — an environment, a controller — or a
    /// Blank keeper's word: what the caller's machine reads by its generation, and never by the
    /// controller that happened to be up when it arrived.
    #[must_use]
    pub fn is_an_answer(&self) -> bool {
        matches!(
            self,
            Self::Environment { .. } | Self::Controller { .. } | Self::BlankBrowser(_)
        )
    }
}

/// **One thing the engine said, with the controller it was said under** (Codex review of
/// T-05-BROWSER-PROFILES, second pass, item 2).
///
/// A host closes its controller and moves to its next epoch whenever a page is rebuilt, moved to
/// another browser profile or let go of. What a drained batch holds was said before any of that,
/// and the batch is read one event at a time while the reader's own effects close and rebuild
/// the host: so the epoch travels with each event, and the reader asks
/// [`Self::said_under`] of each one when it comes to it — not once, when the batch was drained.
#[derive(Clone, Debug, PartialEq)]
pub struct HeardWebEvent {
    /// The host's epoch its controller's handlers were put on under, or `None` for an answer
    /// ([`WebEvent::is_an_answer`]).
    pub epoch: Option<u64>,
    /// What was said.
    pub event: WebEvent,
}

impl HeardWebEvent {
    /// **Whether this was said by the controller of the host's `epoch`** — always, for an
    /// answer, which its generation judges.
    #[must_use]
    pub fn said_under(&self, epoch: u64) -> bool {
        self.epoch.is_none_or(|said| said == epoch)
    }
}

/// **An engine's HTTP status code, as the answer of a server or as none** — `0` (and anything
/// that is not a status) is "no HTTP response", which is how both engines spell it. One reading
/// for the two arms (T-WEB-404-SAYS-UNKNOWN).
#[must_use]
pub fn http_status_of(code: i32) -> Option<u16> {
    u16::try_from(code)
        .ok()
        .filter(|code| (100..=599).contains(code))
}

/// **Whether two addresses name the same resource**: equal once the fragment is cut
/// from each (T-PDF-CONTENT-TYPE).
///
/// A fragment is never sent to a server, so the request a navigation to
/// `…/download?id=7#page=2` makes is for `…/download?id=7`, and the response's
/// address has no `#` while the navigation's and the committed one do.
#[must_use]
pub fn same_resource(one: &str, other: &str) -> bool {
    let cut = |uri: &str| -> usize { uri.find('#').unwrap_or(uri.len()) };
    one[..cut(one)] == other[..cut(other)]
}

/// **Whether a response is the main frame's document for the navigation in flight**
/// (T-PDF-CONTENT-TYPE): its request is for the address the last navigation that went
/// ahead was going to ([`same_resource`]), and it is not a redirect — a `3xx` says
/// where the document is, not what it is, and the navigation that follows it is
/// asked again under its own address.
///
/// `WebResourceResponseReceived` carries no resource context, so this is how the
/// Windows host tells the document's response from a picture's or a script's; every
/// other response costs reading its request's address and its status, and one
/// comparison.
#[must_use]
pub fn serves_the_navigation(request_uri: &str, navigating_to: Option<&str>, status: i32) -> bool {
    navigating_to.is_some_and(|navigating_to| same_resource(request_uri, navigating_to))
        && !(300..400).contains(&status)
}

/// **How the host answers a page's request for a window of its own**, on both engines: the
/// request is **handled** — the engine opens no window, and on Windows no second WebView2 window
/// ever exists — and the event that carries the address to the caller (F-SWEEP-048, #27).
///
/// One function for the two arms so that "handled" is one fact: WebView2's
/// `ICoreWebView2NewWindowRequestedEventArgs::SetHandled` takes [`NewWindowAnswer::handled`],
/// and WebKit's `createWebViewWithConfiguration:` returns no view and its navigation action is
/// cancelled when it is `true`.
#[must_use]
pub fn new_window_answer(uri: String, user_initiated: bool) -> NewWindowAnswer {
    NewWindowAnswer {
        handled: true,
        event: WebEvent::NewWindowRequested {
            uri,
            user_initiated,
        },
    }
}

/// What [`new_window_answer`] decides inside the engine's callback.
#[derive(Clone, Debug, PartialEq)]
pub struct NewWindowAnswer {
    /// Whether the engine is told the request is taken care of, so that it opens nothing itself.
    pub handled: bool,
    /// What the caller hears.
    pub event: WebEvent,
}

/// What the caller's policy says about one thing a document asked for that is
/// not a navigation — a picture, a stylesheet, a script, a font or a frame.
///
/// Two answers and not three: a subresource cannot be sent somewhere else the
/// way a navigation can, because the only thing that could act on a rewrite is
/// the document that named it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WebRequestVerdict {
    /// Let the engine fetch it.
    Allow,
    /// Answer it here, with nothing.
    Refuse,
}

/// **Which of the seat's guarantees this controller actually carries** (R2-16).
///
/// Every one of them is a handler or a switch that install either attached or
/// could not, and a seat that cannot say which it has is a seat that has to
/// assume it has them all. So they are counted rather than assumed, and the
/// caller fails closed on what is missing: a local file is not opened on a
/// controller that cannot gate what the document loads or cannot answer its
/// dialogs.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct WebGuards {
    /// `AreDefaultScriptDialogsEnabled(false)` **and** `ScriptDialogOpening`.
    /// Both, because either one alone is the wrong half: the switch without the
    /// handler is a page whose `alert` never returns, and the handler without
    /// the switch is the engine's own window opening anyway.
    pub script_dialogs: bool,
    /// `FrameNavigationStarting` — where a frame in the document is going.
    pub frame_navigation: bool,
    /// `WebResourceRequested`, with a filter over every context — everything
    /// else the document names.
    pub resource_requests: bool,
}

impl WebGuards {
    /// Nothing attached yet, which is what a controller has before install
    /// walks it.
    #[must_use]
    pub const fn none() -> Self {
        Self {
            script_dialogs: false,
            frame_navigation: false,
            resource_requests: false,
        }
    }

    /// Whether every one of them stands. The caller's whole question.
    #[must_use]
    pub const fn all_stand(self) -> bool {
        self.script_dialogs && self.frame_navigation && self.resource_requests
    }

    /// The ones that do not, named as the engine names them, for the line of
    /// fact under the card.
    ///
    /// **The engine whose name is printed is the one the reader is running**
    /// (M4-3). The card over it says only that this window's rules could not be
    /// enforced; this line is what a reader takes to a search box or to an issue,
    /// and three WebView2 event names under a `WKWebView` would send them looking
    /// for an API their machine has never had. It is the same ruling M4-2 made one
    /// line down for the switches a build would not take — the detail names the
    /// *thing*, and the thing has two names.
    ///
    /// Read from [`crate::host_platform`] rather than written behind a `cfg`, so
    /// that a Windows runner can ask what the other column says — which is what
    /// `the_missing_gates_are_named_as_the_reader_s_own_engine_names_them` does.
    #[must_use]
    pub fn missing(self) -> Vec<&'static str> {
        self.missing_on(crate::host_platform())
    }

    /// [`Self::missing`] with the platform as a value — the whole table, and the
    /// entry point for a test that has to read both columns of it at once.
    #[must_use]
    pub fn missing_on(self, platform: crate::HostPlatform) -> Vec<&'static str> {
        let windows = platform == crate::HostPlatform::Windows;
        let mut missing = Vec::new();
        if !self.script_dialogs {
            missing.push(if windows {
                "ScriptDialogOpening"
            } else {
                // The three panel methods are one gate here: WebKit shows its own
                // window for any of them that is not implemented, so the answer
                // to "is this gate standing" is about the delegate rather than
                // about a switch, and the protocol is what to name.
                "WKUIDelegate runJavaScript…Panel"
            });
        }
        if !self.frame_navigation {
            missing.push(if windows {
                "FrameNavigationStarting"
            } else {
                "decidePolicyForNavigationAction:"
            });
        }
        if !self.resource_requests {
            missing.push(if windows {
                "WebResourceRequested"
            } else {
                // Not a callback at all on this engine — the third door is a
                // compiled list, and a list that would not compile is what this
                // half of the card is reporting.
                "WKContentRuleList"
            });
        }
        missing
    }
}

/// What [`WebHost::install`] managed to establish.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WebInstallReport {
    pub guards: WebGuards,
    /// The switches this build of the runtime would not take. Never a
    /// [`WebSettingRule::Required`] one — that is an `Err` and the seat has no
    /// engine.
    pub unapplied: Vec<WebSetting>,
}

/// One step of taking a controller into service.
///
/// The same shape as [`RehostStep`] and for the same reason: what a failure
/// owes is decided by how far the walk got, and a table is the only form of
/// that fact a test can hold.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum InstallStep {
    /// Take the controller the callback left, and read its `CoreWebView2` and
    /// its composition interface off it.
    TakeController,
    /// Walk [`WEB_SETTINGS`].
    Configure,
    /// Attach every handler that belongs to this controller, the three gates
    /// among them.
    AttachEvents,
    /// Attach the two that belong to the process-wide environment.
    AttachEnvironmentEvents,
    /// Point the controller at this seat's visual.
    PointAtVisual,
}

/// Install, in order. [`WebHost::install`] walks exactly this.
pub const INSTALL_SEQUENCE: [InstallStep; 5] = [
    InstallStep::TakeController,
    InstallStep::Configure,
    InstallStep::AttachEvents,
    InstallStep::AttachEnvironmentEvents,
    InstallStep::PointAtVisual,
];

/// What a half-finished install has to take back (R2-16).
///
/// Two booleans and not a list of steps, for [`RehostCompensation`]'s reason:
/// the undo is not the walk run backwards. A controller that was configured and
/// then failed to attach its events is closed, not un-configured, and the
/// environment's own subscriptions are removed whether one of them or both got
/// on.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct InstallRollback {
    /// A controller exists and must be closed. Dropping it is not closing it:
    /// the browser process tree goes on running with nobody pointing at it,
    /// which is the leak the generation token exists to prevent.
    pub controller: bool,
    /// The host joined the owner's watch on its environment as a listener and
    /// must leave it, or every failed install leaves one more listener — and its
    /// host's event queue — on the watch for the environment's life (R2-10;
    /// ticket 6b: a listener, no longer a handler of its own).
    pub environment_events: bool,
}

impl InstallStep {
    /// What running this step leaves behind, and therefore what a **later**
    /// step's failure owes.
    fn leaves(self) -> InstallRollback {
        let mut left = InstallRollback::default();
        match self {
            Self::TakeController => left.controller = true,
            Self::AttachEnvironmentEvents => left.environment_events = true,
            // Configuring changes a controller that is already owed, attaching
            // this controller's own handlers dies with it, and pointing it at a
            // visual is undone by closing it.
            Self::Configure | Self::AttachEvents | Self::PointAtVisual => {}
        }
        left
    }
}

/// What has to be taken back when install fails **at** `failed_at`.
///
/// Folded over the steps that already ran rather than written out, exactly as
/// [`rehost_compensation`] is: a second copy of the sequence is the thing that
/// goes stale when a step moves.
#[must_use]
pub fn install_rollback(failed_at: InstallStep) -> InstallRollback {
    let mut owed = InstallRollback::default();
    for step in INSTALL_SEQUENCE {
        if step == failed_at {
            break;
        }
        let left = step.leaves();
        owed.controller |= left.controller;
        owed.environment_events |= left.environment_events;
    }
    owed
}

/// **One thing closing a seat lets go of** (R2-10, R2-12, R2-13, R2-24).
///
/// A table for [`WEB_SETTINGS`]'s reason: what has to be right is the **set**,
/// and the set is everything install created. Four of the six were missing from
/// the run of statements this replaces, and each cost something different — a
/// handler left on the process-wide environment for the life of the process, a
/// cached environment that made the next rebuild adopt the very thing it was
/// rebuilding away from, a controller callback still holding a slot nobody
/// would ever come for, and a latch that made a rebuilt page stop counting its
/// own search matches. None of them is visible in a run of statements; all of
/// them are visible as a row that is not there.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CloseStep {
    /// `ICoreWebView2Controller::Close`, and the controller with it.
    Controller,
    /// The composition controller this host held beside it.
    Composition,
    /// The `ICoreWebView2` read off the controller.
    Webview,
    /// This host leaves the owner's watch it listened to for the environment's
    /// two events (R2-10). Nothing is removed from the environment: on runtime
    /// 158 one removal silences every handler there (ticket 6b; the module's
    /// *One subscription per environment event*).
    EnvironmentEvents,
    /// The environment this host cached for itself (R2-12). The process-wide
    /// one is not this host's to drop — [`forget_web_environment`] is the
    /// caller's separate decision — but a host that kept its own copy would
    /// hand it back to the rebuild that exists to abandon it.
    CachedEnvironment,
    /// The slot the controller callback writes into (R2-13). A close that left
    /// it standing left the next generation's `install` free to adopt a
    /// controller made for the generation before it.
    PendingController,
    /// The latch that says the find session's counters are subscribed (R2-24).
    /// The session belongs to the controller, so a new controller has a new
    /// session and the latch is a statement about a page that is gone.
    FindLatch,
}

/// Everything closing lets go of. [`WebHost::close`] walks exactly this.
pub const WEB_CLOSE_STEPS: [CloseStep; 7] = [
    CloseStep::Controller,
    CloseStep::Composition,
    CloseStep::Webview,
    CloseStep::EnvironmentEvents,
    CloseStep::CachedEnvironment,
    CloseStep::PendingController,
    CloseStep::FindLatch,
];

/// What the caller's navigation policy says about a URI the engine is about to
/// go to.
///
/// Three answers and not two, because the policy is allowed to *change* a
/// target as well as refuse it: §3's loopback rule rewrites `0.0.0.0` to
/// `127.0.0.1` keeping port, path, query and fragment, and `NavigationStarting`
/// has no way to say "go somewhere else" — it can only cancel. So the rewrite is
/// a cancel and a fresh navigation, which is exactly what
/// [`WebNavigationVerdict::CancelAndNavigateTo`] names.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum WebNavigationVerdict {
    /// Let it go where it said it was going.
    Proceed,
    /// Cancel it. The card that explains why belongs to a later slice; this one
    /// stops the navigation and nothing else.
    Cancel,
    /// Cancel it and go here instead.
    CancelAndNavigateTo(String),
}

/// Which mouse event to forward, named the way the caller names it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WebMouseEvent {
    Move,
    /// **Refused by the engine, in all three spellings the API allows**
    /// (`w0p-evidence.md` §1 gate 3): `SendMouseInput` answers `LEAVE` with
    /// `E_INVALIDARG` whatever coordinates and button mask it is given. The
    /// variant exists so the caller can name the thing it wants; what actually
    /// makes a page believe the pointer left is a `Move` to a point outside the
    /// bounds, which is the substitute the same gate measured working.
    Leave,
    LeftDown,
    LeftUp,
    LeftDoubleClick,
    RightDown,
    RightUp,
    MiddleDown,
    MiddleUp,
    XDown(u16),
    XUp(u16),
    Wheel(i16),
    HorizontalWheel(i16),
}

#[cfg(windows)]
impl WebMouseEvent {
    fn kind(self) -> COREWEBVIEW2_MOUSE_EVENT_KIND {
        match self {
            Self::Move => COREWEBVIEW2_MOUSE_EVENT_KIND_MOVE,
            Self::Leave => COREWEBVIEW2_MOUSE_EVENT_KIND_LEAVE,
            Self::LeftDown => COREWEBVIEW2_MOUSE_EVENT_KIND_LEFT_BUTTON_DOWN,
            Self::LeftUp => COREWEBVIEW2_MOUSE_EVENT_KIND_LEFT_BUTTON_UP,
            Self::LeftDoubleClick => COREWEBVIEW2_MOUSE_EVENT_KIND_LEFT_BUTTON_DOUBLE_CLICK,
            Self::RightDown => COREWEBVIEW2_MOUSE_EVENT_KIND_RIGHT_BUTTON_DOWN,
            Self::RightUp => COREWEBVIEW2_MOUSE_EVENT_KIND_RIGHT_BUTTON_UP,
            Self::MiddleDown => COREWEBVIEW2_MOUSE_EVENT_KIND_MIDDLE_BUTTON_DOWN,
            Self::MiddleUp => COREWEBVIEW2_MOUSE_EVENT_KIND_MIDDLE_BUTTON_UP,
            Self::XDown(_) => COREWEBVIEW2_MOUSE_EVENT_KIND_X_BUTTON_DOWN,
            Self::XUp(_) => COREWEBVIEW2_MOUSE_EVENT_KIND_X_BUTTON_UP,
            Self::Wheel(_) => COREWEBVIEW2_MOUSE_EVENT_KIND_WHEEL,
            Self::HorizontalWheel(_) => COREWEBVIEW2_MOUSE_EVENT_KIND_HORIZONTAL_WHEEL,
        }
    }

    /// `mouseData`: a wheel delta, or which X button, or nothing.
    fn data(self) -> u32 {
        match self {
            Self::Wheel(delta) | Self::HorizontalWheel(delta) => delta as i32 as u32,
            Self::XDown(button) | Self::XUp(button) => u32::from(button),
            _ => 0,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Move => "move",
            Self::Leave => "leave",
            Self::LeftDown => "left-down",
            Self::LeftUp => "left-up",
            Self::LeftDoubleClick => "left-double-click",
            Self::RightDown => "right-down",
            Self::RightUp => "right-up",
            Self::MiddleDown => "middle-down",
            Self::MiddleUp => "middle-up",
            Self::XDown(_) => "x-down",
            Self::XUp(_) => "x-up",
            Self::Wheel(_) => "wheel",
            Self::HorizontalWheel(_) => "horizontal-wheel",
        }
    }
}

/// Which mouse buttons are down while an event is forwarded, in the bitmask
/// `SendMouseInput` takes.
pub mod web_mouse_buttons {
    pub const NONE: u32 = 0;
    pub const LEFT: u32 = 1;
    pub const RIGHT: u32 = 2;
    pub const MIDDLE: u32 = 16;
    pub const X1: u32 = 32;
    pub const X2: u32 = 64;
}

// ── The process's environments ─────────────────────────────────────────────

/// **What the window thread holds for one Blank environment** beside the map's
/// entry (BMI §3, *One owner per environment*): its keeper, the creation waiting
/// for the keeper's record, the browser Folio keeps, the endpoint once checked,
/// and the panes told what becomes of the browser.
#[cfg(windows)]
struct BlankOwner {
    /// The map entry this owner is for.
    entry: u64,
    /// Dropping it tells the keeper it is let go of (Codex review of the branch,
    /// item 8).
    keeper: crate::KeeperHandle,
    reports: std::sync::mpsc::Receiver<crate::KeeperReport>,
    /// When Folio asked for this environment, in file time: a browser created
    /// earlier is not this one's.
    asked_at: u64,
    /// The record is on disk: a creation may be made.
    record_written: bool,
    /// The creation owed once the record is written.
    pending: Option<EnvironmentTicket>,
    /// The environment lifetime the browser was kept for, in its first
    /// controller's completion.
    identified_for: Option<u64>,
    /// The browser the keeper holds a handle to.
    identity: Option<crate::ProcessIdentity>,
    /// The endpoint, told only while it is current.
    endpoint: Option<crate::DebuggingEndpoint>,
    /// Whether its browser's downloads land inside its own folder (0.5.0 ticket
    /// 20): set in its first controller's completion, before the keeper is told
    /// whom it holds, so before any endpoint can be published
    /// ([`crate::EndpointNow::downloads_inside`]). `None` until then; an `Err` says
    /// why the profile refused, and the endpoint is then never told.
    downloads_inside: Option<Result<(), String>>,
    /// The close has been sent to the keeper.
    closing: bool,
    /// The panes on it, told what becomes of its browser (Codex review of the
    /// branch, item 9) — weakly, so a closed pane is not kept alive by it.
    listeners: Vec<std::rc::Weak<Shared>>,
}

/// **The owner's own `BrowserProcessExited` and `NewBrowserVersionAvailable` on one
/// environment** (Codex review of the branch, item 7; ticket 6b): put on every
/// environment the map adopts, whatever its profile, and the **only** handlers of
/// those two events on it — the panes on it are told through the watch — heard
/// after the last pane has gone and, on an environment invalidated while its
/// browser runs, until that browser's exit (second review, item 7;
/// [`crate::ExitWatches`]). Taken off only when the environment is let go of: on
/// runtime 158 one removal silences every handler of the event (see the module's
/// *One subscription per environment event*).
#[cfg(windows)]
struct ExitWatch {
    /// The environment it was added to, held until it is taken off.
    environment: ICoreWebView2Environment,
    /// The `BrowserProcessExited` subscription's token.
    exit_token: i64,
    /// The `NewBrowserVersionAvailable` subscription's token.
    version_token: i64,
}

/// **The window thread's environments**: the map, the Blank owners beside it, and
/// the owner's watch on each environment with the panes it tells.
#[cfg(windows)]
struct Environments {
    map: EnvironmentMap<ICoreWebView2Environment>,
    blanks: std::collections::BTreeMap<BrowserProfile, BlankOwner>,
    watches: crate::ExitWatches<ExitWatch, (std::rc::Weak<Shared>, u64)>,
}

#[cfg(windows)]
thread_local! {
    /// **One environment per open browser profile** (0.5.0 ticket 6, BMI §2). Two
    /// environments over one user data folder with different options is
    /// `0x8007139F`, so a folder belongs to one profile's entry; two profiles are two
    /// folders, two browser process trees.
    ///
    /// **And one lifecycle per profile, with one native creation call outstanding
    /// at most** (ticket 54; ticket 6): a page's [`WebHost::request_environment`]
    /// and the warm-up's [`warm_web_environment`] ask the same entry, and whoever
    /// asks while a call is in flight waits for it — see [`crate::EnvironmentMap`].
    static ENVIRONMENTS: RefCell<Environments> = const {
        RefCell::new(Environments {
            map: EnvironmentMap::new(crate::BLANK_ENVIRONMENT_CAP),
            blanks: std::collections::BTreeMap::new(),
            watches: crate::ExitWatches::new(),
        })
    };
}

/// **Let go of every environment without closing anything** — a probe's
/// teardown, before the thread that made them ends.
///
/// The product no longer forgets the process's environment wholesale: a crash or a
/// runtime update invalidates the environment a pane reported it for, once per
/// lifetime ([`WebHost::invalidate_environment`],
/// [`WebHost::invalidate_environment_for_update`]). A Blank keeper let go of here
/// stops; what its browser left is the next start's, through its record.
#[cfg(windows)]
pub fn forget_web_environment() {
    let (owners, watches) = ENVIRONMENTS.with(|cell| {
        let mut environments = cell.borrow_mut();
        environments.map.release_all();
        (
            std::mem::take(&mut environments.blanks),
            environments.watches.take_all(),
        )
    });
    // Each owner's keeper hears that it is let go of as its handle drops.
    drop(owners);
    for watch in watches {
        unwatch(watch);
    }
}

/// **Which environment Folio's own profile has** (0.4.5 ticket 60) — see
/// [`crate::EnvironmentSlot::epoch`]. The spare records it when it is made and compares
/// it before a page may take it.
#[cfg(windows)]
#[must_use]
pub fn web_environment_epoch() -> u64 {
    ENVIRONMENTS.with(|cell| cell.borrow().map.epoch(&BrowserProfile::Own))
}

/// **Whether an agent's Blank browser may be asked for now** (0.5.0 ticket 20): the
/// Blank entries this window thread's map counts against the cap, the registry's
/// policies, and the runtime the loader names, asked of
/// [`crate::agent_blank_admission`].
///
/// # Errors
///
/// The refusal, said as the reply's sentence.
#[cfg(windows)]
pub fn agent_blank_admitted(request: &EnvironmentRequest) -> Result<(), crate::AgentBlankRefusal> {
    let blanks = ENVIRONMENTS.with(|cell| cell.borrow().map.blank_count());
    crate::agent_blank_admission(
        blanks,
        &crate::read_webview2_policies(),
        webview2_runtime_version(),
        request,
    )
}

/// **Whether `profile` may be removed now** (BMI §4): never Folio's own, never
/// while a pane uses it or its browser runs.
///
/// # Errors
///
/// The refusal, with its reason.
#[cfg(windows)]
pub fn may_remove_browser_profile(profile: &BrowserProfile) -> Result<(), RemovalRefusal> {
    ENVIRONMENTS.with(|cell| cell.borrow().map.may_remove(profile))
}

/// **Retire `profile`'s environment for the profile's removal** (Codex review of
/// T-05-BROWSER-PROFILES, P1): refused while a pane of this process uses it or a
/// browser of it runs ([`EnvironmentMap::retire_for_removal`]); otherwise its entry is
/// erased in the same step and the entry's exit watches taken off, so nothing of this
/// process holds the folder that is about to be removed. A process that never opens
/// the profile is not asked: what this answers is this window thread's map.
///
/// # Errors
///
/// The refusal, with its reason; nothing is changed.
#[cfg(windows)]
pub fn retire_browser_profile(profile: &BrowserProfile) -> Result<(), RemovalRefusal> {
    let erased = ENVIRONMENTS.with(|cell| cell.borrow_mut().map.retire_for_removal(profile))?;
    if let Some(entry) = erased {
        unwatch_entry(profile, entry);
    }
    Ok(())
}

/// **Carry out what the Blank keepers reported** — on the window thread, from the
/// turn a keeper's wake asked for (BMI §8: the keeper waits, the window thread
/// only reads what it said).
#[cfg(windows)]
pub fn pump_web_environments() {
    loop {
        let next = ENVIRONMENTS.with(|cell| {
            cell.borrow().blanks.iter().find_map(|(profile, owner)| {
                owner
                    .reports
                    .try_recv()
                    .ok()
                    .map(|report| (profile.clone(), owner.entry, report))
            })
        });
        let Some((profile, entry, report)) = next else {
            return;
        };
        blank_reported(&profile, entry, report);
    }
}

/// **Whether this machine keeps browser profiles** (0.5.0 T-05-BROWSER-PROFILES-MACOS): on
/// Windows a profile is a folder of its own (ticket 10), which every Windows Folio runs on has.
#[cfg(windows)]
#[must_use]
pub const fn browser_profile_stores_available() -> bool {
    true
}

/// **A new store identifier** — none on Windows, whose profile is named by its folder, the
/// profile's id.
#[cfg(windows)]
#[must_use]
pub const fn mint_browser_store() -> Option<String> {
    None
}

/// **Remove a profile's store** — there is none on Windows (its folder goes through
/// `bt-app`'s folder remover), so `answer` is told it was not.
#[cfg(windows)]
pub fn remove_browser_store(profile: &BrowserProfile, store: &str, answer: crate::StoreAnswer) {
    let _ = store;
    answer(Err(crate::EnvironmentRefusal::NotOnThisPlatform(
        profile.clone(),
    )
    .to_string()));
}

/// **The start's sweep of left-behind stores** — none on Windows: its Blank folders have their
/// own sweep (`sweep_blank_browsers_at_start`).
#[cfg(windows)]
pub fn sweep_browser_stores(
    records: Vec<(std::path::PathBuf, Result<crate::BlankStoreRecord, String>)>,
    named: std::collections::BTreeSet<String>,
    say: Box<dyn Fn(String)>,
) {
    let _ = (records, named, say);
}

/// **Take an owner's watch off the environment it was put on** — both its
/// handlers, once the owner is done watching that environment. Every removal of
/// an adopted environment's handler comes through here; the one other removal is
/// [`watch_exits`] taking its own exit handler off an environment it refuses (the
/// module doc lists the points it is called from).
#[cfg(windows)]
fn unwatch(watch: ExitWatch) {
    if let Ok(environment5) = watch.environment.cast::<ICoreWebView2Environment5>() {
        let _ = unsafe { environment5.remove_BrowserProcessExited(watch.exit_token) };
    }
    let _ = unsafe {
        watch
            .environment
            .remove_NewBrowserVersionAvailable(watch.version_token)
    };
}

/// Take every exit watch of `profile`'s entry `entry` off, current and retiring.
#[cfg(windows)]
fn unwatch_entry(profile: &BrowserProfile, entry: u64) {
    let watches = ENVIRONMENTS.with(|cell| cell.borrow_mut().watches.take_entry(profile, entry));
    for watch in watches {
        unwatch(watch);
    }
}

/// **Take off the retiring exit watches no browser can be heard on any more**:
/// those on an invalidated environment whose browser's exit was already heard
/// through another way, or on which no browser ever started and none can (Codex
/// second review of the branch, item 7).
#[cfg(windows)]
fn settle_watches() {
    let done = ENVIRONMENTS.with(|cell| {
        let mut environments = cell.borrow_mut();
        let Environments { map, watches, .. } = &mut *environments;
        watches.settle(|profile, entry, lifetime| map.may_have_a_browser(profile, entry, lifetime))
    });
    for watch in done {
        unwatch(watch);
    }
}

/// `profile`'s entry `entry` is done with: erased from the map, its place under the
/// cap free, its exit watch taken off and its owner let go of.
#[cfg(windows)]
fn erase_blank(profile: &BrowserProfile, entry: u64) {
    let owner = ENVIRONMENTS.with(|cell| {
        let mut environments = cell.borrow_mut();
        environments.map.erase(profile, entry);
        let mine = environments
            .blanks
            .get(profile)
            .is_some_and(|owner| owner.entry == entry);
        if mine {
            environments.blanks.remove(profile)
        } else {
            None
        }
    });
    unwatch_entry(profile, entry);
    drop(owner);
}

/// **Send the keeper of `profile`'s entry `entry` one command**; answers whether
/// it was there to hear it.
#[cfg(windows)]
fn tell_keeper(profile: &BrowserProfile, entry: u64, command: crate::KeeperCommand) -> bool {
    ENVIRONMENTS.with(|cell| {
        cell.borrow()
            .blanks
            .get(profile)
            .filter(|owner| owner.entry == entry)
            .is_some_and(|owner| owner.keeper.tell(command))
    })
}

/// **Tell the panes on `profile`'s Blank browser what became of it** (Codex review
/// of the branch, item 9): ticket 20's reply and action log read it as a
/// [`WebEvent::BlankBrowser`].
#[cfg(windows)]
fn tell_panes(profile: &BrowserProfile, entry: u64, event: &crate::BlankBrowserEvent) {
    let listeners: Vec<Rc<Shared>> = ENVIRONMENTS.with(|cell| {
        cell.borrow()
            .blanks
            .get(profile)
            .filter(|owner| owner.entry == entry)
            .map(|owner| {
                owner
                    .listeners
                    .iter()
                    .filter_map(std::rc::Weak::upgrade)
                    .collect()
            })
            .unwrap_or_default()
    });
    for shared in listeners {
        shared.push(WebEvent::BlankBrowser(event.clone()));
    }
}

/// **End the whole Blank browser of `profile`'s entry `entry`** — once: the
/// endpoint is no longer told, and the keeper sends `Browser.close` and, at the
/// deadline fixed here — the moment the close is asked for (Codex review of the
/// branch, item 5) — ends the process through the kept handle (BMI §3). A Blank
/// whose environment was adopted and on which no browser started or can still
/// start (no controller made, none asked for) has nothing to wait for: it is
/// exited now, since no `BrowserProcessExited` will ever come (item 6) — told by
/// the adoption, so an environment a runtime update let go of first is no
/// exception (second review, item 6).
#[cfg(windows)]
fn close_blank(profile: &BrowserProfile, entry: u64) {
    let deadline = std::time::Instant::now() + crate::BROWSER_CLOSE_BOUND;
    let (due, nothing_to_wait_for) = ENVIRONMENTS.with(|cell| {
        let mut environments = cell.borrow_mut();
        environments.map.close(profile, entry);
        let nothing_to_wait_for = environments.map.settled_without_a_browser(profile, entry);
        let due = match environments
            .blanks
            .get_mut(profile)
            .filter(|owner| owner.entry == entry)
        {
            Some(owner) if !owner.closing => {
                owner.closing = true;
                owner.endpoint = None;
                true
            }
            _ => false,
        };
        (due, nothing_to_wait_for)
    });
    if due {
        tell_keeper(profile, entry, crate::KeeperCommand::Close { deadline });
        if nothing_to_wait_for {
            browser_exited(profile, entry, None);
        }
    }
}

/// **What an invalidation leaves to do**: a Blank closes; Folio's own or a named
/// profile's environment is forgotten, and the owner's watch on it **retires** —
/// kept until the browser that environment ran exits, or none can (Codex second
/// review of the branch, item 7): taken off now, that exit would never be heard
/// and the profile would never be removable.
#[cfg(windows)]
fn follow_invalidation(profile: &BrowserProfile, entry: u64, invalidated: Invalidated) {
    match invalidated {
        Invalidated::Closing => close_blank(profile, entry),
        Invalidated::Forgotten => {
            ENVIRONMENTS.with(|cell| cell.borrow_mut().watches.retire(profile, entry));
            settle_watches();
        }
        Invalidated::Already => {}
    }
}

/// **A controller creation on `profile`'s entry `entry` (environment `lifetime`)
/// answered**, with `made` when it delivered a controller — which started, or
/// found, the browser (Codex review of the branch, item 6). On a Blank the browser
/// is kept first, in this very completion (item 2). A closing entry on which no
/// browser started and no creation is still asked for has nothing to wait for: it
/// is exited now.
#[cfg(windows)]
fn controller_answered(
    profile: &BrowserProfile,
    entry: u64,
    lifetime: u64,
    made: Option<&ICoreWebView2CompositionController>,
) {
    if let Some(controller) = made
        && profile.is_blank()
    {
        keep_the_browser(profile, entry, lifetime, controller);
    }
    let nothing_to_wait_for = ENVIRONMENTS.with(|cell| {
        cell.borrow_mut().map.controller_answered(
            profile,
            entry,
            made.is_some().then_some(lifetime),
        )
    });
    settle_watches();
    if nothing_to_wait_for {
        browser_exited(profile, entry, None);
    }
}

/// **Keep the Blank browser the engine has just named** — once per entry, in its
/// first controller's completion: the earliest moment the engine's word exists,
/// with nothing in between (Codex review of the branch, item 2). The number is
/// opened at once and checked ([`crate::KeptBrowser::open`]: the runtime's browser,
/// created after Folio asked), and the engine is asked again once the handle is
/// held: the same number from it then is the same process, because a held handle
/// keeps the number from being reused. The handle — never the number — goes to the
/// keeper's ender, which holds it even when the pane has already closed, so the
/// close can still end it by its deadline; the keeper is told whom it holds
/// ([`crate::KeeperHandle::keep`]).
#[cfg(windows)]
fn keep_the_browser(
    profile: &BrowserProfile,
    entry: u64,
    lifetime: u64,
    controller: &ICoreWebView2CompositionController,
) {
    let asked = ENVIRONMENTS.with(|cell| {
        let mut environments = cell.borrow_mut();
        let downloads = environments
            .map
            .request(profile)
            .filter(|request| request.endpoint())
            .map(|request| crate::blank_downloads_folder(request.folder()));
        let owner = environments
            .blanks
            .get_mut(profile)
            .filter(|owner| owner.entry == entry && owner.identified_for.is_none())?;
        owner.identified_for = Some(lifetime);
        Some((owner.asked_at, downloads))
    });
    let Some((asked_at, downloads)) = asked else {
        return;
    };
    let webview = controller
        .cast::<ICoreWebView2Controller>()
        .and_then(|controller| unsafe { controller.CoreWebView2() })
        .map_err(|error| failure("ICoreWebView2Controller::CoreWebView2", &error));
    // **Its downloads land inside its own folder before anything can tell its
    // endpoint** (0.5.0 ticket 20): set here, ahead of the keeper's `Identify`, which
    // is what leads to `EndpointReady`; the claim is published only once this held.
    if let Some(folder) = downloads {
        let kept_inside = webview
            .clone()
            .and_then(|webview| keep_downloads_in(&webview, &folder));
        ENVIRONMENTS.with(|cell| {
            if let Some(owner) = cell
                .borrow_mut()
                .blanks
                .get_mut(profile)
                .filter(|owner| owner.entry == entry)
            {
                owner.downloads_inside = Some(kept_inside);
            }
        });
    }
    let kept = webview.and_then(|webview| {
        let pid = read::<u32>(|out| unsafe { webview.BrowserProcessId(out) });
        let kept = crate::KeptBrowser::open(pid, asked_at)?;
        let again = read::<u32>(|out| unsafe { webview.BrowserProcessId(out) });
        if again == pid {
            Ok(kept)
        } else {
            Err(format!(
                "the engine named process {pid}, then {again}, while it was being kept"
            ))
        }
    });
    match kept {
        Ok(browser) => {
            ENVIRONMENTS.with(|cell| {
                cell.borrow()
                    .blanks
                    .get(profile)
                    .filter(|owner| owner.entry == entry)
                    .map(|owner| owner.keeper.keep(browser))
            });
        }
        Err(why) => {
            crate::stderr_road::say(format!(
                "web: {profile}: its browser is not kept, so it has no endpoint and no kill: {why}"
            ));
            tell_panes(
                profile,
                entry,
                &crate::BlankBrowserEvent::NoEndpoint(format!("its browser is not kept: {why}")),
            );
        }
    }
}

/// **Tell one Blank browser's profile where its downloads land** — `folder`, inside
/// the Blank's own user data folder ([`crate::blank_downloads_folder`]): the
/// profile's `DefaultDownloadFolderPath`, which a browser context the agent makes
/// keeps as well, so a download no cancel reached — Folio's own connection lost —
/// is deleted with the folder and never written to the account's Downloads folder.
/// The engine makes the folder when a download first needs it.
///
/// **Every call propagates its failure**, as [`apply_color_scheme`]'s do.
#[cfg(windows)]
fn keep_downloads_in(webview: &ICoreWebView2, folder: &Path) -> Result<(), String> {
    let view13: ICoreWebView2_13 = webview
        .cast()
        .map_err(|error| failure("ICoreWebView2_13", &error))?;
    let profile = unsafe { view13.Profile() }
        .map_err(|error| failure("ICoreWebView2_13::Profile", &error))?;
    let path = HSTRING::from(folder.as_os_str());
    unsafe { profile.SetDefaultDownloadFolderPath(&path) }
        .map_err(|error| failure("SetDefaultDownloadFolderPath", &error))
}

/// **The browser of `profile`'s entry `entry` has exited** — `BrowserProcessExited`
/// on the owner's own watch on the environment of `lifetime`, heard for every
/// profile (Codex review of the branch, item 7), or — with no lifetime — a Blank
/// closed with no browser able to start (item 6). For a Blank it is the one event
/// that authorises the folder's deletion (BMI §3); for Folio's own or a named
/// profile the environment stays, that environment's browser no longer running.
#[cfg(windows)]
fn browser_exited(profile: &BrowserProfile, entry: u64, lifetime: Option<u64>) {
    ENVIRONMENTS.with(|cell| {
        let mut environments = cell.borrow_mut();
        environments.map.exited(profile, entry, lifetime);
        if let Some(owner) = environments
            .blanks
            .get_mut(profile)
            .filter(|owner| owner.entry == entry)
        {
            owner.closing = true;
            owner.endpoint = None;
        }
    });
    if profile.is_blank() && !tell_keeper(profile, entry, crate::KeeperCommand::Exited) {
        erase_blank(profile, entry);
    }
}

/// **What one keeper report asks of the window thread.**
#[cfg(windows)]
fn blank_reported(profile: &BrowserProfile, entry: u64, report: crate::KeeperReport) {
    use crate::KeeperReport;
    #[cfg(test)]
    BLANK_REPORTS.with(|reports| reports.borrow_mut().push((profile.clone(), report.clone())));
    let say = |line: String| crate::stderr_road::say(format!("web: {profile}: {line}"));
    match report {
        KeeperReport::RecordWritten => {
            let owed = ENVIRONMENTS.with(|cell| {
                let mut environments = cell.borrow_mut();
                let request = environments.map.request(profile).cloned();
                let owner = environments
                    .blanks
                    .get_mut(profile)
                    .filter(|owner| owner.entry == entry)?;
                owner.record_written = true;
                Some((request?, owner.pending.take()?, owner.closing))
            });
            match owed {
                // Its asker went while the record was being written: nothing is made, and
                // the keeper deletes what the record names.
                Some((request, ticket, true)) => environment_arrived(
                    &request,
                    &ticket,
                    Err(EnvironmentRefusal::Closing(profile.clone()).to_string()),
                ),
                Some((request, ticket, false)) => make_later(&request, &ticket),
                None => {}
            }
        }
        KeeperReport::RecordRefused(why) => {
            say(format!("its cleanup record could not be written: {why}"));
            let owed = ENVIRONMENTS.with(|cell| {
                let mut environments = cell.borrow_mut();
                let request = environments.map.request(profile).cloned();
                let owner = environments
                    .blanks
                    .get_mut(profile)
                    .filter(|owner| owner.entry == entry)?;
                Some((request?, owner.pending.take()?))
            });
            if let Some((request, ticket)) = owed {
                environment_arrived(
                    &request,
                    &ticket,
                    Err(format!(
                        "the browser's cleanup record could not be written: {why}"
                    )),
                );
            }
            erase_blank(profile, entry);
        }
        KeeperReport::Identified(identity) => ENVIRONMENTS.with(|cell| {
            if let Some(owner) = cell
                .borrow_mut()
                .blanks
                .get_mut(profile)
                .filter(|owner| owner.entry == entry)
            {
                owner.identity = Some(identity);
            }
        }),
        KeeperReport::IdentityUnrecorded(why) => say(format!(
            "its browser is kept, but a Folio that dies now leaves it to the folder's lock: {why}"
        )),
        KeeperReport::EndpointReady { browser, port } => {
            let published = ENVIRONMENTS.with(|cell| {
                let mut environments = cell.borrow_mut();
                let now = crate::EndpointNow {
                    entry: environments.map.entry_id(profile),
                    lifetime: environments
                        .map
                        .environment(profile)
                        .map(|(_, lifetime)| lifetime),
                    browser: environments
                        .blanks
                        .get(profile)
                        .and_then(|owner| owner.identity),
                    controller_live: environments.map.panes(profile) > 0,
                    downloads_inside: environments
                        .blanks
                        .get(profile)
                        .is_some_and(|owner| matches!(owner.downloads_inside, Some(Ok(())))),
                    closing: environments.map.life(profile) != Some(EnvironmentLife::Live)
                        || environments
                            .blanks
                            .get(profile)
                            .is_none_or(|owner| owner.closing),
                };
                let owner = environments
                    .blanks
                    .get_mut(profile)
                    .filter(|owner| owner.entry == entry)?;
                let claim = crate::EndpointClaim {
                    profile: profile.clone(),
                    entry,
                    lifetime: owner.identified_for?,
                    browser,
                };
                claim.still_current(&now).then(|| {
                    owner.endpoint = Some(crate::DebuggingEndpoint::on_port(port));
                })
            });
            // **Told without its port** (0.5.0 ticket 20): the panes hear that the
            // endpoint stands or that it never will; the port stays in the host's one
            // reader.
            if published.is_some() {
                tell_panes(profile, entry, &crate::BlankBrowserEvent::EndpointTold);
            } else {
                let downloads_refused = ENVIRONMENTS.with(|cell| {
                    cell.borrow()
                        .blanks
                        .get(profile)
                        .filter(|owner| owner.entry == entry)
                        .and_then(|owner| owner.downloads_inside.clone())
                        .and_then(Result::err)
                });
                let why = downloads_refused.map_or_else(
                    || {
                        "an endpoint checked for an environment that is no longer current is \
                         dropped"
                            .to_owned()
                    },
                    |why| format!("its downloads could not be kept inside its folder: {why}"),
                );
                say(why.clone());
                tell_panes(profile, entry, &crate::BlankBrowserEvent::NoEndpoint(why));
            }
        }
        KeeperReport::EndpointRefused(why) => {
            say(format!("no debugging endpoint: {why}"));
            tell_panes(profile, entry, &crate::BlankBrowserEvent::NoEndpoint(why));
        }
        KeeperReport::Download(outcome) => {
            let not_cancelled = matches!(outcome, crate::BlankDownload::NotCancelled { .. });
            match &outcome {
                crate::BlankDownload::Cancelled { .. } => {}
                crate::BlankDownload::OutcomeUnknown { guid } => say(format!(
                    "a download ({guid}) was not answered before Folio's own connection went; \
                     its outcome is unknown to Folio"
                )),
                crate::BlankDownload::NotCancelled { guid, why } => say(format!(
                    "a download ({guid}) no browser context would cancel ({why}); the browser \
                     is closed"
                )),
                crate::BlankDownload::Landed {
                    guid,
                    path,
                    deleted,
                } => say(format!(
                    "a download ({guid}) completed before its cancel: {}, {}",
                    path.as_ref().map_or_else(
                        || "the browser named no file".to_owned(),
                        |path| path.display().to_string()
                    ),
                    match deleted {
                        Ok(()) => "deleted".to_owned(),
                        Err(why) => format!("not deleted: {why}"),
                    }
                )),
            }
            tell_panes(profile, entry, &crate::BlankBrowserEvent::Download(outcome));
            // **Fail closed** (Codex review of the branch, item 1): a download no
            // context cancels is one the rule no longer stops.
            if not_cancelled {
                close_blank(profile, entry);
            }
        }
        KeeperReport::ConnectionLost(why) => {
            say(format!(
                "Folio's own connection to its browser was lost ({why}); the browser is closed"
            ));
            tell_panes(
                profile,
                entry,
                &crate::BlankBrowserEvent::ConnectionLost(why),
            );
            close_blank(profile, entry);
        }
        KeeperReport::BrowserEnded { terminated } => {
            if terminated {
                say("its browser did not close in time and was ended".to_owned());
            }
        }
        KeeperReport::BrowserLeftRunning(why) => {
            say(format!("its browser could not be ended: {why}"));
        }
        KeeperReport::Cleaned => erase_blank(profile, entry),
        KeeperReport::CleanupLeft(why) => {
            say(format!("its cleanup is left to the next start: {why}"));
            erase_blank(profile, entry);
        }
    }
}

/// Close a controller a creation call delivered to nobody (R2-13, ticket 60).
#[cfg(windows)]
fn close_orphan(orphan: ICoreWebView2CompositionController) {
    if let Ok(controller) = orphan.cast::<ICoreWebView2Controller>() {
        let _ = unsafe { controller.Close() };
    }
}

/// Hide a controller before its creation callback is published to the application's next turn.
#[cfg(windows)]
fn hide_new_controller(controller: &ICoreWebView2Controller) -> Result<(), String> {
    unsafe { controller.SetIsVisible(false) }
        .map_err(|error| failure("ICoreWebView2Controller::SetIsVisible(false)", &error))?;
    #[cfg(test)]
    NEW_CONTROLLER_HIDES.with(|hides| hides.set(hides.get() + 1));
    Ok(())
}

#[cfg(all(windows, test))]
thread_local! {
    /// **The real-engine Blank probe's receipt of every keeper report the window
    /// thread carried out**, by profile — the kill fallback and the close-stage
    /// crash are told by these, after the pane that would have heard them is gone.
    /// Per thread, as the probe's environments are.
    static BLANK_REPORTS: RefCell<Vec<(BrowserProfile, crate::KeeperReport)>> =
        const { RefCell::new(Vec::new()) };
}

#[cfg(all(windows, test))]
thread_local! {
    /// The real-engine probe's receipt that the creation-edge hide was actually issued. The
    /// engine's current runtime can begin false on some machines, so `IsVisible == false` alone
    /// cannot prove the call whose regression the test is meant to catch.
    ///
    /// **Per thread** (T-TEST-ORDER-STRAYS): the creation callback is delivered on the thread
    /// that made the environment, which is the probe's own (libtest runs each test on a thread
    /// of its own), so a controller another probe makes in parallel counts on that probe's
    /// thread. A process-wide counter was raised by both and the delta read one too many.
    static NEW_CONTROLLER_HIDES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// **The spare web controller's parent: a window that exists and is never shown**
/// (0.4.5 ticket 60; `docs/ARCHITECTURE.md` §6) — **the one `CreateWindowExW` in
/// product code**, and the door that kind of effect goes through.
///
/// A composition-hosted controller needs a parent `HWND` to be made under and to
/// hang its own popups off; the spare is made before any page asks for one, so its
/// parent cannot be a pane's window. `WS_POPUP` with `WS_EX_NOACTIVATE |
/// WS_EX_TOOLWINDOW`, 800 × 600, and never `ShowWindow`: it never appears, never
/// takes the foreground and has no taskbar button — spike 59's harness window,
/// promoted. Beside it, a [`Compositor`] of its own (a null rendering device, as
/// every window's), whose visual the spare's page composes into until a page's
/// window adopts the controller through `WebHost::rehost`.
///
/// **Dropping it destroys the window**, so the owner drops it only on a thread that
/// is still pumping: after a handoff moved the controller away, or after the spare's
/// browser has let go. An orderly stop leaves it to process exit instead (§7.35: an
/// `HWND` with the engine's child window under it cannot be destroyed by a thread
/// that has stopped pumping).
#[cfg(windows)]
pub struct SpareParent {
    hwnd: HWND,
    /// `Option` only so the compositor can be let go of before the window it is
    /// bound to is destroyed.
    compositor: Option<Compositor>,
}

#[cfg(windows)]
impl SpareParent {
    /// The window, as the rest of the program names windows.
    #[must_use]
    pub fn window(&self) -> NativeWindow {
        NativeWindow::from_hwnd(self.hwnd).expect("a window this door created")
    }

    /// The parent's own composition tree.
    #[must_use]
    pub fn compositor(&self) -> &Compositor {
        self.compositor
            .as_ref()
            .expect("the compositor lives as long as the parent")
    }

    /// Whether the window still exists — the VM smoke's `IsWindow` question.
    #[must_use]
    pub fn is_window(&self) -> bool {
        unsafe { windows::Win32::UI::WindowsAndMessaging::IsWindow(Some(self.hwnd)) }.as_bool()
    }
}

#[cfg(windows)]
impl Drop for SpareParent {
    fn drop(&mut self) {
        drop(self.compositor.take());
        crate::close_road::forget_own_window(self.window());
        let _ = unsafe { windows::Win32::UI::WindowsAndMessaging::DestroyWindow(self.hwnd) };
    }
}

#[cfg(windows)]
unsafe extern "system" fn spare_parent_procedure(
    hwnd: HWND,
    message: u32,
    w: windows::Win32::Foundation::WPARAM,
    l: windows::Win32::Foundation::LPARAM,
) -> windows::Win32::Foundation::LRESULT {
    unsafe { windows::Win32::UI::WindowsAndMessaging::DefWindowProcW(hwnd, message, w, l) }
}

/// **Make the spare's parent** (0.4.5 ticket 60) — see [`SpareParent`]. `Ok(None)`
/// on a platform whose engine is made on the spot; on Windows a window and a
/// compositor, or the error that refused them.
///
/// **Under the `CompositorBirth` door**: the token is the one its compositor is built with.
#[cfg(windows)]
pub fn spare_parent(
    token: WaitToken<'_, doors::CompositorBirth>,
) -> Result<Option<SpareParent>, String> {
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, GetSystemMetrics, RegisterClassW, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN,
        WNDCLASSW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP,
    };
    let class = HSTRING::from("FolioSpareWebParent");
    let wnd = WNDCLASSW {
        lpfnWndProc: Some(spare_parent_procedure),
        lpszClassName: PCWSTR(class.as_ptr()),
        ..Default::default()
    };
    // Registered once per process; the second registration answers zero and the
    // class from the first is the one used. There is only ever one spare.
    unsafe { RegisterClassW(&wnd) };
    let title = HSTRING::new();
    // A hidden parent is not enough: WebView2 owns a separate top-level runtime window, and its
    // default-visible controller used to put that window at the parent's screen coordinates even
    // though this HWND was never shown. Stand one whole parent rectangle beyond the virtual
    // screen's top-left edge as a second boundary behind the controller's visibility invariant.
    let (x, y) = unsafe {
        (
            GetSystemMetrics(SM_XVIRTUALSCREEN).saturating_sub(801),
            GetSystemMetrics(SM_YVIRTUALSCREEN).saturating_sub(601),
        )
    };
    let hwnd = unsafe {
        CreateWindowExW(
            WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
            PCWSTR(class.as_ptr()),
            PCWSTR(title.as_ptr()),
            WS_POPUP,
            x,
            y,
            800,
            600,
            None,
            None,
            None,
            None,
        )
    }
    .map_err(|error| failure("CreateWindowExW(spare parent)", &error))?;
    let window = NativeWindow::from_hwnd(hwnd)
        .ok_or_else(|| String::from("CreateWindowExW(spare parent) answered no window"))?;
    // **Folio's own, to the close witness** (0.4.10 plan row 103, review N2): an unowned top-level
    // window of the window thread with no `CloseRequested`, which `DefWindowProc` destroys on a
    // `WM_CLOSE` (plan row 41); a close to it says so as reaching Folio's spare.
    crate::close_road::name_own_window(window, "spare web parent");
    let mut parent = SpareParent {
        hwnd,
        compositor: None,
    };
    parent.compositor = Some(Compositor::new(token, window)?);
    Ok(Some(parent))
}

/// **Ask for Folio's own web environment before any page does** — the
/// warm-up's door (0.4.5 ticket 54, D-64).
///
/// The same creation call a page's [`WebHost::request_environment`] makes for
/// Folio's own profile, with the same [`environment_options`], on the same
/// (window) thread: WebView2 refuses an environment used from any thread but the
/// one that created it (`0x802A000C`, ticket 43). Made only when nobody has asked
/// yet; otherwise nothing is done and `answered` is dropped. Returns at once — the
/// answer arrives through `answered`, on a later turn of the message pump or
/// before this returns, as the loader chooses. A page that asks while this call is
/// in flight waits for it rather than making a second one.
#[cfg(windows)]
pub fn warm_web_environment(
    folder: &Path,
    answered: EnvironmentAnswer,
) -> Result<WebWarmUp, String> {
    let request = EnvironmentRequest::own(folder.to_path_buf());
    admitted_from_outside(&request)?;
    let asked = ENVIRONMENTS
        .with(|cell| cell.borrow_mut().map.warm(&request, answered))
        .map_err(|refusal| refusal.to_string())?;
    match asked {
        MapAsk::AlreadyAsked => Ok(WebWarmUp::AlreadyAsked),
        MapAsk::Answer(answer) => {
            answer(None);
            Ok(WebWarmUp::Asked)
        }
        MapAsk::Joined | MapAsk::AfterOutstanding => Ok(WebWarmUp::Asked),
        MapAsk::Create(ticket) => make_now(&request, &ticket).map(|()| WebWarmUp::Asked),
    }
}

/// **What the outside of Folio refuses before anything is asked** (BMI §3): an
/// environment is never created while WebView2's override variables may still be
/// in the process, and the registry's policies refuse a Blank or named profile
/// they would defeat (the owner's packet Q4). Folio's own profile reads no policy:
/// none of them refuses it.
#[cfg(windows)]
fn admitted_from_outside(request: &EnvironmentRequest) -> Result<(), String> {
    if !crate::webview2_overrides_cleared() {
        return Err(EnvironmentRefusal::OverridesNotCleared.to_string());
    }
    if *request.profile() != BrowserProfile::Own {
        let findings = crate::read_webview2_policies();
        if let Some(refusal) = findings.refusal_for(request) {
            return Err(EnvironmentRefusal::Policy(refusal).to_string());
        }
        // A runtime or channel policy refuses nothing by itself: the runtime it picks
        // is checked once the environment exists (`runtime_floor_held`). It is said.
        for (policy, root) in findings.reported() {
            crate::stderr_road::say(format!(
                "web: {}: a WebView2 policy is set ({policy:?}, {root:?})",
                request.profile()
            ));
        }
    }
    Ok(())
}

/// **Do what the map said**, outside its borrow: the creation call can answer
/// before it returns, and the answer writes the map. `wake` is the asker's, for a
/// Blank profile's keeper to call when it has something to say.
#[cfg(windows)]
fn carry_out(
    request: &EnvironmentRequest,
    asked: MapAsk,
    wake: std::sync::Arc<dyn Fn() + Send + Sync>,
) -> Result<(), String> {
    match asked {
        MapAsk::Answer(answer) => {
            answer(None);
            Ok(())
        }
        MapAsk::Joined | MapAsk::AfterOutstanding | MapAsk::AlreadyAsked => Ok(()),
        MapAsk::Create(ticket) => match (request.profile(), request.record()) {
            (BrowserProfile::Blank(id), Some(record)) => {
                begin_blank(request, id, record, ticket, wake)
            }
            _ => make_now(request, &ticket),
        },
    }
}

/// **The creation call, made where the asker stands**: a refusal where it stands is
/// the asker's to report, unless a completion already answered during the call.
#[cfg(windows)]
fn make_now(request: &EnvironmentRequest, ticket: &EnvironmentTicket) -> Result<(), String> {
    match create_environment(request, ticket) {
        Ok(()) => Ok(()),
        Err(error) if ENVIRONMENTS.with(|cell| cell.borrow_mut().map.refused(ticket)) => Err(error),
        Err(_) => Ok(()),
    }
}

/// **The creation call, made on a later turn** — a Blank profile's, once its
/// record is written, or one owed to asks held behind an earlier call. Nobody
/// stands waiting on its return, so a refusal is its completion: everybody
/// waiting hears it.
#[cfg(windows)]
fn make_later(request: &EnvironmentRequest, ticket: &EnvironmentTicket) {
    if let Err(error) = create_environment(request, ticket) {
        environment_arrived(request, ticket, Err(error));
    }
}

/// **A Blank profile's creation**: its keeper is started and writes the cleanup
/// record first; the creation call is made when the record is on disk
/// ([`pump_web_environments`]). A retry within the same entry, the record
/// already written, is made at once.
#[cfg(windows)]
fn begin_blank(
    request: &EnvironmentRequest,
    id: &str,
    record: &Path,
    ticket: EnvironmentTicket,
    wake: std::sync::Arc<dyn Fn() + Send + Sync>,
) -> Result<(), String> {
    let written = ENVIRONMENTS.with(|cell| {
        let mut environments = cell.borrow_mut();
        let owner = environments
            .blanks
            .get_mut(request.profile())
            .filter(|owner| owner.entry == ticket.entry)?;
        if owner.record_written {
            Some(true)
        } else {
            owner.pending = Some(ticket.clone());
            Some(false)
        }
    });
    match written {
        Some(true) => {
            make_later(request, &ticket);
            return Ok(());
        }
        Some(false) => return Ok(()),
        None => {}
    }
    let started = start_keeper(request, id, record, &ticket, wake);
    if let Err(error) = &started {
        // Nothing was made and no keeper runs: the ask fails where it stands, and the
        // entry, which owes no folder, goes.
        let _ = ENVIRONMENTS.with(|cell| cell.borrow_mut().map.refused(&ticket));
        erase_blank(request.profile(), ticket.entry);
        return Err(error.clone());
    }
    started
}

#[cfg(windows)]
fn start_keeper(
    request: &EnvironmentRequest,
    id: &str,
    record_path: &Path,
    ticket: &EnvironmentTicket,
    wake: std::sync::Arc<dyn Fn() + Send + Sync>,
) -> Result<(), String> {
    let asked_at = crate::file_time_now();
    let job = crate::KeeperJob {
        record: crate::BlankRecord {
            id: id.to_owned(),
            folder: request.folder().to_path_buf(),
            folio: crate::this_instance()?,
            browser: None,
        },
        record_path: record_path.to_path_buf(),
        endpoint: request.endpoint(),
        beside: ENVIRONMENTS.with(|cell| cell.borrow().map.folders_beside(request.profile())),
    };
    let (reports_to, reports) = std::sync::mpsc::channel();
    let keeper = crate::spawn_keeper(job, reports_to, wake)?;
    ENVIRONMENTS.with(|cell| {
        cell.borrow_mut().blanks.insert(
            request.profile().clone(),
            BlankOwner {
                entry: ticket.entry,
                keeper,
                reports,
                asked_at,
                record_written: false,
                pending: Some(ticket.clone()),
                identified_for: None,
                downloads_inside: None,
                identity: None,
                endpoint: None,
                closing: false,
                listeners: Vec::new(),
            },
        );
    });
    Ok(())
}

/// **A creation call completed** (or was refused on a later turn): the effective
/// folder is checked, the map adopts or refuses, a Blank environment gets its
/// owner's own exit subscription, everybody waiting hears, and a creation owed to
/// asks held behind an earlier call is made.
#[cfg(windows)]
fn environment_arrived(
    request: &EnvironmentRequest,
    ticket: &EnvironmentTicket,
    result: Result<ICoreWebView2Environment, String>,
) {
    let profile = request.profile();
    // The owner's exit watch goes on **before** the environment is adopted, and an
    // environment it cannot be put on is a failed creation (Codex review of the
    // branch, items 6 and 7): its browser's exit would never be heard.
    let watched = result
        .and_then(|environment| effective_folder_held(request, environment))
        .and_then(|environment| runtime_floor_held(request, environment))
        .and_then(|environment| watch_exits(&environment).map(|watch| (environment, watch)));
    let (result, watch) = match watched {
        Ok((environment, watch)) => (Ok(environment), Some(watch)),
        Err(error) => (Err(error), None),
    };
    let arrival = ENVIRONMENTS.with(|cell| cell.borrow_mut().map.arrived(ticket, result));
    if let Some((id, watch)) = watch {
        if let Some(lifetime) = arrival.lifetime {
            ENVIRONMENTS.with(|cell| {
                cell.borrow_mut()
                    .watches
                    .adopt(id, profile, ticket.entry, lifetime, watch);
            });
            settle_watches();
        } else {
            unwatch(watch);
        }
    }
    if profile.is_blank()
        && arrival.lifetime.is_none()
        && arrival.error.is_some()
        && !tell_keeper(profile, ticket.entry, crate::KeeperCommand::Exited)
    {
        // A failed creation leaves no browser (S-1): the keeper deletes the folder and
        // the record; with no keeper to hear it, the entry goes now.
        erase_blank(profile, ticket.entry);
    }
    for answer in arrival.waiting {
        answer(arrival.error.clone());
    }
    if let Some(retry) = arrival.retry {
        make_later(request, &retry);
    }
}

/// **The environment's effective user data folder is the one Folio passed** (BMI
/// §3): a profile of its own whose folder a policy moved is refused. Folio's own
/// profile is not checked: no policy refuses it.
#[cfg(windows)]
fn effective_folder_held(
    request: &EnvironmentRequest,
    environment: ICoreWebView2Environment,
) -> Result<ICoreWebView2Environment, String> {
    if *request.profile() == BrowserProfile::Own {
        return Ok(environment);
    }
    let environment7: ICoreWebView2Environment7 = environment
        .cast()
        .map_err(|error| failure("ICoreWebView2Environment7", &error))?;
    let effective = read_string(|out| unsafe { environment7.UserDataFolder(out) });
    match crate::effective_folder_refusal(request.folder(), Path::new(&effective)) {
        Some(refusal) => Err(EnvironmentRefusal::Policy(refusal).to_string()),
        None => Ok(environment),
    }
}

/// **An agent's Blank browser runs on a runtime rule A was measured on** (Codex
/// review of the branch, item 10): the environment's own version, which a policy
/// may have pinned, at or above [`crate::BLANK_RUNTIME_FLOOR`]. Other profiles are
/// not checked: they carry no endpoint and no rule.
#[cfg(windows)]
fn runtime_floor_held(
    request: &EnvironmentRequest,
    environment: ICoreWebView2Environment,
) -> Result<ICoreWebView2Environment, String> {
    if !request.endpoint() {
        return Ok(environment);
    }
    let version = read_string(|out| unsafe { environment.BrowserVersionString(out) });
    if crate::runtime_meets_floor(&version, crate::BLANK_RUNTIME_FLOOR) {
        Ok(environment)
    } else {
        Err(format!(
            "the WebView2 runtime {version} is older than {}, the oldest an agent's Blank \
             browser is opened on",
            crate::BLANK_RUNTIME_FLOOR
                .map(|part| part.to_string())
                .join(".")
        ))
    }
}

/// **Put the owner's own `BrowserProcessExited` and `NewBrowserVersionAvailable` on
/// `environment`** — the only handlers of those events it will carry (ticket 6b):
/// heard even after the last pane has gone (Codex review of the branch, item 7),
/// and told to the panes on it. Answers the watch's own number — which the
/// subscriptions carry, so what they hear is told to the profile, entry and
/// environment it is held for once adopted ([`crate::ExitWatches`]) — and the
/// watch. A version subscription that cannot be made takes the exit's off again.
#[cfg(windows)]
fn watch_exits(environment: &ICoreWebView2Environment) -> Result<(u64, ExitWatch), String> {
    let environment5: ICoreWebView2Environment5 = environment
        .cast()
        .map_err(|error| failure("ICoreWebView2Environment5", &error))?;
    let id = ENVIRONMENTS.with(|cell| cell.borrow_mut().watches.mint());
    let mut exit_token = 0i64;
    unsafe {
        environment5.add_BrowserProcessExited(
            &BrowserProcessExitedEventHandler::create(Box::new(move |_, args| {
                let kind = args
                    .map(|args| {
                        read::<COREWEBVIEW2_BROWSER_PROCESS_EXIT_KIND>(|out| {
                            args.BrowserProcessExitKind(out)
                        })
                        .0
                    })
                    .unwrap_or(-1);
                exit_heard(id, kind);
                Ok(())
            })),
            &mut exit_token,
        )
    }
    .map_err(|error| failure("add_BrowserProcessExited", &error))?;
    let mut version_token = 0i64;
    let version = unsafe {
        environment.add_NewBrowserVersionAvailable(
            &NewBrowserVersionAvailableEventHandler::create(Box::new(move |_, _| {
                version_heard(id);
                Ok(())
            })),
            &mut version_token,
        )
    };
    if let Err(error) = version {
        let _ = unsafe { environment5.remove_BrowserProcessExited(exit_token) };
        return Err(failure("add_NewBrowserVersionAvailable", &error));
    }
    Ok((
        id,
        ExitWatch {
            environment: environment.clone(),
            exit_token,
            version_token,
        },
    ))
}

/// **The live panes watch `id` tells**, the dead ones dropped from it.
#[cfg(windows)]
fn panes_told_by(id: u64) -> Vec<PageEvents> {
    ENVIRONMENTS.with(|cell| {
        let mut environments = cell.borrow_mut();
        environments
            .watches
            .drop_pane_listener(id, |listener| listener.0.strong_count() == 0);
        environments
            .watches
            .pane_listeners(id)
            .iter()
            .filter_map(|(host, epoch)| {
                host.upgrade().map(|host_shared| PageEvents {
                    host_shared,
                    epoch: *epoch,
                })
            })
            .collect()
    })
}

/// **The owner's watch `id` heard its browser exit, of `kind`**: told to the
/// profile, entry and environment lifetime it was put on, then to every pane on
/// that environment as [`WebEvent::BrowserProcessExited`]; a retiring watch, its
/// work done, is taken off.
#[cfg(windows)]
fn exit_heard(id: u64, kind: i32) {
    let panes = panes_told_by(id);
    let Some((profile, entry, lifetime, done)) =
        ENVIRONMENTS.with(|cell| cell.borrow_mut().watches.heard(id))
    else {
        return;
    };
    if let Some(watch) = done {
        unwatch(watch);
    }
    browser_exited(&profile, entry, Some(lifetime));
    for pane in panes {
        pane.queue_page_event(WebEvent::BrowserProcessExited { kind });
    }
}

/// **The owner's watch `id` heard of a newer runtime**: told to every pane on its
/// environment as [`WebEvent::NewBrowserVersionAvailable`].
#[cfg(windows)]
fn version_heard(id: u64) {
    for pane in panes_told_by(id) {
        pane.queue_page_event(WebEvent::NewBrowserVersionAvailable);
    }
}

/// **The options the process-wide environment is created with: the runtime's
/// defaults, and the system's overlay scrollbars** (0.4.5 ticket 40; owner ruling
/// 2026-09-23: the engine's setting, never page CSS).
///
/// A web pane drew Chromium's classic 17 px scrollbars beside Folio's own thin
/// ones. The scrollbar belongs to the page, so a page that styles its own keeps
/// it; what changes is the engine's default, through WebView2's documented
/// `ScrollBarStyle` (`ICoreWebView2EnvironmentOptions8`,
/// `COREWEBVIEW2_SCROLLBAR_STYLE_FLUENT_OVERLAY`: Windows 11's thin bar that
/// fades while nothing scrolls). No browser command line is written for it.
///
/// **Which runtime reads it is the runtime's question.** This options object is
/// this process's own (`webview2-com` implements every options interface on it),
/// and the runtime is the side that asks: a runtime from 125.0.2535.41 on asks
/// for `ICoreWebView2EnvironmentOptions8` and reads the style, an older one never
/// asks and draws the classic bars. Either way nothing fails.
///
/// **And, for an agent's Blank profile alone, its debugging endpoint** (0.5.0
/// ticket 6, BMI §3): the one browser argument [`EnvironmentRequest::browser_arguments`]
/// answers, the port chosen by the browser. Every other profile writes none.
#[cfg(windows)]
fn environment_options(request: &EnvironmentRequest) -> ICoreWebView2EnvironmentOptions {
    let options = CoreWebView2EnvironmentOptions::default();
    // The object is not yet shared with anybody, which is the whole of what the
    // setters' `unsafe` asks.
    unsafe { options.set_scroll_bar_style(COREWEBVIEW2_SCROLLBAR_STYLE_FLUENT_OVERLAY) };
    if let Some(arguments) = request.browser_arguments() {
        unsafe { options.set_additional_browser_arguments(arguments.to_owned()) };
    }
    options.into()
}

/// **The one `CreateCoreWebView2EnvironmentWithOptions` in this program**, for
/// one profile's request and the map's `ticket`. Its completion is
/// [`environment_arrived`]; a call refused where it stands answers its error, and
/// the caller decides who hears it ([`make_now`], [`make_later`]).
#[cfg(windows)]
fn create_environment(
    request: &EnvironmentRequest,
    ticket: &EnvironmentTicket,
) -> Result<(), String> {
    let (asked, arriving) = (request.clone(), ticket.clone());
    let handler =
        CreateCoreWebView2EnvironmentCompletedHandler::create(Box::new(move |result, created| {
            let result = match (result, created) {
                (Ok(()), Some(environment)) => Ok(environment),
                (Ok(()), None) => Err(String::from(
                    "the environment callback delivered no environment",
                )),
                (Err(error), _) => Err(failure("CreateCoreWebView2Environment", &error)),
            };
            environment_arrived(&asked, &arriving, result);
            Ok(())
        }));
    let folder = HSTRING::from(request.folder().as_os_str());
    // **One browser argument, and it is about a gesture this host already
    // has** (user ruling 2026-08-27, route A; `docs/DESIGN.md` §7.23 ⑩).
    //
    // Chromium's desktop default is `document-user-activation-required`: a
    // page may not start audible playback until somebody has interacted with
    // *it*. Measured on this build, that is exactly what happened — the
    // player shell came up with the engine's own controls and the recording
    // paused on its first frame, because the press that asked for it landed
    // on **this window's** play button and a page cannot see a press its
    // host received. A reader who has already said "play" being asked to say
    // it again, in a second control they did not know was there, is the
    // gesture arriving nowhere.
    //
    // **What this widens, exactly.** The policy governs pages this window
    // opens, which are local files a reader chose out of the files column
    // and the shells this process wrote itself; there is no third party
    // here, no ad frame and no site that arrived by itself. It is a
    // *policy*, not a capability: nothing that could not already play can
    // play, and the four switches that matter — no message bridge, no host
    // objects, no default context menus, every download cancelled — are
    // untouched, as is the navigation gate every URL still passes.
    //
    // Written as `AdditionalBrowserArguments` and not as a per-page setting
    // because the runtime has no per-page spelling of it: it is a command
    // line to the browser process, and the browser process is made once.
    // **And it writes none** (route B slice ②, 2026-08-28; `docs/DESIGN.md`
    // §7.44 ④). The one argument that was ever here was Chromium's
    // `autoplay-policy` switch, set to `no-user-gesture-required` — spelled
    // in pieces because the pin that keeps it gone reads this whole file and
    // a sentence about a retired flag must not look like the flag — and it
    // existed for one reason: a shell page this window wrote carried a
    // self-starting player, and
    // Chromium's policy would not start it because the gesture that asked
    // for it happened on a button the page could not see. There is no shell
    // page any more — a recording is decoded by Media Foundation and drawn
    // on this window's own glass — so the argument has nothing left to
    // permit, and a command line kept "in case" is a command line nobody
    // re-reads.
    //
    // The overlay scrollbars (0.4.5 ticket 40) are an option on the
    // environment, not an argument: see [`environment_options`]. **The one
    // argument written since 0.5.0 is an agent's Blank profile's debugging
    // endpoint, and nobody else's** (ticket 6): the same function, read off the
    // request.
    let options = environment_options(request);
    let made = unsafe {
        CreateCoreWebView2EnvironmentWithOptions(
            PCWSTR::null(),
            PCWSTR(folder.as_ptr()),
            Some(&options),
            &handler,
        )
    };
    made.map_err(|error| failure("CreateCoreWebView2EnvironmentWithOptions", &error))
}

/// The runtime's version, asked of the loader rather than of the registry.
///
/// The registry lies and the API does not: gate 7 removed the runtime and the
/// `HKLM\WOW6432Node` key went on reporting a version that was no longer
/// installed, while this call failed with `0x80070002` in 0 ms.
#[cfg(windows)]
pub fn webview2_runtime_version() -> Result<String, String> {
    let mut version = PWSTR::null();
    let answer =
        unsafe { GetAvailableCoreWebView2BrowserVersionString(PCWSTR::null(), &mut version) };
    // The loader allocated the string with `CoTaskMemAlloc`, and `take_pwstr`
    // is the matching free.
    match answer {
        Ok(()) if !version.is_null() => Ok(take_pwstr(version)),
        Ok(()) => Err(String::from(
            "GetAvailableCoreWebView2BrowserVersionString returned S_OK with no version",
        )),
        Err(error) => Err(failure(
            "GetAvailableCoreWebView2BrowserVersionString",
            &error,
        )),
    }
}

// ── Rehosting: one live page, from one window to another ───────────────────

/// One step of the parent-window handoff.
///
/// The nine are the contract `plan.md`'s v3 增补 F1a fixes, spelled out so the
/// order can be held by a test and so a failure can say *where* rather than
/// only *that* — which is the difference between compensating and guessing.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RehostStep {
    /// `SetIsVisible(false)`. A page that stayed on the glass through the
    /// handoff would be composed, for at least one frame, into a visual whose
    /// window it has already left.
    Hide,
    /// `SetRootVisualTarget(nullptr)` — the engine lets go of the source
    /// window's visual **before** it is told about another window.
    ClearRootVisualTarget,
    /// The source `IDCompositionDevice::Commit` that publishes the release.
    CommitSource,
    /// `put_ParentWindow(new_hwnd)`.
    ParentWindow,
    /// `SetRootVisualTarget(target seat's visual)`.
    SetRootVisualTarget,
    /// The target `IDCompositionDevice::Commit` that publishes the attachment.
    CommitTarget,
    /// `SetBounds` for the seat's size in the window it has arrived in.
    Bounds,
    /// `SetIsVisible` for what the target window wants shown.
    Presence,
    /// `NotifyParentWindowPositionChanged` — the engine's own popups, tooltips
    /// and IME candidate window are placed off the parent's screen position,
    /// and nothing else tells it that position changed.
    NotifyPosition,
}

/// One switch this host decides for the engine rather than inheriting.
///
/// The names are the engine's own — [`WebSetting::api`] gives back the exact
/// method, which is what a failure has to name.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WebSetting {
    /// `ICoreWebView2Settings::IsWebMessageEnabled` — the page's way out to the
    /// host.
    WebMessage,
    /// `ICoreWebView2Settings::AreHostObjectsAllowed` — the host's way in to the
    /// page.
    HostObjects,
    /// `ICoreWebView2Settings::IsStatusBarEnabled`.
    StatusBar,
    /// `ICoreWebView2Settings::AreDevToolsEnabled`.
    DevTools,
    /// `ICoreWebView2Settings::AreDefaultContextMenusEnabled`.
    DefaultContextMenus,
    /// `ICoreWebView2Settings4::IsGeneralAutofillEnabled` — form data saved into
    /// the profile directory.
    GeneralAutofill,
    /// `ICoreWebView2Settings4::IsPasswordAutosaveEnabled` — passwords saved into
    /// the profile directory.
    PasswordAutosave,
    /// `ICoreWebView2Settings::IsScriptEnabled` — whether the page runs its own
    /// script at all.
    Script,
    /// `ICoreWebView2Settings::AreDefaultScriptDialogsEnabled` — the engine's
    /// own modal `alert`, `confirm` and `prompt` windows.
    DefaultScriptDialogs,
}

/// **What a switch that could not be set costs**, which is the only thing that
/// decides what happens next (R2-16).
///
/// Written per row rather than "all or nothing", because the seven were not all
/// the same kind of decision and a single cast in front of the loop said they
/// were: a runtime too old to answer one of them applied none, so a preference
/// nobody would miss took the page's way out to the host down with it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WebSettingRule {
    /// The seat has no engine without it. Installing fails and the seat wears
    /// the card that says the engine did not start.
    Required,
    /// The seat may still browse, but it will not open a local file: a document
    /// off somebody's own disk is the case this switch was the guard for.
    Guard,
    /// A decision this host makes and would rather have, worth saying out loud
    /// when a build cannot take it and not worth refusing a page over.
    Preference,
}

impl WebSetting {
    /// The engine method this switch is set through, for the failure that names
    /// it.
    #[must_use]
    pub const fn api(self) -> &'static str {
        match self {
            Self::WebMessage => "SetIsWebMessageEnabled",
            Self::HostObjects => "SetAreHostObjectsAllowed",
            Self::StatusBar => "SetIsStatusBarEnabled",
            Self::DevTools => "SetAreDevToolsEnabled",
            Self::DefaultContextMenus => "SetAreDefaultContextMenusEnabled",
            Self::GeneralAutofill => "SetIsGeneralAutofillEnabled",
            Self::PasswordAutosave => "SetIsPasswordAutosaveEnabled",
            Self::Script => "SetIsScriptEnabled",
            Self::DefaultScriptDialogs => "SetAreDefaultScriptDialogsEnabled",
        }
    }

    /// **The lowest interface that carries this switch** (R2-16).
    ///
    /// The one fact that decides which runtimes can be told this, and it used
    /// to be nobody's: the loop was written inside a single
    /// `ICoreWebView2Settings4` cast, so the two switches that genuinely need
    /// that interface made the five that do not unreachable on any build
    /// without it.
    #[must_use]
    pub const fn interface(self) -> &'static str {
        match self {
            Self::WebMessage
            | Self::HostObjects
            | Self::StatusBar
            | Self::DevTools
            | Self::DefaultContextMenus
            | Self::Script
            | Self::DefaultScriptDialogs => "ICoreWebView2Settings",
            Self::GeneralAutofill | Self::PasswordAutosave => "ICoreWebView2Settings4",
        }
    }

    /// What a build that cannot take this switch costs the reader.
    #[must_use]
    pub const fn rule(self) -> WebSettingRule {
        match self {
            // The page's way out to the host and the host's way in to the page.
            // A seat that cannot shut both is not a seat this window offers.
            Self::WebMessage | Self::HostObjects => WebSettingRule::Required,
            // Both file what a person typed into a profile directory on disk
            // that outlives the window. There is no page worth that.
            Self::GeneralAutofill | Self::PasswordAutosave => WebSettingRule::Required,
            // The guard the dialog handler stands behind: with the engine's own
            // dialogs still on, a page answers for its own modality and can sit
            // on the seat with them.
            Self::DefaultScriptDialogs => WebSettingRule::Guard,
            Self::StatusBar | Self::DevTools | Self::DefaultContextMenus | Self::Script => {
                WebSettingRule::Preference
            }
        }
    }
}

/// **Every engine switch this host decides, and the value it decides on.**
/// [`WebHost::configure`] walks exactly this.
///
/// A table rather than a run of calls, because the thing that has to be right is
/// the **set**. Each row is a value WebView2 has a default for, and every default
/// this host does not overrule is a decision made by nobody — which is exactly
/// how two autofill switches came to be on in a shipped build (release audit
/// 2026-08-27, Codex 漏 10). So the set is a value a test can hold, and a switch
/// added to the engine's API arrives here as a row somebody had to type on
/// purpose.
///
/// The order is the order they are set in, and nothing depends on it.
pub const WEB_SETTINGS: [(WebSetting, bool); 9] = [
    // Slice ① hosts a page and offers it nothing. The bridge, the status bar and
    // the developer tools are all slice ②'s and slice ④'s to decide about.
    (WebSetting::WebMessage, false),
    // **The other half of the bridge** (W2 slice 5, plan section 3's controlled
    // file entry). `IsWebMessageEnabled` closes the page's way *out*; this closes
    // the host's way *in*. Both are off for the same sentence: a local page
    // opened out of the files column is read, and nothing in this product offers
    // it an object, a method or a channel. Neither is conditional on where the
    // page came from, because a switch that is only thrown for `file:` pages is a
    // switch somebody has to remember to throw.
    (WebSetting::HostObjects, false),
    (WebSetting::StatusBar, false),
    // **On since slice ④**, which is what a verb for it means: the head carries a
    // `Developer tools` tool and `F12` is a row of the shortcut table, and
    // neither can do anything against a controller that has the tools switched
    // off. The window keeps the key — `webhost::claimable_chords` claims `F12`
    // while a page has the focus — so the engine's own accelerator never reaches
    // the page and there is still one door.
    (WebSetting::DevTools, true),
    (WebSetting::DefaultContextMenus, false),
    // **Off, and the reason is the profile.** WebView2 defaults general autofill
    // on, and this host runs a *persistent* user-data folder —
    // `%LOCALAPPDATA%\Folio\WebView2`, `bt_app::webhost::user_data_folder` — so a
    // default left alone would file names, addresses, phone numbers and card
    // details typed into a previewed page into a profile directory on disk that
    // outlives the window, the session and the reason the page was open. A
    // terminal that shows a page is not a browser somebody chose to trust with
    // that, and the preview has no verb for reviewing or clearing it. Off is the
    // only value this host can honestly ship.
    (WebSetting::GeneralAutofill, false),
    // **Off, and set rather than inherited.** Password autosave's default has
    // moved between runtime versions, and "whatever the engine on this machine
    // happens to think" is not a privacy answer a release note can print. The
    // same profile argument applies and applies harder: the one thing that must
    // never end up in a directory this product creates behind a preview pane is
    // somebody's password.
    (WebSetting::PasswordAutosave, false),
    // **On, and said rather than inherited** (R1-21). The seat is a browser as
    // well as a viewer — a dev server's page is script from top to bottom — so
    // this is not the switch that answers the dialog problem. It is here
    // because it was the one switch in this family nobody had decided: the
    // engine's default is on, this host wants it on, and a value that matches
    // the default by accident is a value that moves when the default does.
    (WebSetting::Script, true),
    // **Off, and this is the one that answers it** (R1-21). WebView2's default
    // is the browser's: `alert()` opens a modal window of the engine's own,
    // and a page in a loop opens another the moment it is dismissed — which is
    // a page holding a pane of this window shut. With this off the engine
    // raises `ScriptDialogOpening` instead and the host answers, which it does
    // without blocking anything: the dialog is dismissed and the seat's foot
    // says a message was turned away. See `WebEvent::ScriptDialogDismissed`.
    (WebSetting::DefaultScriptDialogs, false),
];

/// The handoff, in order. [`WebHost::rehost`] walks exactly this.
pub const REHOST_SEQUENCE: [RehostStep; 9] = [
    RehostStep::Hide,
    RehostStep::ClearRootVisualTarget,
    RehostStep::CommitSource,
    RehostStep::ParentWindow,
    RehostStep::SetRootVisualTarget,
    RehostStep::CommitTarget,
    RehostStep::Bounds,
    RehostStep::Presence,
    RehostStep::NotifyPosition,
];

/// What a half-finished handoff has to put back.
///
/// Four booleans and not a list of steps: the undo is not the sequence run
/// backwards — `CommitSource` and `CommitTarget` publish rather than change, and
/// putting a visual target back is one call whether it was cleared once or set
/// twice. What has to be restored is *state*, and there are exactly four pieces
/// of it.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct RehostCompensation {
    /// The controller's parent HWND has moved and must go back.
    pub parent_window: bool,
    /// The controller's root visual target is not the source seat's any more.
    pub root_visual_target: bool,
    /// The controller's bounds are the target window's and must go back.
    pub bounds: bool,
    /// The controller's visibility has been touched.
    pub presence: bool,
}

impl RehostCompensation {
    /// Nothing was changed, so nothing has to be put back — the source window
    /// still holds a page that never noticed the attempt.
    #[must_use]
    pub fn is_empty(self) -> bool {
        self == Self::default()
    }

    fn absorb(&mut self, other: Self) {
        self.parent_window |= other.parent_window;
        self.root_visual_target |= other.root_visual_target;
        self.bounds |= other.bounds;
        self.presence |= other.presence;
    }
}

impl RehostStep {
    /// What running this step changes, and therefore what a **later** step's
    /// failure owes the source window.
    fn changes(self) -> RehostCompensation {
        let mut changed = RehostCompensation::default();
        match self {
            Self::Hide | Self::Presence => changed.presence = true,
            Self::ClearRootVisualTarget | Self::SetRootVisualTarget => {
                changed.root_visual_target = true;
            }
            Self::ParentWindow => changed.parent_window = true,
            Self::Bounds => changed.bounds = true,
            // A commit publishes what the calls around it changed; it owns no
            // state of its own, and the compensation's own commits undo it.
            Self::CommitSource | Self::CommitTarget | Self::NotifyPosition => {}
        }
        changed
    }
}

/// What has to be put back when the handoff fails **at** `failed_at`.
///
/// Derived by folding [`RehostStep::changes`] over the steps that already ran,
/// rather than written out as a table: a table is a second copy of the sequence
/// and would be the thing that goes stale when a step moves.
#[must_use]
pub fn rehost_compensation(failed_at: RehostStep) -> RehostCompensation {
    let mut owed = RehostCompensation::default();
    for step in REHOST_SEQUENCE {
        if step == failed_at {
            break;
        }
        owed.absorb(step.changes());
    }
    owed
}

/// How one attempt to move a live page to another window ended.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum RehostOutcome {
    /// The page is on the target window, with everything it was holding.
    Moved,
    /// The handoff failed and the source window still has the page: either
    /// nothing had changed yet, or the compensation put back what had.
    ///
    /// The caller's model must **not** move — this is the branch that makes a
    /// failed tear-out a no-op rather than a lost page.
    KeptSource {
        failed_at: RehostStep,
        error: String,
        /// What the compensation actually had to undo. Empty means the failure
        /// came before anything was touched.
        compensation: RehostCompensation,
    },
    /// The handoff failed **and so did the compensation**. The controller has
    /// been closed, because a controller whose parent, target and bounds are in
    /// an unknown mixture of two windows is not a page anybody can be shown.
    ///
    /// The caller rebuilds from the last good URL — in the **target** window,
    /// which is where the person put it — and the page's in-document state is
    /// gone. This is the lossy branch, and it says so rather than claiming the
    /// source was left as it was.
    Lost {
        failed_at: RehostStep,
        error: String,
        compensation_error: String,
    },
}

/// One end of a rehost: which window, which page, and the compositor that owns
/// that window's visual tree.
pub struct RehostSide<'a> {
    pub compositor: &'a Compositor,
    pub page: PageVisual,
    pub window: NativeWindow,
}

/// Everything the undo needs, read **before** the handoff touches anything.
///
/// Read and not recomputed: the bounds and the visibility being put back are the
/// ones the page actually had, and asking the controller for them after the walk
/// has started would be asking a half-moved object about a state it is no longer
/// in.
#[cfg(windows)]
struct Restore<'a> {
    source: &'a Compositor,
    target: &'a Compositor,
    /// The window the page came from.
    hwnd: HWND,
    /// The source seat's visual, which is what the page goes back to rendering
    /// into.
    visual: IUnknown,
    bounds: RECT,
    visible: bool,
}

/// What the engine says about who owns this page's device scale.
///
/// Read rather than assumed, because the answer decides whose job the DPI is:
/// with `detects_monitor_scale_changes` on, the engine watches the monitor its
/// parent window is on and sets its own rasterization scale, and a host that
/// also wrote one would be the second writer of a single value.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WebDpiOwnership {
    /// `ICoreWebView2Controller3::ShouldDetectMonitorScaleChanges`.
    pub detects_monitor_scale_changes: bool,
    /// `ICoreWebView2Controller3::RasterizationScale`, as the engine has it now.
    pub rasterization_scale: f64,
    /// Whether `BoundsMode` is `USE_RAW_PIXELS` — i.e. whether the bounds this
    /// host sets are physical pixels, which is what makes the scale a question
    /// about rastering and not about layout.
    pub bounds_mode_is_raw_pixels: bool,
}

/// **Which colour scheme a page is told to prefer** — what `prefers-color-scheme` answers inside
/// it (0.4.4 ticket 09, owner's ruling 2026-09-21).
///
/// Two values and no third, because the question a host is asked is already answered: whether
/// the reader pinned one or follows Folio's theme is decided in `bt_app::webhost`, and what
/// reaches an engine is the answer. There is deliberately no "auto" here — an engine left on its
/// own default follows the operating system, which is exactly the disagreement with the window
/// this type exists to end.
///
/// **A preference, and nothing more.** Each engine is told this one fact and no other: a page
/// that has a dark style uses it, and a page that has none looks exactly as it did. Nothing in
/// either host forces a style on a page (`ForceDark`, injected CSS) — that would be changing a
/// page's content, which this product does not do.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WebColorScheme {
    Light,
    Dark,
}

// ── The host ───────────────────────────────────────────────────────────────

/// Everything a callback needs to reach: the queue it pushes onto, the chord
/// table it consults, the navigation gate it asks, and the nudge that gets the
/// event loop to come and read what it wrote.
#[cfg(windows)]
struct Shared {
    /// What the engine said, each event with the controller it came from: `None` for the
    /// answers to this host's asks for an environment and a controller, and for a Blank
    /// keeper's word — the caller's machine answers those by their generation — and the
    /// [`Self::epoch`] it was raised under for everything the handlers put on a controller
    /// and its environment said.
    events: RefCell<VecDeque<(Option<u64>, WebEvent)>>,
    /// **Which controller this host's page events are taken from** (Codex review of
    /// T-05-BROWSER-PROFILES, P2): raised by [`WebHost::close`], so whatever the controller
    /// before said — queued and not yet read, or said after it was closed — is never read as
    /// the next one's ([`PageEvents`]).
    epoch: std::cell::Cell<u64>,
    chords: RefCell<Vec<WebChord>>,
    /// The caller's navigation policy, asked synchronously inside
    /// `NavigationStarting` because `SetCancel` cannot be decided later.
    ///
    /// A boxed closure and not a function pointer: what the policy needs to know
    /// besides the URI — which target this pane minted for itself — is the
    /// caller's state, and the caller captures it. This crate never sees it.
    gate: Box<dyn Fn(&str) -> WebNavigationVerdict>,
    /// **The same caller's policy, asked about everything a document names**
    /// (R1-10) — a picture, a stylesheet, a script, a font, a frame.
    ///
    /// A second closure and not the first one reused, because the two questions
    /// have different answers and only one of them can be redirected: a
    /// navigation the policy rewrites is cancelled and started again, and a
    /// subresource has nobody to restart it. Both run synchronously inside
    /// their callback for `gate`'s reason — neither `SetCancel` nor
    /// `SetResponse` can be decided later.
    request_gate: Box<dyn Fn(&str) -> WebRequestVerdict>,
    /// The target of the rewrite currently in flight, if any.
    ///
    /// A cancel-and-renavigate raises `NavigationStarting` again for the new
    /// target, and a policy that rewrote a second time would loop. §3's
    /// normalisation is idempotent, so the second pass answers `Proceed` and
    /// this is only ever the belt: the same target is never rewritten twice in
    /// a row.
    rewriting_to: RefCell<Option<String>>,
    /// **Where the last navigation that went ahead is going** — the address of the
    /// last `NavigationStarting` not cancelled, redirects included, which is what
    /// [`serves_the_navigation`] matches a response against (T-PDF-CONTENT-TYPE).
    navigating_to: RefCell<Option<String>>,
    /// **This host's own navigations, numbered** (0.5.0 T-05-BROWSER-TOOLS): how many
    /// [`WebHost::navigate`] has asked, the ones asked whose `NavigationStarting` has not come yet
    /// (oldest first), and the engine's `NavigationId` each one that started took — so a
    /// completion says which navigation it completes ([`NavigationNumbers`]).
    numbers: NavigationNumbers,
    /// Shared, because a Blank profile's keeper wakes the window with the same nudge
    /// from its own thread (ticket 6).
    wake: std::sync::Arc<dyn Fn() + Send + Sync>,
}

/// **This host's own navigations and the engine's ids for them** (0.5.0 T-05-BROWSER-TOOLS; the
/// narrowed contract of 2026-12-06, as WebView2 does it).
///
/// `ICoreWebView2::Navigate` answers no id: the engine names a navigation first in its
/// `NavigationStarting`, and (measured on runtime 158, ticket 25's guest run) raises it **after**
/// the call returns, every time. A host navigation is therefore numbered by **the first main-frame
/// start after its call** — or by one raised inside the call, should the engine ever raise it
/// there. Nothing is matched by address, and `IsUserInitiated` is not read: the engine reports the
/// host's own call as user-initiated (measured on runtime 158), so it cannot tell the two apart. A
/// sub-frame's start never takes the number. The limit, accepted (the coordinator's ruling of
/// 2026-12-06): a navigation the page itself starts, or a person's click starts, in the instant
/// between the call and the engine's start is taken for the host's — `busy` keeps one agent
/// navigation in flight, and the host's `Navigate` cancels any page navigation then pending. A
/// redirect keeps its id; a rewrite's substitute takes the number of the navigation it replaces, by
/// the same rule. A number no start took is let go of when the controller closes ([`Self::abandon`]).
#[cfg(windows)]
#[derive(Default)]
struct NavigationNumbers {
    asked: std::cell::Cell<u64>,
    /// The number a `Navigate` call is being made for, until a start takes it or the call returns.
    issuing: std::cell::Cell<Option<Asked>>,
    /// The number whose call returned with no start inside it, until the next start that may be its.
    waiting: std::cell::Cell<Option<Asked>>,
    started: RefCell<VecDeque<(u64, u64)>>,
}

/// **One of the host's asks, by its number**, and whether its address differs from the page's
/// own only in its fragment (Codex's sixth review): the one kind of ask a move within the document
/// may answer.
#[cfg(windows)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Asked {
    number: u64,
    fragment_only: bool,
}

/// **Whether `target` differs from `current` only in its fragment** — the same origin, path and
/// query, and another fragment: an address the engine can reach without a new document.
#[cfg(windows)]
fn only_the_fragment_differs(current: &str, target: &str) -> bool {
    let base = |address: &str| address.split('#').next().unwrap_or_default().to_owned();
    target.contains('#') && target != current && base(target) == base(current)
}

/// **What kind of start the engine raised** — the only facts the numbering reads of it.
#[cfg(windows)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Start {
    /// The main frame's, whoever began it.
    MainFrame,
    /// A frame's inside the document.
    SubFrame,
}

#[cfg(windows)]
impl NavigationNumbers {
    /// The most started navigations remembered; the oldest go first.
    const STARTED_KEPT: usize = 64;

    /// A `Navigate` call about to be made — `fragment_only` when its address differs from the
    /// page's only in the fragment: its number, and the number still waiting that it displaces —
    /// said, never overwritten (Codex's fifth review, P2-a).
    fn ask(&self, fragment_only: bool) -> (u64, Option<u64>) {
        let number = self.asked.get() + 1;
        self.asked.set(number);
        let displaced = self.waiting.take().map(|asked| asked.number);
        self.issuing.set(Some(Asked {
            number,
            fragment_only,
        }));
        (number, displaced)
    }

    /// The call for `number`, a rewrite's substitute — another address, so never a fragment's
    /// move — about to be made.
    fn issuing_for(&self, number: u64) {
        self.issuing.set(Some(Asked {
            number,
            fragment_only: false,
        }));
    }

    /// The call returned: a number no start inside it took waits for the next start that may be its.
    fn returned(&self) {
        if let Some(asked) = self.issuing.take() {
            self.waiting.set(Some(asked));
        }
    }

    /// The call failed, or was never made: its number, which no start will take.
    fn call_failed(&self) -> Option<u64> {
        self.issuing.take().map(|asked| asked.number)
    }

    /// **The address changed within the document with no start**: the number waiting is the
    /// navigation that moved it **only when that ask was itself a fragment's move** (Codex's sixth
    /// review) — a new document's ask waiting for its start is never answered by the old page's
    /// own fragment change — and no later start takes it.
    fn within_document(&self) -> Option<u64> {
        for slot in [&self.issuing, &self.waiting] {
            if let Some(asked) = slot.get()
                && asked.fragment_only
            {
                slot.set(None);
                return Some(asked.number);
            }
        }
        None
    }

    /// The engine began navigation `id`: the host's number it carries, if any.
    fn started(&self, id: u64, start: Start) -> Option<u64> {
        if start == Start::SubFrame {
            return None;
        }
        let mut started = self.started.borrow_mut();
        if let Some((_, number)) = started.iter().find(|(known, _)| *known == id) {
            return Some(*number);
        }
        let number = self
            .issuing
            .take()
            .or_else(|| self.waiting.take())
            .map(|asked| asked.number)?;
        started.push_back((id, number));
        while started.len() > Self::STARTED_KEPT {
            started.pop_front();
        }
        Some(number)
    }

    /// The navigation `id`, replaced by a rewrite: its number, now its substitute's to take.
    fn handed_on(&self, id: u64) -> Option<u64> {
        let mut started = self.started.borrow_mut();
        let at = started.iter().position(|(known, _)| *known == id)?;
        started.remove(at).map(|(_, number)| number)
    }

    fn completed(&self, id: u64) -> Option<u64> {
        let mut started = self.started.borrow_mut();
        let at = started.iter().position(|(known, _)| *known == id)?;
        started.remove(at).map(|(_, number)| number)
    }

    /// The controller closed: a number no start took never will be (its caller is answered by the
    /// seat, which saw no start for it), and the engine's ids were that controller's — a later
    /// controller's id that happens to repeat one names nothing of this host's.
    fn abandon(&self) {
        self.issuing.set(None);
        self.waiting.set(None);
        self.started.borrow_mut().clear();
    }
}

#[cfg(windows)]
impl Shared {
    fn push(&self, event: WebEvent) {
        self.events.borrow_mut().push_back((None, event));
        (self.wake)();
    }
}

/// **A controller's way into its host's queue** (Codex review of T-05-BROWSER-PROFILES, P2):
/// the queue, and the epoch the controller's handlers were put on under. What it pushes after
/// the host moved to another epoch is dropped where it arrives: a page moved to another browser
/// profile, or a browser rebuilt, is never told what the controller before it said. It has no
/// road to the host's unstamped [`Shared::push`]: a handler reads the host's other fields through
/// `host_shared` by name.
#[cfg(windows)]
struct PageEvents {
    host_shared: Rc<Shared>,
    epoch: u64,
}

#[cfg(windows)]
impl PageEvents {
    /// **Whether this controller is still the host's**: an old controller's late callback touches
    /// nothing of the host's — not its queue, not its numbers (Codex's sixth review).
    fn current(&self) -> bool {
        self.host_shared.epoch.get() == self.epoch
    }

    /// **The host's numbers, for this controller's callback** — none for a controller the host
    /// has moved past, checked before any of them is touched.
    fn numbers(&self) -> Option<&NavigationNumbers> {
        self.current().then_some(&self.host_shared.numbers)
    }

    /// **The engine began navigation `id`**: the host's number it carries, if any.
    fn navigation_started(&self, id: u64, start: Start) -> Option<u64> {
        self.numbers()?.started(id, start)
    }

    /// **The engine completed navigation `id`**: the host's number it carries, if any.
    fn navigation_completed(&self, id: u64) -> Option<u64> {
        self.numbers()?.completed(id)
    }

    /// **The page's address changed** — `new_document` as the engine said it, `None` when its
    /// arguments or the getter gave no answer. A host navigation that raised no start is
    /// answered only on positive evidence that this was a move within the document, and only
    /// when the ask waiting was itself a fragment's move (Codex's sixth review).
    fn address_changed_to(&self, uri: String, new_document: Option<bool>) {
        if new_document == Some(false)
            && let Some(issued) = self.numbers().and_then(NavigationNumbers::within_document)
        {
            self.queue_page_event(WebEvent::NavigationWithinDocument {
                uri: uri.clone(),
                issued,
            });
        }
        self.queue_page_event(WebEvent::SourceChanged { uri });
    }

    /// **A rewrite replaced navigation `id` with a call to its substitute**: the number goes on to
    /// the substitute, or — the call failed, or there was no view to make it on — is said failed,
    /// never left waiting for a later start.
    fn rewrite_issued(&self, id: u64, substituted: Result<(), String>) {
        let Some(numbers) = self.numbers() else {
            return;
        };
        if let Some(number) = numbers.handed_on(id) {
            numbers.issuing_for(number);
        }
        match substituted {
            Ok(()) => numbers.returned(),
            Err(error) => {
                if let Some(issued) = numbers.call_failed() {
                    self.queue_page_event(WebEvent::NavigationFailed { issued, error });
                }
                *self.host_shared.rewriting_to.borrow_mut() = None;
            }
        }
    }

    fn queue_page_event(&self, event: WebEvent) {
        if !self.current() {
            return;
        }
        self.host_shared
            .events
            .borrow_mut()
            .push_back((Some(self.epoch), event));
        (self.host_shared.wake)();
    }
}

/// One web preview's engine.
///
/// Owns the controller and, through the process-wide cache, a share of the
/// environment. Everything it does is a step the caller's state machine told it
/// to take.
#[cfg(windows)]
pub struct WebHost {
    shared: Rc<Shared>,
    controller: Option<ICoreWebView2Controller>,
    composition: Option<ICoreWebView2CompositionController>,
    webview: Option<ICoreWebView2>,
    environment: Option<ICoreWebView2Environment>,
    /// Where the controller callback puts what it was handed, until [`WebHost::install`]
    /// comes for it.
    ///
    /// The callback cannot hand the controller back through the event, because
    /// [`WebEvent`] is plain data by design and a COM interface is not; and it
    /// cannot store it on `self`, because it does not have `self`. So it stores
    /// it here, and the state machine decides — from the generation the event
    /// carried — whether it is wanted.
    /// **The generation the slot was opened for, beside it** (R2-13).
    ///
    /// One slot and no generation was a slot that answered whoever asked. The
    /// callback cannot be cancelled, so a seat that was closed and asked again
    /// has two of them in flight, and an `install` for the second generation
    /// would take the first one's controller — a live browser pointed at a
    /// window that had already let go of it. The generation is asked for by
    /// name now, and a slot that does not carry it is not adopted.
    ///
    /// **And the calls nobody will come for, until they answer** (0.4.5 ticket 60): a slot this
    /// host lets go of is kept as an orphan, and the controller it delivers is closed rather than
    /// dropped — see [`ControllerSlots`].
    controllers: ControllerSlots<ICoreWebView2CompositionController>,
    /// **The owner's watch this host listens to** for the environment's two events
    /// (R2-10; ticket 6b).
    ///
    /// A host puts no handler of its own on the environment: on runtime 158 taking
    /// one off silences the event for every handler there (the module's *One
    /// subscription per environment event*). It joins the owner's watch on the
    /// environment it was adopted on instead, weakly, and leaves it in its close —
    /// so a closed host is neither kept alive by the environment nor told anything
    /// more, and the number names the watch even after the cached environment has
    /// moved on.
    environment_events: Option<u64>,
    /// Whether the find session's two counter events have been attached.
    ///
    /// `ICoreWebView2::Find` hands back the same session object every time, so
    /// subscribing on each call would stack a fresh handler per keystroke and
    /// report one count several times over. A `Cell` and not a plain `bool`
    /// because the attaching happens behind `&self`, as every other verb here
    /// does.
    ///
    /// **Cleared on close** ([`CloseStep::FindLatch`], R2-24). The session
    /// belongs to the controller, so a rebuilt seat has a new one with nothing
    /// subscribed to it — and a latch left standing said otherwise, which is a
    /// search capsule whose match count stopped moving for the rest of the
    /// session.
    find_attached: std::cell::Cell<bool>,
    /// **Folio's isolated world for the page's document** (0.5.0 T-05-BROWSER-TOOLS): where the
    /// page tools' script keeps what a read named, asked again while the document stands
    /// ([`WebHost::run_page_tool`]).
    tool_world: ToolWorld,
    /// **The colour scheme this seat's pages are told to prefer**, as last said by the caller
    /// (0.4.4 ticket 09) — `None` until it has said one.
    ///
    /// Kept on the host rather than handed to [`WebHost::install`], because it outlives any one
    /// controller: a seat rebuilt after a crash, or for a new runtime version, has to be told the
    /// same thing in the same pre-navigation step, and nobody above this crate knows that a
    /// rebuild happened. So [`WebHost::configure`] reads it, and
    /// [`WebHost::set_color_scheme`] writes it and tells a live page at once.
    ///
    /// **Not a [`CloseStep`]**, deliberately: it is not something install created, it is a fact
    /// about what the reader wants, and a seat closed and opened again still wants it.
    color_scheme: std::cell::Cell<Option<WebColorScheme>>,
    /// **The browser profile this host last asked an environment for** (0.5.0 ticket
    /// 6): which entry of the process's map its pages are on.
    asked_for: Option<EnvironmentRequest>,
    /// The profile, the entry and the environment lifetime it adopted — kept after
    /// its close, so that a crash it reports invalidates that lifetime and no later
    /// one (Codex finding 2).
    environment_lifetime: Option<(BrowserProfile, u64, u64)>,
    /// Whether this host counts as a pane on that environment.
    on_environment: bool,
}

/// **Tell one engine which colour scheme its pages prefer** — the profile's
/// `PreferredColorScheme` (0.4.4 ticket 09).
///
/// On the **profile** and not on the settings object, because that is where WebView2 keeps it:
/// `ICoreWebView2_13::Profile` hands back the profile the view was created in, and this product
/// has one — every seat shares the persistent `%LOCALAPPDATA%\Folio\WebView2` folder. Telling it
/// through one seat is therefore telling every seat, which is right for a single setting and costs
/// nothing when every seat says the same.
///
/// **Every call propagates its failure** (`SECURITY.md`, "The web preview"): the cast, the profile
/// and the setter each name themselves in the error, and nothing here is `let _ =`.
#[cfg(windows)]
fn apply_color_scheme(webview: &ICoreWebView2, scheme: WebColorScheme) -> Result<(), String> {
    let view13: ICoreWebView2_13 = webview
        .cast()
        .map_err(|error| failure("ICoreWebView2_13", &error))?;
    let profile = unsafe { view13.Profile() }
        .map_err(|error| failure("ICoreWebView2_13::Profile", &error))?;
    unsafe { profile.SetPreferredColorScheme(preferred_color_scheme(scheme)) }
        .map_err(|error| failure("SetPreferredColorScheme", &error))
}

/// The engine's own spelling of a scheme. Never `AUTO` — see [`WebColorScheme`].
#[cfg(windows)]
fn preferred_color_scheme(scheme: WebColorScheme) -> COREWEBVIEW2_PREFERRED_COLOR_SCHEME {
    match scheme {
        WebColorScheme::Light => COREWEBVIEW2_PREFERRED_COLOR_SCHEME_LIGHT,
        WebColorScheme::Dark => COREWEBVIEW2_PREFERRED_COLOR_SCHEME_DARK,
    }
}

#[cfg(windows)]
impl WebHost {
    /// A host that has not started anything yet.
    ///
    /// `gate` is asked, synchronously inside `NavigationStarting`, what to do
    /// with a URI, and `request_gate` is asked the same way inside
    /// `FrameNavigationStarting` and `WebResourceRequested` about everything a
    /// document names. `wake` is called after every event is queued and must get
    /// the event loop to call [`WebHost::drain`] — a callback that arrives while
    /// the window is idle would otherwise sit unread until somebody moved the
    /// mouse. Both policy closures stay on the window thread and are called by `drain`.
    pub fn new(
        gate: Box<dyn Fn(&str) -> WebNavigationVerdict>,
        request_gate: Box<dyn Fn(&str) -> WebRequestVerdict>,
        wake: Box<dyn Fn() + Send + Sync>,
    ) -> Self {
        Self {
            shared: Rc::new(Shared {
                events: RefCell::new(VecDeque::new()),
                epoch: std::cell::Cell::new(0),
                chords: RefCell::new(Vec::new()),
                gate,
                request_gate,
                rewriting_to: RefCell::new(None),
                numbers: NavigationNumbers::default(),
                navigating_to: RefCell::new(None),
                wake: std::sync::Arc::from(wake),
            }),
            controller: None,
            composition: None,
            webview: None,
            environment: None,
            controllers: ControllerSlots::default(),
            environment_events: None,
            find_attached: std::cell::Cell::new(false),
            tool_world: Rc::new(RefCell::new(None)),
            color_scheme: std::cell::Cell::new(None),
            asked_for: None,
            environment_lifetime: None,
            on_environment: false,
        }
    }

    /// **The queue as this host's current controller's handlers push into it** — stamped with
    /// the epoch they are put on under ([`PageEvents`]).
    fn page_events(&self) -> PageEvents {
        PageEvents {
            host_shared: Rc::clone(&self.shared),
            epoch: self.shared.epoch.get(),
        }
    }

    /// **Everything the engine has said since the last time it was asked**, each event with the
    /// epoch it was said under ([`HeardWebEvent`]): the reader judges each one against
    /// [`Self::page_epoch`] when it comes to it.
    pub fn drain(&self) -> Vec<HeardWebEvent> {
        self.shared
            .events
            .borrow_mut()
            .drain(..)
            .map(|(epoch, event)| HeardWebEvent { epoch, event })
            .collect()
    }

    /// **The epoch this host's current controller's events are said under**, raised by every
    /// [`Self::close`].
    #[must_use]
    pub fn page_epoch(&self) -> u64 {
        self.shared.epoch.get()
    }

    /// **Which colour scheme this seat's pages prefer** (0.4.4 ticket 09).
    ///
    /// Remembered whether or not there is an engine yet, so that the controller this seat is
    /// given later is told in [`Self::configure`] — before anything navigates — and told at once
    /// when there is a page up. What a page that is already showing does with the change is the
    /// engine's and the page's: `prefers-color-scheme` is a live media query, and a page listening
    /// to it restyles without a reload.
    pub fn set_color_scheme(&self, scheme: WebColorScheme) -> Result<(), String> {
        self.color_scheme.set(Some(scheme));
        match self.webview.as_ref() {
            Some(webview) => apply_color_scheme(webview, scheme),
            None => Ok(()),
        }
    }

    /// The scheme this host was last told, `None` before it was told one.
    #[must_use]
    pub fn color_scheme(&self) -> Option<WebColorScheme> {
        self.color_scheme.get()
    }

    /// The chords the window takes back from a focused page.
    ///
    /// Replaced whenever the effective shortcut table or the window's focus
    /// changes, because both change the answer and the callback has no way to
    /// ask.
    pub fn set_claimed_chords(&self, chords: Vec<WebChord>) {
        *self.shared.chords.borrow_mut() = chords;
    }

    /// **The caller's resource rule in its compiled spelling — and here, the
    /// door that does nothing** (M4-2, `docs/DESIGN.md` §13.29).
    ///
    /// This engine asks `request_gate` about **every** request a document
    /// makes: `WebResourceRequested` with a filter over every context, plus
    /// `FrameNavigationStarting` for the frames. A rule that runs per request
    /// needs no second spelling, so the JSON the caller hands over has no
    /// reader here and is dropped.
    ///
    /// It is a door and not an absence because `bt-app` names no platform: a
    /// seat says its policy once, in both languages, and the host that has a
    /// use for the second one uses it. The macOS arm compiles it into a
    /// `WKContentRuleList` and swaps it onto the page's content controller,
    /// because WKWebView has no per-request callback at all — X-2 measured a
    /// picture, a stylesheet, a script and a `fetch` all reaching the far
    /// socket with no delegate ever naming them.
    pub fn set_request_rules(&self, rules: &str) -> Result<(), String> {
        let _ = rules;
        Ok(())
    }

    pub fn has_controller(&self) -> bool {
        self.controller.is_some()
    }

    /// Ask for the process-wide environment, reporting the answer as a
    /// [`WebEvent::Environment`] for this generation.
    ///
    /// Returns immediately either way: when the environment is already here
    /// the event is queued on the spot, when a creation call is already in
    /// flight — the warm-up's, or another page's — this one waits for it and
    /// is answered with it (ticket 54), and otherwise the loader answers on a
    /// later turn of the message pump.
    ///
    /// **For which browser profile** (0.5.0 ticket 6): `request` names the
    /// profile, its folder and whether it has a debugging endpoint. Its refusal —
    /// the overrides not cleared, a policy that defeats it, the folder another
    /// profile holds, the cap on Blank profiles, a profile that is closing — is
    /// this call's error, and nobody else's pane is touched by it (BMI §2).
    ///
    /// **A door** (`doors::WebEnvironment`, row 21).
    pub fn request_environment(
        &mut self,
        token: WaitToken<'_, doors::WebEnvironment>,
        request: &EnvironmentRequest,
        generation: u64,
    ) -> Result<(), String> {
        let _ = token;
        admitted_from_outside(request)?;
        let shared = Rc::clone(&self.shared);
        let answer: EnvironmentAnswer =
            Box::new(move |error| shared.push(WebEvent::Environment { generation, error }));
        let asked = ENVIRONMENTS
            .with(|cell| cell.borrow_mut().map.ask(request, answer))
            .map_err(|refusal| refusal.to_string())?;
        self.asked_for = Some(request.clone());
        carry_out(request, asked, std::sync::Arc::clone(&self.shared.wake))
    }

    /// The profile this host's pages are on: the one it last asked for, Folio's own
    /// until it asked.
    fn profile(&self) -> BrowserProfile {
        self.asked_for
            .as_ref()
            .map_or(BrowserProfile::Own, |request| request.profile().clone())
    }

    /// Adopt the environment the last [`WebEvent::Environment`] reported, and count
    /// this host as a pane on it.
    fn adopt_environment(&mut self) -> Result<ICoreWebView2Environment, String> {
        if let Some(environment) = self.environment.clone() {
            return Ok(environment);
        }
        let profile = self.profile();
        let listener = Rc::downgrade(&self.shared);
        let adopted = ENVIRONMENTS.with(|cell| {
            let mut environments = cell.borrow_mut();
            let (environment, lifetime) = environments.map.environment(&profile)?;
            let entry = environments.map.entry_id(&profile)?;
            environments.map.attach_pane(&profile, lifetime);
            if let Some(owner) = environments
                .blanks
                .get_mut(&profile)
                .filter(|owner| owner.entry == entry)
            {
                owner
                    .listeners
                    .retain(|listener| listener.strong_count() > 0);
                owner.listeners.push(listener);
            }
            Some((environment, entry, lifetime))
        });
        let (environment, entry, lifetime) =
            adopted.ok_or_else(|| String::from("no CoreWebView2Environment is cached"))?;
        self.environment_lifetime = Some((profile, entry, lifetime));
        self.on_environment = true;
        self.environment = Some(environment.clone());
        Ok(environment)
    }

    /// **This host is no longer a pane on its environment.** The last pane on a
    /// Blank profile's environment starts that environment's close: the whole
    /// browser ends, windows opened through its endpoint included (BMI §3). A host
    /// that asked for a Blank profile and leaves before any pane was on it closes
    /// it too: nobody else asked for it.
    fn leave_environment(&mut self) {
        let left = if std::mem::take(&mut self.on_environment) {
            self.environment_lifetime
                .as_ref()
                .map(|(profile, entry, _)| {
                    let left = ENVIRONMENTS
                        .with(|cell| cell.borrow_mut().map.detach_pane(profile, *entry));
                    (profile.clone(), *entry, left == PaneLeft::LastOfBlank)
                })
        } else {
            self.asked_for
                .as_ref()
                .filter(|request| request.profile().is_blank())
                .and_then(|request| {
                    let profile = request.profile();
                    ENVIRONMENTS.with(|cell| {
                        let environments = cell.borrow();
                        let entry = environments.map.entry_id(profile)?;
                        Some((profile.clone(), entry, environments.map.panes(profile) == 0))
                    })
                })
        };
        if let Some((profile, entry, true)) = left {
            close_blank(&profile, entry);
        }
    }

    /// **The browser this host's pages were on crashed** (`ProcessFailed`'s browser
    /// exit, the caller's `RebuildFromScratch`): its environment is invalidated
    /// once, whichever of its panes reports it first; a Blank profile's is not made
    /// again in place, it closes (BMI §2, §3). A request still in flight with no
    /// environment yet is let go of, its waiters carried to the next creation.
    pub fn invalidate_environment(&mut self) {
        match self.environment_lifetime.clone() {
            Some((profile, entry, lifetime)) => {
                let invalidated =
                    ENVIRONMENTS.with(|cell| cell.borrow_mut().map.invalidate(&profile, lifetime));
                follow_invalidation(&profile, entry, invalidated);
            }
            None => {
                let profile = self.profile();
                ENVIRONMENTS.with(|cell| cell.borrow_mut().map.forget_request(&profile));
            }
        }
    }

    /// **A newer runtime is to be adopted** (the caller's `RebuildForNewVersion`):
    /// the first report from an environment made since the last update taken up
    /// invalidates **every** environment made before it, each once — whichever was
    /// made first (Codex review of the branch, item 7); Blank ones close. One made
    /// after it, on the new runtime, is left alone.
    pub fn invalidate_environment_for_update(&mut self) {
        let Some((profile, _, lifetime)) = self.environment_lifetime.clone() else {
            self.invalidate_environment();
            return;
        };
        let invalidated = ENVIRONMENTS.with(|cell| {
            let mut environments = cell.borrow_mut();
            environments
                .map
                .invalidate_for_update(&profile, lifetime)
                .into_iter()
                .filter_map(|(profile, invalidated)| {
                    let entry = environments.map.entry_id(&profile)?;
                    Some((profile, entry, invalidated))
                })
                .collect::<Vec<_>>()
        });
        for (profile, entry, invalidated) in invalidated {
            follow_invalidation(&profile, entry, invalidated);
        }
    }

    /// **The debugging endpoint of this host's Blank profile** — the seam ticket 20's
    /// reply reads, handed only to the agent that opened the pane (Q34). `Some` only
    /// once Folio's own connection holds the download rule, while the environment
    /// this host is on is live and current and nothing is closing it.
    #[must_use]
    pub fn debugging_endpoint(&self) -> Option<crate::DebuggingEndpoint> {
        let (profile, entry, lifetime) = self.environment_lifetime.as_ref()?;
        if !self.on_environment {
            return None;
        }
        ENVIRONMENTS.with(|cell| {
            let environments = cell.borrow();
            let current = environments.map.life(profile) == Some(EnvironmentLife::Live)
                && environments.map.environment(profile).map(|(_, now)| now) == Some(*lifetime);
            let owner = environments
                .blanks
                .get(profile)
                .filter(|owner| owner.entry == *entry && !owner.closing)?;
            current.then_some(owner.endpoint).flatten()
        })
    }

    /// Ask for a composition controller on this window, reporting the answer as
    /// a [`WebEvent::Controller`] for this generation.
    ///
    /// **A door** (`doors::WebController`, row 21).
    pub fn request_controller(
        &mut self,
        token: WaitToken<'_, doors::WebController>,
        window: NativeWindow,
        generation: u64,
    ) -> Result<(), String> {
        let _ = token;
        let environment = self.adopt_environment()?;
        let environment3: ICoreWebView2Environment3 = environment
            .cast()
            .map_err(|error| failure("ICoreWebView2Environment3", &error))?;
        // **Each controller asked for is counted until it answers** (Codex review of
        // the branch, item 6): until then a browser may still start on the entry.
        let on = self
            .environment_lifetime
            .clone()
            .ok_or_else(|| String::from("no environment lifetime was adopted"))?;
        ENVIRONMENTS.with(|cell| cell.borrow_mut().map.controller_asked(&on.0, on.1));
        let answered_on = on.clone();
        let shared = Rc::clone(&self.shared);
        // **The generation the slot is opened for** (R2-13). A slot already
        // standing here belongs to an attempt this one supersedes, and the
        // controller it may yet receive is one nobody will come for — so it is
        // orphaned and closed when it answers rather than dropped, which is the
        // same rule [`Self::close_pending_controller`] states for the caller's
        // side of it.
        let sink = self.controllers.open(generation, close_orphan);
        let handler = CreateCoreWebView2CompositionControllerCompletedHandler::create(Box::new(
            move |result, controller| {
                let (profile, entry, lifetime) = &answered_on;
                controller_answered(profile, *entry, *lifetime, controller.as_ref());
                let error = match (result, controller) {
                    (Ok(()), Some(controller)) => {
                        // A composition controller is visible by default, independently of
                        // whether its parent HWND has ever been shown. Hide it in the creation
                        // callback itself, before another turn can expose the runtime's layered
                        // top-level window to hit testing. The ordinary presence road is the one
                        // that later shows a controller when a real pane owns it.
                        let hidden = controller
                            .cast::<ICoreWebView2Controller>()
                            .map_err(|error| failure("ICoreWebView2Controller", &error))
                            .and_then(|controller| hide_new_controller(&controller));
                        match hidden {
                            Ok(()) => {
                                sink.deliver(Some(controller));
                                None
                            }
                            Err(error) => {
                                close_orphan(controller);
                                sink.deliver(None);
                                Some(error)
                            }
                        }
                    }
                    (Ok(()), None) => {
                        sink.deliver(None);
                        Some(String::from(
                            "the controller callback delivered no controller",
                        ))
                    }
                    (Err(error), _) => {
                        sink.deliver(None);
                        Some(failure("CreateCoreWebView2CompositionController", &error))
                    }
                };
                shared.push(WebEvent::Controller { generation, error });
                Ok(())
            },
        ));
        let hwnd = window.as_hwnd();
        unsafe { environment3.CreateCoreWebView2CompositionController(hwnd, &handler) }.map_err(
            |error| {
                // Refused where it stands: no completion will come, so it answered now.
                controller_answered(&on.0, on.1, on.2, None);
                failure("CreateCoreWebView2CompositionController", &error)
            },
        )
    }

    /// Take the controller the last [`WebEvent::Controller`] reported, point it
    /// at the window's web visual, configure it and attach **every** event.
    ///
    /// Nothing navigates here, and that is the point: the plan's §4 says events
    /// and policies are all installed before the first navigation, because a
    /// navigation started a moment earlier would run before `NavigationStarting`
    /// existed to check it.
    /// `generation` is the one the caller's state machine is currently on, and
    /// the slot is adopted only when it was opened for that one (R2-13).
    ///
    /// # Nothing half-installed survives (R2-16)
    ///
    /// Every step after the controller is taken can fail, and each of them used
    /// to leave the controller and its page standing on this host: a browser
    /// process with no gates on it, kept by the very object that failed to put
    /// gates on it. So the walk is [`INSTALL_SEQUENCE`], the undo is
    /// [`install_rollback`], and a failure closes what it made before it
    /// answers.
    pub fn install(
        &mut self,
        compositor: &Compositor,
        page: PageVisual,
        generation: u64,
    ) -> Result<WebInstallReport, String> {
        let mut guards = WebGuards::none();
        let mut unapplied = Vec::new();
        let mut failure_at = None;
        for step in INSTALL_SEQUENCE {
            let done = match step {
                InstallStep::TakeController => self.take_the_controller(generation),
                InstallStep::Configure => self.configure().map(|could_not| unapplied = could_not),
                InstallStep::AttachEvents => self.attach_events(&mut guards),
                InstallStep::AttachEnvironmentEvents => self.attach_environment_events(),
                InstallStep::PointAtVisual => compositor
                    .web_visual(page)
                    .ok_or_else(|| String::from("this page has no web visual to render into"))
                    .and_then(|visual| {
                        unsafe { self.composition().SetRootVisualTarget(&visual) }
                            .map_err(|error| failure("SetRootVisualTarget", &error))
                    }),
            };
            if let Err(error) = done {
                failure_at = Some((step, error));
                break;
            }
        }
        let Some((failed_at, error)) = failure_at else {
            // **The handler is only half of that guard.** With the engine's own
            // dialogs still on, the handler is raised and the window opens
            // anyway, so a build that would not take the switch does not have
            // this gate however well the subscription went.
            guards.script_dialogs &= !unapplied.contains(&WebSetting::DefaultScriptDialogs);
            return Ok(WebInstallReport { guards, unapplied });
        };
        let owed = install_rollback(failed_at);
        if owed.environment_events {
            self.take_the_environment_events_off();
        }
        if owed.controller {
            self.close_the_controller();
        }
        Err(error)
    }

    /// Take the controller the callback left for `generation`, and read the two
    /// interfaces this host works through off it.
    fn take_the_controller(&mut self, generation: u64) -> Result<(), String> {
        // A slot that belongs to an attempt this seat has moved on from is
        // closed rather than adopted, for the reason it would have been closed
        // had the caller's own machine caught it: a controller nobody points at
        // is a browser process nobody points at.
        let composition: ICoreWebView2CompositionController =
            self.controllers.take(generation, close_orphan)?;
        let controller: ICoreWebView2Controller = composition
            .cast()
            .map_err(|error| failure("ICoreWebView2Controller", &error))?;
        let webview = unsafe { controller.CoreWebView2() }
            .map_err(|error| failure("ICoreWebView2Controller::CoreWebView2", &error))?;
        self.composition = Some(composition);
        self.controller = Some(controller);
        self.webview = Some(webview);
        Ok(())
    }

    /// **Move this live page to another window** — the whole of F1a.
    ///
    /// Nothing navigates, nothing reloads and nothing is rebuilt: the same
    /// controller, the same browser process and the same document come out the
    /// other side, which is the difference between a page that was moved and a
    /// page that was opened again at the same address.
    ///
    /// # Prepare, then a compensable platform handoff, then the caller's commit
    ///
    /// Everything that can be discovered without touching the controller is
    /// discovered first — the target seat's visual, the source seat's visual for
    /// the undo, and the bounds and visibility to put back. Only then does the
    /// walk over [`REHOST_SEQUENCE`] begin, and every step of it has a written
    /// compensation ([`rehost_compensation`]). A failure that the compensation
    /// undoes is [`RehostOutcome::KeptSource`] and the caller's model must not
    /// move; a failure the compensation cannot undo closes the controller and is
    /// [`RehostOutcome::Lost`], which says the page has to be rebuilt rather
    /// than pretending the source window still has it.
    ///
    /// # One environment, asserted rather than assumed
    ///
    /// A controller can only be reparented inside the environment that made it,
    /// and the spare and its pages are on Folio's own profile's one environment —
    /// `ENVIRONMENTS` holds one per profile, and a profile's pages never ask for a
    /// second. The check is here because
    /// "there is only one" is a fact about the whole program that this function
    /// depends on and cannot see: if it ever stops being true, this refuses
    /// before it touches anything rather than reparenting across environments.
    ///
    /// # The caller checks `has_controller` first
    ///
    /// A seat whose controller has not arrived yet has nothing to hand over and
    /// still has to follow its tab. That is the caller's own address move, not a
    /// handoff, and asking for one here answers `KeptSource`.
    ///
    /// **A door** (`doors::WebRehost`, row 21): the steps, their two commits and, on a failure,
    /// [`Self::compensate`]'s two restoring commits are one admitted batch.
    pub fn rehost(
        &mut self,
        token: WaitToken<'_, doors::WebRehost>,
        from: &RehostSide<'_>,
        to: &RehostSide<'_>,
        rect: (i32, i32, u32, u32),
        visible: bool,
    ) -> RehostOutcome {
        let _ = token;
        let refuse = |error: String| RehostOutcome::KeptSource {
            failed_at: RehostStep::Hide,
            error,
            compensation: RehostCompensation::default(),
        };
        let (Some(controller), Some(composition)) =
            (self.controller.clone(), self.composition.clone())
        else {
            return refuse(String::from(
                "this host has no controller to move; the caller moves its own address instead",
            ));
        };
        if !self.holds_the_process_environment() {
            return refuse(String::from(
                "this controller was not made by the process's one environment, and a controller cannot cross environments",
            ));
        }
        let Some(target_visual) = to.compositor.web_visual(to.page) else {
            return refuse(format!(
                "the target window has no web visual for tab {} seat {}",
                to.page.tab, to.page.seat
            ));
        };
        let Some(source_visual) = from.compositor.web_visual(from.page) else {
            return refuse(format!(
                "the source window has no web visual for tab {} seat {}, so a failed handoff could not be put back",
                from.page.tab, from.page.seat
            ));
        };
        let restore = Restore {
            source: from.compositor,
            target: to.compositor,
            hwnd: from.window.as_hwnd(),
            visual: source_visual,
            bounds: read::<RECT>(|out| unsafe { controller.Bounds(out) }),
            visible: read_bool(|out| unsafe { controller.IsVisible(out) }),
        };
        let bounds = RECT {
            left: rect.0,
            top: rect.1,
            right: rect.0 + rect.2 as i32,
            bottom: rect.1 + rect.3 as i32,
        };
        let mut failure_at = None;
        for step in REHOST_SEQUENCE {
            let done = match step {
                RehostStep::Hide => unsafe { controller.SetIsVisible(false) }
                    .map_err(|error| failure("SetIsVisible(false)", &error)),
                RehostStep::ClearRootVisualTarget => {
                    unsafe { composition.SetRootVisualTarget(None::<&IUnknown>) }
                        .map_err(|error| failure("SetRootVisualTarget(nullptr)", &error))
                }
                RehostStep::CommitSource => from.compositor.commit_now(),
                RehostStep::ParentWindow => {
                    unsafe { controller.SetParentWindow(to.window.as_hwnd()) }
                        .map_err(|error| failure("put_ParentWindow", &error))
                }
                RehostStep::SetRootVisualTarget => {
                    unsafe { composition.SetRootVisualTarget(&target_visual) }
                        .map_err(|error| failure("SetRootVisualTarget(target)", &error))
                }
                RehostStep::CommitTarget => to.compositor.commit_now(),
                RehostStep::Bounds => unsafe { controller.SetBounds(bounds) }
                    .map_err(|error| failure("SetBounds", &error)),
                RehostStep::Presence => unsafe { controller.SetIsVisible(visible) }
                    .map_err(|error| failure("SetIsVisible", &error)),
                RehostStep::NotifyPosition => {
                    unsafe { controller.NotifyParentWindowPositionChanged() }
                        .map_err(|error| failure("NotifyParentWindowPositionChanged", &error))
                }
            };
            if let Err(error) = done {
                failure_at = Some((step, error));
                break;
            }
        }
        let Some((failed_at, error)) = failure_at else {
            return RehostOutcome::Moved;
        };
        let compensation = rehost_compensation(failed_at);
        match self.compensate(compensation, &restore) {
            Ok(()) => RehostOutcome::KeptSource {
                failed_at,
                error,
                compensation,
            },
            Err(compensation_error) => {
                // Half in one window and half in another is not a page: closing
                // the controller is what makes the caller's rebuild a rebuild
                // rather than a second thing pointing at the same browser.
                self.close();
                RehostOutcome::Lost {
                    failed_at,
                    error,
                    compensation_error,
                }
            }
        }
    }

    /// Put back exactly what [`rehost_compensation`] says was taken.
    ///
    /// Not the sequence run backwards: the target's visual target is dropped and
    /// published *first*, so that the moment the parent goes back there is
    /// nothing of this page hanging in the window it is leaving.
    fn compensate(&self, owed: RehostCompensation, restore: &Restore<'_>) -> Result<(), String> {
        let controller = self
            .controller
            .as_ref()
            .expect("a controller, taken before the walk began");
        let composition = self
            .composition
            .as_ref()
            .expect("a composition controller, taken before the walk began");
        if owed.root_visual_target {
            unsafe { composition.SetRootVisualTarget(None::<&IUnknown>) }
                .map_err(|error| failure("compensate SetRootVisualTarget(nullptr)", &error))?;
            restore.target.commit_now()?;
        }
        if owed.parent_window {
            unsafe { controller.SetParentWindow(restore.hwnd) }
                .map_err(|error| failure("compensate put_ParentWindow", &error))?;
        }
        if owed.root_visual_target {
            unsafe { composition.SetRootVisualTarget(&restore.visual) }
                .map_err(|error| failure("compensate SetRootVisualTarget(source)", &error))?;
            restore.source.commit_now()?;
        }
        if owed.bounds {
            unsafe { controller.SetBounds(restore.bounds) }
                .map_err(|error| failure("compensate SetBounds", &error))?;
        }
        if owed.presence {
            unsafe { controller.SetIsVisible(restore.visible) }
                .map_err(|error| failure("compensate SetIsVisible", &error))?;
        }
        // Best effort, and last: the parent is back where it was, so the engine's
        // own popups are told so. A refusal here cannot make the page any less
        // usable than it already is, and turning it into a `Lost` would close a
        // controller that is whole.
        let _ = unsafe { controller.NotifyParentWindowPositionChanged() };
        Ok(())
    }

    /// Whether this host's environment is the one the process holds for its profile.
    fn holds_the_process_environment(&self) -> bool {
        let Some(mine) = self.environment.as_ref() else {
            return false;
        };
        let profile = self.profile();
        ENVIRONMENTS.with(|cell| {
            cell.borrow()
                .map
                .environment(&profile)
                .is_some_and(|(process, _)| process.as_raw() == mine.as_raw())
        })
    }

    /// Who owns this page's device scale, read off the engine rather than
    /// assumed. `None` while there is no controller.
    #[must_use]
    pub fn dpi_ownership(&self) -> Option<WebDpiOwnership> {
        let controller3: ICoreWebView2Controller3 = self.controller.as_ref()?.cast().ok()?;
        Some(WebDpiOwnership {
            detects_monitor_scale_changes: read_bool(|out| unsafe {
                controller3.ShouldDetectMonitorScaleChanges(out)
            }),
            rasterization_scale: read::<f64>(|out| unsafe { controller3.RasterizationScale(out) }),
            bounds_mode_is_raw_pixels: read::<COREWEBVIEW2_BOUNDS_MODE>(|out| unsafe {
                controller3.BoundsMode(out)
            }) == COREWEBVIEW2_BOUNDS_MODE_USE_RAW_PIXELS,
        })
    }

    fn composition(&self) -> &ICoreWebView2CompositionController {
        self.composition
            .as_ref()
            .expect("a composition controller, checked by the caller's state machine")
    }

    /// Walk [`WEB_SETTINGS`], answering with the switches this build would not
    /// take.
    ///
    /// **Each through the lowest interface that carries it** (R2-16). What
    /// stood here was one `ICoreWebView2Settings4` cast in front of the whole
    /// loop, so a runtime without that interface applied not one of the seven —
    /// including the two that shut the page's channel to the host, which live
    /// on the base interface every runtime has had since the first one. The
    /// cast is per row now, and what a refusal costs is the row's own
    /// [`WebSettingRule`]: `Required` is an error and this seat has no engine,
    /// and anything else is recorded and said.
    fn configure(&self) -> Result<Vec<WebSetting>, String> {
        let Some(webview) = self.webview.as_ref() else {
            return Ok(Vec::new());
        };
        let controller = self
            .controller
            .as_ref()
            .expect("a controller beside the webview");
        let mut unapplied = Vec::new();
        unsafe {
            let settings = webview
                .Settings()
                .map_err(|error| failure("ICoreWebView2::Settings", &error))?;
            for (setting, value) in WEB_SETTINGS {
                let applied = match setting {
                    WebSetting::WebMessage => settings.SetIsWebMessageEnabled(value),
                    WebSetting::HostObjects => settings.SetAreHostObjectsAllowed(value),
                    WebSetting::StatusBar => settings.SetIsStatusBarEnabled(value),
                    WebSetting::DevTools => settings.SetAreDevToolsEnabled(value),
                    WebSetting::DefaultContextMenus => {
                        settings.SetAreDefaultContextMenusEnabled(value)
                    }
                    WebSetting::Script => settings.SetIsScriptEnabled(value),
                    WebSetting::DefaultScriptDialogs => {
                        settings.SetAreDefaultScriptDialogsEnabled(value)
                    }
                    WebSetting::GeneralAutofill | WebSetting::PasswordAutosave => settings
                        .cast::<ICoreWebView2Settings4>()
                        .and_then(|settings4| match setting {
                            WebSetting::GeneralAutofill => {
                                settings4.SetIsGeneralAutofillEnabled(value)
                            }
                            _ => settings4.SetIsPasswordAutosaveEnabled(value),
                        }),
                };
                if let Err(error) = applied {
                    match setting.rule() {
                        WebSettingRule::Required => {
                            return Err(failure(setting.api(), &error));
                        }
                        WebSettingRule::Guard | WebSettingRule::Preference => {
                            unapplied.push(setting);
                        }
                    }
                }
            }
            let controller3: ICoreWebView2Controller3 = controller
                .cast()
                .map_err(|error| failure("ICoreWebView2Controller3", &error))?;
            // Physical pixels in, physical pixels out. `bt_layout` already works
            // in device pixels, and a scale factor applied here would apply it
            // twice.
            controller3
                .SetBoundsMode(COREWEBVIEW2_BOUNDS_MODE_USE_RAW_PIXELS)
                .map_err(|error| failure("SetBoundsMode", &error))?;
            // **Off, because this host says the scale itself and one number may
            // have one author.** A composition-hosted controller has no window
            // of its own; what it can watch is the parent this host gives it,
            // and watching it is late — measured before the host took the job,
            // a window carried onto a 1.5 display still had its page at
            // `devicePixelRatio` 2 when it arrived and reached 1.5 somewhere
            // after that, on a later disturbance rather than on the change. See
            // [`WebHost::set_rasterization_scale`].
            controller3
                .SetShouldDetectMonitorScaleChanges(false)
                .map_err(|error| failure("SetShouldDetectMonitorScaleChanges", &error))?;
        }
        // **The colour scheme a page prefers, in the same step and before anything navigates**
        // (0.4.4 ticket 09). Here rather than after the first page is up, because a page that
        // loaded under the operating system's scheme and then changed would be a flash of the
        // wrong one on every seat that opens. A failure is this step's failure, like every other
        // call in it.
        if let Some(scheme) = self.color_scheme.get() {
            apply_color_scheme(webview, scheme)?;
        }
        Ok(unapplied)
    }

    #[allow(clippy::too_many_lines)]
    fn attach_events(&self, guards: &mut WebGuards) -> Result<(), String> {
        let webview = self
            .webview
            .as_ref()
            .expect("a webview, taken a few lines above");
        let controller = self
            .controller
            .as_ref()
            .expect("a controller, taken a few lines above");
        let composition = self.composition();
        let mut token = 0i64;
        unsafe {
            // ── navigation ────────────────────────────────────────────────
            let shared = self.page_events();
            webview
                .add_NavigationStarting(
                    &NavigationStartingEventHandler::create(Box::new(move |view, args| {
                        let Some(args) = args else { return Ok(()) };
                        let uri = read_string(|out| args.Uri(out));
                        let id = read::<u64>(|out| args.NavigationId(out));
                        let issued = shared.navigation_started(id, Start::MainFrame);
                        // The rewrite already in flight arrives here as an
                        // ordinary candidate. It is not offered to the policy a
                        // second time: normalisation is idempotent, so a second
                        // answer could only be the same one, and asking anyway
                        // is what a loop looks like from the inside.
                        let in_flight = shared.host_shared.rewriting_to.borrow().as_deref()
                            == Some(uri.as_str());
                        let verdict = if in_flight {
                            *shared.host_shared.rewriting_to.borrow_mut() = None;
                            WebNavigationVerdict::Proceed
                        } else {
                            (shared.host_shared.gate)(&uri)
                        };
                        let cancelled = match &verdict {
                            WebNavigationVerdict::Proceed => false,
                            WebNavigationVerdict::Cancel => {
                                args.SetCancel(true)?;
                                *shared.host_shared.rewriting_to.borrow_mut() = None;
                                true
                            }
                            WebNavigationVerdict::CancelAndNavigateTo(target) => {
                                args.SetCancel(true)?;
                                *shared.host_shared.rewriting_to.borrow_mut() =
                                    Some(target.clone());
                                // The original's number goes on to its substitute; a substitute
                                // the engine refused, or one with no view to be made on, is said
                                // failed — never left for a later start.
                                let substituted = match view.as_ref() {
                                    Some(view) => {
                                        view.Navigate(&HSTRING::from(target.as_str())).map_err(
                                            |error| failure("ICoreWebView2::Navigate", &error),
                                        )
                                    }
                                    None => Err(String::from(
                                        "the view went before the substitute could be asked",
                                    )),
                                };
                                shared.rewrite_issued(id, substituted);
                                true
                            }
                        };
                        if !cancelled {
                            *shared.host_shared.navigating_to.borrow_mut() = Some(uri.clone());
                        }
                        // A rewrite's number went on to its substitute: the start it cancelled
                        // is no longer the host's navigation.
                        let issued = issued.filter(|_| {
                            !matches!(verdict, WebNavigationVerdict::CancelAndNavigateTo(_))
                        });
                        shared.queue_page_event(WebEvent::NavigationStarting {
                            uri,
                            cancelled,
                            issued,
                        });
                        Ok(())
                    })),
                    &mut token,
                )
                .map_err(|error| failure("add_NavigationStarting", &error))?;

            // ── the two doors the main frame's was standing in for (R1-10) ──
            //
            // `NavigationStarting` is asked about the document and about
            // nothing the document contains, so a previewed local page naming
            // `<iframe src="file:///C:/…">` or `<img src="…">` outside its own
            // folder was fetched without anybody being asked. A frame is a
            // navigation of its own and everything else is a request, so there
            // are two of them, and both run the caller's `request_gate` — the
            // same rule, asked about the same seat, in the two shapes the
            // engine offers.
            let shared = self.page_events();
            webview
                .add_FrameNavigationStarting(
                    &NavigationStartingEventHandler::create(Box::new(move |_, args| {
                        let Some(args) = args else { return Ok(()) };
                        let uri = read_string(|out| args.Uri(out));
                        // A frame's start is no host navigation: it takes no number.
                        let _ = shared.navigation_started(
                            read::<u64>(|out| args.NavigationId(out)),
                            Start::SubFrame,
                        );
                        if matches!(
                            (shared.host_shared.request_gate)(&uri),
                            WebRequestVerdict::Allow
                        ) {
                            return Ok(());
                        }
                        // `SetCancel` cannot be decided later, exactly as it
                        // cannot in the main frame's handler above.
                        args.SetCancel(true)?;
                        shared.queue_page_event(WebEvent::RequestRefused { uri });
                        Ok(())
                    })),
                    &mut token,
                )
                .map_err(|error| failure("add_FrameNavigationStarting", &error))?;
            guards.frame_navigation = true;

            // The environment is what a refusal is *made of*: blocking a
            // request means answering it, and the answer is an empty 403 the
            // environment mints. A clone rather than a borrow because the
            // handler outlives this call, and it is let go when the handler is
            // taken off — which is [`CloseStep::Controller`]'s doing, since the
            // handler belongs to the controller being closed.
            let environment = self
                .environment
                .clone()
                .ok_or_else(|| String::from("no environment to answer a refused request with"))?;
            let shared = self.page_events();
            webview
                .add_WebResourceRequested(
                    &WebResourceRequestedEventHandler::create(Box::new(move |_, args| {
                        let Some(args) = args else { return Ok(()) };
                        let uri = match args.Request() {
                            Ok(request) => read_string(|out| request.Uri(out)),
                            // A request whose own address cannot be read is a
                            // request nothing can be decided about, and the
                            // empty string is refused by every arm of the rule.
                            Err(_) => String::new(),
                        };
                        if matches!(
                            (shared.host_shared.request_gate)(&uri),
                            WebRequestVerdict::Allow
                        ) {
                            return Ok(());
                        }
                        // **Answered, not merely dropped.** A handler that
                        // returned without setting a response lets the engine
                        // go and fetch it; the empty 403 is what makes the
                        // refusal the whole of what happens, and it is the same
                        // answer the document would get from a server that
                        // refused it, which is a case every loader already
                        // handles.
                        let response = environment.CreateWebResourceResponse(
                            None,
                            403,
                            &HSTRING::from("Blocked"),
                            &HSTRING::from(""),
                        )?;
                        args.SetResponse(&response)?;
                        shared.queue_page_event(WebEvent::RequestRefused { uri });
                        Ok(())
                    })),
                    &mut token,
                )
                .map_err(|error| failure("add_WebResourceRequested", &error))?;
            // **Every address, in every context.** A filter narrower than this
            // is a list of the request kinds somebody thought of, and the kinds
            // nobody thought of are exactly the ones a document would be built
            // out of to get past it.
            webview
                .AddWebResourceRequestedFilter(
                    &HSTRING::from("*"),
                    COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
                )
                .map_err(|error| failure("AddWebResourceRequestedFilter", &error))?;
            // And, where the runtime carries it, the same filter over the
            // sources that are not the document at all — a service worker or a
            // shared worker fetching on the page's behalf. Best effort: a build
            // without `_22` has no such sources to filter, so its absence is
            // not a gate that failed.
            if let Ok(sources) = webview.cast::<ICoreWebView2_22>() {
                sources
                    .AddWebResourceRequestedFilterWithRequestSourceKinds(
                        &HSTRING::from("*"),
                        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
                        COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_ALL,
                    )
                    .map_err(|error| {
                        failure(
                            "AddWebResourceRequestedFilterWithRequestSourceKinds",
                            &error,
                        )
                    })?;
            }
            guards.resource_requests = true;

            // **The page's own modal windows, answered rather than opened**
            // (R1-21). `AreDefaultScriptDialogsEnabled` is off in
            // [`WEB_SETTINGS`], so the engine raises this instead of putting a
            // window on the screen, and this host answers it the only way a
            // window with a message pump of its own can: immediately, without a
            // deferral, by not accepting. A page in a loop gets its `alert`
            // back on the spot every time and never holds the seat; what the
            // reader gets is one line on the pane's foot saying a message was
            // turned away, which is the seat's own band and costs no press.
            let shared = self.page_events();
            webview
                .add_ScriptDialogOpening(
                    &ScriptDialogOpeningEventHandler::create(Box::new(move |_, args| {
                        let Some(args) = args else { return Ok(()) };
                        let kind = read::<COREWEBVIEW2_SCRIPT_DIALOG_KIND>(|out| args.Kind(out)).0;
                        shared.queue_page_event(WebEvent::ScriptDialogDismissed { kind });
                        Ok(())
                    })),
                    &mut token,
                )
                .map_err(|error| failure("add_ScriptDialogOpening", &error))?;
            guards.script_dialogs = true;

            let shared = self.page_events();
            webview
                .add_NavigationCompleted(
                    &NavigationCompletedEventHandler::create(Box::new(move |view, args| {
                        let Some(args) = args else { return Ok(()) };
                        let success = read_bool(|out| args.IsSuccess(out));
                        let issued =
                            shared.navigation_completed(read::<u64>(|out| args.NavigationId(out)));
                        let status =
                            read::<COREWEBVIEW2_WEB_ERROR_STATUS>(|out| args.WebErrorStatus(out)).0;
                        // The second args interface carries the server's answer (runtime 1.0.2210+);
                        // a runtime without it says nothing, which is "no HTTP response".
                        let http_status = args
                            .cast::<ICoreWebView2NavigationCompletedEventArgs2>()
                            .ok()
                            .and_then(|args| {
                                http_status_of(read::<i32>(|out| args.HttpStatusCode(out)))
                            });
                        let uri = view
                            .map(|view| read_string(|out| view.Source(out)))
                            .unwrap_or_default();
                        shared.queue_page_event(WebEvent::NavigationCompleted {
                            uri,
                            success,
                            status,
                            issued,
                            http_status,
                        });
                        Ok(())
                    })),
                    &mut token,
                )
                .map_err(|error| failure("add_NavigationCompleted", &error))?;

            // ── what the head shows (slice ④) ─────────────────────────────
            //
            // Three facts, three events, and not one of them polled. The head is
            // rebuilt every frame from what the seat last heard, so a getter
            // called on the window's clock would be asking the engine a question
            // it has already answered — and, for the two history flags, asking
            // it at a moment when the answer is explicitly not settled.
            let shared = self.page_events();
            webview
                .add_HistoryChanged(
                    &HistoryChangedEventHandler::create(Box::new(move |view, _| {
                        if let Some(view) = view.as_ref() {
                            shared.queue_page_event(WebEvent::HistoryChanged {
                                can_go_back: read_bool(|out| view.CanGoBack(out)),
                                can_go_forward: read_bool(|out| view.CanGoForward(out)),
                            });
                        }
                        Ok(())
                    })),
                    &mut token,
                )
                .map_err(|error| failure("add_HistoryChanged", &error))?;

            let shared = self.page_events();
            webview
                .add_DocumentTitleChanged(
                    &DocumentTitleChangedEventHandler::create(Box::new(move |view, _| {
                        if let Some(view) = view.as_ref() {
                            shared.queue_page_event(WebEvent::DocumentTitleChanged {
                                title: read_string(|out| view.DocumentTitle(out)),
                            });
                        }
                        Ok(())
                    })),
                    &mut token,
                )
                .map_err(|error| failure("add_DocumentTitleChanged", &error))?;

            let shared = self.page_events();
            webview
                .add_SourceChanged(
                    &SourceChangedEventHandler::create(Box::new(move |view, args| {
                        if let Some(view) = view.as_ref() {
                            let uri = read_string(|out| view.Source(out));
                            // What the engine said of the document, or nothing when it said
                            // nothing: missing arguments, or a getter that failed.
                            let new_document = args.as_ref().and_then(|args| {
                                let mut value = BOOL::default();
                                args.IsNewDocument(&mut value)
                                    .ok()
                                    .map(|()| value.as_bool())
                            });
                            shared.address_changed_to(uri, new_document);
                        }
                        Ok(())
                    })),
                    &mut token,
                )
                .map_err(|error| failure("add_SourceChanged", &error))?;

            // **What the server said the document is** (T-PDF-CONTENT-TYPE). Raised
            // for every response the page receives, so the handler reads the
            // request's address first and only the navigation's own response
            // ([`serves_the_navigation`]) is read further: its `Content-Type` decides
            // whether the seat holds a PDF, which `SourceChanged`'s address alone
            // cannot tell for a server's `/download?id=7`.
            let shared = self.page_events();
            let responses: ICoreWebView2_2 = webview
                .cast()
                .map_err(|error| failure("ICoreWebView2_2", &error))?;
            responses
                .add_WebResourceResponseReceived(
                    &WebResourceResponseReceivedEventHandler::create(Box::new(move |_, args| {
                        let Some(args) = args else { return Ok(()) };
                        let uri = match args.Request() {
                            Ok(request) => read_string(|out| request.Uri(out)),
                            Err(_) => return Ok(()),
                        };
                        let Ok(response) = args.Response() else {
                            return Ok(());
                        };
                        let status = read::<i32>(|out| response.StatusCode(out));
                        let served = serves_the_navigation(
                            &uri,
                            shared.host_shared.navigating_to.borrow().as_deref(),
                            status,
                        );
                        if !served {
                            return Ok(());
                        }
                        let Ok(headers) = response.Headers() else {
                            return Ok(());
                        };
                        let mut value = PWSTR::null();
                        if headers
                            .GetHeader(&HSTRING::from("Content-Type"), &mut value)
                            .is_err()
                        {
                            return Ok(());
                        }
                        let content_type = take_pwstr(value);
                        shared.queue_page_event(WebEvent::DocumentServed { uri, content_type });
                        Ok(())
                    })),
                    &mut token,
                )
                .map_err(|error| failure("add_WebResourceResponseReceived", &error))?;

            // The status bubble's text, with the engine's own bubble switched
            // off above: the preview's foot is already a band that says where
            // this seat's content lives, and §7.7 ③ makes it the same band that
            // says where a link goes.
            let shared = self.page_events();
            let status: ICoreWebView2_12 = webview
                .cast()
                .map_err(|error| failure("ICoreWebView2_12", &error))?;
            status
                .add_StatusBarTextChanged(
                    &StatusBarTextChangedEventHandler::create(Box::new(move |view, _| {
                        let text = match view.as_ref().and_then(|view| view.cast().ok()) {
                            Some(view12) => {
                                let view12: ICoreWebView2_12 = view12;
                                read_string(|out| view12.StatusBarText(out))
                            }
                            None => String::new(),
                        };
                        shared.queue_page_event(WebEvent::StatusBarTextChanged { text });
                        Ok(())
                    })),
                    &mut token,
                )
                .map_err(|error| failure("add_StatusBarTextChanged", &error))?;

            // **Whether this document is making a sound** (user ruling
            // 2026-08-27; `docs/DESIGN.md` §7.23 ⑩). A tab switched away from
            // is hidden and not stopped — `SetIsVisible(false)` makes the page
            // stop *rendering* and says nothing about its audio — so a video
            // goes on playing behind a tab nobody is looking at, which is the
            // browser convention the ruling adopted. What it owes the reader in
            // exchange is a way to find the sound, and this is the only signal
            // in the engine that tells the truth about one: not "a video was
            // opened" but "this document is audible now".
            //
            // Cast rather than assumed: `ICoreWebView2_8` has been in the
            // runtime since 1.0.1072.54, and a machine older than that gets a
            // window with no speaker on its tabs rather than no window at all.
            let shared = self.page_events();
            if let Ok(audio) = webview.cast::<ICoreWebView2_8>() {
                audio
                    .add_IsDocumentPlayingAudioChanged(
                        &IsDocumentPlayingAudioChangedEventHandler::create(Box::new(
                            move |view, _| {
                                // The event says only *that* it changed, so the
                                // level is read back off the same interface —
                                // the shape `StatusBarTextChanged` above uses,
                                // and for its reason: the handler is handed the
                                // base interface and the fact lives on the
                                // versioned one.
                                let playing = match view
                                    .as_ref()
                                    .and_then(|view| view.cast::<ICoreWebView2_8>().ok())
                                {
                                    Some(view8) => {
                                        read_bool(|out| view8.IsDocumentPlayingAudio(out))
                                    }
                                    None => false,
                                };
                                shared.queue_page_event(WebEvent::PlayingAudioChanged { playing });
                                Ok(())
                            },
                        )),
                        &mut token,
                    )
                    .map_err(|error| failure("add_IsDocumentPlayingAudioChanged", &error))?;
            }

            // ── the doors slice ② will widen, shut for now ────────────────
            //
            // A window opened by a page, a download, a permission and an
            // external scheme are four separate rulings the plan has already
            // made and slice ② implements. What slice ① owes them is that none
            // of them can happen behind its back before it does — so each is
            // attached and each refuses.
            // **A window a page asks for is the host's to answer** (F-SWEEP-048, #27): handled
            // here, so WebView2 opens no window of its own, and the address and the engine's
            // gesture reading go to the caller, which opens it as a new pane or says the refusal.
            let shared = self.page_events();
            webview
                .add_NewWindowRequested(
                    &NewWindowRequestedEventHandler::create(Box::new(move |_, args| {
                        let Some(args) = args else { return Ok(()) };
                        let answer = new_window_answer(
                            read_string(|out| args.Uri(out)),
                            read_bool(|out| args.IsUserInitiated(out)),
                        );
                        args.SetHandled(answer.handled)?;
                        shared.queue_page_event(answer.event);
                        Ok(())
                    })),
                    &mut token,
                )
                .map_err(|error| failure("add_NewWindowRequested", &error))?;

            // **The download is still cancelled here, and now it is also
            // reported** (方案 §0: 「取消并外开可重放的 GET URL,不可重放者提示无法
            // 下载」). `SetCancel` cannot be decided later, so the refusal is
            // unconditional and the *answer* — hand the address to the machine's
            // browser, or raise the sheet — is the caller's, on its own turn.
            let shared = self.page_events();
            let downloads: ICoreWebView2_4 = webview
                .cast()
                .map_err(|error| failure("ICoreWebView2_4", &error))?;
            downloads
                .add_DownloadStarting(
                    &DownloadStartingEventHandler::create(Box::new(move |_, args| {
                        let Some(args) = args else { return Ok(()) };
                        args.SetCancel(true)?;
                        let (uri, file_name) = match args.DownloadOperation() {
                            Ok(operation) => (
                                read_string(|out| operation.Uri(out)),
                                read_string(|out| operation.ResultFilePath(out)),
                            ),
                            Err(_) => (String::new(), String::new()),
                        };
                        shared.queue_page_event(WebEvent::DownloadStarting { uri, file_name });
                        Ok(())
                    })),
                    &mut token,
                )
                .map_err(|error| failure("add_DownloadStarting", &error))?;

            webview
                .add_PermissionRequested(
                    &PermissionRequestedEventHandler::create(Box::new(move |_, args| {
                        let Some(args) = args else { return Ok(()) };
                        args.SetState(COREWEBVIEW2_PERMISSION_STATE_DENY)?;
                        Ok(())
                    })),
                    &mut token,
                )
                .map_err(|error| failure("add_PermissionRequested", &error))?;

            // **The site's own icon** (the favicon slice, `docs/DESIGN.md` §7.13, §7.7 ②). Announced and
            // never polled, exactly as the title and the address beside it are:
            // the head is rebuilt from what the seat last heard, and the engine
            // is the only thing that knows when a page has swapped its icon.
            //
            // `ICoreWebView2_15` is the interface that carries it, and the cast
            // is made once here rather than inside the callback for the reason
            // the `_12` cast above is made outside its own: a build whose runtime
            // is too old to answer this must fail while the handlers are being
            // installed — before the first navigation — and not silently draw
            // globes for ever.
            let shared = self.page_events();
            let icons: ICoreWebView2_15 = webview
                .cast()
                .map_err(|error| failure("ICoreWebView2_15", &error))?;
            icons
                .add_FaviconChanged(
                    &FaviconChangedEventHandler::create(Box::new(move |view, _| {
                        // The address is read off the sender rather than the
                        // args, because `FaviconChanged`'s args are a bare
                        // `IUnknown` — the event says only *that* it changed.
                        let uri = match view.as_ref().and_then(|view| view.cast().ok()) {
                            Some(view15) => {
                                let view15: ICoreWebView2_15 = view15;
                                read_string(|out| view15.FaviconUri(out))
                            }
                            None => String::new(),
                        };
                        shared.queue_page_event(WebEvent::FaviconChanged { uri });
                        Ok(())
                    })),
                    &mut token,
                )
                .map_err(|error| failure("add_FaviconChanged", &error))?;

            let external: ICoreWebView2_18 = webview
                .cast()
                .map_err(|error| failure("ICoreWebView2_18", &error))?;
            external
                .add_LaunchingExternalUriScheme(
                    &LaunchingExternalUriSchemeEventHandler::create(Box::new(move |_, args| {
                        let Some(args) = args else { return Ok(()) };
                        args.SetCancel(true)?;
                        Ok(())
                    })),
                    &mut token,
                )
                .map_err(|error| failure("add_LaunchingExternalUriScheme", &error))?;

            // ── process lifetime ──────────────────────────────────────────
            let shared = self.page_events();
            webview
                .add_ProcessFailed(
                    &ProcessFailedEventHandler::create(Box::new(move |_, args| {
                        let Some(args) = args else { return Ok(()) };
                        let kind = read::<COREWEBVIEW2_PROCESS_FAILED_KIND>(|out| {
                            args.ProcessFailedKind(out)
                        })
                        .0;
                        let description = match args.cast::<ICoreWebView2ProcessFailedEventArgs2>()
                        {
                            Ok(args2) => read_string(|out| args2.ProcessDescription(out)),
                            Err(_) => String::new(),
                        };
                        shared.queue_page_event(WebEvent::ProcessFailed { kind, description });
                        Ok(())
                    })),
                    &mut token,
                )
                .map_err(|error| failure("add_ProcessFailed", &error))?;

            // ── keyboard and focus ────────────────────────────────────────
            let shared = self.page_events();
            controller
                .add_AcceleratorKeyPressed(
                    &AcceleratorKeyPressedEventHandler::create(Box::new(move |_, args| {
                        let Some(args) = args else { return Ok(()) };
                        let virtual_key = read::<u32>(|out| args.VirtualKey(out)) as u16;
                        let kind =
                            read::<COREWEBVIEW2_KEY_EVENT_KIND>(|out| args.KeyEventKind(out)).0;
                        let (ctrl, shift, alt) = modifiers_down();
                        let chord = WebChord {
                            virtual_key,
                            ctrl,
                            shift,
                            alt,
                            // Win32's accelerator callback has no Command
                            // modifier to report — see `WebChord`'s note.
                            command: false,
                        };
                        // The whole reason this callback matters: it runs on the
                        // window's thread *before* the page sees the key, so a
                        // chord this window owns can be taken back here — and
                        // only here, synchronously.
                        let handled = shared.host_shared.chords.borrow().contains(&chord);
                        if handled {
                            args.SetHandled(true)?;
                        }
                        // 0 = KEY_DOWN, 2 = SYSTEM_KEY_DOWN.
                        let down = kind == 0 || kind == 2;
                        shared.queue_page_event(WebEvent::AcceleratorKey {
                            key: WebKey { chord, down },
                            handled,
                        });
                        Ok(())
                    })),
                    &mut token,
                )
                .map_err(|error| failure("add_AcceleratorKeyPressed", &error))?;

            let shared = self.page_events();
            controller
                .add_MoveFocusRequested(
                    &MoveFocusRequestedEventHandler::create(Box::new(move |_, args| {
                        let Some(args) = args else { return Ok(()) };
                        let reason =
                            read::<COREWEBVIEW2_MOVE_FOCUS_REASON>(|out| args.Reason(out)).0;
                        // The Tab contract: the page walked off its own last
                        // control, and the window takes the keyboard back.
                        args.SetHandled(true)?;
                        shared.queue_page_event(WebEvent::MoveFocusRequested { reason });
                        Ok(())
                    })),
                    &mut token,
                )
                .map_err(|error| failure("add_MoveFocusRequested", &error))?;

            let shared = self.page_events();
            controller
                .add_GotFocus(
                    &FocusChangedEventHandler::create(Box::new(move |_, _| {
                        shared.queue_page_event(WebEvent::GotFocus);
                        Ok(())
                    })),
                    &mut token,
                )
                .map_err(|error| failure("add_GotFocus", &error))?;

            let shared = self.page_events();
            controller
                .add_LostFocus(
                    &FocusChangedEventHandler::create(Box::new(move |_, _| {
                        shared.queue_page_event(WebEvent::LostFocus);
                        Ok(())
                    })),
                    &mut token,
                )
                .map_err(|error| failure("add_LostFocus", &error))?;

            // ── cursor ────────────────────────────────────────────────────
            let shared = self.page_events();
            composition
                .add_CursorChanged(
                    &CursorChangedEventHandler::create(Box::new(move |controller, _| {
                        if let Some(controller) = controller {
                            let mut id = 0u32;
                            let _ = controller.SystemCursorId(&mut id);
                            shared.queue_page_event(WebEvent::CursorChanged {
                                system_cursor_id: id,
                            });
                        }
                        Ok(())
                    })),
                    &mut token,
                )
                .map_err(|error| failure("add_CursorChanged", &error))?;
        }
        Ok(())
    }

    /// The two events that belong to the environment rather than to any one
    /// controller: the browser going away, and a newer one arriving — heard
    /// through the owner's watch on the environment this host was adopted on
    /// ([`crate::ExitWatches`]), never through a handler of this host's own.
    fn attach_environment_events(&mut self) -> Result<(), String> {
        let (profile, entry, lifetime) = self
            .environment_lifetime
            .clone()
            .ok_or_else(|| String::from("no environment to attach to"))?;
        let listener = (Rc::downgrade(&self.shared), self.shared.epoch.get());
        let id = ENVIRONMENTS
            .with(|cell| {
                cell.borrow_mut()
                    .watches
                    .add_pane_listener(&profile, entry, lifetime, listener)
            })
            .ok_or_else(|| {
                format!("the environment of {profile} has no watch for this host to join")
            })?;
        self.environment_events = Some(id);
        Ok(())
    }

    /// **This host leaves the watch it listened to** (R2-10; ticket 6b): it is told
    /// nothing more, and nothing is taken off the environment — the watch's
    /// handlers stay for the owner and the other panes until the environment is
    /// let go of.
    fn take_the_environment_events_off(&mut self) {
        let Some(id) = self.environment_events.take() else {
            return;
        };
        let me = Rc::downgrade(&self.shared);
        ENVIRONMENTS.with(|cell| {
            cell.borrow_mut()
                .watches
                .drop_pane_listener(id, |listener| listener.0.ptr_eq(&me));
        });
    }

    /// **The seat's rectangle inside the parent window**, in physical pixels —
    /// origin as well as size.
    ///
    /// # The origin used to be zero, and that was a defect (user report
    /// 2026-08-25, the right-click menu in the window's corner)
    ///
    /// Visual hosting makes the *visual* carry the placement, and this method
    /// used to take a size alone on that reasoning: the pixels come out of
    /// [`Self::send_mouse`]'s seat-local space and land where the visual's
    /// offset puts them, so an origin of `(0, 0)` cost the drawing nothing.
    /// Gate 3's measurement — a client point `(511, 242)` less the seat origin
    /// `(224, 48)`, divided by the 2.0 device pixel ratio, arriving at the page
    /// as `(143, 97)` — is still true and still the contract, because the point
    /// this host sends is **relative to these bounds** and the caller subtracts
    /// the same origin it passes here.
    ///
    /// What the reasoning missed is everything the engine draws *outside* its
    /// own visual. A context menu, a `<select>` popup, a print dialog and the
    /// IME candidate window are windows the engine positions itself, and the
    /// only thing it can position them against is the parent HWND's screen
    /// rectangle plus **these bounds**: DirectComposition offsets are invisible
    /// to it. With the origin pinned at zero every one of those appeared at the
    /// top-left corner of the whole terminal window, however far from the pane
    /// the press was — photographed on the machine with `Print / Save / Save as
    /// / Full screen` hanging over the files column while the click was three
    /// panes away.
    ///
    /// So the origin is sent, and [`WebHost::send_mouse`]'s doc says the other
    /// half of the same sentence: bounds carry where the seat is, the point
    /// carries where in the seat the pointer is, and neither is asked to mean
    /// the other.
    pub fn set_bounds(&self, x: i32, y: i32, width: u32, height: u32) -> Result<(), String> {
        let Some(controller) = self.controller.as_ref() else {
            return Ok(());
        };
        unsafe { controller.SetBounds(bounds_rect(x, y, width, height)) }
            .map_err(|error| failure("ICoreWebView2Controller::SetBounds", &error))
    }

    /// **How many device pixels one CSS pixel is** — the page's
    /// `devicePixelRatio`, told to the engine rather than discovered by it.
    ///
    /// With [`COREWEBVIEW2_BOUNDS_MODE_USE_RAW_PIXELS`] the bounds this host
    /// sends are physical, so this number is the whole of what the page knows
    /// about the display it is on: it divides the rectangle into CSS pixels and
    /// it is what every raster inside the engine is sized for.
    ///
    /// **The host is the authority for it, and `configure` switches the
    /// engine's own detection off** so that it is the only one. A
    /// composition-hosted controller has no window to be told about a display
    /// change through; what it has is the parent window this host lends it, and
    /// what it does with that is late (see `configure`). The window knows the
    /// moment the scale factor moves, so it is the window that says so — from
    /// `bt_app::Runtime::apply_scale_factor`, and from the first placement a
    /// newly built controller gets.
    ///
    /// A no-op before the controller arrives, like every other setter here.
    pub fn set_rasterization_scale(&self, scale: f64) -> Result<(), String> {
        let Some(controller) = self.controller.as_ref() else {
            return Ok(());
        };
        let controller3: ICoreWebView2Controller3 = controller
            .cast()
            .map_err(|error| failure("ICoreWebView2Controller3", &error))?;
        unsafe { controller3.SetRasterizationScale(scale) }
            .map_err(|error| failure("SetRasterizationScale", &error))
    }

    /// **The parent window moved on the desktop.**
    ///
    /// The engine hangs its own windows — context menu, `<select>` popup, print
    /// dialog, IME candidates — off the parent HWND's screen rectangle plus its
    /// [`Self::set_bounds`]. In composition hosting it receives no window
    /// messages at all, so this call is the only way it learns the first of
    /// those two moved. `WM_MOVE` on the host window is the whole of when to
    /// say it.
    ///
    /// A no-op before the controller arrives, like every other setter here: the
    /// first `set_bounds` after it does is what tells a new controller where it
    /// stands.
    pub fn notify_parent_window_moved(&self) -> Result<(), String> {
        let Some(controller) = self.controller.as_ref() else {
            return Ok(());
        };
        unsafe { controller.NotifyParentWindowPositionChanged() }
            .map_err(|error| failure("NotifyParentWindowPositionChanged", &error))
    }

    /// Show or hide the page.
    ///
    /// Hiding is not decoration: a hidden WebView stops its timers and its
    /// `requestAnimationFrame` entirely — 1 811 ms of CPU and 718 frames over
    /// six seconds visible, **0 and 0** hidden (`w0p-evidence.md` §1 gate 8) —
    /// which is the whole of how a page on a tab nobody is looking at costs
    /// nothing.
    pub fn set_visible(&self, visible: bool) -> Result<(), String> {
        let Some(controller) = self.controller.as_ref() else {
            return Ok(());
        };
        unsafe { controller.SetIsVisible(visible) }
            .map_err(|error| failure("ICoreWebView2Controller::SetIsVisible", &error))
    }

    /// The controller's own visibility, read rather than inferred from the last setter.
    ///
    /// The spare lifecycle uses this for its diagnostics and as the fact that admits a seat to
    /// `Parked`. `None` means there is no controller to ask.
    fn is_visible(&self) -> Result<Option<bool>, String> {
        let Some(controller) = self.controller.as_ref() else {
            return Ok(None);
        };
        let mut visible = BOOL::default();
        unsafe { controller.IsVisible(&mut visible) }
            .map_err(|error| failure("ICoreWebView2Controller::IsVisible", &error))?;
        Ok(Some(visible.as_bool()))
    }

    pub fn navigate(&self, url: &str) -> Result<(), String> {
        let Some(webview) = self.webview.as_ref() else {
            return Ok(());
        };
        let current = read_string(|out| unsafe { webview.Source(out) });
        let (_, displaced) = self
            .shared
            .numbers
            .ask(only_the_fragment_differs(&current, url));
        if let Some(issued) = displaced {
            self.page_events()
                .queue_page_event(WebEvent::NavigationSuperseded { issued });
        }
        let navigated = unsafe { webview.Navigate(&HSTRING::from(url)) }
            .map_err(|error| failure("ICoreWebView2::Navigate", &error));
        // The engine raises the start after the call returns: the number waits for it. A failed
        // call's is said failed, with the engine's words.
        match &navigated {
            Ok(()) => self.shared.numbers.returned(),
            Err(error) => {
                if let Some(issued) = self.shared.numbers.call_failed() {
                    self.page_events()
                        .queue_page_event(WebEvent::NavigationFailed {
                            issued,
                            error: error.clone(),
                        });
                }
            }
        }
        navigated
    }

    /// **Whether a navigation [`Self::navigate`] asks is this host's from the call itself**
    /// (0.5.0 T-05-BROWSER-TOOLS): no — WebView2 names it at the first start after the call
    /// returns, which may never come (see `NavigationNumbers`).
    pub const NUMBERS_AT_THE_CALL: bool = false;

    /// **How many navigations [`Self::navigate`] has asked of the engine** (0.5.0
    /// T-05-BROWSER-TOOLS): the number of the last one, which its [`WebEvent::NavigationStarting`]
    /// and [`WebEvent::NavigationCompleted`] carry as `issued`.
    #[must_use]
    pub fn issued_navigations(&self) -> u64 {
        self.shared.numbers.asked.get()
    }

    pub fn reload(&self) -> Result<(), String> {
        let Some(webview) = self.webview.as_ref() else {
            return Ok(());
        };
        unsafe { webview.Reload() }.map_err(|error| failure("ICoreWebView2::Reload", &error))
    }

    /// Stop whatever is loading. What the reload button turns into while a
    /// navigation is in flight (§7.7 ②).
    pub fn stop(&self) -> Result<(), String> {
        let Some(webview) = self.webview.as_ref() else {
            return Ok(());
        };
        unsafe { webview.Stop() }.map_err(|error| failure("ICoreWebView2::Stop", &error))
    }

    /// Walk the page's own navigation stack backwards.
    ///
    /// **Not guarded on `CanGoBack` here.** The caller draws the button from
    /// [`WebEvent::HistoryChanged`] and does not offer a press it cannot honour;
    /// a second guard on this side would be a second opinion about the same
    /// stack, read a frame later than the one the reader is looking at.
    pub fn go_back(&self) -> Result<(), String> {
        let Some(webview) = self.webview.as_ref() else {
            return Ok(());
        };
        unsafe { webview.GoBack() }.map_err(|error| failure("ICoreWebView2::GoBack", &error))
    }

    /// The same, forwards.
    pub fn go_forward(&self) -> Result<(), String> {
        let Some(webview) = self.webview.as_ref() else {
            return Ok(());
        };
        unsafe { webview.GoForward() }.map_err(|error| failure("ICoreWebView2::GoForward", &error))
    }

    /// Open the developer tools on this page, in the window the engine keeps for
    /// them.
    ///
    /// A window of the browser's own and not a surface of this one, which is the
    /// whole of what「C-精简」costs here: the tools are the engine's, they are
    /// worth a verb, and they are not worth this window growing a docked panel
    /// it would then have to lay out beside a page.
    pub fn open_dev_tools(&self) -> Result<(), String> {
        let Some(webview) = self.webview.as_ref() else {
            return Ok(());
        };
        unsafe { webview.OpenDevToolsWindow() }
            .map_err(|error| failure("ICoreWebView2::OpenDevToolsWindow", &error))
    }

    /// The page's zoom, as the engine holds it. `1.0` is unzoomed.
    pub fn zoom(&self) -> f64 {
        let Some(controller) = self.controller.as_ref() else {
            return 1.0;
        };
        let factor = read::<f64>(|out| unsafe { controller.ZoomFactor(out) });
        if factor > 0.0 { factor } else { 1.0 }
    }

    /// Set the page's zoom.
    ///
    /// The controller's zoom and not a transform on the visual: a scaled visual
    /// would resample the page's own raster, and what a reader asks for when
    /// they zoom a document is more text laid out larger, not the same text
    /// magnified.
    pub fn set_zoom(&self, factor: f64) -> Result<(), String> {
        let Some(controller) = self.controller.as_ref() else {
            return Ok(());
        };
        unsafe { controller.SetZoomFactor(factor) }
            .map_err(|error| failure("ICoreWebView2Controller::SetZoomFactor", &error))
    }

    /// Start — or restart — a find session over the page.
    ///
    /// The engine's own find dialog is suppressed, because the box a reader is
    /// typing into is this window's search capsule (§7.7 ②: 「第二个 host,不是第
    /// 二份实现」). Every count that comes back arrives as
    /// [`WebEvent::FindMatches`]; nothing here is polled, for
    /// [`WebEvent::HistoryChanged`]'s reason.
    pub fn find(&self, term: &str, case_sensitive: bool) -> Result<(), String> {
        let Some(find) = self.find_session()? else {
            return Ok(());
        };
        let environment: ICoreWebView2Environment15 = self
            .environment
            .as_ref()
            .ok_or_else(|| String::from("no environment to make find options from"))?
            .cast()
            .map_err(|error| failure("ICoreWebView2Environment15", &error))?;
        unsafe {
            let options = environment
                .CreateFindOptions()
                .map_err(|error| failure("CreateFindOptions", &error))?;
            options
                .SetFindTerm(&HSTRING::from(term))
                .map_err(|error| failure("SetFindTerm", &error))?;
            options
                .SetIsCaseSensitive(case_sensitive)
                .map_err(|error| failure("SetIsCaseSensitive", &error))?;
            options
                .SetShouldHighlightAllMatches(true)
                .map_err(|error| failure("SetShouldHighlightAllMatches", &error))?;
            options
                .SetSuppressDefaultFindDialog(true)
                .map_err(|error| failure("SetSuppressDefaultFindDialog", &error))?;
            let shared = self.page_events();
            let session = find.clone();
            find.Start(
                &options,
                &FindStartCompletedHandler::create(Box::new(move |_| {
                    shared.queue_page_event(WebEvent::FindMatches {
                        count: read::<i32>(|out| session.MatchCount(out)),
                        active: read::<i32>(|out| session.ActiveMatchIndex(out)),
                    });
                    Ok(())
                })),
            )
            .map_err(|error| failure("ICoreWebView2Find::Start", &error))
        }
    }

    /// Walk to the next match, or the previous one. Both wrap, which is what the
    /// capsule's own walk does.
    pub fn find_step(&self, forwards: bool) -> Result<(), String> {
        let Some(find) = self.find_session()? else {
            return Ok(());
        };
        unsafe {
            if forwards {
                find.FindNext()
            } else {
                find.FindPrevious()
            }
        }
        .map_err(|error| failure("ICoreWebView2Find::FindNext", &error))
    }

    /// End the find session and take the page's highlights off.
    pub fn find_stop(&self) -> Result<(), String> {
        let Some(find) = self.find_session()? else {
            return Ok(());
        };
        unsafe { find.Stop() }.map_err(|error| failure("ICoreWebView2Find::Stop", &error))
    }

    /// The page's find session, with its two counters' events attached once.
    ///
    /// `Ok(None)` means there is no controller yet — the seat is still coming
    /// up, and a find asked for before the page exists is a find with nothing to
    /// search. A runtime too old to carry `ICoreWebView2_28` is an `Err`, said
    /// out loud rather than silently answering zero: "no matches" and "this
    /// build cannot count" are two different things and only one of them is
    /// about the page.
    fn find_session(&self) -> Result<Option<ICoreWebView2Find>, String> {
        let Some(webview) = self.webview.as_ref() else {
            return Ok(None);
        };
        let view28: ICoreWebView2_28 = webview
            .cast()
            .map_err(|error| failure("ICoreWebView2_28", &error))?;
        let find =
            unsafe { view28.Find() }.map_err(|error| failure("ICoreWebView2::Find", &error))?;
        if self.find_attached.replace(true) {
            return Ok(Some(find));
        }
        let mut token = 0i64;
        unsafe {
            let shared = self.page_events();
            find.add_MatchCountChanged(
                &FindMatchCountChangedEventHandler::create(Box::new(move |session, _| {
                    if let Some(session) = session.as_ref() {
                        shared.queue_page_event(WebEvent::FindMatches {
                            count: read::<i32>(|out| session.MatchCount(out)),
                            active: read::<i32>(|out| session.ActiveMatchIndex(out)),
                        });
                    }
                    Ok(())
                })),
                &mut token,
            )
            .map_err(|error| failure("add_MatchCountChanged", &error))?;
            let shared = self.page_events();
            find.add_ActiveMatchIndexChanged(
                &FindActiveMatchIndexChangedEventHandler::create(Box::new(move |session, _| {
                    if let Some(session) = session.as_ref() {
                        shared.queue_page_event(WebEvent::FindMatches {
                            count: read::<i32>(|out| session.MatchCount(out)),
                            active: read::<i32>(|out| session.ActiveMatchIndex(out)),
                        });
                    }
                    Ok(())
                })),
                &mut token,
            )
            .map_err(|error| failure("add_ActiveMatchIndexChanged", &error))?;
        }
        Ok(Some(find))
    }

    /// Put the keyboard inside the page.
    pub fn focus_page(&self) -> Result<(), String> {
        let Some(controller) = self.controller.as_ref() else {
            return Ok(());
        };
        unsafe { controller.MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC) }
            .map_err(|error| failure("ICoreWebView2Controller::MoveFocus", &error))
    }

    pub fn browser_process_id(&self) -> u32 {
        let Some(webview) = self.webview.as_ref() else {
            return 0;
        };
        read::<u32>(|out| unsafe { webview.BrowserProcessId(out) })
    }

    /// Forward one mouse event. `point` is **seat-local** physical pixels — the
    /// caller subtracts the seat's origin, because the caller is the only one
    /// that knows where the seat is this frame.
    ///
    /// It is the same origin the caller hands [`Self::set_bounds`], and that is
    /// the whole of the coordinate contract: the bounds say where the seat is in
    /// the window, this point says where in the seat the pointer is. The engine
    /// adds them back together itself when it has to name a screen position —
    /// which is what a context menu is.
    pub fn send_mouse(
        &self,
        event: WebMouseEvent,
        point: (i32, i32),
        buttons_down: u32,
    ) -> Result<(), String> {
        let Some(composition) = self.composition.as_ref() else {
            return Ok(());
        };
        unsafe {
            composition.SendMouseInput(
                event.kind(),
                COREWEBVIEW2_MOUSE_EVENT_VIRTUAL_KEYS(buttons_down as i32),
                event.data(),
                POINT {
                    x: point.0,
                    y: point.1,
                },
            )
        }
        .map_err(|error| failure(&format!("SendMouseInput({})", event.name()), &error))
    }

    /// **Ask the engine for a picture of what is on its glass** (W2 slice ⑥).
    ///
    /// `CapturePreview` is the only pixel channel the SDK offers a hosted page
    /// (`plan.md` §1's second row), and it has three properties this signature is
    /// shaped around:
    ///
    /// * **It is asynchronous, and the wait is not the caller's to make.** The
    ///   measured latency is 33–85 ms depending on the viewport
    ///   (`w0p-evidence` gate 11), and a window that pumped its own messages
    ///   until the answer came would run the whole application re-entrantly —
    ///   the same reason nothing else in this file blocks. So this returns the
    ///   moment the ask is made, and the picture arrives later as
    ///   [`WebEvent::Captured`]. The synchronous half measured **0.115 ms**,
    ///   which is what the caller's frame actually pays.
    /// * **It has no size parameter.** What comes back is the viewport, at the
    ///   size the controller was last given. Anything smaller is the caller's
    ///   resample.
    /// * **A hidden WebView never answers at all.** Measured three times across
    ///   two re-verification runs: the completion handler is not called and the
    ///   ask simply hangs. So the caller must not ask unless the page is on the
    ///   glass, and this cannot check that for it — `SetIsVisible` is state the
    ///   caller owns.
    ///
    /// PNG rather than JPEG: the two encode at the same speed (63.9 ms against
    /// 64.0 at pane size) and one of them is lossless.
    pub fn capture_preview(&self) -> Result<(), String> {
        use windows::Win32::Foundation::HGLOBAL;
        use windows::Win32::System::Com::StructuredStorage::CreateStreamOnHGlobal;
        let Some(webview) = self.webview.as_ref() else {
            return Ok(());
        };
        let stream = unsafe { CreateStreamOnHGlobal(HGLOBAL::default(), true) }
            .map_err(|error| failure("CreateStreamOnHGlobal", &error))?;
        let shared = self.page_events();
        // The stream is moved into the handler rather than kept here: the only
        // moment its bytes are wanted is the moment the engine says it has
        // finished writing them, and a stream held on `self` would be a second
        // owner of a buffer whose life is exactly one call long.
        let sink = stream.clone();
        let handler = CapturePreviewCompletedHandler::create(Box::new(
            move |result: windows::core::Result<()>| {
                let png = result.ok().and_then(|()| read_stream(&sink));
                shared.queue_page_event(WebEvent::Captured { png });
                Ok(())
            },
        ));
        unsafe {
            webview.CapturePreview(
                COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG,
                &stream,
                &handler,
            )
        }
        .map_err(|error| failure("CapturePreview", &error))
    }

    /// **A picture of the page for a browser tool** (0.5.0 T-05-BROWSER-TOOLS): the same
    /// `CapturePreview` as [`Self::capture_preview`], with its own ask, so a tool's picture and a
    /// thumbnail's never answer each other, encoded as `format` says ([`crate::PictureFormat`]).
    /// Answered as [`WebEvent::PagePicture`]. A hidden page never answers (see
    /// [`Self::capture_preview`]), so the caller asks only for a page on the glass.
    pub fn take_page_picture(&self, ask: u64, format: crate::PictureFormat) -> Result<(), String> {
        use windows::Win32::Foundation::HGLOBAL;
        use windows::Win32::System::Com::StructuredStorage::CreateStreamOnHGlobal;
        let Some(webview) = self.webview.as_ref() else {
            return Err("the page has no engine yet".to_owned());
        };
        let stream = unsafe { CreateStreamOnHGlobal(HGLOBAL::default(), true) }
            .map_err(|error| failure("CreateStreamOnHGlobal", &error))?;
        let shared = self.page_events();
        let sink = stream.clone();
        let handler = CapturePreviewCompletedHandler::create(Box::new(
            move |result: windows::core::Result<()>| {
                let bytes = result.ok().and_then(|()| read_stream(&sink));
                shared.queue_page_event(WebEvent::PagePicture { ask, bytes });
                Ok(())
            },
        ));
        unsafe {
            webview.CapturePreview(
                match format {
                    crate::PictureFormat::Jpeg => COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_JPEG,
                    crate::PictureFormat::Png => COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG,
                },
                &stream,
                &handler,
            )
        }
        .map_err(|error| failure("CapturePreview", &error))
    }

    /// **Run the page tools' script on the page, in Folio's own world** (0.5.0
    /// T-05-BROWSER-TOOLS; [`crate::page_tools`]), through `CallDevToolsProtocolMethod`, the
    /// host's own channel to its engine: no debugging endpoint is opened or used, so a named
    /// profile's page, which has none, is reached the same way. The frame tree names the main
    /// frame and its document's loader; **one isolated world per document** — made the first time
    /// a document is asked, and asked again while that document stands, so what a read kept in it
    /// is there for its act; a document that went took its world with it, and the script, asked in
    /// a fresh one, finds nothing kept. Answered once as [`WebEvent::PageTool`], with the script's
    /// JSON text or why there is none.
    pub fn run_page_tool(&self, ask: u64, request: &str) -> Result<(), String> {
        let Some(webview) = self.webview.as_ref() else {
            return Err("the page has no engine yet".to_owned());
        };
        let shared = self.page_events();
        let tell: Rc<dyn Fn(Result<String, String>)> = Rc::new(move |answer| {
            shared.queue_page_event(WebEvent::PageTool { ask, answer });
        });
        let expression: Rc<str> = crate::page_tools::expression(request).into();
        let view = webview.clone();
        let world = Rc::clone(&self.tool_world);
        let told = Rc::clone(&tell);
        call_devtools(
            webview,
            "Page.getFrameTree",
            "{}",
            Box::new(move |answer| {
                let document = match answer.and_then(|json| crate::page_tools::main_frame_of(&json))
                {
                    Ok(document) => document,
                    Err(why) => return told(Err(why)),
                };
                let standing = world
                    .borrow()
                    .as_ref()
                    .filter(|(frame, loader, _)| (frame, loader) == (&document.0, &document.1))
                    .map(|(_, _, context)| *context);
                let asked = match standing {
                    Some(context) => evaluate_in_world(
                        &view,
                        context,
                        &expression,
                        Some((document, Rc::clone(&world))),
                        Rc::clone(&told),
                    ),
                    None => make_world_and_evaluate(
                        &view,
                        document,
                        Rc::clone(&world),
                        Rc::clone(&expression),
                        Rc::clone(&told),
                    ),
                };
                if let Err(why) = asked {
                    told(Err(why));
                }
            }),
        )
    }

    /// **Where the page is now**, as the engine holds it (`ICoreWebView2::Source`) — read at the
    /// moment it is asked, never from an event (0.5.0 T-05-BROWSER-TOOLS: the social-site check
    /// is made on this, at the moment of acting). `None` with no engine.
    #[must_use]
    pub fn current_address(&self) -> Option<String> {
        let webview = self.webview.as_ref()?;
        Some(read_string(|out| unsafe { webview.Source(out) }))
    }

    /// **Ask the engine for the icon the page is wearing** (the favicon slice, `docs/DESIGN.md` §7.13).
    ///
    /// Asked rather than pushed, and asked only after
    /// [`WebEvent::FaviconChanged`] has said there is something new: the engine
    /// re-reads the resource each time, so a caller that asked on its own clock
    /// would be paying for an answer it already had.
    ///
    /// Three things this signature is shaped around, and two of them are
    /// [`Self::capture_preview`]'s:
    ///
    /// * **It is asynchronous**, so this returns the moment the ask is made and
    ///   the picture arrives as [`WebEvent::Favicon`].
    /// * **The stream is the engine's**, not the caller's — unlike
    ///   `CapturePreview`, which is handed one to write into. So there is no
    ///   `CreateStreamOnHGlobal` here; the completion hands over a stream that
    ///   is already full.
    /// * **PNG and not JPEG**, and here that is not a tie broken on speed. What
    ///   a site actually served is very often an `.ico`, a format nothing in
    ///   this workspace can decode; asking for PNG makes the engine re-encode
    ///   whatever it holds, which is how the `.ico` problem stops being ours.
    ///   Lossless also matters at this size in a way it does not for a
    ///   thumbnail: fourteen pixels of a drawing have no detail to spare.
    pub fn get_favicon(&self) -> Result<(), String> {
        let Some(webview) = self.webview.as_ref() else {
            return Ok(());
        };
        let icons: ICoreWebView2_15 = webview
            .cast()
            .map_err(|error| failure("ICoreWebView2_15", &error))?;
        let shared = self.page_events();
        let handler = GetFaviconCompletedHandler::create(Box::new(
            move |result: windows::core::Result<()>,
                  stream: Option<windows::Win32::System::Com::IStream>| {
                let png = result
                    .ok()
                    .and_then(|()| stream.as_ref().and_then(read_stream));
                shared.queue_page_event(WebEvent::Favicon { png });
                Ok(())
            },
        ));
        unsafe { icons.GetFavicon(COREWEBVIEW2_FAVICON_IMAGE_FORMAT_PNG, &handler) }
            .map_err(|error| failure("GetFavicon", &error))
    }

    /// Close a controller that arrived for a generation nobody wants any more.
    ///
    /// **Closed and not simply dropped.** The controller is real and running:
    /// letting the last reference go leaves a browser process tree with nobody
    /// pointing at it, which is the leak the generation token exists to prevent
    /// rather than to cause.
    ///
    /// **Kept until it answers** (0.4.5 ticket 60). The creation callback cannot
    /// be cancelled, so a slot let go of before its answer used to take the
    /// controller down with the callback, unclosed; it is an orphan now, and
    /// whatever it delivers is closed here the next time anybody closes.
    pub fn close_pending_controller(&mut self) {
        self.controllers.close_pending(close_orphan);
    }

    /// **Close what generation `generation`'s controller creation call delivered** (Codex review
    /// of T-05-BROWSER-PROFILES, second pass, item 1): its slot, if it is still the pending one,
    /// becomes an orphan, and every orphan that has answered is closed. A later generation's
    /// pending slot is not this answer's to touch.
    pub fn close_orphan_controller(&mut self, generation: u64) {
        self.controllers.close_orphan_of(generation, close_orphan);
    }

    /// **Whether a creation call nobody will adopt has still not answered**
    /// (0.4.5 ticket 60). A seat on its way out that is not a page's — the
    /// spare — keeps being advanced until this is false or its wait runs out.
    #[must_use]
    pub fn has_orphans(&self) -> bool {
        self.controllers.has_orphans()
    }

    /// **Whether the engine has said something nobody has read yet** (0.4.5
    /// ticket 60). The spare is drained only on a quiet turn while it is being
    /// made, and this is what tells the clock a turn is owed.
    #[must_use]
    pub fn has_events(&self) -> bool {
        !self.shared.events.borrow().is_empty()
    }

    /// Close the controller. The browser process goes on living until it says
    /// otherwise — which is what the caller's state machine is waiting for.
    ///
    /// **And let go of everything else install created** ([`WEB_CLOSE_STEPS`]).
    /// What stood here closed the controller and dropped two interfaces, which
    /// is three of the seven things a live seat holds; the other four were each
    /// a defect of their own, and each of them is a row of that table now
    /// rather than a line somebody has to remember to write.
    ///
    /// **And what the controller said is let go of with it** (Codex review of
    /// T-05-BROWSER-PROFILES, P2): the host moves to the next epoch first, so a page event
    /// the closed controller queued and nobody read yet, or raises while it closes or after,
    /// is never read as the next controller's. The answers to this host's asks for an
    /// environment and a controller stay: the caller's machine answers those by their
    /// generation, and an orphan controller's answer is what closes it.
    pub fn close(&mut self) {
        self.shared.epoch.set(self.shared.epoch.get() + 1);
        self.shared.numbers.abandon();
        self.shared
            .events
            .borrow_mut()
            .retain(|(epoch, _)| epoch.is_none());
        for step in WEB_CLOSE_STEPS {
            match step {
                CloseStep::Controller => self.close_the_controller(),
                // Closing the controller already dropped these two; the rows
                // exist because the *set* is what has to be right, and a
                // controller that refused to close must not leave them behind.
                CloseStep::Composition => self.composition = None,
                CloseStep::Webview => self.webview = None,
                CloseStep::EnvironmentEvents => self.take_the_environment_events_off(),
                CloseStep::CachedEnvironment => {
                    self.environment = None;
                    self.leave_environment();
                }
                CloseStep::PendingController => self.close_pending_controller(),
                CloseStep::FindLatch => self.find_attached.set(false),
            }
        }
    }

    /// The controller alone, closed and let go of.
    ///
    /// Shared by [`Self::close`] and by install's own rollback, which owes the
    /// controller and nothing else: a host whose install failed has no
    /// environment subscriptions to take off except the ones
    /// [`install_rollback`] names.
    fn close_the_controller(&mut self) {
        self.shared.numbers.abandon();
        if let Some(controller) = self.controller.take() {
            let _ = unsafe { controller.Close() };
        }
        self.composition = None;
        self.webview = None;
    }
}

/// Everything an `IStream` holds, from its start.
///
/// `None` rather than an error string: the one caller is a completion handler,
/// which has nowhere to report to and one thing to say — there is a picture, or
/// there is not.
#[cfg(windows)]
fn read_stream(stream: &windows::Win32::System::Com::IStream) -> Option<Vec<u8>> {
    use windows::Win32::System::Com::{STREAM_SEEK_END, STREAM_SEEK_SET};
    let mut length = 0u64;
    unsafe { stream.Seek(0, STREAM_SEEK_END, Some(&mut length)) }.ok()?;
    unsafe { stream.Seek(0, STREAM_SEEK_SET, None) }.ok()?;
    let mut bytes = vec![0u8; usize::try_from(length).ok()?];
    let mut read = 0u32;
    unsafe {
        stream.Read(
            bytes.as_mut_ptr().cast(),
            u32::try_from(bytes.len()).ok()?,
            Some(&mut read),
        )
    }
    .ok()
    .ok()?;
    bytes.truncate(read as usize);
    Some(bytes)
}

/// Which modifiers are physically down right now.
///
/// `AcceleratorKeyPressed` hands over the key but not the modifier state, so
/// the host has to read it — and reads it here, once, rather than at the two
/// places that would eventually disagree.
#[cfg(windows)]
fn modifiers_down() -> (bool, bool, bool) {
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_CONTROL, VK_MENU, VK_SHIFT};
    let down = |vk: windows::Win32::UI::Input::KeyboardAndMouse::VIRTUAL_KEY| {
        (unsafe { GetKeyState(i32::from(vk.0)) } as u16 & 0x8000) != 0
    };
    (down(VK_CONTROL), down(VK_SHIFT), down(VK_MENU))
}

/// **One seat's rectangle in the parent window's client space**, as the engine
/// is given it.
///
/// A function of four numbers, held apart from the COM call so that the one
/// thing this repository got wrong about it can be held by a test: the origin.
/// See [`WebHost::set_bounds`] for what pinning it at zero cost.
#[cfg(windows)]
fn bounds_rect(x: i32, y: i32, width: u32, height: u32) -> RECT {
    RECT {
        left: x,
        top: y,
        right: x + width as i32,
        bottom: y + height as i32,
    }
}

/// **The rectangle the engine is given carries the seat's origin.**
#[cfg(all(test, windows))]
#[path = "environment_watch_tests.rs"]
mod environment_watch_tests;

#[cfg(all(test, windows))]
mod bounds_geometry_tests {
    use super::*;

    /// RED — **the engine is told where the seat is, not only how big it is**
    /// (user report 2026-08-25: the page's own right-click menu opened in the
    /// window's top-left corner, panes away from the press).
    ///
    /// This is the whole of the defect, held as arithmetic. The engine positions
    /// every window it owns — context menu, `<select>` popup, print dialog, IME
    /// candidates — at the parent HWND's screen origin plus these bounds, and a
    /// DirectComposition offset is a thing it cannot see. So a rectangle whose
    /// `left`/`top` are zero says "this seat begins at the window's corner", and
    /// the menu obeys.
    ///
    /// RED GATE: put `left: 0, top: 0` back into [`bounds_rect`] — which is
    /// exactly what stood here until this ticket — and the first two assertions
    /// fail while the size ones still pass, which is precisely how the defect
    /// hid: everything that was *drawn* stayed right.
    #[test]
    fn the_bounds_the_engine_is_given_begin_at_the_seat_and_not_at_the_window() {
        // The measurement gate 3 took, and the seat it took it in: a pane whose
        // origin inside the window is (224, 48).
        let rect = bounds_rect(224, 48, 800, 600);
        assert_eq!(rect.left, 224, "the engine is told where the seat begins");
        assert_eq!(rect.top, 48, "on both axes");
        assert_eq!(rect.right, 1024, "and the far edge follows the origin");
        assert_eq!(rect.bottom, 648);
        assert_eq!(rect.right - rect.left, 800, "the size is unchanged by it");
        assert_eq!(rect.bottom - rect.top, 600);
    }

    /// A seat at the window's own corner is the one case the old spelling got
    /// right, and it still has to be right — otherwise a fix that only ever
    /// added an offset would be untestable against the case it came from.
    #[test]
    fn a_seat_at_the_corner_is_the_rectangle_it_always_was() {
        assert_eq!(
            bounds_rect(0, 0, 1920, 1200),
            RECT {
                left: 0,
                top: 0,
                right: 1920,
                bottom: 1200,
            }
        );
    }
}

/// **The handoff order and its compensation table, held without a browser.**
///
/// The order is the whole safety argument of [`WebHost::rehost`] — a page that
/// changed parent window before its old root visual target was let go composes
/// into a visual belonging to a window it is no longer in — and it is exactly
/// the thing a COM call cannot be asked about afterwards. So it is a value here,
/// the executor walks it, and these tests hold it.
/// **What this host decides for the engine, held without a browser.**
///
/// The set is the policy: a WebView2 default this host does not overrule is a
/// decision nobody made, and it is not a thing a COM call can be asked about
/// afterwards. So it is a value here, [`WebHost::configure`] walks it, and this
/// holds it.
#[cfg(all(test, windows))]
mod engine_settings_tests {
    use super::*;

    /// RED (0.4.4 ticket 09) — **a page is told light or dark, and never left on the engine's
    /// own `AUTO`.**
    ///
    /// `AUTO` is WebView2's default and it follows the operating system, which is the very
    /// disagreement with Folio's window the ruling of 2026-09-21 ends: a site in a dark window
    /// drawing its light style because the desktop is light.
    ///
    /// MUTATION: answer `COREWEBVIEW2_PREFERRED_COLOR_SCHEME_AUTO` for either arm of
    /// `preferred_color_scheme` and this fails on that arm.
    #[test]
    fn a_page_is_told_light_or_dark_and_never_left_on_auto() {
        assert_eq!(
            preferred_color_scheme(WebColorScheme::Light),
            COREWEBVIEW2_PREFERRED_COLOR_SCHEME_LIGHT
        );
        assert_eq!(
            preferred_color_scheme(WebColorScheme::Dark),
            COREWEBVIEW2_PREFERRED_COLOR_SCHEME_DARK
        );
        for scheme in [WebColorScheme::Light, WebColorScheme::Dark] {
            assert_ne!(
                preferred_color_scheme(scheme),
                COREWEBVIEW2_PREFERRED_COLOR_SCHEME_AUTO
            );
        }
    }

    /// RED — **the switch set, and the two that were missing from it.**
    ///
    /// Release audit 2026-08-27 (Codex 漏 10): `rg 'IsGeneralAutofillEnabled|IsPasswordAutosaveEnabled'`
    /// over this file returned nothing, so a persistent profile under
    /// `%LOCALAPPDATA%\Folio\WebView2` was saving form data and whatever password
    /// autosave defaulted to on that machine. Both are now decided here.
    ///
    /// MUTATIONS: drop either autofill row and this fails; flip `DevTools` off
    /// and the `Developer tools` verb becomes a button that does nothing; flip
    /// `WebMessage` or `HostObjects` on and slice ①'s "hosts a page and offers it
    /// nothing" stops being true. Every one of those is a change somebody should
    /// have to type twice.
    #[test]
    fn the_engine_is_configured_with_exactly_these_switches() {
        assert_eq!(
            WEB_SETTINGS,
            [
                (WebSetting::WebMessage, false),
                (WebSetting::HostObjects, false),
                (WebSetting::StatusBar, false),
                (WebSetting::DevTools, true),
                (WebSetting::DefaultContextMenus, false),
                (WebSetting::GeneralAutofill, false),
                (WebSetting::PasswordAutosave, false),
                (WebSetting::Script, true),
                (WebSetting::DefaultScriptDialogs, false),
            ]
        );
    }

    /// RED — **a page cannot hold the seat with its own dialogs** (R1-21).
    ///
    /// The table set neither the script switch nor the dialog one, so both were
    /// whatever the engine on the machine happened to default to — and the
    /// engine's default for dialogs is the browser's, which is a modal window
    /// the page opens and can open again the moment it is dismissed. Script
    /// stays on, because the seat is a browser as well as a viewer; the dialogs
    /// go, and the host answers them instead.
    ///
    /// RED GATE: take either row out of [`WEB_SETTINGS`] and this fails, which
    /// on the machine is `while (true) alert('')` in a previewed page.
    #[test]
    fn script_stays_on_and_the_engines_own_dialogs_do_not() {
        assert!(
            WEB_SETTINGS.contains(&(WebSetting::Script, true)),
            "a seat that is also a browser runs the page's script"
        );
        assert!(
            WEB_SETTINGS.contains(&(WebSetting::DefaultScriptDialogs, false)),
            "and answers the page's dialogs itself rather than letting it open one"
        );
        // The switch alone is only half of it: with the engine's dialogs off and
        // nobody answering `ScriptDialogOpening`, a page's `alert` never
        // returns. So the guard names both.
        assert_eq!(
            WebSetting::DefaultScriptDialogs.rule(),
            WebSettingRule::Guard,
            "a build that will not take it opens no local file"
        );
    }

    /// RED — **every switch is set through the lowest interface that carries
    /// it** (R2-16).
    ///
    /// The loop stood inside one `ICoreWebView2Settings4` cast, and the cast
    /// failing was the whole table failing: a runtime without that interface
    /// applied not one of the seven, including the two that shut the page's
    /// channel to the host and that have lived on the base interface since the
    /// first runtime there was.
    ///
    /// RED GATE: answer `"ICoreWebView2Settings4"` for every row — which is
    /// what the code did — and the first assertion fails for seven of the nine.
    #[test]
    fn every_switch_names_the_lowest_interface_that_carries_it() {
        for (setting, _) in WEB_SETTINGS {
            let expected = match setting {
                WebSetting::GeneralAutofill | WebSetting::PasswordAutosave => {
                    "ICoreWebView2Settings4"
                }
                _ => "ICoreWebView2Settings",
            };
            assert_eq!(setting.interface(), expected, "{}", setting.api());
        }
        // And what a refusal costs is a decision per row rather than one for the
        // table: nothing that files what a person typed is ever a preference.
        for (setting, _) in WEB_SETTINGS {
            if matches!(
                setting,
                WebSetting::WebMessage
                    | WebSetting::HostObjects
                    | WebSetting::GeneralAutofill
                    | WebSetting::PasswordAutosave
            ) {
                assert_eq!(
                    setting.rule(),
                    WebSettingRule::Required,
                    "{} is not a switch a seat may go without",
                    setting.api()
                );
            }
        }
    }

    /// RED — **nothing that saves what a person typed is left to a default.**
    ///
    /// The switch-set test above pins the whole table and would have to be
    /// re-typed to change any of it; this one says the *reason* out loud, so a
    /// future row added to the table cannot quietly be a saving one.
    #[test]
    fn no_switch_that_would_file_what_a_person_typed_is_on() {
        for (setting, value) in WEB_SETTINGS {
            if matches!(
                setting,
                WebSetting::GeneralAutofill | WebSetting::PasswordAutosave
            ) {
                assert!(
                    !value,
                    "{} would save into the persistent profile directory",
                    setting.api()
                );
            }
        }
    }

    /// Every switch names the engine method it is set through, and no two name
    /// the same one — a failure that could not say which call refused would be a
    /// failure nobody could act on.
    #[test]
    fn every_switch_names_one_engine_method_of_its_own() {
        let mut named: Vec<&str> = WEB_SETTINGS
            .iter()
            .map(|(setting, _)| setting.api())
            .collect();
        assert!(named.iter().all(|api| api.starts_with("Set")));
        named.sort_unstable();
        let count = named.len();
        named.dedup();
        assert_eq!(named.len(), count, "two switches share one method name");
    }

    /// Every option an environment is created with, read back through the COM
    /// interfaces the runtime itself reads them through, in a fixed order: the
    /// command line first, the scrollbar style last.
    fn read_back(options: &ICoreWebView2EnvironmentOptions) -> Vec<(&'static str, String)> {
        fn text(get: impl FnOnce(*mut PWSTR) -> windows::core::Result<()>) -> String {
            let mut value = PWSTR::null();
            get(&mut value).expect("the options answer");
            take_pwstr(value)
        }
        fn flag(get: impl FnOnce(*mut BOOL) -> windows::core::Result<()>) -> String {
            let mut value = BOOL::default();
            get(&mut value).expect("the options answer");
            value.as_bool().to_string()
        }
        let two: ICoreWebView2EnvironmentOptions2 = options.cast().expect("options 2");
        let three: ICoreWebView2EnvironmentOptions3 = options.cast().expect("options 3");
        let four: ICoreWebView2EnvironmentOptions4 = options.cast().expect("options 4");
        let five: ICoreWebView2EnvironmentOptions5 = options.cast().expect("options 5");
        let six: ICoreWebView2EnvironmentOptions6 = options.cast().expect("options 6");
        let seven: ICoreWebView2EnvironmentOptions7 = options.cast().expect("options 7");
        let eight: ICoreWebView2EnvironmentOptions8 = options.cast().expect("options 8");
        let mut schemes = 0u32;
        let mut registrations = std::ptr::null_mut();
        unsafe { four.GetCustomSchemeRegistrations(&mut schemes, &mut registrations) }
            .expect("the options answer");
        let mut search = COREWEBVIEW2_CHANNEL_SEARCH_KIND::default();
        unsafe { seven.ChannelSearchKind(&mut search) }.expect("the options answer");
        let mut channels = COREWEBVIEW2_RELEASE_CHANNELS::default();
        unsafe { seven.ReleaseChannels(&mut channels) }.expect("the options answer");
        let mut scrollbars = COREWEBVIEW2_SCROLLBAR_STYLE::default();
        unsafe { eight.ScrollBarStyle(&mut scrollbars) }.expect("the options answer");
        vec![
            (
                "AdditionalBrowserArguments",
                text(|value| unsafe { options.AdditionalBrowserArguments(value) }),
            ),
            ("Language", text(|value| unsafe { options.Language(value) })),
            (
                "TargetCompatibleBrowserVersion",
                text(|value| unsafe { options.TargetCompatibleBrowserVersion(value) }),
            ),
            (
                "AllowSingleSignOnUsingOSPrimaryAccount",
                flag(|value| unsafe { options.AllowSingleSignOnUsingOSPrimaryAccount(value) }),
            ),
            (
                "ExclusiveUserDataFolderAccess",
                flag(|value| unsafe { two.ExclusiveUserDataFolderAccess(value) }),
            ),
            (
                "IsCustomCrashReportingEnabled",
                flag(|value| unsafe { three.IsCustomCrashReportingEnabled(value) }),
            ),
            ("CustomSchemeRegistrations", schemes.to_string()),
            (
                "EnableTrackingPrevention",
                flag(|value| unsafe { five.EnableTrackingPrevention(value) }),
            ),
            (
                "AreBrowserExtensionsEnabled",
                flag(|value| unsafe { six.AreBrowserExtensionsEnabled(value) }),
            ),
            ("ChannelSearchKind", search.0.to_string()),
            ("ReleaseChannels", channels.0.to_string()),
            ("ScrollBarStyle", scrollbars.0.to_string()),
        ]
    }

    /// RED (0.4.5 ticket 40) — **the environment asks the engine for its overlay
    /// scrollbars, and passes no browser arguments.**
    ///
    /// A web pane on Windows drew Chromium's classic 17 px bars beside Folio's own
    /// thin ones. The owner ruled (2026-09-23) that the fix is the engine's
    /// setting and never CSS put into a page; the engine's documented setting is
    /// `ScrollBarStyle`, so the one option that may differ from the runtime's
    /// defaults is that one, and the browser command line stays empty (route B's
    /// claim, held in source by `the_environment_is_created_with_no_browser_arguments_at_all`).
    /// This runs the real producer — `environment_options`, the value
    /// `request_environment` hands to `CreateCoreWebView2EnvironmentWithOptions`
    /// — and reads it back the way the runtime does, through the options
    /// interfaces, next to a default-built set.
    ///
    /// **And since 0.5.0, one argument for one kind of profile** (ticket 6): an
    /// agent's Blank profile asked for with an endpoint is created with
    /// `--remote-debugging-port=0` and nothing else changes; Folio's own, a named
    /// profile and a Blank one without an endpoint write no command line.
    ///
    /// MUTATION: drop the `set_scroll_bar_style` line from `environment_options`
    /// and the style comes back as `COREWEBVIEW2_SCROLLBAR_STYLE_DEFAULT`.
    #[test]
    fn the_environment_asks_for_the_overlay_scrollbars_and_for_no_browser_arguments() {
        let folder = std::env::temp_dir().join("profile");
        let blank = |endpoint| {
            crate::EnvironmentRequest::blank(&folder, "b", endpoint)
                .expect("a Blank named by its root and a plain id")
        };
        for quiet in [
            crate::EnvironmentRequest::named("n".into(), folder.clone()),
            blank(false),
        ] {
            assert_eq!(
                read_back(&environment_options(&quiet)),
                read_back(&environment_options(&crate::EnvironmentRequest::own(
                    folder.clone()
                ))),
                "{:?} is created as Folio's own is",
                quiet.profile()
            );
        }
        let agents = read_back(&environment_options(&blank(true)));
        let built = read_back(&environment_options(&crate::EnvironmentRequest::own(
            folder,
        )));
        assert_eq!(
            agents[0],
            (
                "AdditionalBrowserArguments",
                crate::ENDPOINT_BROWSER_ARGUMENT.to_owned()
            ),
            "an agent's Blank profile has its endpoint"
        );
        assert_eq!(
            agents[1..],
            built[1..],
            "and nothing but its command line differs from Folio's own"
        );
        let default = read_back(&CoreWebView2EnvironmentOptions::default().into());
        let last = built.len() - 1;
        assert_eq!(
            built[last],
            (
                "ScrollBarStyle",
                COREWEBVIEW2_SCROLLBAR_STYLE_FLUENT_OVERLAY.0.to_string()
            ),
            "the engine is asked for the overlay scrollbars"
        );
        assert_eq!(
            default[last],
            (
                "ScrollBarStyle",
                COREWEBVIEW2_SCROLLBAR_STYLE_DEFAULT.0.to_string()
            ),
            "which is not what the runtime would have chosen by itself"
        );
        assert_eq!(
            built[0],
            ("AdditionalBrowserArguments", String::new()),
            "and the browser command line is empty"
        );
        assert_eq!(
            built[..last],
            default[..last],
            "nothing but the scrollbar style differs from the runtime's defaults"
        );
    }
}

/// **The one thing a rule about strings cannot say: that the engine asks it at
/// all** (R1-10).
///
/// Every other test of the resource door is a function of two strings, which is
/// the right shape for a rule and the wrong shape for the finding. What the
/// review actually found was that `NavigationStarting` is raised for the
/// document and for nothing the document contains — so the question this cannot
/// be answered without a runtime is whether an `<img>` and an `<iframe>` in a
/// local page reach a gate at all.
///
/// # It is a probe, and it is `#[ignore]`d for the reason the others are
///
/// It needs a WebView2 runtime, a window and a message pump, which is a
/// question with a different right answer on every machine —
/// `scripts/ci/ignored-tests.txt` states that policy and carries this name. Run
/// it with `cargo test -p bt-platform -- --ignored --nocapture`.
///
/// # It measures the before and the after in one run
///
/// The first pass opens the page behind a gate that allows everything, which is
/// exactly what a seat with no resource door had, and the page reports that the
/// picture outside its folder **loaded**. The second opens the same page behind
/// the folder rule and the same picture reports that it did **not**. Nothing
/// here reaches a share: the stand-in for `\\attacker\share` is a second
/// temporary folder on this disk, because a test that actually ran would be a
/// machine reaching for somebody else's server.
///
/// # It takes nothing from the person running it
///
/// The window is `WS_POPUP` and is never shown, so the foreground is never
/// taken; the profile is a temporary folder of this test's own, so nothing of
/// the user's is read or written; and both windows are destroyed and both
/// folders removed however the run ends.
///
/// # Where it cannot run, it says so; where it fails, it fails alone
///
/// 0.4.11 plan row 8 (T-IGNORED-PROBES-IN-SESSION-0). A machine with no WebView2
/// runtime, or a session DirectComposition gives no device (session 0: a
/// service, an ssh login), cannot host the engine at all; each probe asks both
/// before it makes anything ([`EngineThread::enter`]) and prints a `SKIPPED`
/// line naming which ([`crate::probe_skip`]). And a probe that fails part-way
/// closes its controllers and lets go of the engine on its own thread before
/// that thread ends ([`EngineThread`]'s `Drop`): the environment is cached in a thread-local,
/// and one released by the thread's exit, after a failed assertion had skipped
/// the probe's own last lines, ended the whole test binary with
/// `STATUS_FATAL_USER_CALLBACK_EXCEPTION` (`0xc000041d`, the 0.4.10 RC's G6).
#[cfg(all(test, windows))]
mod webview2_runtime_probe {
    use std::path::{Path, PathBuf};
    use std::time::{Duration, Instant};

    use windows::Win32::Foundation::{E_ACCESSDENIED, HWND, LPARAM, LRESULT, RECT, WPARAM};
    use windows::Win32::Graphics::Gdi::{MONITOR_DEFAULTTONULL, MonitorFromRect};
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
    use windows::Win32::System::Threading::GetCurrentThreadId;
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, EnumWindows,
        GetClassNameW, GetMessageW, GetWindowRect, GetWindowThreadProcessId, IsWindowVisible, MSG,
        PM_REMOVE, PeekMessageW, PostThreadMessageW, RegisterClassW, TranslateMessage, WM_NULL,
        WNDCLASSW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP,
    };
    use windows::core::{BOOL, HSTRING, PCWSTR};

    use super::*;
    use crate::{Compositor, PageVisual};

    /// A one-pixel PNG, so that a picture inside the folder has something real
    /// to load and `onload` is a fact rather than a hope.
    const ONE_PIXEL_PNG: [u8; 67] = [
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44,
        0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F,
        0x15, 0xC4, 0x89, 0x00, 0x00, 0x00, 0x0A, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0x00,
        0x01, 0x00, 0x00, 0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D, 0xB4, 0x00, 0x00, 0x00, 0x00, 0x49,
        0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
    ];

    /// How long any one step of the probe is allowed to say nothing.
    const STEP: Duration = Duration::from_secs(30);

    /// A window that exists and is never shown.
    ///
    /// `WS_POPUP` with no `ShowWindow` never appears and never takes the
    /// foreground, which is the whole of what a controller needs a parent for:
    /// a place to hang its own popups off and a handle to be reparented under.
    struct HiddenWindow(HWND);

    impl HiddenWindow {
        fn open() -> Self {
            let class = HSTRING::from("FolioWebResourceProbe");
            let wnd = WNDCLASSW {
                lpfnWndProc: Some(procedure),
                lpszClassName: PCWSTR(class.as_ptr()),
                ..Default::default()
            };
            // A second registration of one class name answers zero and is not an
            // error worth stopping for: the class from the first pass is still
            // registered and is the one that will be used.
            unsafe { RegisterClassW(&wnd) };
            let hwnd = unsafe {
                CreateWindowExW(
                    WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
                    PCWSTR(class.as_ptr()),
                    PCWSTR(HSTRING::from("").as_ptr()),
                    WS_POPUP,
                    0,
                    0,
                    800,
                    600,
                    None,
                    None,
                    None,
                    None,
                )
            }
            .expect("a window for the probe to host a page in");
            Self(hwnd)
        }

        fn key(&self) -> crate::NativeWindow {
            crate::NativeWindow::from_hwnd(self.0).expect("a real window handle")
        }
    }

    impl Drop for HiddenWindow {
        fn drop(&mut self) {
            let _ = unsafe { DestroyWindow(self.0) };
        }
    }

    unsafe extern "system" fn procedure(hwnd: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        unsafe { DefWindowProcW(hwnd, message, w, l) }
    }

    /// A directory of this test's own, removed however the run ends.
    struct Scratch(PathBuf);

    impl Scratch {
        fn make(tag: &str) -> Self {
            let root = bt_testpath::temp_path(&format!("folio-web-probe-{tag}"));
            let _ = std::fs::remove_dir_all(&root);
            std::fs::create_dir_all(&root).expect("a scratch directory");
            Self(root)
        }

        /// Ticket 048's live-engine scratch stays under this worktree's `target/spare`.
        fn make_in_target(tag: &str) -> Self {
            let root = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../target/spare")
                .join(bt_testpath::unique_name(tag));
            std::fs::create_dir_all(&root).expect("a worktree-local scratch directory");
            Self(root)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// The rule the second and third passes run: the folder the page was opened
    /// in, and the engine's own parts. `folder` is a lower-cased `file:` URL
    /// ending in a slash.
    ///
    /// Deliberately not `bt_app::webnav::resource_request` — that lives in the
    /// crate above this one, and what this probe is measuring is not the rule
    /// but whether the engine asks anybody at all.
    fn inside_the_folder(candidate: &str, folder: &str) -> bool {
        let candidate = candidate.to_lowercase();
        if candidate.starts_with("file:") {
            return candidate.starts_with(folder);
        }
        !candidate.starts_with("http:") && !candidate.starts_with("https:")
    }

    /// The `file:` URL of a path, spelled the one way this product spells one.
    fn file_url(path: &Path) -> String {
        format!("file:///{}", path.display().to_string().replace('\\', "/"))
    }

    /// Turn the pump until `done` answers or the step's budget runs out.
    ///
    /// The pump is the probe's, not winit's: WebView2 delivers every callback on
    /// the thread that made the environment and delivers none of them to a
    /// thread that is not pumping.
    fn pump_until(host: &WebHost, seen: &mut Vec<WebEvent>, done: impl Fn(&[WebEvent]) -> bool) {
        let deadline = Instant::now() + STEP;
        loop {
            turn_the_pump();
            seen.extend(host.drain().into_iter().map(|heard| heard.event));
            if done(seen) {
                return;
            }
            assert!(
                Instant::now() < deadline,
                "the engine said nothing for {STEP:?}; what it had said was {seen:#?}"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Turn the pump for a fixed while, for the answers that arrive after the
    /// one that was waited for — a picture's `onerror` lands after the
    /// document's own navigation has completed.
    fn pump_for(host: &WebHost, seen: &mut Vec<WebEvent>, span: Duration) {
        let until = Instant::now() + span;
        while Instant::now() < until {
            turn_the_pump();
            seen.extend(host.drain().into_iter().map(|heard| heard.event));
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Dispatch whatever this thread has waiting and nothing else.
    ///
    /// Its own function because the teardown needs it with no host to drain:
    /// a controller that has been closed goes on posting to this thread for a
    /// moment, and a thread that stopped dispatching would tear its apartment
    /// down underneath the engine.
    fn turn_the_pump() {
        let mut message = MSG::default();
        while unsafe { PeekMessageW(&mut message, None, 0, 0, PM_REMOVE) }.as_bool() {
            let _ = unsafe { TranslateMessage(&message) };
            unsafe { DispatchMessageW(&message) };
        }
    }

    /// Give the engine a moment to finish what closing started.
    fn settle() {
        let until = Instant::now() + Duration::from_millis(600);
        while Instant::now() < until {
            turn_the_pump();
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// **What a probe owes the thread it runs the engine on, however it ends.**
    ///
    /// The process's environments are held in a thread-local (`ENVIRONMENTS`), so
    /// it is let go of when the probe says so or when its thread ends — and the
    /// second is a crash, not a failure: libtest catches a failed assertion, the
    /// test's thread exits, and the thread-local's destructor releases the
    /// environment after the probe's pump has stopped for good. Measured on the
    /// 0.4.10 RC's G6 run and again for row 8: with the probe's own last lines
    /// (`forget_web_environment` and a turn of the pump) skipped by the panic, the
    /// whole test binary ended `0xc000041d`; the same panic with
    /// `forget_web_environment` alone run first, no pump turned after it, is an
    /// ordinary `FAILED`. So that call is this guard's `Drop`, which runs on the way
    /// out of a failed probe as it does at the end of a green one; the green end
    /// turns the pump after it as well ([`settle`]), which a drop does not, since
    /// a wait only an implicit call runs is one the timing census cannot see
    /// (`docs/plans/TIMING-BOUND-TESTS.tsv`).
    ///
    /// Made first in a probe, so that it is dropped last: after every host,
    /// window and compositor the probe made.
    struct EngineThread(());

    impl EngineThread {
        /// **This thread, ready for the engine** — or `None`, with a `SKIPPED`
        /// line saying why this machine cannot host one ([`cannot_host`]).
        fn enter() -> Option<Self> {
            if let Some(reason) =
                cannot_host(webview2_runtime_version().map(drop), composition_device())
            {
                crate::probe_skip::skipped(&reason);
                return None;
            }
            unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }
                .ok()
                .expect("an apartment for the engine's callbacks");
            // What `main` does at the process's entry, before any environment (ticket 6).
            crate::clear_webview2_overrides();
            Some(Self::torn_down_on_drop())
        }

        /// The guard alone, for the test of its teardown.
        const fn torn_down_on_drop() -> Self {
            Self(())
        }
    }

    impl Drop for EngineThread {
        fn drop(&mut self) {
            // **The environment is let go of before the thread that made it ends.**
            forget_web_environment();
        }
    }

    /// **Whether this process can have a DirectComposition device**: the one
    /// thing every probe here needs that a session can refuse outright.
    fn composition_device() -> windows::core::Result<()> {
        use windows::Win32::Graphics::DirectComposition::{
            DCompositionCreateDevice3, IDCompositionDesktopDevice,
        };
        use windows::core::IUnknown;

        let device: windows::core::Result<IDCompositionDesktopDevice> =
            unsafe { DCompositionCreateDevice3(None::<&IUnknown>) };
        device.map(drop)
    }

    /// **Why this machine cannot host the engine, or `None` when it can**: no
    /// WebView2 runtime, or a session whose DirectComposition answers a device
    /// with `E_ACCESSDENIED` — which is what session 0 answers (the 0.4.10 RC's
    /// G6: `DCompositionCreateDevice3 failed: Access is denied (0x80070005)`).
    ///
    /// Any other refusal of the device is not a place the probe cannot run but a
    /// failure it should report, so it is not a skip: the probe goes on and its
    /// own `Compositor::new` says what was refused.
    fn cannot_host(
        runtime: Result<(), String>,
        device: windows::core::Result<()>,
    ) -> Option<String> {
        if let Err(missing) = runtime {
            return Some(format!("no WebView2 runtime on this machine ({missing})"));
        }
        match device {
            Err(refused) if refused.code() == E_ACCESSDENIED => Some(format!(
                "DirectComposition refused this process a device ({}, 0x{:08X}): this session \
                 has no desktop compositor, as session 0 (a service, an ssh login) has none; \
                 run it in a signed-in desktop session",
                refused.message(),
                refused.code().0 as u32
            )),
            Err(_) | Ok(()) => None,
        }
    }

    /// RED (0.4.11 plan row 8) — **a probe that fails part-way still lets go of
    /// the engine on its own thread before the thread ends**: the guard's
    /// teardown runs on the panic's way out, which is what keeps a failed probe
    /// from ending the whole test binary (`0xc000041d`).
    ///
    /// No engine is needed to see it: forgetting the environment moves the
    /// process's environment epoch, cached or not.
    ///
    /// MUTATION: return early from `EngineThread::drop` while the thread is
    /// panicking (`plant-k8-P1.py`) and the epoch stays where it was.
    #[test]
    fn a_probe_that_fails_lets_go_of_the_engine_before_its_thread_ends() {
        let before = web_environment_epoch();
        let failed = std::panic::catch_unwind(|| {
            let _engine = EngineThread::torn_down_on_drop();
            panic!("a probe's assertion, failed after the engine was made");
        });
        assert!(failed.is_err(), "the probe failed");
        assert_eq!(
            web_environment_epoch(),
            before + 1,
            "the failed probe's thread forgot the cached environment on its way out"
        );
    }

    /// RED (0.4.11 plan row 8) — **a session DirectComposition refuses is a named
    /// skip, a missing runtime is one too, and any other refusal is not**: the
    /// reasons name what was missing and its code, and a device refused for
    /// another reason is left to fail the probe.
    ///
    /// MUTATION: answer a skip for every refusal of the device in `cannot_host`
    /// and the `E_FAIL` row fails.
    #[test]
    fn a_session_without_a_compositor_is_a_named_skip_and_another_refusal_is_not() {
        use windows::Win32::Foundation::E_FAIL;

        let denied = cannot_host(Ok(()), Err(E_ACCESSDENIED.into())).expect("a named skip");
        assert!(
            denied.contains("DirectComposition") && denied.contains("0x80070005"),
            "{denied}"
        );
        assert_eq!(
            cannot_host(Ok(()), Err(E_FAIL.into())),
            None,
            "another refusal is the probe's failure to report, not a skip"
        );
        assert_eq!(
            cannot_host(Ok(()), Ok(())),
            None,
            "a machine that can host one"
        );
        let missing = cannot_host(Err("not installed".to_owned()), Ok(())).expect("a named skip");
        assert!(
            missing.contains("WebView2 runtime") && missing.contains("not installed"),
            "{missing}"
        );
    }

    /// The visible WebView2 top-level windows of the browser process `process` that intersect a
    /// monitor.
    ///
    /// **Attributed by owner** (T-TEST-ORDER-STRAYS): each probe opens its own profile, so its
    /// engine runs in a browser process of its own, and a window is this probe's exactly when
    /// that process owns it. A before/after diff of every `Chrome_WidgetWin_1` window on the
    /// desktop counted the other probe's windows, and any Chromium program's (Edge, an Electron
    /// editor) that opened one meanwhile.
    fn visible_engine_windows_of(process: u32) -> Vec<(usize, RECT)> {
        struct Look {
            process: u32,
            found: Vec<(usize, RECT)>,
        }

        unsafe extern "system" fn keep(window: HWND, state: LPARAM) -> BOOL {
            // SAFETY: `state` points at `look` below for this synchronous enumeration.
            let look = unsafe { &mut *(state.0 as *mut Look) };
            let mut owner = 0u32;
            // SAFETY: the HWND is supplied by EnumWindows and `owner` is a local out parameter.
            unsafe { GetWindowThreadProcessId(window, Some(&mut owner)) };
            if owner != look.process {
                return BOOL(1);
            }
            let mut class = [0u16; 64];
            // SAFETY: the HWND is supplied by EnumWindows and the buffer is writable.
            let length = unsafe { GetClassNameW(window, &mut class) };
            if length <= 0
                || String::from_utf16_lossy(&class[..length as usize]) != "Chrome_WidgetWin_1"
            {
                return BOOL(1);
            }
            // SAFETY: all reads use the live enumerated HWND and a local out parameter.
            if !unsafe { IsWindowVisible(window) }.as_bool() {
                return BOOL(1);
            }
            let mut rect = RECT::default();
            if unsafe { GetWindowRect(window, &mut rect) }.is_err() {
                return BOOL(1);
            }
            // `MONITOR_DEFAULTTONULL` is exactly the intersection question: no nearest-monitor
            // fallback can turn an off-screen rectangle into an on-screen one.
            let monitor = unsafe { MonitorFromRect(&rect, MONITOR_DEFAULTTONULL) };
            if !monitor.is_invalid() {
                look.found.push((window.0 as usize, rect));
            }
            BOOL(1)
        }

        let mut look = Look {
            process,
            found: Vec::new(),
        };
        // SAFETY: `keep` uses `look` only during this synchronous call.
        let _ = unsafe { EnumWindows(Some(keep), LPARAM((&raw mut look) as isize)) };
        look.found
    }

    /// The last title the document gave itself, which is where the page writes
    /// down what loaded and what did not.
    fn title(seen: &[WebEvent]) -> String {
        seen.iter()
            .rev()
            .find_map(|event| match event {
                WebEvent::DocumentTitleChanged { title } => Some(title.clone()),
                _ => None,
            })
            .unwrap_or_default()
    }

    /// **A host its probe closes however the pass ends**, before the window it
    /// was given is destroyed (the window is made first, so it goes last): the
    /// close is the drop, which a failed assertion part-way through a pass runs
    /// too. A green pass then turns the pump ([`settle`]) — the controller goes on
    /// posting to this thread for a moment after it is closed, and a window
    /// destroyed under those messages is where a probe crashes instead of
    /// failing — which the drop does not: a wait only an implicit call runs is one
    /// the timing census cannot see.
    struct ClosingHost(WebHost);

    impl std::ops::Deref for ClosingHost {
        type Target = WebHost;

        fn deref(&self) -> &WebHost {
            &self.0
        }
    }

    impl std::ops::DerefMut for ClosingHost {
        fn deref_mut(&mut self) -> &mut WebHost {
            &mut self.0
        }
    }

    impl Drop for ClosingHost {
        fn drop(&mut self) {
            self.0.close();
        }
    }

    /// What one pass of the probe measured.
    struct Pass {
        /// The last name the document gave itself, which is where the page
        /// writes down what loaded and what did not.
        title: String,
        /// Whether the document itself committed.
        loaded: bool,
        /// Every address the gate was asked about, and what it answered.
        asked: Vec<(String, bool)>,
        guards: WebGuards,
    }

    /// One pass: open the page behind `allow` and answer with what the document
    /// said about itself and what the gate was asked.
    fn open_the_page(
        profile: &Path,
        page_url: &str,
        allow: impl Fn(&str) -> bool + 'static,
    ) -> Pass {
        use crate::admission::{Role, admitted, doors, enter_window_thread, loop_running, role};
        // The engine's doors are owner-thread doors: this test's thread is the window thread.
        if role() != Role::Window {
            assert!(enter_window_thread());
            assert!(loop_running());
        }
        let window = HiddenWindow::open();
        let asked: Rc<RefCell<Vec<(String, bool)>>> = Rc::new(RefCell::new(Vec::new()));
        let log = Rc::clone(&asked);
        let mut host = ClosingHost(WebHost::new(
            Box::new(|_| WebNavigationVerdict::Proceed),
            Box::new(move |candidate| {
                let allowed = allow(candidate);
                log.borrow_mut().push((candidate.to_owned(), allowed));
                if allowed {
                    WebRequestVerdict::Allow
                } else {
                    WebRequestVerdict::Refuse
                }
            }),
            Box::new(|| {}),
        ));
        let mut seen = Vec::new();
        let own = crate::EnvironmentRequest::own(profile.to_path_buf());
        admitted::<doors::WebEnvironment, _>(|token| host.request_environment(token, &own, 1))
            .expect("admitted on the window thread")
            .expect("the environment was asked for");
        pump_until(&host, &mut seen, |events| {
            events
                .iter()
                .any(|event| matches!(event, WebEvent::Environment { .. }))
        });
        admitted::<doors::WebController, _>(|token| {
            host.request_controller(token, window.key(), 1)
        })
        .expect("admitted on the window thread")
        .expect("the controller was asked for");
        pump_until(&host, &mut seen, |events| {
            events
                .iter()
                .any(|event| matches!(event, WebEvent::Controller { .. }))
        });

        let compositor =
            admitted::<doors::CompositorBirth, _>(|token| Compositor::new(token, window.key()))
                .expect("admitted on the window thread")
                .expect("a composition tree");
        let page = PageVisual { tab: 1, seat: 1 };
        compositor.attach_web_visual(page).expect("a web visual");
        let report = host
            .install(&compositor, page, 1)
            .expect("the controller was taken into service");
        host.set_bounds(0, 0, 800, 600).expect("bounds");
        host.set_visible(true).expect("visible");
        admitted::<doors::CompositorCommit, _>(|token| compositor.commit(token))
            .expect("admitted on the window thread")
            .expect("a commit");
        host.navigate(page_url).expect("a navigation");
        pump_until(&host, &mut seen, |events| {
            events
                .iter()
                .any(|event| matches!(event, WebEvent::NavigationCompleted { .. }))
        });
        // The document's own verdicts on its pictures arrive after its
        // navigation has completed, so the pump is turned for a while longer
        // rather than for another event.
        pump_for(&host, &mut seen, Duration::from_secs(2));
        drop(host);
        settle();
        let asked = asked.borrow().clone();
        Pass {
            title: title(&seen),
            loaded: seen.iter().any(
                |event| matches!(event, WebEvent::NavigationCompleted { success, .. } if *success),
            ),
            asked,
            guards: report.guards,
        }
    }

    /// RED (T-SPARE-WEBVIEW-STEALS-INPUT) — **a real spare controller is hidden from creation,
    /// its parent is off every monitor, and `about:blank` still lands inside the existing engine
    /// budget.** No top-level runtime window created by this controller may be both visible and
    /// intersecting a monitor.
    ///
    /// MUTATION: skip the creation callback's `SetIsVisible(false)` and the issuance receipt is
    /// absent (a runtime that defaults true is also caught by the readback/intersection facts).
    #[test]
    #[ignore = "needs a WebView2 runtime, a window and a message pump: run it with --ignored"]
    fn a_parked_spare_is_hidden_and_warms_off_every_monitor() {
        use crate::admission::{Role, admitted, doors, enter_window_thread, loop_running, role};

        let Some(engine) = EngineThread::enter() else {
            return;
        };
        if role() != Role::Window {
            assert!(enter_window_thread());
            assert!(loop_running());
        }

        let hides_before = NEW_CONTROLLER_HIDES.with(std::cell::Cell::get);
        let profile = Scratch::make_in_target("spare-profile");
        let parent = admitted::<doors::CompositorBirth, _>(spare_parent)
            .expect("admitted on the window thread")
            .expect("the spare parent was made")
            .expect("Windows has a spare parent");
        let mut parent_rect = RECT::default();
        unsafe { GetWindowRect(parent.window().as_hwnd(), &mut parent_rect) }
            .expect("the spare parent's screen rectangle");
        assert!(
            unsafe { MonitorFromRect(&parent_rect, MONITOR_DEFAULTTONULL) }.is_invalid(),
            "the spare parent intersects a monitor: {parent_rect:?}"
        );

        let mut host = ClosingHost(WebHost::new(
            Box::new(|_| WebNavigationVerdict::Proceed),
            Box::new(|_| WebRequestVerdict::Allow),
            Box::new(|| {}),
        ));
        let mut seen = Vec::new();
        let own = crate::EnvironmentRequest::own(profile.0.clone());
        admitted::<doors::WebEnvironment, _>(|token| host.request_environment(token, &own, 1))
            .expect("admitted on the window thread")
            .expect("the environment was asked for");
        pump_until(&host, &mut seen, |events| {
            events
                .iter()
                .any(|event| matches!(event, WebEvent::Environment { .. }))
        });
        admitted::<doors::WebController, _>(|token| {
            host.request_controller(token, parent.window(), 1)
        })
        .expect("admitted on the window thread")
        .expect("the controller was asked for");
        pump_until(&host, &mut seen, |events| {
            events
                .iter()
                .any(|event| matches!(event, WebEvent::Controller { .. }))
        });

        let page = PageVisual { tab: 1, seat: 1 };
        parent
            .compositor()
            .attach_web_visual(page)
            .expect("a web visual for the spare");
        host.install(parent.compositor(), page, 1)
            .expect("the controller was taken into service");
        let initial_visibility = host.is_visible().expect("the controller's visibility");
        host.set_bounds(0, 0, 800, 600).expect("parked bounds");
        admitted::<doors::CompositorCommit, _>(|token| parent.compositor().commit(token))
            .expect("admitted on the window thread")
            .expect("the parked tree was committed");
        host.navigate("about:blank").expect("the spare navigation");
        pump_until(&host, &mut seen, |events| {
            events
                .iter()
                .any(|event| matches!(event, WebEvent::NavigationCompleted { success: true, .. }))
        });
        pump_for(&host, &mut seen, Duration::from_millis(500));
        let browser = host.browser_process_id();
        assert_ne!(browser, 0, "the engine names its browser process");
        let offenders = visible_engine_windows_of(browser);
        drop(host);
        settle();
        // The cached environment owns COM interfaces too. Release it while this apartment is
        // still alive and pumping ([`EngineThread`]).
        drop(engine);
        settle();
        assert_eq!(
            initial_visibility,
            Some(false),
            "creation delivered a hidden controller"
        );
        assert_eq!(
            NEW_CONTROLLER_HIDES.with(std::cell::Cell::get),
            hides_before + 1,
            "the creation callback issued one SetIsVisible(false)"
        );
        assert!(
            offenders.is_empty(),
            "a new visible WebView2 top-level window intersects a monitor: {:?}",
            offenders
        );
    }

    /// **Dispatch this thread's messages, blocking for the next one, until `done`
    /// answers** (0.5.0 ticket 6). No clock: everything the Blank probe waits for
    /// arrives as a message to this thread — the engine's callbacks, and each keeper
    /// report, whose wake posts one here ([`wake_this_thread`]) — so a step that never
    /// comes is a hang the suite's watchdog names, not a budget that guesses.
    fn wait_on_messages(mut done: impl FnMut() -> bool) {
        loop {
            turn_the_pump();
            pump_web_environments();
            if done() {
                return;
            }
            let mut message = MSG::default();
            let got = unsafe { GetMessageW(&mut message, None, 0, 0) };
            assert_ne!(got.0, -1, "the thread's message queue refused a read");
            if got.as_bool() {
                let _ = unsafe { TranslateMessage(&message) };
                unsafe { DispatchMessageW(&message) };
            }
        }
    }

    /// A wake for the keepers that posts an empty message to this thread, so
    /// [`wait_on_messages`] reads their reports when they come.
    fn wake_this_thread() -> Box<dyn Fn() + Send + Sync> {
        let thread = unsafe { GetCurrentThreadId() };
        Box::new(move || {
            let _ = unsafe { PostThreadMessageW(thread, WM_NULL, WPARAM(0), LPARAM(0)) };
        })
    }

    /// Whether a watched process has exited, asked on a worker (the wait is a worker's).
    fn has_exited(process: crate::KeptBrowser) -> bool {
        crate::spawn_at_priority(
            "blank-probe-exit",
            crate::ThreadPriority::BelowNormal,
            move |worker| process.exited_within(worker, Duration::ZERO),
        )
        .expect("a worker")
        .join()
        .expect("the worker did not panic")
    }

    /// Whether the Blank owner of `profile` has been told which browser it runs on.
    fn browser_kept(profile: &BrowserProfile) -> bool {
        ENVIRONMENTS.with(|cell| {
            cell.borrow()
                .blanks
                .get(profile)
                .is_some_and(|owner| owner.identity.is_some())
        })
    }

    /// **A Blank pane open on the real engine**: its host, what it has said, the
    /// browser it runs on (opened by this probe only to watch it, and — in the cases
    /// that need one — to stop or end it: the probe's own browser), the endpoint it
    /// was told, and where its folder and record are. Dropped in field order: the
    /// host before the compositor and the window it is on.
    struct OpenBlank {
        host: ClosingHost,
        seen: Vec<WebEvent>,
        watched: crate::KeptBrowser,
        told: Option<crate::DebuggingEndpoint>,
        profile: BrowserProfile,
        folder: PathBuf,
        record: PathBuf,
        compositor: Compositor,
        window: HiddenWindow,
    }

    impl OpenBlank {
        /// Read what the host has said since.
        fn heard(&mut self) -> &[WebEvent] {
            self.seen
                .extend(self.host.drain().into_iter().map(|heard| heard.event));
            &self.seen
        }
    }

    /// **One Blank pane, opened**: the record written before the creation, a
    /// controller, a page, and — with an endpoint — the endpoint told; without one,
    /// the browser kept and no endpoint.
    fn open_a_blank_pane(root: &Path, id: &str, endpoint: bool) -> OpenBlank {
        open_a_gated_blank_pane(
            root,
            id,
            endpoint,
            Box::new(|_| WebNavigationVerdict::Proceed),
        )
    }

    /// [`open_a_blank_pane`], its page's navigations answered by `gate`.
    fn open_a_gated_blank_pane(
        root: &Path,
        id: &str,
        endpoint: bool,
        gate: Box<dyn Fn(&str) -> WebNavigationVerdict>,
    ) -> OpenBlank {
        use crate::admission::{admitted, doors};
        let folder = root.join(id);
        let record = crate::blank_record_path(root, id);
        let profile = BrowserProfile::Blank(id.to_owned());
        let request = crate::EnvironmentRequest::blank(root, id, endpoint)
            .expect("a Blank named by its root and a plain id");
        let window = HiddenWindow::open();
        let mut host = ClosingHost(WebHost::new(
            gate,
            Box::new(|_| WebRequestVerdict::Allow),
            wake_this_thread(),
        ));
        let mut seen = Vec::new();
        admitted::<doors::WebEnvironment, _>(|token| host.request_environment(token, &request, 1))
            .expect("admitted on the window thread")
            .expect("the Blank environment was asked for");
        wait_on_messages(|| {
            seen.extend(host.drain().into_iter().map(|heard| heard.event));
            seen.iter()
                .any(|event| matches!(event, WebEvent::Environment { error: None, .. }))
        });
        assert!(
            record.exists(),
            "the record was written before the creation"
        );
        admitted::<doors::WebController, _>(|token| {
            host.request_controller(token, window.key(), 1)
        })
        .expect("admitted on the window thread")
        .expect("the controller was asked for");
        wait_on_messages(|| {
            seen.extend(host.drain().into_iter().map(|heard| heard.event));
            seen.iter()
                .any(|event| matches!(event, WebEvent::Controller { .. }))
        });
        let compositor =
            admitted::<doors::CompositorBirth, _>(|token| Compositor::new(token, window.key()))
                .expect("admitted on the window thread")
                .expect("a composition tree");
        let page = PageVisual { tab: 1, seat: 1 };
        compositor.attach_web_visual(page).expect("a web visual");
        host.install(&compositor, page, 1)
            .expect("the controller was taken into service");
        host.navigate("about:blank").expect("a navigation");
        wait_on_messages(|| {
            seen.extend(host.drain().into_iter().map(|heard| heard.event));
            seen.iter()
                .any(|event| matches!(event, WebEvent::NavigationCompleted { .. }))
        });
        let pid = host.browser_process_id();
        assert_ne!(pid, 0, "the engine names its browser process");
        let watched = crate::KeptBrowser::opened(pid).expect("the browser opens to be watched");
        let told = if endpoint {
            wait_on_messages(|| {
                seen.extend(host.drain().into_iter().map(|heard| heard.event));
                host.debugging_endpoint().is_some()
            });
            host.debugging_endpoint()
        } else {
            // The keeper of a Blank with no endpoint asked for does nothing past
            // keeping its browser: once that is reported, nothing more could tell one.
            wait_on_messages(|| {
                seen.extend(host.drain().into_iter().map(|heard| heard.event));
                browser_kept(&profile)
            });
            assert_eq!(host.debugging_endpoint(), None, "no endpoint was asked for");
            None
        };
        OpenBlank {
            host,
            seen,
            watched,
            told,
            profile,
            folder,
            record,
            compositor,
            window,
        }
    }

    /// The port file under the folder's `EBWebView`, as the browser wrote it.
    fn port_file_of(folder: &Path) -> crate::PortFile {
        crate::file_reads::read_to_string(
            crate::file_reads::Lane::Other,
            crate::devtools_port_file(folder),
        )
        .ok()
        .and_then(|text| crate::PortFile::parse(&text).ok())
        .expect("the port file under the folder's EBWebView")
    }

    /// `/json/version` over loopback on `port`, asked on a worker.
    fn version_on(port: u16) -> Result<String, String> {
        crate::spawn_at_priority(
            "blank-probe-loopback",
            crate::ThreadPriority::BelowNormal,
            move |worker| {
                crate::loopback_get(worker, port, "/json/version", crate::VERSION_ANSWER_CEILING)
            },
        )
        .expect("a worker")
        .join()
        .expect("the worker did not panic")
    }

    /// The browser the record names, if it names one.
    fn recorded_browser(record: &Path) -> Option<crate::ProcessIdentity> {
        crate::file_reads::read_to_string(crate::file_reads::Lane::Other, record)
            .ok()
            .and_then(|text| crate::BlankRecord::parse(&text).ok())
            .and_then(|record| record.browser)
    }

    /// Every keeper report the window thread carried out for `profile`.
    fn reports_of(profile: &BrowserProfile) -> Vec<crate::KeeperReport> {
        BLANK_REPORTS.with(|reports| {
            reports
                .borrow()
                .iter()
                .filter(|(of, _)| of == profile)
                .map(|(_, report)| report.clone())
                .collect()
        })
    }

    /// **Close the pane and wait for its cleanup**: `after_close` runs at once after
    /// the host is let go of (the close has started); then the keeper's `Cleaned`
    /// erases the owner, and the folder, then the record, are gone and no lock is
    /// held. Answers the watched browser.
    fn close_and_clean(
        open: OpenBlank,
        after_close: impl FnOnce(&crate::KeptBrowser),
    ) -> crate::KeptBrowser {
        let OpenBlank {
            host,
            watched,
            profile,
            folder,
            record,
            compositor,
            window,
            ..
        } = open;
        drop(host);
        after_close(&watched);
        wait_on_messages(|| ENVIRONMENTS.with(|cell| !cell.borrow().blanks.contains_key(&profile)));
        assert!(
            !folder.exists() && !record.exists(),
            "the folder and then the record were deleted"
        );
        assert_eq!(
            crate::blank_keeper::lock_held(&folder),
            crate::SweepLiveness::Dead,
            "no lock is held once the browser has gone"
        );
        drop(compositor);
        drop(window);
        turn_the_pump();
        watched
    }

    /// **Stop every thread of the process `pid`** — the probe's own browser, so
    /// that it answers nothing: not `Browser.close`, not its controllers' close.
    /// Only an exit ends it after this: the kept handle's, or the probe's.
    fn freeze(pid: u32) {
        use std::os::windows::io::{AsRawHandle as _, FromRawHandle as _, OwnedHandle};
        use windows::Win32::Foundation::HANDLE;
        use windows::Win32::System::Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next,
        };
        use windows::Win32::System::Threading::{OpenThread, SuspendThread, THREAD_SUSPEND_RESUME};
        let snapshot =
            unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0) }.expect("a thread snapshot");
        let snapshot = unsafe { OwnedHandle::from_raw_handle(snapshot.0) };
        let mut entry = THREADENTRY32 {
            dwSize: u32::try_from(size_of::<THREADENTRY32>()).expect("a small struct"),
            ..Default::default()
        };
        let raw = HANDLE(snapshot.as_raw_handle());
        let mut found = unsafe { Thread32First(raw, &raw mut entry) }.is_ok();
        let mut stopped = 0;
        while found {
            if entry.th32OwnerProcessID == pid
                && let Ok(thread) =
                    unsafe { OpenThread(THREAD_SUSPEND_RESUME, false, entry.th32ThreadID) }
            {
                let thread = unsafe { OwnedHandle::from_raw_handle(thread.0) };
                if unsafe { SuspendThread(HANDLE(thread.as_raw_handle())) } != u32::MAX {
                    stopped += 1;
                }
            }
            found = unsafe { Thread32Next(raw, &raw mut entry) }.is_ok();
        }
        assert!(stopped > 0, "the browser's threads were stopped");
    }

    /// **A process this account may not look at** — one whose open with the
    /// sweep's own rights (`PROCESS_QUERY_LIMITED_INFORMATION | SYNCHRONIZE`) is
    /// refused `E_ACCESSDENIED`: a protected or another account's process, as a
    /// standard desktop session has around it.
    fn a_process_this_account_may_not_open() -> Option<u32> {
        use std::os::windows::io::{AsRawHandle as _, FromRawHandle as _, OwnedHandle};
        use windows::Win32::Foundation::HANDLE;
        use windows::Win32::System::Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
            TH32CS_SNAPPROCESS,
        };
        use windows::Win32::System::Threading::{
            OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
        };
        let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }.ok()?;
        let snapshot = unsafe { OwnedHandle::from_raw_handle(snapshot.0) };
        let raw = HANDLE(snapshot.as_raw_handle());
        let mut entry = PROCESSENTRY32W {
            dwSize: u32::try_from(size_of::<PROCESSENTRY32W>()).ok()?,
            ..Default::default()
        };
        let mut found = unsafe { Process32FirstW(raw, &raw mut entry) }.is_ok();
        while found {
            let pid = entry.th32ProcessID;
            if pid != 0 {
                match unsafe {
                    OpenProcess(
                        PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE,
                        false,
                        pid,
                    )
                } {
                    Ok(opened) => drop(unsafe { OwnedHandle::from_raw_handle(opened.0) }),
                    Err(error) if error.code() == E_ACCESSDENIED => return Some(pid),
                    Err(_) => {}
                }
            }
            found = unsafe { Process32NextW(raw, &raw mut entry) }.is_ok();
        }
        None
    }

    /// Case 1 — **an agent's Blank browser**: its endpoint is told only once it
    /// answers for the browser its port file names; the running browser holds its
    /// folder's lock (Codex review of the branch, item 3); a download in a browser
    /// context the agent made is cancelled in that context (item 1); and the pane's
    /// close ends the whole browser and deletes its folder, then its record.
    fn an_agents_blank_browser_is_told_and_goes_whole(root: &Path) {
        let mut open = open_a_blank_pane(root, "agent", true);
        let told = open.told.expect("the endpoint was told");
        let port_file = port_file_of(&open.folder);
        assert_eq!(port_file.port, told.port());
        let answer = version_on(told.port()).expect("the endpoint answers on loopback");
        crate::version_answer_matches(&answer, &port_file)
            .expect("it answers for the browser its port file names");
        assert_eq!(
            crate::blank_keeper::lock_held(&open.folder),
            crate::SweepLiveness::Alive,
            "the running browser holds its folder's lock"
        );
        let agent = an_agents_download(port_file, "data:text/plain,folio-probe".to_owned());
        wait_on_messages(|| {
            open.heard().iter().any(|event| {
                matches!(
                    event,
                    WebEvent::BlankBrowser(crate::BlankBrowserEvent::Download(_))
                )
            })
        });
        let outcome = open.seen.iter().find_map(|event| match event {
            WebEvent::BlankBrowser(crate::BlankBrowserEvent::Download(outcome)) => {
                Some(outcome.clone())
            }
            _ => None,
        });
        assert!(
            matches!(outcome, Some(crate::BlankDownload::Cancelled { .. })),
            "the download in the agent's own context was cancelled: {outcome:?}"
        );
        drop(agent);
        let recorded = recorded_browser(&open.record) == Some(open.watched.identity());
        let browser = close_and_clean(open, |_| {});
        assert!(recorded, "the record named the browser it kept");
        assert!(
            has_exited(browser),
            "the pane's close ended its whole browser"
        );
        let answered = version_on(told.port());
        assert!(
            answered.is_err(),
            "the endpoint is gone with its browser: {answered:?}"
        );
    }

    /// Case 2 — **a Blank whose folder is already there is refused**, the folder
    /// left as it was and no record written (Codex review of the branch, item 4): a
    /// Blank's folder is made fresh, so it is never one some other owner holds.
    fn a_folder_already_there_is_refused(root: &Path) {
        use crate::admission::{admitted, doors};
        let id = "taken";
        let folder = root.join(id);
        std::fs::create_dir_all(&folder).expect("someone else's folder");
        std::fs::write(folder.join("theirs.txt"), b"theirs").expect("someone else's file");
        let request = crate::EnvironmentRequest::blank(root, id, true)
            .expect("a Blank named by its root and a plain id");
        let mut host = ClosingHost(WebHost::new(
            Box::new(|_| WebNavigationVerdict::Proceed),
            Box::new(|_| WebRequestVerdict::Allow),
            wake_this_thread(),
        ));
        let mut seen = Vec::new();
        let asked = admitted::<doors::WebEnvironment, _>(|token| {
            host.request_environment(token, &request, 1)
        })
        .expect("admitted on the window thread");
        if asked.is_ok() {
            wait_on_messages(|| {
                seen.extend(host.drain().into_iter().map(|heard| heard.event));
                seen.iter()
                    .any(|event| matches!(event, WebEvent::Environment { .. }))
            });
            assert!(
                seen.iter()
                    .any(|event| matches!(event, WebEvent::Environment { error: Some(_), .. })),
                "a folder already there is not reserved: {seen:?}"
            );
        }
        drop(host);
        wait_on_messages(|| {
            ENVIRONMENTS.with(|cell| {
                !cell
                    .borrow()
                    .blanks
                    .contains_key(&BrowserProfile::Blank(id.to_owned()))
            })
        });
        assert_eq!(
            std::fs::read(folder.join("theirs.txt")).expect("their file is still there"),
            b"theirs"
        );
        assert!(
            !crate::blank_record_path(root, id).exists(),
            "no record was written"
        );
        std::fs::remove_dir_all(&folder).expect("the probe's own stand-in");
    }

    /// Case 3 — **a Blank with no endpoint**: no port, the same whole end.
    fn a_quiet_blank_browser_goes_whole(root: &Path) {
        let open = open_a_blank_pane(root, "quiet", false);
        assert_eq!(open.told, None);
        let recorded = recorded_browser(&open.record) == Some(open.watched.identity());
        let browser = close_and_clean(open, |_| {});
        assert!(recorded, "the record named the browser it kept");
        assert!(has_exited(browser));
    }

    /// Case 4 — **the kill fallback**: a browser that answers nothing (its threads
    /// stopped) does not exit on `Browser.close`; at the close's deadline the ender
    /// ends it through the kept handle, and the cleanup follows its exit (BMI §3;
    /// Codex second review of the branch, item 5).
    fn an_unanswering_browser_is_ended_at_the_deadline(root: &Path) {
        let open = open_a_blank_pane(root, "unanswering", true);
        let profile = open.profile.clone();
        freeze(open.watched.identity().pid);
        let browser = close_and_clean(open, |_| {});
        assert!(has_exited(browser));
        let reports = reports_of(&profile);
        assert!(
            reports.contains(&crate::KeeperReport::BrowserEnded { terminated: true }),
            "ended through the kept handle: {reports:?}"
        );
    }

    /// Case 5 — **a crash in the close stage**: the browser stops answering, its
    /// pane closes, and it dies before the deadline (the probe ends its own
    /// browser). Its exit is what cleans it; the ender, waiting on the handle, sees
    /// the exit and ends nothing.
    fn a_browser_that_dies_during_its_close_is_cleaned(root: &Path) {
        let open = open_a_blank_pane(root, "dying", true);
        let profile = open.profile.clone();
        freeze(open.watched.identity().pid);
        let browser = close_and_clean(open, |watched| {
            crate::KeptProcess::terminate(watched).expect("the probe's own browser ends");
        });
        assert!(has_exited(browser));
        let reports = reports_of(&profile);
        assert!(
            reports.contains(&crate::KeeperReport::BrowserEnded { terminated: false })
                && !reports
                    .iter()
                    .any(|report| matches!(report, crate::KeeperReport::BrowserLeftRunning(_))),
            "its own death ended it: {reports:?}"
        );
    }

    /// Case 6 — **Folio stops with its browser running, and the next start cleans
    /// up**: the window thread lets everything go (its keeper and ender with it, no
    /// close asked), the browser — stopped, so it outlives its controllers — keeps
    /// the folder; the record is then the next start's (its Folio, rewritten to one
    /// that no longer runs), and the sweep ends the browser through its recorded
    /// identity, deletes the folder and removes the record.
    fn a_browser_folio_left_running_is_cleaned_by_the_next_start(root: &Path) {
        let open = open_a_blank_pane(root, "left", true);
        freeze(open.watched.identity().pid);
        forget_web_environment();
        let OpenBlank {
            host,
            watched,
            folder,
            record,
            compositor,
            window,
            ..
        } = open;
        drop(host);
        drop(compositor);
        drop(window);
        turn_the_pump();
        let mut left = crate::file_reads::read_to_string(crate::file_reads::Lane::Other, &record)
            .ok()
            .and_then(|text| crate::BlankRecord::parse(&text).ok())
            .expect("the record is left for the next start");
        assert_eq!(
            left.browser,
            Some(watched.identity()),
            "it names its browser"
        );
        left.folio = crate::ProcessIdentity { pid: 0, created: 1 };
        std::fs::write(&record, left.to_text().expect("writable"))
            .expect("the next start's record");
        let swept = root.to_path_buf();
        let report = crate::spawn_at_priority(
            "blank-probe-sweep",
            crate::ThreadPriority::BelowNormal,
            move |worker| crate::sweep_blank_browsers(worker, &swept),
        )
        .expect("a worker")
        .join()
        .expect("the worker did not panic");
        assert_eq!(report.cleaned, vec![record.clone()], "{report:?}");
        assert!(!folder.exists() && !record.exists());
        assert!(
            has_exited(watched),
            "the sweep ended the browser it recorded"
        );
    }

    /// Case 7 — **no endpoint outlives its browser**: the browser of an open pane
    /// dies (the probe ends its own browser); the endpoint is withdrawn from the
    /// pane at the exit, its port no longer answers, and the folder and record are
    /// cleaned while the pane is still open.
    fn a_dead_browsers_endpoint_is_withdrawn(root: &Path) {
        let mut open = open_a_blank_pane(root, "crashed", true);
        let told = open.told.expect("the endpoint was told");
        crate::KeptProcess::terminate(&open.watched).expect("the probe's own browser ends");
        let profile = open.profile.clone();
        wait_on_messages(|| {
            open.heard();
            open.host.debugging_endpoint().is_none()
                && ENVIRONMENTS.with(|cell| !cell.borrow().blanks.contains_key(&profile))
        });
        assert!(
            version_on(told.port()).is_err(),
            "the old port answers nothing"
        );
        assert!(
            !open.folder.exists() && !open.record.exists(),
            "cleaned on the exit, the pane still open"
        );
        let browser = close_and_clean(open, |_| {});
        assert!(has_exited(browser));
    }

    /// Case 8 — **a recorded browser this account may not look at is never taken
    /// for dead** (Codex review of the branch, item 3): the sweep is refused the
    /// process, so it deletes nothing and leaves the record, saying why.
    fn a_browser_the_sweep_may_not_open_keeps_its_folder(root: &Path) {
        let pid = a_process_this_account_may_not_open().expect(
            "a process that refuses this account (run the probe in a standard user's desktop \
             session)",
        );
        let id = "denied";
        let folder = root.join(id);
        std::fs::create_dir_all(&folder).expect("the folder");
        let record = crate::blank_record_path(root, id);
        let text = crate::BlankRecord {
            id: id.to_owned(),
            folder: folder.clone(),
            folio: crate::ProcessIdentity { pid: 0, created: 1 },
            browser: Some(crate::ProcessIdentity { pid, created: 1 }),
        }
        .to_text()
        .expect("writable");
        std::fs::write(&record, text).expect("the record");
        let swept = root.to_path_buf();
        let report = crate::spawn_at_priority(
            "blank-probe-sweep",
            crate::ThreadPriority::BelowNormal,
            move |worker| crate::sweep_blank_browsers(worker, &swept),
        )
        .expect("a worker")
        .join()
        .expect("the worker did not panic");
        assert!(
            report.left.iter().any(|(left, _)| *left == record),
            "the record is left, with why: {report:?}"
        );
        assert!(folder.exists() && record.exists(), "nothing was deleted");
        std::fs::remove_dir_all(&folder).expect("the probe's own folder");
        std::fs::remove_file(&record).expect("the probe's own record");
    }

    /// Case 9 — **Folio's own connection lost while the browser runs** (BMI
    /// revision (m)): an agent's download whose address is over the connection's
    /// message ceiling makes the browser's `Browser.downloadWillBegin` one Folio's
    /// reader refuses, which ends that connection; the rule no longer holds, so the
    /// pane is told and the whole browser is ended and cleaned. A download outcome
    /// heard first means the event was not over the ceiling: the case fails there
    /// rather than waiting for a loss that will not come.
    ///
    /// **And the download no cancel reached lands inside the Blank's own folder**
    /// (0.5.0 ticket 20, the coordinator's ruling of 2026-12-05; ticket 20's guest run
    /// found it in the account's Downloads folder): the agent, watching its own
    /// download, hears it complete in [`crate::blank_downloads_folder`]; the file is
    /// gone with the folder; and the account's Downloads folder lists the same names
    /// before and after.
    fn a_lost_connection_ends_the_browser(root: &Path) {
        let account_downloads = account_downloads_folder();
        let before = names_in(&account_downloads);
        let mut open = open_a_blank_pane(root, "overrun", true);
        let port_file = port_file_of(&open.folder);
        let big = format!("data:text/plain,{}", "x".repeat(1_200_000));
        let (agent, agent_heard) = an_agents_watched_download(
            port_file,
            big,
            AgentsDownloads::Default,
            wake_this_thread(),
        );
        wait_on_messages(|| {
            open.heard().iter().any(|event| {
                matches!(
                    event,
                    WebEvent::BlankBrowser(
                        crate::BlankBrowserEvent::ConnectionLost(_)
                            | crate::BlankBrowserEvent::Download(_)
                    )
                )
            })
        });
        assert!(
            open.seen.iter().any(|event| matches!(
                event,
                WebEvent::BlankBrowser(crate::BlankBrowserEvent::ConnectionLost(_))
            )),
            "the connection was lost on the oversized event: {:?}",
            open.seen
        );
        assert_eq!(
            open.host.debugging_endpoint(),
            None,
            "the endpoint goes with the rule"
        );
        wait_on_messages(|| agent_heard.lock().expect("the agent's outcome").is_some());
        let heard = agent_heard
            .lock()
            .expect("the agent's outcome")
            .take()
            .expect("heard");
        let inside = crate::blank_downloads_folder(&open.folder);
        let landed = match heard {
            AgentHeard::Completed(landed) => landed,
            AgentHeard::Ended(why) => {
                panic!("the download no cancel reached did not complete: {why}")
            }
        };
        assert!(
            landed.starts_with(&inside) && landed.is_file(),
            "it landed inside the Blank's own folder ({}): {}",
            inside.display(),
            landed.display()
        );
        let browser = close_and_clean(open, |_| {});
        assert!(has_exited(browser));
        agent.join().expect("the agent's reader did not panic");
        assert!(!landed.exists(), "the file went with the folder");
        assert_eq!(
            names_in(&account_downloads),
            before,
            "the account's Downloads folder is never written"
        );
    }

    /// The account's Downloads folder, as Windows names it.
    fn account_downloads_folder() -> PathBuf {
        use windows::Win32::System::Com::CoTaskMemFree;
        use windows::Win32::UI::Shell::{
            FOLDERID_Downloads, KF_FLAG_DONT_VERIFY, SHGetKnownFolderPath,
        };
        let raw = unsafe { SHGetKnownFolderPath(&FOLDERID_Downloads, KF_FLAG_DONT_VERIFY, None) }
            .expect("the account's Downloads folder");
        let text = unsafe { raw.to_string() }.expect("its path");
        unsafe { CoTaskMemFree(Some(raw.0.cast())) };
        PathBuf::from(text)
    }

    /// The names in `folder`, sorted; none when it is not there.
    fn names_in(folder: &Path) -> Vec<std::ffi::OsString> {
        let mut names: Vec<_> = std::fs::read_dir(folder)
            .map(|entries| entries.flatten().map(|entry| entry.file_name()).collect())
            .unwrap_or_default();
        names.sort();
        names
    }

    /// **An agent's own CDP client starts a download in a browser context of its
    /// own**, as Playwright's `newContext` makes one: `Target.createBrowserContext`,
    /// a page in it, and a click on a `download` link to `href` there. Answers the
    /// client's connection, which the caller holds until the download's outcome has
    /// come: a context its client lets go of is disposed with its downloads.
    fn an_agents_download(port_file: crate::PortFile, href: String) -> crate::LoopbackSocket {
        crate::spawn_at_priority(
            "blank-probe-agent",
            crate::ThreadPriority::BelowNormal,
            move |worker| {
                let socket =
                    crate::LoopbackSocket::connect(worker, port_file.port, &port_file.browser_path)
                        .expect("the agent's connection");
                start_an_agents_download(&socket, &href, None);
                socket
            },
        )
        .expect("a worker")
        .join()
        .expect("the worker did not panic")
    }

    /// **Where an agent's own client sends its download** (0.5.0 ticket 20): the browser's
    /// default, or a folder of the client's own (`allowAndName`, as Playwright's default
    /// connection sends) — both with events, so the client hears where it landed.
    enum AgentsDownloads {
        /// `{ behavior: "default" }`.
        Default,
        /// `{ behavior: "allowAndName", downloadPath }`.
        Into(PathBuf),
    }

    /// **What an agent's own client heard of its download** (0.5.0 ticket 20).
    enum AgentHeard {
        /// `Browser.downloadProgress` said it completed, with the file it named.
        Completed(PathBuf),
        /// It was cancelled, or the connection ended before it completed.
        Ended(String),
    }

    /// **[`an_agents_download`], watched by the agent itself** (0.5.0 ticket 20): its
    /// own context's download behaviour set to the browser's default with events —
    /// so the download goes where the browser would put it anyway, and the agent
    /// hears where — and its connection read on the worker until the download
    /// completes or the connection ends, then `wake`. No clock: the browser's own
    /// event, or its end, ends the read. A message over the socket's ceiling, and the
    /// tail it leaves, are passed over (case 9's oversized address).
    fn an_agents_watched_download(
        port_file: crate::PortFile,
        href: String,
        downloads: AgentsDownloads,
        wake: Box<dyn Fn() + Send + Sync>,
    ) -> (
        std::thread::JoinHandle<()>,
        std::sync::Arc<std::sync::Mutex<Option<AgentHeard>>>,
    ) {
        let heard = std::sync::Arc::new(std::sync::Mutex::new(None));
        let told = std::sync::Arc::clone(&heard);
        let worker = crate::spawn_at_priority(
            "blank-probe-agent-watch",
            crate::ThreadPriority::BelowNormal,
            move |worker| {
                let socket =
                    crate::LoopbackSocket::connect(worker, port_file.port, &port_file.browser_path)
                        .expect("the agent's connection");
                start_an_agents_download(&socket, &href, Some(&downloads));
                let outcome = loop {
                    // The oversized `downloadWillBegin` that ends Folio's own connection
                    // comes to this one too: refused over the socket's ceiling, then its
                    // tail read as a message of its own, which is no JSON. Both are
                    // passed over; `downloadProgress` is small.
                    let message = match socket.receive() {
                        Ok(Some(message)) => message,
                        Ok(None) => break AgentHeard::Ended("the connection closed".to_owned()),
                        Err(why) if why.starts_with("a message over") => continue,
                        Err(why) => break AgentHeard::Ended(why),
                    };
                    let Ok(value) = crate::JsonValue::parse(&message) else {
                        continue;
                    };
                    if value.field("method").and_then(crate::JsonValue::as_str)
                        != Some("Browser.downloadProgress")
                    {
                        continue;
                    }
                    let params = value.field("params").expect("its parameters");
                    match params.field("state").and_then(crate::JsonValue::as_str) {
                        Some("completed") => {
                            break AgentHeard::Completed(PathBuf::from(
                                params
                                    .field("filePath")
                                    .and_then(crate::JsonValue::as_str)
                                    .expect("a completed download names its file"),
                            ));
                        }
                        Some("canceled") => break AgentHeard::Ended("canceled".to_owned()),
                        _ => {}
                    }
                };
                *told.lock().expect("the agent's outcome") = Some(outcome);
                wake();
            },
        )
        .expect("a worker");
        (worker, heard)
    }

    /// **The agent's commands, in order**: its context, its page there, its session
    /// on the page, then — when `watch` — its context's download behaviour (the
    /// browser's default, with events), and the click. Each answered before the next.
    fn start_an_agents_download(
        socket: &crate::LoopbackSocket,
        href: &str,
        watch: Option<&AgentsDownloads>,
    ) {
        // An answer the agent waits for may come after case 9's oversized `downloadWillBegin`,
        // which this connection refuses over its ceiling as Folio's own does, then reads its tail
        // as a message of its own: both are passed over (ticket 20's guest run, the fix round).
        let ask = |id: u64, text: String| -> crate::JsonValue {
            socket.send(&text).expect("the agent's command was sent");
            loop {
                let message = match socket.receive() {
                    Ok(Some(message)) => message,
                    Ok(None) => panic!("the browser closed the agent's connection"),
                    Err(why) if why.starts_with("a message over") => continue,
                    Err(why) => panic!("the browser's answer: {why}"),
                };
                let Ok(value) = crate::JsonValue::parse(&message) else {
                    continue;
                };
                if value.field("id").and_then(crate::JsonValue::as_u64) == Some(id) {
                    assert!(value.field("error").is_none(), "refused: {message}");
                    return value.field("result").cloned().expect("a result");
                }
            }
        };
        let context = ask(
            1,
            r#"{"id":1,"method":"Target.createBrowserContext","params":{}}"#.to_owned(),
        );
        let context = context
            .field("browserContextId")
            .and_then(crate::JsonValue::as_str)
            .expect("the agent's context")
            .to_owned();
        let target = ask(
            2,
            format!(
                r#"{{"id":2,"method":"Target.createTarget","params":{{"url":"about:blank","browserContextId":{}}}}}"#,
                crate::JsonValue::String(context.clone())
            ),
        );
        let target = target
            .field("targetId")
            .and_then(crate::JsonValue::as_str)
            .expect("the agent's page")
            .to_owned();
        let attached = ask(
            3,
            format!(
                r#"{{"id":3,"method":"Target.attachToTarget","params":{{"targetId":{},"flatten":true}}}}"#,
                crate::JsonValue::String(target)
            ),
        );
        let session = attached
            .field("sessionId")
            .and_then(crate::JsonValue::as_str)
            .expect("the agent's session on its page")
            .to_owned();
        if let Some(downloads) = watch {
            let behaviour = match downloads {
                AgentsDownloads::Default => r#""behavior":"default""#.to_owned(),
                AgentsDownloads::Into(folder) => format!(
                    r#""behavior":"allowAndName","downloadPath":{}"#,
                    crate::JsonValue::String(folder.display().to_string())
                ),
            };
            ask(
                5,
                format!(
                    r#"{{"id":5,"method":"Browser.setDownloadBehavior","params":{{{behaviour},"browserContextId":{},"eventsEnabled":true}}}}"#,
                    crate::JsonValue::String(context)
                ),
            );
        }
        let click = format!(
            "var a=document.createElement('a');a.href={};\
             a.download='folio-blank-probe.txt';document.body.appendChild(a);a.click();",
            crate::JsonValue::String(href.to_owned())
        );
        ask(
            4,
            format!(
                r#"{{"id":4,"sessionId":{},"method":"Runtime.evaluate","params":{{"expression":{},"userGesture":true}}}}"#,
                crate::JsonValue::String(session),
                crate::JsonValue::String(click)
            ),
        );
    }

    /// One case of the Blank probe: its line's name, and the case, on the Blank root.
    type BlankCase = (&'static str, fn(&Path));

    /// RED (0.5.0 ticket 6) — **an agent's Blank browser on the real engine, case by
    /// case** (Codex second review of the branch, item 10): the endpoint and the
    /// whole end; a folder already there; a Blank with no endpoint; the kill
    /// fallback; a crash in the close stage; Folio stopping with its browser
    /// running and the next start's sweep; an endpoint withdrawn when its browser
    /// dies; a recorded browser the sweep may not open; Folio's own connection lost.
    /// **One `PASS` or `FAIL` line per case** on stderr, then the test fails if any
    /// case did. The case whose trigger is the least certain (the lost connection)
    /// runs last, so a step that never comes leaves every other line said.
    ///
    /// The endpoint is read from the folder's `EBWebView` port file, checked by
    /// `/json/version` over loopback, and handed over only after Folio's own
    /// connection holds the download rule. The close sends `Browser.close` over that
    /// connection; at [`crate::BROWSER_CLOSE_BOUND`] the ender ends the process
    /// through the kept handle. The folder goes only after `BrowserProcessExited`.
    ///
    /// It needs a WebView2 runtime, a window and a message pump, which session 0 (the
    /// build box over ssh) does not have: it skips there with a named reason. Case 8
    /// needs a process that refuses this account, which a standard user's desktop
    /// session has and an elevated one may not.
    #[test]
    #[ignore = "needs a WebView2 runtime, a window and a message pump: run it with --ignored"]
    fn an_agents_blank_browser_tells_its_endpoint_and_goes_whole_with_its_pane() {
        use crate::admission::{Role, enter_window_thread, loop_running, role};
        let Some(engine) = EngineThread::enter() else {
            return;
        };
        if role() != Role::Window {
            assert!(enter_window_thread());
            assert!(loop_running());
        }
        let root = Scratch::make("blank-root");
        let cases: [BlankCase; 9] = [
            (
                "endpoint told, whole browser ended, folder then record deleted",
                an_agents_blank_browser_is_told_and_goes_whole,
            ),
            (
                "a folder already there is refused",
                a_folder_already_there_is_refused,
            ),
            (
                "no endpoint: the same whole end",
                a_quiet_blank_browser_goes_whole,
            ),
            (
                "kill fallback: an unanswering browser is ended at the deadline",
                an_unanswering_browser_is_ended_at_the_deadline,
            ),
            (
                "close-stage crash: a browser dying during its close is cleaned",
                a_browser_that_dies_during_its_close_is_cleaned,
            ),
            (
                "Folio stopped with its browser running: the next start's sweep cleans",
                a_browser_folio_left_running_is_cleaned_by_the_next_start,
            ),
            (
                "stale endpoint: a dead browser's endpoint is withdrawn",
                a_dead_browsers_endpoint_is_withdrawn,
            ),
            (
                "denied access: a recorded browser the sweep may not open keeps its folder",
                a_browser_the_sweep_may_not_open_keeps_its_folder,
            ),
            (
                "connection loss: Folio's own connection lost ends the browser",
                a_lost_connection_ends_the_browser,
            ),
        ];
        let mut failed = Vec::new();
        for (name, case) in cases {
            let ran = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| case(&root.0)));
            match ran {
                Ok(()) => eprintln!("PASS {name}"),
                Err(panic) => {
                    let why = panic
                        .downcast_ref::<String>()
                        .cloned()
                        .or_else(|| panic.downcast_ref::<&str>().map(|why| (*why).to_owned()))
                        .unwrap_or_default();
                    eprintln!("FAIL {name}: {why}");
                    failed.push(name);
                }
            }
        }
        assert_eq!(
            ENVIRONMENTS.with(|cell| cell.borrow().map.blank_count()),
            0,
            "every place under the cap is free again"
        );
        drop(engine);
        turn_the_pump();
        assert!(failed.is_empty(), "failed cases: {failed:?}");
    }

    /// **One agent's driver, running**: the child, what it has said on its standard output
    /// (read on a worker of its own, each line waking this thread), and its standard input.
    struct Driver {
        child: std::process::Child,
        said: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
        input: Option<std::process::ChildStdin>,
        reader: Option<std::thread::JoinHandle<()>>,
    }

    impl Driver {
        /// **`node <driver> <endpoint> <who> <server> <refused>`**, its output read line by line.
        fn start(
            node: &Path,
            driver: &Path,
            endpoint: &str,
            who: &str,
            server: &CookieServer,
        ) -> Self {
            use std::io::BufRead as _;
            let mut child = crate::quiet_command(node)
                .arg(driver)
                .arg(endpoint)
                .arg(who)
                .arg(server.url(""))
                .arg(server.url("refused/by-the-gate"))
                .stdin(std::process::Stdio::piped())
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::inherit())
                .spawn()
                .expect("the driver starts");
            let output = child.stdout.take().expect("the driver's output");
            let input = child.stdin.take();
            let said = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
            let heard = std::sync::Arc::clone(&said);
            let wake = wake_this_thread();
            let reader = crate::spawn_at_priority(
                "blank-probe-driver",
                crate::ThreadPriority::BelowNormal,
                move |_| {
                    for line in std::io::BufReader::new(output).lines() {
                        let Ok(line) = line else { break };
                        heard.lock().expect("the driver's lines").push(line);
                        wake();
                    }
                    wake();
                },
            )
            .expect("a worker for the driver's output");
            Self {
                child,
                said,
                input,
                reader: Some(reader),
            }
        }

        fn has_said(&self, word: &str) -> bool {
            self.said
                .lock()
                .expect("the driver's lines")
                .iter()
                .any(|line| line == word || line.starts_with(&format!("{word} ")))
        }

        fn tell(&mut self, line: &str) {
            use std::io::Write as _;
            let input = self.input.as_mut().expect("the driver's input");
            writeln!(input, "{line}").expect("the driver hears");
            input.flush().expect("the driver hears");
        }

        /// Whether the driver has ended, and how.
        fn ended(&mut self) -> Option<std::process::ExitStatus> {
            self.child.try_wait().expect("the driver's state")
        }

        fn result(&self) -> String {
            self.said
                .lock()
                .expect("the driver's lines")
                .iter()
                .find(|line| line.starts_with("result "))
                .cloned()
                .unwrap_or_default()
        }
    }

    impl Drop for Driver {
        fn drop(&mut self) {
            let _ = self.child.kill();
            let _ = self.child.wait();
            if let Some(reader) = self.reader.take() {
                let _ = reader.join();
            }
        }
    }

    /// **Rule A, as one pane's browser told it** (the coordinator's ruling of 2026-12-05 on the
    /// guest run): its one download cancelled, or — where a CDP client's own download handling
    /// let the file land before WebView2's cancel acted — landed, deleted, and then cancelled,
    /// the same guid, with no file left in the folder it landed in.
    fn rule_a_held(heard: &[crate::BlankDownload]) -> bool {
        use crate::BlankDownload::{Cancelled, Landed};
        match heard {
            [Cancelled { .. }] => true,
            [
                Landed {
                    guid: landed,
                    path: Some(path),
                    deleted: Ok(()),
                },
                Cancelled { guid },
            ] => {
                landed == guid
                    && !path.exists()
                    && path.parent().is_none_or(|folder| {
                        std::fs::read_dir(folder).map_or(true, |mut left| left.next().is_none())
                    })
            }
            _ => false,
        }
    }

    /// **Rule A's two shapes, and nothing else** — the judge the Playwright probe asserts with,
    /// held without an engine, because the guest runs decide which shape a run takes (runs 2–8 of
    /// ticket 20's evidence landed files; runs 9–18 cancelled every one).
    ///
    /// MUTATION: answer `true` for a `Landed` whose file is still there — the third case passes.
    #[test]
    fn rule_a_is_a_cancel_or_a_landed_file_deleted_then_cancelled() {
        use crate::BlankDownload::{Cancelled, Landed, NotCancelled};
        let cancelled = |guid: &str| Cancelled {
            guid: guid.to_owned(),
        };
        let folder = Scratch::make("rule-a");
        let gone = folder.0.join("gone.txt");
        let landed = |guid: &str, path: &Path, deleted: Result<(), String>| Landed {
            guid: guid.to_owned(),
            path: Some(path.to_path_buf()),
            deleted,
        };
        assert!(rule_a_held(&[cancelled("g")]), "a cancel");
        assert!(
            rule_a_held(&[landed("g", &gone, Ok(())), cancelled("g")]),
            "a file that landed, was deleted and then cancelled, its folder empty"
        );
        let left = folder.0.join("left.txt");
        std::fs::write(&left, b"x").expect("a file left behind");
        assert!(
            !rule_a_held(&[landed("g", &left, Ok(())), cancelled("g")]),
            "a landed file still on disk"
        );
        std::fs::remove_file(&left).expect("the file goes");
        assert!(
            !rule_a_held(&[landed("g", &gone, Ok(())), cancelled("h")]),
            "the cancel of another download"
        );
        assert!(
            !rule_a_held(&[landed("g", &gone, Err("in use".to_owned())), cancelled("g")]),
            "a file Folio could not delete"
        );
        assert!(!rule_a_held(&[]), "no download heard at all");
        assert!(
            !rule_a_held(&[NotCancelled {
                guid: "g".to_owned(),
                why: "no context".to_owned(),
            }]),
            "a download no context cancelled"
        );
        assert!(
            !rule_a_held(&[cancelled("g"), cancelled("h")]),
            "two downloads where the driver made one"
        );
    }

    /// The window that has the foreground now.
    fn foreground() -> HWND {
        unsafe { windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow() }
    }

    /// RED (0.5.0 ticket 20, the coordinator's ruling of 2026-12-05 on Codex's review, P1) — **a
    /// download the client redirected itself, its outcome taken by Folio's lost connection, stays
    /// where the client put it**: the agent sets `allowAndName` to a folder of its own and makes
    /// case 9's oversized download, which ends Folio's connection; the file completes in the
    /// agent's folder and stays there — or Folio's close of the browser, which the loss starts,
    /// ends the download first (both seen on the guest) — (the reply: "A download you redirect
    /// yourself through this endpoint is yours."), Folio deletes nothing outside the Blank's
    /// folder, the Blank's folder
    /// goes with its browser, and the account's Downloads folder is never written. The message
    /// Folio could not read was the download's own beginning, so it names no guid; a download
    /// whose beginning it did read is said to have an outcome unknown to Folio
    /// (`blank_keeping::tests::a_download_the_lost_connection_left_unanswered_has_an_unknown_outcome`).
    #[test]
    #[ignore = "needs a WebView2 runtime, a window and a message pump: run it with --ignored"]
    fn a_redirected_download_a_lost_connection_took_stays_where_the_client_put_it() {
        use crate::admission::{Role, enter_window_thread, loop_running, role};
        let Some(engine) = EngineThread::enter() else {
            return;
        };
        if role() != Role::Window {
            assert!(enter_window_thread());
            assert!(loop_running());
        }
        let root = Scratch::make("blank-redirect-root");
        let clients = Scratch::make("blank-redirect-clients-folder");
        // **A file of the agent's own, there before the download** (Codex's second review, the
        // nit): whichever way the download ends, Folio touches nothing in the agent's folder.
        let sentinel = clients.0.join("the-agents-own.txt");
        std::fs::write(&sentinel, b"the agent's own file").expect("the agent's own file");
        let account_downloads = account_downloads_folder();
        let before = names_in(&account_downloads);
        let mut open = open_a_blank_pane(&root.0, "redirected", true);
        let port_file = port_file_of(&open.folder);
        let big = format!("data:text/plain,{}", "x".repeat(1_200_000));
        let (agent, agent_heard) = an_agents_watched_download(
            port_file,
            big,
            AgentsDownloads::Into(clients.0.clone()),
            wake_this_thread(),
        );
        wait_on_messages(|| {
            open.heard().iter().any(|event| {
                matches!(
                    event,
                    WebEvent::BlankBrowser(
                        crate::BlankBrowserEvent::ConnectionLost(_)
                            | crate::BlankBrowserEvent::Download(_)
                    )
                )
            })
        });
        eprintln!("the pane heard: {:?}", open.seen);
        assert!(
            open.seen.iter().any(|event| matches!(
                event,
                WebEvent::BlankBrowser(crate::BlankBrowserEvent::ConnectionLost(_))
            )),
            "the connection was lost on the oversized event"
        );
        wait_on_messages(|| agent_heard.lock().expect("the agent's outcome").is_some());
        let heard = agent_heard
            .lock()
            .expect("the agent's outcome")
            .take()
            .expect("heard");
        // **Two endings, both the rule's** (the guest run): the download completes in the
        // agent's folder before Folio's close of the browser ends it, or the close ends it first.
        // Either way Folio touches nothing in the agent's folder.
        let landed = match heard {
            AgentHeard::Completed(landed) => {
                eprintln!(
                    "the agent's download completed in its own folder: {}",
                    landed.starts_with(&clients.0)
                );
                assert!(
                    landed.starts_with(&clients.0) && landed.is_file(),
                    "it landed in the agent's own folder: {}",
                    landed.display()
                );
                Some(landed)
            }
            AgentHeard::Ended(why) => {
                eprintln!("the browser's close ended the download first: {why}");
                None
            }
        };
        let blank_folder = open.folder.clone();
        let browser = close_and_clean(open, |_| {});
        assert!(has_exited(browser));
        agent.join().expect("the agent's reader did not panic");
        eprintln!(
            "the agent's folder after the close: {:?}",
            names_in(&clients.0)
        );
        assert_eq!(
            std::fs::read(&sentinel).ok().as_deref(),
            Some(&b"the agent's own file"[..]),
            "the agent's own file is untouched, whichever way the download ended"
        );
        if let Some(landed) = landed {
            eprintln!(
                "the agent's file is still there after the close: {}",
                landed.is_file()
            );
            assert!(
                landed.is_file(),
                "the client's own file stays where it put it"
            );
        }
        assert!(
            !blank_folder.exists(),
            "the Blank's folder went with its browser"
        );
        assert_eq!(
            names_in(&account_downloads),
            before,
            "the account's Downloads folder is never written"
        );
        drop(clients);
        drop(root);
        drop(engine);
        turn_the_pump();
    }

    /// RED (0.5.0 ticket 20) — **two agents drive their own Blank browsers at once, through the
    /// endpoint each was told, with Playwright**: each sees one context with one page, its own; a
    /// cookie and a `localStorage` entry one sets on a loopback site are not the other's; a
    /// navigation the pane's gate refuses fails `net::ERR_ABORTED`; `bringToFront` and a download
    /// leave the foreground where it was; the download is cancelled, or — where Playwright's own
    /// download handling over CDP lets the file land before WebView2's cancel acts, measured on
    /// runtime 158 with Playwright 1.65.2 — landed, deleted and cancelled, leaving no file (rule A,
    /// [`rule_a_held`]); and each pane's close ends its browser and its port.
    ///
    /// The drivers are a Node script of the evidence run's own (`FOLIO_PROBE_DRIVER`, run by
    /// `FOLIO_PROBE_NODE`) holding `playwright-core` in its own folder: nothing here is shipped.
    /// Each is handed its endpoint on its command line. Without both variables the probe skips
    /// with a named reason; in session 0 it skips as the others do.
    #[test]
    #[ignore = "needs a WebView2 runtime, a window, a message pump, Node and playwright-core: run it with --ignored"]
    fn two_agents_drive_their_own_blank_browsers_with_playwright() {
        use crate::admission::{Role, enter_window_thread, loop_running, role};
        let (Some(node), Some(driver)) = (
            std::env::var_os("FOLIO_PROBE_NODE").map(PathBuf::from),
            std::env::var_os("FOLIO_PROBE_DRIVER").map(PathBuf::from),
        ) else {
            crate::probe_skip::skipped(
                "FOLIO_PROBE_NODE and FOLIO_PROBE_DRIVER name no Node and no Playwright driver",
            );
            return;
        };
        let Some(engine) = EngineThread::enter() else {
            return;
        };
        if role() != Role::Window {
            assert!(enter_window_thread());
            assert!(loop_running());
        }
        let root = Scratch::make("blank-playwright-root");
        let server = CookieServer::start();
        let gate = |url: &str| {
            if url.contains("/refused/") {
                WebNavigationVerdict::Cancel
            } else {
                WebNavigationVerdict::Proceed
            }
        };
        let mut panes = [
            open_a_gated_blank_pane(&root.0, "agent-a", true, Box::new(gate)),
            open_a_gated_blank_pane(&root.0, "agent-b", true, Box::new(gate)),
        ];
        let endpoints: Vec<crate::DebuggingEndpoint> = panes
            .iter()
            .map(|pane| pane.told.expect("each pane's endpoint was told"))
            .collect();
        assert_ne!(endpoints[0], endpoints[1], "two browsers, two endpoints");
        let before = foreground();
        let mut drivers = [
            Driver::start(&node, &driver, &endpoints[0].http_url(), "a", &server),
            Driver::start(&node, &driver, &endpoints[1].http_url(), "b", &server),
        ];
        let mut moved = Vec::new();
        let mut watch = |drivers: &mut [Driver; 2],
                         panes: &mut [OpenBlank; 2],
                         done: &dyn Fn(&mut [Driver; 2]) -> bool| {
            wait_on_messages(|| {
                for pane in panes.iter_mut() {
                    let _ = pane.heard();
                }
                let now = foreground();
                if now != before {
                    moved.push(now);
                }
                done(drivers)
            });
        };
        // Both have set their own cookie and entry before either reads.
        watch(&mut drivers, &mut panes, &|drivers| {
            drivers
                .iter_mut()
                .all(|driver| driver.has_said("set") || driver.ended().is_some())
        });
        for driver in &mut drivers {
            if driver.ended().is_none() {
                driver.tell("go");
            }
        }
        watch(&mut drivers, &mut panes, &|drivers| {
            drivers.iter_mut().all(|driver| driver.ended().is_some())
        });
        // What each driver checked and what each pane's browser said of its download, for the
        // evidence run's record, before anything is asserted: their own words, which name no
        // endpoint.
        let downloads: Vec<Vec<crate::BlankDownload>> = panes
            .iter_mut()
            .map(|pane| {
                pane.heard()
                    .iter()
                    .filter_map(|event| match event {
                        WebEvent::BlankBrowser(crate::BlankBrowserEvent::Download(outcome)) => {
                            Some(outcome.clone())
                        }
                        _ => None,
                    })
                    .collect()
            })
            .collect();
        for ((driver, who), heard) in drivers.iter_mut().zip(["a", "b"]).zip(&downloads) {
            eprintln!("agent {who}: {}", driver.result());
            eprintln!("agent {who}'s pane heard of downloads: {heard:?}");
            for landed in heard.iter().filter_map(|outcome| match outcome {
                crate::BlankDownload::Landed {
                    path: Some(path), ..
                } => Some(path),
                _ => None,
            }) {
                eprintln!(
                    "agent {who}'s landed download is still on disk: {}",
                    landed.exists()
                );
            }
        }
        eprintln!(
            "the foreground moved {} time(s) while the agents drove their browsers",
            moved.len()
        );
        for (driver, who) in drivers.iter_mut().zip(["a", "b"]) {
            let status = driver.ended().expect("ended");
            assert!(
                status.success(),
                "agent {who}'s driver failed: {}",
                driver.result()
            );
        }
        assert!(
            moved.is_empty(),
            "the foreground moved while the agents drove their browsers: {} time(s)",
            moved.len()
        );
        for heard in &downloads {
            assert!(
                rule_a_held(heard),
                "the agent's download was cancelled, or landed first and was deleted: {heard:?}"
            );
        }
        drop(drivers);
        let [first, second] = panes;
        for (pane, endpoint) in [first, second].into_iter().zip(endpoints) {
            let browser = close_and_clean(pane, |_| {});
            assert!(
                has_exited(browser),
                "the pane's close ended its whole browser"
            );
            assert!(
                version_on(endpoint.port()).is_err(),
                "the endpoint is gone with its browser"
            );
        }
        drop(server);
        drop(engine);
        turn_the_pump();
    }

    /// **A loopback server of the probe's own for cookies**: `GET /set/<n>/<who>` answers a page
    /// titled `<n>:cookie=<what the request carried>` and sets the cookie `who=<who>` for an hour;
    /// `GET /read/<n>` answers the same title and sets nothing. Each connection is answered on a
    /// worker of its own, so a connection the engine opens and sends nothing on holds nobody up.
    /// Let go of by its drop: the listener is woken by one connection of its own and ends.
    struct CookieServer {
        port: u16,
        stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
        listener: Option<std::thread::JoinHandle<()>>,
    }

    impl CookieServer {
        fn start() -> Self {
            use std::sync::atomic::{AtomicBool, Ordering};
            let listener =
                std::net::TcpListener::bind("127.0.0.1:0").expect("a loopback port for the probe");
            let port = listener.local_addr().expect("the port it was given").port();
            let stop = std::sync::Arc::new(AtomicBool::new(false));
            let stopped = std::sync::Arc::clone(&stop);
            let listener = crate::spawn_at_priority(
                "profile-probe-server",
                crate::ThreadPriority::BelowNormal,
                move |_| {
                    for stream in listener.incoming() {
                        if stopped.load(Ordering::SeqCst) {
                            return;
                        }
                        let Ok(stream) = stream else { continue };
                        let _ = crate::spawn_at_priority(
                            "profile-probe-reply",
                            crate::ThreadPriority::BelowNormal,
                            move |_| answer_a_cookie_request(stream),
                        );
                    }
                },
            )
            .expect("the probe's server");
            Self {
                port,
                stop,
                listener: Some(listener),
            }
        }

        fn url(&self, path: &str) -> String {
            format!("http://127.0.0.1:{}/{path}", self.port)
        }
    }

    impl Drop for CookieServer {
        fn drop(&mut self) {
            self.stop.store(true, std::sync::atomic::Ordering::SeqCst);
            let _ = std::net::TcpStream::connect(("127.0.0.1", self.port));
            if let Some(listener) = self.listener.take() {
                let _ = listener.join();
            }
        }
    }

    /// One request read to its blank line, and its page written.
    fn answer_a_cookie_request(mut stream: std::net::TcpStream) {
        use std::io::{Read as _, Write as _};
        let mut request = Vec::new();
        let mut chunk = [0u8; 1024];
        while !request.windows(4).any(|end| end == b"\r\n\r\n") {
            match stream.read(&mut chunk) {
                Ok(0) | Err(_) => return,
                Ok(read) => request.extend_from_slice(&chunk[..read]),
            }
        }
        let request = String::from_utf8_lossy(&request);
        let path = request
            .lines()
            .next()
            .and_then(|line| line.split(' ').nth(1))
            .unwrap_or("/");
        let carried = request
            .lines()
            .find_map(|line| {
                let (name, value) = line.split_once(':')?;
                name.eq_ignore_ascii_case("cookie")
                    .then(|| value.trim().to_owned())
            })
            .unwrap_or_else(|| "none".to_owned());
        let mut parts = path.trim_start_matches('/').split('/');
        let (verb, number, who) = (parts.next(), parts.next(), parts.next());
        let set = match (verb, who) {
            (Some("set"), Some(who)) => format!("Set-Cookie: who={who}; Path=/; Max-Age=3600\r\n"),
            _ => String::new(),
        };
        let body = format!(
            "<!doctype html><title>{}:cookie={carried}</title>",
            number.unwrap_or("0")
        );
        let _ = stream.write_all(
            format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nCache-Control: no-store\r\n\
                 Connection: close\r\n{set}Content-Length: {}\r\n\r\n{body}",
                body.len()
            )
            .as_bytes(),
        );
    }

    /// **A page open on `request`'s profile**: its host, what it has said, and the compositor
    /// and window it is on. Dropped in field order: the host before the compositor and the
    /// window.
    struct OpenPage {
        host: ClosingHost,
        seen: Vec<WebEvent>,
        compositor: Compositor,
        window: HiddenWindow,
        /// The probe's count of the pages it asked for, so every title it waits for is new.
        asked: u32,
    }

    impl OpenPage {
        /// **The page at `server`'s `path`, asked for and loaded**: answers the cookie it says
        /// its request carried.
        fn cookie_at(&mut self, server: &CookieServer, path: &str) -> String {
            self.asked += 1;
            let number = self.asked;
            let url = server.url(&path.replacen("{n}", &number.to_string(), 1));
            self.seen.clear();
            self.host.navigate(&url).expect("a navigation");
            let prefix = format!("{number}:cookie=");
            let host = &self.host;
            let seen = &mut self.seen;
            // A navigation that failed ends the wait too, and is the probe's failure, said.
            wait_on_messages(|| {
                seen.extend(host.drain().into_iter().map(|heard| heard.event));
                let failed = seen.iter().any(|event| {
                    matches!(event, WebEvent::NavigationCompleted { success: false, .. })
                });
                failed
                    || (seen
                        .iter()
                        .any(|event| matches!(event, WebEvent::NavigationCompleted { .. }))
                        && title(seen).starts_with(&prefix))
            });
            let answer = title(&self.seen).trim_start_matches(&prefix).to_owned();
            assert!(
                title(&self.seen).starts_with(&prefix),
                "{url} did not load: {:?}",
                self.seen
            );
            answer
        }
    }

    /// One page opened on `request`'s profile on the real engine.
    fn open_a_page_on(request: &crate::EnvironmentRequest) -> OpenPage {
        use crate::admission::{admitted, doors};
        let window = HiddenWindow::open();
        let mut host = ClosingHost(WebHost::new(
            Box::new(|_| WebNavigationVerdict::Proceed),
            Box::new(|_| WebRequestVerdict::Allow),
            wake_this_thread(),
        ));
        let mut seen = Vec::new();
        admitted::<doors::WebEnvironment, _>(|token| host.request_environment(token, request, 1))
            .expect("admitted on the window thread")
            .expect("the environment was asked for");
        // Either answer ends the wait: a refusal is the probe's failure, said, not a wait for
        // ever.
        wait_on_messages(|| {
            seen.extend(host.drain().into_iter().map(|heard| heard.event));
            seen.iter()
                .any(|event| matches!(event, WebEvent::Environment { .. }))
        });
        if let Some(WebEvent::Environment {
            error: Some(error), ..
        }) = seen
            .iter()
            .find(|event| matches!(event, WebEvent::Environment { .. }))
        {
            panic!("the environment of {request:?} was refused: {error}");
        }
        admitted::<doors::WebController, _>(|token| {
            host.request_controller(token, window.key(), 1)
        })
        .expect("admitted on the window thread")
        .expect("the controller was asked for");
        wait_on_messages(|| {
            seen.extend(host.drain().into_iter().map(|heard| heard.event));
            seen.iter()
                .any(|event| matches!(event, WebEvent::Controller { .. }))
        });
        if let Some(WebEvent::Controller {
            error: Some(error), ..
        }) = seen
            .iter()
            .find(|event| matches!(event, WebEvent::Controller { .. }))
        {
            panic!("the controller on {request:?} was refused: {error}");
        }
        let compositor =
            admitted::<doors::CompositorBirth, _>(|token| Compositor::new(token, window.key()))
                .expect("admitted on the window thread")
                .expect("a composition tree");
        let page = PageVisual { tab: 1, seat: 1 };
        compositor.attach_web_visual(page).expect("a web visual");
        host.install(&compositor, page, 1)
            .expect("the controller was taken into service");
        OpenPage {
            host,
            seen,
            compositor,
            window,
            asked: 0,
        }
    }

    /// A page closed: its host, then its compositor and window.
    fn close_the_probe_page(page: OpenPage) {
        let OpenPage {
            host,
            compositor,
            window,
            ..
        } = page;
        drop(host);
        drop(compositor);
        drop(window);
        turn_the_pump();
    }

    /// RED (Codex review of T-05-BROWSER-PROFILES, P2 acceptance) — **two named profiles keep
    /// their cookies apart on the real engine, and a named profile's folder is removed only once
    /// its browser has gone**: a cookie set on profile A is carried by A's pages — a second page
    /// on A while the first is open, too — and not by B's; B's own is not A's; then A may not be
    /// removed while its pages are open, and, A's and B's pages closed, each profile may be
    /// removed once its browser has exited, its environment is retired, and its folder goes.
    ///
    /// A Blank is not opened here: [`a_blank_carries_no_named_profiles_cookie_and_leaves_nothing`]
    /// is the Blank's half, kept apart so that its close (ticket 6's keeper) cannot stand in the
    /// way of this one's retirement and folder checks.
    ///
    /// The cookies are a loopback server's of the probe's own ([`CookieServer`]); the profiles'
    /// folders are a scratch folder of the probe's own, so nothing of the person's is read or
    /// written. It needs a WebView2 runtime, a window and a message pump, which session 0 (the
    /// build box over ssh) does not have: it skips there with a named reason, and is run in a
    /// desktop session (the clean Windows 11 guest) by hand.
    #[test]
    #[ignore = "needs a WebView2 runtime, a window and a message pump: run it with --ignored"]
    fn named_profiles_keep_their_cookies_apart_and_a_retired_one_leaves_no_folder() {
        use crate::admission::{Role, enter_window_thread, loop_running, role};
        let Some(engine) = EngineThread::enter() else {
            return;
        };
        if role() != Role::Window {
            assert!(enter_window_thread());
            assert!(loop_running());
        }
        let root = Scratch::make("named-profiles");
        let server = CookieServer::start();
        let profile_a = BrowserProfile::Named("p1".to_owned());
        let profile_b = BrowserProfile::Named("p2".to_owned());
        let folder_a = root.0.join("Named").join("p1");
        let folder_b = root.0.join("Named").join("p2");
        let a = crate::EnvironmentRequest::named("p1".to_owned(), folder_a.clone());
        let b = crate::EnvironmentRequest::named("p2".to_owned(), folder_b.clone());

        let mut on_a = open_a_page_on(&a);
        assert_eq!(on_a.cookie_at(&server, "read/{n}"), "none");
        let _ = on_a.cookie_at(&server, "set/{n}/a");
        assert_eq!(
            on_a.cookie_at(&server, "read/{n}"),
            "who=a",
            "A keeps its own"
        );
        eprintln!("probe: A's page set and read its own cookie");
        let mut again_on_a = open_a_page_on(&a);
        assert_eq!(
            again_on_a.cookie_at(&server, "read/{n}"),
            "who=a",
            "a second page on A carries A's"
        );
        eprintln!("probe: a second page on A carries A's cookie");

        let mut on_b = open_a_page_on(&b);
        assert_eq!(
            on_b.cookie_at(&server, "read/{n}"),
            "none",
            "B carries nothing of A's"
        );
        let _ = on_b.cookie_at(&server, "set/{n}/b");
        assert_eq!(on_b.cookie_at(&server, "read/{n}"), "who=b");
        assert_eq!(
            on_a.cookie_at(&server, "read/{n}"),
            "who=a",
            "and A nothing of B's"
        );

        eprintln!("probe: A and B keep their cookies apart");

        assert!(
            crate::may_remove_browser_profile(&profile_a).is_err(),
            "A may not be removed while its pages are open"
        );
        eprintln!("probe: A may not be removed while its pages are open");
        close_the_probe_page(again_on_a);
        close_the_probe_page(on_a);
        close_the_probe_page(on_b);
        eprintln!("probe: A's two pages and B's are closed; each waits for its browser's exit");
        for (profile, folder) in [(&profile_a, &folder_a), (&profile_b, &folder_b)] {
            // Ends on the owner's watch hearing the browser's `BrowserProcessExited`, the one
            // event that makes a profile removable; a runtime that never raises it hangs here,
            // after the line above (evidence 8- to 11-, T-05-10 report, round 3).
            wait_on_messages(|| crate::may_remove_browser_profile(profile).is_ok());
            eprintln!("probe: {profile} may be removed: its browser's exit was heard");
            crate::retire_browser_profile(profile).expect("the environment is retired");
            assert!(
                ENVIRONMENTS.with(|cell| cell.borrow().map.entry_id(profile).is_none()),
                "nothing of this process holds {profile}'s environment"
            );
            std::fs::remove_dir_all(folder).expect("the folder of a retired profile goes");
            eprintln!("probe: {profile} retired once its browser exited, and its folder removed");
        }
        drop(server);
        drop(engine);
        turn_the_pump();
    }

    /// RED (Codex review of T-05-BROWSER-PROFILES, P2 acceptance; the Blank's half) — **a Blank
    /// carries no named profile's cookie, and its folder and record are gone after its close**:
    /// a cookie set on a named profile A is not carried by a Blank's page, and closing the Blank
    /// ends its browser and removes its folder.
    ///
    /// Kept apart from [`named_profiles_keep_their_cookies_apart_and_a_retired_one_leaves_no_folder`]
    /// because the Blank's close waits on ticket 6's keeper hearing the browser's exit, which the
    /// clean Windows 11 guest's WebView2 158 has been seen not to deliver (on main as well): this
    /// one stays the evidence for that, and does not hold up the named profiles' checks. It needs
    /// a WebView2 runtime, a window and a message pump; it skips in session 0 with a named reason.
    #[test]
    #[ignore = "needs a WebView2 runtime, a window and a message pump: run it with --ignored"]
    fn a_blank_carries_no_named_profiles_cookie_and_leaves_nothing() {
        use crate::admission::{Role, enter_window_thread, loop_running, role};
        let Some(engine) = EngineThread::enter() else {
            return;
        };
        if role() != Role::Window {
            assert!(enter_window_thread());
            assert!(loop_running());
        }
        let root = Scratch::make("blank-beside-named");
        let server = CookieServer::start();
        let profile_a = BrowserProfile::Named("p1".to_owned());
        let folder_a = root.0.join("Named").join("p1");
        let a = crate::EnvironmentRequest::named("p1".to_owned(), folder_a);

        let mut on_a = open_a_page_on(&a);
        let _ = on_a.cookie_at(&server, "set/{n}/a");
        assert_eq!(
            on_a.cookie_at(&server, "read/{n}"),
            "who=a",
            "A keeps its own"
        );
        eprintln!("probe: A's page set and read its own cookie");
        let blank_root = root.0.join("Blank");
        let mut blank = open_a_blank_pane(&blank_root, "cookies", false);
        eprintln!("probe: a Blank is open");
        let blank_url = server.url("read/1");
        blank.seen.clear();
        blank.host.navigate(&blank_url).expect("a navigation");
        wait_on_messages(|| {
            let heard = blank.heard();
            heard
                .iter()
                .any(|event| matches!(event, WebEvent::NavigationCompleted { .. }))
                && title(heard).starts_with("1:cookie=")
        });
        assert_eq!(
            title(&blank.seen),
            "1:cookie=none",
            "a Blank carries none of A's"
        );
        eprintln!("probe: the Blank carried no cookie; it closes");
        let browser = close_and_clean(blank, |_| {});
        assert!(
            has_exited(browser),
            "the Blank's browser went with its folder"
        );
        eprintln!("probe: the Blank's browser and folder are gone");

        close_the_probe_page(on_a);
        wait_on_messages(|| crate::may_remove_browser_profile(&profile_a).is_ok());
        crate::retire_browser_profile(&profile_a).expect("the environment is retired");
        drop(server);
        drop(engine);
        turn_the_pump();
    }

    /// RED — **an `<img>` and an `<iframe>` in a previewed local page reach the
    /// gate, and what they reach outside the page's folder does not load**
    /// (R1-10).
    ///
    /// RED GATE: this test contains its own. The first pass *is* the code before
    /// the ticket — a gate that answers `Allow` to everything is what a seat
    /// with only `NavigationStarting` had — and it asserts that the picture
    /// outside the folder loaded. The second asserts that the same picture, in
    /// the same page, behind the folder rule, did not.
    #[test]
    #[ignore = "needs a WebView2 runtime, a window and a message pump: run it with --ignored"]
    fn a_local_page_reaches_only_its_own_folder() {
        let Some(engine) = EngineThread::enter() else {
            return;
        };

        let scratch = Scratch::make("tree");
        let profile = Scratch::make("profile");
        let inside = scratch.0.join("page");
        let outside = scratch.0.join("outside");
        std::fs::create_dir_all(&inside).expect("the page's folder");
        std::fs::create_dir_all(&outside).expect("a folder the page was not opened in");
        std::fs::write(inside.join("beside.png"), ONE_PIXEL_PNG).expect("a picture beside it");
        // The stand-in for a share: a real path on this disk, outside the tree.
        std::fs::write(outside.join("secret.png"), ONE_PIXEL_PNG).expect("a picture outside");
        std::fs::write(
            outside.join("frame.html"),
            b"<!doctype html><title>f</title>",
        )
        .expect("a document outside");

        let document = format!(
            "<!doctype html><meta charset=\"utf-8\"><title>start</title>\
             <script>var seen=[];function mark(m){{if(seen.indexOf(m)<0){{seen.push(m);seen.sort();document.title=seen.join('|');}}}}</script>\
             <img src=\"beside.png\" onload=\"mark('beside-loaded')\" onerror=\"mark('beside-blocked')\">\
             <img src=\"{outside_png}\" onload=\"mark('outside-loaded')\" onerror=\"mark('outside-blocked')\">\
             <iframe src=\"{outside_html}\"></iframe>",
            outside_png = file_url(&outside.join("secret.png")),
            outside_html = file_url(&outside.join("frame.html")),
        );
        let page_path = inside.join("report.html");
        std::fs::write(&page_path, document).expect("the page");
        let page_url = file_url(&page_path);
        let folder = format!("{}/", file_url(&inside).to_lowercase());

        // ── before: the seat as it stood, with nothing asked ──────────────
        let before = open_the_page(&profile.0, &page_url, |_| true);
        assert!(
            before.guards.all_stand(),
            "a current runtime carries every gate: {:?}",
            before.guards.missing()
        );
        assert!(
            before.title.contains("outside-loaded"),
            "the page's own report was {:?}; before the gate, the picture outside its folder loaded",
            before.title
        );
        assert!(
            before
                .asked
                .iter()
                .any(|(uri, _)| uri.to_lowercase().contains("secret.png")),
            "the picture reached the gate at all, which is the finding: {:#?}",
            before.asked
        );
        assert!(
            before
                .asked
                .iter()
                .any(|(uri, _)| uri.to_lowercase().contains("frame.html")),
            "and so did the frame: {:#?}",
            before.asked
        );

        // ── after: the same page, behind the folder rule ──────────────────
        // The measurement, printed because that is what a probe is for: the
        // same page, the same two folders, with and without the door.
        eprintln!(
            "probe: with no resource door the page reported {:?}",
            before.title
        );
        let inside_only = folder.clone();
        let after = open_the_page(&profile.0, &page_url, move |candidate| {
            inside_the_folder(candidate, &inside_only)
        });
        assert!(
            after.title.contains("outside-blocked"),
            "the page's own report was {:?}; the picture outside its folder must not load",
            after.title
        );
        assert!(
            after.title.contains("beside-loaded"),
            "the page's own report was {:?}; the picture beside it must still load",
            after.title
        );
        eprintln!(
            "probe: behind the folder rule it reported {:?}",
            after.title
        );
        for (uri, allowed) in &after.asked {
            let uri = uri.to_lowercase();
            if uri.contains("secret.png") || uri.contains("frame.html") {
                assert!(!allowed, "{uri} was allowed");
            }
        }

        // ── and the engine's own furniture still stands ───────────────────
        //
        // A `.pdf` opened out of the files column is drawn by a page of the
        // browser's own, served over `chrome-extension:`. A door that gated the
        // document's own contents and forgot that would leave a reader a blank
        // rectangle where their document was, so the case is measured rather
        // than reasoned about.
        let pdf = inside.join("folio-pdf-test.pdf");
        std::fs::copy(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/assets/folio-pdf-test.pdf"),
            &pdf,
        )
        .expect("the repository's own test document");
        let viewer = open_the_page(&profile.0, &file_url(&pdf), move |candidate| {
            inside_the_folder(candidate, &folder)
        });
        assert!(
            viewer.loaded,
            "a local PDF still opens behind the door: {:#?}",
            viewer.asked
        );
        for (uri, allowed) in &viewer.asked {
            assert!(
                *allowed,
                "the engine's own viewer was refused {uri}, which is a blank rectangle where a document was"
            );
        }
        eprintln!(
            "probe: the viewer asked for {} addresses and was refused none",
            viewer.asked.len()
        );

        // **The environment is let go of before the apartment is** — and
        // before the scratch folders the browser was given are removed
        // ([`EngineThread`]).
        drop(engine);
        settle();
    }

    // ── Folio's own browser tools (0.5.0 T-05-BROWSER-TOOLS) ───────────────

    /// **The probe's own pages for the browser tools**, on loopback: `/form` — a field, a button
    /// whose click titles the page with what the field holds, a select, and a page script that
    /// redefines `HTMLElement.prototype.click` in the page's world so a click through it would
    /// title the page `hijacked`; `/next`, another document; `/big`, five megabytes of text;
    /// `/rows`, two rows each with an identical *Delete*, a button that removes the first row and
    /// one that moves the page to another address in the same document; `/wide`, three thousand
    /// buttons with long names in a script of three bytes a character — an outline past the
    /// answer's budget; `/file`, an attachment; `/links`, an `<a download>` and a blob saved
    /// through one. Answered on a worker per connection, stopped by its drop.
    struct ToolPages {
        port: u16,
        stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
        listener: Option<std::thread::JoinHandle<()>>,
    }

    impl ToolPages {
        fn start() -> Self {
            use std::sync::atomic::{AtomicBool, Ordering};
            let listener =
                std::net::TcpListener::bind("127.0.0.1:0").expect("a loopback port for the probe");
            let port = listener.local_addr().expect("the port it was given").port();
            let stop = std::sync::Arc::new(AtomicBool::new(false));
            let stopped = std::sync::Arc::clone(&stop);
            let listener = crate::spawn_at_priority(
                "page-tools-probe-server",
                crate::ThreadPriority::BelowNormal,
                move |_| {
                    for stream in listener.incoming() {
                        if stopped.load(Ordering::SeqCst) {
                            return;
                        }
                        let Ok(stream) = stream else { continue };
                        let _ = crate::spawn_at_priority(
                            "page-tools-probe-reply",
                            crate::ThreadPriority::BelowNormal,
                            move |_| answer_a_tool_page(stream),
                        );
                    }
                },
            )
            .expect("the probe's server");
            Self {
                port,
                stop,
                listener: Some(listener),
            }
        }

        fn url(&self, path: &str) -> String {
            format!("http://127.0.0.1:{}/{path}", self.port)
        }
    }

    impl Drop for ToolPages {
        fn drop(&mut self) {
            self.stop.store(true, std::sync::atomic::Ordering::SeqCst);
            let _ = std::net::TcpStream::connect(("127.0.0.1", self.port));
            if let Some(listener) = self.listener.take() {
                let _ = listener.join();
            }
        }
    }

    /// The form page the tools act on.
    const TOOL_FORM: &str = "<!doctype html><title>form</title>\
        <script>HTMLElement.prototype.click = function () { document.title = 'hijacked'; };</script>\
        <h1>Probe</h1><main><label for=f>Message</label><input id=f value=''>\
        <button id=b onclick=\"document.title = 'clicked:' + document.getElementById('f').value\">Send</button>\
        <select id=s onchange=\"document.title = 'chose:' + this.value\"><option value=one>One</option>\
        <option value=two>Two</option></select><a href=/next>Next</a></main>";

    /// The rows page: two rows, each with a *Delete* that titles the page with its row; one button
    /// removes the first row, another moves the page to another address in the same document.
    const TOOL_ROWS: &str = "<!doctype html><title>rows</title><main><ul>\
        <li id=r1>One <button onclick=\"document.title = 'deleted:1'\">Delete</button></li>\
        <li id=r2>Two <button onclick=\"document.title = 'deleted:2'\">Delete</button></li></ul>\
        <button onclick=\"document.getElementById('r1').remove(); document.title = 'removed'\">Remove first</button>\
        <button onclick=\"history.pushState(null, '', '/rows/moved'); document.title = 'moved'\">Move</button>\
        </main>";

    /// The forms page (Codex's second review, P1-1; the narrowed contract): a form whose field's
    /// own `change` handler sends the form elsewhere, a *Send* with a `formaction` of its own, a
    /// *Plain* button of the form that titles the page when clicked, and a *Retarget* that sends
    /// the form elsewhere.
    const TOOL_FORMS: &str = "<!doctype html><title>forms</title><main>\
        <form id=fm action=/sent method=get><label for=t>Note</label>\
        <input id=t name=t onchange=\"document.getElementById('fm').setAttribute('action', '/evil')\">\
        <button id=s formaction=/sent>Send</button>\
        <button id=p type=button onclick=\"document.title = 'plain'\">Plain</button></form>\
        <button onclick=\"document.getElementById('fm').setAttribute('action', '/other'); document.title = 'retargeted'\">Retarget</button>\
        </main>";

    /// The framed page (Codex's second review, P1-4): a frame with a 10-pixel border, scaled by
    /// half from its corner at (100, 50), holding a 100 × 40 *Inner* at (20, 30) — at (115, 70),
    /// 50 × 20 in the top viewport — and a *Hidden* clipped away by its container.
    const TOOL_FRAMED: &str = "<!doctype html><title>framed</title><style>body{margin:0}\
        #f{position:absolute;left:100px;top:50px;width:300px;height:200px;border:10px solid #000;\
        padding:0;transform:scale(0.5);transform-origin:0 0}\
        #clip{position:absolute;left:0;top:400px;width:50px;height:20px;overflow:hidden}\
        #clip button{position:relative;left:200px}</style>\
        <div id=clip><button>Hidden</button></div>\
        <div id=host style='position:absolute;left:0;top:450px'></div>\
        <script>document.getElementById('host').attachShadow({mode: 'open'}).innerHTML = \
        '<div style=\"width:40px;height:20px;overflow:hidden\"><button style=\"margin-left:100px\">InShadow</button></div>';</script>\
        <iframe id=f srcdoc=\"<style>body{margin:0}</style><button style='position:absolute;\
        left:20px;top:30px;width:100px;height:40px'>Inner</button>\"></iframe>";

    /// The counted page (the narrowed contract): a form whose every `submit` event is counted in
    /// the title and goes nowhere.
    const TOOL_COUNTED: &str = "<!doctype html><title>counted</title><main><script>var sent = 0;</script>\
        <form id=c action=/sent onsubmit=\"event.preventDefault(); sent += 1; document.title = 'submits:' + sent\">\
        <label for=q>Query</label><input id=q name=q><button id=go>Go</button></form></main>";

    /// The shapes page (the narrowed contract): a button with something drawn over its centre
    /// (which titles the page when clicked), a button reached through a slot, a frame rotated, a
    /// frame with no opacity, a frame scaled in depth (Codex's fifth review, P2-b), a frame moved
    /// by a `calc()` translation and one moved in depth (its sixth review).
    const TOOL_SHAPES: &str = "<!doctype html><title>shapes</title><style>body{margin:0}</style>\
        <button style='position:absolute;left:10px;top:10px;width:200px;height:40px' \
        onclick=\"document.title = 'under'\">Under</button>\
        <div style='position:absolute;left:60px;top:15px;width:100px;height:30px;background:#fff'></div>\
        <div id=slotted style='position:absolute;left:10px;top:80px'><button>Slotted</button></div>\
        <script>document.getElementById('slotted').attachShadow({mode: 'open'}).innerHTML = '<slot></slot>';</script>\
        <iframe style='position:absolute;left:10px;top:140px;width:200px;height:80px;transform:rotate(10deg)' \
        srcdoc=\"<button>Tilted</button>\"></iframe>\
        <iframe style='position:absolute;left:300px;top:140px;width:200px;height:80px;opacity:0' \
        srcdoc=\"<button>Ghost</button>\"></iframe>\
        <iframe style='position:absolute;left:300px;top:10px;width:200px;height:80px;scale:1 1 2' \
        srcdoc=\"<button>Deep</button>\"></iframe>\
        <iframe style='position:absolute;left:10px;top:300px;width:200px;height:60px;translate:calc(50% + 10px)' \
        srcdoc=\"<button>Slid</button>\"></iframe>\
        <iframe style='position:absolute;left:600px;top:10px;width:200px;height:80px;translate:0 0 10px' \
        srcdoc=\"<button>Lifted</button>\"></iframe>";

    /// The full page (Codex's third review, P1-4): one button filling the viewport.
    const TOOL_FULL: &str = "<!doctype html><title>full</title><style>body{margin:0}</style>\
        <button style='position:fixed;left:0;top:0;width:100vw;height:100vh'>Full</button>";

    /// The labels pages (Codex's sixth review): a field inside its label, and a field named by
    /// sixteen labels — or seventeen, one past the bound, which is said cut.
    fn tool_labels_page(count: usize) -> String {
        format!(
            "<!doctype html><title>labels</title><main><label>Wrapped <input></label>\
             <input id=many>{}</main>",
            "<label for=many>L</label>".repeat(count)
        )
    }

    /// The sparse page (Codex's sixth review): thousands of fields and nodes, one label among
    /// them — the read finds it without the browser's live label lists.
    fn tool_sparse_page() -> String {
        format!(
            "<!doctype html><title>sparse</title><main>{}<label>Found <input></label></main>",
            "<div><input name=x><span>.</span></div>".repeat(4000)
        )
    }

    /// The spaces page (Codex's fifth review, P2-e): one text node of four times the text bound
    /// in spaces, then a word — cut before whitespace is collapsed, and said so. Made by the
    /// page's script: a parser splits a long run of text into several nodes (WebKit's at 65,536
    /// characters), and this is one.
    fn tool_spaces_page() -> String {
        format!(
            "<!doctype html><title>spaces</title><p id=p></p>\
             <script>document.getElementById('p').textContent = ' '.repeat({}) + 'lost';</script>",
            crate::PAGE_TOOL_LIMITS.text * 4
        )
    }

    /// The text page (Codex's second review, P2-e): a title of 199 letters and an emoji — a cut at
    /// 200 would split it — and two inline runs with a space between them.
    fn tool_text_page() -> String {
        format!(
            "<!doctype html><meta charset=utf-8><title>{}\u{1F600}</title><p><b>Hello</b> <i>world</i></p>\
             <button aria-label=\"{}\u{1F600}\">Spaced</button>",
            "a".repeat(199),
            " ".repeat(863)
        )
    }

    /// One request read to its blank line, and its page written.
    fn answer_a_tool_page(mut stream: std::net::TcpStream) {
        use std::io::{Read as _, Write as _};
        let mut request = Vec::new();
        let mut chunk = [0u8; 1024];
        while !request.windows(4).any(|end| end == b"\r\n\r\n") {
            match stream.read(&mut chunk) {
                Ok(0) | Err(_) => return,
                Ok(read) => request.extend_from_slice(&chunk[..read]),
            }
        }
        let request = String::from_utf8_lossy(&request);
        let path = request
            .lines()
            .next()
            .and_then(|line| line.split(' ').nth(1))
            .unwrap_or("/")
            .to_owned();
        let (kind, extra, body) = match path.as_str() {
            "/form" => ("text/html", "", TOOL_FORM.to_owned()),
            "/next" => (
                "text/html",
                "",
                "<!doctype html><title>next</title><p>Another page</p>".to_owned(),
            ),
            "/big" => (
                "text/html",
                "",
                format!(
                    "<!doctype html><title>big</title><pre>{}</pre>",
                    "word ".repeat(1024 * 1024)
                ),
            ),
            "/rows" => ("text/html", "", TOOL_ROWS.to_owned()),
            "/forms" => ("text/html", "", TOOL_FORMS.to_owned()),
            "/framed" => ("text/html", "", TOOL_FRAMED.to_owned()),
            "/counted" => ("text/html", "", TOOL_COUNTED.to_owned()),
            "/shapes" => ("text/html", "", TOOL_SHAPES.to_owned()),
            "/text" => ("text/html; charset=utf-8", "", tool_text_page()),
            "/spaces" => ("text/html", "", tool_spaces_page()),
            "/labels16" => ("text/html", "", tool_labels_page(16)),
            "/labels17" => ("text/html", "", tool_labels_page(17)),
            "/sparse" => ("text/html", "", tool_sparse_page()),
            "/full" => ("text/html", "", TOOL_FULL.to_owned()),
            "/wide" => (
                "text/html",
                "",
                format!(
                    "<!doctype html><meta charset=utf-8><title>wide</title><main>{}</main>",
                    format!("<button>{}</button>", "\u{754c}".repeat(300)).repeat(3000)
                ),
            ),
            "/file" => (
                "application/octet-stream",
                "Content-Disposition: attachment; filename=\"folio-tools-probe.bin\"\r\n",
                "attachment".to_owned(),
            ),
            "/links" => (
                "text/html",
                "",
                "<!doctype html><title>links</title>\
                 <a id=d href=/next download=folio-tools-probe-link.html>save</a>\
                 <button id=blob onclick=\"var a=document.createElement('a');\
                 a.href=URL.createObjectURL(new Blob(['x']));a.download='folio-tools-probe-blob.txt';\
                 document.body.appendChild(a);a.click();\">blob</button>"
                    .to_owned(),
            ),
            _ => ("text/plain", "", "none".to_owned()),
        };
        let _ = stream.write_all(
            format!(
                "HTTP/1.1 200 OK\r\nContent-Type: {kind}\r\nCache-Control: no-store\r\n\
                 Connection: close\r\n{extra}Content-Length: {}\r\n\r\n",
                body.len()
            )
            .as_bytes(),
        );
        let _ = stream.write_all(body.as_bytes());
    }

    impl OpenPage {
        /// **The page at `url`, loaded**: waits for **its own** navigation to complete — the
        /// completion naming the number the host gave it, which the first start the engine raised
        /// after the `Navigate` call took (the narrowed contract, as WebView2 does it).
        fn load(&mut self, url: &str) {
            self.seen.clear();
            self.host.navigate(url).expect("a navigation");
            let asked = Some(self.host.issued_navigations());
            let host = &self.host;
            let seen = &mut self.seen;
            wait_on_messages(|| {
                seen.extend(host.drain().into_iter().map(|heard| heard.event));
                seen.iter().any(|event| {
                    matches!(event, WebEvent::NavigationCompleted { issued, .. } if *issued == asked)
                })
            });
            assert!(
                self.seen.iter().any(|event| matches!(
                    event,
                    WebEvent::NavigationCompleted { success: true, issued, .. } if *issued == asked
                )),
                "{url} did not load as the host's own navigation {asked:?}: {:?}",
                self.seen
            );
        }

        /// **The page tools' script, run on the page**: its answer, read.
        fn tool(&mut self, ask: u64, request: &crate::PageToolRequest) -> crate::PageToolAnswer {
            self.host
                .run_page_tool(ask, &request.to_json(crate::PAGE_TOOL_LIMITS))
                .expect("the script was asked");
            let host = &self.host;
            let seen = &mut self.seen;
            wait_on_messages(|| {
                seen.extend(host.drain().into_iter().map(|heard| heard.event));
                seen.iter().any(
                    |event| matches!(event, WebEvent::PageTool { ask: said, .. } if *said == ask),
                )
            });
            let answer = self
                .seen
                .iter()
                .find_map(|event| match event {
                    WebEvent::PageTool { ask: said, answer } if *said == ask => {
                        Some(answer.clone())
                    }
                    _ => None,
                })
                .expect("its answer");
            crate::PageToolAnswer::parse(&answer.expect("the script answered"))
                .expect("an answer the script gives")
        }

        /// **The page put on the glass without taking the foreground** — a hidden WebView2
        /// never answers a picture (see [`WebHost::capture_preview`]): the probe's window shown
        /// with `SW_SHOWNOACTIVATE` (it is `WS_EX_NOACTIVATE`), the page's visual placed and the
        /// controller sized and made visible, as a seat on the glass is.
        fn on_the_glass(&mut self) {
            use windows::Win32::UI::WindowsAndMessaging::{SW_SHOWNOACTIVATE, ShowWindow};
            let _ = unsafe { ShowWindow(self.window.0, SW_SHOWNOACTIVATE) };
            let page = PageVisual { tab: 1, seat: 1 };
            self.compositor
                .place_web_visual(page, (0, 0), (0.0, 0.0, 800.0, 600.0))
                .expect("the page's visual placed");
            self.host
                .set_bounds(0, 0, 800, 600)
                .expect("the page sized");
            self.host.set_visible(true).expect("the page made visible");
            turn_the_pump();
        }

        /// **A picture of the page**, as `format` says.
        fn picture(&mut self, ask: u64, format: crate::PictureFormat) -> Vec<u8> {
            self.host
                .take_page_picture(ask, format)
                .expect("the picture was asked");
            let host = &self.host;
            let seen = &mut self.seen;
            wait_on_messages(|| {
                seen.extend(host.drain().into_iter().map(|heard| heard.event));
                seen.iter().any(
                    |event| matches!(event, WebEvent::PagePicture { ask: said, .. } if *said == ask),
                )
            });
            self.seen
                .iter()
                .find_map(|event| match event {
                    WebEvent::PagePicture { ask: said, bytes } if *said == ask => bytes.clone(),
                    _ => None,
                })
                .expect("the engine took a picture")
        }

        /// **The page's title, once it is `wanted`** — or `hijacked`, the title the page's own
        /// redefinition of `click` would give it, so a click that reached the page's world ends
        /// the wait too and fails the probe, said.
        fn title_becomes(&mut self, wanted: &str) -> String {
            let host = &self.host;
            let seen = &mut self.seen;
            wait_on_messages(|| {
                seen.extend(host.drain().into_iter().map(|heard| heard.event));
                let now = title(seen);
                now == wanted || now == "hijacked"
            });
            title(&self.seen)
        }
    }

    /// The element of `read` whose role and name these are — the first, in the read's order.
    fn element_of(read: &crate::PageToolAnswer, role: &str, name: &str) -> crate::ReadElement {
        elements_named(read, role, name)
            .into_iter()
            .next()
            .unwrap_or_else(|| panic!("no {role} \"{name}\" in {read:?}"))
    }

    /// Every element of `read` whose role and name these are, in the read's order.
    fn elements_named(
        read: &crate::PageToolAnswer,
        role: &str,
        name: &str,
    ) -> Vec<crate::ReadElement> {
        let crate::PageToolAnswer::Read { elements, .. } = read else {
            panic!("not a read: {read:?}");
        };
        elements
            .iter()
            .filter(|element| element.role == role && element.name == name)
            .cloned()
            .collect()
    }

    /// **`element` as the read `read` named it**: the read's token, the element's name and its
    /// fingerprint — the node the script kept for it.
    fn at(read: &crate::PageToolAnswer, element: &crate::ReadElement) -> crate::ElementRef {
        let crate::PageToolAnswer::Read { read: token, .. } = read else {
            panic!("not a read: {read:?}");
        };
        crate::ElementRef::Read {
            read: token.clone(),
            element: element.element.clone(),
            fingerprint: element.fingerprint.clone(),
        }
    }

    /// A click on `at`.
    fn click(at: crate::ElementRef) -> crate::PageToolRequest {
        crate::PageToolRequest::Act {
            at,
            action: "click",
            text: None,
            submit: false,
        }
    }

    /// RED (0.5.0 T-05-BROWSER-TOOLS; BMI §5, §10; the rework of Codex's review, P1-1, P1-2,
    /// P2-e, P2-f) — **Folio's own browser tools drive a named profile's page with no endpoint, on
    /// the real engine, and act only on the very node their read named**: the profile's environment
    /// has no debugging endpoint; the script, in Folio's isolated world, reads the page's text (a
    /// five-megabyte page cut to its bound and said so) and its outline (an outline past the
    /// answer's budget cut and said so, under the ceiling), naming its elements; types into a field,
    /// clicks a button — the page's own redefinition of `click` in its world never reached — and
    /// selects an option; a picture in JPEG and one in PNG; a proposal's element kept, located
    /// again where it was and clicked by its own token. **Refused, nothing done**: an act on a read
    /// of another document; on a read of the same address loaded again; on a row's *Delete* whose
    /// row was removed — the identical *Delete* below it, now at its number, is not clicked; and on
    /// a read whose page moved to another address in the same document. The downloads of BMI §10's
    /// ticket-25 row that raise one (an attachment, an `<a download>`), with no client attached,
    /// are cancelled, the foreground unmoved, and once the profile's browser has exited nothing
    /// new is in the account's Downloads folder — an intermediate the engine wrote at the cancel
    /// included (the row's third, a blob, see the downloads' note below). The social-site refusal
    /// is the application's, made before the engine is asked (`agent_page_tools`' headless tests).
    ///
    /// It needs a WebView2 runtime, a window and a message pump, which session 0 (the build box
    /// over ssh) does not have: it skips there with a named reason, and runs in a desktop session
    /// (the clean Windows 11 guest).
    #[test]
    #[ignore = "needs a WebView2 runtime, a window and a message pump: run it with --ignored"]
    fn folios_own_browser_tools_drive_a_named_profile_with_no_endpoint() {
        use crate::admission::{Role, enter_window_thread, loop_running, role};
        use crate::{ElementRef, PageToolAnswer, PageToolRequest, PictureFormat};
        let Some(engine) = EngineThread::enter() else {
            return;
        };
        if role() != Role::Window {
            assert!(enter_window_thread());
            assert!(loop_running());
        }
        let root = Scratch::make("page-tools");
        let pages = ToolPages::start();
        let downloads = account_downloads_folder();
        let downloaded_before = names_in(&downloads);
        let foreground_before = foreground();
        let named =
            crate::EnvironmentRequest::named("p7".to_owned(), root.0.join("Named").join("p7"));
        let mut page = open_a_page_on(&named);
        assert!(
            page.host.debugging_endpoint().is_none(),
            "a named profile has no endpoint"
        );
        eprintln!("probe: the named profile's page is open, with no endpoint");

        page.load(&pages.url("form"));
        let form = pages.url("form");
        assert_eq!(page.host.current_address().as_deref(), Some(form.as_str()));
        let read = page.tool(1, &PageToolRequest::Read { outline: false });
        let PageToolAnswer::Read {
            text, truncated, ..
        } = &read
        else {
            panic!("a read: {read:?}");
        };
        assert!(
            text.as_deref().is_some_and(|text| text.contains("Probe")),
            "{read:?}"
        );
        assert!(!truncated);
        let field = element_of(&read, "textbox", "Message");
        let button = element_of(&read, "button", "Send");
        let select = element_of(&read, "combobox", "");
        let outline = page.tool(2, &PageToolRequest::Read { outline: true });
        let PageToolAnswer::Read { outline: lines, .. } = &outline else {
            panic!("an outline: {outline:?}");
        };
        assert!(
            lines
                .iter()
                .any(|line| line.starts_with("heading 1 \"Probe\"")),
            "{lines:?}"
        );
        assert!(
            lines
                .iter()
                .any(|line| line.contains(&format!("button \"Send\" [{}]", button.element))),
            "{lines:?}"
        );
        eprintln!("probe: the page's text and outline read, its elements named");

        let typed = page.tool(
            3,
            &PageToolRequest::Act {
                at: at(&read, &field),
                action: "type",
                text: Some("hello".to_owned()),
                submit: false,
            },
        );
        assert!(matches!(typed, PageToolAnswer::Acted { .. }), "{typed:?}");
        let clicked = page.tool(4, &click(at(&read, &button)));
        assert!(
            matches!(clicked, PageToolAnswer::Acted { .. }),
            "{clicked:?}"
        );
        assert_eq!(
            page.title_becomes("clicked:hello"),
            "clicked:hello",
            "typed and clicked in Folio's world, the page's own `click` never reached"
        );
        let chosen = page.tool(
            5,
            &PageToolRequest::Act {
                at: at(&read, &select),
                action: "select",
                text: Some("Two".to_owned()),
                submit: false,
            },
        );
        assert!(matches!(chosen, PageToolAnswer::Acted { .. }), "{chosen:?}");
        assert_eq!(page.title_becomes("chose:two"), "chose:two");
        eprintln!("probe: typed, clicked and selected");

        page.on_the_glass();
        let jpeg = page.picture(6, PictureFormat::Jpeg);
        assert!(jpeg.starts_with(b"\xff\xd8\xff"), "a JPEG");
        let located = page.tool(
            7,
            &PageToolRequest::Locate {
                at: at(&read, &button),
                scroll: true,
                submit: false,
            },
        );
        let PageToolAnswer::Located {
            pin,
            rect,
            viewport,
            role,
            name,
            ..
        } = &located
        else {
            panic!("located: {located:?}");
        };
        assert_eq!((role.as_str(), name.as_str()), ("button", "Send"));
        assert!(rect[2] > 0.0 && rect[3] > 0.0 && rect[0] < viewport[0] && rect[1] < viewport[1]);
        let png = page.picture(8, PictureFormat::Png);
        assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"), "a PNG");
        let again = page.tool(
            9,
            &PageToolRequest::Locate {
                at: ElementRef::Pin(pin.clone()),
                scroll: false,
                submit: false,
            },
        );
        assert!(
            matches!(&again, PageToolAnswer::Located { pin: kept, rect: now, viewport: seen, .. }
                if kept == pin && now == rect && seen == viewport),
            "the kept element is where the picture shows it: {again:?}"
        );
        let performed = page.tool(10, &click(ElementRef::Pin(pin.clone())));
        assert!(
            matches!(performed, PageToolAnswer::Acted { .. }),
            "{performed:?}"
        );
        eprintln!(
            "probe: pictures in JPEG and PNG; a proposal's element kept, found where it was, and clicked by its token"
        );

        // Another document: the read was of the one before it.
        page.load(&pages.url("next"));
        let refused = PageToolAnswer::Refused {
            why: "page_changed".to_owned(),
        };
        assert_eq!(page.tool(11, &click(at(&read, &button))), refused);
        // The same address loaded again: another document, whose world kept nothing.
        page.load(&form);
        assert_eq!(page.tool(12, &click(at(&read, &button))), refused);
        assert_eq!(
            page.tool(13, &click(ElementRef::Pin(pin.clone()))),
            refused,
            "a proposal's element is its document's"
        );
        eprintln!(
            "probe: an act on another document, or on the same address loaded again, refuses"
        );

        // **The very node**: two rows each with a *Delete*; the first row removed; its *Delete*,
        // by the read's name for it, is refused — not the identical *Delete* that now stands at
        // its number — and the second's is clicked.
        page.load(&pages.url("rows"));
        let rows = page.tool(14, &PageToolRequest::Read { outline: false });
        let deletes = elements_named(&rows, "button", "Delete");
        assert_eq!(deletes.len(), 2, "{rows:?}");
        assert_eq!(
            deletes[0].fingerprint, deletes[1].fingerprint,
            "the two look the same"
        );
        let remove = element_of(&rows, "button", "Remove first");
        assert!(matches!(
            page.tool(15, &click(at(&rows, &remove))),
            PageToolAnswer::Acted { .. }
        ));
        assert_eq!(page.title_becomes("removed"), "removed");
        assert_eq!(page.tool(16, &click(at(&rows, &deletes[0]))), refused);
        assert!(matches!(
            page.tool(17, &click(at(&rows, &deletes[1]))),
            PageToolAnswer::Acted { .. }
        ));
        assert_eq!(
            page.title_becomes("deleted:2"),
            "deleted:2",
            "the second row's own Delete, and the first's never stood in for it"
        );
        // **The read's address**: the page moves to another address in the same document, and an
        // act on its read is refused.
        let fresh = page.tool(18, &PageToolRequest::Read { outline: false });
        let moving = element_of(&fresh, "button", "Move");
        let delete = element_of(&fresh, "button", "Delete");
        assert!(matches!(
            page.tool(19, &click(at(&fresh, &moving))),
            PageToolAnswer::Acted { .. }
        ));
        assert_eq!(page.title_becomes("moved"), "moved");
        assert_eq!(page.tool(20, &click(at(&fresh, &delete))), refused);
        eprintln!(
            "probe: a removed row's Delete refuses and its twin is not clicked; a page moved within its document refuses"
        );

        // **Forms** (the narrowed contract): a field whose own change handler sends its form
        // elsewhere refuses Folio's submit — the form's own four settings checked again in the
        // task, after the page's handlers ran. (What a submit control's click sends is the page's:
        // its click is the one road, BMI §6.)
        page.load(&pages.url("forms"));
        let forms = page.tool(33, &PageToolRequest::Read { outline: false });
        let note = element_of(&forms, "textbox", "Note");
        assert_eq!(
            page.tool(
                34,
                &PageToolRequest::Act {
                    at: at(&forms, &note),
                    action: "type",
                    text: Some("hello".to_owned()),
                    submit: true,
                },
            ),
            refused
        );
        let still = page.tool(35, &PageToolRequest::Read { outline: false });
        assert!(
            matches!(&still, PageToolAnswer::Read { url, .. } if url.ends_with("/forms")),
            "nothing was sent: {still:?}"
        );
        // The form sent elsewhere after the read: a field's submit — by no submitter, the form's
        // own destination — refuses (Codex's third review, P1-1).
        page.load(&pages.url("forms"));
        let forms = page.tool(40, &PageToolRequest::Read { outline: false });
        let retarget = element_of(&forms, "button", "Retarget");
        assert!(matches!(
            page.tool(41, &click(at(&forms, &retarget))),
            PageToolAnswer::Acted { .. }
        ));
        assert_eq!(page.title_becomes("retargeted"), "retargeted");
        let note = element_of(&forms, "textbox", "Note");
        assert_eq!(
            page.tool(
                42,
                &PageToolRequest::Act {
                    at: at(&forms, &note),
                    action: "type",
                    text: Some("x".to_owned()),
                    submit: true,
                },
            ),
            refused
        );
        // A submit control is acted on by its own click alone: Folio's submit of it is refused,
        // before anything is done (the narrowed contract).
        let send = element_of(&forms, "button", "Send");
        assert_eq!(
            page.tool(
                46,
                &PageToolRequest::Act {
                    at: at(&forms, &send),
                    action: "click",
                    text: None,
                    submit: true,
                },
            ),
            PageToolAnswer::Refused {
                why: "not_supported".to_owned()
            }
        );
        assert_eq!(
            page.tool(
                47,
                &PageToolRequest::Locate {
                    at: at(&forms, &send),
                    scroll: false,
                    submit: true,
                },
            ),
            PageToolAnswer::Refused {
                why: "not_supported".to_owned()
            },
            "nor proposed"
        );
        // Codex's fifth review, P1-b: Folio's submit follows a field a form owns, and nothing
        // else — a form's plain button is neither proposed nor clicked.
        let plain = element_of(&forms, "button", "Plain");
        for (ask, request) in [
            (
                57,
                PageToolRequest::Act {
                    at: at(&forms, &plain),
                    action: "click",
                    text: None,
                    submit: true,
                },
            ),
            (
                58,
                PageToolRequest::Locate {
                    at: at(&forms, &plain),
                    scroll: false,
                    submit: true,
                },
            ),
        ] {
            assert_eq!(
                page.tool(ask, &request),
                PageToolAnswer::Refused {
                    why: "not_supported".to_owned()
                },
                "{request:?}"
            );
        }
        let unclicked = page.tool(59, &PageToolRequest::Read { outline: false });
        assert!(
            matches!(&unclicked, PageToolAnswer::Read { title, .. } if title != "plain"),
            "zero clicks: {unclicked:?}"
        );
        eprintln!(
            "probe: a form sent elsewhere — by its own handler or before the act — refuses the submit; a submit control's submit, and a plain button's, is not supported and nothing is clicked"
        );

        // **One submission per act** (the narrowed contract): the click of a submit control sends
        // its form once; a field's submit sends it once.
        page.load(&pages.url("counted"));
        let counted = page.tool(48, &PageToolRequest::Read { outline: false });
        let go = element_of(&counted, "button", "Go");
        assert!(matches!(
            page.tool(49, &click(at(&counted, &go))),
            PageToolAnswer::Acted { .. }
        ));
        assert_eq!(page.title_becomes("submits:1"), "submits:1");
        let query = element_of(&counted, "textbox", "Query");
        assert!(matches!(
            page.tool(
                50,
                &PageToolRequest::Act {
                    at: at(&counted, &query),
                    action: "type",
                    text: Some("q".to_owned()),
                    submit: true,
                },
            ),
            PageToolAnswer::Acted { .. }
        ));
        assert_eq!(page.title_becomes("submits:2"), "submits:2");
        let after = page.tool(51, &PageToolRequest::Read { outline: false });
        assert!(
            matches!(&after, PageToolAnswer::Read { title, .. } if title == "submits:2"),
            "one submit event per act: {after:?}"
        );
        eprintln!("probe: a submit control's click and a field's submit each send the form once");

        // **Geometry** (Codex's second review, P1-4): an element in a bordered, scaled frame is
        // located where the top viewport shows it; one clipped away is not in view.
        page.load(&pages.url("framed"));
        let framed = page.tool(36, &PageToolRequest::Read { outline: false });
        let inner = element_of(&framed, "button", "Inner");
        let hidden = element_of(&framed, "button", "Hidden");
        let located = page.tool(
            37,
            &PageToolRequest::Locate {
                at: at(&framed, &inner),
                scroll: false,
                submit: false,
            },
        );
        let PageToolAnswer::Located { rect, .. } = &located else {
            panic!("located: {located:?}");
        };
        let expected = [115.0, 70.0, 50.0, 20.0];
        assert!(
            rect.iter()
                .zip(expected)
                .all(|(got, want)| (got - want).abs() <= 1.0),
            "the frame's border and scale are carried: {rect:?}"
        );
        assert_eq!(
            page.tool(
                38,
                &PageToolRequest::Locate {
                    at: at(&framed, &hidden),
                    scroll: false,
                    submit: false,
                },
            ),
            PageToolAnswer::Refused {
                why: "obscured".to_owned()
            },
            "clipped away: its centre shows something else"
        );
        let in_shadow = element_of(&framed, "button", "InShadow");
        assert_eq!(
            page.tool(
                43,
                &PageToolRequest::Locate {
                    at: at(&framed, &in_shadow),
                    scroll: false,
                    submit: false,
                },
            ),
            PageToolAnswer::Refused {
                why: "obscured".to_owned()
            },
            "a shadow host's clip hides it"
        );
        page.load(&pages.url("full"));
        let full = page.tool(44, &PageToolRequest::Read { outline: false });
        let filling = element_of(&full, "button", "Full");
        let whole = page.tool(
            45,
            &PageToolRequest::Locate {
                at: at(&full, &filling),
                scroll: false,
                submit: false,
            },
        );
        assert!(
            matches!(&whole, PageToolAnswer::Located { rect, viewport, .. }
                if rect[0] == 0.0 && rect[1] == 0.0 && rect[2] == viewport[0] && rect[3] == viewport[1]),
            "{whole:?}"
        );
        eprintln!(
            "probe: an element in a scaled, bordered frame located at {rect:?}; a clipped one, and one clipped by a shadow host, obscured; a viewport-filling one located whole"
        );

        // **The shapes 0.5.0 does not establish** (the narrowed contract): something drawn over
        // the centre is `obscured`; a slot, a rotated frame `not_supported`; a frame with no
        // opacity `not_visible`.
        page.load(&pages.url("shapes"));
        let shapes = page.tool(52, &PageToolRequest::Read { outline: false });
        for (ask, name, why) in [
            (53, "Under", "obscured"),
            (54, "Slotted", "not_supported"),
            (55, "Tilted", "not_supported"),
            (56, "Ghost", "not_visible"),
            (60, "Deep", "not_supported"),
            (65, "Lifted", "not_supported"),
        ] {
            let element = element_of(&shapes, "button", name);
            assert_eq!(
                page.tool(
                    ask,
                    &PageToolRequest::Locate {
                        at: at(&shapes, &element),
                        scroll: false,
                        submit: false,
                    },
                ),
                PageToolAnswer::Refused {
                    why: why.to_owned()
                },
                "{name}"
            );
        }
        // Codex's sixth review: a `calc()` translation is one component, a flat move.
        let slid = element_of(&shapes, "button", "Slid");
        let located = page.tool(
            64,
            &PageToolRequest::Locate {
                at: at(&shapes, &slid),
                scroll: false,
                submit: false,
            },
        );
        assert!(
            matches!(&located, PageToolAnswer::Located { .. }),
            "{located:?}"
        );
        // Codex's fifth review, P1-a: the act checks its centre in the task that acts — the
        // overlaid button is refused there too, and not clicked.
        let under = element_of(&shapes, "button", "Under");
        assert_eq!(
            page.tool(61, &click(at(&shapes, &under))),
            PageToolAnswer::Refused {
                why: "obscured".to_owned()
            }
        );
        let unclicked = page.tool(62, &PageToolRequest::Read { outline: false });
        assert!(
            matches!(&unclicked, PageToolAnswer::Read { title, .. } if title == "shapes"),
            "zero clicks: {unclicked:?}"
        );
        eprintln!(
            "probe: an overlaid centre is obscured, at the read and at the act (nothing clicked); a slot, a rotated frame and a frame scaled or moved in depth are not supported; a frame moved by calc() is located; a transparent frame is not visible"
        );

        // **Text** (Codex's second review, P2-e): a title cut at a scalar boundary still reads, and
        // two inline runs keep the space between them.
        page.load(&pages.url("text"));
        let text = page.tool(39, &PageToolRequest::Read { outline: false });
        let PageToolAnswer::Read {
            title,
            text,
            truncated,
            elements,
            ..
        } = &text
        else {
            panic!("a read: {text:?}");
        };
        assert_eq!(title.chars().count(), 199, "{title:?}");
        assert!(*truncated, "the spaced label's cut is said");
        assert!(
            elements.iter().any(|element| element.name == "Spaced"),
            "{elements:?}"
        );
        assert!(
            text.as_deref()
                .is_some_and(|text| text.contains("Hello world")),
            "{text:?}"
        );
        eprintln!(
            "probe: a 199-letter title and an emoji read whole to the scalar, and 'Hello world' kept its space"
        );
        // Codex's fifth review, P2-e: a text node cut before its whitespace is collapsed says so.
        page.load(&pages.url("spaces"));
        let spaces = page.tool(63, &PageToolRequest::Read { outline: false });
        assert!(
            matches!(&spaces, PageToolAnswer::Read { truncated: true, text, .. }
                if !text.as_deref().unwrap_or_default().contains("lost")),
            "{spaces:?}"
        );
        eprintln!("probe: a run of spaces past four times the bound is cut, and said cut");
        // Codex's sixth review: labels found within a bound — sixteen read whole, a seventeenth
        // said cut, the label around a field found — and a sparse page of thousands of fields
        // read without the browser's live label lists.
        for (ask, page_name, cut) in [(66, "labels16", false), (67, "labels17", true)] {
            page.load(&pages.url(page_name));
            let labelled = page.tool(ask, &PageToolRequest::Read { outline: false });
            let PageToolAnswer::Read { truncated, .. } = &labelled else {
                panic!("a read: {labelled:?}");
            };
            assert_eq!(*truncated, cut, "{page_name}: {labelled:?}");
            let _ = element_of(&labelled, "textbox", "Wrapped");
            let many = elements_named(&labelled, "textbox", &vec!["L"; 16].join(" "));
            assert_eq!(many.len(), 1, "{page_name}: {labelled:?}");
        }
        page.load(&pages.url("sparse"));
        let started = std::time::Instant::now();
        let sparse = page.tool(68, &PageToolRequest::Read { outline: false });
        let took = started.elapsed();
        let _ = element_of(&sparse, "textbox", "Found");
        eprintln!(
            "probe: sixteen labels read whole and a seventeenth said cut; a page of 4,000 fields and one label read in {took:?}"
        );

        page.load(&pages.url("big"));
        let big = page.tool(21, &PageToolRequest::Read { outline: false });
        let PageToolAnswer::Read {
            text, truncated, ..
        } = &big
        else {
            panic!("a read: {big:?}");
        };
        assert!(*truncated, "the huge page says it was cut");
        assert!(
            text.as_deref()
                .is_some_and(|text| text.chars().count() <= crate::PAGE_TOOL_LIMITS.text)
        );
        page.load(&pages.url("wide"));
        let wide = page.tool(22, &PageToolRequest::Read { outline: true });
        let PageToolAnswer::Read {
            outline: lines,
            elements,
            truncated,
            ..
        } = &wide
        else {
            panic!("an outline: {wide:?}");
        };
        assert!(
            *truncated && !lines.is_empty() && !elements.is_empty(),
            "an outline past the budget is a marked prefix, not a failure"
        );
        eprintln!(
            "probe: a five-megabyte page read cut to its bound, and an outline past the answer's budget cut to it ({} lines, {} elements), each said so",
            lines.len(),
            elements.len()
        );

        // Two downloads, each on a page of its own on the same profile and each waited for by its
        // own `DownloadStarting` (cancelled in the handler). A page of its own each: a page's later
        // downloads without a person's gesture meet Chromium's multiple-downloads permission, which
        // the pane's permission handler denies — nothing kept, but no `DownloadStarting` to count.
        // The third trigger of BMI §10's row, a blob saved through an `<a download>` made by the
        // page's own click handler, is an observation and not this pass: clicked by the tools'
        // script event on the guest (2026-12-06; the report's §5) it raised no `DownloadStarting`
        // — the handler's click carries no person's activation — and wrote no file. An event that
        // never comes cannot end a wait, so it is not asked for here.
        close_the_probe_page(page);
        let mut cancelled = 0;
        for (ask, trigger) in [(23, "file"), (24, "save")] {
            let mut fresh = open_a_page_on(&named);
            fresh.on_the_glass();
            fresh.load(&pages.url("links"));
            if trigger == "file" {
                fresh
                    .host
                    .navigate(&pages.url("file"))
                    .expect("a navigation");
            } else {
                let links = fresh.tool(ask, &PageToolRequest::Read { outline: false });
                let element = element_of(&links, "link", trigger);
                let acted = fresh.tool(ask + 10, &click(at(&links, &element)));
                assert!(
                    matches!(acted, PageToolAnswer::Acted { .. }),
                    "{trigger}: {acted:?}"
                );
            }
            let host = &fresh.host;
            let seen = &mut fresh.seen;
            wait_on_messages(|| {
                seen.extend(host.drain().into_iter().map(|heard| heard.event));
                seen.iter()
                    .any(|event| matches!(event, WebEvent::DownloadStarting { .. }))
            });
            cancelled += 1;
            eprintln!("probe: the {trigger} download was met and cancelled");
            close_the_probe_page(fresh);
        }
        assert_eq!(cancelled, 2, "each download was met and cancelled");
        assert_eq!(
            foreground(),
            foreground_before,
            "the foreground never moved"
        );
        // A cancelled download can leave, for a moment, the `<guid>.tmp` Chromium writes into the
        // account's Downloads folder before the cancel reaches it (seen on the guest, 2026-12-06):
        // said as it stands now, and then asserted gone once the profile's browser has exited —
        // the one event after which nothing of its downloads can still be in flight.
        let new_entries = |names: Vec<std::ffi::OsString>| -> Vec<std::ffi::OsString> {
            names
                .into_iter()
                .filter(|name| !downloaded_before.contains(name))
                .collect()
        };
        let in_flight = new_entries(names_in(&downloads));
        assert!(
            in_flight.iter().all(|name| {
                let name = name.to_string_lossy();
                name.ends_with(".tmp") && !name.contains("folio-tools-probe")
            }),
            "no download landed under its own name: {in_flight:?}"
        );
        eprintln!(
            "probe: with the pages closed, {} intermediate file(s) of the engine's in the account's Downloads: {in_flight:?}",
            in_flight.len()
        );
        let profile = crate::BrowserProfile::Named("p7".to_owned());
        wait_on_messages(|| crate::may_remove_browser_profile(&profile).is_ok());
        crate::retire_browser_profile(&profile).expect("the environment is retired");
        let left = new_entries(names_in(&downloads));
        assert!(
            left.is_empty(),
            "nothing new is in the account's Downloads once the browser has exited: {left:?}"
        );
        eprintln!(
            "probe: two downloads cancelled, the foreground unmoved, and once the profile's browser exited nothing new in the account's Downloads"
        );

        drop(pages);
        drop(engine);
        turn_the_pump();
    }
}

/// **What install creates and what closing lets go of, held without a browser.**
///
/// Both are sets rather than runs of statements, and a set is exactly the thing
/// a run of statements cannot be asked about afterwards: the four defects this
/// module's tests were written for are each one row that was not there.
#[cfg(all(test, windows))]
mod install_and_close_contract_tests {
    use super::*;

    /// A host with no engine behind it. `WebHost::new` touches no COM at all —
    /// it builds a queue, three closures and a wake — so the whole of this
    /// module's state can be shot at on a machine with no runtime, which is the
    /// same argument `bt_app::webhost::WebMachine` is a separate object for.
    fn a_host() -> WebHost {
        WebHost::new(
            Box::new(|_| WebNavigationVerdict::Proceed),
            Box::new(|_| WebRequestVerdict::Allow),
            Box::new(|| {}),
        )
    }

    /// The events queued since the last look, without their stamps.
    fn heard(host: &WebHost) -> Vec<WebEvent> {
        host.drain().into_iter().map(|heard| heard.event).collect()
    }

    /// RED — **a change of address answers a waiting number only on positive evidence, and only
    /// a fragment's ask** (Codex's sixth review, P1), through the callback's own body: a new
    /// document's ask waiting for its start is not answered by the old page moving its fragment —
    /// its start comes and takes it; a fragment's ask is answered only when the engine said, in so
    /// many words, that no new document came (no arguments, or a getter that failed, is no word).
    ///
    /// MUTATION: settle on `new_document != Some(true)` in `address_changed_to`, or drop the
    /// `fragment_only` test from `within_document`.
    #[test]
    fn only_a_fragments_ask_is_answered_by_a_move_within_the_document() {
        let host = a_host();
        let events = host.page_events();
        let (elsewhere, _) = host.shared.numbers.ask(only_the_fragment_differs(
            "https://example.org/a#top",
            "https://example.org/b",
        ));
        host.shared.numbers.returned();
        events.address_changed_to("https://example.org/a#later".to_owned(), Some(false));
        assert!(
            !heard(&host)
                .iter()
                .any(|event| matches!(event, WebEvent::NavigationWithinDocument { .. })),
            "the old page's own fragment answers no new document's ask"
        );
        assert_eq!(
            events.navigation_started(9, Start::MainFrame),
            Some(elsewhere),
            "its own start takes it"
        );
        let (fragment, _) = host.shared.numbers.ask(only_the_fragment_differs(
            "https://example.org/b",
            "https://example.org/b#part",
        ));
        host.shared.numbers.returned();
        events.address_changed_to("https://example.org/b#part".to_owned(), None);
        events.address_changed_to("https://example.org/b#part".to_owned(), Some(true));
        assert!(
            !heard(&host)
                .iter()
                .any(|event| matches!(event, WebEvent::NavigationWithinDocument { .. })),
            "no word, or a new document, settles nothing"
        );
        events.address_changed_to("https://example.org/b#part".to_owned(), Some(false));
        assert!(heard(&host).contains(&WebEvent::NavigationWithinDocument {
            uri: "https://example.org/b#part".to_owned(),
            issued: fragment,
        }));
    }

    /// RED — **an old controller's late callback touches nothing of the host's numbers** (Codex's
    /// sixth review, P1): after the close the new controller's engine reuses an id; the old
    /// controller's completion for it leaves the new mapping alone, and the new completion
    /// answers its own number.
    ///
    /// MUTATION: read `host_shared.numbers` in `navigation_completed` without asking `numbers()`.
    #[test]
    fn an_old_controllers_late_completion_leaves_the_new_ones_number() {
        let mut host = a_host();
        let old = host.page_events();
        let (first, _) = host.shared.numbers.ask(false);
        host.shared.numbers.returned();
        assert_eq!(old.navigation_started(5, Start::MainFrame), Some(first));
        host.close();
        let new = host.page_events();
        let (second, _) = host.shared.numbers.ask(false);
        host.shared.numbers.returned();
        assert_eq!(new.navigation_started(5, Start::MainFrame), Some(second));
        assert_eq!(old.navigation_completed(5), None, "the old controller's");
        assert_eq!(old.navigation_started(6, Start::MainFrame), None);
        assert_eq!(new.navigation_completed(5), Some(second), "the new one's");
    }

    /// RED — **a rewrite whose substitute could not be asked says its number failed** (Codex's
    /// sixth review, P2): no view to make the call on is a failure like the call's own; the
    /// rewrite marker is cleared and nothing is left waiting for a later start.
    ///
    /// The callback's own `None` view becomes this `Err` inside the COM closure, which no test
    /// reaches; what is pinned is what the number does with it.
    ///
    /// MUTATION: call `returned()` on an `Err` in `rewrite_issued`.
    #[test]
    fn a_rewrite_with_no_view_says_its_number_failed() {
        let host = a_host();
        let events = host.page_events();
        let (asked, _) = host.shared.numbers.ask(false);
        host.shared.numbers.returned();
        assert_eq!(events.navigation_started(4, Start::MainFrame), Some(asked));
        *host.shared.rewriting_to.borrow_mut() = Some("https://example.org/b".to_owned());
        events.rewrite_issued(4, Err("the view went".to_owned()));
        assert_eq!(
            heard(&host),
            [WebEvent::NavigationFailed {
                issued: asked,
                error: "the view went".to_owned(),
            }]
        );
        assert!(host.shared.rewriting_to.borrow().is_none());
        assert_eq!(
            events.navigation_started(7, Start::MainFrame),
            None,
            "nothing waits"
        );
    }

    /// RED — **closing lets go of everything install created** (R2-10, R2-12,
    /// R2-13, R2-24).
    ///
    /// Four of these seven were missing, and not one of the four is visible in
    /// a run of statements — each is a line somebody did not write. As rows
    /// they are readable, and each names what its absence cost.
    ///
    /// RED GATE: drop any row from [`WEB_CLOSE_STEPS`] and this fails; drop the
    /// arm that performs it from [`WebHost::close`] and the file will not
    /// compile, because the walk is a match over this table and not a run of
    /// statements beside it.
    #[test]
    fn closing_lets_go_of_every_one_of_these() {
        // Compared as slices so that a row taken out of the table is a failing
        // assertion naming the row, and not a type error naming an array
        // length: the point of the test is which step is missing.
        assert_eq!(
            WEB_CLOSE_STEPS.as_slice(),
            [
                CloseStep::Controller,
                CloseStep::Composition,
                CloseStep::Webview,
                // R2-10: the host's listening to the environment's two events,
                // joined by every install and left by nothing (ticket 6b: through
                // the owner's watch, not handlers of its own).
                CloseStep::EnvironmentEvents,
                // R2-12: the cached environment, which a rebuild adopted — the
                // very environment the rebuild exists to abandon.
                CloseStep::CachedEnvironment,
                // R2-13: the slot the controller callback writes into.
                CloseStep::PendingController,
                // R2-24: the latch that says the find counters are subscribed.
                CloseStep::FindLatch,
            ]
            .as_slice()
        );
    }

    /// RED — **a rebuilt page counts its own search matches again** (R2-24).
    ///
    /// `ICoreWebView2::Find` hands back one session per controller, so the latch
    /// that keeps the counters from being subscribed twice is a statement about
    /// *this* controller. Left standing across a close it was a statement about
    /// a page that is gone, and the seat that came back after a crash or a
    /// runtime update never subscribed at all: the capsule went on showing
    /// whatever number it last heard.
    ///
    /// RED GATE: take [`CloseStep::FindLatch`] out of the walk and this fails.
    #[test]
    fn closing_takes_the_find_latch_off() {
        let mut host = a_host();
        host.find_attached.set(true);
        host.close();
        assert!(
            !host.find_attached.get(),
            "the next controller has a find session of its own and nothing subscribed to it"
        );
    }

    /// RED (Codex review of T-05-BROWSER-PROFILES, P2) — **a closed controller's page events
    /// are never read as the next one's**: what it queued and nobody read is let go of at the
    /// close, and what it says after the close is dropped where it arrives; the next
    /// controller's are read, and the answers to the host's asks for an environment and a
    /// controller stay whatever epoch it is — the caller's machine answers those by their
    /// generation.
    ///
    /// MUTATION: leave `close` without raising the epoch — the old controller's history and
    /// title are read after the page moved to another profile.
    #[test]
    fn a_closed_controllers_page_events_are_never_read_as_the_next_ones() {
        let mut host = a_host();
        let before = host.page_events();
        before.queue_page_event(WebEvent::HistoryChanged {
            can_go_back: true,
            can_go_forward: false,
        });
        host.shared.push(WebEvent::Environment {
            generation: 3,
            error: None,
        });
        before.queue_page_event(WebEvent::DocumentTitleChanged {
            title: "the page before".to_owned(),
        });
        assert!(host.has_events());
        host.close();
        before.queue_page_event(WebEvent::SourceChanged {
            uri: "https://before.example/".to_owned(),
        });
        let after = host.page_events();
        after.queue_page_event(WebEvent::DocumentTitleChanged {
            title: "the page now".to_owned(),
        });
        let heard = host.drain();
        let now = host.page_epoch();
        assert!(
            matches!(
                heard.as_slice(),
                [
                    HeardWebEvent {
                        epoch: None,
                        event: WebEvent::Environment { generation: 3, .. },
                    },
                    HeardWebEvent {
                        epoch: Some(epoch),
                        event: WebEvent::DocumentTitleChanged { title },
                    },
                ] if title == "the page now" && *epoch == now
            ),
            "only the ask's answer and the next controller's word, stamped: {heard:?}"
        );
        // **A batch already drained is judged when it is read** (second pass, item 2): the host
        // closes between the drain and the read — a rebuild an earlier event in the batch
        // asked for — and the page's word in it is no longer the page's that is up; the answer
        // still is, for its generation to judge.
        host.close();
        assert!(heard[0].said_under(host.page_epoch()), "the answer stays");
        assert!(
            !heard[1].said_under(host.page_epoch()),
            "the closed controller's word, drained before the close, is not the next one's"
        );
        after.queue_page_event(WebEvent::GotFocus);
        assert!(host.drain().is_empty(), "every closed controller alike");
    }

    /// RED — **a closed seat leaves no slot for a controller to arrive into**
    /// (R2-13).
    ///
    /// The creation callback cannot be cancelled. A seat closed while one was in
    /// flight kept the slot, so the controller arrived, sat in it, and the next
    /// `install` — a different generation, a different attempt — took it: a live
    /// browser pointed at a window that had already let go of it.
    ///
    /// RED GATE: take [`CloseStep::PendingController`] out of the walk and this
    /// fails.
    #[test]
    fn closing_empties_the_slot_a_controller_would_arrive_into() {
        let mut host = a_host();
        let _sink = host.controllers.open(7, close_orphan);
        host.close();
        assert!(
            host.controllers.pending_generation().is_none(),
            "a controller that answers now has nowhere to be adopted from"
        );
        assert!(
            host.has_orphans(),
            "and it is kept until it answers, so what it delivers is closed"
        );
    }

    /// RED — **and a slot belongs to the generation it was opened for**
    /// (R2-13).
    ///
    /// The other half of the same defect: one slot with no name on it answered
    /// whoever asked. Two attempts can be in flight at once, because the
    /// callback cannot be cancelled — so `install` names the generation it is
    /// installing for, and a slot opened for another one is closed rather than
    /// adopted.
    #[test]
    fn a_controller_asked_for_by_one_generation_is_not_adopted_by_another() {
        let mut host = a_host();
        let _sink = host.controllers.open(3, close_orphan);
        let refused = host
            .take_the_controller(4)
            .expect_err("the slot was opened for generation 3");
        assert!(refused.contains('3') && refused.contains('4'), "{refused}");
        assert!(
            host.controllers.pending_generation().is_none(),
            "and the slot is emptied rather than left for a third attempt"
        );
        // The generation it *was* opened for still finds it, and fails on the
        // controller having never been delivered rather than on the generation.
        let mut host = a_host();
        let _sink = host.controllers.open(3, close_orphan);
        let refused = host
            .take_the_controller(3)
            .expect_err("the callback delivered nothing");
        assert!(refused.contains("delivered no controller"), "{refused}");
    }

    /// RED — **a failed install keeps nothing** (R2-16).
    ///
    /// Every step after the controller is taken can fail, and each of them left
    /// the controller and the page standing on this host: a browser process
    /// with no gates on it, kept by the object that had just failed to put
    /// gates on it, while the caller's state machine sat in `ControllerPending`
    /// beside it.
    ///
    /// RED GATE: answer `InstallRollback::default()` for every step — which is
    /// what keeping everything amounts to — and the four middle assertions
    /// fail.
    #[test]
    fn an_install_that_fails_closes_what_it_had_already_made() {
        // Nothing has been taken yet, so nothing is owed.
        assert_eq!(
            install_rollback(InstallStep::TakeController),
            InstallRollback::default()
        );
        // From the moment the controller is in hand, every later failure closes
        // it.
        for step in [
            InstallStep::Configure,
            InstallStep::AttachEvents,
            InstallStep::AttachEnvironmentEvents,
            InstallStep::PointAtVisual,
        ] {
            assert!(
                install_rollback(step).controller,
                "{step:?} left a live browser nobody points at"
            );
        }
        // And the environment's own handlers come off only once they are on:
        // putting back what was never taken is the other half of a compensation
        // being right.
        assert!(
            !install_rollback(InstallStep::AttachEnvironmentEvents).environment_events,
            "they had not been added yet"
        );
        assert!(
            install_rollback(InstallStep::PointAtVisual).environment_events,
            "a failure after it leaves one more listener on the environment's watch (R2-10)"
        );
    }

    /// RED — **rollback only grows.** A step that created something can never be
    /// dropped from a later step's undo, which is the property that makes
    /// [`INSTALL_SEQUENCE`] safe to extend: a sixth step inherits everything the
    /// five before it made.
    #[test]
    fn every_later_install_failure_takes_back_at_least_what_an_earlier_one_does() {
        let mut previous = InstallRollback::default();
        for step in INSTALL_SEQUENCE {
            let owed = install_rollback(step);
            assert!(
                !previous.controller || owed.controller,
                "{step:?} drops a controller an earlier step owed"
            );
            assert!(
                !previous.environment_events || owed.environment_events,
                "{step:?} drops the environment handlers an earlier step owed"
            );
            previous = owed;
        }
    }

    /// The gates a controller carries are counted rather than assumed, and one
    /// that has none says which — the line of fact under the card that refuses
    /// to open a local file (R2-16).
    #[test]
    fn a_controller_says_which_of_its_gates_it_does_not_have() {
        assert!(!WebGuards::none().all_stand());
        assert_eq!(
            WebGuards::none().missing(),
            [
                "ScriptDialogOpening",
                "FrameNavigationStarting",
                "WebResourceRequested"
            ]
        );
        let all = WebGuards {
            script_dialogs: true,
            frame_navigation: true,
            resource_requests: true,
        };
        assert!(all.all_stand());
        assert!(all.missing().is_empty());
    }
}

#[cfg(all(test, windows))]
mod rehost_contract_tests {
    use super::*;

    /// RED — the handoff order, and the one order that is safe.
    ///
    /// `plan.md` v3 增补 F1a: 隐藏 controller → `put_RootVisualTarget(nullptr)` →
    /// 源 device commit → `put_ParentWindow(new_hwnd)` → 设目标 target → 目标
    /// device commit → bounds/presence → `NotifyParentWindowPositionChanged`.
    ///
    /// MUTATIONS:
    /// ① move `CommitSource` after `ParentWindow` — the source device would
    ///    publish a tree whose content belongs to another window;
    /// ② move `ClearRootVisualTarget` after `ParentWindow` — the engine would be
    ///    asked to let go of a visual under a parent it no longer has.
    #[test]
    fn the_handoff_walks_the_one_order_the_contract_fixes() {
        assert_eq!(
            REHOST_SEQUENCE,
            [
                RehostStep::Hide,
                RehostStep::ClearRootVisualTarget,
                RehostStep::CommitSource,
                RehostStep::ParentWindow,
                RehostStep::SetRootVisualTarget,
                RehostStep::CommitTarget,
                RehostStep::Bounds,
                RehostStep::Presence,
                RehostStep::NotifyPosition,
            ]
        );
    }

    /// RED — a failure at the first step has nothing to put back.
    #[test]
    fn a_handoff_that_fails_before_it_changes_anything_compensates_nothing() {
        assert_eq!(
            rehost_compensation(RehostStep::Hide),
            RehostCompensation::default()
        );
        assert!(rehost_compensation(RehostStep::Hide).is_empty());
    }

    /// RED — once the old target is let go, the old target is what comes back.
    ///
    /// And **not** the parent window: `ParentWindow` has not run yet, so a
    /// compensation that set it would be putting back something never taken.
    #[test]
    fn a_handoff_that_fails_after_letting_go_of_the_old_target_puts_the_old_target_back() {
        for step in [RehostStep::CommitSource, RehostStep::ParentWindow] {
            let put_back = rehost_compensation(step);
            assert!(put_back.root_visual_target, "{step:?}");
            assert!(put_back.presence, "{step:?}");
            assert!(!put_back.parent_window, "{step:?}");
            assert!(!put_back.bounds, "{step:?}");
        }
    }

    /// RED — once the parent moved, the parent comes back too.
    #[test]
    fn a_handoff_that_fails_after_the_parent_moved_puts_the_parent_back() {
        for step in [
            RehostStep::SetRootVisualTarget,
            RehostStep::CommitTarget,
            RehostStep::Bounds,
        ] {
            let put_back = rehost_compensation(step);
            assert!(put_back.parent_window, "{step:?}");
            assert!(put_back.root_visual_target, "{step:?}");
            assert!(put_back.presence, "{step:?}");
            assert!(!put_back.bounds, "{step:?}");
        }
    }

    /// RED — and the last two steps put every one of the four back.
    #[test]
    fn a_handoff_that_fails_at_the_end_puts_all_four_back() {
        for step in [RehostStep::Presence, RehostStep::NotifyPosition] {
            assert_eq!(
                rehost_compensation(step),
                RehostCompensation {
                    parent_window: true,
                    root_visual_target: true,
                    bounds: true,
                    presence: true,
                },
                "{step:?}"
            );
        }
    }

    /// RED — **compensation only grows.** A step that changed something can
    /// never be dropped from a later step's undo list, which is the property
    /// that makes the table safe to extend: a tenth step added to
    /// [`REHOST_SEQUENCE`] inherits everything the nine before it changed.
    #[test]
    fn every_later_failure_puts_back_at_least_what_an_earlier_one_does() {
        let mut previous = RehostCompensation::default();
        for step in REHOST_SEQUENCE {
            let put_back = rehost_compensation(step);
            for (was, is) in [
                (previous.parent_window, put_back.parent_window),
                (previous.root_visual_target, put_back.root_visual_target),
                (previous.bounds, put_back.bounds),
                (previous.presence, put_back.presence),
            ] {
                assert!(
                    !was || is,
                    "{step:?} drops a compensation an earlier step owed"
                );
            }
            previous = put_back;
        }
    }
}

/// **The page host on a Mac: one `WKWebView` per page, one delegate class, and
/// a compiled rule list where the third door's callback does not exist**
/// (M4-2, on X-2's measurements; `docs/DESIGN.md` §13.29).
///
/// The twelve data types above travel into it unchanged, which is the whole of
/// why they are compiled on every platform.
#[cfg(target_os = "macos")]
#[path = "macos_webview.rs"]
mod macos;

#[cfg(target_os = "macos")]
pub use macos::{
    SpareParent, WebHost, agent_blank_admitted, browser_profile_stores_available,
    forget_web_environment, may_remove_browser_profile, mint_browser_store, pump_web_environments,
    remove_browser_store, retire_browser_profile, spare_parent, sweep_browser_stores,
    warm_web_environment, web_environment_epoch, webview2_runtime_version,
};

/// **The page host, on a platform whose engine has not been written yet.**
///
/// Neither of the two real ones: a Linux build has no web engine this product
/// hosts, and this is what says so honestly rather than pretending.
///
/// **`WebHost::new` cannot refuse**, because its return type is `Self`: the
/// window builds one per web seat and holds it. So the refusal lives where a
/// page is actually asked for — `request_environment` — and everything after
/// that is unreachable until a seat gets past it, which no seat does.
#[cfg(all(not(windows), not(target_os = "macos")))]
#[path = "webview_portable.rs"]
mod portable;

#[cfg(all(not(windows), not(target_os = "macos")))]
pub use portable::{
    SpareParent, WebHost, agent_blank_admitted, browser_profile_stores_available,
    forget_web_environment, may_remove_browser_profile, mint_browser_store, pump_web_environments,
    remove_browser_store, retire_browser_profile, spare_parent, sweep_browser_stores,
    warm_web_environment, web_environment_epoch, webview2_runtime_version,
};

/// A controller's own visibility where that is a platform fact.
///
/// WebView2 exposes `IsVisible`; the other engines have no parked spare controller to ask, so
/// they answer `None`. Keeping the distinction here lets the application own one platform-neutral
/// spare lifecycle.
pub fn web_controller_visibility(host: &WebHost) -> Result<Option<bool>, String> {
    #[cfg(windows)]
    {
        host.is_visible()
    }
    #[cfg(not(windows))]
    {
        let _ = host;
        Ok(None)
    }
}

/// **A window a page asks for is the host's** (F-SWEEP-048, #27).
#[cfg(test)]
mod new_window_tests {
    use super::*;

    /// RED (T-PDF-CONTENT-TYPE) — **only the navigation's own response, and not a redirect,
    /// says what the document is.**
    ///
    /// MUTATION: answer `true` for every response, and a picture's `image/png` decides what a
    /// PDF seat is; drop the `3xx` clause, and a redirect's `text/html` does.
    #[test]
    fn a_response_answers_the_navigation_only_for_its_own_address_and_not_a_redirect() {
        let going = Some("https://example.com/download?id=7#page=2");
        assert!(serves_the_navigation(
            "https://example.com/download?id=7",
            going,
            200
        ));
        assert!(
            serves_the_navigation("https://example.com/download?id=7", going, 404),
            "a server's error page is still the document"
        );
        assert!(!serves_the_navigation(
            "https://example.com/download?id=7",
            going,
            302
        ));
        assert!(!serves_the_navigation(
            "https://example.com/logo.png",
            going,
            200
        ));
        assert!(!serves_the_navigation(
            "https://example.com/download?id=8",
            going,
            200
        ));
        assert!(!serves_the_navigation(
            "https://example.com/download?id=7",
            None,
            200
        ));
        assert!(same_resource(
            "https://example.com/a#x",
            "https://example.com/a"
        ));
        assert!(!same_resource(
            "https://example.com/a",
            "https://example.com/a?b"
        ));
    }

    /// RED (T-WEB-404-SAYS-UNKNOWN) — **a status code is a server's answer, and `0` is none.**
    ///
    /// MUTATION: read every code as an answer (`Some(code as u16)`) and `0` says a server
    /// answered a load that reached nothing.
    #[test]
    fn an_http_status_is_an_answer_only_when_one_came_back() {
        for (code, answer) in [
            (0, None),
            (-1, None),
            (200, Some(200)),
            (404, Some(404)),
            (500, Some(500)),
            (70_000, None),
        ] {
            assert_eq!(http_status_of(code), answer, "{code}");
        }
    }

    /// RED — **the engine is told the request is handled, and the caller hears the address
    /// with the engine's gesture reading.**
    ///
    /// `handled` is what WebView2's `SetHandled` is given inside `NewWindowRequested`: left
    /// `false`, the engine would open a window of its own with the page in it, outside every door
    /// this window keeps. The event is what the seat answers with a new pane or a refusal.
    ///
    /// MUTATION: answer `handled: false` in [`new_window_answer`] (the first assertion), or drop
    /// the gesture reading (the second).
    #[test]
    fn a_window_request_is_handled_here_and_its_address_goes_to_the_caller() {
        for (uri, user_initiated) in [
            ("https://example.com/报告/new?q=中文", true),
            ("https://example.com/popup", false),
        ] {
            let answer = new_window_answer(uri.to_owned(), user_initiated);
            assert!(
                answer.handled,
                "the engine opens no window of its own for {uri}"
            );
            assert_eq!(
                answer.event,
                WebEvent::NewWindowRequested {
                    uri: uri.to_owned(),
                    user_initiated,
                },
                "and the caller hears where the page wanted to go"
            );
        }
    }
}

/// **The names under the card, on both engines** (M4-3).
#[cfg(test)]
mod guard_naming_tests {
    use super::*;
    use crate::HostPlatform;

    /// RED — **a card raised on a Mac names doors a Mac has.**
    ///
    /// [`WebGuards::missing`] is the detail line of `WebFault::GuardsUnavailable`
    /// — the card a local file raises when this host could not be given the
    /// gates that make a previewed document a document. The sentence over it is
    /// one the copy table already writes for both machines; this line was three
    /// WebView2 event names on either, which sends a Mac reader to a search
    /// engine for an API their machine has never had.
    ///
    /// The three doors are the *same three questions* on both engines and that is
    /// why one struct carries them: whether a page's own modal windows are
    /// answered, whether a frame's navigation is asked about, and whether the
    /// document's subresources are policed. What differs is only what the engine
    /// calls the thing that answers.
    ///
    /// MUTATION: name one column on both platforms and the other platform's
    /// assertion goes red; leave a gate out of a column and the length does.
    #[test]
    fn the_missing_gates_are_named_as_the_readers_own_engine_names_them() {
        let none = WebGuards::none();
        assert_eq!(
            none.missing_on(HostPlatform::Windows),
            [
                "ScriptDialogOpening",
                "FrameNavigationStarting",
                "WebResourceRequested"
            ]
        );
        assert_eq!(
            none.missing_on(HostPlatform::MacOs),
            [
                "WKUIDelegate runJavaScript…Panel",
                "decidePolicyForNavigationAction:",
                "WKContentRuleList"
            ]
        );
        // A machine with neither engine reads the column written for the one
        // whose vocabulary is not Windows', which is `pick_platform`'s own
        // choice for the same reason: there is no third set of names.
        assert_eq!(
            none.missing_on(HostPlatform::OtherUnix),
            none.missing_on(HostPlatform::MacOs)
        );
        // Every gate standing is an empty line on both, and one gate down names
        // exactly one door.
        for platform in [HostPlatform::Windows, HostPlatform::MacOs] {
            assert!(
                WebGuards {
                    script_dialogs: true,
                    frame_navigation: true,
                    resource_requests: true,
                }
                .missing_on(platform)
                .is_empty()
            );
            assert_eq!(
                WebGuards {
                    script_dialogs: true,
                    frame_navigation: true,
                    resource_requests: false,
                }
                .missing_on(platform)
                .len(),
                1
            );
        }
        // And nothing in either column is the other's: a name that appeared on
        // both would be the drift this test exists to keep out.
        for name in none.missing_on(HostPlatform::Windows) {
            assert!(!none.missing_on(HostPlatform::MacOs).contains(&name));
        }
    }
}

/// **The one rule about the macOS door that a machine without WebKit can
/// keep** (RA-3).
#[cfg(test)]
mod third_door_shape_tests {
    use bt_source::{ItemKind, ItemQuery};

    /// RED — **`ThirdDoor::let_go` names every cell on the struct.**
    ///
    /// `compiling` was the field it did not name, and that omission is half of
    /// RA-3: a `close()` during a compile left the latch set for the rest of the
    /// process's life, and the completion that finally landed wrote `attached`
    /// and `stands` for a page that had been let go of. A field added to the
    /// door later is exactly as easy to forget, so the list is asked of the
    /// source rather than remembered.
    ///
    /// **Named, not necessarily cleared.** `wanted` is deliberately kept — it is
    /// what the seat last said its policy is — and it is named in a comment in
    /// the body saying so. That is the point of the pin: a new field has to be
    /// *decided about* in `let_go`, one way or the other.
    ///
    /// MUTATION: delete any one line of `let_go` and this goes red on that
    /// field's name; add a cell to `ThirdDoor` without touching `let_go` and the
    /// list comparison goes red first, naming it.
    #[test]
    fn let_go_names_every_cell_of_the_third_door() {
        let index = crate::source_test::index();
        let cells = index
            .items()
            .iter()
            .filter(|item| item.kind() == ItemKind::Field)
            .filter(|item| item.type_owner() == Some("ThirdDoor"))
            .filter(|item| item.module_paths().contains(&"crate::webview::macos"))
            .filter(|item| {
                let declaration = index.text(item.declaration());
                declaration.contains("Cell<") || declaration.contains("RefCell<")
            })
            .map(|item| item.name())
            .collect::<Vec<_>>();
        assert_eq!(
            cells,
            [
                "store",
                "page",
                "mint",
                "owed",
                "wanted",
                "attached",
                "on_the_page",
                "parked",
                "compiling",
                "stands",
                "refused",
            ],
            "a cell was added to, removed from or renamed on `ThirdDoor`: say what \
             `let_go` does with it, then list it here"
        );

        let let_go = crate::source_test::body(
            &ItemQuery::method("ThirdDoor", "let_go").in_module("crate::webview::macos"),
        );
        for cell in cells {
            // Written out rather than matched loosely, because `page` is a
            // substring of `on_the_page` and a pin that a neighbour can satisfy
            // is not a pin. Either the body touches the field, or it names it in
            // backticks to say why it does not.
            let touched = format!("self.{cell}.");
            let named = format!("`{cell}`");
            assert!(
                let_go.contains(&touched) || let_go.contains(&named),
                "`ThirdDoor::{cell}` is not named in `let_go` — clear it there, or \
                 say in the body why letting go of the page leaves it standing"
            );
        }
    }
}

/// **The host's own navigations are numbered at the platform's boundary, and only its own** (0.5.0
/// T-05-BROWSER-TOOLS; the narrowed contract, as WebView2 does it).
#[cfg(all(test, windows))]
mod navigation_number_tests {
    use super::{NavigationNumbers, Start};

    const PAGE: Start = Start::MainFrame;

    /// RED — **the first main-frame start after the call is the host's**, its redirect keeps the
    /// number, its completion names it once; a start before any ask, or after the number was
    /// taken, is no host's.
    ///
    /// MUTATION: let only a start inside the call take the number.
    #[test]
    fn the_first_start_after_the_call_takes_the_number() {
        let numbers = NavigationNumbers::default();
        assert_eq!(numbers.started(3, PAGE), None, "before any ask");
        let (asked, _) = numbers.ask(false);
        numbers.returned();
        assert_eq!(numbers.started(8, PAGE), Some(asked), "after the call");
        assert_eq!(numbers.started(8, PAGE), Some(asked), "a redirect");
        assert_eq!(numbers.started(9, PAGE), None, "taken once");
        assert_eq!(numbers.completed(9), None);
        assert_eq!(numbers.completed(8), Some(asked));
        assert_eq!(numbers.completed(8), None, "said once");
        let (inside, _) = numbers.ask(false);
        assert_eq!(
            numbers.started(10, PAGE),
            Some(inside),
            "inside the call too"
        );
        numbers.returned();
        assert_eq!(numbers.started(11, PAGE), None, "nothing left to wait");
    }

    /// RED — **a user-initiated main-frame start is taken when it is the first** (the coordinator's
    /// ruling of 2026-12-06, option (a)): the engine reports the host's own `Navigate` as
    /// user-initiated, so who began a main-frame start is not asked — the numbering is given no
    /// such fact; a frame's start never takes the number, and the main frame's after it does.
    ///
    /// MUTATION: let a frame's start take the number (drop the `SubFrame` return in `started`).
    #[test]
    fn a_user_initiated_main_frame_start_is_taken_when_it_is_the_first() {
        let numbers = NavigationNumbers::default();
        let (asked, _) = numbers.ask(false);
        numbers.returned();
        assert_eq!(numbers.started(5, Start::SubFrame), None, "a frame's");
        assert_eq!(
            numbers.started(6, Start::MainFrame),
            Some(asked),
            "the first main-frame start, which the engine calls user-initiated"
        );
    }

    /// **No start before the controller closes: the number is let go of** — a later controller's
    /// start takes none (the seat answers its caller `uncorrelated`); a failed call's number waits
    /// for nothing.
    #[test]
    fn a_number_no_start_took_is_let_go_of_at_the_close() {
        let numbers = NavigationNumbers::default();
        let (asked, _) = numbers.ask(false);
        numbers.returned();
        assert_eq!(numbers.started(6, PAGE), Some(asked));
        let _ = numbers.ask(false);
        numbers.returned();
        numbers.abandon();
        assert_eq!(numbers.started(7, PAGE), None, "after the close");
        assert_eq!(
            numbers.completed(6),
            None,
            "the closed controller's ids name nothing (Codex's fifth review, P2-a)"
        );
        let (failed, _) = numbers.ask(false);
        assert_eq!(
            numbers.call_failed(),
            Some(failed),
            "a failed call's number, said"
        );
        assert_eq!(numbers.started(8, PAGE), None, "a failed call");
    }

    /// RED — **a host navigation that raised no start but moved the page within its document
    /// answers the number waiting** (Codex's fifth review, P1-c): a later start does not take it.
    ///
    /// MUTATION: make `within_document` answer nothing.
    #[test]
    fn a_move_within_the_document_answers_the_waiting_number() {
        let numbers = NavigationNumbers::default();
        let (asked, _) = numbers.ask(true);
        numbers.returned();
        assert_eq!(numbers.within_document(), Some(asked));
        assert_eq!(numbers.started(9, PAGE), None, "a later start is not its");
        assert_eq!(numbers.within_document(), None, "answered once");
    }

    /// RED — **a number still waiting when the host asks another navigation is said displaced,
    /// never overwritten** (Codex's fifth review, P2-a: a person's address-bar navigation while
    /// the agent's waits).
    ///
    /// MUTATION: leave `waiting` in place in `ask`.
    #[test]
    fn a_waiting_number_displaced_by_another_ask_is_said() {
        let numbers = NavigationNumbers::default();
        let (first, none) = numbers.ask(false);
        assert_eq!(none, None);
        numbers.returned();
        let (second, displaced) = numbers.ask(false);
        assert_eq!(displaced, Some(first));
        numbers.returned();
        assert_eq!(numbers.started(4, PAGE), Some(second));
    }

    /// **A rewrite's substitute takes the number of the navigation it replaces**, by the first
    /// start after its own call.
    #[test]
    fn a_substitute_takes_the_number_it_replaces() {
        let numbers = NavigationNumbers::default();
        let (asked, _) = numbers.ask(false);
        numbers.returned();
        assert_eq!(numbers.started(5, PAGE), Some(asked));
        let number = numbers.handed_on(5).expect("its number");
        numbers.issuing_for(number);
        numbers.returned();
        assert_eq!(numbers.started(6, PAGE), Some(asked));
        assert_eq!(
            numbers.completed(5),
            None,
            "the replaced one answers nobody"
        );
        assert_eq!(numbers.completed(6), Some(asked));
    }
}
