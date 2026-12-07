//! The web preview's engine, driven: **slice ①, the platform host and its
//! input, and nothing else** (`docs/plans/web-preview/plan.md` §5).
//!
//! # What is here and what is deliberately not
//!
//! Here: the process's single WebView2 environment, one controller per web seat,
//! the recovery state machine §4 specifies, the visual's place in the window's
//! composition tree, and the input contract — which mouse events go in, which
//! chords come back out, and what `Tab` does at the edge of a page.
//!
//! Not here, and each is another slice's whole subject: the address field, the
//! three buttons, find and zoom and developer tools (④); the URL policy and the
//! sanctioned `file:` door (②); the preview buffer, the switcher, Recent and the
//! session schema (③); PDF and the file watcher (⑤); thumbnails (⑥). This slice
//! reaches a page through `BT_WEB_DEV` and through nothing a person can press.
//!
//! # Why the state machine is a separate object from the engine
//!
//! WebView2's creation callbacks **cannot be cancelled**. A pane that was
//! closed, or whose browser process died and was rebuilt, will still receive the
//! environment and controller callbacks of the attempt it abandoned. Each one
//! arrives carrying the generation it was launched under, and a generation that
//! is no longer current is dropped on the floor — including its controller,
//! which is *closed* rather than adopted, because adopting it would leave a live
//! browser process nobody points at.
//!
//! [`WebMachine`] is that rule and the eight or so others §4 states, written as
//! a type with no engine in it, so the whole recovery model can be shot at by
//! `cargo test` on a machine with no runtime installed. It arrives here from the
//! W0′ probe (`docs/plans/web-preview/w0-evidence.md`) with its contract tests
//! intact, plus the two amendments the second round of evidence forced:
//!
//! - **the user data folder's wait has a deadline, and on the graceful path the
//!   deadline is the only backstop** — eight measured shutdowns, one of which
//!   said nothing at all in ten seconds, and none of which raised
//!   `ProcessFailed` (`w0p-evidence.md` §4.2);
//! - **`ProcessFailed` under a closing pane is not a rebuild** — the same event
//!   means "your browser died, build another" under a live pane and "the folder
//!   is yours now" under a closing one, and the model that rebuilt on both
//!   brought back panes the person had shut.

use crate::window_seam::CompositorDoor;
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

use bt_persist::{SearchEngineV1, WebColorSchemeV1};
use bt_platform::admission::{admitted, doors};
use bt_platform::{WebChord, WebColorScheme, WebEvent, WebHost, WebNavigationVerdict};
use bt_workbench::session::{BrowserOpener, BrowserPaneId};
use winit::keyboard::{ModifiersState, NamedKey};

use crate::hang_watch;
use crate::shortcuts::{Action, ChordKey, Focus, Shortcuts};

// ── The recovery state machine (plan §4, gate 10) ──────────────────────────

/// Where one web seat is in its life.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum WebState {
    Uninitialized,
    EnvironmentPending,
    ControllerPending,
    /// Events and policies are all installed; navigation is permitted.
    Ready,
    Closing,
    Failed,
}

/// What the caller must do with a callback that arrived.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum WebEffect {
    /// Nothing: a stale callback, dropped.
    Ignore,
    /// Create the controller for this generation.
    CreateController,
    /// Install every event and policy for this generation, then report back.
    InstallEvents,
    /// Navigate. Only ever produced after `InstallEvents` was acknowledged.
    Navigate(String),
    /// A controller from an abandoned generation arrived: close it, do not keep
    /// it. Leaking it would leave a live browser process nobody points at.
    ///
    /// **Named by the generation that answered** (Codex review of
    /// T-05-BROWSER-PROFILES, second pass, item 1): what is closed is that
    /// generation's call, never the pending call of the generation that
    /// replaced it.
    CloseOrphanController(u64),
    /// The browser process is gone; build the whole thing again.
    RebuildFromScratch,
    /// Only the renderer died; the controller is still good.
    Reload,
    /// Wait for the browser to go before the user data folder is anybody's.
    AwaitBrowserExitBeforeCleanup,
    /// **The browser has let go of the user data folder.**
    ///
    /// The probe called this `CleanupUserDataFolder` because its folder was a
    /// temporary directory it deleted. The product's folder is a *profile* —
    /// `%LOCALAPPDATA%\Folio\WebView2`, holding the cookie jar and the cache
    /// (`plan.md` §0) — and deleting it on the last page closing would be
    /// deleting the thing it exists to keep. So what this effect names is the
    /// **moment**, not the removal: the folder is unheld, the teardown is
    /// finished, and a new environment may be created over it (which is the one
    /// step [`WebEffect::RebuildForNewVersion`] exists to take, and the reason
    /// it waits behind [`WebEffect::AwaitBrowserExitBeforeRebuild`] first).
    ///
    /// Three doors lead here and the plan named only one of them.
    /// `BrowserProcessExited` is the door it named;
    /// `ProcessFailed(BROWSER_PROCESS_EXITED)` is the second, and the wait
    /// running out is the third — which on the graceful path is the *only* one
    /// that opens (`w0p-evidence.md` §4.2).
    ReleaseUserDataFolder,
    /// **Evergreen installed a new build under a running process, so the old
    /// browser has to be asked to go.**
    ///
    /// Nothing about the window is wrong — only the browser binary is — so the
    /// seat comes back on the same `HWND` and the same visual, at the last good
    /// URL. What the caller owes *this* effect is the first half of that: close
    /// every controller over the old environment and wait for the browser to go
    /// by the same three doors as `close`. The second half — releasing the
    /// cached environment and making a new one — is
    /// [`Self::RebuildForNewVersion`], because **a new environment made while
    /// the old browser still holds the folder does not fail loudly, it simply
    /// never calls back** (`w0p-evidence.md` §3.4).
    ///
    /// A lost rehost (`WebMachine::on_rehost_lost`) answers with this too: its
    /// browser is alive in the same way.
    ///
    /// # Why the rebuild is two effects and not one
    ///
    /// The pair this makes with [`Self::RebuildForNewVersion`] is the pair
    /// [`Self::AwaitBrowserExitBeforeCleanup`] makes with
    /// [`Self::ReleaseUserDataFolder`]: one effect starts a wait, another says
    /// the wait is over, and neither arm has to guess which of the two it was
    /// handed. Written as one effect that read the seat's own `waiting` field to
    /// tell its halves apart, it wedged a pane for a whole session — **both
    /// producers clear that field before they emit**, so the arm only ever saw
    /// the half that closes the browser and re-arms the wait, and the half that
    /// rebuilds was unreachable code (0.4.6 ticket 68).
    AwaitBrowserExitBeforeRebuild,
    /// **The old browser has gone**: release the cached environment and make a
    /// new one, at the last good URL, on the same `HWND` and the same visual.
    ///
    /// The second half of [`Self::AwaitBrowserExitBeforeRebuild`], produced by
    /// the two doors that say the browser went — its obituary arriving while the
    /// rebuild wait is armed (`WebSeat::browser_is_gone`), and that wait running
    /// out (`WebSeat::tick`) — and by nothing else. A parked spare never arms
    /// that wait (`recovery_under` retires it on the first half), so it is never
    /// a third producer.
    RebuildForNewVersion,
}

/// Where a closing seat is in its wait for the browser to go.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Cleanup {
    /// Not closing.
    Idle,
    /// `close` was called and the folder is still the browser's.
    Awaiting,
    /// Somebody already got the folder; a second door opening changes nothing.
    Done,
}

/// The recovery model of `plan.md` §4, with the two amendments W0′ forced.
pub(crate) struct WebMachine {
    state: WebState,
    generation: u64,
    /// Last write wins. Storing a URL is not navigating to it.
    desired_url: Option<String>,
    /// **Whether `desired_url` has been reached** (T-WEB-PANE-ADDRESS) — a navigation to it
    /// completed, or ended without loading anything ([`Self::on_navigation_settled`]). Until then
    /// it is the address the row shows: the one asked for, before anything commits.
    desired_reached: bool,
    /// The URL a session file may record. Only a *successful* top-level
    /// navigation writes here.
    recoverable_url: Option<String>,
    events_installed: bool,
    cleanup: Cleanup,
    /// **An adopted controller's first address, held until the page has its size** (0.4.5
    /// ticket 60). Set by [`Self::adopt`] when the seat has no bounds in its new window yet, and
    /// spent once by [`Self::release_on_bounds`]: the rule `InstallEvents` keeps for a seat's own
    /// controller — the engine is given its size before its URL — kept for one it was handed.
    awaiting_bounds: bool,
}

impl Default for WebMachine {
    fn default() -> Self {
        Self::new()
    }
}

impl WebMachine {
    pub(crate) fn new() -> Self {
        Self {
            state: WebState::Uninitialized,
            generation: 0,
            desired_url: None,
            desired_reached: true,
            recoverable_url: None,
            events_installed: false,
            cleanup: Cleanup::Idle,
            awaiting_bounds: false,
        }
    }

    /// **The address asked for and not reached yet** (T-WEB-PANE-ADDRESS, owner's ruling
    /// 2026-10-09) — what the address row shows while a page is on its way, and after a load
    /// that failed, so the row names what was asked rather than nothing or the page before it.
    /// `None` once it is reached, and for the blank page this host mints for itself.
    pub(crate) fn asked_url(&self) -> Option<&str> {
        self.desired_url
            .as_deref()
            .filter(|url| !self.desired_reached && !is_blank(url))
    }

    /// A top-level navigation ended **without loading anything** — cancelled, or refused where
    /// the page still stands — so what was asked is no longer on its way, and the row goes back
    /// to the page that is there.
    pub(crate) fn on_navigation_settled(&mut self) {
        self.desired_reached = true;
    }

    pub(crate) fn state(&self) -> WebState {
        self.state
    }

    pub(crate) fn generation(&self) -> u64 {
        self.generation
    }

    /// The URL a session file could record — the last one that actually
    /// loaded.
    ///
    /// Written here because the recovery model is the thing that knows it: a
    /// machine that only tracked it while somebody was listening would be a
    /// different machine, and a crash three seconds before slice ③ arrives is
    /// still a crash that has to come back to the right page. Read today by
    /// `a_failed_page_does_not_overwrite_a_recoverable_url` and by the two
    /// crash tests beside it.
    ///
    /// **Slice ③ is the consumer this was written for.** It is read by
    /// [`WebSeat::identity`], and through it by the preview pool, the switcher,
    /// `session.json` and the Recent vault — all four of them off this one field,
    /// because "the URL a session file may record" and "what the switcher calls
    /// this seat" are the same sentence (`plan.md` §3 与 §4).
    pub(crate) fn recoverable_url(&self) -> Option<&str> {
        self.recoverable_url.as_deref()
    }

    /// Somebody asked for a URL. If the engine is not up yet this only records
    /// the wish; if it is, it navigates.
    pub(crate) fn request(&mut self, url: &str) -> WebEffect {
        self.desired_url = Some(url.to_owned());
        self.desired_reached = false;
        match self.state {
            // An adopted page still waiting for its size keeps waiting: last write wins, and the
            // one navigation comes with the bounds (ticket 60).
            WebState::Ready if self.awaiting_bounds => WebEffect::Ignore,
            WebState::Ready if self.events_installed => WebEffect::Navigate(url.to_owned()),
            WebState::Uninitialized | WebState::Failed => {
                self.generation += 1;
                self.state = WebState::EnvironmentPending;
                self.events_installed = false;
                WebEffect::Ignore
            }
            _ => WebEffect::Ignore,
        }
    }

    /// **A page adopted this machine's controller and asks for `url`** (0.4.5 ticket 60).
    ///
    /// The controller is already made and installed — it was the spare's — so nothing is asked
    /// for: no `CreateController`, no `InstallEvents`. What is kept is the order `InstallEvents`
    /// keeps: **the engine is given its size before its URL**. `sized` is whether the seat has
    /// bounds in its new window; without them the address is recorded and navigated to by
    /// [`Self::release_on_bounds`], once, on the first bounds that arrive.
    pub(crate) fn adopt(&mut self, url: &str, sized: bool) -> WebEffect {
        self.desired_url = Some(url.to_owned());
        self.desired_reached = false;
        if self.state != WebState::Ready || !self.events_installed {
            return WebEffect::Ignore;
        }
        if sized {
            self.awaiting_bounds = false;
            return WebEffect::Navigate(url.to_owned());
        }
        self.awaiting_bounds = true;
        WebEffect::Ignore
    }

    /// **The adopted page has its bounds**: the address it was waiting with is navigated to, once.
    pub(crate) fn release_on_bounds(&mut self) -> WebEffect {
        if !self.awaiting_bounds || self.state != WebState::Ready || !self.events_installed {
            return WebEffect::Ignore;
        }
        self.awaiting_bounds = false;
        match self.desired_url.clone() {
            Some(url) => WebEffect::Navigate(url),
            None => WebEffect::Ignore,
        }
    }

    /// **Build the engine again, after it failed to come up** — the sixth
    /// failure card's one verb (user ruling 2026-08-25).
    ///
    /// A door of its own and not a second [`Self::request`], for that method's
    /// own stated reason: they are two different sentences. `request` says *go
    /// here*, and needs a URL — a seat whose engine never started may have none
    /// to give, and a retry that had to invent one would navigate somewhere
    /// nobody asked for. This says *try to make the engine again*, keeps the
    /// wish already recorded in `desired_url` so that a successful rebuild lands
    /// where the seat was always going, and says so with the effect the browser
    /// crash path already uses.
    ///
    /// **Only from `Failed`.** Pressing the card's button is the only way here,
    /// and a card is only on screen while the seat is in that state; answering
    /// anything else would let a stale press restart an engine that had come up
    /// in the meantime.
    pub(crate) fn restart(&mut self) -> WebEffect {
        if self.state != WebState::Failed {
            return WebEffect::Ignore;
        }
        self.generation += 1;
        self.state = WebState::EnvironmentPending;
        self.events_installed = false;
        WebEffect::RebuildFromScratch
    }

    /// The environment callback for `generation` came back.
    pub(crate) fn on_environment(&mut self, generation: u64, ok: bool) -> WebEffect {
        if generation != self.generation || self.state != WebState::EnvironmentPending {
            return WebEffect::Ignore;
        }
        if !ok {
            self.state = WebState::Failed;
            return WebEffect::Ignore;
        }
        self.state = WebState::ControllerPending;
        WebEffect::CreateController
    }

    /// The controller callback for `generation` came back.
    pub(crate) fn on_controller(&mut self, generation: u64, ok: bool) -> WebEffect {
        if generation != self.generation || self.state != WebState::ControllerPending {
            // The controller is real and running even though nobody wants it.
            return if ok {
                WebEffect::CloseOrphanController(generation)
            } else {
                WebEffect::Ignore
            };
        }
        if !ok {
            self.state = WebState::Failed;
            return WebEffect::Ignore;
        }
        WebEffect::InstallEvents
    }

    /// Every handler and policy for `generation` is attached.
    pub(crate) fn on_events_installed(&mut self, generation: u64) -> WebEffect {
        if generation != self.generation || self.state != WebState::ControllerPending {
            return WebEffect::Ignore;
        }
        self.state = WebState::Ready;
        self.events_installed = true;
        match self.desired_url.clone() {
            Some(url) => WebEffect::Navigate(url),
            None => WebEffect::Ignore,
        }
    }

    /// A top-level navigation finished. Only success moves the recoverable URL —
    /// an error page, a cancelled navigation and `about:blank` all leave the
    /// last good URL where it was, so a crash during a failed load still
    /// restores what the person was looking at.
    pub(crate) fn on_navigation_completed(
        &mut self,
        generation: u64,
        url: &str,
        success: bool,
    ) -> WebEffect {
        if generation != self.generation || self.state != WebState::Ready {
            return WebEffect::Ignore;
        }
        if success && !is_blank(url) {
            self.recoverable_url = Some(url.to_owned());
            self.desired_reached = true;
        }
        // A blank page landing reaches only a blank page that was asked for: the one this host
        // mints lands while an address typed over it may already be on its way.
        if success && is_blank(url) && self.desired_url.as_deref().is_none_or(is_blank) {
            self.desired_reached = true;
        }
        WebEffect::Ignore
    }

    /// The browser process died. Everything is invalid; a new generation starts.
    ///
    /// **Unless the seat was already closing.** The same event carries both
    /// meanings — a crash under a live pane, and the exit of a browser that was
    /// asked to go — and the state is the only thing that tells them apart. A
    /// model that rebuilt on both would resurrect a pane the person shut.
    pub(crate) fn on_browser_process_failed(&mut self) -> WebEffect {
        if self.state == WebState::Closing {
            return self.finish_cleanup();
        }
        self.generation += 1;
        self.state = WebState::EnvironmentPending;
        self.events_installed = false;
        self.awaiting_bounds = false;
        // Whatever was last good is what comes back up.
        self.desired_url = self
            .recoverable_url
            .clone()
            .or_else(|| self.desired_url.clone());
        WebEffect::RebuildFromScratch
    }

    /// **Read this page again** (W2 slice 5, `preview_watch`).
    ///
    /// A door and not a second `request`, because they are two different
    /// sentences: `request` says *go here*, which starts a navigation and would
    /// truncate the page's own history; this says *the bytes behind where you
    /// already are have changed*, which is what a static file saved on disk is
    /// and is exactly what the engine's own `Reload` means. The plan's words for
    /// it are "网页座位刷新 = 一次正常 `Reload`(不是重新导航)".
    ///
    /// Nothing at all unless the engine is up and the events are installed - a
    /// seat still building has a `desired_url` waiting for it and needs no help
    /// remembering it, and a seat that is closing is not a seat to reload.
    pub(crate) fn reload(&mut self) -> WebEffect {
        if self.state == WebState::Ready && self.events_installed {
            WebEffect::Reload
        } else {
            WebEffect::Ignore
        }
    }

    /// Only the render process died. The controller survives.
    pub(crate) fn on_render_process_failed(&mut self) -> WebEffect {
        if self.state == WebState::Ready {
            WebEffect::Reload
        } else {
            WebEffect::Ignore
        }
    }

    /// The seat is going away.
    pub(crate) fn close(&mut self) -> WebEffect {
        self.generation += 1;
        self.state = WebState::Closing;
        self.events_installed = false;
        self.awaiting_bounds = false;
        self.cleanup = Cleanup::Awaiting;
        WebEffect::AwaitBrowserExitBeforeCleanup
    }

    /// `BrowserProcessExited` arrived — the door the plan named.
    ///
    /// **Two events wear this name and only one of them is the door** (R2-13).
    /// Under a *closing* seat it is the end of the wait for the user data
    /// folder, which is what the plan wrote it down for. Under a live one it is
    /// the browser this seat's page is drawn by having gone, and that used to
    /// end here as `Ignore`: no rebuild, no card, no state — a pane of ground
    /// colour with a state machine that still believed it was `Ready`. It is
    /// the same news as `ProcessFailed(browser)` and it gets the same answer.
    pub(crate) fn on_browser_process_exited(&mut self) -> WebEffect {
        if self.cleanup == Cleanup::Awaiting {
            return self.finish_cleanup();
        }
        if self.state == WebState::Closing {
            // Closing, and somebody already took the folder. A second door
            // opening changes nothing — which is what `finish_cleanup` says.
            return self.finish_cleanup();
        }
        self.on_browser_process_failed()
    }

    /// The wait ran out. The plan's literal wording has no such input, which is
    /// why it waits for ever on the paths where the event never comes.
    pub(crate) fn on_cleanup_deadline(&mut self) -> WebEffect {
        self.finish_cleanup()
    }

    /// One folder, one release, whichever door opened first.
    fn finish_cleanup(&mut self) -> WebEffect {
        match self.cleanup {
            Cleanup::Awaiting => {
                self.cleanup = Cleanup::Done;
                WebEffect::ReleaseUserDataFolder
            }
            _ => WebEffect::Ignore,
        }
    }

    /// **The controller was closed to get out of a half-finished rehost**
    /// (F1a's lossy branch).
    ///
    /// The same shape as a version change, and for the same reason: the browser
    /// process is *alive* — only the controller went — so a new environment
    /// cannot be built over the folder until it has let go. What is different is
    /// only what the caller does first, which is to move the seat's address, so
    /// that the page this returns comes back in the window the person moved it
    /// to and not the one it left.
    pub(crate) fn on_rehost_lost(&mut self) -> WebEffect {
        self.on_new_browser_version_available()
    }

    /// **The engine is not coming up, whichever of the three doors said so**
    /// (R2-13, §7.36).
    ///
    /// The card for it has one verb and the verb is [`Self::restart`], which
    /// answers `Ignore` from anywhere but `Failed`. Two of the three doors —
    /// the environment callback and the controller callback arriving with an
    /// error — went through `on_environment`/`on_controller` and reached that
    /// state. The third, the start deadline passing with no callback at all,
    /// only ever drew the card: the machine stayed in `EnvironmentPending` for
    /// the rest of the session and the button on that card did nothing when it
    /// was pressed. So the third door says it here, in the one place all three
    /// can.
    ///
    /// **Not from `Closing`.** A seat on its way out is not a seat with a
    /// failed engine, and a card raised over one would be a card about a pane
    /// that is going.
    pub(crate) fn the_engine_did_not_start(&mut self) {
        if self.state == WebState::Closing {
            return;
        }
        self.state = WebState::Failed;
        self.events_installed = false;
    }

    /// A newer runtime is installed and the running one is now the old one.
    ///
    /// The answer is the *first* half of the rebuild — the browser under this
    /// page is still alive and has to be asked to go before a new environment
    /// can be made over its folder. The half that makes the environment is
    /// [`WebEffect::RebuildForNewVersion`], and only the doors that say the
    /// browser has actually gone produce it.
    pub(crate) fn on_new_browser_version_available(&mut self) -> WebEffect {
        if self.state == WebState::Closing {
            // The seat is going away; the version it goes away on is nobody's
            // business.
            return WebEffect::Ignore;
        }
        self.generation += 1;
        self.state = WebState::EnvironmentPending;
        self.events_installed = false;
        self.awaiting_bounds = false;
        self.desired_url = self
            .recoverable_url
            .clone()
            .or_else(|| self.desired_url.clone());
        WebEffect::AwaitBrowserExitBeforeRebuild
    }

    /// **The page moves to another browser profile** (0.5.0 T-05-BROWSER-PROFILES): its engine is
    /// built again on the other profile's environment, at the page it was showing. The same new
    /// generation as a crash's, and the same address — the last one that loaded, or the one still
    /// on its way — but nothing has failed, so the caller neither reports the old environment
    /// lost nor waits for its browser: that browser stays for the profile's other panes, or ends
    /// with a Blank's last one (ticket 6). Answers whether the seat moves: not while it closes.
    pub(crate) fn move_to_another_profile(&mut self) -> bool {
        if self.state == WebState::Closing {
            return false;
        }
        self.generation += 1;
        self.state = WebState::EnvironmentPending;
        self.events_installed = false;
        self.awaiting_bounds = false;
        self.desired_url = self
            .recoverable_url
            .clone()
            .or_else(|| self.desired_url.clone());
        true
    }
}

fn is_blank(url: &str) -> bool {
    url.eq_ignore_ascii_case(BLANK_PAGE) || url.is_empty()
}

// ── Whose recovery road a seat is on (0.4.5 ticket 60, SW-1) ──────────────

/// **What a seat does about its engine failing** — a page's recovery, or a parked spare's
/// retirement.
///
/// Set by the door that opened the seat: [`RecoveryPolicy::Page`] for every pane,
/// [`RecoveryPolicy::Parked`] for the spare web controller. Switched to `Page` by adoption and
/// never back.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum RecoveryPolicy {
    /// A page: a dead browser is rebuilt, a new runtime is adopted, a dead renderer is reloaded.
    Page,
    /// The spare, waiting for a page: none of that. Every one of those events retires it, before
    /// it can forget the process's environment or ask for another — a spare never rebuilds.
    Parked,
}

/// What a seat does with the effect its machine answered, under its policy.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Recovered {
    /// Carry the effect out, as every page does.
    Apply(WebEffect),
    /// Retire the seat instead, for this reason.
    Retire(&'static str),
}

/// **The one filter between a seat's machine and its executor** (SW-1).
///
/// `digest` has already moved the machine; this decides whether what it asked for is carried
/// out. A page's answer is the identity. A parked spare's rebuilds, reloads and a fall into
/// `Failed` are a retirement — `WebMachine::close`'s wait for the browser, through the same
/// executor, and never an environment invalidation or a second environment request, so a page and
/// the spare hearing one browser event rebuild once, whichever hears it first.
pub(crate) fn recovery_under(
    policy: RecoveryPolicy,
    effect: WebEffect,
    fell_into_failure: bool,
) -> Recovered {
    if policy == RecoveryPolicy::Page {
        return Recovered::Apply(effect);
    }
    match effect {
        WebEffect::RebuildFromScratch => Recovered::Retire("its browser process went away"),
        // The first half is what a parked spare hears and retires on, so it never arms the wait
        // whose end is the second half; the second is named too so that no path hands a spare
        // the effect that forgets the process's environment.
        WebEffect::AwaitBrowserExitBeforeRebuild | WebEffect::RebuildForNewVersion => {
            Recovered::Retire("a new browser version arrived")
        }
        WebEffect::Reload => Recovered::Retire("its renderer went away"),
        _ if fell_into_failure => Recovered::Retire("its engine did not start"),
        effect => Recovered::Apply(effect),
    }
}

// Slice ② landed on 2026-08-22, so the placeholder it was written against is
// gone and the rule below is the one the address bar asks. The shape did not
// move: `WebSeat` calls the same function with the same arguments it always
// did. What did move is why the development target is allowed — the stub
// admitted it by name, and §3’s loopback rule admits it now (DESIGN §7.8 ⑦).
use crate::webnav::{
    BLANK_PAGE, Decision, Mint, Origin, Refusal, address_bar, check, content_rules,
    navigation_starting, resource_request,
};

// ── The development entry ──────────────────────────────────────────────────

/// `BT_WEB_DEV=<url>` — **the only way to a page in this build**.
///
/// Registered in `docs/handoff/HANDOFF-2026-08-21.md` §2 beside the other
/// diagnostic switches. Read once: an environment variable does not change
/// under a running process, and the navigation gate is called from inside a COM
/// callback where a syscall per keystroke of a page's own redirects would be a
/// cost for nothing.
pub(crate) fn development_target() -> Option<&'static str> {
    use std::sync::OnceLock;
    static TARGET: OnceLock<Option<String>> = OnceLock::new();
    TARGET
        .get_or_init(|| {
            std::env::var("BT_WEB_DEV")
                .ok()
                .filter(|value| !value.is_empty())
        })
        .as_deref()
}

// ── The colour scheme a page prefers (0.4.4 ticket 09) ──────────────────────

/// **Which colour scheme a page is told to prefer**, from the `Web pages` row and whether Folio's
/// own ground is dark right now (0.4.4 ticket 09, owner's ruling 2026-09-21).
///
/// The whole rule, and a function of two values so it can be read without a window: the row pins
/// one or follows the theme, and "the theme" is the ground in force — the same fact
/// `set_window_dark_mode` tells the system about, asked by the caller at the same threshold
/// (`bt_render::background_is_light`), so a page and the window it stands in cannot disagree.
pub(crate) fn web_color_scheme(setting: WebColorSchemeV1, theme_is_dark: bool) -> WebColorScheme {
    match setting {
        WebColorSchemeV1::FollowTheme if theme_is_dark => WebColorScheme::Dark,
        WebColorSchemeV1::FollowTheme | WebColorSchemeV1::Light => WebColorScheme::Light,
        WebColorSchemeV1::Dark => WebColorScheme::Dark,
    }
}

/// **Tell every live seat of one window the colour scheme its pages prefer**, and answer how many
/// engines had to be told (0.4.4 ticket 09).
///
/// Every seat and not the one in front: a page on a tab nobody is looking at is still a page, and
/// it would come back into view in the old scheme. A seat already holding the answer is not told
/// again, so a palette change that did not move light to dark — a new dark scheme, a contrast
/// floor — costs no engine anything; one that did costs one call per seat. The first failure is
/// reported and the rest are still told.
pub(crate) fn tell_all_seat_its_color_scheme<'a>(
    seats: impl IntoIterator<Item = &'a mut WebSeat>,
    scheme: WebColorScheme,
) -> (usize, Option<String>) {
    let mut told = 0;
    let mut first_failure = None;
    for seat in seats {
        match seat.set_color_scheme(scheme) {
            Ok(true) => told += 1,
            Ok(false) => {}
            Err(error) => {
                told += 1;
                first_failure.get_or_insert(error);
            }
        }
    }
    (told, first_failure)
}

// ── The user data folder ───────────────────────────────────────────────────

/// The profile every web preview in this process shares.
///
/// **`%LOCALAPPDATA%` and never `%APPDATA%`** (`plan.md` §0): the folder holds a
/// disk cache, a cookie jar and a crash-dump directory, and a roaming profile
/// would carry all three between machines. It is a profile and it is not
/// deleted — see [`WebEffect::ReleaseUserDataFolder`].
pub(crate) fn user_data_folder_in(local_appdata: &Path) -> PathBuf {
    local_appdata.join("Folio").join("WebView2")
}

/// **Which folder a web seat's engine is given, on each machine** (M4-2), as a
/// decision rather than as a `cfg`: `bt-app` asks
/// [`bt_platform::host_platform`] what machine this is, which is what keeps
/// `only_the_named_files_decide_what_platform_this_is` true of this file. The
/// environment is handed in for [`crate::persist`]'s reason — a process-wide
/// variable changed from a test is changed for every other test running beside
/// it.
///
/// - **Windows:** `%LOCALAPPDATA%\Folio\WebView2` — the profile, holding the
///   disk cache, the cookie jar and the crash dumps. See
///   [`user_data_folder_in`].
/// - **macOS:** `~/Library/Application Support/Folio/WebKit`, and **it is not
///   the profile**. WKWebView's cookies, caches and storage live in the
///   application's own container, keyed on the bundle identifier, and
///   `WKWebsiteDataStore` is the only thing that can name them (plan §4.5;
///   `docs/DESIGN.md` §13.29). What this folder actually holds is the
///   `WKContentRuleListStore` — the compiled form of the third door — which is
///   a directory the host must be given and which nothing else in this product
///   has a place for.
/// - **Other Unix:** no engine, so no folder; the seat's refusal names the
///   platform rather than a missing variable.
pub(crate) fn web_engine_folder(
    platform: bt_platform::HostPlatform,
    env: impl Fn(&str) -> Option<std::ffi::OsString>,
) -> Option<PathBuf> {
    let named = |name: &str| {
        env(name)
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
    };
    match platform {
        bt_platform::HostPlatform::Windows => {
            named("LOCALAPPDATA").map(|base| user_data_folder_in(&base))
        }
        bt_platform::HostPlatform::MacOs => named("HOME").map(|home| {
            home.join("Library")
                .join("Application Support")
                .join("Folio")
                .join("WebKit")
        }),
        bt_platform::HostPlatform::OtherUnix => None,
    }
}

/// The same, on this machine.
///
/// Asked of the environment rather than assembled from a user name, on this
/// repository's standing rule about machine facts: ask the thing itself. A test
/// or a taking of evidence isolates it by isolating `LOCALAPPDATA`, which is
/// what makes "an isolated user data folder" one variable rather than two.
pub(crate) fn user_data_folder() -> Option<PathBuf> {
    web_engine_folder(bt_platform::host_platform(), |name: &str| {
        std::env::var_os(name)
    })
}

/// **Where an agent's Blank browser profiles keep their folders and cleanup
/// records** (0.5.0 ticket 6, BMI §3): beside the web folder of Folio's own
/// profile, `Folio\BrowserProfiles\Blank`, one folder and one `.record` per Blank
/// profile. Each is deleted when its pane closes; what a Folio that died left
/// behind is deleted by the next start, through the records only.
pub(crate) fn blank_profiles_root_beside(web_folder: &Path) -> Option<PathBuf> {
    web_folder
        .parent()
        .map(|folio| folio.join("BrowserProfiles").join("Blank"))
}

/// The same, on this machine: on Windows a Blank's folder and record are kept
/// there, on macOS (0.5.0 T-05-BROWSER-PROFILES-MACOS) a Blank's store's record
/// — the store itself is WebKit's.
pub(crate) fn blank_profiles_root() -> Option<PathBuf> {
    match bt_platform::host_platform() {
        bt_platform::HostPlatform::Windows | bt_platform::HostPlatform::MacOs => {
            user_data_folder().and_then(|folder| blank_profiles_root_beside(&folder))
        }
        bt_platform::HostPlatform::OtherUnix => None,
    }
}

/// **The lines a start's sweep of the Blank browsers says**: one for each record it
/// cleaned and one for each it left, with why; nothing for a record of another
/// Folio still running.
pub(crate) fn blank_sweep_lines(report: &bt_platform::SweepReport) -> Vec<String> {
    let cleaned = report.cleaned.iter().map(|record| {
        format!(
            "web: a Blank browser a Folio that stopped left behind was cleaned up ({})",
            record.display()
        )
    });
    let left = report.left.iter().map(|(record, why)| {
        format!(
            "web: a Blank browser's cleanup is left for the next start ({}): {why}",
            record.display()
        )
    });
    cleaned.chain(left).collect()
}

/// **Sweep, once at start and on a worker, what Blank browsers a Folio that died
/// left behind** (BMI §3, *After Folio's own crash*): a browser ended only through
/// an identity check, a folder deleted only when its record names it, the record
/// removed last; a record of a Folio still running is left alone.
pub(crate) fn sweep_blank_browsers_at_start() {
    // A Mac's Blanks are stores, swept on the window thread once the records are
    // read ([`sweep_browser_stores_at_start`]).
    if bt_platform::host_platform() != bt_platform::HostPlatform::Windows {
        return;
    }
    let Some(root) = blank_profiles_root() else {
        return;
    };
    let started = bt_platform::spawn_at_priority(
        "folio-blank-sweep",
        bt_platform::ThreadPriority::BelowNormal,
        move |worker| {
            for line in blank_sweep_lines(&bt_platform::sweep_blank_browsers(worker, &root)) {
                crate::diagnostics::note(&line);
            }
        },
    );
    if let Err(error) = started {
        crate::diagnostics::note(&format!(
            "web: the sweep of Blank browsers left behind could not start: {error}"
        ));
    }
}

// ── The keyboard contract ──────────────────────────────────────────────────

/// One chord the window takes back from a focused page, and what it does.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct ClaimedChord {
    pub(crate) chord: WebChord,
    pub(crate) action: Action,
}

/// Every chord the effective shortcut table carries that is in force with the
/// window focused like this, translated into the only vocabulary
/// `AcceleratorKeyPressed` speaks.
///
/// # This is a derivation, not a transcription
///
/// The W0′ probe carried a hand-copied table because it lives outside the
/// workspace (`docs/plans/web-preview/w0-evidence.md`). Inside it, copying
/// would be the bug: `Shortcuts` is `BINDINGS` **with the user's
/// `keybindings.json` laid over it**, and a page that kept giving the window
/// back the factory chords after somebody rebound one would be a shortcut table
/// with two answers.
///
/// # What cannot be claimed, and why nobody will notice until it is too late
///
/// A **bare printable key never enters `AcceleratorKeyPressed` at all**. The
/// probe pressed `K` with a page focused: the page received it and the callback
/// did not fire once (`w0p-evidence.md` §2.4). So a row bound to a bare letter
/// would work everywhere in this window except over a web seat, silently. The
/// table has no such row today and `no_shipped_chord_is_a_bare_printable_key`
/// is what says so tomorrow.
///
/// # And the one row whose key never reaches this window either
///
/// The summon's chord is claimed process-wide with `RegisterHotKey` and is taken
/// out of the input stream before **any** window is offered it (§7.54 ①), so a
/// page cannot be given it back: there is nothing to give. It is excluded by
/// [`Action::is_claimed_from_windows`] rather than by naming the row, for
/// [`Scope`]'s reason — the fact belongs to the row.
///
/// **Excluding it is not a tidiness.** [`WebChord`] carries three modifier flags
/// and the Windows key is not one of them, because until next29 no row wore it.
/// A summon bound to `Win+\`` handed to this table unfiltered would therefore be
/// claimed as a **bare backtick**, and every page in this window would stop
/// receiving the one character that opens a code fence.
pub(crate) fn claimable_chords(shortcuts: &Shortcuts, focus: Focus) -> Vec<ClaimedChord> {
    shortcuts
        .rows()
        .iter()
        .filter(|row| row.scope.holds(focus) && !row.action.is_claimed_from_windows())
        .filter_map(|row| {
            let chord = row.chord.as_ref()?;
            let virtual_key = chord_virtual_key(&chord.key)?;
            Some(ClaimedChord {
                chord: WebChord {
                    virtual_key,
                    ctrl: chord.modifiers.contains(ModifiersState::CONTROL),
                    shift: chord.modifiers.contains(ModifiersState::SHIFT),
                    alt: chord.modifiers.contains(ModifiersState::ALT),
                    // **The Command column arrived with M1-7**, and this is the
                    // whole of the conversion: the row's chord is already the
                    // dialect this build runs (`Shortcuts::defaults_for`), so the
                    // fourth modifier is read off it exactly as the three above
                    // it are. On Windows every row of that dialect answers
                    // `false` except the quake row, which is filtered out above —
                    // so this line is literally the `false` it replaces here, and
                    // a Mac is the only machine where it is ever true.
                    //
                    // **What fills it on the host side is M4-2's** (X-3 §4 ⑥).
                    // There is no accelerator callback on that platform to fill
                    // it *from*: a `WKWebView` is an `NSView` in the responder
                    // chain, so the window takes its chords back at
                    // `performKeyEquivalent:` on the hosting view — every Command
                    // chord and nothing else — which turns W0′'s hazard into a
                    // guarantee. This side is data either way.
                    command: chord.modifiers.contains(ModifiersState::SUPER),
                },
                action: row.action,
            })
        })
        .collect()
}

/// The claim on that chord, if this list has one.
pub(crate) fn claim_for(claims: &[ClaimedChord], chord: WebChord) -> Option<&ClaimedChord> {
    claims.iter().find(|claim| claim.chord == chord)
}

#[cfg(test)]
thread_local! {
    /// [`WebSeat::answer_the_next_page_focus`]'s answer, taken once.
    static PAGE_FOCUS_ANSWER: std::cell::Cell<Option<Result<(), String>>> =
        const { std::cell::Cell::new(None) };
}

/// Whether this list claims that key with those modifiers.
///
/// The window's own code path asks [`claim_for`], because it wants the verb and
/// not the verdict. This spelling exists for the reconciliation tests, whose
/// whole subject is which keys a page keeps — a question that has a yes and a no
/// and no verb at all.
#[cfg(test)]
pub(crate) fn claims_chord(
    claims: &[ClaimedChord],
    virtual_key: u16,
    ctrl: bool,
    shift: bool,
    alt: bool,
) -> bool {
    claim_for(
        claims,
        WebChord {
            virtual_key,
            ctrl,
            shift,
            alt,
            command: false,
        },
    )
    .is_some()
}

/// The Win32 virtual key a chord's key half is pressed on **this layout**.
///
/// `pub(crate)` since the summoned terminal (§7.54): a chord claimed from
/// Windows with `RegisterHotKey` needs exactly this answer, and a second reader
/// of the same question would be a second opinion about which key a chord is —
/// see `quake::hotkey_for`.
pub(crate) fn chord_virtual_key(key: &ChordKey) -> Option<u16> {
    match key {
        ChordKey::Character(text) => {
            // Asked of the layout rather than of a table: `Alt+Shift+-` is
            // `VK_OEM_MINUS` on a US keyboard and something else on a German
            // one, and the person pressing it is the one whose layout counts.
            bt_platform::virtual_key_for_character(text.chars().next()?)
        }
        ChordKey::Named(named) => named_key_virtual_key(*named),
    }
}

/// The Win32 virtual key behind a named key.
///
/// Layout-independent by construction — a named key *is* a virtual key wearing
/// winit's name for it — so this is a table and not a syscall.
pub(crate) fn named_key_virtual_key(key: NamedKey) -> Option<u16> {
    Some(match key {
        NamedKey::Tab => VK_TAB,
        NamedKey::Escape => VK_ESCAPE,
        NamedKey::Enter => 0x0d,
        NamedKey::Space => 0x20,
        NamedKey::Backspace => 0x08,
        NamedKey::Delete => 0x2e,
        NamedKey::Insert => 0x2d,
        NamedKey::Home => 0x24,
        NamedKey::End => 0x23,
        NamedKey::PageUp => 0x21,
        NamedKey::PageDown => 0x22,
        NamedKey::ArrowLeft => VK_LEFT,
        NamedKey::ArrowUp => 0x26,
        NamedKey::ArrowRight => VK_RIGHT,
        NamedKey::ArrowDown => 0x28,
        NamedKey::F1 => 0x70,
        NamedKey::F2 => 0x71,
        NamedKey::F3 => 0x72,
        NamedKey::F4 => 0x73,
        NamedKey::F5 => VK_F5,
        NamedKey::F6 => 0x75,
        NamedKey::F7 => 0x76,
        NamedKey::F8 => 0x77,
        NamedKey::F9 => 0x78,
        NamedKey::F10 => 0x79,
        NamedKey::F11 => 0x7a,
        NamedKey::F12 => VK_F12,
        _ => return None,
    })
}

pub(crate) const VK_TAB: u16 = 0x09;
pub(crate) const VK_ESCAPE: u16 = 0x1b;
pub(crate) const VK_LEFT: u16 = 0x25;
pub(crate) const VK_RIGHT: u16 = 0x27;
pub(crate) const VK_F5: u16 = 0x74;
pub(crate) const VK_F12: u16 = 0x7b;

// ── Where the page is, and whether it is anywhere ──────────────────────────

/// The rectangle a page occupies, in physical pixels of the window's client
/// area.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct WebBounds {
    pub(crate) x: i32,
    pub(crate) y: i32,
    pub(crate) width: u32,
    pub(crate) height: u32,
}

/// Whether the page is on the glass this frame, and where.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum WebPresence {
    Hidden,
    Shown(WebBounds),
}

/// The one place that decides whether a page is visible.
///
/// `body` is the seat's preview body — `None` when the seat has no rectangle at
/// all, which is what a tab switched away, a seat the fit ladder dropped and a
/// pane parked off stage by focus mode all look like. `obstructed` is a modal:
/// the scrim is painted over the whole window **by wgpu**, and the page is
/// underneath wgpu, so a hole punched through a scrim would be a page read
/// clearly through a dimmed window.
///
/// Hiding is not decoration. A hidden WebView stops its timers and its
/// `requestAnimationFrame` entirely — 1 811 ms of CPU and 718 frames over six
/// seconds visible, **0 and 0** hidden (`w0p-evidence.md` §1 gate 8) — which is
/// the whole of how a page on a tab nobody is looking at costs nothing.
pub(crate) fn web_presence(body: Option<[f32; 4]>, obstructed: bool) -> WebPresence {
    let Some([left, top, right, bottom]) = body else {
        return WebPresence::Hidden;
    };
    if obstructed {
        return WebPresence::Hidden;
    }
    // Outwards on every edge: a page inset by the half pixel a solver's
    // rounding left behind would show a hairline of window along two of its
    // sides, and the hole `bt-render` punches is rounded the same way.
    let x = left.floor() as i32;
    let y = top.floor() as i32;
    let width = (right.ceil() as i32 - x).max(0) as u32;
    let height = (bottom.ceil() as i32 - y).max(0) as u32;
    if width == 0 || height == 0 {
        return WebPresence::Hidden;
    }
    WebPresence::Shown(WebBounds {
        x,
        y,
        width,
        height,
    })
}

/// **What the compositor is owed about a page's pair**, or `None` when it is
/// already holding it.
///
/// `wanted` is where the window wants the page's floor and visual this frame and
/// `told` is what the compositor was last given, `None` meaning nothing at all —
/// which is the state a seat is born in, the state a rebuilt pair comes back in,
/// and the state a seat that has moved to another window is put back into.
///
/// **Both answers are said, and that is the whole of this function** (§7.14d).
/// The pair used to be cached as a rectangle, so `Hidden` was not something the
/// compositor could be *told* — only something it was never told — and a page
/// that left the glass left its floor standing where it last stood. A floor is
/// an opaque slab of the window's ground colour and every page's floor sits
/// under every page opened after it, so one left standing is a pane of `--termbg`
/// over a page that is on the glass. The hole obeys exactly this sentence
/// already ([`crate::runtime::web::hole_for`]); this is the floor obeying it too.
///
/// Compared the way [`rasterization_owed`] compares its number, and for its
/// reason: what is asked and what was said travel from the same source, so
/// equality is what says "the compositor already has this" without a COM call
/// sixty times a second.
pub(crate) fn placement_owed(
    wanted: WebPresence,
    told: Option<WebPresence>,
) -> Option<WebPresence> {
    (told != Some(wanted)).then_some(wanted)
}

/// **The rasterization scale a page is owed**, or `None` when the engine is
/// already holding it.
///
/// `wanted` is what this seat's engine should hold — the window's device scale
/// factor, or for a PDF the whole number above it ([`raster_scale`]) — and
/// `told` is what this seat's controller has been told, `None` meaning
/// nothing yet — which is the state a controller is born in and the state a rebuilt one comes back in. So a page
/// born on a 1.5 display is owed 1.5 at birth rather than left on whatever the
/// engine defaults to, and a window carried to a 2.0 display owes every page it
/// holds the new number exactly once.
///
/// Compared the way this program compares scale factors everywhere else
/// (`bt_app::scale_factors_match`): both sides are the same `f64` travelling
/// from the same source, so an epsilon is what says "this is the number I
/// already sent" without a redundant COM call sixty times a second.
pub(crate) fn rasterization_owed(wanted: f64, told: Option<f64>) -> Option<f64> {
    match told {
        Some(told) if (told - wanted).abs() <= f64::EPSILON => None,
        _ => Some(wanted),
    }
}

/// **What kind of document a seat's page is**, as far as what the engine is
/// told about pixels is concerned (T-PDF-TEXT-RENDERING, 2026-10-21).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum WebDocument {
    /// Anything the engine lays out itself: HTML, an image, a text file, the
    /// seat's own blank page.
    Page,
    /// A PDF, drawn by the engine's own PDF viewer.
    Pdf,
}

/// **The document an address commits to**: what the server said it is, when it
/// said ([`WebEvent::DocumentServed`]); otherwise a PDF when the file the address
/// names ends in `.pdf` (any case), a page otherwise (T-PDF-CONTENT-TYPE).
///
/// **The served media type decides both ways.** A server's `/download?id=7`
/// answered `application/pdf` is a PDF, and an HTML page answered at an address
/// ending in `.pdf` is a page — the bytes on the glass are what the engine was
/// sent, and the address is only a name for them. Its essence is read, the part
/// before any `;` parameter, trimmed, in any case.
///
/// The address is the answer only when no type is known: a local file (the
/// engine's file responses are not relied on, and a local `.pdf` previewed always
/// names its file), a page restored from history without a response, a server
/// that sent no `Content-Type` or an empty one — Chromium reads an empty type as
/// none and sniffs the body, so a `.pdf` sent that way still opens in its viewer.
/// A local address is read through
/// [`crate::webnav::LocalFileUrl`], the one parser of those, so a percent-escaped
/// name is judged by the name it decodes to; any other address by the last
/// segment of its path, with its query and fragment cut away.
pub(crate) fn web_document(uri: &str, served: Option<&str>) -> WebDocument {
    let pdf = |extension: &str| extension.eq_ignore_ascii_case("pdf");
    if let Some(served) = served {
        let essence = served.split(';').next().unwrap_or(served).trim();
        if !essence.is_empty() {
            return if essence.eq_ignore_ascii_case("application/pdf") {
                WebDocument::Pdf
            } else {
                WebDocument::Page
            };
        }
    }
    let is_pdf = match crate::webnav::LocalFileUrl::parse(uri) {
        Some(local) => local
            .path()
            .extension()
            .and_then(|extension| extension.to_str())
            .is_some_and(pdf),
        None => {
            let path = &uri[..uri.find(['?', '#']).unwrap_or(uri.len())];
            let name = path.rsplit('/').next().unwrap_or(path);
            name.rsplit_once('.')
                .is_some_and(|(stem, extension)| !stem.is_empty() && pdf(extension))
        }
    };
    if is_pdf {
        WebDocument::Pdf
    } else {
        WebDocument::Page
    }
}

/// **The rasterization scale a seat's engine is told**: the window's device
/// scale, except that a PDF on a fractional display is told the whole number
/// above it (T-PDF-TEXT-RENDERING, 2026-10-21).
///
/// Measured on the owner's machines: WebView2's PDF viewer — the same one Edge
/// uses — draws its page stretched sideways by about 200:199 with
/// nearest-neighbour sampling whenever the device scale is fractional. Two
/// neighbouring columns of the page come out identical every 200 device pixels,
/// which reads as letters of uneven weight and words with gaps in them. Folio's
/// pane at 150 % showed it, standalone Edge moved to the same 150 % display
/// showed it, the same Edge window at 200 % did not, and an HTML page in the
/// same pane at 150 % did not. So a PDF seat is handed an integer scale and the
/// viewer lays itself out as it does at 200 %: in a CSS viewport narrower by the
/// ratio of the two scales (a quarter at 150 %), its controls drawn that much
/// larger. How large the page is drawn in that viewport is the viewer's own
/// choice.
///
/// Every other document keeps the window's number: an HTML page laid out at
/// 2.0 on a 1.5 display would be a page drawn a third larger than its author
/// and the person's own zoom asked for.
pub(crate) fn raster_scale(window_scale: f64, document: WebDocument) -> f64 {
    match document {
        WebDocument::Pdf => window_scale.ceil(),
        WebDocument::Page => window_scale,
    }
}

impl WebPresence {
    /// The rectangle, when there is one on the glass.
    ///
    /// Read by the one caller that asks [`web_presence`] twice — once with
    /// nothing standing over the seat, to learn its *size*, and once honestly, to
    /// learn its *presence*. See [`WebSeat::apply_presence`] for why those are
    /// two questions.
    pub(crate) fn bounds(self) -> Option<WebBounds> {
        match self {
            Self::Shown(bounds) => Some(bounds),
            Self::Hidden => None,
        }
    }
}

impl WebBounds {
    /// The rectangle `bt_render::WindowRenderer::set_web_holes` is given, in the
    /// `[left, top, right, bottom]` every chrome rectangle in this program is
    /// spelled in.
    pub(crate) fn as_rect(self) -> [f32; 4] {
        [
            self.x as f32,
            self.y as f32,
            (self.x + self.width as i32) as f32,
            (self.y + self.height as i32) as f32,
        ]
    }
}

// ── The six failure cards, and where each one's reason comes from ──────────

/// What a web seat is showing instead of a page — or, for the one that stands
/// **over** a page, as well as it (§7.7 ④).
///
/// # One drawing, six rows, two placements
///
/// Every variant answers the same questions the card asks: a sentence, the
/// address it is about if it is about one, at most one line of fact, at most one
/// verb, and whether it takes the seat or stands on a scrim over it. There is no
/// second verb — 「一排按钮是程序把自己的判断交还给读者」 — and an address that
/// does not open has none at all (owner's ruling 2026-10-09): the row above it
/// already holds `⟳`, the field and `⧉`.
///
/// # Nothing here decides anything a machine already said
///
/// The reasons are not invented at the card. `RuntimeMissing` is the loader's
/// own answer (gate 7 proved the registry lies and the loader does not),
/// `EngineDidNotStart` is the environment or controller callback's own error
/// string, `DidNotLoad` is `NavigationCompleted`'s `WebErrorStatus`,
/// `RenderProcessGone` is `ProcessFailed` with the renderer's kind, `Blocked`
/// carries the [`Refusal`] the navigation gate produced, and `DownloadRefused`
/// is what is left when `webnav::address_bar` will not take a download's own
/// URL. The card spells them; it does not judge them.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum WebFault {
    /// There is no WebView2 runtime on this machine.
    RuntimeMissing {
        /// The call that failed and the code it failed with.
        detail: String,
    },
    /// **The runtime is there and the engine still would not come up** — the
    /// sixth card (user ruling 2026-08-25).
    ///
    /// §7.7 ④ named five states and this was not one of them, so for two slices
    /// it went to `stderr` and the seat showed a rectangle of ground colour: no
    /// mark, no sentence, no verb, and nothing on screen distinguishing "this
    /// window cannot start an engine" from "this pane is empty". §7.11 booked it
    /// twice — once as「第六张卡的那句话得有人裁」and once as the debt ⓑ under
    /// the ground-colour pane — and this is that sentence.
    ///
    /// **One card for one family**, and the family is *the engine did not come
    /// up*: `CreateCoreWebView2EnvironmentWithOptions` failing while the loader
    /// says a runtime is installed, the controller callback failing after the
    /// environment succeeded, and either of those failing again on the rebuild a
    /// lost rehost (`on_rehost_lost`) or a dead browser asks for. They are one
    /// card because they are one sentence to a reader and one action: there is
    /// no page, no address, and nothing to copy — the only thing left to do is
    /// ask for the engine again.
    ///
    /// It is deliberately **not** `RuntimeMissing`: that card's verb sends
    /// somebody to Microsoft's download page, and sending them there to install
    /// what is already installed is the window blaming a machine that is fine.
    /// The loader — never the error string — is what tells the two apart.
    EngineDidNotStart {
        /// The call that failed and the code it failed with, in the SDK's own
        /// spelling, because the fact line exists to be copied into a bug
        /// report.
        detail: String,
    },
    /// A navigation never committed a document.
    DidNotLoad {
        /// The address that was asked for — the card names it, folded as the row folds it.
        url: String,
        /// `WebErrorStatus` in the SDK's own spelling.
        detail: String,
    },
    /// The renderer under this page exited.
    RenderProcessGone,
    /// **The engine on this machine could not be given the rules this window
    /// puts on a page, so a local file was not opened** (R2-16).
    ///
    /// Its own card and not [`Self::EngineDidNotStart`]: the engine *did*
    /// start, and a page from a server opens on it perfectly well. What it
    /// cannot do is hold a document off somebody's own disk to the rule that a
    /// document may read only its own folder, and the answer to that is to not
    /// open the document — said out loud, with the gate that is missing on the
    /// line under it, and with the one verb that could change the answer: a
    /// newer runtime.
    GuardsUnavailable {
        /// The gates the engine would not take, in the SDK's own spelling.
        detail: String,
    },
    /// A URL this seat was **handed** does not open in a preview.
    ///
    /// Handed, not clicked: a link inside a page is inert and says so in the
    /// foot (§7.1.5g ⑤), and this card is for the case where there is no page to
    /// say it over — a stale pin, a restored session, the command palette.
    Blocked { url: String, refusal: Refusal },
    /// A download was cancelled, and this is the card that says so and offers
    /// the one press that still gets the file.
    ///
    /// `target` is the download's own address when a plain link could replay it
    /// — see [`download_answer`] — and `None` when it names memory inside the
    /// page (`blob:`, `data:`) and therefore nothing anybody else can ask for.
    /// The address rides on the card rather than leaving with it, because a
    /// download is something the page started and a hand-off is something the
    /// reader does.
    DownloadRefused {
        file_name: String,
        target: Option<String>,
    },
}

/// The one thing a failure card's button does.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum WebFaultVerb {
    /// Open Microsoft's download page in the machine's browser.
    DownloadTheRuntime,
    /// Build the engine again from nothing (user ruling 2026-08-25).
    ///
    /// Not [`Self::Reload`]: there is no document to read again and no
    /// navigation to repeat — what failed is the environment or the controller,
    /// and asking the host to reload a page it never has would be a button that
    /// does nothing. This goes back to `CreateCoreWebView2Environment`.
    RestartTheEngine,
    /// Try the navigation again.
    Reload,
    /// Hand the **page** over, since the file could not be.
    OpenPageInBrowser,
    /// Hand the **download's own address** over, which is the press that
    /// replaces the hand-off a cancelled download used to make by itself
    /// (R1-16). One press, one address, and the address is the one the card is
    /// showing.
    OpenDownloadInBrowser(String),
}

/// Where Microsoft publishes the runtime, and the only address this product
/// hands out that is not one somebody asked for.
///
/// A constant rather than a search: the card's verb promises a specific page,
/// and a query typed into whatever engine is configured is not that page.
pub(crate) const RUNTIME_DOWNLOAD_PAGE: &str =
    "https://developer.microsoft.com/microsoft-edge/webview2/";

impl WebFault {
    /// The one sentence.
    pub(crate) fn say(&self) -> String {
        match self {
            Self::RuntimeMissing { .. } => crate::i18n::Text::WebFailRuntimeSay.text().to_owned(),
            Self::EngineDidNotStart { .. } => crate::i18n::Text::WebFailEngineSay.text().to_owned(),
            // **One headline for an address that does not open, whoever said no** (owner's ruling
            // 2026-10-09): the network and the policy are told apart by the fact line under it.
            Self::DidNotLoad { .. } | Self::Blocked { .. } => {
                crate::i18n::Text::WebFailCannotOpen.text().to_owned()
            }
            Self::RenderProcessGone => crate::i18n::Text::WebFailCrashSay.text().to_owned(),
            Self::GuardsUnavailable { .. } => crate::i18n::Text::WebFailGuardsSay.text().to_owned(),
            Self::DownloadRefused { .. } => crate::i18n::Text::WebFailDownloadSay.text().to_owned(),
        }
    }

    /// **The address the card names** (owner's ruling 2026-10-09): the one that did not load or
    /// was refused, drawn under the headline in the fact face and folded as the address row
    /// folds it. `None` for the cards that are not about an address.
    pub(crate) fn address(&self) -> Option<&str> {
        match self {
            Self::DidNotLoad { url, .. } | Self::Blocked { url, .. } => Some(url.as_str()),
            Self::RuntimeMissing { .. }
            | Self::EngineDidNotStart { .. }
            | Self::RenderProcessGone
            | Self::GuardsUnavailable { .. }
            | Self::DownloadRefused { .. } => None,
        }
    }

    /// The one line of fact under it, or nothing when there is no fact worth
    /// quoting into a bug report.
    ///
    /// A refused address's fact is **why**, said from the [`Refusal`] the door gave: a scheme
    /// refused for what it is names that scheme, read with `webnav::scheme_of` and nothing else
    /// (§7.8 ③: 「不另起第二种解析」); every other refusal — a password in the address, no host,
    /// a network path — gets the sentence that names no scheme, because the scheme is not why.
    pub(crate) fn detail(&self) -> Option<String> {
        match self {
            Self::RuntimeMissing { detail }
            | Self::EngineDidNotStart { detail }
            | Self::GuardsUnavailable { detail }
            | Self::DidNotLoad { detail, .. } => (!detail.is_empty()).then(|| detail.clone()),
            // The crash has none, and that is the mock-up's own answer: there is
            // no code a renderer's exit hands over that a reader could act on.
            Self::RenderProcessGone => None,
            Self::Blocked { url, refusal } => Some(refusal_sentence(url, *refusal)),
            Self::DownloadRefused { file_name, .. } => {
                (!file_name.is_empty()).then(|| file_name.clone())
            }
        }
    }

    /// The word on the button, or `None` for a card that has none.
    ///
    /// **An address that does not open has no button** (owner's ruling 2026-10-09): `⟳` and the
    /// address field stand right above the card, and the row's `⧉` copies the address.
    pub(crate) fn verb_text(&self) -> Option<crate::i18n::Text> {
        Some(match self {
            // The same verb as the missing runtime's, because it is the same
            // press for the same reason: what is wrong is the build of the
            // engine on this machine, and Microsoft's page is where a newer one
            // comes from.
            Self::RuntimeMissing { .. } | Self::GuardsUnavailable { .. } => {
                crate::i18n::Text::WebFailRuntimeVerb
            }
            Self::EngineDidNotStart { .. } => crate::i18n::Text::WebFailEngineVerb,
            Self::RenderProcessGone => crate::i18n::Text::PreviewWebReload,
            Self::DidNotLoad { .. } | Self::Blocked { .. } => return None,
            Self::DownloadRefused {
                target: Some(_), ..
            } => crate::i18n::Text::WebFailDownloadOpenVerb,
            Self::DownloadRefused { target: None, .. } => crate::i18n::Text::WebFailDownloadVerb,
        })
    }

    /// What pressing it does, or `None` for a card with no button.
    pub(crate) fn verb(&self) -> Option<WebFaultVerb> {
        Some(match self {
            Self::RuntimeMissing { .. } | Self::GuardsUnavailable { .. } => {
                WebFaultVerb::DownloadTheRuntime
            }
            Self::EngineDidNotStart { .. } => WebFaultVerb::RestartTheEngine,
            Self::RenderProcessGone => WebFaultVerb::Reload,
            Self::DidNotLoad { .. } | Self::Blocked { .. } => return None,
            Self::DownloadRefused {
                target: Some(target),
                ..
            } => WebFaultVerb::OpenDownloadInBrowser(target.clone()),
            Self::DownloadRefused { target: None, .. } => WebFaultVerb::OpenPageInBrowser,
        })
    }

    /// The address a refused navigation was aimed at, when that is what this
    /// card is about.
    ///
    /// The head's name cell reads it when there is nothing else to put there: a
    /// seat whose one navigation was refused has no document title and no
    /// committed URL, and a blank cell over a card that names the address in
    /// full would be the head saying less than the body under it.
    pub(crate) fn refused_address(&self) -> Option<String> {
        match self {
            Self::Blocked { url, .. } => Some(url.clone()),
            _ => None,
        }
    }

    /// Whether this card stands on a scrim **over a page that is still there**,
    /// rather than being the whole of what the seat holds.
    ///
    /// One variant answers `true` and the ruling says why: what was cancelled is
    /// the download, and the page that asked for it is still standing and still
    /// scrolled where the reader left it — blanking it would throw away more
    /// than the failure did. The other five have nothing behind them to keep;
    /// take one of those away and what is left is the black hole a hidden
    /// WebView leaves (`w0-evidence.md` §2⑨), which is why they have no Escape.
    pub(crate) fn stands_over_the_page(&self) -> bool {
        matches!(self, Self::DownloadRefused { .. })
    }
}

/// **Why an address does not open in a preview, in one sentence** — the blocked card's fact
/// line (owner's ruling 2026-10-09), derived from the [`Refusal`] the door gave. Text that is not
/// an address — a host that does not parse, no host, a control character — is said to be
/// invalid, never blocked (F-SWEEP-2-048: the words say what is true).
fn refusal_sentence(url: &str, refusal: Refusal) -> String {
    if refusal.is_malformed() {
        return crate::i18n::Text::WebFailAddressInvalidSay
            .text()
            .to_owned();
    }
    let refused_for_its_scheme = matches!(
        refusal,
        Refusal::ScriptOrInlineScheme
            | Refusal::FileScheme
            | Refusal::BrowserInternalScheme
            | Refusal::ExternalScheme
    );
    match crate::webnav::scheme_of(url).filter(|_| refused_for_its_scheme) {
        Some(scheme) => crate::i18n::web_fail_blocked_scheme(&scheme),
        None => crate::i18n::Text::WebFailBlockedSay.text().to_owned(),
    }
}

/// `COREWEBVIEW2_WEB_ERROR_STATUS`, in the SDK's own spelling.
///
/// The names and not an invented sentence: the fact line under a card exists so
/// that it can be copied into a bug report, and the string somebody searching
/// for that failure will find is the one the API uses. The mock-up writes
/// `ERR_CONNECTION_REFUSED` in this slot, which is **Chromium's** vocabulary and
/// not this API's — a demo constant, not a ruling, and recorded as a mock-up
/// debt rather than transcribed into a lie.
fn web_error_status_name(status: i32) -> &'static str {
    match status {
        1 => "CertificateCommonNameIsIncorrect",
        2 => "CertificateExpired",
        3 => "ClientCertificateContainsErrors",
        4 => "CertificateRevoked",
        5 => "CertificateIsInvalid",
        6 => "ServerUnreachable",
        7 => "Timeout",
        8 => "ErrorHttpInvalidServerResponse",
        9 => "ConnectionAborted",
        10 => "ConnectionReset",
        11 => "Disconnected",
        12 => "CannotConnect",
        13 => "HostNameNotResolved",
        14 => "OperationCanceled",
        15 => "RedirectFailed",
        16 => "UnexpectedError",
        17 => "ValidAuthenticationCredentialsRequired",
        18 => "ValidProxyAuthenticationRequired",
        _ => "Unknown",
    }
}

/// What a finished navigation leaves on the seat: a card, or nothing.
///
/// A pure function so that the distinctions it makes can be shot at without
/// an engine. A **refused** navigation completes with `IsSuccess == false`
/// exactly as a connection failure does, and the two mean opposite things: one
/// is the policy working and already has a card of its own, the other is the
/// network. Without this, every `· blocked` in the foot would also raise a
/// 「did not respond」 over the seat.
///
/// **And a server that answered is a page, not a failure** (T-WEB-404-SAYS-UNKNOWN,
/// ruling 2026-10-09). WebView2 completes a 404 or a 500 with `IsSuccess == false`
/// and `WebErrorStatus` `Unknown` and draws the page the server sent; a card over
/// it hid the server's own words behind "did not respond". With an HTTP status
/// present the pane shows that page, as every browser does — the card is for a
/// load that reached nothing.
pub(crate) fn load_fault(
    uri: &str,
    success: bool,
    status: i32,
    http_status: Option<u16>,
) -> Option<WebFault> {
    if page_arrived(success, http_status) || status == WEB_ERROR_OPERATION_CANCELED {
        return None;
    }
    Some(WebFault::DidNotLoad {
        url: uri.to_owned(),
        detail: web_error_status_name(status).to_owned(),
    })
}

/// **Whether a finished navigation put a page on the seat**: the engine said so,
/// or a server answered it with a status of its own (T-WEB-404-SAYS-UNKNOWN).
pub(crate) fn page_arrived(success: bool, http_status: Option<u16>) -> bool {
    success || http_status.is_some()
}

/// What to do about a download the engine has already been told to cancel.
///
/// 方案 §0: 「取消并外开可重放的 GET URL,不可重放者提示无法下载」. **What
/// 「可重放」 means is not guessed at** — it is the address bar's own answer,
/// because a `blob:` or a `data:` URL names memory inside a page rather than a
/// request anybody else can make, and those are exactly the ones that door
/// already refuses. One rule, one door, and no second opinion about what a plain
/// link can carry.
///
/// **What moved is when the address leaves** (R1-16). The replayable arm used
/// to hand its URL straight to the machine's real browser, and nobody had
/// pressed anything: a download is started by the *page*, at a moment the page
/// chooses, to an address the page chooses, and a seat that answers one by
/// launching the reader's browser is a seat a page can aim. So both arms are a
/// card now. The card is the same card and says the same sentence; what differs
/// is what its one button spends — the download's own address when there is one
/// to replay, and otherwise the page that asked, which is the only thing left
/// that still gets the file.
pub(crate) fn download_answer(uri: &str, file_name: &str) -> WebFault {
    WebFault::DownloadRefused {
        file_name: file_name
            .rsplit(['\\', '/'])
            .next()
            .unwrap_or_default()
            .to_owned(),
        target: match address_bar(uri) {
            Decision::Navigate(target) => Some(target),
            Decision::Search(_) | Decision::Refuse(_) => None,
        },
    }
}

/// The one status that is **not** a page that did not load.
///
/// A refused navigation completes with `IsSuccess == false` exactly as a
/// connection failure does, and the two mean opposite things: one is the policy
/// working and already has a card of its own, the other is the network. Without
/// this, every `· blocked` in the foot would also raise a 「did not respond」
/// over the seat.
const WEB_ERROR_OPERATION_CANCELED: i32 = 14;

// ── Where a non-address goes ───────────────────────────────────────────────

/// The three engines, as this build spells them.
///
/// Constants here and a *name* in `settings.json` (`bt_persist::SearchEngineV1`)
/// — see that type for why a template in a file is the one shape §3's URL policy
/// exists to refuse.
const fn search_prefix(engine: SearchEngineV1) -> &'static str {
    match engine {
        SearchEngineV1::DuckDuckGo => "https://duckduckgo.com/?q=",
        SearchEngineV1::Bing => "https://www.bing.com/search?q=",
        SearchEngineV1::Google => "https://www.google.com/search?q=",
    }
}

/// Where the address field sends something that is not an address (§7.7 ②,
/// 方案 §0's five extras).
///
/// **Form encoding, because a query string is a form.** Everything outside the
/// unreserved set is percent-encoded and a space becomes `+`, which is what
/// every search box on the web has sent since forms existed — and it is what
/// keeps `c++ std::string` and `a&b=c` from arriving as three parameters and a
/// syntax error. The `+` a person typed is `%2B` for the same reason.
///
/// The composed URL is **not** trusted for being composed here: `WebSeat::go_to`
/// puts it through `webnav::address_bar` exactly as it puts a typed one, which
/// is the whole of 「钉不是授权」 said about a string this build built itself.
pub(crate) fn search_url(engine: SearchEngineV1, query: &str) -> String {
    let mut url = String::from(search_prefix(engine));
    for byte in query.as_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                url.push(*byte as char);
            }
            b' ' => url.push('+'),
            other => {
                use std::fmt::Write as _;
                let _ = write!(url, "%{other:02X}");
            }
        }
    }
    url
}

// ── The address field's one judgement ──────────────────────────────────────

/// **What the address field would do with what is in it** — read once by the
/// commit and once by the colour (user report 2026-08-25).
///
/// The two used to be two spellings of "ask `webnav::address_bar`", which was
/// fine for as long as everything an address field could hold was an address.
/// §7.8 ⑩′ then ruled that a local page is shown — and therefore typed — as a
/// path, and a path is the one thing that door cannot see: `D:\x` splits as the
/// unknown scheme `d`, and minting it into the `file:` URL it names walks
/// straight into `Refusal::FileScheme`, which that door gives to every `file:`
/// string and always will (§7.10 ③). So the field reddened over the very
/// spelling this window had just seeded it with, and Enter over it did nothing:
/// one wrong answer, given twice, because there was only ever one rule and it
/// was the wrong one for this arm.
///
/// The fix is the arm and not the door. A typed path takes the lane the files
/// column takes — `path_names_a_page` says it is a page, and the mint is made
/// from the **disk** at the moment of the commit — and everything else takes the
/// address door exactly as before.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum AddressVerdict {
    /// Nothing has been typed. Not an address, and not an error either — an
    /// empty box is a draft nobody finished (§7.7 ⑨).
    Draft,
    /// A local page, spelled the way this window shows one.
    ///
    /// **The disk has not been asked yet**, deliberately: this verdict is
    /// recomputed on every keystroke to colour the field, and a `canonicalize`
    /// on that path would put a syscall — on a mapped network drive, a blocking
    /// one — between a key going down and the frame that shows it. What is
    /// answered here is the string question, which is the whole of what a red
    /// line is about; whether the file is *there* is answered by the commit, and
    /// a path that names nothing presses to nothing, which is the answer §7.10 ③
    /// already gives for a row naming a file that has moved.
    LocalPage(PathBuf),
    /// **A local file that is not a page**, spelled as a path on this machine
    /// (M-SWEEP-048, ruling 2026-10-09) — absolute, under `~`, or relative to
    /// the folder of the local page this seat shows.
    ///
    /// It opens the way a file dropped on this pane does: as a document preview
    /// on this pane, never handed to the engine as a page. The disk is asked at
    /// the commit, for [`Self::LocalPage`]'s reason.
    Document(PathBuf),
    /// An address the door takes, or the search a phrase was composed into.
    Address(String),
    /// The door said no, and the field says so where the typing is.
    Refuse,
}

/// **What a commit of the address field did** — [`WebSeat::go_to`]'s answer.
#[derive(Debug)]
pub(crate) enum AddressCommit {
    /// The seat was asked to go somewhere: these are the outcomes the state
    /// machine had to say about starting it.
    Taken(Vec<WebOutcome>),
    /// A local file that is not a page, and it is there: the window opens it
    /// on this seat's surface through the document door, which is a window's
    /// verb and not a seat's.
    Document(PathBuf),
    /// Not taken, and the page does not move. `Some` is the sentence the field
    /// says; `None` is a refusal the field's own colour already says.
    Refused(Option<AddressRefusal>),
}

/// **A refusal only the commit can know**, said in the field at its end
/// (M-SWEEP-048) — the colour is computed on every keystroke and never asks
/// the disk, so what the disk said at Enter is said in words.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum AddressRefusal {
    /// The path names no file on this machine.
    NoSuchFile,
}

impl AddressRefusal {
    /// The sentence, in the reader's language.
    pub(crate) fn text(self) -> &'static str {
        match self {
            Self::NoSuchFile => crate::i18n::Text::WebAddressNoSuchFile.text(),
        }
    }
}

/// What the disk says about a local path an address commit names — the half of
/// [`WebSeat::go_to`] that needs no engine.
#[derive(Debug, PartialEq)]
enum LocalCommit {
    /// A page, minted from the disk's own spelling of it.
    Page { mint: Mint, url: String },
    /// A file that is not a page, and it is there.
    Document(PathBuf),
    /// Not taken; `Some` is what the field says.
    Refused(Option<AddressRefusal>),
}

/// **The one disk question an address commit asks, for a page and a document
/// alike** — and a file that is not there is said in the field (M-SWEEP-048)
/// rather than pressing to nothing.
///
/// A page then takes **the three steps every stored spelling of a local page
/// takes** (§7.10 ③): back to the disk, canonicalise, and mint from *that*. The
/// typed string contributed a name and no permission, exactly as a switcher row
/// does — and it goes out under a mint, because the engine's own gate refuses
/// `file:` to everything else. A document keeps the spelling typed and not the
/// disk's: the document door names what it opens from the path it is handed,
/// as it does for a file dropped on the pane.
fn commit_local(path: PathBuf, page: bool) -> LocalCommit {
    let Ok(canonical) = std::fs::canonicalize(&path) else {
        return LocalCommit::Refused(Some(AddressRefusal::NoSuchFile));
    };
    if !page {
        return LocalCommit::Document(path);
    }
    let Ok(mint) = Mint::file(&canonical) else {
        return LocalCommit::Refused(None);
    };
    let Some(url) = mint.target().map(ToOwned::to_owned) else {
        return LocalCommit::Refused(None);
    };
    LocalCommit::Page { mint, url }
}

/// **The folders a path typed into an address field can stand in** — the
/// account's home for a `~` spelling, and the folder of the local page the seat
/// shows for a `./` or `../` one, which is the frame a relative reference in
/// that page means as well.
///
/// Either may be absent: a seat showing a web page has no folder, and a
/// relative spelling there names nothing on this machine.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct LocalFrame<'a> {
    pub(crate) home: Option<&'a Path>,
    pub(crate) folder: Option<&'a Path>,
}

/// The judgement. [`WebSeat::go_to`] and [`WebSeat::would_go_to`] are its two
/// readers and it has no third.
///
/// **A path on this machine is judged before the address door** (M-SWEEP-048):
/// the door never takes a bare path (`D:` is a scheme to it, which
/// `webnav::a_local_file_is_shown_and_typed_as_a_path_and_loaded_as_a_uri`
/// pins), and a string that is a path here is a file's address, never a search
/// phrase — on a Mac `/Users/x/notes.md` was searched for, where the same
/// question on Windows was refused.
pub(crate) fn judge_address(
    input: &str,
    engine: SearchEngineV1,
    frame: LocalFrame<'_>,
) -> AddressVerdict {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return AddressVerdict::Draft;
    }
    if let Some(spelling) = crate::webnav::local_path_spelling(trimmed) {
        return match local_path_of(spelling, frame) {
            Some(path) if local_page(&path) => AddressVerdict::LocalPage(path),
            Some(path) => AddressVerdict::Document(path),
            None => AddressVerdict::Refuse,
        };
    }
    // **A non-address is a search, and the search is an address** (方案 §0). The
    // composed URL goes back through the same door a typed one does — this
    // build's own string gets no more trust than a person's, which is 「钉不是
    // 授权」 said about the one URL this window writes itself.
    match address_bar(trimmed) {
        Decision::Navigate(target) => AddressVerdict::Address(target),
        Decision::Search(query) => match address_bar(&search_url(engine, &query)) {
            Decision::Navigate(target) => AddressVerdict::Address(target),
            Decision::Search(_) | Decision::Refuse(_) => AddressVerdict::Refuse,
        },
        Decision::Refuse(_) => AddressVerdict::Refuse,
    }
}

/// The path a [`crate::webnav::LocalSpelling`] names in `frame`, its `.` and
/// `..` folded out the way a document's relative link is
/// ([`crate::preview::normalized`]) — `None` for a share, and for a spelling
/// whose folder this seat does not have.
fn local_path_of(spelling: crate::webnav::LocalSpelling, frame: LocalFrame<'_>) -> Option<PathBuf> {
    use crate::webnav::LocalSpelling;
    let path = match spelling {
        LocalSpelling::Absolute(path) => path,
        LocalSpelling::Home(rest) => frame.home?.join(rest),
        LocalSpelling::Relative(rest) => frame.folder?.join(rest),
        LocalSpelling::Network => return None,
    };
    Some(crate::preview::normalized(&path))
}

/// Whether this local path is a page.
///
/// Two questions and both of them are somebody else's: `webnav` owns "is this a
/// path this window could mint at all" (drive-absolute, no `..`, no network
/// path), and `preview` owns "is a file with this name a page". Neither is asked
/// again here, because a second copy of either is a build in which a name is a
/// page in one function and a document in another.
///
/// **`file:` URLs are deliberately not this.** A typed `file:` string is not a
/// spelling this window ever shows, and it is the string that may have been
/// edited into something else; it stays refused, which is what
/// `the_field_reddens_for_a_refusal_and_not_for_a_word` has always pinned.
fn local_page(path: &Path) -> bool {
    crate::webnav::file_url_of_local_path(&path.to_string_lossy()).is_some()
        && crate::preview::path_names_a_page(path)
}

// ── Zoom ───────────────────────────────────────────────────────────────────

/// The zoom ladder, as a browser has them: the rungs `Ctrl`+wheel steps
/// through, with `1.0` a rung so that the way back to unzoomed is a detent and
/// not an aim.
///
/// A ladder and not a multiplier, because a multiplier has no bottom and no top
/// and never lands on a round number — and because the two ends are where a
/// reader finds out that the gesture has stopped rather than gone unnoticed.
const ZOOM_LADDER: [f64; 15] = [
    0.25, 0.33, 0.50, 0.67, 0.75, 0.80, 0.90, 1.00, 1.10, 1.25, 1.50, 1.75, 2.00, 2.50, 3.00,
];

/// The rung above or below `factor`, or `factor` itself at the end of the
/// ladder.
///
/// Written as "which rung is this nearest, then step from there" so that a zoom
/// the page arrived at by some other route — a restored one, a rung that was
/// removed — still lands on the ladder rather than stepping off a value that is
/// not on it.
pub(crate) fn zoom_step(factor: f64, up: bool) -> f64 {
    let mut nearest = 0;
    for (index, rung) in ZOOM_LADDER.iter().enumerate() {
        if (rung - factor).abs() < (ZOOM_LADDER[nearest] - factor).abs() {
            nearest = index;
        }
    }
    let stepped = if up {
        (nearest + 1).min(ZOOM_LADDER.len() - 1)
    } else {
        nearest.saturating_sub(1)
    };
    ZOOM_LADDER[stepped]
}

// ── What the head, the foot and the cards read ─────────────────────────────

/// Everything about a page that this window draws, and nothing it does not.
///
/// **Every field arrives on an event.** None of them is polled, and the W1
/// report is explicit about why for the two that matter most: 「`CanGoBack` /
/// `CanGoForward` 事件驱动 ... 不要照抄小样的 420ms 假节拍」. A getter read on
/// the window's frame clock would be sampling values that settle on the
/// engine's.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) struct PageFacts {
    /// `DocumentTitleChanged`. Empty until a document says what it is called,
    /// which is what makes the head fall back to the address.
    pub(crate) title: String,
    /// `SourceChanged` — the committed address, including the ones the history
    /// API writes without completing a navigation.
    pub(crate) url: String,
    pub(crate) can_go_back: bool,
    pub(crate) can_go_forward: bool,
    /// Between `NavigationStarting` and `NavigationCompleted`. What turns the
    /// reload button into a stop.
    pub(crate) loading: bool,
    /// When the navigation in flight began — the phase the mark's own spinner is
    /// carried round on (§7.7 ②: 「导航在途时这一格自转」).
    ///
    /// An instant and not a counter, because the spin is a *rate* and the frames
    /// it is sampled on are whatever the loop happens to turn.
    pub(crate) loading_since: Option<Instant>,
    /// `StatusBarTextChanged` — where the pointer is pointing, resolved by the
    /// engine. Empty when it is over nothing.
    pub(crate) hover: String,
}

// `PageFacts::name` is **retired** (user ruling 2026-08-24). It answered "what
// the head's name cell shows" with "the title, and the address until there is
// one", and that fallback was the head being honest for exactly as long as the
// name cell *was* the address. The ruling gave the address a row of its own, so
// the two facts are now read separately by the two rows that are about them —
// `title` by the head, `url` by the rail — and a cell that fell back would be
// one pane printing one string twice.

// ── The driver ─────────────────────────────────────────────────────────────

/// How long anything waits for a browser process to say it is gone.
///
/// Ten seconds, which is the probe's own wait and the one the eight measured
/// shutdowns were read against: six answered in 271–390 ms, one in 6 588 ms and
/// one not at all (`w0p-evidence.md` §4.2). A number chosen under the slowest
/// one that *did* answer would turn that shutdown into a false deadline.
///
/// Read outside this module by [`crate::quit::PAGE_TEARDOWN_DEADLINE`], which is
/// the application's bound on the same wait and has to be **longer than this
/// one** or the seat's own backstop can never open (§7.35).
pub(crate) const BROWSER_EXIT_DEADLINE: Duration = Duration::from_secs(10);

/// How long a seat waits for the engine to answer that it exists.
///
/// **The question is asked of a real creation attempt, and it is asked with a
/// clock beside it** (§7.36). `CreateCoreWebView2EnvironmentWithOptions` answers
/// three ways: it fails where it stands (a machine with no runtime answers
/// `0x80070002` in under a millisecond — measured on the clean Win10 VM,
/// 2026-08-28), it calls back, or — measured, `w0p-evidence.md` §3.4 — it does
/// neither, forever. The third is the one that has no error to report, so the
/// clock is what reports it: an engine that has said nothing by here has not
/// started, and the seat says which of the two cards that is by asking the
/// loader, exactly as a failure that *did* speak does.
///
/// Ten seconds, the same number as [`BROWSER_EXIT_DEADLINE`] and for the same
/// reason: it has to sit well above the slowest start that is still a start. A
/// cold profile on the two gate-5 machines reached `first_text_present` in
/// 3.4 s and 6.0 s with the whole product's startup inside it; the engine's own
/// half is a fraction of that.
const ENGINE_START_DEADLINE: Duration = Duration::from_secs(10);

/// **How many times a seat rebuilds itself for a new browser build before it
/// says out loud that the browser did not come back.**
///
/// The rebuild is a repair, and a repair that has been tried three times
/// without the engine once coming up is not working. Bounding it here rather
/// than leaving it to [`ENGINE_START_DEADLINE`] is what makes the close-and-wait
/// cycle finite *by construction*: a deadline in another field bounds the wait
/// for one environment, and what this bounds is how many environments the same
/// runtime update is allowed to ask for.
///
/// Counted since the engine was last up and reset the moment a controller
/// answers, so an Evergreen update that is repaired in one pass costs nothing,
/// and three updates over a long session are three fresh budgets.
const REBUILDS_BEFORE_THE_CARD: u32 = 3;

/// How far apart two presses may land and still be one double click, in
/// physical pixels.
const DOUBLE_CLICK_SLOP: i32 = 6;

/// Which button a mouse event moves, and which way.
fn button_bit(event: bt_platform::WebMouseEvent) -> Option<(u32, bool)> {
    use bt_platform::WebMouseEvent as Event;
    use bt_platform::web_mouse_buttons as bit;
    Some(match event {
        Event::LeftDown | Event::LeftDoubleClick => (bit::LEFT, true),
        Event::LeftUp => (bit::LEFT, false),
        Event::RightDown => (bit::RIGHT, true),
        Event::RightUp => (bit::RIGHT, false),
        Event::MiddleDown => (bit::MIDDLE, true),
        Event::MiddleUp => (bit::MIDDLE, false),
        Event::XDown(1) => (bit::X1, true),
        Event::XUp(1) => (bit::X1, false),
        Event::XDown(_) => (bit::X2, true),
        Event::XUp(_) => (bit::X2, false),
        Event::Move | Event::Leave | Event::Wheel(_) | Event::HorizontalWheel(_) => return None,
    })
}

/// **The window's answer to a page that asked for a window of its own** (F-SWEEP-048, #27).
///
/// The engine has already been told the request is handled, so it opens nothing; this says what
/// happens instead.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum NewWindow {
    /// Open this address as a new web pane. It is the address bar's answer
    /// ([`address_bar`]) — the first of webnav's two doors — and the new page meets the second,
    /// `NavigationStarting`, when it loads.
    Open(String),
    /// Nothing opens, and this is the address the page asked for: the address bar's door refused
    /// it, or no gesture was behind the request.
    Refused(String),
}

/// **What a page's request for a new window becomes** — asked of the door a typed address is
/// asked of (`webnav`'s two-door rule: [`address_bar`] at ask time, `navigation_starting` at
/// load), so a link that opens elsewhere can reach exactly what a link that opens here can, and
/// nothing more: a `javascript:`, `data:`, `file:` or `about:` target is refused, and so is
/// `window.open()` with no address, which asks for `about:blank`.
///
/// **A request no gesture is behind is refused** — `docs/plans/web-preview/plan.md` §0's own
/// rule (a pop-up no user started is cancelled). `webnav`'s policy table has no gesture rule — it judges
/// addresses, and the same address is as admissible from a script as from a click — so the
/// gesture is the engine's own reading carried on the request (WebView2's `IsUserInitiated`;
/// WebKit asks only behind one, `javaScriptCanOpenWindowsAutomatically = NO`), asked first. It is
/// a reading of user activation, not a security boundary (`w0-evidence.md` §2): the boundary is
/// the address bar's door, which every request meets.
///
/// `Search` cannot come from an address the engine resolved — every one carries a scheme — and
/// is folded in with the refusal, as `Runtime::open_web_address_here` folds it.
pub(crate) fn new_window_verdict(uri: &str, user_initiated: bool) -> NewWindow {
    if !user_initiated {
        return NewWindow::Refused(uri.to_owned());
    }
    match address_bar(uri) {
        Decision::Navigate(url) => NewWindow::Open(url),
        Decision::Refuse(_) | Decision::Search(_) => NewWindow::Refused(uri.to_owned()),
    }
}

/// What the window has to do about something the engine said.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum WebOutcome {
    /// The window took a chord back from the page; run it.
    Run(Action),
    /// `Tab` walked off the end of the page's own controls.
    ///
    /// The Tab contract's second half: inside a page `Tab` is the page's, and at
    /// its edge the keyboard comes back to Folio. `forward` is which edge.
    FocusLeftThePage { forward: bool },
    /// The page wants a cursor. A Win32 `IDC_*` number.
    Cursor(u32),
    /// The page took (`true`) or lost (`false`) the keyboard.
    PageFocus(bool),
    /// **A top-level navigation actually loaded, and this seat's identity is now
    /// that URL** (W2 slice ③).
    ///
    /// Read straight off [`WebMachine::recoverable_url`] and not off the event,
    /// which is the whole point: `plan.md` §4 says only a
    /// `NavigationCompleted(IsSuccess)` writes that field, and `plan.md` §3 says
    /// the switcher's identity is the last successfully committed URL. Those are
    /// **one sentence**, so they are one field — the machine's — and this outcome
    /// is how the pool, the switcher, `session.json` and Recent read it. A second
    /// ledger kept beside it would be the two accounts disagreeing about which
    /// page a restart comes back to.
    ///
    /// Emitted only when the machine's answer actually changed, so a reload of
    /// the same address is not a new row.
    ///
    /// **It carries nothing**, and that is the point: the window asks
    /// [`WebSeat::identity`] for the URL, so the only string anybody reads is the
    /// machine's own field. An outcome that carried a copy would be a second
    /// account travelling beside the first, and the two would part company the
    /// first time one of them was dropped on the floor.
    Committed,
    /// The teardown is finished: the browser has let go and the seat may be
    /// forgotten.
    Gone,
    /// **The page asked for a window of its own** (F-SWEEP-048, #27): open the address as a new
    /// web pane, or say the refusal on this one — [`new_window_verdict`]'s answer.
    NewWindow(NewWindow),
    /// A navigation was refused, and this is where it wanted to go.
    ///
    /// Slice ④ draws this as the「导航被拦」card (`DESIGN.md` §7.7 ④). Until then
    /// it is said out loud on `stderr`, because the difference between "the
    /// policy stopped it" and "it went and came back" is not otherwise visible
    /// from outside the process — and one of those two is a security hole.
    Refused(String),
    /// Something the window should say out loud that **no card covers**.
    ///
    /// Slice ④ drew the five §7.7 ④ rules, and this is what is left over: an
    /// engine error in a state nobody has written a sentence for. It goes where
    /// `BT_DPI` goes and for the same reason — a fact with nowhere to be drawn
    /// is still a fact.
    Fault(String),
    /// The find session's tally, on its way to the search capsule.
    FindMatches { count: i32, active: i32 },
    /// **This seat's document started or stopped being audible** (user ruling
    /// 2026-08-27; `docs/DESIGN.md` §7.23 ⑩).
    ///
    /// **It carries nothing**, for [`Self::Committed`]'s reason exactly: the
    /// level is already on the seat ([`WebSeat::playing_audio`]) and the tab
    /// strip reads it from there, so an outcome carrying a copy would be a
    /// second account of one bit travelling beside the first. What this is for
    /// is the *repaint* — the strip is redrawn on change and not polled — and a
    /// change is the only thing that has to travel.
    PlayingAudioChanged,
    /// **A dialog this page asked for was turned away** (R1-21).
    ///
    /// It carries nothing, for [`Self::PlayingAudioChanged`]'s reason: the
    /// moment is already on the seat ([`WebSeat::dialog_said`]) and the foot
    /// reads it from there. What has to travel is the repaint — the band is
    /// drawn from what the seat last heard, and a page that is answered while
    /// nobody is moving the mouse would otherwise say nothing at all.
    DialogDismissed,
    /// **A `CapturePreview` came back** (W2 slice ⑥) — the encoded PNG, or
    /// `None` if the engine refused, together with the viewport size it is a
    /// picture of.
    ///
    /// The size rides along rather than being read at the far end because the
    /// seat may be re-sized between the ask and the answer, and a picture
    /// labelled with the wrong shape is a picture that will be drawn stretched
    /// and never noticed.
    Captured {
        png: Option<Vec<u8>>,
        source: Option<(u32, u32)>,
    },
    /// **What became of this seat's Blank browser** (0.5.0 tickets 6 and 20): its endpoint told or
    /// never coming, a download's outcome under rule A, or Folio's own connection lost. None of them
    /// carries a port: the window reads the endpoint through [`WebSeat::endpoint_for`] alone.
    BlankBrowser(bt_platform::BlankBrowserEvent),
    /// **A parked spare retired itself** (0.4.5 ticket 60, SW-1), and why. Only a seat under
    /// [`RecoveryPolicy::Parked`] says it; its owner writes one diagnostics line and lets it go.
    Retired(&'static str),
    /// **What this seat learned about a site's icon** (the favicon slice, `docs/DESIGN.md` §7.13,
    /// §7.7 ②).
    ///
    /// `site` and not a seat, because that is what the answer is *about*: the
    /// application's store is keyed by site so that a switcher row, a Recent row
    /// and a second window's pane can all be answered by one seat's engine
    /// having asked once. `None` means the site has no icon and whatever was
    /// filed under it should go.
    ///
    /// **The site is the one that was asked about, not the one the seat is on
    /// now.** A page that navigates away between the ask and the answer would
    /// otherwise file one server's drawing under another's name — and the answer
    /// is still a true fact about the server it was asked of, so it is kept
    /// rather than dropped.
    Favicon { site: String, png: Option<Vec<u8>> },
    /// **The first navigation an agent's pane was opened with finished** (0.5.0
    /// T-05-BROWSER-TOOLS; Codex's second review, P2-d): whether its page arrived — what an
    /// endpoint-free `browser_open` waiting on this seat is answered, and nothing else is.
    Opened { arrived: bool },
    /// **The first navigation an agent's pane was opened with failed in the engine** (Codex's
    /// fifth review, P1-d): the open is answered failed, with the engine's words.
    OpenFailed { detail: String },
    /// **A browser tool's script answered** (0.5.0 T-05-BROWSER-TOOLS), for its ask.
    PageTool {
        ask: u64,
        answer: Result<String, String>,
    },
    /// **A browser tool's picture came back** (0.5.0 T-05-BROWSER-TOOLS), for its ask.
    PagePicture { ask: u64, bytes: Option<Vec<u8>> },
    /// **The agent's navigation `ask` ended** (0.5.0 T-05-BROWSER-TOOLS): what its own
    /// navigation came to — never another's that ended around it.
    AgentNavigation { ask: u64, end: AgentNavigationEnd },
}

/// **What an agent's navigation came to** (0.5.0 T-05-BROWSER-TOOLS).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum AgentNavigationEnd {
    /// It completed: where the page is, and whether a page arrived.
    Loaded { uri: String, arrived: bool },
    /// A door refused it — the seat's own before the engine was asked, or the engine's gate at
    /// its start or at a redirect.
    Refused,
    /// Another navigation of the pane was issued before it could be.
    Superseded,
    /// The engine never tied it to a start of its own before its controller went: its caller asks
    /// again.
    Uncorrelated,
    /// Another navigation of the pane — the person's, from the address bar — was asked while it was
    /// on its way (Codex's fifth review, P2-a).
    Interrupted,
    /// The engine failed it — its call, its load or its rules — with the engine's words (Codex's
    /// fifth review, P1-d).
    Failed { error: String },
}

/// **The agent's navigation of this pane, from its ask to its end** (0.5.0 T-05-BROWSER-TOOLS):
/// the ask it answers, the address it was asked to, the number the host gave it once issued
/// (`bt_platform::WebHost::issued_navigations`), and whether a hop of a navigation was refused
/// while it was on its way — the word its failure is said in, on a platform whose gate names no
/// number at a redirect.
#[derive(Clone, Debug)]
struct AgentNavigation {
    ask: u64,
    target: String,
    issued: Option<u64>,
    refused_hop: bool,
    /// Whether the engine has tied it to a navigation of its own: at the call on a host that
    /// numbers there (WebKit's handle), at its first start on one that does not (WebView2).
    correlated: bool,
}

/// **A test's engine for the browser tools** (0.5.0 T-05-BROWSER-TOOLS): the address the page is
/// at, and each ask made of it — a script's request, or `None` for a picture — in order.
#[cfg(test)]
#[derive(Debug, Default)]
pub(crate) struct ScriptedPage {
    pub(crate) address: Option<String>,
    pub(crate) asked: Vec<(u64, Option<String>)>,
    /// The addresses the seat asked its engine to go to, in order: the `n`-th is navigation `n`.
    pub(crate) navigated: Vec<String>,
    /// What the engine's `Navigate` call fails with, when it does.
    pub(crate) fails_navigation: Option<String>,
}

/// Why the driver is waiting for a browser process to go.
///
/// The distinction matters because the two waits end in opposite things: one
/// ends a seat and the other starts it again.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum BrowserWait {
    /// The seat is closing.
    Teardown,
    /// Evergreen replaced the runtime under a running process, so a live
    /// browser was asked to go and a new environment cannot be built until it
    /// has: **a new environment over a folder the old browser still holds does
    /// not fail, it simply never calls back** (`w0p-evidence.md` §3.4).
    Rebuild,
}

/// **Where a web seat lives**: the window that owns it, and the key of the
/// visual inside that window's tree that its page composes into.
///
/// The two travel together because they are one fact. The window's compositor
/// holds one visual per page since W2 slice ③, and a controller is pointed at
/// one of them for its whole life (`SetRootVisualTarget`) under one parent HWND
/// (`put_ParentWindow`). Keeping them as one value rather than two fields is
/// what makes "this seat's page composes into this seat's box, in this seat's
/// window" true by construction: the attach, the placement, the detach and the
/// controller the next rebuild asks for cannot name four different places.
///
/// # Why the key is a whole [`bt_platform::PageVisual`] and not a seat number
///
/// F1a wrote this field as a bare `seat: u64` because that was what the
/// compositor's table was keyed by. It is a **platform-layer address**, and its
/// job is to be the one name under which this page is reachable in the window it
/// is standing in — so the moment that table stopped being nameable by a seat
/// number, this had to stop being one too. A seat number is unique only inside
/// its tab (`seats::Seats::lone_seat` starts every torn-out tab at one), so an
/// address that carried only the seat could name two different pages of one
/// window, and the four operations above would then be *guaranteed* to disagree
/// rather than merely able to. The tab travels with it for that reason and no
/// other: nothing here reads it, and everything here is filed under it.
///
/// **The window is sealed in it**: the window's handle is the native backend's own, handed over by
/// its `WindowHost::page_address` door, and only the engine here reads it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct SeatAddress {
    pub(crate) page: bt_platform::PageVisual,
    window: bt_platform::NativeWindow,
}

impl SeatAddress {
    /// A page's place in the window the platform names by `window`.
    pub(crate) fn new(page: bt_platform::PageVisual, window: bt_platform::NativeWindow) -> Self {
        Self { page, window }
    }
}

/// How one [`WebSeat::rehost`] ended, in the caller's own vocabulary.
///
/// Four answers and not two, because a tear-out has to be told three different
/// things: that it may move its tab and the page went with it whole, that it may
/// move its tab and the page will come back rebuilt, and that it may **not**
/// move its tab at all.
/// **No caller in the tree yet, on purpose.** F1a is the spike and this narrow
/// contract; F1b is the App-level transfer transaction that presses it. The
/// convention is `git.rs`'s: an item a named later slice will call carries the
/// allow rather than being held out of the build until then, because the thing
/// the slice has to get right is the contract and the contract is what a test
/// can hold today.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum RehostReport {
    /// The live page moved: same document, same history, same heap, no
    /// navigation. The caller moves its tab.
    Moved,
    /// There was nothing to hand over — the seat is still coming up, is on its
    /// way out, or is already where it was asked to go. Its address is now the
    /// target's, so whatever it builds next builds there. The caller moves its
    /// tab.
    AddressOnly,
    /// **Nothing moved.** The page is still on the source window at the bounds
    /// it had, and the caller's tab stays where it is. The string is where the
    /// handoff refused.
    SourceKept(String),
    /// The handoff could not be undone, so the controller was closed. The
    /// address has moved and the seat is rebuilding at its last good URL **in
    /// the target window**; the page's in-document state is gone, and this
    /// answer says so rather than calling itself a move.
    Rebuilding(String),
}

impl RehostReport {
    /// What went wrong, for a caller that has nothing to undo and only has to
    /// say so.
    ///
    /// [`Self::Rebuilding`] is a failure that the seat is already recovering
    /// from and [`Self::SourceKept`] is one that left the page where it was;
    /// both are worth a line on `stderr` and neither is worth a branch at every
    /// call site. `Moved` and `AddressOnly` are the two ways nothing is owed.
    pub(crate) fn error(&self) -> Option<&str> {
        match self {
            Self::Moved | Self::AddressOnly => None,
            Self::SourceKept(error) | Self::Rebuilding(error) => Some(error),
        }
    }
}

/// One web seat: the state machine, the engine, and the mint they share.
pub(crate) struct WebSeat {
    /// Which window and which visual this page belongs to **right now** — the
    /// one thing [`WebSeat::rehost`] moves, and the one thing every rebuild
    /// reads.
    address: SeatAddress,
    /// **Which browser profile its pages are on, over which folder** (0.5.0 ticket
    /// 6): Folio's own for every seat this build opens; an agent's Blank profile is
    /// ticket 20's to ask for.
    environment: bt_platform::EnvironmentRequest,
    /// **Which browser pane this is, to the tools** (0.5.0 ticket 20; the session note §3.5): 128
    /// random bits the session registry issued once in this boot, never a seat number. Every seat
    /// has one, a person's included, so `browser_list` names each pane of a tab.
    pane: BrowserPaneId,
    /// **Who opened this pane through the tools** (ticket 20): set once, by
    /// [`Self::open_for_agent`], and only ever taken away — by a profile move
    /// ([`Self::move_to_profile`]) or by its run's end ([`Self::release_from_its_opener`]). The
    /// one reader of the endpoint compares it ([`Self::endpoint_for`]); `rehost` moves the seat
    /// whole, so a tab or window move keeps it.
    opener: Option<BrowserOpener>,
    /// **Whether an agent opened this pane**, kept when its opener is taken away: such a page is
    /// never saved in the session's layout nor put in the tab's switcher (the coordinator's
    /// ruling 9 on ticket 20).
    opened_by_an_agent: bool,
    /// **Which document the page is on, counted** (0.5.0 T-05-BROWSER-TOOLS): raised each time a
    /// navigation completes and each time the page leaves its controller, so a browser tool's read
    /// names the document it read and an act on it is refused once another is there.
    document_stamp: u64,
    /// **Which controller the page is on, counted** (0.5.0 T-05-BROWSER-TOOLS, the rework): raised
    /// each time the page leaves its controller, whose asks are then answered by nobody — so a
    /// browser tool still waiting on one is answered by the tools' own turn.
    controller_stamp: u64,
    /// **The agent's navigation on its way** (0.5.0 T-05-BROWSER-TOOLS, the rework).
    agent_navigation: Option<AgentNavigation>,
    /// **The navigation an agent's pane is opened with, until it ends** (0.5.0
    /// T-05-BROWSER-TOOLS, rework 2): `Some(None)` until the seat issues its first navigation,
    /// then the number the host gave it; `None` once it ended, or for a pane no agent opened.
    opening: Option<Option<u64>>,
    /// **A test's engine for the browser tools** (0.5.0 T-05-BROWSER-TOOLS): the address it says
    /// and the asks it was made, answered by the test through [`Self::digest`]'s own road.
    #[cfg(test)]
    scripted: Option<Rc<RefCell<ScriptedPage>>>,
    /// **Whether the pane's own navigations are judged as an agent's browser's** — shared with
    /// its navigation gate ([`pane_navigation_verdict`]): set while [`Self::opener`] stands, and
    /// cleared with it ([`Self::lose_its_opener`]), so a pane handed to the person — by a move to
    /// another profile or its run's end — is back under the person's Blank rule on the very page
    /// it rests on (Codex's part-2 r2 review, guest (a)).
    agents_browsing: Rc<std::cell::Cell<bool>>,
    machine: WebMachine,
    host: WebHost,
    /// What this pane asked for. Shared with the navigation gate, which runs
    /// inside a COM callback and cannot reach `self`.
    mint: Rc<RefCell<Mint>>,
    /// The chords the window takes back, and what each one runs.
    claims: Vec<ClaimedChord>,
    /// **Which of the seat's guarantees this controller carries** (R2-16).
    ///
    /// Written by every `install` and read by [`WebSeat::issue`], which is the
    /// one place a local file is opened. `WebGuards::none` until an install has
    /// answered, so a seat that has never had a controller refuses a file
    /// rather than assuming one.
    guards: bt_platform::WebGuards,
    /// **When this page last had a dialog turned away** (R1-21), for the one
    /// line the foot flashes about it. The same shape and the same clock as
    /// [`WebSeat::zoom_said`], because it is the same band saying a different
    /// thing.
    dialog_said: Option<Instant>,
    /// What is waiting on a browser, and until when.
    waiting: Option<(BrowserWait, Instant)>,
    /// **How many environments this runtime update has already asked for**, and
    /// therefore how much of [`REBUILDS_BEFORE_THE_CARD`] is left.
    ///
    /// Counted where the new environment is asked for and set back to zero the
    /// moment a controller answers, which is the one event that means the
    /// rebuild worked. A seat whose budget runs out stops rebuilding and wears
    /// the card the rest of the engine's failures wear — see
    /// [`WebSeat::may_rebuild_for_a_new_version`].
    rebuilds_for_a_new_version: u32,
    /// When the engine this seat has asked for stops being allowed to say
    /// nothing — see [`ENGINE_START_DEADLINE`].
    ///
    /// Set the moment an environment or a controller is asked for, cleared the
    /// moment either answers (**including when it answers with an error**: an
    /// error is an answer, and the card it draws is already standing). `None`
    /// means nothing is owed: either the engine is up, or it has already told
    /// this seat it is not coming.
    engine_owes_an_answer: Option<Instant>,
    /// Where the window says the page belongs this frame.
    ///
    /// Recorded whether or not there is a controller to tell, because **the
    /// engine has to be given its size before it is given a URL**. The first
    /// run of this slice navigated first and sized a frame later: the page laid
    /// out against the controller's default zero-by-zero bounds, and what
    /// arrived on the glass was a document whose backgrounds had re-laid
    /// themselves to the real width while its text was still rastered for the
    /// size it loaded at — a page with bands and no words, unchanged by a click,
    /// and correct the instant the window was resized. So the wish is kept here
    /// from the moment the window has one, and [`WebSeat::apply_presence`] pays
    /// it the moment there is somebody to pay.
    wanted: WebPresence,
    /// What the engine has actually been told, so a frame that changed nothing
    /// issues no calls.
    presence: Option<WebPresence>,
    /// **Where the window's own chrome stands over this page** - the rectangles
    /// the compositor is told about, in window pixels (M4-3, DESIGN §13.38 ④).
    ///
    /// Empty is the ordinary case: a page with nothing drawn across it. The
    /// arm that reads it is macOS's, where the page is a real view in the
    /// window's hit-test order; the Windows arm drops it, because every press
    /// there arrives at Folio first.
    wanted_cover: Vec<[f32; 4]>,
    /// What the compositor has been told, so a frame that changed nothing issues
    /// no call - [`Self::placed`]'s discipline, for the other rectangle.
    told_cover: Option<Vec<[f32; 4]>>,
    /// **Where this seat's rectangle is and how big it is**, whether or not the
    /// page is on the glass — see [`WebSeat::apply_presence`] for why presence
    /// and rectangle are separate questions since W2 slice ③.
    ///
    /// **The origin joined the size on 2026-08-25** (the right-click menu in the
    /// window's corner). It is not the placement — that is the visual's, through
    /// [`WebSeat::stand_on_the_floor`] — it is what the engine needs in order to
    /// put its *own* windows, the context menu first among them, over the pane
    /// they belong to rather than over the window's top-left corner. See
    /// [`bt_platform::WebHost::set_bounds`].
    wanted_bounds: Option<WebBounds>,
    /// And what the engine has actually been told about it.
    bounded: Option<WebBounds>,
    /// **The device scale of the window this page stands in**, which is the
    /// page's `devicePixelRatio` and nothing else's.
    ///
    /// Kept beside the rectangle for the same reason the rectangle is kept: the
    /// window knows it before there is an engine to tell, and a controller born
    /// afterwards has to be told at birth rather than left on a default. It is
    /// the *window's* number — [`crate::Runtime::reconcile_authoritative_dpi`]
    /// settles it from Win32 and hands it down — because a composition-hosted
    /// controller has no window of its own to be told about a display through,
    /// and what it can watch instead, the parent this host lends it, it watches
    /// late (`bt_platform::WebHost::set_rasterization_scale`).
    scale: f64,
    /// And what the engine has actually been told about that — which, for a
    /// PDF on a fractional display, is not [`Self::scale`] but the whole number
    /// above it ([`raster_scale`]).
    ///
    /// Forgotten wherever the controller is, because this records what a
    /// *controller* was told and a new one has been told nothing.
    rastered: Option<f64>,
    /// **What kind of document this seat's page committed to** — read off the
    /// address each time a navigation commits ([`WebEvent::SourceChanged`]), and
    /// the one fact besides the window's scale that decides what the engine is
    /// told about pixels ([`raster_scale`]). A page, until a PDF commits.
    document: WebDocument,
    /// **What the server said the navigation in flight is** — the address its
    /// response answered and that response's `Content-Type`
    /// ([`WebEvent::DocumentServed`]; T-PDF-CONTENT-TYPE). Forgotten when a
    /// navigation goes ahead, and read by [`web_document`] only for a commit to
    /// the same address, so the document still on the glass is never judged by
    /// the response of the one replacing it.
    served: Option<(String, String)>,
    /// **What the compositor was last told about this page's pair** — its floor
    /// and, once there is one, its visual.
    ///
    /// The third cache of exactly the kind the two above are, and it exists for
    /// the same reason: since the first-open ruling of 2026-08-25 the placement
    /// is made on the pane's clock rather than on presence transitions, so it is
    /// asked every frame and must cost one comparison when nothing moved.
    ///
    /// **A presence and not a rectangle, since 2026-09-05 (§7.14d).** It used to
    /// hold `Option<WebBounds>`, which could say "standing at this rectangle"
    /// and "never placed" and had no way at all to say **"off the glass"** — so
    /// the hidden arm of [`WebSeat::stand_on_the_floor`] made no call, and a
    /// page that left the glass left its opaque floor standing at the last
    /// rectangle it had, over whatever page was underneath. Same three states as
    /// [`Self::presence`], for the same reason and read the same way.
    ///
    /// Cleared in the one place the pair itself changes — the page's visual
    /// joining the tree in [`WebSeat::step`]'s `InstallEvents` arm — because a
    /// visual that has just arrived has been placed nowhere, however well
    /// placed the floor beneath it already is.
    placed: Option<WebPresence>,
    /// Which buttons the page believes are down.
    ///
    /// Kept here and nowhere else because it is derived from the very events
    /// this seat forwards: a mask assembled at the call site would be a second
    /// account of the same presses, and the two would part company the first
    /// time a button came up over another window.
    buttons: u32,
    /// Every mouse event this seat was handed to forward, for a test to read which page heard
    /// what (T-POINTER-CAPTURE cut 6: which page hears the wheel under a held gesture).
    #[cfg(test)]
    pub(crate) heard: Vec<bt_platform::WebMouseEvent>,
    /// The last left press, for the double click the engine cannot infer.
    ///
    /// `SendMouseInput` has a `LEFT_BUTTON_DOUBLE_CLICK` kind and no way to
    /// derive it: a host that only ever sent `LEFT_BUTTON_DOWN` twice would give
    /// a page a `click` and never a `dblclick`, so selecting a word by
    /// double-clicking it would silently not work.
    last_left_press: Option<(Instant, (i32, i32))>,
    /// **What the host minted for this seat**, carried from the call that asked
    /// for the navigation to the moment the navigation is issued (W2 slice 5).
    ///
    /// It is *carried* rather than derived from the URL at the point of issue,
    /// and the difference is the whole of `webnav`'s 2: a mint is a note the
    /// host wrote about its own intention, and a rule that read `file:` off the
    /// front of a string and concluded "the host must have meant this" would
    /// turn that note back into a property of the string. The recovery machine
    /// is why it has to survive the request: a browser that crashes is rebuilt
    /// and re-navigated to `desired_url`, and that second navigation is as much
    /// the host's own as the first was.
    ///
    /// Last write wins, mirroring section 4's `desired_url`, because it is the
    /// same fact seen from the policy's side.
    minted: Mint,
    /// Everything the head, the foot and the cards read (slice ④).
    page: PageFacts,
    /// What the seat is showing instead of — or over — its page.
    fault: Option<WebFault>,
    /// The refusal the navigation gate produced, kept by the URL it was about.
    ///
    /// Shared with the gate for [`WebSeat::mint`]'s reason: the gate runs inside
    /// a COM callback and cannot reach `self`. It is written there and read here
    /// when `NavigationStarting` reports the cancel, which is what lets the
    /// 「导航被拦」 card name a reason **the door actually gave** rather than one
    /// re-derived afterwards from a mint that may have moved on.
    refusal: Rc<RefCell<Option<(String, Refusal)>>>,
    /// Whether a find session has actually been started on this page.
    ///
    /// `ICoreWebView2::Find` is not free to ask for: reaching the session at all
    /// makes the engine take the keyboard (measured, 2026-08-22 — see
    /// [`WebSeat::find`]), so a capsule opened with an empty query must not
    /// touch it, and a capsule closed without one must not either.
    finding: bool,
    /// The term the session that is running was started with, so that a second
    /// ask on the same term is a walk rather than a fresh search.
    found: String,
    /// **Whether a `CapturePreview` is out and unanswered** (W2 slice ⑥).
    ///
    /// One at a time, and the reason is the measurement: the ask costs the
    /// asking thread 0.115 ms and the answer takes 33–85 ms to come back, so a
    /// second ask made before the first landed would be a queue growing at the
    /// frame rate against a drain running at twelve a second. It is kept here
    /// and not in the store because the engine is what is busy.
    capturing: bool,
    /// **Which site a `GetFavicon` is out for**, and `None` when none is (the
    /// favicon slice).
    ///
    /// One ask at a time, for [`Self::capturing`]'s reason and one more: the
    /// engine re-reads the icon resource on every ask, so a second ask made
    /// before the first landed would be two fetches of one file. It holds the
    /// *site* rather than a flag because the answer has to be filed under the
    /// server it was asked of — see [`WebOutcome::Favicon`].
    fetching_favicon: Option<String>,
    /// **Whether the icon changed again while an ask was in flight.**
    ///
    /// A page can swap its icon twice inside one navigation — a shell that
    /// paints a placeholder and then the real thing does exactly that — and a
    /// build that only refused the second ask would leave the placeholder up for
    /// good. One bit and not a queue: what the caller wants is the *current*
    /// icon, so any number of changes during one flight collapse into one more
    /// ask when it lands.
    favicon_changed_again: bool,
    /// **Whether the document on this seat is making a sound** — the engine's
    /// own `IsDocumentPlayingAudio`, as of the last time it said so (user ruling
    /// 2026-08-27; §7.23 ⑩).
    ///
    /// Kept here rather than asked of the engine when the tab strip is drawn,
    /// for the reason every other field beside it is kept here: the strip is
    /// drawn on the frame's clock and a COM call per tab per frame would be a
    /// question asked sixty times a second whose answer changes twice a minute.
    /// The engine tells this window when it changes, which is exactly what
    /// `DocumentPlayingAudioChanged` is for.
    ///
    /// **False on a rebuilt browser, and that is right**: a controller that has
    /// just been born has said nothing, and a mark left standing from the
    /// previous one would be a speaker on a tab that is silent.
    playing_audio: bool,
    /// The magnification this seat last **moved** to, and when.
    ///
    /// A page's foot flashes it and then goes back to being the hover line
    /// ([`crate::runtime::preview::page_foot_flash`]). It lives on the seat rather than on the
    /// window because a zoom is a fact about one page: two panes side by side
    /// hold two engines at two magnifications, and one slot on the window would
    /// have the second one's notch confirming itself on the first one's foot.
    zoom_said: Option<(f64, Instant)>,
    /// **Whose recovery road this seat is on** (0.4.5 ticket 60) — see [`RecoveryPolicy`].
    policy: RecoveryPolicy,
    /// **The generation whose `about:blank` has landed**, if one has (SW-5). A spare is parked —
    /// fit for a page to take — only once its blank page has completed on the current generation,
    /// which is the state spike 59's 146 ms was measured from.
    landed_blank: Option<u64>,
    /// **The environment this seat's controller was asked for under** (SW-1, item 3) — the epoch
    /// the process's environment had at `CreateController`. The spare compares it with the
    /// process's own: another seat's rebuild forgets the environment, and a controller made over
    /// the old one cannot be handed to a page.
    made_under: Option<u64>,
    /// **What the seat's first navigation after adoption said**, kept for the next `drive`,
    /// because it is issued from [`Self::place`], which has no outcomes to hand back.
    owed: Vec<WebOutcome>,
    /// **The page this seat's two gates name in `BT_WEB_TRACE`** — a cell the gate closures read
    /// and [`Self::take_address`] writes, so a line written after a tear-out or an adoption names
    /// the pane the page is in, not the one it was made in (ticket 60).
    label: Rc<std::cell::Cell<bt_platform::PageVisual>>,
}

impl WebSeat {
    /// Open a web seat on this pane and start the engine towards `url`.
    ///
    /// `scale` is the window's device scale factor at this moment. It is taken
    /// here rather than read off a default because the first thing a controller
    /// does is lay a page out, and a page laid out at 2.0 on a 1.5 display is
    /// wrong from its first frame — see [`Self::scale`].
    pub(crate) fn open(
        address: SeatAddress,
        pane: BrowserPaneId,
        url: &str,
        minted: Mint,
        scale: f64,
        scheme: WebColorScheme,
        wake: Box<dyn Fn() + Send + Sync>,
    ) -> Result<(Self, Vec<WebOutcome>), String> {
        let folder = user_data_folder().ok_or_else(|| {
            String::from("this machine names no folder a web engine could be given")
        })?;
        Self::open_on(
            address,
            pane,
            None,
            bt_platform::EnvironmentRequest::own(folder),
            url,
            minted,
            (scale, scheme),
            wake,
        )
    }

    /// **Open an agent's Blank browser pane** (0.5.0 ticket 20, B1b): a seat like a person's
    /// page, on a Blank profile of its own whose browser carries a debugging endpoint, opened at
    /// the seat's own blank page under [`Mint::Blank`] and remembering `opener` — the caller the
    /// tool credential named, never an argument. The request is the one road that asks for an
    /// endpoint ([`crate::browser_profiles::agent_blank_request`]); the seat takes no focus here or
    /// anywhere on this road.
    pub(crate) fn open_for_agent(
        address: SeatAddress,
        pane: BrowserPaneId,
        opener: BrowserOpener,
        request: bt_platform::EnvironmentRequest,
        (scale, scheme): (f64, WebColorScheme),
        wake: Box<dyn Fn() + Send + Sync>,
    ) -> Result<(Self, Vec<WebOutcome>), String> {
        Self::open_on(
            address,
            pane,
            Some(opener),
            request,
            BLANK_PAGE,
            Mint::Blank,
            (scale, scheme),
            wake,
        )
    }

    /// [`Self::open`] and [`Self::open_for_agent`]'s one body: the seat, its gates, and the
    /// environment asked for.
    #[allow(clippy::too_many_arguments)]
    fn open_on(
        address: SeatAddress,
        pane: BrowserPaneId,
        opener: Option<BrowserOpener>,
        environment: bt_platform::EnvironmentRequest,
        url: &str,
        minted: Mint,
        (scale, scheme): (f64, WebColorScheme),
        wake: Box<dyn Fn() + Send + Sync>,
    ) -> Result<(Self, Vec<WebOutcome>), String> {
        let mint = Rc::new(RefCell::new(Mint::Nothing));
        let gate = Rc::clone(&mint);
        let agents_browsing = Rc::new(std::cell::Cell::new(opener.is_some()));
        let agents = Rc::clone(&agents_browsing);
        let request_gate = Rc::clone(&mint);
        let refusal = Rc::new(RefCell::new(None));
        let refusal_sink = Rc::clone(&refusal);
        let label = Rc::new(std::cell::Cell::new(address.page));
        let (gate_label, request_label) = (Rc::clone(&label), Rc::clone(&label));
        let host = WebHost::new(
            Box::new(move |candidate| {
                let decision = pane_navigation_verdict(candidate, &gate, agents.get());
                // **The one place the verdict exists** — the same sentence the
                // 「导航被拦」card is built from, said out loud for the trace as
                // well, because `NavigationStarting` reports *that* a navigation
                // was cancelled and never why, and a viewer's own second request
                // refused here looks from outside exactly like a file the engine
                // could not read.
                crate::web_trace::line(|| {
                    format!(
                        "navigation_starting {} uri={candidate} mint={} verdict={}",
                        crate::web_trace::seat(gate_label.get()),
                        crate::web_trace::mint(&gate.borrow()),
                        crate::web_trace::verdict(&decision),
                    )
                });
                match decision {
                    Decision::Navigate(target) if target == candidate => {
                        WebNavigationVerdict::Proceed
                    }
                    Decision::Navigate(target) => WebNavigationVerdict::CancelAndNavigateTo(target),
                    // A search cannot come out of this door — slice ② has a test
                    // that pins that — and a candidate that is not an address is
                    // not one this seat is going to.
                    //
                    // **The reason is written down where it was decided.** The
                    // 「导航被拦」card needs it, and the only place it exists is
                    // inside this closure: `NavigationStarting` reports that a
                    // navigation was cancelled and never why, and asking the
                    // door a second time afterwards would be asking it about a
                    // mint that may have moved on between the two questions.
                    Decision::Refuse(why) => {
                        *refusal_sink.borrow_mut() = Some((candidate.to_owned(), why));
                        WebNavigationVerdict::Cancel
                    }
                    Decision::Search(_) => WebNavigationVerdict::Cancel,
                }
            }),
            // **The third door, on the same mint** (R1-10). A frame and a
            // subresource are asked about by `webnav::resource_request`, which
            // is the same seat's rule said about what a document is built out
            // of rather than about where the seat goes. It travels out as a
            // trace line and nothing else: the request has already been refused
            // by the time anybody could act on it, and a card per missing
            // picture would be this window shouting about a page's own
            // contents.
            Box::new(move |candidate| {
                let decision = resource_request(candidate, &request_gate.borrow());
                let allowed = matches!(decision, Decision::Navigate(_));
                if !allowed {
                    crate::web_trace::line(|| {
                        format!(
                            "request_refused {} uri={candidate} mint={} verdict={}",
                            crate::web_trace::seat(request_label.get()),
                            crate::web_trace::mint(&request_gate.borrow()),
                            crate::web_trace::verdict(&decision),
                        )
                    });
                }
                if allowed {
                    bt_platform::WebRequestVerdict::Allow
                } else {
                    bt_platform::WebRequestVerdict::Refuse
                }
            }),
            wake,
        );
        let mut web = Self {
            address,
            environment,
            pane,
            opened_by_an_agent: opener.is_some(),
            opening: opener.is_some().then_some(None),
            agents_browsing,
            opener,
            document_stamp: 0,
            controller_stamp: 0,
            agent_navigation: None,
            #[cfg(test)]
            scripted: None,
            machine: WebMachine::new(),
            host,
            mint,
            claims: Vec::new(),
            guards: bt_platform::WebGuards::none(),
            dialog_said: None,
            waiting: None,
            rebuilds_for_a_new_version: 0,
            engine_owes_an_answer: None,
            wanted: WebPresence::Hidden,
            wanted_cover: Vec::new(),
            told_cover: None,
            presence: None,
            wanted_bounds: None,
            bounded: None,
            scale,
            rastered: None,
            document: WebDocument::Page,
            served: None,
            placed: None,
            buttons: bt_platform::web_mouse_buttons::NONE,
            #[cfg(test)]
            heard: Vec::new(),
            last_left_press: None,
            minted,
            page: PageFacts::default(),
            finding: false,
            found: String::new(),
            fault: None,
            refusal,
            capturing: false,
            fetching_favicon: None,
            favicon_changed_again: false,
            playing_audio: false,
            zoom_said: None,
            policy: RecoveryPolicy::Page,
            landed_blank: None,
            made_under: None,
            owed: Vec::new(),
            label,
        };
        // **The third door in its other spelling, said before the engine is
        // even asked for** (M4-2, `docs/DESIGN.md` §13.29).
        //
        // `resource_request` above is the door as a *question*, and an engine
        // that asks it per request needs nothing else. An engine that never
        // asks — WKWebView, which fetches a document's pictures, stylesheets
        // and scripts with no callback at all — takes the same rule as a list
        // of patterns compiled before the document loads, and this is where the
        // seat says what that list is. The mint it is said for is the one this
        // seat was opened on, which is the mint the first navigation will be
        // judged against; every later navigation says it again, on the way past
        // [`WebEffect::Navigate`], because the rule moves when the mint does.
        //
        // The host decides what to do with it. On Windows the answer is
        // nothing, and the door says so in one line.
        web.host.set_request_rules(&content_rules(&web.minted))?;
        // **And the colour scheme its pages prefer, said before the engine is asked for**
        // (0.4.4 ticket 09). There is no page to tell yet, so this is remembered by the host and
        // said in the install step that runs before the first navigation — the same step the
        // engine's other settings are said in.
        web.host.set_color_scheme(scheme)?;
        let effect = web.machine.request(url);
        debug_assert_eq!(effect, WebEffect::Ignore, "an engine that is not up yet");
        // **A refusal here is an answer, not a reason to have no seat** (§7.36).
        //
        // This used to be `?`, and on a machine with no runtime that one
        // character was the whole of gate 5's second red: the loader answers
        // `0x80070002` where it stands, `open` handed its caller an `Err`, the
        // caller printed a line nobody sees and inserted **nothing** — so the
        // pane it had already opened had no seat, and a card is something a seat
        // draws. Nothing was missing from the card; the thing that draws it was
        // never there. The failure belongs on the seat, which is where every
        // other way the engine can fail already puts it.
        let mut outcomes = Vec::new();
        web.start_environment(&mut outcomes);
        Ok((web, outcomes))
    }

    /// **Open the spare web controller's seat** (0.4.5 ticket 60): the pane's own [`Self::open`],
    /// on the spare's never-shown parent, towards the seat's own blank page, under
    /// [`RecoveryPolicy::Parked`]. Its gates, guards, recovery machine and install burst are the
    /// pane's, so a page that adopts it adopts nothing a pane would not have had.
    pub(crate) fn open_parked(
        page: bt_platform::PageVisual,
        pane: BrowserPaneId,
        parent: &bt_platform::SpareParent,
        scale: f64,
        scheme: WebColorScheme,
        wake: Box<dyn Fn() + Send + Sync>,
    ) -> Result<(Self, Vec<WebOutcome>), String> {
        let (mut seat, outcomes) = Self::open(
            SeatAddress::new(page, parent.window()),
            pane,
            BLANK_PAGE,
            Mint::Blank,
            scale,
            scheme,
            wake,
        )?;
        seat.policy = RecoveryPolicy::Parked;
        Ok((seat, outcomes))
    }

    /// **Whether this spare is still whole enough for a page to take** (SW-1 item 5, SW-5): still
    /// parked, its engine up with a controller, and its blank page landed on this generation.
    pub(crate) fn fit_for_adoption(&self) -> bool {
        self.policy == RecoveryPolicy::Parked
            && self.machine.state() == WebState::Ready
            && self.host.has_controller()
            && self.landed_on_blank()
    }

    /// Whether the seat's own `about:blank` has completed on its current generation.
    pub(crate) fn landed_on_blank(&self) -> bool {
        self.landed_blank == Some(self.machine.generation())
            && self.machine.state() == WebState::Ready
    }

    /// The environment epoch this seat's controller was asked for under.
    pub(crate) fn made_under(&self) -> Option<u64> {
        self.made_under
    }

    /// Whether this seat's engine has said anything nobody has read yet.
    pub(crate) fn has_events(&self) -> bool {
        self.host.has_events()
    }

    /// Whether a controller creation call nobody will adopt has still not answered.
    pub(crate) fn has_orphans(&self) -> bool {
        self.host.has_orphans()
    }

    /// **An orderly stop: close the controller now and wait for nothing** (SW-2). The engine's
    /// own `Close()` on the controller and on every orphan that has answered; the browser is left
    /// to exit behind the process.
    pub(crate) fn close_now(&mut self) {
        self.host.close();
    }

    /// **Stand the spare's page on its parent's tree** (SW-5): the parent's scale and a nonzero
    /// rectangle, but hidden in the engine as well as in the compositor. A parent HWND that is
    /// never shown does not hide WebView2's own top-level runtime window; controller visibility is
    /// the fact that keeps the parked page out of system hit testing.
    pub(crate) fn stand_parked(
        &mut self,
        compositor: &impl CompositorDoor,
        bounds: WebBounds,
    ) -> Result<(), String> {
        self.place(compositor, WebPresence::Hidden, Some(bounds), &[])?;
        // The commit is an owner-thread door; a refusal is this road's own `Err`.
        admitted::<doors::CompositorCommit, _>(|token| compositor.commit(token))
            .unwrap_or_else(|refused| Err(refused.to_string()))
    }

    /// **Enter the parked state, in the engine as well as in the model.**
    ///
    /// `presence = None` deliberately makes this a fresh `SetIsVisible(false)` even when the
    /// cache already says hidden. Parking is a lifecycle boundary, and the controller's readback
    /// — not that cache — is the fact the owner records and reports.
    pub(crate) fn park(&mut self, compositor: &impl CompositorDoor) -> Result<bool, String> {
        self.presence = None;
        self.place(compositor, WebPresence::Hidden, None, &[])?;
        admitted::<doors::CompositorCommit, _>(|token| compositor.commit(token))
            .unwrap_or_else(|refused| Err(refused.to_string()))?;
        self.parked_visibility()
    }

    /// **Before a handoff: the spare's own rectangle is not the page's** (SW-3, SW-5). Hidden,
    /// and with no bounds wanted, so nothing but the target window's own placement can size the
    /// page — and so release its address.
    pub(crate) fn park_for_handoff(&mut self) -> Result<bool, String> {
        self.wanted = WebPresence::Hidden;
        self.wanted_bounds = None;
        self.presence = None;
        self.apply_presence()?;
        self.parked_visibility()
    }

    /// Read the engine's answer after a parking hide. There is no spare on the non-Windows arms;
    /// keeping their answer here avoids pretending WKWebView has WebView2's controller property.
    fn parked_visibility(&self) -> Result<bool, String> {
        let visible = bt_platform::web_controller_visibility(&self.host)?.ok_or_else(|| {
            String::from("the spare web page has no controller whose visibility can be read")
        })?;
        if visible {
            return Err(String::from(
                "the spare web page's engine remained visible after it was parked",
            ));
        }
        Ok(visible)
    }

    /// **A page has this seat now** (SW-1): its recovery is a page's from here on.
    pub(crate) fn becomes_a_page(&mut self) {
        self.policy = RecoveryPolicy::Page;
    }

    /// **The adopted page's first address** (ticket 60) — [`WebMachine::adopt`] plus the
    /// compositor, as [`Self::go`] is `request` plus it. Navigated at once only when the seat
    /// already has bounds in its window; otherwise on the first bounds [`Self::place`] gives it.
    pub(crate) fn go_adopted(
        &mut self,
        url: &str,
        minted: Mint,
        compositor: &impl CompositorDoor,
    ) -> Vec<WebOutcome> {
        self.minted = minted;
        let effect = self.machine.adopt(url, self.bounded.is_some());
        let mut outcomes = Vec::new();
        self.apply(effect, compositor, &mut outcomes);
        outcomes
    }

    /// **Go somewhere on this seat** — the one door every later navigation takes
    /// (W2 slice ③).
    ///
    /// The switcher's row, a pin, a restored session and the address field slice
    /// ④ will grow all arrive here, and each of them is *a request*, not a
    /// permission: the URL still passes `webnav::address_bar` at the call site
    /// and `webnav::navigation_starting` inside the engine's own callback, which
    /// is the two-gate rule `plan.md` §3 states and `webnav`'s ① records at
    /// length. This method's own contract is narrower and is the recovery
    /// machine's: last write wins, and nothing is navigated until the events are
    /// installed.
    ///
    /// It answers the effect rather than acting on it, because acting needs the
    /// window's compositor and this type is asked from places that do not hold
    /// one — see [`WebSeat::go`], which is this plus that.
    pub(crate) fn go(
        &mut self,
        url: &str,
        minted: Mint,
        compositor: &impl CompositorDoor,
    ) -> Vec<WebOutcome> {
        self.minted = minted;
        let effect = self.machine.request(url);
        let mut outcomes = Vec::new();
        self.apply(effect, compositor, &mut outcomes);
        outcomes
    }

    /// **Try to build the engine again** — the sixth failure card's verb (user
    /// ruling 2026-08-25).
    ///
    /// [`WebMachine::restart`] is the sentence; this is that plus the compositor
    /// the effect needs, exactly as [`Self::go`] is `request` plus it and
    /// [`Self::reload`] is `reload` plus it.
    ///
    /// The card is **not** taken down here. What the press starts is an attempt,
    /// and an attempt that fails again in a hundred milliseconds would have
    /// flashed the seat back to ground colour and then to the same card; the
    /// card leaves where every other fact about this engine is decided — the
    /// controller callback in [`Self::digest`].
    pub(crate) fn restart_engine(&mut self, compositor: &impl CompositorDoor) -> Vec<WebOutcome> {
        let effect = self.machine.restart();
        let mut outcomes = Vec::new();
        self.apply(effect, compositor, &mut outcomes);
        outcomes
    }

    /// **The browser profile this seat's pages are on** (0.5.0 T-05-BROWSER-PROFILES).
    pub(crate) fn pane_profile(&self) -> crate::browser_profiles::PaneProfile {
        crate::browser_profiles::PaneProfile::of(&self.environment)
    }

    /// **A person's Blank comes back as a new Blank** (0.5.0 T-05-BROWSER-PROFILES): a Blank's
    /// environment is not made again in place — its lost browser starts its close, folder and all
    /// (ticket 6, `Invalidated::Closing`), and a runtime update's let-go starts the same close
    /// (Codex review of the branch, P2) — so the rebuild asks for a fresh one, under the same Blank
    /// root, while the old one's cleanup may still be running. An agent's Blank (it carries an
    /// endpoint, ticket 20) is the agent's to ask for again, and every other profile is made again
    /// over its own folder.
    fn a_fresh_blank_for_the_person(&mut self) {
        if !self.environment.profile().is_blank() || self.environment.endpoint() {
            return;
        }
        if let Ok(request) = self.the_persons_fresh_blank() {
            self.environment = request;
        }
    }

    /// **A fresh Blank of the person's beside this seat's**: a new id under the same Blank root,
    /// with no endpoint.
    fn the_persons_fresh_blank(&self) -> Result<bt_platform::EnvironmentRequest, String> {
        let root = self
            .environment
            .folder()
            .parent()
            .ok_or_else(|| String::from("the Blank's folder has no root above it"))?;
        bt_platform::EnvironmentRequest::blank(
            root,
            &crate::browser_profiles::mint_blank_id(),
            false,
        )
    }

    /// **Move this page to another browser profile** (0.5.0 T-05-BROWSER-PROFILES): the controller
    /// on the profile it was on is closed — which leaves that environment, so a Blank's browser
    /// and folder go with it (ticket 6) — and an environment of `request`'s profile is asked for
    /// ([`WebMachine::move_to_another_profile`]). Nothing while the seat closes, or waits for an
    /// old browser to go before a rebuild: the move would race that wait's own environment.
    ///
    /// **What a move keeps and what it does not** (Codex review of the branch, P2):
    ///
    /// - **The address** is kept: the new profile opens the page the seat was showing — the last
    ///   one that loaded, or the one still on its way — and the head goes on naming it.
    /// - **The history** starts again: the new profile's browser has none of the old one's, so
    ///   back and forward are off at once, not when the new controller first says so.
    /// - **The zoom** is the new controller's own, 100 %: a magnification is a controller's, and
    ///   the foot's flash of the old one goes.
    /// - **Everything else the old controller said** goes at once ([`Self::the_page_left_its_controller`]):
    ///   the title, the loading spinner, the hover line, a find session, the document kind,
    ///   a refused dialog's band, a fault's card, an icon or a capture asked for. What the old
    ///   controller still had queued, or says while it closes, is never read as the new one's —
    ///   its host's page events are of the epoch the close ended (`bt_platform::WebHost::close`) —
    ///   and an answer to the old generation's asks is the machine's to turn away.
    ///
    /// A replacement that is slow to come up wears the seat's own clocks
    /// ([`ENGINE_START_DEADLINE`]); one refused where it stands wears the card that says no engine
    /// came up, with its `Restart`, as every other engine that did not start.
    pub(crate) fn move_to_profile(
        &mut self,
        request: bt_platform::EnvironmentRequest,
    ) -> Vec<WebOutcome> {
        let mut outcomes = Vec::new();
        if request == self.environment
            || self.waiting.is_some()
            || !self.machine.move_to_another_profile()
        {
            return outcomes;
        }
        self.host.close();
        self.the_page_left_its_controller(&mut outcomes);
        // **A move takes the opener away** (ticket 20, the coordinator's ruling 6): the profile
        // moved to is the person's choice and carries no endpoint, and the old Blank's whole
        // browser ends with the controller closed above, its endpoint with it.
        self.lose_its_opener();
        self.environment = request;
        self.start_environment(&mut outcomes);
        outcomes
    }

    /// **This pane's id, to the tools** (ticket 20).
    pub(crate) fn browser_pane(&self) -> BrowserPaneId {
        self.pane
    }

    /// **Whether an agent opened this pane** — its opener gone or not.
    pub(crate) fn opened_by_an_agent(&self) -> bool {
        self.opened_by_an_agent
    }

    /// **Who opened this pane through the tools**, while that still stands on the seat.
    pub(crate) fn opener(&self) -> Option<&BrowserOpener> {
        self.opener.as_ref()
    }

    /// **The debugging endpoint, for its opener and nobody else** (ticket 20; Q34): the one road
    /// to the host's one reader ([`bt_platform::WebHost::debugging_endpoint`]). `None` for every
    /// other caller, for a seat no agent opened, and while the browser has none.
    pub(crate) fn endpoint_for(
        &self,
        caller: &BrowserOpener,
    ) -> Option<bt_platform::DebuggingEndpoint> {
        if !self.tells_its_endpoint_to(caller) {
            return None;
        }
        self.host.debugging_endpoint()
    }

    /// **Whether `caller` may be told this seat's endpoint**: its opener, on an environment that
    /// asks its browser for one — the rule [`Self::endpoint_for`] reads, apart from whether the
    /// browser has published it.
    fn tells_its_endpoint_to(&self, caller: &BrowserOpener) -> bool {
        // **Never a named profile's** (Q34; 0.5.0 T-05-BROWSER-TOOLS): its request asks no
        // endpoint, and this reader would not tell one if a browser of it had one.
        self.opener.as_ref() == Some(caller)
            && self.environment.endpoint()
            && self.environment.profile().is_blank()
    }

    /// **Its opener's run ended: the pane stays, its endpoint goes** (ticket 20, the coordinator's
    /// ruling 5; the session note §3.5). The opener is taken away, and the page moves to a fresh
    /// Blank of the person's — `fresh`, which has no endpoint — so the agent's browser ends whole
    /// and its port with it, while the pane lives on until the person closes it. A seat that cannot
    /// move now (it is closing, or waiting for an old browser to go) has a browser that is ending
    /// already, and a seat with no engine has none to end.
    pub(crate) fn release_from_its_opener(
        &mut self,
        fresh: bt_platform::EnvironmentRequest,
    ) -> Vec<WebOutcome> {
        self.lose_its_opener();
        self.move_to_profile(fresh)
    }

    /// **The opener taken away** — no caller reaches the endpoint from here on, and the pane's
    /// own navigations are the person's Blank's again ([`Self::agents_browsing`]).
    pub(crate) fn lose_its_opener(&mut self) {
        self.opener = None;
        self.agents_browsing.set(false);
    }

    /// **The controller went** — a move to another profile, a crash's rebuild, a rebuild for a new
    /// runtime, a teardown (0.5.0 T-05-BROWSER-TOOLS; Codex's second review, P2-c): what it was
    /// asked it will not answer, so the controller is counted again — the tools' turn answers
    /// every call still waiting on the old one — and the agent's navigation, given to the old one,
    /// is let go of: one the engine never tied to a start of its own is answered `uncorrelated`
    /// here, any other by the tools' turn; an open still waiting for its first load is answered:
    /// it did not arrive (the narrowed contract — the controller change answers it).
    fn the_controller_went(&mut self, outcomes: &mut Vec<WebOutcome>) {
        self.controller_stamp += 1;
        if self
            .agent_navigation
            .as_ref()
            .is_some_and(|navigation| !navigation.correlated)
        {
            self.agent_navigation_ends(AgentNavigationEnd::Uncorrelated, outcomes);
        }
        self.agent_navigation = None;
        if self.opening.take().is_some() {
            outcomes.push(WebOutcome::Opened { arrived: false });
        }
    }

    /// **The document the page is on, counted** (0.5.0 T-05-BROWSER-TOOLS).
    pub(crate) const fn document_stamp(&self) -> u64 {
        self.document_stamp
    }

    /// **Whether an agent navigation of this pane is still on its way** — the agent's own (its call
    /// withdrawn or not: the engine is still going there), or the one the pane was opened with.
    /// While one is, another agent navigation is refused `busy` (the narrowed contract).
    pub(crate) const fn agent_navigation_pending(&self) -> bool {
        self.opening.is_some() || self.agent_navigation.is_some()
    }

    /// **The controller the page is on, counted** (0.5.0 T-05-BROWSER-TOOLS).
    pub(crate) const fn controller_stamp(&self) -> u64 {
        self.controller_stamp
    }

    /// **Whether a test's engine stands in for the browser** (0.5.0 T-05-BROWSER-TOOLS): it is
    /// asked what the browser would be, and the browser nothing. Never, outside a test.
    const fn engine_is_scripted(&self) -> bool {
        #[cfg(test)]
        {
            self.scripted.is_some()
        }
        #[cfg(not(test))]
        {
            false
        }
    }

    /// **How many navigations this seat's engine has been asked** — the number of the last one,
    /// which its events carry as `issued`.
    fn navigations_asked(&self) -> u64 {
        #[cfg(test)]
        if let Some(page) = &self.scripted {
            return page.borrow().navigated.len() as u64;
        }
        self.host.issued_navigations()
    }

    /// **Whether the navigation the seat is issuing to `url` is the agent's** (0.5.0
    /// T-05-BROWSER-TOOLS): `Some(true)` when the agent's, asked and not issued yet, is to this
    /// address; `Some(false)` when it waits and another address is issued first — which replaces
    /// it, the seat's own blank page aside; `None` when none waits. Beside it, how many
    /// navigations the engine had been asked before this one.
    fn agents_navigation_is(
        &mut self,
        url: &str,
        outcomes: &mut Vec<WebOutcome>,
    ) -> (Option<bool>, u64) {
        let agents = self
            .agent_navigation
            .as_ref()
            .filter(|navigation| navigation.issued.is_none())
            .map(|navigation| navigation.target == url);
        if agents == Some(false) && !url.eq_ignore_ascii_case(BLANK_PAGE) {
            self.agent_navigation_ends(AgentNavigationEnd::Superseded, outcomes);
        }
        (agents, self.navigations_asked())
    }

    /// **Another navigation, admitted, goes out while one is on its way** (Codex's fifth review,
    /// P2-a; its sixth: only once the door admitted it — a refused address replaces nothing, and
    /// the first goes on): the agent's is answered — the person navigated — never left for the
    /// other's start or end to answer; the open's first load, likewise, did not arrive.
    fn a_replacement_is_issued(&mut self, url: &str, outcomes: &mut Vec<WebOutcome>) {
        if url.eq_ignore_ascii_case(BLANK_PAGE) {
            return;
        }
        if self
            .agent_navigation
            .as_ref()
            .is_some_and(|navigation| navigation.issued.is_some())
        {
            self.agent_navigation_ends(AgentNavigationEnd::Interrupted, outcomes);
        }
        if matches!(self.opening, Some(Some(_))) {
            self.opening = None;
            outcomes.push(WebOutcome::Opened { arrived: false });
        }
    }

    /// **The seat's own door refused the agent's navigation** before the engine was asked.
    fn agents_navigation_refused(
        &mut self,
        (agents, _): (Option<bool>, u64),
        outcomes: &mut Vec<WebOutcome>,
    ) {
        if agents == Some(true) {
            self.agent_navigation_ends(AgentNavigationEnd::Refused, outcomes);
        }
    }

    /// **The navigation to `target` was asked of the engine**: when it was the agent's, it takes
    /// the number the host gave it, which its events will carry (`asked` was the count before).
    fn agents_navigation_issued(&mut self, (agents, asked): (Option<bool>, u64), target: &str) {
        #[cfg(test)]
        if let Some(page) = &self.scripted {
            page.borrow_mut().navigated.push(target.to_owned());
        }
        #[cfg(not(test))]
        let _ = target;
        let now = self.navigations_asked();
        if now <= asked {
            return;
        }
        if agents == Some(true)
            && let Some(navigation) = self.agent_navigation.as_mut()
        {
            navigation.issued = Some(now);
        }
        // The open's own navigation is the first the seat issues once it is open.
        if let Some(opening @ None) = self.opening.as_mut() {
            *opening = Some(now);
        }
    }

    /// **One of the host's navigations failed in the engine** (Codex's fifth review, P1-d): the
    /// agent's, by its number, is answered failed; the open's first load fails the open.
    fn host_navigation_failed(&mut self, issued: u64, error: &str, outcomes: &mut Vec<WebOutcome>) {
        if self
            .agent_navigation
            .as_ref()
            .is_some_and(|navigation| navigation.issued == Some(issued))
        {
            self.agent_navigation_ends(
                AgentNavigationEnd::Failed {
                    error: error.to_owned(),
                },
                outcomes,
            );
        }
        if self.opening == Some(Some(issued)) {
            self.opening = None;
            outcomes.push(WebOutcome::OpenFailed {
                detail: error.to_owned(),
            });
        }
    }

    /// **What a test's engine says to a `Navigate` call**: its failure, when it has one.
    fn scripted_navigation(&self) -> Result<(), String> {
        #[cfg(test)]
        if let Some(page) = &self.scripted
            && let Some(error) = page.borrow().fails_navigation.clone()
        {
            return Err(error);
        }
        Ok(())
    }

    /// **The agent's navigation ended**: said once, for its ask.
    fn agent_navigation_ends(&mut self, end: AgentNavigationEnd, outcomes: &mut Vec<WebOutcome>) {
        if let Some(navigation) = self.agent_navigation.take() {
            outcomes.push(WebOutcome::AgentNavigation {
                ask: navigation.ask,
                end,
            });
        }
    }

    /// **Where the page is now, as the engine holds it** — read at the moment it is asked, for the
    /// browser tools' check at the moment of acting (0.5.0 T-05-BROWSER-TOOLS). `None` with no
    /// engine.
    pub(crate) fn current_address(&self) -> Option<String> {
        #[cfg(test)]
        if let Some(page) = &self.scripted {
            return page.borrow().address.clone();
        }
        self.host.current_address()
    }

    /// **Whether the page is on the glass** — the one state a picture can be taken in (a hidden
    /// WebView2 never answers one).
    pub(crate) fn on_the_glass(&self) -> bool {
        matches!(self.presence, Some(WebPresence::Shown(_))) && !self.is_closing()
    }

    /// **Run a browser tool's script on the page** (0.5.0 T-05-BROWSER-TOOLS): its answer comes
    /// back as [`WebOutcome::PageTool`] under `ask`.
    pub(crate) fn ask_page_tool(&self, ask: u64, request: &str) -> Result<(), String> {
        #[cfg(test)]
        if let Some(page) = &self.scripted {
            page.borrow_mut()
                .asked
                .push((ask, Some(request.to_owned())));
            return Ok(());
        }
        self.host.run_page_tool(ask, request)
    }

    /// **Take a picture of the page for a browser tool**: it comes back as
    /// [`WebOutcome::PagePicture`] under `ask`.
    pub(crate) fn ask_page_picture(
        &self,
        ask: u64,
        format: bt_platform::PictureFormat,
    ) -> Result<(), String> {
        #[cfg(test)]
        if let Some(page) = &self.scripted {
            page.borrow_mut().asked.push((ask, None));
            return Ok(());
        }
        self.host.take_page_picture(ask, format)
    }

    /// **This seat given a test's engine for the browser tools** — `page`, which says its address
    /// and keeps the asks.
    #[cfg(test)]
    pub(crate) fn script_the_page(&mut self, page: Rc<RefCell<ScriptedPage>>) {
        self.scripted = Some(page);
    }

    /// **This seat's open answered**, as its first load's completion answers it: a test's pane
    /// already at its page.
    #[cfg(test)]
    pub(crate) fn its_open_answered(&mut self) {
        self.opening = None;
    }

    /// **This seat's page moved to another controller**, as a move to another profile moves it.
    #[cfg(test)]
    pub(crate) fn leave_its_controller(&mut self) -> Vec<WebOutcome> {
        let mut outcomes = Vec::new();
        self.the_page_left_its_controller(&mut outcomes);
        outcomes
    }

    /// **The agent's navigation ends as `end`**, as the engine's events end it.
    #[cfg(test)]
    pub(crate) fn end_its_agents_navigation(&mut self, end: AgentNavigationEnd) -> Vec<WebOutcome> {
        let mut outcomes = Vec::new();
        self.agent_navigation_ends(end, &mut outcomes);
        outcomes
    }

    /// **This seat put out of sight**, as a pane in a tab behind is.
    #[cfg(test)]
    pub(crate) fn put_out_of_sight(&mut self) {
        self.presence = Some(WebPresence::Hidden);
    }

    /// **The test's own word that the page moved to another document** — a navigation's
    /// completion, as a live seat digests it.
    #[cfg(test)]
    pub(crate) fn heard(&mut self, event: &WebEvent) -> Vec<WebOutcome> {
        let mut outcomes = Vec::new();
        let _ = self.digest(event, &mut outcomes);
        outcomes
    }

    /// **Load `target` for the agent that opened this pane** (0.5.0 T-05-BROWSER-TOOLS) — an
    /// address `webnav::address_bar` already took, through the machine as every navigation goes,
    /// and so through this seat's navigation gate when the engine starts it. Its end is said for
    /// `ask` ([`WebOutcome::AgentNavigation`]) once **its own** navigation ends: the one the host
    /// numbered when it asked the engine for it, matched by that number in the engine's events.
    /// Only with none on its way ([`Self::agent_navigation_pending`]).
    pub(crate) fn navigate_for_its_agent(
        &mut self,
        target: &str,
        ask: u64,
        compositor: &impl CompositorDoor,
    ) -> Vec<WebOutcome> {
        let mut outcomes = Vec::new();
        // One at a time (the narrowed contract): the caller refused a second `busy` before here.
        self.agent_navigation = Some(AgentNavigation {
            ask,
            target: target.to_owned(),
            issued: None,
            refused_hop: false,
            correlated: bt_platform::WebHost::NUMBERS_AT_THE_CALL,
        });
        let effect = self.machine.request(target);
        self.apply(effect, compositor, &mut outcomes);
        outcomes
    }

    /// **Everything the seat kept of what its controller said, let go of** — a move to another
    /// profile's ([`Self::move_to_profile`]): what the controller was told and what it said
    /// ([`Self::the_controller_has_been_told_nothing`]), and the page's facts but its address,
    /// which the new controller opens again.
    fn the_page_left_its_controller(&mut self, outcomes: &mut Vec<WebOutcome>) {
        self.document_stamp += 1;
        self.the_controller_went(outcomes);
        self.the_controller_has_been_told_nothing();
        self.page = PageFacts {
            url: std::mem::take(&mut self.page.url),
            ..PageFacts::default()
        };
        self.zoom_said = None;
        self.dialog_said = None;
        self.fault = None;
        self.refusal.borrow_mut().take();
        self.finding = false;
        self.found.clear();
        self.capturing = false;
        self.fetching_favicon = None;
        self.favicon_changed_again = false;
        self.document = WebDocument::Page;
        self.served = None;
        self.buttons = bt_platform::web_mouse_buttons::NONE;
        self.last_left_press = None;
        self.engine_owes_an_answer = None;
        self.landed_blank = None;
        self.made_under = None;
        self.owed.clear();
    }

    /// **Read the page again** - the file behind it was saved (W2 slice 5).
    ///
    /// [`WebMachine::reload`] is the sentence; this is that plus the compositor
    /// the effect needs, exactly as [`Self::go`] is `request` plus it.
    pub(crate) fn reload(&mut self, compositor: &impl CompositorDoor) -> Vec<WebOutcome> {
        let effect = self.machine.reload();
        let mut outcomes = Vec::new();
        self.apply(effect, compositor, &mut outcomes);
        outcomes
    }

    /// **What this seat is remembered as** — the last URL that actually loaded.
    ///
    /// One field, one reader: [`WebMachine::recoverable_url`]. See
    /// [`WebOutcome::Committed`] for why there is no second account of it.
    pub(crate) fn identity(&self) -> Option<&str> {
        self.machine.recoverable_url()
    }

    /// **Whether this seat's document is making a sound right now**
    /// (`ICoreWebView2_8::IsDocumentPlayingAudio`; user ruling 2026-08-27).
    ///
    /// The engine's own answer, kept as the engine last said it. It is not
    /// derived from "is a video playing": a paused video is silent, a muted one
    /// is silent, and a page that is not a video at all can be making a noise —
    /// so the window asks the thing that knows rather than inferring from the
    /// thing it happens to have opened.
    pub(crate) fn playing_audio(&self) -> bool {
        // And a closing seat is silent, for [`Self::playing_video`]'s reason:
        // `close` takes the controller away and the engine has no way left to
        // report the silence that follows. A speaker left burning through a
        // ten-second teardown is a mark pointing at nothing.
        !self.is_closing() && self.playing_audio
    }

    /// **Tell this seat which colour scheme its pages prefer**, and answer whether the engine had
    /// to be told (0.4.4 ticket 09).
    ///
    /// `false` when the host already holds the answer — the one comparison a palette change that
    /// did not cross light and dark costs this seat. The host remembers it across a rebuilt
    /// engine, so nothing here has to be said again when the browser comes back.
    pub(crate) fn set_color_scheme(&mut self, scheme: WebColorScheme) -> Result<bool, String> {
        if self.host.color_scheme() == Some(scheme) {
            return Ok(false);
        }
        self.host.set_color_scheme(scheme)?;
        Ok(true)
    }

    /// The scheme this seat's pages were last told to prefer.
    #[cfg(test)]
    pub(crate) fn color_scheme(&self) -> Option<WebColorScheme> {
        self.host.color_scheme()
    }

    /// The chords the window takes back from a focused page.
    ///
    /// Recomputed whenever the effective table or the window's focus changes,
    /// because both change the answer and the COM callback has no way to ask.
    pub(crate) fn set_claims(&mut self, shortcuts: &Shortcuts, focus: Focus) {
        let claims = claimable_chords(shortcuts, focus);
        if claims == self.claims {
            return;
        }
        self.host
            .set_claimed_chords(claims.iter().map(|claim| claim.chord).collect());
        self.claims = claims;
    }

    /// Read everything the engine has said and act on it.
    pub(crate) fn drive(&mut self, compositor: &impl CompositorDoor) -> Vec<WebOutcome> {
        let batch = self.host.drain();
        self.drive_batch(batch, compositor)
    }

    /// **One drained batch, each event judged when it is read** (Codex review of
    /// T-05-BROWSER-PROFILES, second pass, item 2).
    ///
    /// The batch was said before anything in it was acted on, and acting on it closes and
    /// rebuilds the host: an old browser's `ProcessFailed` starts a recovery, and the same
    /// browser's `BrowserProcessExited` behind it in the batch — read as news about the page
    /// that is up — started a second one, whose generation made the first recovery's answer
    /// stale. So each event's epoch is asked against the host's as the event comes up: what the
    /// controller before the current one said is let go of, as [`bt_platform::WebHost::close`]
    /// lets go of what is still queued; an answer is its generation's to judge.
    fn drive_batch(
        &mut self,
        batch: Vec<bt_platform::HeardWebEvent>,
        compositor: &impl CompositorDoor,
    ) -> Vec<WebOutcome> {
        let mut outcomes = std::mem::take(&mut self.owed);
        for heard in batch {
            if !heard.said_under(self.host.page_epoch()) {
                continue;
            }
            let event = heard.event;
            let failed_before = self.machine.state() == WebState::Failed;
            let effect = self.digest(&event, &mut outcomes);
            let fell_into_failure = !failed_before && self.machine.state() == WebState::Failed;
            // **The policy between the machine and the executor** (ticket 60, SW-1): a page's
            // answer is carried out as it always was; a parked spare's rebuild is a retirement,
            // decided before anything is forgotten or asked for.
            match recovery_under(self.policy, effect, fell_into_failure) {
                Recovered::Apply(effect) => self.apply(effect, compositor, &mut outcomes),
                Recovered::Retire(why) => self.retire_parked(why, compositor, &mut outcomes),
            }
        }
        outcomes
    }

    /// **A parked spare retires itself**: the machine's own close — the wait for the browser to
    /// let go, through the one executor — and one outcome saying why. Nothing else a page would do.
    fn retire_parked(
        &mut self,
        why: &'static str,
        compositor: &impl CompositorDoor,
        outcomes: &mut Vec<WebOutcome>,
    ) {
        if self.machine.state() == WebState::Closing {
            return;
        }
        let effect = self.machine.close();
        self.apply(effect, compositor, outcomes);
        outcomes.push(WebOutcome::Retired(why));
    }

    /// One event, turned into one effect — and into whatever the window has to
    /// hear about directly.
    fn digest(&mut self, event: &WebEvent, outcomes: &mut Vec<WebOutcome>) -> WebEffect {
        match event {
            WebEvent::Environment { generation, error } => {
                // **A callback from a generation nobody is waiting for touches
                // nothing on this seat.** The machine has always compared the
                // number (`on_environment`); the seat did not, so a slow
                // generation N answering after the reader pressed Restart took
                // down generation N+1's clock and, with an error in it, drew
                // N's card over N+1's — a retry with no deadline, no card and
                // no way forward. The machine still hears it, because a stale
                // *controller* is a live browser somebody has to close.
                if *generation != self.machine.generation() {
                    return self.machine.on_environment(*generation, error.is_none());
                }
                // The environment has spoken, so the clock the silence was
                // hung on comes down whichever way it spoke.
                self.engine_owes_an_answer = None;
                // **The runtime question is asked of the loader, never of this
                // error string**, and both cards it can produce are chosen in
                // one place — [`Self::the_engine_did_not_start`], which carries
                // the reasoning. Gate 7 is why the loader and not the registry;
                // the user ruling of 2026-08-25 is why a failure with a runtime
                // installed is a card at all rather than a line on `stderr` over
                // a rectangle of ground colour.
                if let Some(error) = error {
                    self.the_engine_did_not_start(error.clone(), outcomes);
                }
                self.machine.on_environment(*generation, error.is_none())
            }
            WebEvent::Controller { generation, error } => {
                // The same gate, for the same reason — and here the machine's
                // answer for a stale generation is `CloseOrphanController`,
                // which is exactly why the event is still handed to it.
                if *generation != self.machine.generation() {
                    return self.machine.on_controller(*generation, error.is_none());
                }
                self.engine_owes_an_answer = None;
                match error {
                    // The environment came up and the controller did not: the
                    // same sentence and the same verb, because to a reader it is
                    // the same failure — there is no engine on this seat — and
                    // the runtime question was already asked and answered by the
                    // half that did work.
                    Some(error) => {
                        self.fault = Some(WebFault::EngineDidNotStart {
                            detail: error.clone(),
                        });
                        outcomes.push(WebOutcome::Fault(error.clone()));
                    }
                    // **And the card leaves when the engine is up.** Here and
                    // not at the environment's own success, because half an
                    // engine is not one: an environment that succeeds into a
                    // controller that never answers would otherwise take the
                    // card away and leave the ground-colour rectangle this
                    // ruling exists to end. Only this family is cleared — a
                    // `Blocked` card is about an address and survives an engine
                    // coming up under it.
                    None => {
                        if matches!(
                            self.fault,
                            Some(
                                WebFault::EngineDidNotStart { .. }
                                    | WebFault::RuntimeMissing { .. }
                            )
                        ) {
                            self.fault = None;
                        }
                        // **And a rebuild that reached a controller is a
                        // rebuild that worked**, so the budget the next runtime
                        // update spends starts full. The one event that says
                        // the engine is up is the one that says the repair is
                        // over — see [`REBUILDS_BEFORE_THE_CARD`].
                        self.rebuilds_for_a_new_version = 0;
                    }
                }
                self.machine.on_controller(*generation, error.is_none())
            }
            // The state machine has no opinion about a navigation that has not
            // finished; what the window owes is the refusal, said out loud.
            WebEvent::NavigationStarting {
                uri,
                cancelled,
                issued,
            } => {
                // **The engine tied the agent's navigation to a start of its own** (WebView2).
                if issued.is_some()
                    && let Some(navigation) = self.agent_navigation.as_mut()
                    && navigation.issued == *issued
                {
                    navigation.correlated = true;
                }
                if *cancelled {
                    // **The engine's door and the host's own end in the same
                    // place** (§7.43): whichever of the two turned an address
                    // away, the seat says so on one card. A cancel with no
                    // verdict behind it is not a refusal — a search or a
                    // download cancels here too, and so does a rewrite whose
                    // substitute goes on — so it travels out and draws
                    // nothing.
                    let refused = self.refusal.borrow_mut().take();
                    match refused {
                        Some((url, why)) => {
                            // **The agent's navigation refused at the engine's gate** (0.5.0
                            // T-05-BROWSER-TOOLS): its own start, by its number, or a hop of one
                            // on its way that names none.
                            let agents = self
                                .agent_navigation
                                .as_ref()
                                .and_then(|navigation| navigation.issued);
                            if agents.is_some() && agents == *issued {
                                self.agent_navigation_ends(AgentNavigationEnd::Refused, outcomes);
                            } else if issued.is_none()
                                && let Some(navigation) = self.agent_navigation.as_mut()
                                && navigation.issued.is_some()
                            {
                                navigation.refused_hop = true;
                            }
                            self.was_refused(url, why, outcomes);
                        }
                        None => outcomes.push(WebOutcome::Refused(uri.clone())),
                    }
                } else {
                    if !self.page.loading {
                        self.page.loading_since = Some(Instant::now());
                    }
                    self.page.loading = true;
                    // A new document is on its way; what the last response said
                    // was about the one before it.
                    self.served = None;
                }
                WebEffect::Ignore
            }
            WebEvent::NavigationCompleted {
                uri,
                success,
                status,
                issued,
                http_status,
            } => {
                crate::web_trace::line(|| {
                    format!(
                        "navigation_completed {} uri={uri} success={} status={status} http={}",
                        crate::web_trace::seat(self.address.page),
                        u8::from(*success),
                        http_status.map_or(0, u16::from),
                    )
                });
                // **A server that answered put its page here** (T-WEB-404-SAYS-UNKNOWN): the
                // seat, the card and the machine all read it as the page it is.
                let arrived = page_arrived(*success, *http_status);
                // **Another document** for the browser tools (0.5.0 T-05-BROWSER-TOOLS): what a
                // read named was the page before it.
                self.document_stamp += 1;
                // **The open's own first navigation**, by its number (rework 2, P2-d).
                if issued.is_some() && self.opening == Some(*issued) {
                    self.opening = None;
                    outcomes.push(WebOutcome::Opened { arrived });
                }
                // **The agent's own navigation, and only its own** (the rework of ticket 25):
                // another that completed around it — one it replaced, cancelled late — is not its
                // answer.
                if let Some(navigation) = self.agent_navigation.as_ref()
                    && navigation.issued.is_some()
                    && navigation.issued == *issued
                {
                    let end = if !arrived && navigation.refused_hop {
                        AgentNavigationEnd::Refused
                    } else {
                        AgentNavigationEnd::Loaded {
                            uri: uri.clone(),
                            arrived,
                        }
                    };
                    self.agent_navigation_ends(end, outcomes);
                }
                self.page.loading = false;
                self.page.loading_since = None;
                // **The seat's own blank page has landed** (ticket 60, SW-5): what "parked" means
                // for a spare.
                if *success && uri.eq_ignore_ascii_case(BLANK_PAGE) {
                    self.landed_blank = Some(self.machine.generation());
                }
                if arrived {
                    self.fault = None;
                } else if let Some(fault) = load_fault(uri, *success, *status, *http_status) {
                    self.fault = Some(fault);
                } else {
                    // Cancelled: nothing loaded, and the row goes back to the page that is there.
                    self.machine.on_navigation_settled();
                }
                // Asked *before* and *after*, and the answer is the machine's
                // both times: a failure page, an `about:blank` and a cancelled
                // navigation all reach here and none of them may move the
                // identity (`plan.md` §4). Comparing the machine's own field
                // across the call is what makes that true without this arm
                // knowing which of the three it is looking at.
                let was = self.machine.recoverable_url().map(str::to_owned);
                let effect =
                    self.machine
                        .on_navigation_completed(self.machine.generation(), uri, arrived);
                if let Some(now) = self.machine.recoverable_url()
                    && was.as_deref() != Some(now)
                {
                    outcomes.push(WebOutcome::Committed);
                }
                effect
            }
            // 0 is the browser process and 1 the renderer: one name over two
            // entirely different events.
            WebEvent::ProcessFailed { kind, .. } if *kind == 0 => {
                self.browser_is_gone(WebEvent::ProcessFailed {
                    kind: 0,
                    description: String::new(),
                })
            }
            WebEvent::ProcessFailed { .. } => {
                self.page.loading = false;
                self.page.loading_since = None;
                self.fault = Some(WebFault::RenderProcessGone);
                self.machine.on_render_process_failed()
            }
            WebEvent::BrowserProcessExited { kind } => {
                self.browser_is_gone(WebEvent::BrowserProcessExited { kind: *kind })
            }
            WebEvent::NewBrowserVersionAvailable => self.machine.on_new_browser_version_available(),
            WebEvent::AcceleratorKey { key, handled } => {
                // The key-up half of a claimed chord is the same chord arriving
                // a second time; the verb runs once, on the way down.
                if *handled && key.down {
                    outcomes.extend(self.action_for(key.chord).map(WebOutcome::Run));
                }
                WebEffect::Ignore
            }
            WebEvent::MoveFocusRequested { reason } => {
                // `COREWEBVIEW2_MOVE_FOCUS_REASON`: 1 next, 2 previous.
                outcomes.push(WebOutcome::FocusLeftThePage {
                    forward: *reason != 2,
                });
                WebEffect::Ignore
            }
            WebEvent::GotFocus => {
                outcomes.push(WebOutcome::PageFocus(true));
                WebEffect::Ignore
            }
            WebEvent::LostFocus => {
                outcomes.push(WebOutcome::PageFocus(false));
                WebEffect::Ignore
            }
            WebEvent::CursorChanged { system_cursor_id } => {
                outcomes.push(WebOutcome::Cursor(*system_cursor_id));
                WebEffect::Ignore
            }
            WebEvent::HistoryChanged {
                can_go_back,
                can_go_forward,
            } => {
                self.page.can_go_back = *can_go_back;
                self.page.can_go_forward = *can_go_forward;
                WebEffect::Ignore
            }
            WebEvent::DocumentTitleChanged { title } => {
                self.page.title.clone_from(title);
                WebEffect::Ignore
            }
            WebEvent::SourceChanged { uri } => {
                // The blank page this host mints for itself is not an address a
                // person asked for, and putting it in the head would be the seat
                // announcing its own scaffolding.
                if uri.eq_ignore_ascii_case(BLANK_PAGE) {
                    self.page.url.clear();
                } else {
                    self.page.url.clone_from(uri);
                }
                // **The commit is when the document's kind is known**, and the
                // engine has not drawn it yet: a PDF arriving on a fractional
                // display is told its integer scale here, before its first
                // page is rastered (T-PDF-TEXT-RENDERING).
                if let Err(error) = self.document_committed(uri) {
                    outcomes.push(WebOutcome::Fault(error));
                }
                WebEffect::Ignore
            }
            // **What the server said the document is** (T-PDF-CONTENT-TYPE). Kept
            // for the commit it belongs to; and when that commit is already in —
            // the engine does not promise which of the two arrives first — the
            // kind is decided again now, the same way the commit decides it.
            WebEvent::DocumentServed { uri, content_type } => {
                self.served = Some((uri.clone(), content_type.clone()));
                if bt_platform::same_resource(uri, &self.page.url) {
                    let committed = self.page.url.clone();
                    if let Err(error) = self.document_committed(&committed) {
                        outcomes.push(WebOutcome::Fault(error));
                    }
                }
                WebEffect::Ignore
            }
            WebEvent::StatusBarTextChanged { text } => {
                self.page.hover.clone_from(text);
                WebEffect::Ignore
            }
            // **The engine's own reading, filed and announced once** (user
            // ruling 2026-08-27; §7.23 ⑩). The guard is not an optimisation:
            // a video fires this on every play and pause, the tab strip is
            // rebuilt on the outcome, and a level that announced itself
            // unchanged would rebuild the strip for a page saying the same
            // thing twice.
            WebEvent::PlayingAudioChanged { playing } => {
                if self.playing_audio != *playing {
                    self.playing_audio = *playing;
                    outcomes.push(WebOutcome::PlayingAudioChanged);
                }
                WebEffect::Ignore
            }
            // **A page asked for a modal window and did not get one** (R1-21).
            // The engine has already answered it as a dismissal — that is what
            // the handler does and it could not be decided later — so what is
            // left here is telling the reader, on the one band this pane owns
            // and for the same few moments a zoom is announced on it. Nothing
            // is pressed and nothing is waited for, which is the whole point:
            // a page in a loop opens a dialog, gets it back, and holds nothing.
            WebEvent::ScriptDialogDismissed { kind } => {
                crate::web_trace::line(|| {
                    format!(
                        "script_dialog_dismissed {} kind={kind}",
                        crate::web_trace::seat(self.address.page),
                    )
                });
                self.dialog_said = Some(Instant::now());
                outcomes.push(WebOutcome::DialogDismissed);
                WebEffect::Ignore
            }
            // **Something inside a document was refused** (R1-10). Already
            // refused, by the gate inside the callback; the trace is where it
            // is readable, and there is no card, because a page missing one of
            // its own pictures is not a thing that happened *to* the reader.
            WebEvent::RequestRefused { uri } => {
                crate::web_trace::line(|| {
                    format!(
                        "request_refused_arrived {} uri={uri}",
                        crate::web_trace::seat(self.address.page),
                    )
                });
                WebEffect::Ignore
            }
            // **The download is already cancelled** — the engine could not be
            // asked later. What is decided here is what happens instead, and
            // the rule is 方案 §0's: hand over a URL that can be replayed, and
            // say so when it cannot. What「可重放」means is not guessed at —
            // it is the address bar's own answer, because a `blob:` or a
            // `data:` URL names memory inside a page rather than a request
            // anybody else can make, and those are exactly the ones that door
            // already refuses.
            // **A window the page asked for** (F-SWEEP-048, #27). The engine opened nothing — the
            // request was handled in its callback — and the answer goes out to the window, which
            // owns the panes: a new page beside this one, or the refusal said on this one.
            WebEvent::NewWindowRequested {
                uri,
                user_initiated,
            } => {
                crate::web_trace::line(|| {
                    format!(
                        "new_window_requested {} uri={uri} user_initiated={}",
                        crate::web_trace::seat(self.address.page),
                        u8::from(*user_initiated),
                    )
                });
                outcomes.push(WebOutcome::NewWindow(new_window_verdict(
                    uri,
                    *user_initiated,
                )));
                WebEffect::Ignore
            }
            // **What became of an agent's Blank browser** (0.5.0 ticket 6): a trace line, and
            // the outcome the window answers the open with (ticket 20,
            // `Runtime::agent_browser_heard`); the action log's line is ticket 24's. None of
            // them names a port. The browser's close, when the event asks for one, is the
            // platform's own.
            WebEvent::BlankBrowser(event) => {
                crate::web_trace::line(|| {
                    format!(
                        "blank_browser {} {event:?}",
                        crate::web_trace::seat(self.address.page),
                    )
                });
                outcomes.push(WebOutcome::BlankBrowser(event.clone()));
                WebEffect::Ignore
            }
            WebEvent::DownloadStarting { uri, file_name } => {
                crate::web_trace::line(|| {
                    format!(
                        "download_starting {} uri={uri} file={file_name}",
                        crate::web_trace::seat(self.address.page),
                    )
                });
                // **Always a card, never a launch** (R1-16). The engine has
                // already cancelled the transfer; what is decided here is what
                // the reader is shown, and the one thing that is not decided
                // here is whether an address leaves this window. That is the
                // card's button, which is a press.
                self.fault = Some(download_answer(uri, file_name));
                WebEffect::Ignore
            }
            WebEvent::FindMatches { count, active } => {
                outcomes.push(WebOutcome::FindMatches {
                    count: *count,
                    active: *active,
                });
                WebEffect::Ignore
            }
            // **The picture of this page a card asked for** (W2 slice ⑥). The
            // seat is the messenger and nothing else: what the bytes are decoded
            // to, at what size, and which card draws them are `web_thumb`'s, and
            // a failed capture travels as a `None` so that the store can let go
            // of the slot it was holding for it.
            // **One of the host's navigations will never be begun** (the narrowed contract):
            // displaced while it waited for the third door (WebKit). The agent's is answered so; the
            // open's first load ends the open, which did not arrive.
            // **A host navigation that moved the page within its document** (WebView2, a fragment;
            // Codex's fifth review, P1-c): the page is there — the same document.
            WebEvent::NavigationWithinDocument { uri, issued } => {
                if self.opening == Some(Some(*issued)) {
                    self.opening = None;
                    outcomes.push(WebOutcome::Opened { arrived: true });
                }
                if self
                    .agent_navigation
                    .as_ref()
                    .is_some_and(|navigation| navigation.issued == Some(*issued))
                {
                    self.agent_navigation_ends(
                        AgentNavigationEnd::Loaded {
                            uri: uri.clone(),
                            arrived: true,
                        },
                        outcomes,
                    );
                }
                WebEffect::Ignore
            }
            WebEvent::NavigationFailed { issued, error } => {
                self.host_navigation_failed(*issued, error, outcomes);
                WebEffect::Ignore
            }
            WebEvent::NavigationSuperseded { issued } => {
                if self
                    .agent_navigation
                    .as_ref()
                    .is_some_and(|navigation| navigation.issued == Some(*issued))
                {
                    self.agent_navigation_ends(AgentNavigationEnd::Superseded, outcomes);
                }
                if self.opening == Some(Some(*issued)) {
                    self.opening = None;
                    outcomes.push(WebOutcome::Opened { arrived: false });
                }
                WebEffect::Ignore
            }
            WebEvent::PageTool { ask, answer } => {
                outcomes.push(WebOutcome::PageTool {
                    ask: *ask,
                    answer: answer.clone(),
                });
                WebEffect::Ignore
            }
            WebEvent::PagePicture { ask, bytes } => {
                outcomes.push(WebOutcome::PagePicture {
                    ask: *ask,
                    bytes: bytes.clone(),
                });
                WebEffect::Ignore
            }
            WebEvent::Captured { png } => {
                self.capturing = false;
                outcomes.push(WebOutcome::Captured {
                    png: png.clone(),
                    // The size the engine was last told, which is the size the
                    // picture is of — asked here rather than at the far end,
                    // because by the time the bytes are decoded the seat may
                    // have been given another rectangle.
                    source: self.bounded.map(|bounds| (bounds.width, bounds.height)),
                });
                WebEffect::Ignore
            }
            // **The site swapped its icon** (the favicon slice, `docs/DESIGN.md` §7.13, §7.7 ②). Two
            // answers and no third: an empty address is a page that has none, and
            // it is said out loud rather than ignored — a page navigating from a
            // site with an icon to one without would otherwise leave the first
            // one's drawing standing on the head.
            //
            // Otherwise the bytes are a second ask, made here rather than by the
            // window because the thing that is busy is this seat's engine. A seat
            // that cannot name its own site — nothing committed yet, so
            // `page.url` is empty — asks for nothing: there would be nowhere to
            // file the answer, and the store is the only thing the answer is for.
            WebEvent::FaviconChanged { uri } => {
                let Some(site) = crate::webnav::site_key(&self.page.url) else {
                    return WebEffect::Ignore;
                };
                if uri.trim().is_empty() {
                    self.favicon_changed_again = false;
                    outcomes.push(WebOutcome::Favicon { site, png: None });
                    return WebEffect::Ignore;
                }
                if self.fetching_favicon.is_some() {
                    self.favicon_changed_again = true;
                    return WebEffect::Ignore;
                }
                self.ask_for_the_favicon(site);
                WebEffect::Ignore
            }
            // **And the bytes.** A refusal travels as `None` for the reason every
            // other `None` in this file does — the store lets go of what it was
            // holding — and neither half is worth a word on `stderr`: an icon
            // this build cannot read is a site's business, not a fault of the
            // window, and the globe is already the sentence about it (§7.7 ②).
            WebEvent::Favicon { png } => {
                if let Some(site) = self.fetching_favicon.take() {
                    outcomes.push(WebOutcome::Favicon {
                        site,
                        png: png.clone(),
                    });
                }
                // Asked again only if something actually changed while this one
                // was in flight, and asked about wherever the seat is *now* —
                // which may be another server by this point, and is then exactly
                // the site whose icon is missing.
                if std::mem::take(&mut self.favicon_changed_again)
                    && let Some(site) = crate::webnav::site_key(&self.page.url)
                {
                    self.ask_for_the_favicon(site);
                }
                WebEffect::Ignore
            }
        }
    }

    /// Put one `GetFavicon` in flight and record which site it is about.
    ///
    /// One place, because the two callers above must not be able to disagree
    /// about the bookkeeping: an ask recorded without being made would wedge the
    /// seat's icon for ever, and an ask made without being recorded would drop
    /// its own answer on the floor.
    ///
    /// **A refusal is silent and leaves nothing in flight** (rule ④). The engine
    /// declining to fetch an icon has one consequence — the site goes on wearing
    /// whatever it wore, which for a new site is the globe — and a window that
    /// reported it would be spending the one channel it has on somebody else's
    /// missing decoration.
    fn ask_for_the_favicon(&mut self, site: String) {
        if self.host.get_favicon().is_ok() {
            self.fetching_favicon = Some(site);
        }
    }

    /// A browser process died, by either of the two doors that say so.
    ///
    /// **A rebuild already in flight consumes the old browser's obituary.** The
    /// browser this seat is rebuilding *away from* was asked to go; the event
    /// saying it went is the end of that wait, not the news of a fresh crash,
    /// and feeding it to the state machine would start a second rebuild of the
    /// thing already being rebuilt.
    ///
    /// **And a page that was loading is not loading any more.** The renderer's
    /// own arm has always said so; these two doors did not, so a browser that
    /// died mid-load left a spinner turning for the rest of the session over a
    /// Stop control aimed at a controller that no longer existed. The three
    /// arms mean the same thing about the load and now say it in the same
    /// words.
    fn browser_is_gone(&mut self, event: WebEvent) -> WebEffect {
        self.page.loading = false;
        self.page.loading_since = None;
        if matches!(self.waiting, Some((BrowserWait::Rebuild, _))) {
            self.waiting = None;
            return WebEffect::RebuildForNewVersion;
        }
        match event {
            WebEvent::BrowserProcessExited { .. } => self.machine.on_browser_process_exited(),
            _ => self.machine.on_browser_process_failed(),
        }
    }

    /// Do what an effect says, and whatever the effect it produces says after
    /// that. The chain is at most two long — `InstallEvents` is acknowledged and
    /// yields the first navigation — but it is written as a loop so that a third
    /// link cannot be added by accident somewhere that only handles two.
    fn apply(
        &mut self,
        first: WebEffect,
        compositor: &impl CompositorDoor,
        outcomes: &mut Vec<WebOutcome>,
    ) {
        let mut effect = first;
        loop {
            let next = match self.step(&effect, compositor, outcomes) {
                Ok(next) => next,
                Err(error) => {
                    outcomes.push(WebOutcome::Fault(error));
                    return;
                }
            };
            match next {
                Some(follow_up) => effect = follow_up,
                None => return,
            }
        }
    }

    fn step(
        &mut self,
        effect: &WebEffect,
        compositor: &impl CompositorDoor,
        outcomes: &mut Vec<WebOutcome>,
    ) -> Result<Option<WebEffect>, String> {
        match effect {
            WebEffect::Ignore => Ok(None),
            WebEffect::CreateController => {
                // The controller half of the same question, and so the same two
                // answers: a refusal here is one more way there is no engine on
                // this seat, and it draws the card rather than escaping into
                // `apply`'s generic report — which says a fault out loud and
                // leaves the seat with nothing on it.
                let window = self.address.window;
                let generation = self.machine.generation();
                self.made_under = Some(bt_platform::web_environment_epoch());
                // An owner-thread door (`doors::WebController`, whose station the meter enters):
                // a refusal takes the step's own `Err` road, as a refused creation call does.
                let asked = admitted::<doors::WebController, _>(|token| {
                    self.host.request_controller(token, window, generation)
                })
                .unwrap_or_else(|refused| Err(refused.to_string()));
                match asked {
                    Ok(()) => {
                        self.engine_owes_an_answer = Some(Instant::now() + ENGINE_START_DEADLINE);
                    }
                    Err(error) => self.the_engine_did_not_start(error, outcomes),
                }
                Ok(None)
            }
            WebEffect::InstallEvents => {
                // The visual first: the controller is told where to render
                // before it is told to do anything at all.
                //
                // **Each part of this burst is its own station** (ticket 43), so a
                // hold on the turn a controller arrives says which part held it.
                let page = self.address.page;
                hang_watch::during(hang_watch::Station::WebVisual, || {
                    compositor.attach_web_visual(page)
                })?;
                // **What this controller actually carries, recorded rather than
                // assumed** (R2-16). A build that would not take one of the
                // switches or one of the gates says so here, and the seat is
                // the thing that then refuses a local file — see
                // [`WebSeat::issue`].
                let generation = self.machine.generation();
                let report = hang_watch::during(hang_watch::Station::WebInstall, || {
                    compositor
                        .page_tree()
                        .and_then(|tree| tree.install(&mut self.host, page, generation))
                })?;
                self.guards = report.guards;
                if !report.unapplied.is_empty() {
                    let named = report
                        .unapplied
                        .iter()
                        .map(|setting| setting.api())
                        .collect::<Vec<_>>()
                        .join(", ");
                    // **Not "this WebView2 build"** (M4-2). The sentence is
                    // read on both machines now, and the switches a WKWebView
                    // has no counterpart for are reported through this same
                    // line — `WebSetting::api` is the switch's identity across
                    // the two engines, and the engine a reader is looking at is
                    // the one they are running.
                    outcomes.push(WebOutcome::Fault(format!(
                        "the web engine on this machine would not take {named}"
                    )));
                }
                // **A visual that has just joined the tree has not been placed**
                // — whatever the floor under it was told. The cache speaks for
                // the pair, so the pair changing is what clears it, and this is
                // the one line in the program where the pair changes.
                self.placed = None;
                // **Before the navigation, never after.** The next line's
                // acknowledgement produces the first `Navigate`, and a page that
                // begins loading against the controller's default zero-by-zero
                // bounds rasters its text for a viewport it will never be shown
                // in. See [`WebSeat::wanted`].
                hang_watch::during(hang_watch::Station::WebFloor, || {
                    self.stand_on_the_floor(compositor)
                })?;
                Ok(Some(self.machine.on_events_installed(generation)))
            }
            WebEffect::Navigate(url) => {
                // **The mint before the navigation, always.**
                // `NavigationStarting` can fire before `Navigate` has returned,
                // and a gate asked about a target the pane has not yet admitted
                // to minting would cancel the pane's own navigation.
                //
                // Three answers and not two, since slice 5: the seat's own blank
                // page, the one `file:` URL a controlled file entry minted and
                // handed in with the request, and - for every ordinary address -
                // nothing at all. The carried mint is honoured only for the URL
                // it was made for, so a mint left over from a page that has since
                // been navigated away from admits nothing.
                //
                // **"The URL it was made for" is a question about the file, not
                // about the string** (issue #7, 2026-09-20). This asked the
                // mint's own `admits`, spelled as a string comparison, and the
                // two came apart in both directions: a restored page carrying
                // its own `#fragment` — which is what `page_destination` hands
                // over, and what a local report's table of contents is made of
                // — did not match the mint it arrived with and was navigated
                // with `Mint::Nothing`, which refuses every `file:` URL there
                // is. So the mint answers for itself here as it does at every
                // other door.
                let minted = if url.eq_ignore_ascii_case(BLANK_PAGE) {
                    Mint::Blank
                } else if self.minted.admits(url).is_some() {
                    self.minted.clone()
                } else {
                    Mint::Nothing
                };
                // The agent's navigation, if this is it (0.5.0 T-05-BROWSER-TOOLS).
                let agents = self.agents_navigation_is(url, outcomes);
                // **The third door** (`webnav` 6), asked of every navigation and
                // no longer of the minted ones alone (§7.43).
                let Some(target) = self.issue(url, &minted, outcomes)? else {
                    self.agents_navigation_refused(agents, outcomes);
                    return Ok(None);
                };
                self.a_replacement_is_issued(url, outcomes);
                crate::web_trace::line(|| {
                    format!(
                        "navigate {} url={target} mint={}",
                        crate::web_trace::seat(self.address.page),
                        crate::web_trace::mint(&minted),
                    )
                });
                // **The compiled spelling of the same mint, and before the
                // navigation for the same reason the mint itself is** (M4-2).
                // A list of patterns is attached to the engine and not asked
                // per request, so one still carrying the previous mint's rule
                // while the next document loads is the previous seat's policy
                // enforced on this one's contents. The host is what makes the
                // two orderly; on Windows it is one line that does nothing.
                self.host.set_request_rules(&content_rules(&minted))?;
                *self.mint.borrow_mut() = minted;
                let navigated = if self.engine_is_scripted() {
                    self.scripted_navigation()
                } else {
                    hang_watch::during(
                        hang_watch::Station::WebNavigate,
                        || -> Result<(), String> {
                            self.host.navigate(&target)?;
                            Ok(())
                        },
                    )
                };
                // Numbered either way: the host gave the call its number before making it.
                self.agents_navigation_issued(agents, &target);
                if let Err(error) = navigated {
                    // **The call itself failed** (Codex's fifth review, P1-d): what waited on it
                    // is answered failed here, not left to a fault that answers nobody.
                    let issued = self.navigations_asked();
                    self.host_navigation_failed(issued, &error, outcomes);
                    return Err(error);
                }
                Ok(None)
            }
            WebEffect::Reload => {
                self.host.reload()?;
                Ok(None)
            }
            WebEffect::CloseOrphanController(generation) => {
                self.host.close_orphan_controller(*generation);
                Ok(None)
            }
            WebEffect::RebuildFromScratch => {
                // The browser is *already* gone — that is what the event said —
                // so there is nothing to wait for. Its folder is free the moment
                // its process tree ended.
                self.host.close();
                self.the_controller_has_been_told_nothing();
                self.the_controller_went(outcomes);
                // Its environment, once for every pane on it (ticket 6): a sibling that
                // reports the same crash finds it already invalidated.
                self.host.invalidate_environment();
                self.a_fresh_blank_for_the_person();
                self.start_environment(outcomes);
                Ok(None)
            }
            WebEffect::AwaitBrowserExitBeforeRebuild => {
                self.ask_the_browser_to_go_before_a_rebuild(outcomes);
                Ok(None)
            }
            WebEffect::RebuildForNewVersion => {
                // The browser has gone — that is what this effect means — so
                // the folder is free and a new environment may be made over it.
                if !self.may_rebuild_for_a_new_version(outcomes) {
                    return Ok(None);
                }
                self.host.invalidate_environment_for_update();
                self.a_fresh_blank_for_the_person();
                self.start_environment(outcomes);
                Ok(None)
            }
            WebEffect::AwaitBrowserExitBeforeCleanup => {
                self.host.close();
                self.the_controller_has_been_told_nothing();
                self.the_controller_went(outcomes);
                self.waiting = Some((
                    BrowserWait::Teardown,
                    Instant::now() + BROWSER_EXIT_DEADLINE,
                ));
                Ok(None)
            }
            WebEffect::ReleaseUserDataFolder => {
                self.waiting = None;
                let _ = compositor.detach_web_visual(self.address.page);
                outcomes.push(WebOutcome::Gone);
                Ok(None)
            }
        }
    }

    /// **The host's own door on the way out, with no exception left in it**
    /// (§7.43).
    ///
    /// Answers the address to hand the engine, or `None` when the door refused —
    /// in which case the seat is already wearing the refusal's card.
    ///
    /// The clause this closes was written into the arm above as a fact and was
    /// not one: 「an ordinary address has no mint and was gated at its call site
    /// by `webnav::address_bar`」. `open_development_web_page` is a call site
    /// that does not, and every caller that *does* gate answers a refusal by
    /// opening no page at all — so an address the door turned away arrived here
    /// unasked and left through `ICoreWebView2::Navigate`. Gate 5 photographed
    /// what that looks like: `file:` and `mailto:` each drew a card, because the
    /// engine reports *those* back as a cancelled `NavigationStarting` and the
    /// gate inside that callback wrote the reason down; `javascript:` drew
    /// nothing, because Chromium refuses a script URL handed to its navigation
    /// API without ever raising the event this window learns refusals from. One
    /// scheme's card therefore depended on the engine's willingness to report
    /// it, which is not a property of the refusal.
    ///
    /// **Asked as the engine's own door would ask it.**
    /// [`navigation_starting`] is the same rule the callback runs, so a mint is
    /// honoured exactly once and a URL with no mint behind it faces the
    /// allowlist alone; a search cannot come out of that origin, which is what
    /// makes every non-`Navigate` answer here a [`Refusal`] a card can spell.
    /// Minted targets keep the stricter door they have always had — a mismatch
    /// there is this program disagreeing with itself, not an address a reader
    /// asked for, and it stays a fault rather than becoming a card that blames
    /// them for it.
    fn issue(
        &mut self,
        url: &str,
        minted: &Mint,
        outcomes: &mut Vec<WebOutcome>,
    ) -> Result<Option<String>, String> {
        // **A local file is not opened on an engine that cannot police it**
        // (R2-16). The gates are what make a previewed document a document
        // rather than a program with the reader's disk under it, so a build
        // that could not be given them opens no file at all — and says which
        // one it could not be given, because "this did not work" and "your
        // WebView2 is too old to do this safely" are two different things to
        // the person looking at the empty pane.
        if matches!(minted, Mint::File(_)) && !self.guards.all_stand() {
            self.fault = Some(WebFault::GuardsUnavailable {
                detail: self.guards.missing().join(", "),
            });
            outcomes.push(WebOutcome::Refused(url.to_owned()));
            return Ok(None);
        }
        let verdict = if *minted == Mint::Nothing {
            navigation_starting(url, &Mint::Nothing)
        } else {
            check(url, Origin::HostMinted(minted))
        };
        match verdict {
            // Where the door names a different string it is the normalised form
            // of this one, and going where the door said is what the engine-side
            // gate does with its own `CancelAndNavigateTo`.
            Decision::Navigate(target) => Ok(Some(target)),
            Decision::Refuse(why) if *minted == Mint::Nothing => {
                self.was_refused(url.to_owned(), why, outcomes);
                Ok(None)
            }
            verdict => Err(format!(
                "the host declined to issue its own navigation to {url}: {verdict:?}"
            )),
        }
    }

    /// **One refused address, one card, whichever door refused it** (§7.43).
    ///
    /// The card is for a URL the **seat** was handed, not for a link inside a
    /// page: §7.1.5g ⑤ says a link this window will not follow does nothing and
    /// says so in the foot, and there is a page standing there to say it over.
    /// What tells the two apart is whether anything ever committed here.
    ///
    /// The reason travels out either way, because `diagnostics.log` is where a
    /// refusal that drew no card has to be readable.
    fn was_refused(&mut self, url: String, why: Refusal, outcomes: &mut Vec<WebOutcome>) {
        if self.page.url.is_empty() {
            self.fault = Some(WebFault::Blocked {
                url: url.clone(),
                refusal: why,
            });
        } else {
            // The page stands and the row names it again, not the address it would not go to.
            self.machine.on_navigation_settled();
        }
        outcomes.push(WebOutcome::Refused(url));
    }

    /// **Ask the old browser to go, and start the clock that says it went** —
    /// the first half of a rebuild for a new runtime build.
    ///
    /// Its own method rather than three lines inside an arm because the arm is
    /// the one place in this file a compositor is needed and this half needs
    /// none, so this is the half a test can walk through.
    ///
    /// **A second notice while the first browser is still being waited for
    /// changes nothing.** Closing an already-closed controller is harmless, but
    /// re-arming the wait is not: it pushes the deadline out by another
    /// [`BROWSER_EXIT_DEADLINE`] every time Evergreen speaks, and the deadline
    /// is the only backstop on the graceful path, where the obituary does not
    /// come at all.
    fn ask_the_browser_to_go_before_a_rebuild(&mut self, outcomes: &mut Vec<WebOutcome>) {
        if matches!(self.waiting, Some((BrowserWait::Rebuild, _))) {
            return;
        }
        self.host.close();
        self.the_controller_has_been_told_nothing();
        self.the_controller_went(outcomes);
        self.waiting = Some((BrowserWait::Rebuild, Instant::now() + BROWSER_EXIT_DEADLINE));
    }

    /// **Whether this seat may ask for one more environment for the same
    /// runtime update** — and, when it may not, the card that says so.
    ///
    /// The bound is [`REBUILDS_BEFORE_THE_CARD`] and the budget is spent per
    /// rebuild, not per seat: a controller answering puts it back (see
    /// `digest`). A seat that has used it up stops asking and wears the card
    /// every other "there is no engine on this seat" wears — one sentence, one
    /// verb, and the verb is the one that asks for the engine again — because a
    /// pane that has quietly given up is the shape this whole path exists to
    /// end.
    fn may_rebuild_for_a_new_version(&mut self, outcomes: &mut Vec<WebOutcome>) -> bool {
        self.rebuilds_for_a_new_version += 1;
        if self.rebuilds_for_a_new_version <= REBUILDS_BEFORE_THE_CARD {
            return true;
        }
        self.the_engine_did_not_start(
            format!(
                "the browser runtime was updated under this page and the engine did not come \
                 back after {REBUILDS_BEFORE_THE_CARD} attempts"
            ),
            outcomes,
        );
        false
    }

    /// **Ask for the engine, and start the clock that answers for it** — the
    /// one door (§7.36).
    ///
    /// Three callers: a seat being opened, a browser that died being rebuilt,
    /// and a runtime update being adopted. All three ask the same question, so
    /// all three get the same two answers — the clock when the ask was taken,
    /// [`Self::the_engine_did_not_start`] when it was refused where it stood.
    /// It reports nothing itself, so a refusal is never *only* a log line.
    fn start_environment(&mut self, outcomes: &mut Vec<WebOutcome>) {
        // **An endpoint is asked for its opener alone** (ticket 20, Codex's review P2): a seat
        // whose opener went while it could not move — its run ended while a runtime update's
        // rebuild waited for the old browser, say — starts as a fresh Blank of the person's,
        // whichever road starts it (that rebuild, a crash's, a Restart), and never again the
        // endpoint-bearing request nobody may be told about.
        if self.environment.endpoint() && self.opener.is_none() {
            match self.the_persons_fresh_blank() {
                Ok(fresh) => self.environment = fresh,
                Err(error) => {
                    self.the_engine_did_not_start(error, outcomes);
                    return;
                }
            }
        }
        let generation = self.machine.generation();
        let environment = self.environment.clone();
        // **Its own station** (ticket 43): the first page in the process
        // spends the loader and the browser's launch request here, inside
        // whichever gesture asked for the page.
        //
        // An owner-thread door (`doors::WebEnvironment`, whose station the meter enters): a
        // refusal is the engine not starting, as a refused creation call is.
        let asked = admitted::<doors::WebEnvironment, _>(|token| {
            self.host
                .request_environment(token, &environment, generation)
        })
        .unwrap_or_else(|refused| Err(refused.to_string()));
        match asked {
            Ok(()) => self.engine_owes_an_answer = Some(Instant::now() + ENGINE_START_DEADLINE),
            Err(error) => self.the_engine_did_not_start(error, outcomes),
        }
    }

    /// **The engine is not going to run here, and this is the one place that
    /// says which card says so** (§7.36).
    ///
    /// Three doors reach it and they are the three ways the answer can arrive:
    /// the creation call failing where it stands, its callback arriving with an
    /// error, and [`ENGINE_START_DEADLINE`] passing with the callback never
    /// having come at all. They are one sentence to a reader — there is no
    /// engine on this seat — so they are one sentence here, and the loader is
    /// what chooses between its two spellings for the reason `digest` records
    /// at length: telling somebody to install what is installed is the worse of
    /// the two mistakes.
    fn the_engine_did_not_start(&mut self, detail: String, outcomes: &mut Vec<WebOutcome>) {
        self.engine_owes_an_answer = None;
        // **And the machine hears it too** (R2-13). The card this raises has
        // one verb and the verb is `WebMachine::restart`, which does nothing
        // from any state but `Failed` — so a card raised without this line was
        // a button that could be pressed and could not fire.
        self.machine.the_engine_did_not_start();
        self.fault = Some(if bt_platform::webview2_runtime_version().is_err() {
            WebFault::RuntimeMissing {
                detail: detail.clone(),
            }
        } else {
            WebFault::EngineDidNotStart {
                detail: detail.clone(),
            }
        });
        outcomes.push(WebOutcome::Fault(detail));
    }

    /// The clock the deadline door is hung on. **The only backstop on the
    /// graceful path**, where `ProcessFailed` does not come at all and
    /// `BrowserProcessExited` came late once in eight and not at all once in
    /// eight.
    pub(crate) fn tick(
        &mut self,
        now: Instant,
        compositor: &impl CompositorDoor,
    ) -> Vec<WebOutcome> {
        let mut silent = self.engine_that_said_nothing(now);
        if !silent.is_empty() {
            // A spare whose engine never answered is retired, not left wearing a card nobody sees
            // (ticket 60, SW-1): the same filter `drive` applies.
            if let Recovered::Retire(why) = recovery_under(self.policy, WebEffect::Ignore, true) {
                self.retire_parked(why, compositor, &mut silent);
            }
            return silent;
        }
        let Some((kind, deadline)) = self.waiting else {
            return Vec::new();
        };
        if now < deadline {
            return Vec::new();
        }
        self.waiting = None;
        let mut outcomes = Vec::new();
        let effect = match kind {
            BrowserWait::Teardown => self.machine.on_cleanup_deadline(),
            BrowserWait::Rebuild => WebEffect::RebuildForNewVersion,
        };
        self.apply(effect, compositor, &mut outcomes);
        outcomes
    }

    /// **The silent failure's own door** (§7.36).
    ///
    /// An engine that neither fails nor calls back leaves a seat with no card
    /// and nothing to print, which is exactly what gate 5 photographed on the
    /// machine with no runtime — and it is also the shape `w0p-evidence.md`
    /// §3.4 measured for an environment built over a folder the old browser
    /// still held. There is no error to report because nobody reported one, so
    /// the clock is what reports it.
    ///
    /// Its own method, and one that takes nothing but the time, because that is
    /// the whole of what it needs: [`WebSeat::tick`]'s other half needs a
    /// compositor and this half does not, and a door that can be opened without
    /// a window is a door a test can walk through.
    fn engine_that_said_nothing(&mut self, now: Instant) -> Vec<WebOutcome> {
        let Some(deadline) = self.engine_owes_an_answer else {
            return Vec::new();
        };
        if now < deadline {
            return Vec::new();
        }
        let mut outcomes = Vec::new();
        self.the_engine_did_not_start(
            String::from("the WebView2 engine was asked for and never answered, either way"),
            &mut outcomes,
        );
        outcomes
    }

    /// When the window next has to come back and look at the clock.
    ///
    /// The earlier of the two, because a deadline nobody comes back for is not
    /// a deadline: the window sleeps until the soonest thing it owes.
    pub(crate) fn next_deadline(&self) -> Option<Instant> {
        let browser = self.waiting.map(|(_, deadline)| deadline);
        match (browser, self.engine_owes_an_answer) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (only, None) | (None, only) => only,
        }
    }

    fn action_for(&self, chord: WebChord) -> Option<Action> {
        claim_for(&self.claims, chord).map(|claim| claim.action)
    }

    /// Put the page where the seat is, or take it off the glass — and say
    /// whether a **floor** now stands at that rectangle.
    ///
    /// One call sets the engine's bounds, the visual's offset and its clip; the
    /// frame that follows publishes all three in the same `Commit`, which is the
    /// whole reason the visual path exists — the WebView2 spike measured zero
    /// seam here against 4–10 px of tearing on the child-window path.
    ///
    /// The answer is what the caller cuts the hole on: `true` means this seat's
    /// rectangle has ground under it right now. See [`Self::stand_on_the_floor`].
    pub(crate) fn place(
        &mut self,
        compositor: &impl CompositorDoor,
        presence: WebPresence,
        bounds: Option<WebBounds>,
        cover: &[[f32; 4]],
    ) -> Result<bool, String> {
        self.wanted = presence;
        // **And where the window is standing on top of it** (M4-3). A third
        // fact about the same rectangle, cached beside the other two for the
        // same reason: this is read every frame and changes on almost none of
        // them.
        if self.wanted_cover != cover {
            self.wanted_cover = cover.to_vec();
        }
        // **The rectangle is not the presence** (W2 slice ③). A seat's rectangle
        // exists whenever its pane does; whether the page is *on the glass* is a
        // second question, answered by a modal and by which tab is in front. They
        // were one answer while a window held one page, because the only page
        // there was was the one you were looking at.
        if let Some(bounds) = bounds {
            self.wanted_bounds = Some(bounds);
        }
        let floored = self.stand_on_the_floor(compositor)?;
        // **An adopted page's address goes with its first bounds, and only then** (ticket 60,
        // SW-5). `bounded` is what the engine was told in *this* window — the spare's own
        // rectangle was cleared with the address — so the one `Navigate` is issued against the
        // target's size, through the common mint and guard path, and never again after it.
        if self.bounded.is_some() {
            let effect = self.machine.release_on_bounds();
            if effect != WebEffect::Ignore {
                let mut outcomes = Vec::new();
                self.apply(effect, compositor, &mut outcomes);
                self.owed.extend(outcomes);
            }
        }
        Ok(floored)
    }

    /// **The floor, then the page, then the visibility — in that order, on
    /// every path that puts this seat on the glass** (user ruling, 2026-08-25).
    ///
    /// The placement used to live inside [`Self::apply_presence`], behind that
    /// method's first line: `if !self.host.has_controller() { return Ok(()) }`.
    /// So a page that had been asked for but whose engine had not arrived was
    /// placed nowhere at all — while `bt_app::Runtime::sync_web_page` was
    /// already cutting the hole for it every frame, because a seat's rectangle
    /// is a fact about the layout and owes the browser nothing. Measured on the
    /// machine (release, cold profile): twelve presented frames of hole with no
    /// engine, 403 ms, and a magenta board behind the window photographed
    /// filling the whole pane body for 426 ms.
    ///
    /// So placing is taken out from behind the engine's gate and made this
    /// method, which every door goes through. It returns whether the floor
    /// stands, and the hole is cut on that answer and on nothing else.
    ///
    /// [`Self::placed`] is why this is cheap enough to run every frame: a
    /// placement that has not moved is not made again, exactly as a size that
    /// has not changed is not re-sent.
    ///
    /// **And a page that leaves the glass says so** (§7.14d, user report
    /// 2026-09-05). The hidden arm used to do nothing at all, on the reading
    /// that a page nobody can see costs nothing wherever its visuals are. That
    /// reading is wrong about the *floor*: it is an opaque slab of the window's
    /// ground colour, it is under every page opened after this one, and it was
    /// last placed by the frame that last showed this page. Left standing it is
    /// `--termbg` painted over a page that is on the glass — a band down one
    /// side of a pane, or the whole pane, depending on how the two rectangles
    /// lie. So both arms go through [`placement_owed`] and both arms tell the
    /// compositor.
    fn stand_on_the_floor(&mut self, compositor: &impl CompositorDoor) -> Result<bool, String> {
        if let Some(placement) = placement_owed(self.wanted, self.placed) {
            match placement {
                // A hidden page has no rectangle to stand anything on, the
                // caller cuts no hole for it, and its pair comes off the glass.
                WebPresence::Hidden => compositor.hide_web_visual(self.address.page)?,
                WebPresence::Shown(bounds) => compositor.place_web_visual(
                    self.address.page,
                    (bounds.x, bounds.y),
                    (0.0, 0.0, bounds.width as f32, bounds.height as f32),
                )?,
            }
            // Only once the call has returned: the cache says "the compositor
            // was told this", and a refusal told it nothing.
            self.placed = Some(placement);
        }
        // **What the window is standing over, on the same clock** (M4-3).
        // Outside the placement's own gate because the two move separately: a
        // menu opens across a page that has not moved a pixel, and a page moves
        // under chrome that has not. Told only when it changes, which is the
        // discipline every other door in this method keeps.
        if self.told_cover.as_deref() != Some(self.wanted_cover.as_slice()) {
            compositor.set_page_cover(self.address.page, &self.wanted_cover)?;
            self.told_cover = Some(self.wanted_cover.clone());
        }
        self.apply_presence()?;
        Ok(matches!(self.wanted, WebPresence::Shown(_)))
    }

    /// **The window this page stands in is at this scale factor now.**
    ///
    /// Recorded whether or not there is a controller to tell, for
    /// [`Self::wanted_bounds`]'s reason: the engine is told at the first moment
    /// there is one, and never left to find out.
    ///
    /// Told *here* and not on the next frame, because the fact has already
    /// happened: the window has been carried onto another display, and a page
    /// that waited for a frame would be a page rastered for the display it left
    /// for as long as nothing asked this window to draw.
    pub(crate) fn set_device_scale(&mut self, scale: f64) -> Result<(), String> {
        self.scale = scale;
        self.apply_rasterization()
    }

    /// Tell the engine how many device pixels one CSS pixel is, if there is an
    /// engine and it does not know already.
    ///
    /// The rule is [`rasterization_owed`]'s and the reason the host says it at
    /// all is [`Self::scale`]'s. Two callers: the window's own DPI reconciliation
    /// through [`Self::set_device_scale`], and [`Self::apply_presence`], which
    /// is what covers the controller that did not exist when the display
    /// changed.
    fn apply_rasterization(&mut self) -> Result<(), String> {
        if !self.host.has_controller() {
            return Ok(());
        }
        let Some(scale) = self.rasterization_owed() else {
            return Ok(());
        };
        self.host.set_rasterization_scale(scale)?;
        // Only once the call has returned, as everywhere else here: the cache
        // says "the engine was told this", and a refusal told it nothing.
        self.rastered = Some(scale);
        Ok(())
    }

    /// **What this seat's engine is owed about pixels now** — [`raster_scale`]
    /// of the window's scale and the committed document, against what the
    /// engine was last told. The one reading [`Self::apply_rasterization`] acts
    /// on.
    fn rasterization_owed(&self) -> Option<f64> {
        rasterization_owed(raster_scale(self.scale, self.document), self.rastered)
    }

    /// **The page committed to an address**: if that changed what kind of
    /// document this seat holds, the engine is owed a new scale, said at once —
    /// the same sentence a display change says ([`Self::set_device_scale`]),
    /// because to the engine it is the same fact.
    fn document_committed(&mut self, uri: &str) -> Result<(), String> {
        let served = self
            .served
            .as_ref()
            .filter(|(answered, _)| bt_platform::same_resource(answered, uri))
            .map(|(_, content_type)| content_type.as_str());
        let document = web_document(uri, served);
        if document == self.document {
            return Ok(());
        }
        self.document = document;
        self.apply_rasterization()
    }

    /// What the window last asked of this page — read by the placement's own
    /// trace station so that a line is written when the answer *moves* and not
    /// sixty times a second while it stands still.
    pub(crate) fn wanted(&self) -> WebPresence {
        self.wanted
    }

    /// A native page's controller can arrive underneath an unchanged GPU hole.
    /// Its lifecycle and placement still owe the shared compositor a commit.
    pub(crate) fn present_state(&self) -> (u64, WebState, bool, WebPresence) {
        (
            self.machine.generation(),
            self.machine.state(),
            self.host.has_controller(),
            self.wanted,
        )
    }

    /// **The window this page stands in has moved** — see
    /// [`crate::Runtime::window_moved`], which is the one caller and carries the
    /// argument for why this is not the same fact as [`Self::place`].
    pub(crate) fn parent_window_moved(&self) -> Result<(), String> {
        self.host.notify_parent_window_moved()
    }

    /// Tell the engine how big it is and whether it is on the glass, if there is
    /// an engine and it does not know already.
    ///
    /// **No compositor**, since 2026-08-25: where the page *is* belongs to
    /// [`WebSeat::stand_on_the_floor`], which runs whether or not this method
    /// has anything to say. Taking the argument away is what keeps that true —
    /// a placement cannot be added back in here without someone noticing.
    fn apply_presence(&mut self) -> Result<(), String> {
        if !self.host.has_controller() {
            return Ok(());
        }
        // **The scale before the size, on every path including the first.** The
        // rectangle is physical (`USE_RAW_PIXELS`) and the scale is what divides
        // it into the CSS pixels the page lays out in, so a controller given the
        // second without the first lays out once against a ratio nobody chose,
        // and nothing here corrects it afterwards: the engine's own detection is
        // off, because this window is the authority. See [`Self::scale`].
        self.apply_rasterization()?;
        // **A page is given its size even while it is hidden**, and this is slice
        // ①'s own sentence — "the engine has to be given its size before it is
        // given a URL" — meeting the case slice ③ created. A page can now be born
        // on a tab nobody is looking at (a restored window with two of them) or
        // behind a modal (the restore prompt is up at launch), and a page whose
        // controller was never sized loads against zero by zero. Measured: such a
        // page never committed at all, so the seat had no identity, no pool row
        // and nothing in `session.json`.
        if let Some(bounds) = self.wanted_bounds
            && self.bounded != self.wanted_bounds
        {
            let was = self.bounded;
            self.host
                .set_bounds(bounds.x, bounds.y, bounds.width, bounds.height)?;
            self.bounded = Some(bounds);
            // **`BT_WEB_TRACE`'s sixth station** — the rectangle the *engine* was
            // given, which is the one number the fifth station could not see. The
            // `place` line says where the window put the pane; this says what the
            // page inside it was sized to. The 2026-09-05 report (§7.14d) was a
            // pane drawn in a band, and the first thing it needed was to know
            // whether those two had come apart — this is what let the answer be
            // "they never did, over a dozen paths", which is what sent the hunt
            // to the floor instead of to the rectangle. Written only when it
            // moves, on this method's own cache, so a still page is silent here.
            crate::web_trace::line(|| {
                format!(
                    "bounds {} x={} y={} w={} h={} was={} shown={}",
                    crate::web_trace::seat(self.address.page),
                    bounds.x,
                    bounds.y,
                    bounds.width,
                    bounds.height,
                    was.map_or_else(
                        || String::from("none"),
                        |old| format!("{},{},{}x{}", old.x, old.y, old.width, old.height)
                    ),
                    u8::from(matches!(self.wanted, WebPresence::Shown(_))),
                )
            });
        }
        if self.presence == Some(self.wanted) {
            return Ok(());
        }
        // Visibility only. **Where** the page is was settled by
        // [`Self::stand_on_the_floor`] before this was called, on every path,
        // so that a page is never made visible at a rectangle it has not been
        // given — and so that a page with no engine is still given one.
        //
        // **The cache is written after the engine took it, never before.** The
        // guard above is what keeps this method quiet, so a value written for a
        // call that then failed is a value never said again: one refused
        // `SetIsVisible` and the seat believes the page is on the glass while
        // the engine believes it is not, for the rest of the session. Recorded
        // after the call, the next frame simply says it again.
        let told = match self.wanted {
            WebPresence::Hidden => {
                // **A photograph in flight when the page leaves the glass is a
                // photograph that never arrives** (§7.8 ⑩). It is the same
                // measured fact the whole capture lane stands on, met from the
                // other side: `CapturePreview` does not complete for a hidden
                // WebView, and a modal can rise in the eighty milliseconds
                // between the call and the answer. Left standing, this flag
                // would refuse every future ask for this seat — a page that
                // could never be photographed again, and so a pane that would
                // be blank behind every dialog for the rest of its life.
                // `web_thumb::WebThumbs::due` lets go of the store's half of the
                // same ask on the same transition.
                self.capturing = false;
                self.host.set_visible(false)
            }
            WebPresence::Shown(_) => self.host.set_visible(true),
        };
        told?;
        self.presence = Some(self.wanted);
        Ok(())
    }

    // ── Moving one seat to another window (F1a) ────────────────────────────

    /// **Where this seat lives.** Read by everything that builds a controller.
    #[cfg(test)]
    pub(crate) fn address(&self) -> SeatAddress {
        self.address
    }

    /// **Move this seat, and the live page on it, into another window.**
    ///
    /// The narrow contract `plan.md`'s v3 增补 names: `WebSeat` caches its own
    /// seat key and HWND, so moving only the window's map entry would leave the
    /// *next* rebuild — a browser crash, an Evergreen update, a failed handoff —
    /// asking for a controller on the window this page has left. This is the one
    /// door that writes that cache, and it writes it in the same call that moves
    /// the page.
    ///
    /// # Three phases, and only the middle one can half-happen
    ///
    /// **Prepare** builds the target window's visual: it can fail, and when it
    /// does nothing has been asked of the controller at all. **The platform
    /// handoff** is [`bt_platform::WebHost::rehost`], every step of which has a
    /// written compensation. **The model commit** is this function's own last
    /// few lines — the address, the presence caches and the source window's now
    /// empty visual — and by the time it runs there is nothing left that can
    /// fail.
    ///
    /// # What the old window is owed first
    ///
    /// A page that was mid-drag believes buttons are down and the pointer is
    /// inside it. Both are facts about a window it is leaving, so both are
    /// settled against the old host before the parent changes: every held button
    /// is released and the pointer is moved out of the page — which is how this
    /// product says "leave" at all, `SendMouseInput(LEAVE)` being refused by the
    /// engine in every spelling (`w0p-evidence.md` §1 gate 3).
    ///
    /// # Focus follows the tab
    ///
    /// `take_focus` puts the keyboard back into the page in its new window. The
    /// caller passes it when the moved tab is the one in front, because a person
    /// whose hand just carried this page somewhere has said where they are
    /// looking.
    pub(crate) fn rehost(
        &mut self,
        from: &impl CompositorDoor,
        to: &impl CompositorDoor,
        address: SeatAddress,
        take_focus: bool,
        outcomes: &mut Vec<WebOutcome>,
    ) -> RehostReport {
        if address == self.address {
            return RehostReport::AddressOnly;
        }
        // Prepare. The one resource that must exist before the controller is
        // touched, and the one whose failure costs the source window nothing.
        if let Err(error) = to.attach_web_visual(address.page) {
            return RehostReport::SourceKept(error);
        }
        // A seat whose controller has not arrived — or has already gone — has no
        // page to hand over and still has to follow its tab. Its next controller
        // is built on the window it is in now, which is exactly what moving the
        // address means.
        if !self.host.has_controller() {
            self.adopt(from, address);
            return RehostReport::AddressOnly;
        }
        self.settle_input_for_handoff();
        let rect = self
            .bounded
            .or(self.wanted_bounds)
            .map_or((0, 0, 0, 0), |bounds| {
                (bounds.x, bounds.y, bounds.width, bounds.height)
            });
        let visible = matches!(self.wanted, WebPresence::Shown(_));
        // An owner-thread door (`doors::WebRehost`): the walk and its commits are one admission.
        // A refusal is the shape `rehost` answers before its first step — nothing moved, nothing
        // to compensate — so the page stays where it was.
        // Both trees are the platform's or the page cannot be walked between them: a tree that is
        // not (the test suite's headless window) keeps the page where it is, as a refusal does.
        let kept = |error: String| bt_platform::RehostOutcome::KeptSource {
            failed_at: bt_platform::RehostStep::Hide,
            error,
            compensation: bt_platform::RehostCompensation::default(),
        };
        let outcome = match from
            .page_tree()
            .and_then(|from| Ok((from, to.page_tree()?)))
        {
            Ok((from_tree, to_tree)) => admitted::<doors::WebRehost, _>(|token| {
                from_tree.rehost(
                    &to_tree,
                    token,
                    &mut self.host,
                    (self.address.page, self.address.window),
                    (address.page, address.window),
                    rect,
                    visible,
                )
            })
            .unwrap_or_else(|refused| kept(refused.to_string())),
            Err(error) => kept(error),
        };
        match outcome {
            bt_platform::RehostOutcome::Moved => {
                self.adopt(from, address);
                if take_focus {
                    let _ = self.host.focus_page();
                }
                RehostReport::Moved
            }
            bt_platform::RehostOutcome::KeptSource {
                failed_at, error, ..
            } => {
                // The target's visual was built for a page that is not coming.
                let _ = to.detach_web_visual(address.page);
                RehostReport::SourceKept(format!("{failed_at:?}: {error}"))
            }
            bt_platform::RehostOutcome::Lost {
                failed_at,
                error,
                compensation_error,
            } => {
                // **The address moves first.** The rebuild that follows asks for
                // a controller, and the whole of this branch is that it must ask
                // for one on the window the person put the tab in.
                self.adopt(from, address);
                let effect = self.machine.on_rehost_lost();
                self.apply(effect, to, outcomes);
                RehostReport::Rebuilding(format!(
                    "{failed_at:?}: {error}; the compensation failed too: {compensation_error}"
                ))
            }
        }
    }

    /// The model commit, plus the source window's now empty visual.
    ///
    /// The detach is best-effort and deliberately last: an empty visual left in
    /// a tree costs nothing on screen, and a page that has already arrived
    /// somewhere else must not be reported as not having moved.
    fn adopt(&mut self, from: &impl CompositorDoor, address: SeatAddress) {
        let _ = from.detach_web_visual(self.address.page);
        let _ = admitted::<doors::CompositorCommit, _>(|token| from.commit(token));
        self.take_address(address);
    }

    /// **This seat is now that seat, in that window** — the whole of the model
    /// commit, and the half that needs no compositor.
    ///
    /// Every cache goes with the address, because each of them records what
    /// *the old window* had already been told. Left standing, the next frame
    /// would decide it had nothing to say and the page would sit at the old
    /// window's rectangle inside the new one — and, since 2026-08-25, its floor
    /// would be a floor in a window it has left and its raster would be sized
    /// for a display it may not be on.
    fn take_address(&mut self, address: SeatAddress) {
        self.address = address;
        self.label.set(address.page);
        self.the_controller_has_been_told_nothing();
        // And the floor, which answers for a visual rather than for a
        // controller: this seat's pair is in another window's tree now.
        self.placed = None;
    }

    /// **Whatever this seat's controller had been told, it is not true of the
    /// next one.**
    ///
    /// Three caches exist so that a frame which changed nothing issues no calls,
    /// and all three answer for a *controller*: the rectangle it was given, the
    /// visibility it was given, and the device scale it was given. A controller
    /// that has gone — closed for a rebuild, taken down with its browser, or
    /// left behind in another window — takes all three with it, and a cache that
    /// outlived it would decide there was nothing to say to an engine that has
    /// been told nothing. That is the zero-by-zero page
    /// [`Self::apply_presence`] describes from the other end, and since the DPI
    /// authority landed it is also a page rastered for a display this window may
    /// no longer be on.
    ///
    /// [`Self::placed`] is deliberately not here: it answers for the
    /// compositor's visual, which a rebuild does not touch. The one place the
    /// pair changes clears it — see `InstallEvents` — and so does the one place
    /// the window changes.
    fn the_controller_has_been_told_nothing(&mut self) {
        self.presence = None;
        self.bounded = None;
        self.rastered = None;
        // **And this window has been told nothing either** (user ruling
        // 2026-08-27; §7.23 ⑩). The three fields above record what a controller
        // was told; this one records what a controller *said*, and a controller
        // that no longer exists has said nothing. A speaker left burning on a
        // tab whose browser has just been rebuilt would be a mark pointing at a
        // silence — and the only door out of it would be a second crash.
        self.playing_audio = false;
    }

    /// Give the window being left a page that believes nothing is pressed and
    /// the pointer is elsewhere.
    fn settle_input_for_handoff(&mut self) {
        use bt_platform::WebMouseEvent as Event;
        use bt_platform::web_mouse_buttons as bit;
        for (mask, up) in [
            (bit::LEFT, Event::LeftUp),
            (bit::RIGHT, Event::RightUp),
            (bit::MIDDLE, Event::MiddleUp),
            (bit::X1, Event::XUp(1)),
            (bit::X2, Event::XUp(2)),
        ] {
            if self.buttons & mask != 0 {
                self.buttons &= !mask;
                let _ = self.host.send_mouse(up, (-1, -1), self.buttons);
            }
        }
        // Outside the page on both axes, which is this product's only working
        // spelling of "the pointer left".
        let _ = self
            .host
            .send_mouse(Event::Move, (-1, -1), bt_platform::web_mouse_buttons::NONE);
        // A press that was interrupted by a window change is not half of a
        // double click.
        self.last_left_press = None;
    }

    /// Where the page is this frame, or `None` when it is not on the glass.
    ///
    /// What the engine has been *told*, not what the window last wished: a
    /// pointer is forwarded in the coordinates the page believes it occupies,
    /// and those are the ones it was given.
    pub(crate) fn shown_at(&self) -> Option<WebBounds> {
        match self.presence {
            Some(WebPresence::Shown(bounds)) => Some(bounds),
            Some(WebPresence::Hidden) | None => None,
        }
    }

    /// **A seat standing shown at `bounds` with no engine behind it**, for a test that needs the
    /// page layer under the pointer and nothing a page does.
    #[cfg(test)]
    pub(crate) fn shown_without_an_engine(bounds: WebBounds) -> Self {
        let mut seat = rehost_address_tests::detached(SeatAddress {
            page: rehost_address_tests::page(1, 99),
            window: rehost_address_tests::window(0x77),
        });
        seat.presence = Some(WebPresence::Shown(bounds));
        seat
    }

    /// **The same seat, on `environment`'s browser profile** — a test's page that another window
    /// holds on a named profile, with no engine behind it.
    #[cfg(test)]
    pub(crate) fn shown_on_profile(
        bounds: WebBounds,
        environment: bt_platform::EnvironmentRequest,
    ) -> Self {
        let mut seat = Self::shown_without_an_engine(bounds);
        seat.environment = environment;
        seat
    }

    /// **The same seat, an agent's Blank browser** (0.5.0 ticket 20): `pane`, opened by `opener`
    /// on `environment`, with no engine behind it.
    #[cfg(test)]
    pub(crate) fn shown_for_an_agent(
        bounds: WebBounds,
        pane: BrowserPaneId,
        opener: BrowserOpener,
        environment: bt_platform::EnvironmentRequest,
    ) -> Self {
        let mut seat = Self::shown_on_profile(bounds, environment);
        seat.pane = pane;
        seat.opener = Some(opener);
        seat.opened_by_an_agent = true;
        seat.opening = Some(None);
        seat.agents_browsing.set(true);
        seat
    }

    /// Whether this seat's environment asks its browser for a debugging endpoint.
    pub(crate) fn asks_an_endpoint(&self) -> bool {
        self.environment.endpoint()
    }

    /// **This seat's engine up and its page landed on `url`**, through the machine's own roads and
    /// the engine's own completion as a live seat digests it: what the seat said, its commit among
    /// it.
    #[cfg(test)]
    pub(crate) fn landed_at(&mut self, url: &str) -> Vec<WebOutcome> {
        let _ = self.machine.request(url);
        let generation = self.machine.generation();
        let _ = self.machine.on_environment(generation, true);
        let _ = self.machine.on_controller(generation, true);
        let _ = self.machine.on_events_installed(generation);
        let mut outcomes = Vec::new();
        self.digest(
            &bt_platform::WebEvent::NavigationCompleted {
                uri: url.to_owned(),
                success: true,
                status: 0,
                http_status: Some(200),
                issued: None,
            },
            &mut outcomes,
        );
        outcomes
    }

    /// **The same seat, wearing the card of an engine that would not come up** — a test's pane
    /// that holds a seat but no page, without a machine that has to fail to start one.
    #[cfg(test)]
    pub(crate) fn shown_whose_engine_did_not_start(bounds: WebBounds) -> Self {
        let mut seat = Self::shown_without_an_engine(bounds);
        seat.fault = Some(WebFault::EngineDidNotStart {
            detail: "a test's engine that did not start".to_owned(),
        });
        seat
    }

    /// Forward one mouse event. `window_point` is in the window's client area,
    /// in physical pixels; the translation into the page's own space happens
    /// here and nowhere else.
    ///
    /// **A point outside the bounds is deliberately still forwarded.** That is
    /// how a page is told the pointer left it: `SendMouseInput(LEAVE)` is
    /// refused by the engine in all three spellings the API allows —
    /// `E_INVALIDARG` whatever coordinates and button mask it is given
    /// (`w0p-evidence.md` §1 gate 3) — and a move to a point outside the
    /// rectangle is the substitute the same gate measured working.
    pub(crate) fn send_mouse(
        &mut self,
        event: bt_platform::WebMouseEvent,
        window_point: (i32, i32),
        now: Instant,
    ) -> Result<(), String> {
        let Some(bounds) = self.shown_at() else {
            return Ok(());
        };
        let point = (window_point.0 - bounds.x, window_point.1 - bounds.y);
        let event = self.upgrade_to_double_click(event, window_point, now);
        #[cfg(test)]
        self.heard.push(event);
        // The mask the engine is handed describes the state **including** this
        // event, which is what a Win32 mouse message carries: a press arrives
        // with its own bit set and a release arrives with it already clear.
        if let Some((bit, down)) = button_bit(event) {
            if down {
                self.buttons |= bit;
            } else {
                self.buttons &= !bit;
            }
        }
        self.host.send_mouse(event, point, self.buttons)
    }

    /// A second left press in the same place, soon enough, is a double click.
    ///
    /// The interval is the window's own [`crate::MULTI_CLICK_INTERVAL`] rather
    /// than a number of this module's, so that a double click on a page and a
    /// double click on a tab are the same gesture to the same hand. The slop is
    /// six physical pixels: a hand that has moved further than that between two
    /// presses meant two presses.
    fn upgrade_to_double_click(
        &mut self,
        event: bt_platform::WebMouseEvent,
        window_point: (i32, i32),
        now: Instant,
    ) -> bt_platform::WebMouseEvent {
        if event != bt_platform::WebMouseEvent::LeftDown {
            return event;
        }
        let paired = self.last_left_press.is_some_and(|(at, was)| {
            now.saturating_duration_since(at) <= crate::MULTI_CLICK_INTERVAL
                && (was.0 - window_point.0).abs() <= DOUBLE_CLICK_SLOP
                && (was.1 - window_point.1).abs() <= DOUBLE_CLICK_SLOP
        });
        // A double click consumes its own history, exactly as the tab strip's
        // does: without this a third press would pair with the second.
        self.last_left_press = (!paired).then_some((now, window_point));
        if paired {
            bt_platform::WebMouseEvent::LeftDoubleClick
        } else {
            event
        }
    }

    // ── What the chrome reads, and the verbs it presses (slice ④) ──────────

    /// Everything the head, the foot and the cards draw from.
    pub(crate) fn page(&self) -> &PageFacts {
        &self.page
    }

    /// The card this seat is showing, if it is showing one.
    pub(crate) fn fault(&self) -> Option<&WebFault> {
        self.fault.as_ref()
    }

    /// **The address the row shows, in full** (T-WEB-PANE-ADDRESS, owner's ruling 2026-10-09):
    /// the address asked for while it is on its way or after it failed to load
    /// ([`WebMachine::asked_url`]); otherwise the committed one; otherwise, for a seat whose one
    /// navigation was refused, the refused one. The row draws it (folded to its room) and the
    /// field opens on it, so the two cannot name different addresses.
    pub(crate) fn row_address(&self) -> String {
        if let Some(asked) = self.machine.asked_url() {
            return asked.to_owned();
        }
        if !self.page.url.is_empty() {
            return self.page.url.clone();
        }
        self.fault
            .as_ref()
            .and_then(WebFault::refused_address)
            .unwrap_or_default()
    }

    /// Take the sheet away.
    ///
    /// **Only the sheet.** The four cards that *are* the seat have no Escape and
    /// no other dismissal, because taking one of them away leaves the black hole
    /// a hidden WebView draws — see [`WebFault::stands_over_the_page`].
    pub(crate) fn dismiss_sheet(&mut self) -> bool {
        if self
            .fault
            .as_ref()
            .is_some_and(WebFault::stands_over_the_page)
        {
            self.fault = None;
            return true;
        }
        false
    }

    /// Walk this page's own navigation stack.
    ///
    /// Guarded on what the head is drawing, which is what the reader pressed:
    /// the buttons are dimmed and inert when the stack has no more to give, and
    /// a call that went through anyway would be the window acting on a history
    /// the person is not looking at.
    ///
    /// **Not [`Self::go`]**, which is a different sentence that slice ③ named
    /// first: that one is the one door a *new* address takes into this seat, and
    /// this one asks the page for a place it has already been. Two verbs, two
    /// names.
    pub(crate) fn walk_history(&mut self, forwards: bool) -> Result<(), String> {
        if forwards {
            if !self.page.can_go_forward {
                return Ok(());
            }
            self.host.go_forward()
        } else {
            if !self.page.can_go_back {
                return Ok(());
            }
            self.host.go_back()
        }
    }

    /// The third button: reload, or stop while something is in flight.
    ///
    /// One verb and not two, because it is one button. 「同一秒里刷新钮变停止钮
    /// ,三个钮还是三个钮」.
    /// **The card stays up until something loads.** Clearing it on the press
    /// would blank the seat to the black hole a hidden WebView draws for as long
    /// as the retry takes, which is the one state §7.7 ④ exists to keep off the
    /// glass; the head's mark spins over the card meanwhile, so the retry is
    /// visible without the card having to leave.
    pub(crate) fn reload_or_stop(&mut self) -> Result<(), String> {
        if self.page.loading {
            return self.host.stop();
        }
        self.host.reload()
    }

    /// Open the engine's developer tools on this page.
    pub(crate) fn open_dev_tools(&self) -> Result<(), String> {
        self.host.open_dev_tools()
    }

    /// Go somewhere, because a person typed it or pressed a row that named it.
    ///
    /// **One judgement, and the colour reads the same one** ([`judge_address`]).
    /// A refusal is silent here on purpose: the field says it, in the field, by
    /// turning `--err` (§7.7 ④'s 「说在打字的地方」). A card would be telling a
    /// reader what they are already looking at.
    ///
    /// What the commit did is [`AddressCommit`]; the outcomes it carries are
    /// whatever the state machine had to say about starting a navigation.
    pub(crate) fn go_to(
        &mut self,
        input_ref: &str,
        engine: SearchEngineV1,
        frame: LocalFrame<'_>,
        compositor: &impl CompositorDoor,
    ) -> AddressCommit {
        let (path, page) = match judge_address(input_ref, engine, frame) {
            AddressVerdict::Draft | AddressVerdict::Refuse => return AddressCommit::Refused(None),
            // Through the machine and not straight at the engine: §4's
            // `desired_url` is what a seat that is still coming up remembers, and
            // a navigation issued around it would be one the recovery model never
            // heard of.
            AddressVerdict::Address(target) => {
                let effect = self.machine.request(&target);
                let mut outcomes = Vec::new();
                self.apply(effect, compositor, &mut outcomes);
                return AddressCommit::Taken(outcomes);
            }
            AddressVerdict::LocalPage(path) => (path, true),
            AddressVerdict::Document(path) => (path, false),
        };
        match commit_local(path, page) {
            LocalCommit::Page { mint, url } => {
                AddressCommit::Taken(self.go(&url, mint, compositor))
            }
            LocalCommit::Document(path) => AddressCommit::Document(path),
            LocalCommit::Refused(refusal) => AddressCommit::Refused(refusal),
        }
    }

    /// Whether this text would be navigated to, for the field that has to say so
    /// while it is still being typed.
    ///
    /// **The same door, asked without knocking** — literally the same function,
    /// since the day the two drifted apart cost a reader a red line over this
    /// window's own answer. An empty field is not wrong — it is unfinished — so
    /// it does not light up red.
    pub(crate) fn would_go_to(input: &str, engine: SearchEngineV1, frame: LocalFrame<'_>) -> bool {
        !matches!(judge_address(input, engine, frame), AddressVerdict::Refuse)
    }

    /// **The folder of the local page this seat shows** — the frame a `./` or
    /// `../` spelling typed into its address field stands in ([`LocalFrame`]).
    /// `None` for a seat that shows a web address, or nothing yet.
    pub(crate) fn local_folder(&self) -> Option<PathBuf> {
        let page = crate::webnav::LocalFileUrl::parse(self.identity()?)?;
        page.path().parent().map(Path::to_path_buf)
    }

    /// One notch of `Ctrl`+wheel.
    ///
    /// **`Ctrl`+wheel scales whatever it is over** — over a page it is the
    /// page's zoom, over a terminal it is that pane's text size (ticket 37), and a
    /// picture zooms on the bare wheel — so claiming it over a page takes nothing
    /// from anything.
    ///
    /// **The engine is the authority on where the page is, in both directions**
    /// (user ruling 2026-08-25). The ladder is walked from `ZoomFactor` rather
    /// than from this seat's memory of what it last asked for, because the two
    /// come apart in three ordinary ways: the controller clamps, the page's own
    /// `Ctrl`+`=` moves it without this window hearing a thing, and a seat whose
    /// controller is not up yet takes `SetZoomFactor` and does nothing at all.
    /// What comes back is what the engine settled on, read again afterwards —
    /// and `None` means the page did not move, which is the honest answer at
    /// both ends of the ladder and for a seat with no engine behind it.
    /// **And this seat no longer keeps a `zoom` of its own.** It kept one so
    /// that a notch would not cost a COM read; now that the read is the answer,
    /// a second copy would be a number nothing reads and everything has to
    /// remember to update — the "只写字段 = 死规格" of `docs/CONVENTIONS.md` §3, one
    /// field wide.
    pub(crate) fn zoom_by(&mut self, up: bool) -> Result<Option<f64>, String> {
        let current = self.host.zoom();
        let next = zoom_step(current, up);
        if (next - current).abs() < f64::EPSILON {
            return Ok(None);
        }
        self.host.set_zoom(next)?;
        let settled = self.host.zoom();
        if (settled - current).abs() < f64::EPSILON {
            return Ok(None);
        }
        self.zoom_said = Some((settled, Instant::now()));
        Ok(Some(settled))
    }

    /// The magnification this seat last moved to, and when it said so.
    ///
    /// Read by the page's foot, which flashes it for [`crate::FOOT_REVEAL_FEEDBACK`]
    /// and then goes back to being the hover line.
    pub(crate) fn zoom_said(&self) -> Option<(f64, Instant)> {
        self.zoom_said
    }

    /// The flash has stood its duration: the foot goes back to being the hover
    /// line, and the slot is emptied rather than left for the reader to ignore.
    ///
    /// See `Runtime::advance_page_foot_clocks` for why emptying it is the point: a
    /// slot that stayed full would hand the event loop a wake-up already in the
    /// past, on every turn, forever.
    pub(crate) fn forget_the_zoom_it_said(&mut self) {
        self.zoom_said = None;
    }

    /// **When this page last had a dialog turned away** (R1-21), for the band
    /// that says so. The zoom's two accessors said about the other thing on the
    /// same clock.
    pub(crate) fn dialog_said(&self) -> Option<Instant> {
        self.dialog_said
    }

    /// And the slot emptied when its duration is up, for
    /// `forget_the_zoom_it_said`'s reason exactly.
    pub(crate) fn forget_the_dialog_it_said(&mut self) {
        self.dialog_said = None;
    }

    /// Search this page for `term`. The counts come back as
    /// [`WebOutcome::FindMatches`].
    /// **The engine takes the keyboard when this is called**, measured on the
    /// machine (2026-08-22): a capsule opened over a page and typed into
    /// received exactly one character, because the first keystroke started a
    /// find and the find moved the focus into the page. The caller takes it
    /// back — see `Runtime::refresh_search` — and this half's job is to not ask
    /// at all when there is nothing to ask about, which is every keystroke of an
    /// empty field and every close of a capsule nobody typed in.
    pub(crate) fn find(&mut self, term: &str, case_sensitive: bool) -> Result<(), String> {
        if term.is_empty() {
            self.found.clear();
            return self.find_stop();
        }
        self.finding = true;
        self.found = term.to_owned();
        self.host.find(term, case_sensitive)
    }

    /// The term the running find session was started with, or empty.
    ///
    /// What tells a keystroke that has moved the query from one that has not —
    /// and therefore whether the tally on the glass still belongs to what is in
    /// the field.
    pub(crate) fn found(&self) -> &str {
        &self.found
    }

    /// **Ask, or walk** — one door, because on a page they are one gesture.
    ///
    /// A terminal's capsule searches on every keystroke because the search is
    /// this window's own regex over its own transcript and touches nothing else.
    /// A page's cannot: `ICoreWebView2Find::Start` **moves the keyboard into the
    /// page**, measured on the machine (2026-08-22 — a live find over a page
    /// took exactly one character and then typed into the document), and there
    /// is no way to ask it not to. So on a page the find runs when the reader
    /// asks for it — `Enter`, the two walk buttons, `F3` — and what the ask
    /// means depends on whether the term has moved since the last one: a new
    /// term starts a session, the same term steps through it.
    pub(crate) fn find_or_step(
        &mut self,
        term: &str,
        case_sensitive: bool,
        forwards: bool,
    ) -> Result<(), String> {
        if term.is_empty() {
            self.found.clear();
            return self.find_stop();
        }
        if self.finding && self.found == term {
            // The walk itself, inlined rather than given a door of its own: on
            // a page there is no second caller — an ask on the same term *is*
            // the walk, which is what this function's own name says.
            return self.host.find_step(forwards);
        }
        self.find(term, case_sensitive)
    }

    /// End the session and take the page's highlights off.
    pub(crate) fn find_stop(&mut self) -> Result<(), String> {
        if !self.finding {
            return Ok(());
        }
        self.finding = false;
        self.host.find_stop()
    }

    /// Put the keyboard inside the page.
    pub(crate) fn focus_page(&self) -> Result<(), String> {
        // A test's seat has no engine behind it: the handoff answers as the test said
        // ([`Self::answer_the_next_page_focus`]), and as the engine would otherwise.
        #[cfg(test)]
        if let Some(answer) = PAGE_FOCUS_ANSWER.with(std::cell::Cell::take) {
            return answer;
        }
        self.host.focus_page()
    }

    /// **The next page handed the keyboard on this thread answers `answer`** — a test's stand-in
    /// for an engine that takes it, or refuses it.
    #[cfg(test)]
    pub(crate) fn answer_the_next_page_focus(answer: Result<(), String>) {
        PAGE_FOCUS_ANSWER.with(|next| next.set(Some(answer)));
    }

    /// **Whether this seat has been asked to go** (W2 slice 5).
    ///
    /// A controller that is closing has nothing on the glass - `host.close()`
    /// took its visual out of the tree - but the wait for its browser process to
    /// end runs for as long as ten seconds (`w0p-evidence.md` 4.2). The window
    /// asks this so that it stops cutting a hole in its own surface for a page
    /// that is not there: without it, replacing a page with a document leaves a
    /// transparent rectangle over the document until the browser exits, which is
    /// the desktop showing through a pane (found on the machine, W2 slice 5).
    pub(crate) fn is_closing(&self) -> bool {
        self.machine.state() == WebState::Closing
    }

    /// **Everything a card's capture decision is made of, read off the seat**
    /// (W2 slice ⑥).
    ///
    /// Assembled here rather than at the call site because every one of the five
    /// is this type's own state, and a caller that reached in for them one at a
    /// time would be four opportunities to ask a stale question. The *decision*
    /// is not here: it is `web_thumb::WebThumbs::due`, which is a pure function
    /// over these facts and is tested without an engine.
    pub(crate) fn capture_facts(&self) -> crate::web_thumb::SeatFacts {
        crate::web_thumb::SeatFacts {
            // **The engine's own answer and not a re-derivation.** A hidden
            // WebView never completes a capture — measured three times over two
            // re-verification runs — so this is the gate the whole lane stands
            // on, and the only honest source for it is what the controller was
            // last actually told.
            on_glass: matches!(self.presence, Some(WebPresence::Shown(_))),
            closing: self.is_closing(),
            // A seat showing a failure card has no page behind it to picture,
            // and a seat that has never committed a document has nothing on its
            // glass but the blank page this host minted for itself.
            committed: self.machine.recoverable_url().is_some() && self.fault.is_none(),
            capturing: self.capturing,
            size: self.bounded.map(|bounds| (bounds.width, bounds.height)),
        }
    }

    /// **Ask the engine for a picture of this page** (W2 slice ⑥).
    ///
    /// The mechanism only. Whether this seat should be asked at all was decided
    /// by [`crate::web_thumb::WebThumbs::due`] out of [`Self::capture_facts`];
    /// what comes back travels as [`WebOutcome::Captured`].
    pub(crate) fn capture_page(&mut self) -> Result<(), String> {
        debug_assert!(
            !self.capturing,
            "the store issues one capture per seat at a time"
        );
        self.capturing = true;
        match self.host.capture_preview() {
            Ok(()) => Ok(()),
            Err(error) => {
                // The engine never took the ask, so no completion is coming and
                // the flag must not be left standing — a seat stuck on "a
                // capture is out" is a seat whose card can never be refreshed
                // again.
                self.capturing = false;
                Err(error)
            }
        }
    }

    /// The seat is going away: close the controller and start the wait.
    pub(crate) fn close(&mut self, compositor: &impl CompositorDoor) -> Vec<WebOutcome> {
        if self.machine.state() == WebState::Closing {
            return Vec::new();
        }
        let effect = self.machine.close();
        let mut outcomes = Vec::new();
        self.apply(effect, compositor, &mut outcomes);
        outcomes
    }
}

#[cfg(test)]
mod machine_tests {
    use super::*;

    fn boot(preview: &mut WebMachine, url: &str) {
        assert_eq!(preview.request(url), WebEffect::Ignore);
        let generation = preview.generation();
        assert_eq!(
            preview.on_environment(generation, true),
            WebEffect::CreateController
        );
        assert_eq!(
            preview.on_controller(generation, true),
            WebEffect::InstallEvents
        );
        assert_eq!(
            preview.on_events_installed(generation),
            WebEffect::Navigate(url.to_owned())
        );
        assert_eq!(preview.state(), WebState::Ready);
    }

    #[test]
    fn nothing_navigates_before_every_handler_is_on() {
        let mut preview = WebMachine::new();
        preview.request("https://example.com/");
        let generation = preview.generation();
        preview.on_environment(generation, true);
        assert_eq!(
            preview.on_controller(generation, true),
            WebEffect::InstallEvents
        );
        assert_eq!(preview.state(), WebState::ControllerPending);
        assert_eq!(
            preview.on_events_installed(generation),
            WebEffect::Navigate("https://example.com/".into())
        );
    }

    #[test]
    fn a_late_environment_callback_from_a_closed_pane_is_dropped() {
        let mut preview = WebMachine::new();
        preview.request("https://example.com/");
        let stale = preview.generation();
        preview.close();
        assert_eq!(preview.on_environment(stale, true), WebEffect::Ignore);
    }

    #[test]
    fn a_late_controller_from_an_abandoned_generation_is_closed_not_adopted() {
        let mut preview = WebMachine::new();
        preview.request("https://example.com/");
        let stale = preview.generation();
        preview.on_environment(stale, true);
        assert_eq!(
            preview.on_browser_process_failed(),
            WebEffect::RebuildFromScratch
        );
        assert_ne!(preview.generation(), stale);
        assert_eq!(
            preview.on_controller(stale, true),
            WebEffect::CloseOrphanController(stale)
        );
        let current = preview.generation();
        assert_eq!(
            preview.on_environment(current, true),
            WebEffect::CreateController
        );
    }

    /// PIN (W2 slice 5) - **a reload is not a navigation**, and it is nothing
    /// at all until the engine is up.
    ///
    /// The plan's sentence for what a saved file does to a page: "网页座位刷新 =
    /// 一次正常 `Reload`(不是重新导航)". A `request` would truncate the page's
    /// own history for an address that has not changed.
    #[test]
    fn a_reload_is_only_owed_by_a_page_that_is_already_up() {
        let mut preview = WebMachine::new();
        assert_eq!(
            preview.reload(),
            WebEffect::Ignore,
            "a seat with no engine has nothing to read again"
        );
        preview.request("https://example.com/page");
        assert_eq!(
            preview.reload(),
            WebEffect::Ignore,
            "and neither has one whose environment is still coming up"
        );
        boot(&mut preview, "https://example.com/page");
        assert_eq!(preview.reload(), WebEffect::Reload);
        assert_eq!(
            preview.recoverable_url(),
            None,
            "and it moves nothing: a reload is not a commit"
        );
        preview.close();
        assert_eq!(
            preview.reload(),
            WebEffect::Ignore,
            "a closing seat is not a seat to reload"
        );
    }

    /// PIN (W2 slice 5) - **every navigation this host issues has been through a
    /// door, and the mint it is issued under is one the host carried rather than
    /// one read off the URL.**
    ///
    /// A source pin, because the alternative is a live browser: the effect this
    /// is about is applied inside `WebSeat::step`, which needs a compositor and a
    /// controller. What a machine can hold is the shape of those eight lines -
    /// that the mint installed is the carried one, matched against the URL being
    /// issued, and that `Origin::HostMinted` is asked before `navigate` is
    /// called.
    ///
    /// RED GATE: derive the mint from the URL instead (`file:` prefix implies
    /// `Mint::File`) and the first needle disappears; drop the `check` and the
    /// second does.
    ///
    /// **The door moved into [`WebSeat::issue`] on 2026-08-28** (§7.43) so that
    /// the addresses carrying *no* mint go through one too, so the ordering is
    /// asserted in call order rather than in file order: the arm asks `issue`
    /// before it tells the engine anything, and the host-minted question lives
    /// in exactly one place inside it.
    #[test]
    fn the_host_asks_its_own_gate_before_it_issues_its_own_navigation() {
        let issue = crate::test_support::squeezed_body("WebSeat", "issue");
        let step = crate::test_support::squeezed_body("WebSeat", "step");
        assert!(
            step.contains(concat!(
                "}elseifself.minted.ad",
                "mits(url).is_some(){self.minted.clone()"
            )),
            "the mint installed is the one the caller carried, honoured only for \
             the file it was made for"
        );
        let gate = concat!("check(url,Origin::Host", "Minted(minted))");
        assert_eq!(
            issue.matches(gate).count(),
            1,
            "exactly one host-minted gate"
        );
        let navigate = concat!("self.host.na", "vigate(&target)?;");
        assert_eq!(
            step.matches(navigate).count(),
            1,
            "exactly one road to the engine"
        );
        let arm = &step[step
            .find(concat!("WebEffect::", "Navigate(url)=>{"))
            .expect("the arm that issues a navigation")..];
        let asked = arm
            .find(concat!("self.", "issue(url,&minted,outcomes)?"))
            .expect("the arm asks the host's own door");
        assert!(
            asked < arm.find(navigate).expect("and then tells the engine"),
            "the engine is told before the door has answered"
        );
    }

    #[test]
    fn desired_url_is_last_write_wins_and_only_one_navigation_results() {
        let mut preview = WebMachine::new();
        preview.request("https://first.example/");
        let generation = preview.generation();
        preview.request("https://second.example/");
        preview.request("https://third.example/");
        preview.on_environment(generation, true);
        preview.on_controller(generation, true);
        assert_eq!(
            preview.on_events_installed(generation),
            WebEffect::Navigate("https://third.example/".into())
        );
    }

    #[test]
    fn a_failed_page_does_not_overwrite_a_recoverable_url() {
        let mut preview = WebMachine::new();
        boot(&mut preview, "https://good.example/");
        let generation = preview.generation();
        preview.on_navigation_completed(generation, "https://good.example/", true);
        assert_eq!(preview.recoverable_url(), Some("https://good.example/"));
        preview.on_navigation_completed(generation, "https://dead.example/", false);
        assert_eq!(preview.recoverable_url(), Some("https://good.example/"));
        preview.on_navigation_completed(generation, "about:blank", true);
        assert_eq!(preview.recoverable_url(), Some("https://good.example/"));
    }

    #[test]
    fn a_browser_crash_comes_back_to_the_last_good_url() {
        let mut preview = WebMachine::new();
        boot(&mut preview, "https://good.example/");
        let generation = preview.generation();
        preview.on_navigation_completed(generation, "https://good.example/", true);
        preview.request("https://broken.example/");
        preview.on_navigation_completed(generation, "https://broken.example/", false);
        assert_eq!(
            preview.on_browser_process_failed(),
            WebEffect::RebuildFromScratch
        );
        let generation = preview.generation();
        preview.on_environment(generation, true);
        preview.on_controller(generation, true);
        assert_eq!(
            preview.on_events_installed(generation),
            WebEffect::Navigate("https://good.example/".into())
        );
    }

    #[test]
    fn a_renderer_crash_only_reloads() {
        let mut preview = WebMachine::new();
        boot(&mut preview, "https://good.example/");
        let before = preview.generation();
        assert_eq!(preview.on_render_process_failed(), WebEffect::Reload);
        assert_eq!(preview.generation(), before);
        assert_eq!(preview.state(), WebState::Ready);
    }

    #[test]
    fn closing_waits_for_the_browser_to_exit_before_the_udf_is_touched() {
        let mut preview = WebMachine::new();
        boot(&mut preview, "https://good.example/");
        assert_eq!(preview.close(), WebEffect::AwaitBrowserExitBeforeCleanup);
        assert_eq!(preview.state(), WebState::Closing);
        assert_eq!(
            preview.on_browser_process_exited(),
            WebEffect::ReleaseUserDataFolder
        );
    }

    /// W0′ revision ①. Eight measured shutdowns: six said `BrowserProcessExited`
    /// in 271–390 ms, one took 6 588 ms, and one never said anything at all
    /// (`w0p-evidence.md` §4.2). And on the graceful path `ProcessFailed` does
    /// **not** come — all eight read `process_failed_browser_exited: false` — so
    /// the second door is shut there and the deadline is the only backstop.
    #[test]
    fn a_browser_that_never_says_it_exited_is_cleaned_up_when_the_wait_runs_out() {
        let mut preview = WebMachine::new();
        boot(&mut preview, "https://good.example/");
        assert_eq!(preview.close(), WebEffect::AwaitBrowserExitBeforeCleanup);
        assert_eq!(
            preview.on_cleanup_deadline(),
            WebEffect::ReleaseUserDataFolder
        );
    }

    #[test]
    fn process_failed_is_the_second_door_to_cleanup() {
        let mut preview = WebMachine::new();
        boot(&mut preview, "https://good.example/");
        preview.close();
        assert_eq!(
            preview.on_browser_process_failed(),
            WebEffect::ReleaseUserDataFolder
        );
    }

    #[test]
    fn the_user_data_folder_is_cleaned_exactly_once() {
        let mut preview = WebMachine::new();
        boot(&mut preview, "https://good.example/");
        preview.close();
        assert_eq!(
            preview.on_browser_process_exited(),
            WebEffect::ReleaseUserDataFolder
        );
        assert_eq!(preview.on_browser_process_failed(), WebEffect::Ignore);
        assert_eq!(preview.on_cleanup_deadline(), WebEffect::Ignore);
        assert_eq!(preview.on_browser_process_exited(), WebEffect::Ignore);
    }

    /// W0′ revision ②. The same `ProcessFailed` means "rebuild" under a live
    /// pane and "the folder is yours" under a closing one, and only the state
    /// tells them apart. The plan's §4 as written rebuilt on both — which brings
    /// back a pane the person shut.
    #[test]
    fn a_dying_browser_does_not_resurrect_a_closed_pane() {
        let mut preview = WebMachine::new();
        boot(&mut preview, "https://good.example/");
        preview.close();
        let closed_at = preview.generation();
        assert_ne!(
            preview.on_browser_process_failed(),
            WebEffect::RebuildFromScratch
        );
        assert_eq!(preview.state(), WebState::Closing);
        assert_eq!(preview.generation(), closed_at);
    }

    #[test]
    fn a_new_runtime_version_rebuilds_the_seat_at_the_last_good_url() {
        let mut preview = WebMachine::new();
        boot(&mut preview, "https://good.example/");
        let generation = preview.generation();
        preview.on_navigation_completed(generation, "https://good.example/", true);
        assert_eq!(
            preview.on_new_browser_version_available(),
            WebEffect::AwaitBrowserExitBeforeRebuild
        );
        assert_ne!(preview.generation(), generation);
        let current = preview.generation();
        preview.on_environment(current, true);
        preview.on_controller(current, true);
        assert_eq!(
            preview.on_events_installed(current),
            WebEffect::Navigate("https://good.example/".into())
        );
    }

    #[test]
    fn a_controller_from_before_the_version_change_is_closed_not_adopted() {
        let mut preview = WebMachine::new();
        preview.request("https://good.example/");
        let stale = preview.generation();
        preview.on_environment(stale, true);
        assert_eq!(
            preview.on_new_browser_version_available(),
            WebEffect::AwaitBrowserExitBeforeRebuild
        );
        assert_eq!(
            preview.on_controller(stale, true),
            WebEffect::CloseOrphanController(stale)
        );
    }

    #[test]
    fn a_version_change_during_close_is_nobodys_business() {
        let mut preview = WebMachine::new();
        boot(&mut preview, "https://good.example/");
        preview.close();
        assert_eq!(
            preview.on_new_browser_version_available(),
            WebEffect::Ignore
        );
        assert_eq!(preview.state(), WebState::Closing);
    }

    #[test]
    fn a_navigation_completed_from_a_stale_generation_cannot_write_the_recoverable_url() {
        let mut preview = WebMachine::new();
        boot(&mut preview, "https://good.example/");
        let stale = preview.generation();
        preview.on_browser_process_failed();
        preview.on_navigation_completed(stale, "https://attacker.example/", true);
        assert_eq!(preview.recoverable_url(), None);
    }
}

/// **The gate on a pane's own navigations**, for the seat whose mint `mint` holds: the mint's
/// answer ([`navigation_starting`]) — and on **an agent's** pane resting on the host's blank page
/// ([`Mint::Blank`]), what the mint does not admit is judged by the browsing rule a person's
/// browsing seat has ([`Mint::Nothing`]): the pane is the agent's browser, and Folio checks its
/// own navigations, as BMI §3 says, rather than refusing every one. A navigation that rule admits
/// leaves the seat browsing (`Mint::Nothing`), so the page's own requests are judged as a browsing
/// seat's are. A person's Blank and every other mint answer as before.
fn pane_navigation_verdict(candidate: &str, mint: &RefCell<Mint>, agents: bool) -> Decision {
    let resting = mint.borrow().clone();
    let decision = navigation_starting(candidate, &resting);
    if !(agents && resting == Mint::Blank && decision == Decision::Refuse(Refusal::NotMinted)) {
        return decision;
    }
    let browsing = navigation_starting(candidate, &Mint::Nothing);
    if matches!(browsing, Decision::Navigate(_)) {
        *mint.borrow_mut() = Mint::Nothing;
    }
    browsing
}

/// RED (the guest run of T-05-MCP-PANE-TOOLS, finding (a)) — **an agent's Blank browses under
/// the gate**: resting on the host's blank page, its own navigation to a web address passes and
/// the seat rests browsing; a `file:` address is refused as a browsing seat refuses it. A
/// person's Blank on the same mint refuses what the mint did not make.
///
/// MUTATION: answer the mint alone for an agent's pane — every navigation of the agent's own
/// page is refused `NotMinted`, as the guest run found.
#[cfg(test)]
#[test]
fn an_agents_blank_browses_under_the_gate_and_a_persons_does_not_leave_its_mint() {
    let agents = RefCell::new(Mint::Blank);
    assert!(matches!(
        pane_navigation_verdict("http://127.0.0.1:8080/set", &agents, true),
        Decision::Navigate(_)
    ));
    assert_eq!(*agents.borrow(), Mint::Nothing, "the seat browses now");
    let again = RefCell::new(Mint::Blank);
    assert!(matches!(
        pane_navigation_verdict("file:///C:/Users/x/secret.html", &again, true),
        Decision::Refuse(_)
    ));
    assert_eq!(*again.borrow(), Mint::Blank);
    let persons = RefCell::new(Mint::Blank);
    assert_eq!(
        pane_navigation_verdict("http://127.0.0.1:8080/set", &persons, false),
        Decision::Refuse(Refusal::NotMinted)
    );
}

/// RED (Codex's part-2 r2 review, guest (a)) — **a pane handed to the person on the host's blank
/// page is under the person's Blank rule**: an agent's Blank browses under the gate while its
/// opener stands; its run ends (the opener taken away) while it still rests on the blank page, and
/// the gate reading the seat's flag now refuses what the mint did not make, as a person's Blank.
///
/// MUTATION: decide the exception from the opener as the seat was built (`opener.is_some()` at
/// construction) — the released pane still browses.
#[cfg(test)]
#[test]
fn a_pane_released_on_the_blank_page_is_back_under_the_persons_rule() {
    let mut registry = crate::test_support::fixture_registry();
    let agent = crate::grant_card::grant_card_tests::running_agent(&mut registry);
    let opener = BrowserOpener {
        session: agent.session(),
        incarnation: agent.incarnation(),
        run: Some(agent.run()),
    };
    let root = std::path::PathBuf::from(r"C:\nowhere\blank");
    let agents = bt_platform::EnvironmentRequest::blank(&root, "agent-1", true).expect("a Blank");
    let bounds = WebBounds {
        x: 0,
        y: 0,
        width: 10,
        height: 10,
    };
    let pane = BrowserPaneId::parse(&format!("{:032x}", 0x21)).expect("an id");
    let mut seat = WebSeat::shown_for_an_agent(bounds, pane, opener, agents);
    let blank = RefCell::new(Mint::Blank);
    assert!(matches!(
        pane_navigation_verdict(
            "http://127.0.0.1:8080/set",
            &blank,
            seat.agents_browsing.get()
        ),
        Decision::Navigate(_)
    ));
    seat.lose_its_opener();
    let still_blank = RefCell::new(Mint::Blank);
    assert_eq!(
        pane_navigation_verdict(
            "http://127.0.0.1:8080/set",
            &still_blank,
            seat.agents_browsing.get()
        ),
        Decision::Refuse(Refusal::NotMinted),
        "the released pane is the person's Blank"
    );
    assert_eq!(*still_blank.borrow(), Mint::Blank);
}

#[cfg(test)]
#[path = "webhost_keyboard_tests.rs"]
mod keyboard_tests;

// Slice ② landed, and with it the stub these tests were written against.
// They pinned a placeholder that admitted nothing but the two targets this
// build mints for itself; the rule that replaced it is the one the address
// bar asks, so a page following a link to another http(s) site is ordinary
// browsing rather than a refusal. What each of them said is said again, of
// the real rule, by `webnav`’s own twenty-five contract tests — the mint
// pair by `about_blank_passes_only_through_the_mint` and
// `a_mint_admits_one_target_and_no_relatives`, the file door by
// `only_the_minted_file_url_passes`. Nothing moved to a second home.

#[cfg(test)]
mod folder_tests {
    use super::*;

    /// RED — `%LOCALAPPDATA%`, never `%APPDATA%`: the folder holds a cache, a
    /// cookie jar and a crash-dump directory, none of which may roam
    /// (`plan.md` §0).
    #[test]
    fn the_user_data_folder_is_the_products_own_under_local_appdata() {
        let host_path = crate::test_support::host_path;
        let folder = user_data_folder_in(&host_path(r"C:\Users\x\AppData\Local"));
        assert_eq!(
            folder,
            host_path(r"C:\Users\x\AppData\Local\Folio\WebView2")
        );
    }

    /// RED — **each machine names its own folder, and the Unix that has no
    /// engine names none** (M4-2, `docs/DESIGN.md` §13.29).
    ///
    /// The values are handed in rather than read off this process, for
    /// `persist::storage_location`'s reason: a variable changed from a test is
    /// changed for every test running beside it.
    ///
    /// RED GATE: answer the Windows folder on macOS — `%LOCALAPPDATA%` is unset
    /// there, so the seat would refuse to open at all and the whole web preview
    /// would be missing from the port with no card to say why.
    #[test]
    fn each_machine_names_the_folder_its_own_engine_is_given() {
        use bt_platform::HostPlatform;
        let env = |pairs: Vec<(&'static str, String)>| {
            move |name: &str| {
                pairs
                    .iter()
                    .find(|(key, _)| *key == name)
                    .map(|(_, value)| std::ffi::OsString::from(value))
            }
        };
        // The Windows row's folder is joined the way this machine joins one, so
        // its `LOCALAPPDATA` is spelled the way this machine spells a folder.
        let host_path = crate::test_support::host_path;
        let local_appdata = host_path(r"C:\Users\x\AppData\Local");
        assert_eq!(
            web_engine_folder(
                HostPlatform::Windows,
                env(vec![(
                    "LOCALAPPDATA",
                    local_appdata.to_string_lossy().into_owned()
                )]),
            ),
            Some(host_path(r"C:\Users\x\AppData\Local\Folio\WebView2"))
        );
        assert_eq!(
            web_engine_folder(
                HostPlatform::MacOs,
                env(vec![("HOME", "/Users/x".to_owned())])
            ),
            Some(PathBuf::from(
                "/Users/x/Library/Application Support/Folio/WebKit"
            ))
        );
        // No engine, so no folder — and the seat's refusal then names the
        // platform rather than a variable somebody could go and set.
        assert_eq!(
            web_engine_folder(
                HostPlatform::OtherUnix,
                env(vec![("HOME", "/home/x".to_owned())])
            ),
            None
        );
        // An unset or empty variable is the same answer on both machines that
        // have an engine: there is nowhere to put it.
        assert_eq!(web_engine_folder(HostPlatform::Windows, env(vec![])), None);
        assert_eq!(
            web_engine_folder(HostPlatform::MacOs, env(vec![("HOME", String::new())])),
            None
        );
    }
}

/// **Where a moved seat comes back** (F1a, `plan.md` v3 增补).
///
/// The narrow contract's whole reason: `WebSeat` caches its own seat key and
/// HWND, so a transfer that moved only the window's map entry would leave the
/// *next* controller — the one a browser crash asks for — being built on the
/// window this page has left. None of these needs a browser, because the fact
/// under test is which address the seat names.
#[cfg(test)]
mod rehost_address_tests {
    use super::*;

    pub(super) fn window(value: u16) -> bt_platform::NativeWindow {
        bt_platform::NativeWindow::stand_in(value)
    }

    pub(super) fn page(tab: u64, seat: u64) -> bt_platform::PageVisual {
        bt_platform::PageVisual { tab, seat }
    }

    /// A seat with an address, a machine and an engine that has never been
    /// started. **No environment is requested**, which is what keeps these
    /// tests browserless.
    pub(super) fn detached(address: SeatAddress) -> WebSeat {
        WebSeat {
            address,
            environment: bt_platform::EnvironmentRequest::own(PathBuf::from(r"C:\nowhere")),
            pane: BrowserPaneId::parse(&format!("{:032x}", address.page.seat))
                .expect("a test's pane id"),
            opener: None,
            opened_by_an_agent: false,
            document_stamp: 0,
            controller_stamp: 0,
            agent_navigation: None,
            opening: None,
            #[cfg(test)]
            scripted: None,
            agents_browsing: Rc::new(std::cell::Cell::new(false)),
            machine: WebMachine::new(),
            host: bt_platform::WebHost::new(
                Box::new(|_| bt_platform::WebNavigationVerdict::Proceed),
                Box::new(|_| bt_platform::WebRequestVerdict::Allow),
                Box::new(|| {}),
            ),
            mint: Rc::new(RefCell::new(Mint::Nothing)),
            claims: Vec::new(),
            guards: bt_platform::WebGuards::none(),
            dialog_said: None,
            waiting: None,
            rebuilds_for_a_new_version: 0,
            engine_owes_an_answer: None,
            wanted: WebPresence::Hidden,
            wanted_cover: Vec::new(),
            told_cover: None,
            presence: None,
            wanted_bounds: None,
            bounded: None,
            scale: 1.0,
            rastered: None,
            document: WebDocument::Page,
            served: None,
            placed: None,
            buttons: bt_platform::web_mouse_buttons::NONE,
            #[cfg(test)]
            heard: Vec::new(),
            last_left_press: None,
            minted: Mint::Nothing,
            page: PageFacts::default(),
            finding: false,
            found: String::new(),
            fault: None,
            refusal: Rc::new(RefCell::new(None)),
            capturing: false,
            playing_audio: false,
            fetching_favicon: None,
            favicon_changed_again: false,
            zoom_said: None,
            policy: RecoveryPolicy::Page,
            landed_blank: None,
            made_under: None,
            owed: Vec::new(),
            label: Rc::new(std::cell::Cell::new(address.page)),
        }
    }

    /// RED — **an engine that never answered leaves a card whose button
    /// works** (R2-13, §7.36).
    ///
    /// Three doors say the engine is not coming up, and two of them went
    /// through the state machine on their way: the environment callback and the
    /// controller callback arriving with an error each set `Failed`. The third
    /// — the start deadline passing with no callback at all — only drew the
    /// card. The card's one verb is `WebMachine::restart`, which answers
    /// `Ignore` from anywhere but `Failed`, so the seat came up with a card, a
    /// button, and nothing behind the button for the rest of the session. Gate
    /// 5 photographed exactly this shape on a machine with no runtime.
    ///
    /// RED GATE: take `self.machine.the_engine_did_not_start()` out of
    /// [`WebSeat::the_engine_did_not_start`] and the second assertion fails —
    /// which on the machine is a `Retry` that does nothing when it is pressed.
    #[test]
    fn a_card_for_an_engine_that_said_nothing_has_a_button_that_can_fire() {
        let mut seat = detached(SeatAddress {
            page: page(1, 1),
            window: window(1),
        });
        // The seat has asked for an engine and is waiting on the answer, which
        // is the state the deadline exists for.
        let _ = seat.machine.request("https://example.com/");
        seat.engine_owes_an_answer = Some(Instant::now() - Duration::from_millis(1));
        let outcomes = seat.engine_that_said_nothing(Instant::now());

        assert!(
            matches!(seat.fault, Some(WebFault::EngineDidNotStart { .. })),
            "the card is raised: {:?}",
            seat.fault
        );
        assert_eq!(
            seat.machine.state(),
            WebState::Failed,
            "and the machine is where the card's verb can act"
        );
        assert_eq!(
            seat.machine.restart(),
            WebEffect::RebuildFromScratch,
            "so the button on it actually asks for an engine again"
        );
        assert!(
            !outcomes.is_empty(),
            "and the reason is on its way to the log either way"
        );
    }

    /// RED — **a seat is not left with nothing when its browser exits under it**
    /// (R2-13).
    ///
    /// One event name over two entirely different events. Under a *closing*
    /// seat `BrowserProcessExited` is the end of the wait for the user data
    /// folder, which is the meaning the plan wrote down. Under a live one it is
    /// the browser this page is drawn by having gone — and that ended in
    /// `finish_cleanup`, which answers `Ignore` for a seat that is not closing.
    /// The result was a pane of ground colour with a machine that still
    /// believed it was `Ready`: no rebuild, no card, and no way back.
    ///
    /// RED GATE: put `finish_cleanup` back as the whole of
    /// [`WebMachine::on_browser_process_exited`] and the first assertion fails.
    #[test]
    fn a_browser_that_exits_under_a_live_seat_is_rebuilt_and_not_ignored() {
        let mut machine = WebMachine::new();
        let _ = machine.request("https://example.com/");
        assert_eq!(machine.on_environment(1, true), WebEffect::CreateController);
        assert_eq!(machine.on_controller(1, true), WebEffect::InstallEvents);
        let _ = machine.on_events_installed(1);
        assert_eq!(machine.state(), WebState::Ready);

        assert_eq!(
            machine.on_browser_process_exited(),
            WebEffect::RebuildFromScratch,
            "the browser under this page is gone, which is news and not bookkeeping"
        );

        // And the meaning the plan named is untouched: under a closing seat the
        // same event is still the folder being let go of, exactly once.
        let mut closing = WebMachine::new();
        let _ = closing.request("https://example.com/");
        assert_eq!(closing.close(), WebEffect::AwaitBrowserExitBeforeCleanup);
        assert_eq!(
            closing.on_browser_process_exited(),
            WebEffect::ReleaseUserDataFolder
        );
        assert_eq!(
            closing.on_browser_process_exited(),
            WebEffect::Ignore,
            "a second door opening changes nothing"
        );
    }

    /// RED — **a local file is not opened on an engine that cannot police it**
    /// (R2-16).
    ///
    /// The gates are what make a previewed document a document rather than a
    /// program with the reader's own disk under it. A build of the runtime that
    /// would not take them was, until this ticket, a build that opened the file
    /// anyway — with the one door the seat had left being the main frame's, and
    /// the review's whole finding being that the main frame is not where a
    /// document reaches.
    ///
    /// RED GATE: drop the `guards.all_stand()` check from [`WebSeat::issue`] and
    /// the first assertion fails.
    #[test]
    fn a_seat_whose_gates_did_not_attach_opens_no_local_file() {
        let mut seat = detached(SeatAddress {
            page: page(1, 1),
            window: window(1),
        });
        let minted = Mint::file(Path::new(r"D:\tmp\page\report.html")).expect("a local file");
        let target = minted.target().expect("a minted URL").to_owned();
        let mut outcomes = Vec::new();

        assert_eq!(
            seat.issue(&target, &minted, &mut outcomes),
            Ok(None),
            "a seat with no gates hands the engine nothing"
        );
        assert!(
            matches!(seat.fault, Some(WebFault::GuardsUnavailable { .. })),
            "and says so on a card of its own: {:?}",
            seat.fault
        );
        // Each engine's gates by their own names: WebView2's three events, and
        // the WebKit delegate methods and content rule list that stand for them.
        let gates = match bt_platform::host_platform() {
            bt_platform::HostPlatform::Windows => {
                "ScriptDialogOpening, FrameNavigationStarting, WebResourceRequested"
            }
            bt_platform::HostPlatform::MacOs | bt_platform::HostPlatform::OtherUnix => {
                "WKUIDelegate runJavaScript…Panel, decidePolicyForNavigationAction:, WKContentRuleList"
            }
        };
        assert_eq!(
            seat.fault.as_ref().and_then(WebFault::detail).as_deref(),
            Some(gates),
            "naming the gates, because that is the fact a reader can act on"
        );

        // With the gates standing the same file goes through, which is what
        // keeps this a rule about the engine rather than a refusal of local
        // files.
        seat.guards = bt_platform::WebGuards {
            script_dialogs: true,
            frame_navigation: true,
            resource_requests: true,
        };
        seat.fault = None;
        assert_eq!(
            seat.issue(&target, &minted, &mut outcomes),
            Ok(Some(target.clone()))
        );
        assert!(seat.fault.is_none());
    }

    /// RED — **a closing seat is not audible** (user ruling 2026-08-27; route B
    /// slice ②, 2026-08-28; §7.23 ⑩ (i′), §7.44 ④).
    ///
    /// `close` takes the controller away in the same frame; the entry in the
    /// window's map survives until the browser *process* ends, which was
    /// measured at up to ten seconds. A build that read the map entry alone
    /// would leave the speaker in the tab's row lit over a silence, pointing at
    /// an engine that is not there. This is the same defect
    /// [`WebSeat::is_closing`] itself was added for, one lane over.
    ///
    /// **It used to have a second half and route B took it away.** The other
    /// accessor was `playing_video`, which read a `Mint::VideoShell` to say
    /// which recording the page in this seat was standing in for. There is no
    /// such page and no such mint: a recording is decoded by Media Foundation
    /// and drawn on this window's own glass, so a browser is never playing one
    /// and has nothing to be asked.
    ///
    /// RED GATE: drop the `is_closing` guard from the accessor and this fails —
    /// which on the machine is "the speaker stayed lit over a silence".
    #[test]
    fn a_closing_seat_is_not_audible() {
        let mut seat = detached(SeatAddress {
            page: page(1, 1),
            window: window(1),
        });
        seat.playing_audio = true;
        assert!(
            seat.playing_audio(),
            "a live seat says it is making a sound"
        );
        // The one line of the teardown this is about: the machine is told to go.
        let _ = seat.machine.close();
        assert!(seat.is_closing());
        assert!(
            !seat.playing_audio(),
            "and a closing one is silent, however long its process takes to end"
        );
    }

    /// PIN (F1b′) — **two panes of one window that both call themselves seat 1
    /// are two addresses.**
    ///
    /// The F1a self-check, made into an assertion. [`SeatAddress`] is a
    /// platform-layer address and its one job is to name this page's visual in
    /// the window it stands in; a seat number cannot do that job, because every
    /// tab a pane is torn out into numbers its seats from one again. Two tabs of
    /// one window would then hold one address between them, and the four
    /// operations it exists to keep in agreement — attach, install, place,
    /// detach — would agree with each other about the wrong page.
    ///
    /// MUTATION: drop the tab from [`bt_platform::PageVisual`] and the two
    /// addresses below are equal, which is `rehost` reporting `AddressOnly` for a
    /// move that has to happen and a live page composing into another tab's box.
    #[test]
    fn one_window_two_tabs_one_seat_number_is_two_addresses() {
        let same_window = window(0x1111);
        let first = SeatAddress {
            page: page(1, 1),
            window: same_window,
        };
        let second = SeatAddress {
            page: page(2, 1),
            window: same_window,
        };
        assert_ne!(
            first, second,
            "the window is the same and the seat number is the same, so the tab \
             is the only thing that can tell the two pages apart"
        );
        assert_eq!(detached(second).address(), second);
    }

    /// RED — **a seat that moved window rebuilds in the window it moved to.**
    ///
    /// The acceptance gate `plan.md` v3 增补 F1a names in one line: 「红测 = 迁移
    /// 后注入 browser process failure,页面在**目标**窗原位重建」. The rebuild asks
    /// for a controller on [`WebSeat::address`] and attaches to its seat key, so
    /// this is the fact the whole contract rests on.
    ///
    /// MUTATIONS:
    /// ① let `rehost` move the window's map entry and not this cache — the
    ///    second assertion goes red and the page rebuilds in the old window;
    /// ② move only the HWND and leave the seat key — the rebuild would build a
    ///    controller on the right window pointed at a visual in the wrong one.
    #[test]
    fn a_rehosted_seat_rebuilds_in_the_window_it_moved_to() {
        let source = SeatAddress {
            page: page(1, 3),
            window: window(0x1111),
        };
        let target = SeatAddress {
            page: page(4, 9),
            window: window(0x2222),
        };
        let mut seat = detached(source);
        seat.machine.request("https://example.com/");
        let generation = seat.machine.generation();
        seat.machine.on_environment(generation, true);
        seat.machine.on_controller(generation, true);
        seat.machine.on_events_installed(generation);
        seat.machine
            .on_navigation_completed(generation, "https://example.com/", true);
        assert_eq!(seat.address(), source);

        seat.take_address(target);

        // The browser dies under the moved seat.
        assert_eq!(
            seat.machine.on_browser_process_failed(),
            WebEffect::RebuildFromScratch
        );
        assert_eq!(
            seat.address(),
            target,
            "the rebuild is asked for on the window the seat moved to"
        );
        assert_eq!(seat.machine.recoverable_url(), Some("https://example.com/"));
    }

    /// RED — and a compensation that could not run leaves the seat rebuilding
    /// **in the target**, not in the window it half left.
    ///
    /// The lossy branch is allowed to lose the document; it is not allowed to
    /// lose the window.
    #[test]
    fn a_handoff_that_could_not_be_undone_rebuilds_in_the_target_window() {
        let target = SeatAddress {
            page: page(4, 9),
            window: window(0x2222),
        };
        let mut seat = detached(SeatAddress {
            page: page(1, 3),
            window: window(0x1111),
        });
        seat.machine.request("https://example.com/");
        let generation = seat.machine.generation();
        seat.machine.on_environment(generation, true);
        seat.machine.on_controller(generation, true);
        seat.machine.on_events_installed(generation);
        seat.machine
            .on_navigation_completed(generation, "https://example.com/", true);

        seat.take_address(target);
        assert_eq!(
            seat.machine.on_rehost_lost(),
            WebEffect::AwaitBrowserExitBeforeRebuild
        );
        assert_eq!(seat.address(), target);
        assert_eq!(seat.machine.recoverable_url(), Some("https://example.com/"));
    }

    /// RED — **the new window is told the rectangle again.**
    ///
    /// `apply_presence` says nothing when what it wants is what it last said,
    /// and what it last said was said to an engine in another window. A seat
    /// that carried those two caches across would sit at the old window's
    /// rectangle, correct only after the next resize.
    #[test]
    fn a_moved_seat_forgets_what_the_old_window_was_told() {
        let mut seat = detached(SeatAddress {
            page: page(1, 3),
            window: window(0x1111),
        });
        let rectangle = WebBounds {
            x: 10,
            y: 20,
            width: 800,
            height: 600,
        };
        seat.wanted_bounds = Some(rectangle);
        seat.bounded = Some(rectangle);
        seat.presence = Some(WebPresence::Shown(rectangle));
        seat.scale = 2.0;
        seat.rastered = Some(2.0);

        seat.take_address(SeatAddress {
            page: page(4, 9),
            window: window(0x2222),
        });

        assert_eq!(
            seat.bounded, None,
            "the new engine has been told no rectangle"
        );
        assert_eq!(
            seat.presence, None,
            "the new engine has been told no presence"
        );
        assert_eq!(
            seat.rastered, None,
            "and no device scale — the window it moved into may be on another \
             display, and what was said was said about the one it left"
        );
        assert_eq!(
            seat.wanted_bounds,
            Some(rectangle),
            "what the window wants is unchanged; only what was said is forgotten"
        );
    }

    /// RED (ticket 20, P2) — **the endpoint is told to its opener alone**: another opener, the
    /// same child's program in the pane, and a person's Blank are told nothing.
    ///
    /// MUTATION: drop the opener's comparison from `tells_its_endpoint_to` — a second caller hears
    /// the port.
    #[test]
    fn a_second_caller_never_hears_the_port() {
        let mut registry = crate::test_support::fixture_registry();
        let agent = crate::grant_card::grant_card_tests::running_agent(&mut registry);
        let opener = BrowserOpener {
            session: agent.session(),
            incarnation: agent.incarnation(),
            run: Some(agent.run()),
        };
        let program = BrowserOpener {
            run: None,
            ..opener
        };
        let root = PathBuf::from(r"C:\nowhere\blank");
        let agents =
            bt_platform::EnvironmentRequest::blank(&root, "agent-1", true).expect("a Blank");
        let persons =
            bt_platform::EnvironmentRequest::blank(&root, "person-1", false).expect("a Blank");
        let bounds = WebBounds {
            x: 0,
            y: 0,
            width: 10,
            height: 10,
        };
        let pane = BrowserPaneId::parse(&format!("{:032x}", 0x20)).expect("an id");
        let seat = WebSeat::shown_for_an_agent(bounds, pane, opener, agents);
        assert!(seat.tells_its_endpoint_to(&opener));
        assert!(
            !seat.tells_its_endpoint_to(&program),
            "the same child's program is another caller"
        );
        let person = WebSeat::shown_on_profile(bounds, persons);
        assert!(!person.tells_its_endpoint_to(&opener));
    }

    /// RED (ticket 20, P4) — **a page carried to another window keeps its opener**: the seat
    /// follows its tab, and its agent still reaches it.
    ///
    /// MUTATION: `self.opener = None` at the head of `rehost` — the moved pane loses its opener.
    #[test]
    fn a_moved_pane_keeps_its_opener() {
        let mut registry = crate::test_support::fixture_registry();
        let agent = crate::grant_card::grant_card_tests::running_agent(&mut registry);
        let opener = BrowserOpener {
            session: agent.session(),
            incarnation: agent.incarnation(),
            run: Some(agent.run()),
        };
        let mut seat = detached(SeatAddress {
            page: page(1, 3),
            window: window(0x1111),
        });
        seat.opener = Some(opener);
        seat.opened_by_an_agent = true;
        let mut outcomes = Vec::new();
        let _ = seat.rehost(
            &crate::headless::HeadlessCompositor::recording_alone(),
            &crate::headless::HeadlessCompositor::recording_alone(),
            SeatAddress {
                page: page(1, 3),
                window: window(0x2222),
            },
            false,
            &mut outcomes,
        );
        assert_eq!(seat.address.window, window(0x2222), "the seat moved");
        assert_eq!(seat.opener(), Some(&opener));
        assert!(seat.opened_by_an_agent());
    }

    /// RED — **the window being left gets a page with nothing pressed.**
    ///
    /// A page torn out mid-drag believes a button is down and the pointer is
    /// inside it. Both are facts about a window it is leaving, and a page that
    /// arrived in a new window still holding them would be a page whose next
    /// click is a drag-select from wherever the last one started.
    #[test]
    fn the_old_window_is_paid_its_buttons_before_the_parent_changes() {
        let mut seat = detached(SeatAddress {
            page: page(1, 3),
            window: window(0x1111),
        });
        seat.buttons = bt_platform::web_mouse_buttons::LEFT | bt_platform::web_mouse_buttons::X1;
        seat.last_left_press = Some((Instant::now(), (40, 40)));

        seat.settle_input_for_handoff();

        assert_eq!(seat.buttons, bt_platform::web_mouse_buttons::NONE);
        assert_eq!(seat.last_left_press, None);
    }
}

/// **Who owns a hosted page's device pixel ratio** (§7.8 ⑨).
///
/// The engine is not left to notice. A composition-hosted controller has no
/// window of its own, and what `SetShouldDetectMonitorScaleChanges` can watch
/// instead — the parent window this host lends it — it watches late: measured
/// before this landed, a window carried from a 192-dpi display to a 144-dpi one
/// showed its page still at `devicePixelRatio` 2 on arrival, laid out 305×330
/// CSS pixels inside a 610×660 device-pixel seat, and reached 1.5 only on a
/// later disturbance. The window knows at the moment the scale factor moves, so
/// the window says it and the detection is switched off.
#[cfg(test)]
mod rasterization_tests {
    use super::rehost_address_tests::{detached, page, window};
    use super::*;

    fn seat_at(scale: f64) -> WebSeat {
        let mut seat = detached(SeatAddress {
            page: page(1, 1),
            window: window(0x1111),
        });
        seat.scale = scale;
        seat
    }

    /// RED — **a controller is owed the window's scale at birth**, not left on
    /// whatever the engine defaults to.
    ///
    /// MUTATION: answer `None` when nothing has been told yet and a page opened
    /// on a 1.5 display lays itself out at the default ratio, which is the
    /// 2.0-on-a-144-dpi-screen report from the other direction.
    #[test]
    fn an_engine_that_has_been_told_nothing_is_owed_the_window_it_was_born_in() {
        assert_eq!(rasterization_owed(1.5, None), Some(1.5));
        assert_eq!(rasterization_owed(2.0, None), Some(2.0));
    }

    /// RED — **a scale that moved is owed once, and a scale that did not is not
    /// owed at all.**
    ///
    /// The second half is what makes this cheap enough to sit on the frame path
    /// beside the rectangle: sixty COM calls a second saying the same number is
    /// what a missing cache looks like.
    #[test]
    fn a_moved_scale_is_owed_once_and_a_still_one_is_never_owed() {
        assert_eq!(rasterization_owed(1.5, Some(2.0)), Some(1.5));
        assert_eq!(rasterization_owed(2.0, Some(1.5)), Some(2.0));
        assert_eq!(rasterization_owed(2.0, Some(2.0)), None);
        assert_eq!(rasterization_owed(1.0, Some(1.0)), None);
    }

    /// RED — **the window's scale is recorded even when there is no engine to
    /// tell**, and paid the moment there is one.
    ///
    /// A page can be asked for on a window that is already on the second display
    /// and take the better part of a second to get a controller. A build that
    /// only pushed the number when a controller happened to be there would push
    /// it never, because the display stopped changing before the engine existed.
    #[test]
    fn a_seat_with_no_engine_still_knows_which_display_it_is_on() {
        let mut seat = seat_at(2.0);
        seat.set_device_scale(1.5)
            .expect("a seat with no controller says nothing and fails at nothing");
        assert_eq!(
            seat.rastered, None,
            "there was no engine, so nothing was told"
        );
        assert_eq!(
            rasterization_owed(seat.scale, seat.rastered),
            Some(1.5),
            "and the first controller to arrive is owed the new display's number"
        );
    }

    /// RED — **a rebuilt engine has been told nothing**, and that is true of all
    /// three of the things a controller gets told.
    ///
    /// A browser that crashed takes its controller with it, and the one built to
    /// replace it starts at the engine's own defaults — zero by zero, invisible,
    /// and at whatever ratio it rasters by. A cache left standing over that
    /// rebuild decides each number has already been sent, to an object that no
    /// longer exists.
    ///
    /// MUTATION: leave any one of the three behind and the page that comes back
    /// after a crash is wrong in exactly that one way — the rectangle was the
    /// zero-by-zero page `apply_presence` documents, and the scale is this
    /// section's own report one window later.
    #[test]
    fn an_engine_that_was_rebuilt_is_owed_all_three_numbers_again() {
        let rectangle = WebBounds {
            x: 10,
            y: 20,
            width: 800,
            height: 600,
        };
        let mut seat = seat_at(1.5);
        seat.rastered = Some(1.5);
        seat.wanted_bounds = Some(rectangle);
        seat.bounded = Some(rectangle);
        seat.presence = Some(WebPresence::Shown(rectangle));
        assert_eq!(rasterization_owed(seat.scale, seat.rastered), None);

        seat.the_controller_has_been_told_nothing();

        assert_eq!(
            seat.rastered, None,
            "the controller that knew the number has gone"
        );
        assert_eq!(rasterization_owed(seat.scale, seat.rastered), Some(1.5));
        assert_eq!(
            seat.bounded, None,
            "and the rectangle, which the next controller was never given"
        );
        assert_eq!(seat.presence, None);
        assert_eq!(
            seat.wanted_bounds,
            Some(rectangle),
            "what the window wants is untouched; only what was said is forgotten"
        );
    }

    /// **A seat in a window at `scale`, its page committed to `uri`** — the
    /// commit is the engine's own event, digested the way a live seat digests
    /// it, so the document's kind is decided where the product decides it.
    fn committed(seat: &mut WebSeat, uri: &str) {
        let mut outcomes = Vec::new();
        seat.digest(
            &bt_platform::WebEvent::SourceChanged {
                uri: uri.to_owned(),
            },
            &mut outcomes,
        );
        assert!(
            !outcomes
                .iter()
                .any(|outcome| matches!(outcome, WebOutcome::Fault(_))),
            "a seat with no controller tells nothing and fails at nothing: {outcomes:?}"
        );
    }

    const PDF: &str = "file:///D:/reports/report.pdf";
    const HTML: &str = "file:///D:/reports/index.html";

    /// RED — **a PDF on a 150 % display is told 2.0** (T-PDF-TEXT-RENDERING).
    ///
    /// The engine's PDF viewer draws its page stretched 200:199 at a fractional
    /// device scale and clean at a whole one — measured in this pane and in
    /// standalone Edge, on the owner's 150 % monitor.
    ///
    /// MUTATION: send the window's scale to every seat, and the PDF is owed 1.5
    /// — the page the owner photographed.
    #[test]
    fn a_pdf_on_a_fractional_display_is_owed_the_whole_scale_above_it() {
        let mut seat = seat_at(1.5);
        committed(&mut seat, PDF);
        assert_eq!(seat.document, WebDocument::Pdf);
        assert_eq!(seat.rasterization_owed(), Some(2.0));
    }

    /// RED — **an HTML page in the same window keeps the window's scale.**
    ///
    /// An HTML page lays itself out in CSS pixels, and one told 2.0 on a 1.5
    /// display would be a page drawn a third too large; only the PDF
    /// viewer is handed the whole number.
    ///
    /// MUTATION: hand every seat the whole number above the window's scale, and
    /// this page is owed 2.0.
    #[test]
    fn a_page_on_a_fractional_display_keeps_the_windows_scale() {
        let mut seat = seat_at(1.5);
        committed(&mut seat, HTML);
        assert_eq!(seat.document, WebDocument::Page);
        assert_eq!(seat.rasterization_owed(), Some(1.5));
    }

    /// RED — **a display change re-derives the PDF's number**: 1.25 is owed
    /// 2.0, and a whole-number display is owed itself.
    ///
    /// MUTATION: send the window's scale to every seat, and the PDF carried to
    /// the 125 % display is owed 1.25.
    #[test]
    fn a_pdf_carried_to_another_display_is_owed_that_displays_whole_scale() {
        let mut seat = seat_at(1.5);
        committed(&mut seat, PDF);
        for (display, owed) in [(1.25, 2.0), (1.75, 2.0), (2.0, 2.0), (1.0, 1.0), (3.0, 3.0)] {
            seat.set_device_scale(display)
                .expect("a seat with no controller says nothing and fails at nothing");
            assert_eq!(
                seat.rasterization_owed(),
                Some(owed),
                "a PDF on a {display} display"
            );
        }
    }

    /// RED — **a spare adopted into a PDF seat is told the PDF's number.**
    ///
    /// The spare was parked on its own blank page and told the window's scale;
    /// adoption forgets everything its controller was told
    /// ([`WebSeat::take_address`]), re-says the target window's scale (as
    /// `Runtime::adopt_spare_web_page` does), and the PDF it then navigates to
    /// commits.
    ///
    /// MUTATION: send the window's scale to every seat, and the adopted PDF is
    /// owed 1.5.
    #[test]
    fn a_spare_adopted_into_a_pdf_is_owed_the_pdfs_scale() {
        let mut seat = seat_at(1.5);
        committed(&mut seat, BLANK_PAGE);
        seat.rastered = Some(1.5);
        assert_eq!(seat.rasterization_owed(), None, "the parked spare is told");

        seat.take_address(SeatAddress {
            page: page(2, 1),
            window: window(0x2222),
        });
        seat.set_device_scale(1.5)
            .expect("a seat with no controller says nothing and fails at nothing");
        assert_eq!(seat.rasterization_owed(), Some(1.5));
        committed(&mut seat, PDF);
        assert_eq!(seat.rasterization_owed(), Some(2.0));
    }

    /// RED — **a seat that moves between a PDF and a page is re-told each way**,
    /// on the commit, like a display change.
    ///
    /// MUTATION: send the window's scale to every seat, and the PDF legs are
    /// owed 1.5 — and with the engine already holding 1.5, nothing at all.
    #[test]
    fn a_seat_moving_between_a_pdf_and_a_page_is_retold_on_each_commit() {
        let mut seat = seat_at(1.5);
        let mut told = Vec::new();
        for uri in [PDF, HTML, PDF] {
            committed(&mut seat, uri);
            let owed = seat.rasterization_owed();
            if let Some(scale) = owed {
                seat.rastered = Some(scale);
            }
            told.push(owed);
        }
        assert_eq!(told, [Some(2.0), Some(1.5), Some(2.0)]);
        committed(&mut seat, PDF);
        assert_eq!(
            seat.rasterization_owed(),
            None,
            "a second commit of the same kind owes nothing"
        );
    }

    /// **Which addresses are a PDF**: the file's own extension in any case,
    /// decoded for a local file, cut from the query and fragment for any other.
    #[test]
    fn a_pdf_is_an_address_whose_file_ends_in_pdf() {
        for pdf in [
            "file:///D:/reports/report.pdf",
            "file:///D:/reports/REPORT.PDF",
            "file:///D:/My%20Reports/r%2Epdf",
            "file:///D:/reports/report.pdf#page=3",
            "https://example.com/papers/a.pdf",
            "https://example.com/papers/a.pdf?download=1#page=2",
        ] {
            assert_eq!(web_document(pdf, None), WebDocument::Pdf, "{pdf}");
        }
        for page in [
            BLANK_PAGE,
            "file:///D:/reports/index.html",
            "file:///D:/reports/report.pdf.html",
            "file:///D:/pdf/index.html",
            "https://example.com/pdf",
            "https://example.com/a.html?file=b.pdf",
            "https://example.com/.pdf",
        ] {
            assert_eq!(web_document(page, None), WebDocument::Page, "{page}");
        }
    }

    /// **A seat whose navigation to `uri` goes ahead** — the engine's own event,
    /// digested the way a live seat digests it.
    fn navigating(seat: &mut WebSeat, uri: &str) {
        let mut outcomes = Vec::new();
        seat.digest(
            &bt_platform::WebEvent::NavigationStarting {
                uri: uri.to_owned(),
                cancelled: false,
                issued: None,
            },
            &mut outcomes,
        );
    }

    /// **The server's answer for `uri`**, digested as a live seat digests it.
    fn served(seat: &mut WebSeat, uri: &str, content_type: &str) {
        let mut outcomes = Vec::new();
        seat.digest(
            &bt_platform::WebEvent::DocumentServed {
                uri: uri.to_owned(),
                content_type: content_type.to_owned(),
            },
            &mut outcomes,
        );
        assert!(
            !outcomes
                .iter()
                .any(|outcome| matches!(outcome, WebOutcome::Fault(_))),
            "a seat with no controller tells nothing and fails at nothing: {outcomes:?}"
        );
    }

    const SERVED_PDF: &str = "https://example.com/download?id=7";

    /// RED (T-PDF-CONTENT-TYPE) — **a server's PDF at an address with no `.pdf` in
    /// it is told the whole scale**, its response arriving before the commit.
    ///
    /// MUTATION: decide by the address alone (drop the served type), and the
    /// PDF from `/download?id=7` is a page owed 1.5 — drawn stretched.
    #[test]
    fn an_extensionless_address_served_as_pdf_is_owed_the_whole_scale() {
        let mut seat = seat_at(1.5);
        navigating(&mut seat, SERVED_PDF);
        served(&mut seat, SERVED_PDF, "application/pdf");
        committed(&mut seat, SERVED_PDF);
        assert_eq!(seat.document, WebDocument::Pdf);
        assert_eq!(seat.rasterization_owed(), Some(2.0));
    }

    /// RED (T-PDF-CONTENT-TYPE) — **a response that arrives after its commit
    /// re-tells the scale**, as a display change does.
    ///
    /// MUTATION: only keep the served type for the next commit (no re-check at
    /// `DocumentServed`), and the late PDF is a page owed 1.5.
    #[test]
    fn a_pdf_response_after_its_commit_retells_the_scale() {
        let mut seat = seat_at(1.5);
        navigating(&mut seat, SERVED_PDF);
        committed(&mut seat, SERVED_PDF);
        seat.rastered = Some(1.5);
        assert_eq!(seat.rasterization_owed(), None, "a page, told 1.5");
        served(&mut seat, SERVED_PDF, "application/pdf");
        assert_eq!(seat.document, WebDocument::Pdf);
        assert_eq!(seat.rasterization_owed(), Some(2.0));
    }

    /// RED (T-PDF-CONTENT-TYPE) — **a `.pdf` address served as a PDF is told once**:
    /// the response and the commit agree, and a second of either owes nothing.
    ///
    /// MUTATION: read a served PDF as a page (invert the essence test), and the
    /// `.pdf` the address rule always got right is owed 1.5.
    #[test]
    fn a_pdf_address_served_as_pdf_is_told_once() {
        const ADDRESS: &str = "https://example.com/papers/a.pdf";
        let mut seat = seat_at(1.5);
        navigating(&mut seat, ADDRESS);
        served(&mut seat, ADDRESS, "application/pdf");
        committed(&mut seat, ADDRESS);
        assert_eq!(seat.rasterization_owed(), Some(2.0));
        seat.rastered = Some(2.0);
        served(&mut seat, ADDRESS, "application/pdf");
        committed(&mut seat, ADDRESS);
        assert_eq!(seat.rasterization_owed(), None, "nothing twice");
    }

    /// RED (T-PDF-CONTENT-TYPE) — **an HTML page answered at a `.pdf` address is a
    /// page**: the response wins the other way too.
    ///
    /// MUTATION: let the address rule win when it says PDF, and the HTML page is
    /// owed 2.0 — drawn a third too large.
    #[test]
    fn html_served_at_a_pdf_address_is_a_page() {
        const ADDRESS: &str = "https://example.com/papers/a.pdf";
        let mut seat = seat_at(1.5);
        navigating(&mut seat, ADDRESS);
        served(&mut seat, ADDRESS, "text/html; charset=utf-8");
        committed(&mut seat, ADDRESS);
        assert_eq!(seat.document, WebDocument::Page);
        assert_eq!(seat.rasterization_owed(), Some(1.5));
    }

    /// RED (T-PDF-CONTENT-TYPE) — **a new navigation forgets what the last response
    /// said**: a commit with no response of its own is judged by its address, even
    /// when it is the address the last response answered.
    ///
    /// MUTATION: never forget `served` at `NavigationStarting`, and the second
    /// commit of `/download?id=7` is judged by the first one's `application/pdf` —
    /// owed 2.0 for a document nobody said was a PDF.
    #[test]
    fn a_new_navigation_forgets_what_the_last_response_said() {
        let mut seat = seat_at(1.5);
        navigating(&mut seat, SERVED_PDF);
        served(&mut seat, SERVED_PDF, "application/pdf");
        committed(&mut seat, SERVED_PDF);
        seat.rastered = Some(2.0);

        navigating(&mut seat, SERVED_PDF);
        committed(&mut seat, SERVED_PDF);
        assert_eq!(seat.document, WebDocument::Page);
        assert_eq!(seat.rasterization_owed(), Some(1.5));
    }

    /// RED (T-PDF-CONTENT-TYPE) — **the response for the next document never judges
    /// the one still on the glass**; it waits for its own commit.
    ///
    /// MUTATION: apply a response to whatever is committed, and the PDF still on
    /// the glass is re-told 1.5 the moment the next page's `text/html` arrives.
    #[test]
    fn the_next_documents_response_never_judges_the_one_on_the_glass() {
        const NEXT: &str = "https://example.com/next";
        let mut seat = seat_at(1.5);
        navigating(&mut seat, SERVED_PDF);
        served(&mut seat, SERVED_PDF, "application/pdf");
        committed(&mut seat, SERVED_PDF);
        seat.rastered = Some(2.0);

        navigating(&mut seat, NEXT);
        served(&mut seat, NEXT, "text/html");
        assert_eq!(seat.document, WebDocument::Pdf);
        assert_eq!(seat.rasterization_owed(), None);
        committed(&mut seat, NEXT);
        assert_eq!(seat.document, WebDocument::Page);
        assert_eq!(seat.rasterization_owed(), Some(1.5));
    }

    /// **What a served media type says**, whatever the address: its essence, in any
    /// case, parameters ignored; with none, or an empty one, the address decides.
    ///
    /// MUTATION: compare the whole header to `application/pdf`, and a server's
    /// `application/pdf; charset=binary` is a page; read an empty type as a type,
    /// and a `.pdf` sent with `Content-Type:` empty is a page owed 1.5.
    #[test]
    fn a_served_media_type_decides_both_ways() {
        for served in [
            "application/pdf",
            "APPLICATION/PDF",
            "application/pdf; charset=binary",
            " application/pdf ",
        ] {
            assert_eq!(
                web_document(SERVED_PDF, Some(served)),
                WebDocument::Pdf,
                "{served}"
            );
        }
        for served in ["text/html", "application/octet-stream", "application/pdfx"] {
            assert_eq!(
                web_document("https://example.com/a.pdf", Some(served)),
                WebDocument::Page,
                "{served}"
            );
        }
        assert_eq!(web_document(SERVED_PDF, None), WebDocument::Page);
        assert_eq!(
            web_document("https://example.com/a.pdf", None),
            WebDocument::Pdf
        );
        for empty in ["", " ", "; charset=binary"] {
            assert_eq!(
                web_document("https://example.com/a.pdf", Some(empty)),
                WebDocument::Pdf,
                "an empty type is no type: {empty:?}"
            );
        }
    }

    /// RED (T-PDF-CONTENT-TYPE review) — **a served PDF whose address then changes
    /// only its fragment stays a PDF**: `#page=3` is the same document, so the
    /// response that said what it is still says so.
    ///
    /// MUTATION: match the served address to the commit exactly instead of as the
    /// same resource, and the PDF re-decided by its address is a page owed 1.5.
    #[test]
    fn a_served_pdf_whose_fragment_changes_stays_a_pdf() {
        let mut seat = seat_at(1.5);
        navigating(&mut seat, SERVED_PDF);
        served(&mut seat, SERVED_PDF, "application/pdf");
        committed(&mut seat, SERVED_PDF);
        seat.rastered = Some(2.0);
        committed(&mut seat, &format!("{SERVED_PDF}#page=3"));
        assert_eq!(seat.document, WebDocument::Pdf);
        assert_eq!(seat.rasterization_owed(), None);
    }
}

/// **A page's floor stands exactly while the page is on the glass** (§7.14d).
///
/// A floor is one texel of the window's ground colour stretched over the page's
/// rectangle, and it is opaque. Every page's floor is added at the beginning of
/// the window's DirectComposition child list with its own page directly above
/// it, so a window holding two pages stacks them
/// `[ground₂, web₂, ground₁, web₁, gpu]` — **the floor of the page opened first
/// is above every page opened after it.** That costs nothing while both are on
/// the glass, because two panes do not overlap; it costs everything the moment
/// one goes off the glass, because its floor was placed by the last frame that
/// showed it and, before this section, nothing ever took it down.
///
/// Photographed on the machine (release, isolated profile, two tabs each holding
/// the same `.pdf`, user report of 2026-09-05): the page in front stood at
/// `x 2428..3400` and the page behind had left its floor at `x 2680..3400`, and
/// the reader saw the document in a 252 px band down the left of a 972 px pane
/// with the window's ground colour over the rest of it.
#[cfg(test)]
mod placement_tests {
    use super::*;

    fn rectangle(x: i32, width: u32) -> WebBounds {
        WebBounds {
            x,
            y: 196,
            width,
            height: 1804,
        }
    }

    /// RED — **a page that has left the glass owes the compositor its absence.**
    ///
    /// This is the whole of the report. `Hidden` used to be unsayable: the cache
    /// was the rectangle a page stood at, so "off the glass" and "never placed"
    /// were one value and the hidden arm made no call at all. The floor stayed
    /// where the last showing frame put it.
    ///
    /// MUTATION: answer `None` for a hidden page — the shipped shape — and a
    /// window whose second tab is in front draws that tab's page through
    /// whatever the first tab's floor leaves uncovered.
    #[test]
    fn a_page_that_has_left_the_glass_owes_the_compositor_its_absence() {
        let stood_at = WebPresence::Shown(rectangle(2680, 720));
        assert_eq!(
            placement_owed(WebPresence::Hidden, Some(stood_at)),
            Some(WebPresence::Hidden),
            "the floor that was standing at the old rectangle has to be told to \
             stop standing there"
        );
        assert_eq!(
            placement_owed(WebPresence::Hidden, None),
            Some(WebPresence::Hidden),
            "and a pair the compositor has been told nothing about is owed the \
             same answer, because a rebuilt visual arrives uncropped"
        );
    }

    /// RED — **a page that has come back onto the glass is owed its rectangle
    /// again**, whichever way it left.
    ///
    /// The other half of the same transition, and the one that would make the
    /// cure worse than the disease if it were missing: a pair cropped to nothing
    /// stays cropped to nothing until something says otherwise, so a page whose
    /// tab comes back to the front would be a permanently blank pane.
    #[test]
    fn a_page_that_has_come_back_is_owed_its_rectangle_again() {
        let here = WebPresence::Shown(rectangle(2428, 972));
        assert_eq!(
            placement_owed(here, Some(WebPresence::Hidden)),
            Some(here),
            "coming back onto the glass is a placement like any other"
        );
        assert_eq!(
            placement_owed(here, None),
            Some(here),
            "and so is a first open"
        );
    }

    /// RED — **a placement that has not moved is never made twice.**
    ///
    /// This is what lets both arms sit on the frame path: the placement is asked
    /// every frame, on the pane's own clock, and sixty identical COM calls a
    /// second is what a missing cache looks like. Both arms, because the hidden
    /// one is now a call too — a page on a background tab must not re-crop its
    /// pair sixty times a second for the whole time that tab is behind.
    #[test]
    fn a_placement_that_has_not_moved_is_never_made_twice() {
        let here = WebPresence::Shown(rectangle(2428, 972));
        assert_eq!(placement_owed(here, Some(here)), None);
        assert_eq!(
            placement_owed(WebPresence::Hidden, Some(WebPresence::Hidden)),
            None
        );
    }

    /// RED — **a rectangle that moved is owed, and moving is the whole of the
    /// test**: a pair standing at one rectangle and asked for another is asked
    /// for the new one even though both are `Shown`.
    #[test]
    fn a_pair_that_moved_is_owed_where_it_moved_to() {
        let was = WebPresence::Shown(rectangle(2680, 720));
        let now = WebPresence::Shown(rectangle(2428, 972));
        assert_eq!(placement_owed(now, Some(was)), Some(now));
    }
}

#[cfg(test)]
mod presence_tests {
    use super::*;

    /// RED — a seat with no rectangle has no page on it.
    ///
    /// Which is the same door three separate facts come through: the tab was
    /// switched away (the seat is not in the active tab's layout at all), the
    /// fit ladder dropped the seat, or focus mode parked it off stage. All three
    /// end as `device_rect: None`, and all three mean the same thing to a
    /// WebView — hide it, because a hidden WebView stops its timers and its
    /// requestAnimationFrame entirely (`w0p-evidence.md` §1 gate 8: 1 811 ms of
    /// CPU and 718 frames visible, 0 and 0 hidden).
    #[test]
    fn a_seat_with_no_rectangle_hides_the_page() {
        assert_eq!(web_presence(None, false), WebPresence::Hidden);
    }

    /// RED — and so does a modal, because the scrim is painted over the whole
    /// window by wgpu and the page is underneath wgpu. A hole punched through a
    /// scrim is a page the reader can see through a dimmed window.
    #[test]
    fn a_modal_hides_the_page_rather_than_being_shown_through() {
        let body = [10.0, 20.0, 210.0, 120.0];
        assert_eq!(web_presence(Some(body), true), WebPresence::Hidden);
    }

    /// RED — and the rectangle it is shown at is the seat's body in physical
    /// pixels, rounded outwards so no hairline of window shows at the seam.
    #[test]
    fn a_presented_seat_shows_the_page_at_its_body_rectangle() {
        let body = [10.4, 20.6, 210.2, 120.9];
        assert_eq!(
            web_presence(Some(body), false),
            WebPresence::Shown(WebBounds {
                x: 10,
                y: 20,
                width: 201,
                height: 101,
            })
        );
    }

    /// RED — a body that has collapsed to nothing is not a one-pixel page.
    #[test]
    fn a_body_with_no_area_hides_the_page() {
        assert_eq!(
            web_presence(Some([10.0, 20.0, 10.0, 120.0]), false),
            WebPresence::Hidden
        );
        assert_eq!(
            web_presence(Some([10.0, 20.0, 210.0, 20.0]), false),
            WebPresence::Hidden
        );
    }
}

/// **The five failure cards, and the rules that pick one** (§7.7 ④, W2 slice ④).
///
/// Every reason a card carries comes from a machine — the loader, the engine's
/// `WebErrorStatus`, the navigation gate's own [`Refusal`], the address door's
/// answer about a download's URL — and these are the tests of the picking rather
/// than of the drawing. Not one of them needs a browser.
#[cfg(test)]
mod fault_tests {
    use super::*;
    use crate::i18n::Text;

    /// The six, so that a seventh cannot arrive without somebody writing its
    /// sentence here.
    fn every_fault() -> Vec<WebFault> {
        vec![
            WebFault::RuntimeMissing {
                detail: "CreateCoreWebView2Environment failed (0x80070002)".to_owned(),
            },
            WebFault::EngineDidNotStart {
                detail: "CreateCoreWebView2Environment failed (0x8007000e)".to_owned(),
            },
            WebFault::DidNotLoad {
                url: "http://127.0.0.1:9134/报告".to_owned(),
                detail: "CannotConnect".to_owned(),
            },
            WebFault::RenderProcessGone,
            WebFault::Blocked {
                url: "mailto:someone@example.com".to_owned(),
                refusal: Refusal::ExternalScheme,
            },
            WebFault::DownloadRefused {
                file_name: "report.pdf".to_owned(),
                target: None,
            },
            WebFault::DownloadRefused {
                file_name: "report.pdf".to_owned(),
                target: Some("http://127.0.0.1:9134/report.pdf".to_owned()),
            },
        ]
    }

    /// **The sixth card** (user ruling 2026-08-25) — an engine that would not
    /// come up is a card of this family, and its verb is a way back.
    ///
    /// What this replaces is a rectangle of ground colour: the environment and
    /// the controller could both fail with a runtime installed, and neither drew
    /// anything at all — the fact went to `stderr` and the seat showed a
    /// coloured hole that looks exactly like an empty pane. §7.11 booked it
    /// twice, once as「第六张卡的那句话得有人裁」and once as debt ⓑ.
    ///
    /// MUTATION ①: drop the `self.fault = …` from the controller arm and the
    /// first `is_some` goes red — the seat is back to the ground-colour hole.
    /// MUTATION ②: give the card `WebFaultVerb::Reload` and the verb assertion
    /// goes red: reload asks a host that does not exist to read a page it never
    /// had.
    /// MUTATION ③: clear the fault on the *environment*'s success rather than
    /// the controller's and the "half an engine is not one" assertion goes red.
    #[test]
    fn an_engine_that_would_not_come_up_is_a_card_and_not_a_coloured_hole() {
        use super::rehost_address_tests::{detached, page, window};

        let mut seat = detached(SeatAddress {
            page: page(1, 1),
            window: window(0x2222),
        });
        let mut outcomes = Vec::new();
        assert_eq!(
            seat.machine.request("https://example.com/"),
            WebEffect::Ignore
        );
        let generation = seat.machine.generation();

        // The environment comes up; the controller does not.
        seat.digest(
            &WebEvent::Environment {
                generation,
                error: None,
            },
            &mut outcomes,
        );
        assert!(seat.fault().is_none(), "nothing has failed yet");
        seat.digest(
            &WebEvent::Controller {
                generation,
                error: Some("CreateCoreWebView2Controller failed (0x8007000e)".to_owned()),
            },
            &mut outcomes,
        );
        let fault = seat.fault().cloned().expect("a card, not a coloured hole");
        assert_eq!(
            fault,
            WebFault::EngineDidNotStart {
                detail: "CreateCoreWebView2Controller failed (0x8007000e)".to_owned(),
            },
            "the fact under the sentence is the SDK's own error string"
        );
        assert_eq!(
            fault.verb(),
            Some(WebFaultVerb::RestartTheEngine),
            "and the one verb asks for the engine, not for a page there never was"
        );
        assert!(
            !fault.stands_over_the_page(),
            "there is no page behind it to stand over"
        );
        assert_eq!(seat.machine.state, WebState::Failed);

        // The verb: a new generation, and the same effect a browser crash takes.
        assert_eq!(seat.machine.restart(), WebEffect::RebuildFromScratch);
        let retry = seat.machine.generation();
        assert!(retry > generation, "a retry is a new generation");
        assert_eq!(seat.machine.state, WebState::EnvironmentPending);
        assert!(
            seat.fault().is_some(),
            "and the card stays up while the attempt is in flight — an attempt \
             that fails again would otherwise have flashed the seat blank"
        );
        assert_eq!(
            seat.machine.restart(),
            WebEffect::Ignore,
            "a second press while it is already coming up starts nothing"
        );

        // Half an engine is not an engine: the card leaves at the controller.
        seat.digest(
            &WebEvent::Environment {
                generation: retry,
                error: None,
            },
            &mut outcomes,
        );
        assert!(
            seat.fault().is_some(),
            "an environment that succeeds into a controller that never answers \
             would otherwise take the card away and leave the hole back"
        );
        seat.digest(
            &WebEvent::Controller {
                generation: retry,
                error: None,
            },
            &mut outcomes,
        );
        assert!(seat.fault().is_none(), "the engine is up; the card is gone");

        // A card about an *address* is not this family and survives an engine
        // coming up under it.
        seat.fault = Some(WebFault::Blocked {
            url: "mailto:someone@example.com".to_owned(),
            refusal: Refusal::ExternalScheme,
        });
        seat.digest(
            &WebEvent::Controller {
                generation: retry,
                error: None,
            },
            &mut outcomes,
        );
        assert!(
            matches!(seat.fault(), Some(WebFault::Blocked { .. })),
            "only the engine's own family is cleared by the engine coming up"
        );
    }

    /// PIN (§7.7 ④; owner's ruling 2026-10-09) — **one headline, at most one fact, at most one
    /// verb, and none for an address that does not open.**
    ///
    /// 「一图五行、一句话一事实一动词、无旁白」. The shape is the ruling: a row
    /// of buttons is the program handing its own decision back to the reader.
    /// The two cards about an address — did not load, refused — share the
    /// headline `Cannot open`, name the address, say why on the fact line, and
    /// have no button: `⟳`, the field and `⧉` stand right above them.
    ///
    /// MUTATIONS:
    /// ① give any card a second verb — there is nowhere to put it, which is the
    ///    point of `verb()` being one value;
    /// ② let an engine's fact carry a sentence — the assertion on the full stop
    ///    goes red.
    #[test]
    fn every_failure_says_one_headline_at_most_one_fact_and_at_most_one_verb() {
        for fault in every_fault() {
            let say = fault.say();
            assert!(!say.trim().is_empty(), "{fault:?} says nothing");
            if fault.address().is_some() {
                assert_eq!(say, Text::WebFailCannotOpen.text(), "{fault:?}");
                assert_eq!(fault.verb_text(), None, "{fault:?} has a button");
            } else {
                assert!(
                    say.ends_with('.') || say.ends_with('。'),
                    "{fault:?}'s sentence is a sentence: {say:?}"
                );
                let verb = fault.verb_text().expect("a way out").text();
                assert!(!verb.trim().is_empty(), "{fault:?} offers no way out");
            }
            // A fact is a thing you can copy into a bug report: no engine's or
            // file's fact ends in a full stop. A refused address's fact is why,
            // in one sentence.
            if let Some(detail) = fault.detail()
                && !matches!(fault, WebFault::Blocked { .. })
            {
                assert!(
                    !detail.ends_with('.') && !detail.ends_with('。'),
                    "{fault:?}'s fact reads as prose: {detail:?}"
                );
            }
        }
        // The crash is the one with no fact at all, and that is the mock-up's
        // own answer: a renderer's exit hands over no code a reader could act on.
        assert_eq!(WebFault::RenderProcessGone.detail(), None);
        assert_eq!(
            WebFault::RenderProcessGone.verb_text(),
            Some(Text::PreviewWebReload),
            "and the way out is the button the head already carries"
        );
    }

    /// RED (T-WEB-PANE-ADDRESS, owner's ruling 2026-10-09) — **a page that cannot open says
    /// `Cannot open`, names the address, says why in one line, and offers no button.**
    ///
    /// The engine's fault and the policy's refusal are one card with two different fact lines:
    /// `WebErrorStatus`'s own name for the first, the `Refusal`-derived sentence for the second —
    /// which names the scheme only when the scheme is why (`https://user:pass@…` is refused for
    /// its password, not for being `https:`).
    ///
    /// MUTATIONS: give `DidNotLoad` back `{host} did not respond.` as its `say` (the first
    /// headline goes red); give `Blocked` back its `Copy address` verb (the button assertion goes
    /// red); answer every refusal with `web_fail_blocked_scheme` (the password row goes red).
    #[test]
    fn a_page_that_cannot_open_names_the_address_and_why_and_has_no_button() {
        let asked = "https://no-such-host.invalid/文档/页面?q=中文";
        let failed =
            load_fault(asked, false, 13, None).expect("a name that did not resolve is a card");
        assert_eq!(failed.say(), "Cannot open");
        assert_eq!(failed.address(), Some(asked), "the address asked, in full");
        assert_eq!(failed.detail().as_deref(), Some("HostNameNotResolved"));
        assert_eq!(failed.verb_text(), None);
        assert_eq!(failed.verb(), None);
        for (url, refusal, why) in [
            (
                "mailto:x@y",
                Refusal::ExternalScheme,
                "mailto: addresses do not open in a preview.",
            ),
            (
                "javascript:alert('文')",
                Refusal::ScriptOrInlineScheme,
                "javascript: addresses do not open in a preview.",
            ),
            (
                "https://user:pass@example.com/报告",
                Refusal::UserInfo,
                "This address does not open in a preview.",
            ),
            // F-SWEEP-2-048: text that is not an address is said to be invalid, not blocked.
            (
                "https://例子.测试：/文档",
                Refusal::InvalidHost,
                "This address is not valid.",
            ),
        ] {
            let refused = WebFault::Blocked {
                url: url.to_owned(),
                refusal,
            };
            assert_eq!(refused.say(), "Cannot open", "{url}");
            assert_eq!(refused.address(), Some(url), "{url}");
            assert_eq!(refused.detail().as_deref(), Some(why), "{url}");
            assert_eq!(refused.verb(), None, "{url}: the card has no button");
        }
    }

    /// PIN (§7.7 ④, W2 slice ④) — **one of the five stands over a page and four
    /// replace one.**
    ///
    /// The download is the one that keeps what is behind it, because what was
    /// cancelled is the download and the page is still standing where the reader
    /// left it. The other four have nothing behind them to keep: take one away
    /// and what is left is the black hole a hidden WebView draws
    /// (`w0-evidence.md` §2⑨), which is why they have no Escape.
    ///
    /// MUTATION: make `stands_over_the_page` answer `true` for the crash — the
    /// seat stops hiding its page (`Runtime::sync_web_page`), the hole is
    /// punched over the card, and the card is invisible.
    #[test]
    fn only_the_download_stands_over_a_page() {
        for fault in every_fault() {
            let expected = matches!(fault, WebFault::DownloadRefused { .. });
            assert_eq!(fault.stands_over_the_page(), expected, "{fault:?}");
        }
    }

    /// PIN (§7.8 ③) — **the blocked card's fact names the scheme the door named, and
    /// through the door's own parser.**
    ///
    /// `webnav::scheme_of` is the one reader; 「不另起第二种解析」. An address
    /// that carries no scheme gets the sentence that names none rather than a
    /// sentence with a hole in it.
    #[test]
    fn the_blocked_card_names_the_scheme_the_door_named() {
        let blocked = |url: &str| {
            WebFault::Blocked {
                url: url.to_owned(),
                refusal: Refusal::ExternalScheme,
            }
            .detail()
            .unwrap_or_default()
        };
        assert!(blocked("mailto:a@b.c").starts_with("mailto:"));
        assert!(blocked("javascript:alert(1)").starts_with("javascript:"));
        assert_eq!(
            blocked("not an address"),
            Text::WebFailBlockedSay.text(),
            "an address with no scheme gets the sentence that names none"
        );
        // The address itself is on the card, in full, on its own line.
        assert_eq!(
            WebFault::Blocked {
                url: "mailto:a@b.c".to_owned(),
                refusal: Refusal::ExternalScheme,
            }
            .address(),
            Some("mailto:a@b.c")
        );
    }

    /// PIN (§7.7 ④) — **a refused navigation is not a page that did not load.**
    ///
    /// Both complete with `IsSuccess == false`. One is the policy working and
    /// already has a card of its own; the other is the network. Without the
    /// distinction, every `· blocked` in the foot would also raise a
    /// 「did not respond」 over the seat.
    ///
    /// MUTATION: drop the `OPERATION_CANCELED` arm and the first assertion goes
    /// red — which is exactly the double card the ruling forbids.
    #[test]
    fn a_cancelled_navigation_is_not_a_page_that_did_not_load() {
        assert_eq!(load_fault("http://127.0.0.1:9134/x", false, 14, None), None);
        assert_eq!(load_fault("http://127.0.0.1:9134/x", true, 0, None), None);
        let fault = load_fault("http://127.0.0.1:9134/x", false, 12, None).expect("a card");
        assert_eq!(
            fault,
            WebFault::DidNotLoad {
                url: "http://127.0.0.1:9134/x".to_owned(),
                detail: "CannotConnect".to_owned(),
            }
        );
    }

    /// PIN (方案 §0, R1-16) — **a cancelled download raises a card, and the
    /// card's button is the press that hands anything over.**
    ///
    /// 方案 §0 reads 「取消并外开可重放的 GET URL,不可重放者提示无法下载」, and
    /// what 「可重放」 means is not guessed at — it is the address door's own
    /// answer, because a `blob:` or a `data:` URL names memory inside a page
    /// rather than a request anybody else can make. What moved is *when* the
    /// address leaves: a page that starts a download the reader never asked for
    /// used to reach the machine's real browser with no press at all, on an
    /// address the page chose. So the replayable address goes on the card and
    /// the reader's press is what spends it.
    ///
    /// MUTATION: hand the replayable address over as an outcome and the first
    /// case leaves the window with nobody having pressed anything.
    #[test]
    fn a_cancelled_download_offers_its_address_and_never_spends_it_alone() {
        let replayable =
            download_answer("http://127.0.0.1:9134/report.pdf", r"C:\Users\a\report.pdf");
        assert_eq!(
            replayable,
            WebFault::DownloadRefused {
                // The card names the file and not the path it would have been
                // written to: a reader is looking for the thing they asked for.
                file_name: "report.pdf".to_owned(),
                target: Some("http://127.0.0.1:9134/report.pdf".to_owned()),
            }
        );
        assert_eq!(
            replayable.verb(),
            Some(WebFaultVerb::OpenDownloadInBrowser(
                "http://127.0.0.1:9134/report.pdf".to_owned()
            )),
            "the address is on the button, which is where a press can reach it"
        );

        let unreplayable = download_answer("blob:http://127.0.0.1/9f2", r"C:\Users\a\report.pdf");
        assert_eq!(
            unreplayable,
            WebFault::DownloadRefused {
                file_name: "report.pdf".to_owned(),
                target: None,
            }
        );
        assert_eq!(
            unreplayable.verb(),
            Some(WebFaultVerb::OpenPageInBrowser),
            "nothing to replay, so the page that asked is what is offered"
        );
        assert_eq!(
            download_answer("data:text/csv,a%2Cb", "table.csv"),
            WebFault::DownloadRefused {
                file_name: "table.csv".to_owned(),
                target: None,
            }
        );
    }

    /// PIN (方案 §0's five extras) — **`Ctrl`+wheel walks a ladder, and the
    /// ladder has two ends.**
    ///
    /// A ladder and not a multiplier: a multiplier has no bottom and no top and
    /// never lands on a round number, and `1.0` has to be a rung so that the way
    /// back to unzoomed is a detent rather than an aim.
    #[test]
    fn the_zoom_ladder_steps_and_stops() {
        assert!((zoom_step(1.0, true) - 1.10).abs() < 1e-9);
        assert!((zoom_step(1.0, false) - 0.90).abs() < 1e-9);
        // Both ends hold.
        assert!((zoom_step(3.0, true) - 3.0).abs() < 1e-9);
        assert!((zoom_step(0.25, false) - 0.25).abs() < 1e-9);
        // A factor that is not on the ladder joins it at the nearest rung rather
        // than stepping off a value the ladder does not have.
        assert!((zoom_step(1.03, true) - 1.10).abs() < 1e-9);
        assert!((zoom_step(1.03, false) - 0.90).abs() < 1e-9);
        // And a walk out and back lands exactly where it started, which is the
        // whole reason the rungs are named numbers.
        let mut factor = 1.0;
        for _ in 0..4 {
            factor = zoom_step(factor, true);
        }
        for _ in 0..4 {
            factor = zoom_step(factor, false);
        }
        assert!((factor - 1.0).abs() < 1e-9);
    }

    /// PIN (user ruling 2026-08-25) — **the factor a notch reports is the
    /// engine's, read back after the step and not the number this window asked
    /// for.**
    ///
    /// A `ZoomFactor` is the controller's property and `SetZoomFactor` is a
    /// request: the engine clamps it, a page's own `Ctrl`+`=` moves it without
    /// this window hearing, and a seat whose controller is not up yet takes the
    /// call and does nothing at all. A percentage composed from what was *asked*
    /// would be a number this window made up about somebody else's page — and it
    /// would be wrong in exactly the three cases a reader would notice.
    ///
    /// A source pin, and for [`the_host_asks_its_own_gate_before_it_issues_its_own_navigation`]'s
    /// reason: reaching `ZoomFactor` needs a live controller, and what a machine
    /// can hold is the shape of the four lines — ask the engine first, step from
    /// *that*, and store what the engine says afterwards.
    ///
    /// RED GATE: it was red the day it was written. `zoom_by` stepped from a
    /// `self.zoom` field and assigned the asked-for rung to it, so that field was
    /// this window's memory of its own request and the engine was never asked at
    /// all. The field is gone with this change — a second copy of a number the
    /// engine now answers is `docs/CONVENTIONS.md` §3's write-only field.
    #[test]
    fn a_zoom_notch_reports_the_factor_the_engine_ended_up_at() {
        let source = crate::test_support::squeezed_body("WebSeat", "zoom_by");
        let step = concat!(
            "letcurrent=self.host.z",
            "oom();letnext=zoom_step(current,up);"
        );
        assert_eq!(
            source.matches(step).count(),
            1,
            "the ladder is walked from the engine's own factor"
        );
        let after = &source[source.find(step).expect("the step just counted")..];
        assert!(
            after.contains(concat!("self.host.set_z", "oom(next)?;")),
            "the step is requested"
        );
        assert!(
            after.contains(concat!("letsettled=self.host.z", "oom();")),
            "and what the engine settled on is read back rather than assumed"
        );
    }

    /// PIN — **every refusal the door can give has a card that can say it.**
    ///
    /// `webnav::Refusal` is ten variants and the blocked card is what a reader
    /// sees for any of them; this is the sweep that keeps an eleventh from
    /// arriving with nothing to draw.
    #[test]
    fn every_refusal_can_be_drawn() {
        for refusal in [
            Refusal::ScriptOrInlineScheme,
            Refusal::FileScheme,
            Refusal::BrowserInternalScheme,
            Refusal::ExternalScheme,
            Refusal::UserInfo,
            Refusal::NetworkPath,
            Refusal::ControlOrWhitespace,
            Refusal::NoHost,
            Refusal::InvalidHost,
            Refusal::NotMinted,
            Refusal::Empty,
        ] {
            let fault = WebFault::Blocked {
                url: "ftp://example.com/x".to_owned(),
                refusal,
            };
            assert!(!fault.say().is_empty(), "{refusal:?}");
            assert!(
                fault.detail().is_some_and(|why| !why.is_empty()),
                "{refusal:?} says why"
            );
            assert_eq!(fault.verb(), None, "{refusal:?}: the card has no button");
            assert!(!fault.stands_over_the_page());
        }
    }
}

/// **Where a non-address goes** (§7.7 ②, 方案 §0's five extras).
#[cfg(test)]
mod search_tests {
    use super::*;

    /// PIN — **a non-address becomes an address, and the address goes back
    /// through the door.**
    ///
    /// `webnav::Decision::Search` hands over the *intent*; what this slice owns
    /// is the URL, the encoding and which engine. The composed URL gets no more
    /// trust for having been built here than a typed one does — 「钉不是授权」
    /// said about the one URL this window writes itself — so the test asserts
    /// the address door takes it, not merely that the string looks right.
    ///
    /// MUTATION: skip the second `address_bar` and the rule stops being 「所有
    /// 顶层导航都过门」 for exactly one caller.
    #[test]
    fn a_search_is_composed_into_an_address_the_door_takes() {
        for engine in [
            SearchEngineV1::DuckDuckGo,
            SearchEngineV1::Bing,
            SearchEngineV1::Google,
        ] {
            let url = search_url(engine, "ripgrep");
            assert!(
                url.starts_with("https://"),
                "{engine:?} composes an https address: {url}"
            );
            assert!(matches!(
                crate::webnav::address_bar(&url),
                crate::webnav::Decision::Navigate(_)
            ));
        }
        // Three engines, three addresses — a name in the file and a constant in
        // this build, never a template a person can put anything into.
        assert_eq!(
            search_url(SearchEngineV1::DuckDuckGo, "ripgrep"),
            "https://duckduckgo.com/?q=ripgrep"
        );
        assert_eq!(
            search_url(SearchEngineV1::Bing, "ripgrep"),
            "https://www.bing.com/search?q=ripgrep"
        );
        assert_eq!(
            search_url(SearchEngineV1::Google, "ripgrep"),
            "https://www.google.com/search?q=ripgrep"
        );
    }

    /// PIN — **form encoding, because a query string is a form.**
    ///
    /// A space is `+` and everything outside the unreserved set is
    /// percent-encoded, which is what every search box on the web has sent since
    /// forms existed. Without it `c++ std::string` arrives as a different query
    /// and `a&b=c` arrives as three parameters.
    ///
    /// MUTATION: pass the query through untouched and the door itself refuses it
    /// — a space inside something that has already named a scheme is
    /// `Refusal::ControlOrWhitespace`, which is this rule and the URL rule
    /// agreeing rather than two rules.
    #[test]
    fn a_query_is_form_encoded_on_its_way_into_the_address() {
        let url = search_url(SearchEngineV1::DuckDuckGo, "c++ std::string");
        assert_eq!(url, "https://duckduckgo.com/?q=c%2B%2B+std%3A%3Astring");
        assert!(matches!(
            crate::webnav::address_bar(&url),
            crate::webnav::Decision::Navigate(_)
        ));
        // An ampersand would otherwise start a second parameter, and a `#` would
        // cut the query in half.
        assert_eq!(
            search_url(SearchEngineV1::Bing, "a&b=c#d"),
            "https://www.bing.com/search?q=a%26b%3Dc%23d"
        );
        // Non-ASCII goes out as UTF-8 bytes, percent by percent.
        assert_eq!(
            search_url(SearchEngineV1::Google, "中文"),
            "https://www.google.com/search?q=%E4%B8%AD%E6%96%87"
        );
        // And the unreserved set is left alone, because encoding a character
        // that never needed it makes an address nobody can read back.
        assert_eq!(
            search_url(SearchEngineV1::DuckDuckGo, "a-b_c.d~e9"),
            "https://duckduckgo.com/?q=a-b_c.d~e9"
        );
    }

    /// PIN (§7.7 ④) — **the address field lights up red only for what will not
    /// be navigated to, and a word is not one of those.**
    ///
    /// 「说在打字的地方」 is about a refusal; a non-address is not refused, it is
    /// searched. An empty field is unfinished rather than wrong.
    #[test]
    fn the_field_reddens_for_a_refusal_and_not_for_a_word() {
        let red = |input: &str| {
            !WebSeat::would_go_to(input, SearchEngineV1::DuckDuckGo, LocalFrame::default())
        };
        assert!(!red(""));
        assert!(!red("   "));
        assert!(!red("localhost:5173/app"));
        assert!(
            !red("how do i pin a pane"),
            "a word is a search, not a refusal"
        );
        assert!(red("javascript:alert(1)"));
        assert!(red("file:///C:/Windows/win.ini"));
        assert!(red("mailto:a@b.c"));
    }

    /// RED GATE (user report 2026-08-25) — **the spelling this window seeds the
    /// field with is not a spelling it refuses.**
    ///
    /// Open the address editor on a local page and the draft is `D:\…\x.pdf`,
    /// which is §7.8 ⑩′'s ruling and is deliberate. The whole line came up in
    /// `--err`: this window telling its reader that its own answer is wrong.
    ///
    /// It was red the day it was written, on the first line, and the reason is
    /// the reason the fix is a new arm rather than a new caller: both halves
    /// were minting the path into the `file:` URL it names and handing *that* to
    /// a door that refuses `file:` from everywhere and always will.
    #[test]
    fn the_path_this_window_seeds_is_not_red_while_it_is_being_typed() {
        let engine = SearchEngineV1::DuckDuckGo;
        let taken = |input: &str| WebSeat::would_go_to(input, engine, LocalFrame::default());
        // The draft is this machine's own spelling of the page's path.
        let seeded = crate::test_support::host_spelling;
        assert!(taken(&seeded(r"D:\Developer\folio-pdf-test.pdf")));
        assert!(taken(&seeded(r"C:\Users\me\report.html")));
        assert!(taken(&seeded(r"D:\a folder\notes#1.html")));
        // And nothing was loosened: rubbish is still rubbish, and a `file:`
        // *string* is still somebody else's string.
        assert!(!taken("javascript:alert(1)"));
        assert!(!taken("file:///C:/Windows/win.ini"));
        assert!(taken("https://example.com/"));
    }

    /// PIN (user report 2026-08-25) — **the colour and the commit are one
    /// judgement, and it is the arm that differs, not the answer.**
    ///
    /// [`judge_address`] is what both halves read, so the thing worth pinning is
    /// which arm each kind of input lands in: a page spelled as a path is a
    /// `LocalPage` and reaches the disk, everything else is the address door's
    /// business, and a name this window does not open as a page is not made into
    /// one by being typed into a page's address field.
    ///
    /// RED (M-SWEEP-048) — **the commit asks the disk once, for a page and a
    /// document alike, and a path that names no file is said in the field.**
    ///
    /// A document that is there is handed back in the spelling typed — the
    /// document door names what it opens from it — and a page is minted from
    /// the disk's own spelling.
    ///
    /// MUTATION: answer `Refused(None)` for a missing file in `commit_local` and
    /// the first assertion goes red: Enter over a path to nothing would press to
    /// nothing, with no word said.
    #[test]
    fn a_path_that_names_no_file_is_said_in_the_field() {
        let folder = bt_testpath::temp_path("m-sweep-address-commit");
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).expect("a scratch folder");
        let notes = folder.join("笔记.md");
        let page = folder.join("报告.html");
        std::fs::write(&notes, "# 笔记").expect("a document");
        std::fs::write(&page, "<p>报告</p>").expect("a page");

        assert_eq!(
            commit_local(folder.join("不在.md"), false),
            LocalCommit::Refused(Some(AddressRefusal::NoSuchFile))
        );
        assert_eq!(
            commit_local(folder.join("不在.html"), true),
            LocalCommit::Refused(Some(AddressRefusal::NoSuchFile)),
            "a page that is not there is said the same way"
        );
        assert_eq!(
            commit_local(notes.clone(), false),
            LocalCommit::Document(notes)
        );
        assert!(
            matches!(
                commit_local(page, true),
                LocalCommit::Page { ref url, .. } if url.starts_with("file:")
            ),
            "a page is minted into the one `file:` URL the seat may load"
        );
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// **And a path is a path on every platform** (M-SWEEP-048, ruling
    /// 2026-10-09): a string that parses as a local filesystem path *here* —
    /// absolute, under `~`, or `./`/`../`-relative — is a document address and
    /// never a search phrase. The table is each spelling against both
    /// platforms; a run asserts its own platform's column.
    ///
    /// MUTATION: drop `path_names_a_page` from `local_page` and the `notes.md`
    /// line goes red — a document would be handed to the engine because it was
    /// typed at a seat that happened to hold a page. Answer `None` from
    /// `webnav::local_path_spelling` (search everything with a slash) and the
    /// table goes red: the POSIX path on a Mac, and the `~` and relative rows on
    /// both.
    #[test]
    fn the_field_and_the_commit_read_one_judgement() {
        let engine = SearchEngineV1::DuckDuckGo;
        // A path typed into the field, in this machine's own spelling.
        let host_path = crate::test_support::host_path;
        let home = host_path(r"C:\Users\张三");
        let folder = host_path(r"D:\Developer\报告");
        let frame = LocalFrame {
            home: Some(&home),
            folder: Some(&folder),
        };
        let judged = |input: &str| judge_address(input, engine, frame);
        let report = host_path(r"D:\Developer\report.html");
        let notes = host_path(r"D:\Developer\notes.md");

        assert_eq!(judged("  "), AddressVerdict::Draft);
        assert_eq!(
            judged(&report.to_string_lossy()),
            AddressVerdict::LocalPage(report.clone())
        );
        assert_eq!(
            judged("https://example.com/x?y=1"),
            AddressVerdict::Address("https://example.com/x?y=1".to_owned())
        );
        assert_eq!(
            judged("how do i pin a pane"),
            AddressVerdict::Address("https://duckduckgo.com/?q=how+do+i+pin+a+pane".to_owned()),
            "a phrase is composed into an address, and that address went through the door"
        );
        // A document is not made into a page by the field it was typed into: the
        // engine lane is `path_names_a_page`'s answer everywhere else in this
        // window, and a second answer here would be a `.md` that opens as a page
        // from the address row and as text from every other door. It opens as a
        // document, as a file dropped on the pane does.
        assert_eq!(
            judged(&notes.to_string_lossy()),
            AddressVerdict::Document(notes.clone())
        );

        // The table: one spelling per row, the Windows column and the Mac
        // column. `Search` is the phrase composed into the engine's address.
        #[derive(Debug, PartialEq)]
        enum Lands {
            Document(PathBuf),
            Search,
            Refused,
        }
        let lands = |verdict: AddressVerdict| match verdict {
            AddressVerdict::LocalPage(path) | AddressVerdict::Document(path) => {
                Lands::Document(path)
            }
            AddressVerdict::Address(target) if target.starts_with(search_prefix(engine)) => {
                Lands::Search
            }
            AddressVerdict::Refuse => Lands::Refused,
            other => panic!("{other:?} is not a row of this table"),
        };
        let rows = [
            // A Windows path: a document there, an unknown scheme on a Mac.
            (
                r"D:\Developer\notes.md",
                Lands::Document(PathBuf::from(r"D:\Developer\notes.md")),
                Lands::Refused,
            ),
            // A POSIX path: a root-relative name on Windows, which is no path
            // this rule takes, and a document on a Mac.
            (
                "/Users/me/笔记.md",
                Lands::Search,
                Lands::Document(PathBuf::from("/Users/me/笔记.md")),
            ),
            // Under the account's home, on both.
            (
                "~/notes.md",
                Lands::Document(home.join("notes.md")),
                Lands::Document(home.join("notes.md")),
            ),
            // Relative to the folder of the page the seat shows, `..` folded.
            (
                "./notes.md",
                Lands::Document(folder.join("notes.md")),
                Lands::Document(folder.join("notes.md")),
            ),
            (
                "../说明.md",
                Lands::Document(host_path(r"D:\Developer\说明.md")),
                Lands::Document(host_path(r"D:\Developer\说明.md")),
            ),
            // A phrase with a slash in it is a phrase.
            ("a/b c", Lands::Search, Lands::Search),
        ];
        for (typed, on_windows, on_a_mac) in rows {
            assert_eq!(
                lands(judged(typed)),
                crate::test_support::on_this_host(on_windows, on_a_mac),
                "{typed:?} typed into a page's address field"
            );
        }
        // A relative spelling on a seat with no folder — a web page's — names no
        // file here, and the field says so rather than searching for it.
        assert_eq!(
            judge_address("./notes.md", engine, LocalFrame::default()),
            AddressVerdict::Refuse
        );
        // A network path never becomes a local page: where `\` is a separator
        // (Windows) the spelling is a share, and `local_path_of` names no local
        // path for it, so `judge_address` refuses it; elsewhere it is no path at
        // all and goes to the address door.
        assert!(
            !matches!(
                judged(r"\\server\share\report.html"),
                AddressVerdict::LocalPage(_)
            ),
            "a network path is never a local page"
        );
    }
}

/// **The engine's presence is answered by a real attempt, inside a clock**
/// (`docs/DESIGN.md` §7.36).
///
/// Gate 5 photographed a preview pane on a machine with no WebView2 that drew
/// *nothing at all*: no absence card, no refusal card, and not a byte on
/// `stderr` — because `CreateCoreWebView2EnvironmentWithOptions` answered
/// `0x80070002` where it stood, `WebSeat::open` handed that back as an `Err`,
/// and its caller inserted no seat. A card is something a seat draws.
#[cfg(test)]
mod color_scheme_tests {
    use super::rehost_address_tests::{detached, page, window};
    use super::*;

    /// RED (0.4.4 ticket 09) — **the scheme a page is told follows the `Web pages` row, and where
    /// the row follows the theme, it follows Folio's ground.**
    ///
    /// The whole rule is six cells, and every one of them is written out: the two pinned rows
    /// ignore the theme entirely, and the followed one is the theme. The owner's ruling of
    /// 2026-09-21 is the first row; the other two are the setting it asked for.
    ///
    /// MUTATION: make `FollowTheme` answer `Light` whatever the theme (what the engine's own
    /// default amounts to on a light desktop) and the dark cell of the first row goes red.
    #[test]
    fn the_scheme_a_page_is_told_follows_the_setting_and_the_theme() {
        use WebColorScheme::{Dark, Light};
        for (setting, on_light, on_dark) in [
            (WebColorSchemeV1::FollowTheme, Light, Dark),
            (WebColorSchemeV1::Light, Light, Light),
            (WebColorSchemeV1::Dark, Dark, Dark),
        ] {
            assert_eq!(
                web_color_scheme(setting, false),
                on_light,
                "{setting:?} on a light theme"
            );
            assert_eq!(
                web_color_scheme(setting, true),
                on_dark,
                "{setting:?} on a dark theme"
            );
        }
    }

    /// RED (0.4.4 ticket 09) — **a theme change reaches every live web seat of the window, once
    /// each, and a palette change that did not cross light and dark reaches none.**
    ///
    /// The window keeps one page per pane across every tab, and a page on a tab nobody is
    /// looking at comes back into view in whatever scheme it was last told — so the change has to
    /// reach all of them, not the one in front. And the budget the ticket sets (A4): one platform
    /// call per live seat when the answer moves, none when it does not.
    ///
    /// The seats are real `WebSeat`s over the real host of this platform, with no engine asked
    /// for; what is read back is what each host was told, which is the value the install step
    /// hands the engine before its first navigation.
    ///
    /// MUTATION: tell only the first seat, or drop the "already holds it" comparison in
    /// `WebSeat::set_color_scheme`, and this fails — on the second seat, or on the count.
    #[test]
    fn a_theme_change_reaches_every_live_web_seat() {
        let mut seats: Vec<WebSeat> = [(1, 1), (1, 2), (2, 1)]
            .into_iter()
            .map(|(tab, seat)| {
                detached(SeatAddress {
                    page: page(tab, seat),
                    window: window(0x51),
                })
            })
            .collect();
        assert!(seats.iter().all(|seat| seat.color_scheme().is_none()));

        let dark = web_color_scheme(WebColorSchemeV1::FollowTheme, true);
        assert_eq!(
            tell_all_seat_its_color_scheme(seats.iter_mut(), dark),
            (3, None),
            "every seat is told, background tabs included"
        );
        assert!(
            seats
                .iter()
                .all(|seat| seat.color_scheme() == Some(WebColorScheme::Dark))
        );

        // A new dark scheme, or a contrast floor: the palette moved and the answer did not.
        assert_eq!(
            tell_all_seat_its_color_scheme(seats.iter_mut(), dark),
            (0, None),
            "an answer a seat already holds costs it nothing"
        );

        let light = web_color_scheme(WebColorSchemeV1::FollowTheme, false);
        assert_eq!(
            tell_all_seat_its_color_scheme(seats.iter_mut(), light),
            (3, None)
        );
        assert!(
            seats
                .iter()
                .all(|seat| seat.color_scheme() == Some(WebColorScheme::Light))
        );
    }
}

#[cfg(test)]
mod engine_absence_tests {
    use super::rehost_address_tests::{detached, page, window};
    use super::*;

    fn seat() -> WebSeat {
        detached(SeatAddress {
            page: page(1, 1),
            window: window(0x40),
        })
    }

    /// Both spellings of "there is no engine on this seat" send a reader
    /// somewhere: one to Microsoft, one back at the engine. Which of the two a
    /// machine gets is the loader's answer and not this test's business.
    fn is_an_engine_absence(fault: Option<&WebFault>) -> bool {
        matches!(
            fault,
            Some(WebFault::RuntimeMissing { .. } | WebFault::EngineDidNotStart { .. })
        )
    }

    /// RED — **an engine that never calls back is an engine that did not
    /// start, and the seat says so before the reader gives up.**
    ///
    /// The third of the three ways the question can be answered, and the only
    /// one with nothing to report: measured in `w0p-evidence.md` §3.4, an
    /// environment asked for over a folder the old browser still holds "does not
    /// fail loudly — it simply never calls back". Before this there was no clock
    /// on that silence at all, so the seat sat on ground colour for as long as
    /// the window lived.
    ///
    /// MUTATION: make the clock never come due and this returns nothing, which
    /// is the picture gate 5 took.
    #[test]
    fn an_engine_that_never_answers_draws_the_card_when_its_clock_runs_out() {
        let mut web = seat();
        let asked_at = Instant::now();
        web.engine_owes_an_answer = Some(asked_at + ENGINE_START_DEADLINE);
        assert!(
            web.engine_that_said_nothing(asked_at).is_empty(),
            "an engine still inside its deadline is an engine that may yet speak"
        );
        assert!(
            web.fault().is_none(),
            "and nothing is drawn over the seat while it may"
        );
        let outcomes = web.engine_that_said_nothing(asked_at + ENGINE_START_DEADLINE);
        assert!(
            matches!(outcomes.as_slice(), [WebOutcome::Fault(_)]),
            "the silence is reported exactly once, saw {outcomes:?}"
        );
        assert!(
            is_an_engine_absence(web.fault()),
            "and the seat wears one of the two engine cards, saw {:?}",
            web.fault()
        );
        assert_eq!(
            web.engine_owes_an_answer, None,
            "the debt is settled, so a second tick does not report it twice"
        );
        assert!(
            web.engine_that_said_nothing(asked_at + ENGINE_START_DEADLINE * 2)
                .is_empty()
        );
    }

    /// RED — **the window is told when to come back for that clock.**
    ///
    /// A deadline nobody looks at is not a deadline: `next_deadline` is what the
    /// event loop sleeps against, and before this it only ever named the browser
    /// wait — so the engine's clock would have been read whenever something else
    /// happened to wake the window, or never.
    #[test]
    fn the_window_is_woken_for_whichever_of_the_two_clocks_comes_first() {
        let mut web = seat();
        assert_eq!(web.next_deadline(), None, "a seat that owes nothing sleeps");
        let now = Instant::now();
        web.engine_owes_an_answer = Some(now + ENGINE_START_DEADLINE);
        assert_eq!(web.next_deadline(), Some(now + ENGINE_START_DEADLINE));
        web.waiting = Some((BrowserWait::Teardown, now + BROWSER_EXIT_DEADLINE * 3));
        assert_eq!(
            web.next_deadline(),
            Some(now + ENGINE_START_DEADLINE),
            "the sooner of the two, or the later one silently swallows it"
        );
        web.engine_owes_an_answer = None;
        assert_eq!(web.next_deadline(), Some(now + BROWSER_EXIT_DEADLINE * 3));
    }

    /// RED — **an answer settles the debt whichever way it answers.**
    ///
    /// An engine that failed has spoken, and a clock still running over it would
    /// replace the card it just drew — a "the engine did not start" over a
    /// runtime card, ten seconds after the reader had already been told what to
    /// install.
    #[test]
    fn an_engine_that_answers_takes_its_own_clock_down() {
        for error in [
            None,
            Some(String::from("CreateCoreWebView2Environment failed")),
        ] {
            let mut web = seat();
            web.engine_owes_an_answer = Some(Instant::now() + ENGINE_START_DEADLINE);
            let mut outcomes = Vec::new();
            web.digest(
                &bt_platform::WebEvent::Environment {
                    generation: web.machine.generation(),
                    error: error.clone(),
                },
                &mut outcomes,
            );
            assert_eq!(
                web.engine_owes_an_answer, None,
                "an environment that answered {error:?} has answered"
            );
            assert_eq!(
                is_an_engine_absence(web.fault()),
                error.is_some(),
                "a failure is a card and a success is not: {error:?}"
            );
        }
    }

    /// RED — **a fault the engine reports where it stands is a card on a seat,
    /// exactly as one its callback reports is.**
    ///
    /// The one place that turns "no engine here" into a card, asked directly.
    /// Which of the two cards a machine gets is the loader's answer — the
    /// machine this runs on decides that, and both of them send a reader
    /// somewhere.
    #[test]
    fn the_engine_that_did_not_start_leaves_a_card_and_says_so_once() {
        let mut web = seat();
        let mut outcomes = Vec::new();
        web.the_engine_did_not_start(String::from("0x80070002"), &mut outcomes);
        assert_eq!(
            outcomes,
            vec![WebOutcome::Fault(String::from("0x80070002"))],
            "the machine's own words travel out once, for the diagnostics log"
        );
        assert!(
            is_an_engine_absence(web.fault()),
            "and the seat wears the card that says it, saw {:?}",
            web.fault()
        );
        assert!(matches!(
            web.fault().and_then(WebFault::verb),
            Some(WebFaultVerb::DownloadTheRuntime | WebFaultVerb::RestartTheEngine)
        ));
        assert!(
            web.fault().and_then(WebFault::detail).is_some(),
            "carrying what the machine said, which is what the card's small \
             print is for"
        );
    }

    /// RED — **`open` hands back a seat and what the engine said, and never an
    /// `Err` for an engine that refused** — read in `open_on`, the one body a
    /// person's page and an agent's browser are opened through (0.5.0 ticket 20).
    ///
    /// This is gate 5's second red in one line of code. On the clean Win10 VM
    /// `CreateCoreWebView2EnvironmentWithOptions` answers `0x80070002` where it
    /// stands; `open` used to write `web.start_environment()?` and hand that
    /// back, and `open_web_page_on` printed a line into `diagnostics.log` and
    /// inserted **nothing** — so the pane it had already opened had no seat, and
    /// every card this seat can draw, the navigation gate's refusal card
    /// included, is something a seat draws. Nothing was wrong with the cards.
    ///
    /// A source pin and not a run, because the refusal it is about belongs to a
    /// machine with no runtime: `bt-app` forbids `unsafe`, so this process
    /// cannot point the loader at a folder that is not there, and a machine that
    /// *has* the runtime would answer this call by building a real browser.
    ///
    /// MUTATION: put the `?` back and this says so.
    #[test]
    fn open_answers_a_refusing_engine_with_a_seat_that_wears_the_card() {
        let open = crate::test_support::squeezed_body("WebSeat", "open_on");
        assert!(
            !open.contains(concat!("start_environment", "()")),
            "an engine that refuses to start is an answer about the engine, not \
             a reason for the pane to have no seat: `open` no longer takes the \
             answer as a `Result` it can hand back"
        );
        assert!(
            open.contains(concat!("web.start_", "environment(&mutoutcomes)")),
            "it asks through the one door, which is where the refusal is turned \
             into a card"
        );
        assert!(
            open.contains("Ok((web,outcomes))"),
            "and the caller is handed the seat and what the engine said on the way in"
        );
        // Every door into "ask the engine to exist" ends at the same two places:
        // the clock when the ask was taken, the card when it was refused.
        let asks = crate::test_support::squeezed_body("WebSeat", "start_environment");
        assert!(
            asks.contains("self.engine_owes_an_answer=Some(Instant::now()+ENGINE_START_DEADLINE)"),
            "an ask that was taken starts the clock that answers for it"
        );
        assert!(
            asks.contains(concat!(
                "Err(error)=>self.the_engine_did",
                "_not_start(error,outcomes)"
            )),
            "and an ask that was refused where it stood draws the card"
        );
    }
}

/// **A runtime that updates itself under a live page is a repair with two
/// halves, a bound, and a card at the end of it** (0.4.6 ticket 68; first
/// written on the 2026-09-16 branch `fix/webhost-rebuild-wedge` for crash review
/// C-2, C-10, C-16, C-17, and re-applied over the spare controller and the
/// single-owner environment slot).
///
/// Every one of these is an arm nothing exercised. The machine's own tests stop
/// at [`WebMachine`], and the arms that turn its effects into calls on a browser
/// sit behind a `Compositor`, which needs a real window — so the rebuild path
/// had a discriminator that was wrong in the only direction that matters and no
/// test could say so. What is asked of the seat here is only what needs no
/// window: the effects it answers with, the wait it arms, the budget it spends,
/// and the fields a late callback may not touch. A real WebView2 update cannot
/// be forced, so the seat's own state machine is what these drive.
#[cfg(test)]
mod rebuild_for_a_new_version_tests {
    use super::rehost_address_tests::{detached, page, window};
    use super::*;
    use bt_source::{Index, ItemQuery};

    fn seat() -> WebSeat {
        detached(SeatAddress {
            page: page(1, 1),
            window: window(0x40),
        })
    }

    /// A seat whose engine is up — the state an Evergreen update arrives in.
    pub(super) fn ready_seat() -> WebSeat {
        let mut web = seat();
        let _ = web.machine.request("https://example.com/");
        let generation = web.machine.generation();
        let _ = web.machine.on_environment(generation, true);
        let _ = web.machine.on_controller(generation, true);
        let _ = web.machine.on_events_installed(generation);
        assert_eq!(web.machine.state(), WebState::Ready, "the seat is up");
        web
    }

    fn is_an_engine_absence(fault: Option<&WebFault>) -> bool {
        matches!(
            fault,
            Some(WebFault::RuntimeMissing { .. } | WebFault::EngineDidNotStart { .. })
        )
    }

    /// RED (68) — **the wait is armed once and the rebuild happens once.**
    ///
    /// The wedge this pins: the rebuild was one effect that asked the seat's own
    /// `waiting` field which of its two halves it had been handed, and both
    /// producers of that effect clear the field before they emit it. So the arm
    /// always read "nothing is waiting", always closed the browser and always
    /// armed the wait again — and the half that forgets the environment and
    /// makes a new one was code nothing could reach. Every
    /// [`BROWSER_EXIT_DEADLINE`] the pane closed a controller it had already
    /// closed, for as long as the window lived, with no card over it: an open
    /// web pane dead for the session on any runtime self-update.
    ///
    /// MUTATION: give the two halves one effect again and discriminate on
    /// `self.waiting.is_none()` — the browser's obituary re-arms the wait
    /// instead of ending it.
    #[test]
    fn an_evergreen_update_waits_for_the_browser_and_then_rebuilds_once() {
        let mut web = ready_seat();
        let mut outcomes = Vec::new();

        let effect = web.digest(
            &bt_platform::WebEvent::NewBrowserVersionAvailable,
            &mut outcomes,
        );
        assert_eq!(
            effect,
            WebEffect::AwaitBrowserExitBeforeRebuild,
            "the browser under this page is alive, so it is asked to go first"
        );
        web.ask_the_browser_to_go_before_a_rebuild(&mut Vec::new());
        assert!(
            matches!(web.waiting, Some((BrowserWait::Rebuild, _))),
            "and the seat is waiting for it to, on a clock, saw {:?}",
            web.waiting.map(|(kind, _)| kind)
        );

        let effect = web.digest(
            &bt_platform::WebEvent::BrowserProcessExited { kind: 0 },
            &mut outcomes,
        );
        assert_eq!(
            effect,
            WebEffect::RebuildForNewVersion,
            "the browser has gone, which is the half that builds the new environment"
        );
        assert_eq!(
            web.waiting, None,
            "and the wait it ends is not armed a second time"
        );
    }

    /// RED (68) — **the deadline is not pushed out by a second notice.**
    ///
    /// Evergreen may say the same thing twice while the browser it is talking
    /// about is still on its way out. The wait's clock is the only backstop on
    /// the graceful path — where the obituary measured late once in eight and
    /// not at all once in eight — so a notice that re-armed it would move the
    /// one door that has to open, every time it arrived.
    ///
    /// MUTATION: take the already-waiting guard out of
    /// [`WebSeat::ask_the_browser_to_go_before_a_rebuild`] and the deadline
    /// moves.
    #[test]
    fn a_second_notice_while_the_browser_is_still_going_changes_nothing() {
        let mut web = ready_seat();
        web.ask_the_browser_to_go_before_a_rebuild(&mut Vec::new());
        let armed = web.waiting.expect("the first notice armed the wait");
        web.ask_the_browser_to_go_before_a_rebuild(&mut Vec::new());
        assert_eq!(
            web.waiting,
            Some(armed),
            "the same wait, on the same clock, and no second close"
        );
    }

    /// RED (68) — **a rebuild that never brings the engine back ends on a card,
    /// not on silence.**
    ///
    /// The bound and the sentence that goes with it. A repair asked for a fourth
    /// time without the engine once coming up is not a repair, and the seat says
    /// so with the card every other "there is no engine here" uses — one the
    /// reader can act on, whose verb asks for the engine again.
    ///
    /// MUTATION: let [`WebSeat::may_rebuild_for_a_new_version`] always answer
    /// `true` and the pane goes back to rebuilding in silence.
    #[test]
    fn a_rebuild_that_never_brings_the_engine_back_ends_on_a_card() {
        let mut web = ready_seat();
        let mut outcomes = Vec::new();
        for attempt in 1..=REBUILDS_BEFORE_THE_CARD {
            assert!(
                web.may_rebuild_for_a_new_version(&mut outcomes),
                "attempt {attempt} of {REBUILDS_BEFORE_THE_CARD} is inside the budget"
            );
            assert!(
                web.fault().is_none(),
                "and nothing is drawn over a repair that may still work"
            );
        }
        assert!(
            !web.may_rebuild_for_a_new_version(&mut outcomes),
            "the budget is spent, so no further environment is asked for"
        );
        assert!(
            is_an_engine_absence(web.fault()),
            "and the seat wears the card that says so, saw {:?}",
            web.fault()
        );
        assert_eq!(
            web.machine.state(),
            WebState::Failed,
            "in the one state the card's verb can act from"
        );
        assert_eq!(
            web.machine.restart(),
            WebEffect::RebuildFromScratch,
            "so pressing it asks for the engine again"
        );
    }

    /// RED (68) — **a controller that answered puts the budget back.**
    ///
    /// The bound is on rebuilds *since the engine was last up*, which is the
    /// only reading of it that does not punish a machine whose runtime updates
    /// itself three times over a long session, or a seat whose page came back
    /// perfectly well each time.
    ///
    /// MUTATION: drop the reset from `digest`'s successful `Controller` arm and
    /// the count stays at two.
    #[test]
    fn a_controller_that_answers_gives_the_next_update_a_full_budget() {
        let mut web = ready_seat();
        let mut outcomes = Vec::new();
        assert!(web.may_rebuild_for_a_new_version(&mut outcomes));
        assert!(web.may_rebuild_for_a_new_version(&mut outcomes));
        assert_eq!(web.rebuilds_for_a_new_version, 2);

        let generation = web.machine.generation();
        web.digest(
            &bt_platform::WebEvent::Controller {
                generation,
                error: None,
            },
            &mut outcomes,
        );
        assert_eq!(
            web.rebuilds_for_a_new_version, 0,
            "the engine is up, so the repair is over"
        );
    }

    /// RED (68) — **a callback from a generation nobody is waiting for touches
    /// nothing.**
    ///
    /// The shape: a slow engine start, the deadline firing, the card going up,
    /// the reader pressing Restart, and generation N's answer arriving after
    /// generation N+1 had asked its own question. The seat cleared
    /// `engine_owes_an_answer` and rewrote `fault` before anybody compared the
    /// numbers, so the stale answer took down the retry's only deadline and
    /// erased its only explanation — a pane in `ControllerPending` with no clock
    /// over it and nothing on it, for the rest of the session.
    ///
    /// MUTATION: take the two generation comparisons off the top of `digest`'s
    /// `Environment` and `Controller` arms and both halves fail.
    #[test]
    fn a_late_callback_from_an_abandoned_generation_leaves_the_retry_alone() {
        let mut web = seat();
        let mut outcomes = Vec::new();
        let _ = web.machine.request("https://example.com/");
        let stale = web.machine.generation();
        web.the_engine_did_not_start(String::from("0x80070002"), &mut outcomes);
        assert_eq!(web.machine.restart(), WebEffect::RebuildFromScratch);
        let retry = web.machine.generation();
        assert_ne!(retry, stale, "the retry is a new generation");

        // The retry has asked its own question and is inside its own clock, with
        // the card it is retrying from still standing over it.
        let owed = Instant::now() + ENGINE_START_DEADLINE;
        web.engine_owes_an_answer = Some(owed);

        let effect = web.digest(
            &bt_platform::WebEvent::Environment {
                generation: stale,
                error: Some(String::from("0x80070002")),
            },
            &mut outcomes,
        );
        assert_eq!(
            effect,
            WebEffect::Ignore,
            "the machine has always ignored a generation nobody waits for"
        );
        assert_eq!(
            web.engine_owes_an_answer,
            Some(owed),
            "and the retry keeps the only deadline it has"
        );

        let effect = web.digest(
            &bt_platform::WebEvent::Controller {
                generation: stale,
                error: None,
            },
            &mut outcomes,
        );
        assert_eq!(
            effect,
            WebEffect::CloseOrphanController(stale),
            "a stale controller is a live browser somebody still has to close"
        );
        assert_eq!(
            web.engine_owes_an_answer,
            Some(owed),
            "which is the whole reason the event is still handed to the machine"
        );
        assert!(
            is_an_engine_absence(web.fault()),
            "and the card the reader is looking at is still the retry's, saw {:?}",
            web.fault()
        );
    }

    /// RED (F-SWEEP-048, #27) — **a `target=_blank` link or a `window.open` behind a gesture
    /// opens its address as a new web pane, and the page that asked does not move.**
    ///
    /// The engine has already handled the request (`bt-platform`'s
    /// `a_window_request_is_handled_here_and_its_address_goes_to_the_caller`); the seat answers it
    /// with the address bar's own verdict — normalised as a typed address is — and leaves its own
    /// page alone: nothing loads here and the address it shows is unchanged.
    ///
    /// MUTATION: answer every allowed address with `NewWindow::Refused` in `new_window_verdict`
    /// (no pane opens).
    #[test]
    fn a_new_window_with_a_gesture_opens_its_address_as_a_new_pane() {
        let mut web = ready_seat();
        let before = web.page.url.clone();
        let mut outcomes = Vec::new();
        for (asked, opened) in [
            (
                "https://example.com/报告?q=中文",
                "https://example.com/报告?q=中文",
            ),
            ("http://0.0.0.0:8080/", "http://127.0.0.1:8080/"),
        ] {
            web.digest(
                &bt_platform::WebEvent::NewWindowRequested {
                    uri: asked.to_owned(),
                    user_initiated: true,
                },
                &mut outcomes,
            );
            assert_eq!(
                outcomes.pop(),
                Some(WebOutcome::NewWindow(NewWindow::Open(opened.to_owned()))),
                "{asked} opens as a new pane, as the address bar would have it"
            );
        }
        assert!(outcomes.is_empty(), "one answer per request");
        assert!(!web.page.loading, "the page that asked went nowhere");
        assert_eq!(web.page.url, before, "and still shows where it was");
    }

    /// RED (F-SWEEP-048, #27) — **a new window the address bar would refuse, or that no gesture is
    /// behind, opens nothing and is said as refused.**
    ///
    /// The address bar's door is the policy table (`webnav`); it has no gesture rule, so the
    /// engine's gesture reading is asked first — a page cannot open panes on its own.
    /// `window.open()` with no address asks for `about:blank`, which the address bar refuses.
    ///
    /// MUTATION: drop the `user_initiated` refusal from `new_window_verdict` (the last row
    /// opens), or open the request's own address on a refusal (the first row opens).
    #[test]
    fn a_new_window_the_address_bar_refuses_or_no_gesture_asked_for_opens_nothing() {
        let mut web = ready_seat();
        let mut outcomes = Vec::new();
        for (asked, user_initiated) in [
            ("javascript:alert('文')", true),
            ("data:text/html,<p>页</p>", true),
            ("file:///C:/Users/someone/secret.html", true),
            ("about:blank", true),
            ("mailto:someone@example.com", true),
            ("https://user:pass@example.com/", true),
            ("https://example.com/弹窗", false),
        ] {
            web.digest(
                &bt_platform::WebEvent::NewWindowRequested {
                    uri: asked.to_owned(),
                    user_initiated,
                },
                &mut outcomes,
            );
            assert_eq!(
                outcomes.pop(),
                Some(WebOutcome::NewWindow(NewWindow::Refused(asked.to_owned()))),
                "{asked} (gesture: {user_initiated}) opens nothing"
            );
        }
        assert!(!web.page.loading, "and the page that asked went nowhere");
    }

    /// RED (T-WEB-404-SAYS-UNKNOWN, ruling 2026-10-09) — **a server that answered is its page,
    /// and only a load that reached nothing is a card.**
    ///
    /// WebView2 completes a 404 with `IsSuccess == false` and `WebErrorStatus` `Unknown` (0); what
    /// tells it from a load that reached nothing is the HTTP status the server sent. The page
    /// stands: no card, the address committed for the row, the spinner stopped.
    ///
    /// MUTATION: a card for any failure (`page_arrived` answering `success` alone) and the 404
    /// and the 500 raise "did not respond" over the server's own page.
    #[test]
    fn a_page_the_server_answered_with_an_error_is_shown_and_carded_only_when_nothing_answered() {
        for (address, http_status) in [
            ("https://例子.测试/缺页", 404),
            ("https://example.com/missing", 404),
            ("http://127.0.0.1:5173/错误", 500),
        ] {
            let mut web = ready_seat();
            let mut outcomes = Vec::new();
            web.digest(
                &bt_platform::WebEvent::NavigationStarting {
                    uri: address.to_owned(),
                    cancelled: false,
                    issued: None,
                },
                &mut outcomes,
            );
            web.digest(
                &bt_platform::WebEvent::NavigationCompleted {
                    uri: address.to_owned(),
                    success: false,
                    status: 0,
                    http_status: Some(http_status),
                    issued: None,
                },
                &mut outcomes,
            );
            assert_eq!(web.fault, None, "{address} answered {http_status}: no card");
            assert_eq!(
                web.machine.recoverable_url(),
                Some(address),
                "the server's page is the page the row names"
            );
            assert!(outcomes.contains(&WebOutcome::Committed), "{outcomes:?}");
            assert!(!web.page.loading);
        }
        // Nothing answered — `Unknown` with no HTTP status — keeps its card, unchanged.
        let mut web = ready_seat();
        let mut outcomes = Vec::new();
        web.digest(
            &bt_platform::WebEvent::NavigationCompleted {
                uri: "http://10.255.255.1:81/文档".to_owned(),
                success: false,
                status: 0,
                http_status: None,
                issued: None,
            },
            &mut outcomes,
        );
        assert!(
            matches!(web.fault, Some(WebFault::DidNotLoad { .. })),
            "{:?}",
            web.fault
        );
        assert_ne!(
            web.machine.recoverable_url(),
            Some("http://10.255.255.1:81/文档")
        );
    }

    /// RED (68) — **a browser that dies under a loading page stops the spinner.**
    ///
    /// The renderer's own arm has always said so; the two browser-process doors
    /// route through [`WebSeat::browser_is_gone`], which did not — so a page
    /// caught mid-load kept a turning spinner and a Stop control aimed at a
    /// controller that no longer existed, over a seat that was busy rebuilding
    /// underneath it.
    ///
    /// MUTATION: take the two lines off the top of `browser_is_gone`.
    #[test]
    fn a_browser_that_dies_under_a_loading_page_stops_the_spinner() {
        for event in [
            bt_platform::WebEvent::BrowserProcessExited { kind: 0 },
            bt_platform::WebEvent::ProcessFailed {
                kind: 0,
                description: String::new(),
            },
        ] {
            let mut web = ready_seat();
            let mut outcomes = Vec::new();
            web.digest(
                &bt_platform::WebEvent::NavigationStarting {
                    uri: String::from("https://example.com/"),
                    cancelled: false,
                    issued: None,
                },
                &mut outcomes,
            );
            assert!(web.page.loading, "the page is loading");
            web.digest(&event, &mut outcomes);
            assert!(
                !web.page.loading,
                "and the browser drawing it has gone, so it is not: {event:?}"
            );
            assert_eq!(
                web.page.loading_since, None,
                "the clock and the flag travel together"
            );
        }
    }

    /// RED (68) — **presence is recorded after the engine took it, never
    /// before.**
    ///
    /// A source pin, because what it is about is a `SetIsVisible` that fails
    /// while the controller survives, and this process cannot make a real
    /// controller refuse one (a seat with no controller returns before the
    /// call). `apply_presence` says nothing when what it wants is what it last
    /// said, so a value written before a call that then failed is a value never
    /// said again — the seat certain the page is on the glass and the engine
    /// certain it is not, for the rest of the session. Read through
    /// `bt_source`, by item and not by file.
    ///
    /// MUTATION: move the assignment back above the `match` and this says so.
    #[test]
    fn what_the_engine_refused_is_not_remembered_as_said() {
        let body: String = Index::of_package("bt-app")
            .body_of(&ItemQuery::method("WebSeat", "apply_presence"))
            .unwrap_or_else(|failure| panic!("{failure}"))
            .lines()
            .filter(|line| !line.trim_start().starts_with("//"))
            .collect::<Vec<_>>()
            .join("\n")
            .chars()
            .filter(|character| !character.is_whitespace())
            .collect();
        let recorded = "self.presence=Some(self.wanted);";
        assert_eq!(
            body.matches(recorded).count(),
            1,
            "the cache is written in one place:\n{body}"
        );
        assert!(
            body.contains("told?;self.presence=Some(self.wanted);Ok(())"),
            "and after the call answered, not before it was made:\n{body}"
        );
    }
}

/// **A refused address is a card, and which card it is does not depend on
/// whether the engine felt like reporting the refusal** (`docs/DESIGN.md`
/// §7.43).
///
/// Gate 5's refusal probe on the machine that *has* a runtime: `file:` and
/// `mailto:` each drew 「…addresses do not open in a preview」 and
/// `javascript:alert(1)` drew nothing at all — the seat fell back to the empty
/// placeholder and the address row was blank. All three take the same arm of
/// [`crate::webnav::known_scheme`]'s classification; what differed was the
/// *door*. Browserless, because what is under test is which door answers.
/// **A page moved to another browser profile, and a person's Blank across a runtime update**
/// (0.5.0 T-05-BROWSER-PROFILES; Codex review of the branch, P2 switch and runtime update): what a
/// move keeps and what it lets go of at once, what the old browser still says after it, and the
/// Blank a rebuild asks for. No engine is asked for here: off the window thread the replacement
/// is refused where it stands, which is the refused replacement; the delayed one is the seat with
/// its start asked and unanswered, as [`WebSeat::start_environment`] leaves it.
#[cfg(test)]
mod profile_move_tests {
    use super::rebuild_for_a_new_version_tests::ready_seat;
    use super::*;
    use bt_platform::{BrowserProfile, EnvironmentRequest, WebEvent};

    const MOVED_ADDRESS: &str = "https://example.com/a";

    fn named_profile_request(id: &str) -> EnvironmentRequest {
        EnvironmentRequest::named(
            id.to_owned(),
            bt_testpath::temp_path(&format!("profile-move-{id}")),
        )
    }

    /// A seat whose page loaded [`MOVED_ADDRESS`] and said what it is, with history behind it, a
    /// magnification, a hover line and a navigation on its way.
    fn a_page_that_said_things() -> WebSeat {
        let mut web = ready_seat();
        let mut outcomes = Vec::new();
        for event in [
            WebEvent::NavigationStarting {
                uri: MOVED_ADDRESS.to_owned(),
                cancelled: false,
                issued: None,
            },
            WebEvent::SourceChanged {
                uri: MOVED_ADDRESS.to_owned(),
            },
            WebEvent::NavigationCompleted {
                uri: MOVED_ADDRESS.to_owned(),
                success: true,
                status: 0,
                http_status: Some(200),
                issued: None,
            },
            WebEvent::DocumentTitleChanged {
                title: "A page".to_owned(),
            },
            WebEvent::HistoryChanged {
                can_go_back: true,
                can_go_forward: true,
            },
            WebEvent::NavigationStarting {
                uri: "https://example.com/b".to_owned(),
                cancelled: false,
                issued: None,
            },
        ] {
            let _ = web.digest(&event, &mut outcomes);
        }
        web.page.hover = "https://example.com/c".to_owned();
        web.zoom_said = Some((1.5, Instant::now()));
        web.finding = true;
        web.found = "found".to_owned();
        assert_eq!(web.machine.recoverable_url(), Some(MOVED_ADDRESS));
        assert!(web.page.loading && web.page.can_go_back);
        web
    }

    /// RED (Codex review of the branch, P2) — **a moved page keeps its address and lets go of
    /// everything else the old browser said, at once; a replacement refused where it stands
    /// wears the engine card**: the address stays, and is what the new profile opens; the title,
    /// the history, the spinner, the hover line, the magnification and a find session are gone
    /// before the new browser says anything; the move is a new generation; and a refused start is
    /// the card whose `Restart` asks for the engine again.
    ///
    /// MUTATION: drop `the_page_left_its_controller` from `move_to_profile` — the old page's title
    /// and history stand over a page that has neither.
    #[test]
    fn a_moved_page_keeps_its_address_and_nothing_else_the_old_browser_said() {
        let mut web = a_page_that_said_things();
        let before = web.machine.generation();
        let _ = web.move_to_profile(named_profile_request("p1"));
        assert_eq!(
            web.pane_profile(),
            crate::browser_profiles::PaneProfile::Named("p1".to_owned())
        );
        assert_eq!(web.machine.generation(), before + 1, "a new generation");
        assert_eq!(web.page.url, MOVED_ADDRESS, "the address is kept");
        assert_eq!(
            web.identity(),
            Some(MOVED_ADDRESS),
            "and is the one asked for again"
        );
        assert_eq!(web.page.title, "", "the title is the old page's");
        assert!(
            !web.page.can_go_back && !web.page.can_go_forward,
            "the history starts again"
        );
        assert!(!web.page.loading && web.page.hover.is_empty());
        assert_eq!(web.zoom_said, None, "the zoom is the new controller's");
        assert!(!web.finding && web.found.is_empty());
        assert!(
            matches!(
                web.fault(),
                Some(WebFault::EngineDidNotStart { .. } | WebFault::RuntimeMissing { .. })
            ),
            "a refused replacement is the engine card: {:?}",
            web.fault()
        );
        assert_eq!(web.machine.state(), WebState::Failed);
        assert_eq!(
            web.machine.restart(),
            WebEffect::RebuildFromScratch,
            "whose verb asks for the engine again"
        );
    }

    /// RED (Codex review of the branch, P2) — **what the old browser answers after a move is not
    /// the new one's**: while the new profile's environment is asked for and not yet answered,
    /// the old generation's environment and controller answers — a failure, then a controller
    /// that came up late — draw no card, take no clock down and move nothing; the new
    /// generation's answer is heard. (The old controller's page events are the platform's to turn
    /// away: `bt_platform::WebHost::close` ends their epoch.)
    ///
    /// MUTATION: drop the generation check from `digest`'s `Environment` arm — the old browser's
    /// failure draws its card over the page on its way to the new profile.
    #[test]
    fn the_old_browsers_answers_after_a_move_are_not_the_new_ones() {
        let mut web = a_page_that_said_things();
        let old = web.machine.generation();
        // The move as `move_to_profile` makes it, its start asked and not yet answered.
        web.host.close();
        web.the_page_left_its_controller(&mut Vec::new());
        web.environment = named_profile_request("p2");
        assert!(web.machine.move_to_another_profile());
        let asked = Instant::now();
        web.engine_owes_an_answer = Some(asked + ENGINE_START_DEADLINE);
        let new = web.machine.generation();
        assert_eq!(new, old + 1);

        let mut outcomes = Vec::new();
        let late_failure = web.digest(
            &WebEvent::Environment {
                generation: old,
                error: Some("the old browser's environment failed".to_owned()),
            },
            &mut outcomes,
        );
        let late_controller = web.digest(
            &WebEvent::Controller {
                generation: old,
                error: None,
            },
            &mut outcomes,
        );
        assert_eq!(late_failure, WebEffect::Ignore);
        assert_eq!(
            late_controller,
            WebEffect::CloseOrphanController(old),
            "a controller nobody wants is closed"
        );
        assert_eq!(web.fault(), None, "no card from the old browser");
        assert!(outcomes.is_empty(), "nothing said: {outcomes:?}");
        assert_eq!(
            web.engine_owes_an_answer,
            Some(asked + ENGINE_START_DEADLINE),
            "the new start's clock still stands"
        );
        assert_eq!(web.machine.state(), WebState::EnvironmentPending);

        let heard = web.digest(
            &WebEvent::Environment {
                generation: new,
                error: None,
            },
            &mut outcomes,
        );
        assert_eq!(heard, WebEffect::CreateController, "the new one is heard");
        assert_eq!(web.engine_owes_an_answer, None);
    }

    /// RED (Codex review of the branch, second pass, item 2) — **a dead browser's two notices in
    /// one batch are one recovery, and the recovery's answer behind them is heard**: the old
    /// browser's `ProcessFailed` starts the rebuild (the host closes and moves to its next epoch);
    /// the same browser's `BrowserProcessExited` and a title its page said, drained in the same
    /// batch, are the closed controller's and are let go of; the replacement's answer, an
    /// answer to the rebuild's own ask, is read as the current generation's. (The answer carries
    /// an error because this process's start is refused where it stands; the card it draws is
    /// how the test sees that it was heard and not judged stale.)
    ///
    /// MUTATION: drop the `said_under` check from `drive_batch` — the exit starts a second
    /// recovery, the generation moves twice, and the replacement's answer is stale.
    #[test]
    fn a_dead_browsers_two_notices_in_one_batch_are_one_recovery_and_its_answer_is_heard() {
        let mut web = ready_seat();
        let before = web.machine.generation();
        let old = web.host.page_epoch();
        let replacement = before + 1;
        let said = |event| bt_platform::HeardWebEvent {
            epoch: Some(old),
            event,
        };
        let batch = vec![
            said(WebEvent::ProcessFailed {
                kind: 0,
                description: String::new(),
            }),
            said(WebEvent::BrowserProcessExited { kind: 0 }),
            said(WebEvent::DocumentTitleChanged {
                title: "the dead browser's page".to_owned(),
            }),
            bt_platform::HeardWebEvent {
                epoch: None,
                event: WebEvent::Environment {
                    generation: replacement,
                    error: Some("the replacement's answer".to_owned()),
                },
            },
        ];
        let _ = web.drive_batch(
            batch,
            &crate::headless::HeadlessCompositor::recording_alone(),
        );
        assert_eq!(
            web.machine.generation(),
            replacement,
            "one recovery, not one per notice"
        );
        assert_ne!(
            web.host.page_epoch(),
            old,
            "the rebuild closed the old controller"
        );
        assert_eq!(
            web.page.title, "",
            "the dead browser's title is not the page's"
        );
        assert!(
            matches!(
                web.fault(),
                Some(
                    WebFault::EngineDidNotStart { detail } | WebFault::RuntimeMissing { detail }
                ) if detail == "the replacement's answer"
            ),
            "the replacement's answer is the current generation's: {:?}",
            web.fault()
        );
    }

    /// The seat through a runtime update: the notice, the old browser gone, and the rebuild.
    fn through_a_runtime_update(web: &mut WebSeat) {
        let mut outcomes = Vec::new();
        assert_eq!(
            web.digest(&WebEvent::NewBrowserVersionAvailable, &mut outcomes),
            WebEffect::AwaitBrowserExitBeforeRebuild
        );
        web.ask_the_browser_to_go_before_a_rebuild(&mut Vec::new());
        let effect = web.digest(&WebEvent::BrowserProcessExited { kind: 0 }, &mut outcomes);
        assert_eq!(effect, WebEffect::RebuildForNewVersion);
        web.apply(
            effect,
            &crate::headless::HeadlessCompositor::recording_alone(),
            &mut outcomes,
        );
    }

    /// RED (Codex review of the branch, P2) — **a runtime update gives a person's Blank a new
    /// Blank, under the same root, while the old one's cleanup is still to come; an agent's
    /// Blank is the agent's**: the old Blank's folder is untouched by the rebuild (its cleanup is
    /// its own close's, held here), and the seat asks for a Blank of a new id beside it; a Blank
    /// with an endpoint keeps its request.
    ///
    /// MUTATION: drop `a_fresh_blank_for_the_person` from the `RebuildForNewVersion` arm — the
    /// rebuild asks for the folder the old Blank's cleanup is about to delete.
    #[test]
    fn a_runtime_update_gives_a_persons_blank_a_new_one_and_leaves_an_agents() {
        let root = bt_testpath::temp_path("profile-move-blank-root");
        let old_id = crate::browser_profiles::mint_blank_id();
        let old = EnvironmentRequest::blank(&root, &old_id, false).expect("a Blank");
        std::fs::create_dir_all(old.folder()).expect("the old Blank's folder");

        let mut web = ready_seat();
        web.environment = old.clone();
        through_a_runtime_update(&mut web);
        let BrowserProfile::Blank(new_id) = web.environment.profile().clone() else {
            panic!("still a Blank: {:?}", web.environment.profile());
        };
        assert_ne!(new_id, old_id, "a new Blank");
        assert_eq!(web.environment.folder().parent(), Some(root.as_path()));
        assert!(!web.environment.endpoint());
        assert!(
            old.folder().exists(),
            "the old Blank's folder is its cleanup's, still held"
        );

        let agents =
            EnvironmentRequest::blank(&root, &crate::browser_profiles::mint_blank_id(), true)
                .expect("an agent's Blank");
        let mut web = ready_seat();
        web.environment = agents.clone();
        web.opener = Some(an_opener());
        through_a_runtime_update(&mut web);
        assert_eq!(
            web.environment, agents,
            "an agent's Blank is the agent's to ask for"
        );

        let _ = std::fs::remove_dir_all(&root);
    }

    /// An opener, as the tool face makes one from a credential's caller.
    fn an_opener() -> BrowserOpener {
        let mut registry = crate::test_support::fixture_registry();
        let agent = crate::grant_card::grant_card_tests::running_agent(&mut registry);
        BrowserOpener {
            session: agent.session(),
            incarnation: agent.incarnation(),
            run: Some(agent.run()),
        }
    }

    /// RED (ticket 20, Codex's review P2) — **its opener's run ended while a runtime update's
    /// rebuild waited: no endpoint is asked for again without an opener**, by the rebuild or by a
    /// Restart after it. The release could not move the seat then (it waits for the old browser),
    /// so the seat still holds the agent's request when the rebuild comes; the rebuild, and a
    /// Restart after a failure, start a fresh Blank of the person's instead.
    ///
    /// MUTATION: drop the opener's check at the head of `start_environment` — the rebuild asks the
    /// agent's endpoint-bearing request again, with nobody to tell it to.
    #[test]
    fn a_run_ended_during_a_rebuild_wait_asks_no_endpoint_again() {
        let root = bt_testpath::temp_path("agent-blank-rebuild-root");
        let agents =
            EnvironmentRequest::blank(&root, &crate::browser_profiles::mint_blank_id(), true)
                .expect("an agent's Blank");
        let mut web = ready_seat();
        web.environment = agents.clone();
        web.opener = Some(an_opener());
        web.opened_by_an_agent = true;
        let mut outcomes = Vec::new();
        assert_eq!(
            web.digest(&WebEvent::NewBrowserVersionAvailable, &mut outcomes),
            WebEffect::AwaitBrowserExitBeforeRebuild
        );
        web.ask_the_browser_to_go_before_a_rebuild(&mut Vec::new());
        let fresh =
            EnvironmentRequest::blank(&root, &crate::browser_profiles::mint_blank_id(), false)
                .expect("a person's Blank");
        let _ = web.release_from_its_opener(fresh);
        assert_eq!(web.opener(), None, "the opener is gone");
        assert!(
            web.asks_an_endpoint(),
            "the move waits with the rebuild: the seat still holds the agent's request"
        );
        let effect = web.digest(&WebEvent::BrowserProcessExited { kind: 0 }, &mut outcomes);
        assert_eq!(effect, WebEffect::RebuildForNewVersion);
        let compositor = crate::headless::HeadlessCompositor::recording_alone();
        web.apply(effect, &compositor, &mut outcomes);
        assert!(!web.asks_an_endpoint(), "the rebuild asks for no endpoint");
        assert!(
            web.environment.profile().is_blank(),
            "a Blank of the person's"
        );
        assert_eq!(web.environment.folder().parent(), Some(root.as_path()));
        assert_ne!(web.environment, agents);

        // A Restart after a failed start, on a seat that still held the agent's request, asks
        // for none either.
        web.environment = agents;
        let _ = web.machine.on_environment(web.machine.generation(), false);
        let _ = web.restart_engine(&compositor);
        assert!(!web.asks_an_endpoint(), "a Restart asks for no endpoint");
        let _ = std::fs::remove_dir_all(&root);
    }
}

#[cfg(test)]
mod refusal_card_tests {
    use super::rehost_address_tests::{detached, page, window};
    use super::*;

    /// A seat whose controller carries every gate — which is what an install on
    /// a current runtime answers, and what makes these tests about the *door*
    /// rather than about the engine that could not be given one (R2-16).
    fn seat() -> WebSeat {
        let mut seat = detached(SeatAddress {
            page: page(1, 1),
            window: window(0x41),
        });
        seat.guards = bt_platform::WebGuards {
            script_dialogs: true,
            frame_navigation: true,
            resource_requests: true,
        };
        seat
    }

    /// The three addresses gate 5 pointed `BT_WEB_DEV` at, and the scheme each
    /// one's card has to name.
    const GATE_FIVE_REFUSALS: [(&str, &str); 3] = [
        ("javascript:alert(1)", "javascript"),
        ("file:///C:/Windows/win.ini", "file"),
        ("mailto:someone@example.com", "mailto"),
    ];

    /// RED — **`javascript:` is refused on the same card as `file:` and
    /// `mailto:`, from the same door, with the same sentence** (§7.43).
    ///
    /// MUTATION: put the `minted != Mint::Nothing` guard back around the third
    /// door and all three rows go red at once — which is the honest shape of the
    /// defect, because the two that *did* draw a card were drawing it on the
    /// engine's charity rather than on this window's rule.
    #[test]
    fn a_javascript_address_is_refused_on_a_card_like_file_and_mailto() {
        for (url, scheme) in GATE_FIVE_REFUSALS {
            let mut web = seat();
            let mut outcomes = Vec::new();
            let issued = web
                .issue(url, &Mint::Nothing, &mut outcomes)
                .expect("an address a reader asked for is never this program's own fault");
            assert_eq!(
                issued, None,
                "{url} was handed to the engine instead of being refused here"
            );
            assert_eq!(
                outcomes,
                vec![WebOutcome::Refused(url.to_owned())],
                "{url} left no line for the diagnostics log"
            );
            let fault = web.fault().expect("{url} left the seat with no card");
            assert!(
                matches!(fault, WebFault::Blocked { .. }),
                "{url} drew something other than the refusal card: {fault:?}"
            );
            assert_eq!(
                fault.detail(),
                Some(crate::i18n::web_fail_blocked_scheme(scheme)),
                "{url}'s card does not name the scheme that was refused"
            );
            assert_eq!(
                fault.address(),
                Some(url),
                "{url}'s card does not carry the address it is about"
            );
            assert_eq!(fault.verb(), None, "{url}'s card has a button");
        }
    }

    /// RED — **the three of them are one refusal to `webnav` as well**, so the
    /// card above is not three cards that happen to agree.
    #[test]
    fn the_one_classification_answers_for_all_three_schemes() {
        for (url, _) in GATE_FIVE_REFUSALS {
            assert!(
                matches!(
                    navigation_starting(url, &Mint::Nothing),
                    Decision::Refuse(
                        Refusal::ScriptOrInlineScheme
                            | Refusal::FileScheme
                            | Refusal::ExternalScheme
                    )
                ),
                "{url} is not turned away by the door the host asks"
            );
        }
    }

    /// RED — **an address the door admits is still issued, and it is issued as
    /// the door spelled it.**
    ///
    /// The other half: a gate that refused everything would pass the test above
    /// and ship a window that opens nothing.
    #[test]
    fn an_admitted_address_is_issued_in_the_form_the_door_named() {
        let mut web = seat();
        let mut outcomes = Vec::new();
        assert_eq!(
            web.issue("https://example.com/", &Mint::Nothing, &mut outcomes),
            Ok(Some(String::from("https://example.com/")))
        );
        assert!(outcomes.is_empty());
        assert!(web.fault().is_none());
        // The blank page and a minted file keep the door they have always had.
        assert_eq!(
            web.issue(BLANK_PAGE, &Mint::Blank, &mut outcomes),
            Ok(Some(BLANK_PAGE.to_owned()))
        );
        let minted = Mint::file(std::path::Path::new(r"C:\notes\a.html")).expect("a local path");
        let target = minted
            .target()
            .expect("a minted file names one URL")
            .to_owned();
        assert_eq!(
            web.issue(&target, &minted, &mut outcomes),
            Ok(Some(target.clone()))
        );
        // And a mint that does not admit what the host is issuing is this
        // program disagreeing with itself, which is a fault and not a card.
        assert!(
            web.issue("file:///C:/other.html", &minted, &mut outcomes)
                .is_err(),
            "a mismatched mint became a card blaming the reader for it"
        );
        assert!(web.fault().is_none());
    }

    /// RED — **the navigation the engine is told about is the one the door
    /// answered**, and there is no second road to `ICoreWebView2::Navigate`.
    ///
    /// A source pin for the reason §7.36's own is one: what it protects is a
    /// path only a machine with a live engine can walk, and the property worth
    /// carrying is that the arm has no way around the door.
    ///
    /// MUTATION: call `self.host.navigate(url)` with the effect's own string
    /// again and the second assertion goes red — the door's answer would be
    /// computed and thrown away.
    #[test]
    fn the_engine_is_only_ever_told_what_the_door_answered() {
        let source = crate::test_support::squeezed_body("WebSeat", "step");
        let start = source
            .find(concat!("WebEffect::", "Navigate(url)=>{"))
            .expect("the arm that issues a navigation");
        // The arm's opening: the door, the trace line, the rules, then the call — which grew by
        // a test engine's answer and its failure's road in ticket 25's rework 5.
        let arm = &source[start..start + 1000];
        assert!(
            arm.contains(concat!("self.", "issue(url,&minted,outcomes)?")),
            "the arm issues a navigation without asking the host's own door:\n{arm}"
        );
        assert!(
            arm.contains(concat!("self.host.", "navigate(&target)?")),
            "the engine is told something other than what the door answered:\n{arm}"
        );
        assert!(
            !arm.contains(concat!("if", "minted!=Mint::Nothing")),
            "the door still excuses every address that carries no mint, which is \
             every address a reader types:\n{arm}"
        );
    }
}

/// **The address row names what was asked until it is reached** (T-WEB-PANE-ADDRESS, owner's
/// ruling 2026-10-09).
#[cfg(test)]
mod asked_address_tests {
    use super::rebuild_for_a_new_version_tests::ready_seat;
    use super::*;
    use bt_platform::WebEvent;

    fn commit(web: &mut WebSeat, uri: &str) {
        let mut outcomes = Vec::new();
        web.digest(
            &WebEvent::NavigationStarting {
                uri: uri.to_owned(),
                cancelled: false,
                issued: None,
            },
            &mut outcomes,
        );
        web.digest(
            &WebEvent::SourceChanged {
                uri: uri.to_owned(),
            },
            &mut outcomes,
        );
        web.digest(
            &WebEvent::NavigationCompleted {
                uri: uri.to_owned(),
                success: true,
                status: 0,
                http_status: Some(200),
                issued: None,
            },
            &mut outcomes,
        );
    }

    fn complete(web: &mut WebSeat, uri: &str, status: i32) {
        let mut outcomes = Vec::new();
        web.digest(
            &WebEvent::NavigationCompleted {
                uri: uri.to_owned(),
                success: false,
                status,
                // A load that reached nothing: the one a card is for.
                http_status: None,
                issued: None,
            },
            &mut outcomes,
        );
    }

    /// RED — **while a page is on its way the row shows the address asked for, and after it
    /// fails to load it still does; a cancel gives the row back to the page that stands.**
    ///
    /// The row and the field both read `WebSeat::row_address`, so this is also what `Ctrl+L`
    /// opens on: a failed address can be corrected one character at a time.
    ///
    /// MUTATION: answer `row_address` with the committed URL first (or make `asked_url` always
    /// `None`) — the second assertion goes red: the row names the page before, not the one asked.
    #[test]
    fn the_row_names_the_address_asked_until_it_is_reached() {
        let mut web = ready_seat();
        assert_eq!(
            web.row_address(),
            "https://example.com/",
            "the first page, asked and not yet committed"
        );
        commit(&mut web, "https://example.com/");
        assert_eq!(web.row_address(), "https://example.com/");

        let asked = "https://例子.invalid/文档?q=中文";
        let _ = web.machine.request(asked);
        assert_eq!(
            web.row_address(),
            asked,
            "on its way: the asked address, not the page under it"
        );
        complete(&mut web, asked, 13);
        assert!(matches!(web.fault(), Some(WebFault::DidNotLoad { .. })));
        assert_eq!(web.row_address(), asked, "failed: still the asked address");

        let cancelled = "https://example.org/下载.zip";
        let _ = web.machine.request(cancelled);
        complete(&mut web, cancelled, WEB_ERROR_OPERATION_CANCELED);
        assert_eq!(
            web.row_address(),
            "https://example.com/",
            "cancelled: nothing loaded, so the row names the page that stands"
        );

        commit(&mut web, "https://example.com/next");
        assert_eq!(web.row_address(), "https://example.com/next");
        assert!(web.fault().is_none());
    }

    /// RED — **the blank page this host mints is never what the row names, and its landing does
    /// not reach an address asked over it.**
    ///
    /// MUTATION: drop the blank guard in `on_navigation_completed` — the blank page landing marks
    /// the typed address reached, and the row empties while that address is still on its way.
    #[test]
    fn a_blank_page_landing_does_not_reach_the_address_typed_over_it() {
        let mut web = ready_seat();
        commit(&mut web, "https://example.com/");
        let _ = web.machine.request(BLANK_PAGE);
        assert_eq!(
            web.row_address(),
            "https://example.com/",
            "the blank page is never named"
        );
        let typed = "https://github.com/tokio-rs/tokio/报告";
        let _ = web.machine.request(typed);
        commit(&mut web, BLANK_PAGE);
        assert_eq!(web.row_address(), typed);
    }
}

/// **What a seat does with the news that its site changed its icon** (the
/// favicon slice, `docs/DESIGN.md` §7.7 ②, §7.13).
///
/// Browserless, the way [`rehost_address_tests`] is and for its reason: what is
/// under test is the seat's bookkeeping — which site an answer is filed under,
/// how many asks one change costs, and what a page with nothing to say costs.
/// `bt_platform::WebHost` with no controller answers `get_favicon` with `Ok(())`
/// and pushes nothing, which is exactly the shape of "the ask was made".
#[cfg(test)]
#[path = "webhost_favicon_tests.rs"]
mod favicon_tests;

/// **The page's engine requests are owner-thread doors** (A1d, §5.3 row 21).
#[cfg(test)]
mod owner_door_tests {
    use super::rehost_address_tests::{detached, page, window};
    use super::*;

    /// RED (A1d, row 21) — **an engine asked for where its door is not admitted did not start,
    /// and the card says why.**
    ///
    /// This test's own thread never entered as the window thread, so `WebEnvironment` is refused
    /// before the platform is asked anything — no loader runs, no browser starts — and the seat
    /// takes the road a refused creation call takes: no answer is owed, the machine hears the
    /// engine did not start, and the fault's words name the door.
    ///
    /// MUTATION: map the refusal to `Ok(())` instead of the step's `Err` road and the seat waits
    /// for an answer that is never coming.
    #[test]
    fn an_engine_asked_for_off_the_window_thread_did_not_start_and_says_why() {
        let mut seat = detached(SeatAddress {
            page: page(1, 1),
            window: window(1),
        });
        let mut outcomes = Vec::new();
        seat.start_environment(&mut outcomes);
        assert!(
            seat.engine_owes_an_answer.is_none(),
            "no answer is owed for a question that was not asked"
        );
        assert!(
            matches!(
                outcomes.as_slice(),
                [WebOutcome::Fault(detail)] if detail.contains("the WebEnvironment door was refused")
            ),
            "the seat's one outcome is the fault, naming the door: {outcomes:?}"
        );
        assert!(seat.fault.is_some(), "and the card is up");
    }
}

/// **An agent's navigation is answered by its own end, and by nothing else** (0.5.0
/// T-05-BROWSER-TOOLS; the rework of Codex's review, P2-d): the host numbers each navigation it
/// asks its engine for, the engine's events carry that number, and the seat says an agent's
/// navigation ended only on the event that carries its own — a navigation it replaced, completing
/// late, cancelled, answers nobody.
#[cfg(test)]
mod agent_navigation_tests {
    use super::rebuild_for_a_new_version_tests::ready_seat;
    use super::*;
    use bt_platform::WebEvent;

    /// A ready seat with a test's engine, which counts the navigations asked of it.
    fn a_seat() -> (WebSeat, Rc<RefCell<ScriptedPage>>) {
        let mut web = ready_seat();
        let page = Rc::new(RefCell::new(ScriptedPage::default()));
        web.script_the_page(Rc::clone(&page));
        (web, page)
    }

    fn navigate(web: &mut WebSeat, target: &str, ask: u64) -> Vec<WebOutcome> {
        web.navigate_for_its_agent(
            target,
            ask,
            &crate::headless::HeadlessCompositor::recording_alone(),
        )
    }

    fn completed(issued: Option<u64>, success: bool) -> WebEvent {
        WebEvent::NavigationCompleted {
            uri: "https://example.org/b".to_owned(),
            success,
            status: if success { 0 } else { 13 },
            issued,
            http_status: success.then_some(200),
        }
    }

    /// What the seat said of agents' navigations.
    fn ends(outcomes: &[WebOutcome]) -> Vec<(u64, AgentNavigationEnd)> {
        outcomes
            .iter()
            .filter_map(|outcome| match outcome {
                WebOutcome::AgentNavigation { ask, end } => Some((*ask, end.clone())),
                _ => None,
            })
            .collect()
    }

    /// RED — **only its own navigation answers the agent's**: a completion the host numbered
    /// otherwise — an earlier one of the host's, cancelled late — or one it did not number at all
    /// (the page's own) says nothing of it; its own completion answers it, once.
    ///
    /// MUTATION: drop `navigation.issued == *issued` from the completion's arm in `digest`.
    #[test]
    fn only_its_own_completion_answers_the_agents_navigation() {
        let (mut web, page) = a_seat();
        let first = navigate(&mut web, "https://example.org/b", 1);
        assert!(ends(&first).is_empty(), "{first:?}");
        assert_eq!(page.borrow().navigated, ["https://example.org/b"]);
        assert!(web.agent_navigation_pending());
        assert!(
            ends(&web.heard(&completed(Some(7), false))).is_empty(),
            "another of the host's answers nobody"
        );
        assert!(
            ends(&web.heard(&completed(None, true))).is_empty(),
            "nor does a navigation the host did not ask"
        );
        assert_eq!(
            ends(&web.heard(&completed(Some(1), true))),
            [(
                1,
                AgentNavigationEnd::Loaded {
                    uri: "https://example.org/b".to_owned(),
                    arrived: true
                }
            )]
        );
        assert!(!web.agent_navigation_pending());
        assert!(
            ends(&web.heard(&completed(Some(1), true))).is_empty(),
            "said once"
        );
    }

    /// **Refused at the engine's gate**: its own start refused, by its number — or a hop of it that
    /// names none, which is the word its failure is said in.
    #[test]
    fn a_refusal_at_the_gate_answers_the_navigation_it_refused() {
        let (mut web, _page) = a_seat();
        let _ = navigate(&mut web, "https://example.org/a", 1);
        *web.refusal.borrow_mut() =
            Some(("https://example.org/a".to_owned(), Refusal::ExternalScheme));
        assert_eq!(
            ends(&web.heard(&WebEvent::NavigationStarting {
                uri: "https://example.org/a".to_owned(),
                cancelled: true,
                issued: Some(1),
            })),
            [(1, AgentNavigationEnd::Refused)]
        );
        let _ = navigate(&mut web, "https://example.org/b", 2);
        *web.refusal.borrow_mut() = Some(("mailto:x".to_owned(), Refusal::ExternalScheme));
        assert!(
            ends(&web.heard(&WebEvent::NavigationStarting {
                uri: "mailto:x".to_owned(),
                cancelled: true,
                issued: None,
            }))
            .is_empty()
        );
        assert_eq!(
            ends(&web.heard(&completed(Some(2), false))),
            [(2, AgentNavigationEnd::Refused)]
        );
        // A cancel with no refusal behind it — a download, a rewrite — is not one.
        let _ = navigate(&mut web, "https://example.org/c", 3);
        assert!(
            ends(&web.heard(&WebEvent::NavigationStarting {
                uri: "https://example.org/c".to_owned(),
                cancelled: true,
                issued: Some(3),
            }))
            .is_empty()
        );
    }

    /// **An endpoint-free open is answered by its own first navigation** (Codex's second review,
    /// P2-d): a completion of another navigation, or of none the host numbered, answers no open;
    /// its own does, once.
    #[test]
    fn an_open_is_answered_by_its_own_first_navigation() {
        let (mut web, _page) = a_seat();
        web.opening = Some(None);
        let opened = |outcomes: &[WebOutcome]| {
            outcomes
                .iter()
                .filter_map(|outcome| match outcome {
                    WebOutcome::Opened { arrived } => Some(*arrived),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        let _ = navigate(&mut web, "https://example.org/b", 1);
        assert_eq!(web.opening, Some(Some(1)));
        assert!(opened(&web.heard(&completed(None, true))).is_empty());
        assert!(opened(&web.heard(&completed(Some(7), true))).is_empty());
        assert_eq!(opened(&web.heard(&completed(Some(1), false))), [false]);
        assert!(
            opened(&web.heard(&completed(Some(1), true))).is_empty(),
            "once"
        );
    }

    /// RED — **a host navigation that moved the page within its document answers the agent's**
    /// (Codex's fifth review, P1-c): WebView2 raised no start for it, and the page is there — the
    /// same document; the open waiting on one is answered arrived.
    ///
    /// MUTATION: drop the agent's arm from `NavigationWithinDocument` in `digest`.
    #[test]
    fn a_move_within_the_document_answers_the_agents_navigation() {
        let (mut web, _page) = a_seat();
        let _ = navigate(&mut web, "https://example.org/b#part", 1);
        assert_eq!(
            ends(&web.heard(&WebEvent::NavigationWithinDocument {
                uri: "https://example.org/b#part".to_owned(),
                issued: 1,
            })),
            [(
                1,
                AgentNavigationEnd::Loaded {
                    uri: "https://example.org/b#part".to_owned(),
                    arrived: true,
                }
            )]
        );
        assert!(!web.agent_navigation_pending());
        web.opening = Some(Some(2));
        let said = web.heard(&WebEvent::NavigationWithinDocument {
            uri: "https://example.org/b#other".to_owned(),
            issued: 2,
        });
        assert!(
            said.iter()
                .any(|outcome| matches!(outcome, WebOutcome::Opened { arrived: true }))
        );
        assert_eq!(web.opening, None);
    }

    /// RED — **an engine failure answers what waited on it, with the engine's words** (Codex's
    /// fifth review, P1-d): the `Navigate` call's own failure answers the agent's at once — not a
    /// fault that answers nobody — and a failure the engine says later (a rewrite's substitute, a
    /// load with no handle, rules that would not compile) answers it, or fails the open.
    ///
    /// MUTATION: drop `host_navigation_failed` from the Navigate step's error road.
    #[test]
    fn an_engine_failure_answers_the_agents_navigation_and_the_open() {
        let (mut web, page) = a_seat();
        page.borrow_mut().fails_navigation = Some("E_FAIL: the call".to_owned());
        let said = navigate(&mut web, "https://example.org/b", 1);
        assert_eq!(
            ends(&said),
            [(
                1,
                AgentNavigationEnd::Failed {
                    error: "E_FAIL: the call".to_owned()
                }
            )]
        );
        assert!(!web.agent_navigation_pending());
        page.borrow_mut().fails_navigation = None;
        let _ = navigate(&mut web, "https://example.org/c", 2);
        assert_eq!(
            ends(&web.heard(&WebEvent::NavigationFailed {
                issued: 2,
                error: "the substitute".to_owned(),
            })),
            [(
                2,
                AgentNavigationEnd::Failed {
                    error: "the substitute".to_owned()
                }
            )]
        );
        web.opening = Some(Some(3));
        let failed = web.heard(&WebEvent::NavigationFailed {
            issued: 3,
            error: "the rules".to_owned(),
        });
        assert!(
            failed.iter().any(
                |outcome| matches!(outcome, WebOutcome::OpenFailed { detail } if detail == "the rules")
            ),
            "{failed:?}"
        );
        assert_eq!(web.opening, None);
    }

    /// RED — **a person's navigation while the agent's is on its way answers it `interrupted`**
    /// (Codex's fifth review, P2-a): never left for the person's start or end to answer.
    ///
    /// MUTATION: drop the `Interrupted` end from `agents_navigation_is`.
    #[test]
    fn a_persons_navigation_interrupts_the_agents() {
        let (mut web, page) = a_seat();
        let _ = navigate(&mut web, "https://example.org/b", 1);
        let said = web.go(
            "https://example.org/person",
            Mint::Nothing,
            &crate::headless::HeadlessCompositor::recording_alone(),
        );
        assert_eq!(ends(&said), [(1, AgentNavigationEnd::Interrupted)]);
        assert_eq!(
            page.borrow().navigated,
            ["https://example.org/b", "https://example.org/person"]
        );
        assert!(
            ends(&web.heard(&completed(Some(2), true))).is_empty(),
            "the person's own end answers nobody's"
        );
    }

    /// RED — **a replacement the door refuses interrupts nothing** (Codex's sixth review, P2):
    /// the engine goes on with the agent's navigation, so the agent's ask — and an open's first
    /// load — still waits for its own end.
    ///
    /// MUTATION: call `a_replacement_is_issued` before `issue` in the Navigate step.
    #[test]
    fn a_refused_replacement_leaves_the_agents_navigation_waiting() {
        let (mut web, page) = a_seat();
        let _ = navigate(&mut web, "https://example.org/b", 1);
        web.opening = Some(Some(1));
        let said = web.go(
            "file:///C:/Windows/win.ini",
            Mint::Nothing,
            &crate::headless::HeadlessCompositor::recording_alone(),
        );
        assert!(ends(&said).is_empty(), "{said:?}");
        assert!(
            !said
                .iter()
                .any(|outcome| matches!(outcome, WebOutcome::Opened { .. })),
            "{said:?}"
        );
        assert_eq!(page.borrow().navigated, ["https://example.org/b"]);
        assert!(web.agent_navigation_pending());
        assert_eq!(web.opening, Some(Some(1)));
        assert_eq!(
            ends(&web.heard(&completed(Some(1), true))),
            [(
                1,
                AgentNavigationEnd::Loaded {
                    uri: "https://example.org/b".to_owned(),
                    arrived: true,
                }
            )]
        );
    }

    /// RED — **a navigation the engine never began is answered `uncorrelated` when its controller
    /// goes** (the narrowed contract, as WebView2 does it): one it tied to a start of its own is
    /// left to the tools' turn; the open's first load counts as an agent navigation on its way.
    ///
    /// MUTATION: drop the `uncorrelated` end from `the_controller_went`.
    #[test]
    fn a_navigation_never_begun_is_answered_uncorrelated_when_its_controller_goes() {
        let (mut web, _page) = a_seat();
        let _ = navigate(&mut web, "https://example.org/a", 1);
        // As WebView2 has it: the number waits for the engine's first start after the call.
        web.agent_navigation
            .as_mut()
            .expect("on its way")
            .correlated = false;
        assert_eq!(
            ends(&web.leave_its_controller()),
            [(1, AgentNavigationEnd::Uncorrelated)]
        );
        let _ = navigate(&mut web, "https://example.org/b", 2);
        web.agent_navigation
            .as_mut()
            .expect("on its way")
            .correlated = false;
        let started = web.heard(&WebEvent::NavigationStarting {
            uri: "https://example.org/b".to_owned(),
            cancelled: false,
            issued: Some(2),
        });
        assert!(ends(&started).is_empty());
        assert!(
            ends(&web.leave_its_controller()).is_empty(),
            "begun: the tools' turn answers it"
        );
        assert!(!web.agent_navigation_pending());
        web.opening = Some(None);
        assert!(
            web.agent_navigation_pending(),
            "the open's first load is on its way: busy"
        );
    }

    /// RED — **a rebuild — a crash's, a new runtime's — counts the controller and forgets the
    /// agent's navigation** (Codex's second review, P2-c), as a move to another profile does; an
    /// open still waiting is answered: it did not arrive (the narrowed contract).
    ///
    /// MUTATION: drop `the_controller_went` from `ask_the_browser_to_go_before_a_rebuild`.
    #[test]
    fn a_rebuild_counts_the_controller_and_forgets_what_the_old_one_was_asked() {
        let (mut web, _page) = a_seat();
        web.opening = Some(None);
        let _ = navigate(&mut web, "https://example.org/a", 1);
        let before = web.controller_stamp();
        let mut said = Vec::new();
        web.ask_the_browser_to_go_before_a_rebuild(&mut said);
        assert_eq!(web.controller_stamp(), before + 1);
        assert!(web.agent_navigation.is_none());
        assert_eq!(web.opening, None, "the open is answered");
        assert!(
            said.iter()
                .any(|outcome| matches!(outcome, WebOutcome::Opened { arrived: false }))
        );
    }

    /// **The page left its controller**: what the old one was asked it will not answer, so the
    /// seat forgets it — the tools' turn answers the agent — and counts the controller.
    #[test]
    fn a_page_that_left_its_controller_forgets_the_agents_navigation() {
        let (mut web, _page) = a_seat();
        let _ = navigate(&mut web, "https://example.org/a", 1);
        let before = web.controller_stamp();
        web.the_page_left_its_controller(&mut Vec::new());
        assert_eq!(web.controller_stamp(), before + 1);
        assert!(ends(&web.heard(&completed(Some(1), true))).is_empty());
    }
}
