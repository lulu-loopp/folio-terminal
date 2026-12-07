//! **The page host, on a machine with neither engine** — see the note on the
//! `portable` module declaration at the end of `webview.rs`.
//!
//! The twelve data types the window and the engine speak in live in
//! `webview.rs` and are compiled on every platform; this is the thirteenth. It
//! stood in for macOS too until M4-2 wrote `macos_webview.rs`, and what is left
//! for it to say is the honest answer on a Linux server: there is no web
//! preview here.
//!
//! **Every door this file has, the other two arms have, spelled the same way**
//! — `web_host_contract_tests` in `lib.rs` reads the three as text and holds
//! them to one set, because `bt-app` names `WebHost` with no `cfg` and no
//! compiler on one machine can check more than one of them.

use std::cell::Cell;
use std::path::Path;

use super::{
    HeardWebEvent, NativeWindow, PageVisual, RehostCompensation, RehostOutcome, RehostSide,
    RehostStep, WebChord, WebColorScheme, WebDpiOwnership, WebInstallReport, WebMouseEvent,
    WebNavigationVerdict, WebRequestVerdict,
};
use crate::admission::{WaitToken, doors};
use crate::{Compositor, EnvironmentAnswer, EnvironmentRequest, WebWarmUp};

/// What every door of this host answers with.
fn no_engine(what: &str) -> String {
    format!("{what} is not on this platform yet")
}

/// **A web seat's engine, before there is one.**
///
/// Constructible and empty: `bt_app::webhost::WebSeat::open` builds one, hands
/// it three closures and then asks it for an environment, and it is *that* ask
/// that refuses. The three closures are held rather than dropped because they
/// are the seat's own policy — the navigation gate, the request gate and the
/// wake — and the other two arms call all three; this one holds them for their
/// drop, so that they live exactly as long as the host does there too, and
/// calls none of them (hence the leading underscores).
pub struct WebHost {
    _gate: Box<dyn Fn(&str) -> WebNavigationVerdict>,
    _request_gate: Box<dyn Fn(&str) -> WebRequestVerdict>,
    _wake: Box<dyn Fn() + Send + Sync>,
    /// The colour scheme the seat said its pages prefer — kept, like the other two arms keep
    /// it, so that the seat's own record of what it said reads the same on every machine.
    color_scheme: Cell<Option<WebColorScheme>>,
}

impl WebHost {
    /// Build the host. Cannot fail: the return type is `Self`, and the seat
    /// holds one whether or not a page ever opens in it.
    #[must_use]
    pub fn new(
        gate: Box<dyn Fn(&str) -> WebNavigationVerdict>,
        request_gate: Box<dyn Fn(&str) -> WebRequestVerdict>,
        wake: Box<dyn Fn() + Send + Sync>,
    ) -> Self {
        Self {
            _gate: gate,
            _request_gate: request_gate,
            _wake: wake,
            color_scheme: Cell::new(None),
        }
    }

    /// Which colour scheme this seat's pages prefer. Remembered and told to nobody: there is no
    /// page here to prefer anything.
    pub fn set_color_scheme(&self, scheme: WebColorScheme) -> Result<(), String> {
        self.color_scheme.set(Some(scheme));
        Ok(())
    }

    /// The scheme this host was last told, `None` before it was told one.
    #[must_use]
    pub fn color_scheme(&self) -> Option<WebColorScheme> {
        self.color_scheme.get()
    }

    /// Everything the engine has said since the last drain. Nothing, ever —
    /// there is no engine to say anything, and the seat's state machine reads
    /// an empty drain as "no news", which is true.
    #[must_use]
    pub fn drain(&self) -> Vec<HeardWebEvent> {
        Vec::new()
    }

    /// The epoch a page's events would be said under. There is never a page, so never another.
    #[must_use]
    pub fn page_epoch(&self) -> u64 {
        0
    }

    /// The chords this window keeps from a focused page. Remembered by nobody,
    /// because no page is ever focused.
    pub fn set_claimed_chords(&self, chords: Vec<WebChord>) {
        let _ = chords;
    }

    /// The caller's resource rule, compiled. Nothing to compile it for.
    pub fn set_request_rules(&self, rules: &str) -> Result<(), String> {
        let _ = rules;
        Ok(())
    }

    /// Whether a controller is in service. Never.
    #[must_use]
    pub fn has_controller(&self) -> bool {
        false
    }

    /// **The refusal, and the one place it is said.**
    ///
    /// The first thing a seat asks for and the last thing that happens to it:
    /// `bt_app::webhost` turns the `Err` into the seat's fault state, which is
    /// a banner in the pane naming the reason rather than an empty rectangle.
    ///
    /// **A door** (`doors::WebEnvironment`), the same signature as the Windows arm's.
    pub fn request_environment(
        &mut self,
        token: WaitToken<'_, doors::WebEnvironment>,
        request: &EnvironmentRequest,
        generation: u64,
    ) -> Result<(), String> {
        let _ = (token, request, generation);
        Err(no_engine("the web preview"))
    }

    /// **The browser this host's pages were on crashed.** There is no process-wide
    /// environment on this platform to invalidate (WebKit makes a `WKWebView` on the
    /// spot), so there is nothing to do; the Windows arm invalidates its profile's
    /// environment once per lifetime (0.5.0 ticket 6).
    pub fn invalidate_environment(&mut self) {}

    /// **A newer runtime is to be adopted.** Nothing to invalidate on this platform,
    /// as [`Self::invalidate_environment`].
    pub fn invalidate_environment_for_update(&mut self) {}

    /// **The debugging endpoint of this host's Blank profile.** None on this
    /// platform: a Blank profile is not opened here until its own ticket (macOS:
    /// ticket 14).
    #[must_use]
    pub fn debugging_endpoint(&self) -> Option<crate::DebuggingEndpoint> {
        None
    }

    /// Ask for a controller on this window. Unreachable: no environment.
    ///
    /// **A door** (`doors::WebController`), the same signature as the Windows arm's.
    pub fn request_controller(
        &mut self,
        token: WaitToken<'_, doors::WebController>,
        window: NativeWindow,
        generation: u64,
    ) -> Result<(), String> {
        let _ = (token, window, generation);
        Err(no_engine("the web preview"))
    }

    /// Take the controller into service. Unreachable: no controller.
    pub fn install(
        &mut self,
        compositor: &Compositor,
        page: PageVisual,
        generation: u64,
    ) -> Result<WebInstallReport, String> {
        let _ = (compositor, page, generation);
        Err(no_engine("the web preview"))
    }

    /// Hand a live page from one window to another. Unreachable: no page.
    ///
    /// `KeptSource` and not `Lost`, because the two mean different things to
    /// the tear-out that asked: `Lost` says the page is gone and the tab may
    /// move anyway, and `KeptSource` says nothing moved — which is the truth.
    ///
    /// **A door** (`doors::WebRehost`), the same signature as the Windows arm's.
    pub fn rehost(
        &mut self,
        token: WaitToken<'_, doors::WebRehost>,
        from: &RehostSide<'_>,
        to: &RehostSide<'_>,
        rect: (i32, i32, u32, u32),
        visible: bool,
    ) -> RehostOutcome {
        let _ = (token, from, to, rect, visible);
        RehostOutcome::KeptSource {
            failed_at: RehostStep::Hide,
            error: no_engine("the web preview"),
            compensation: RehostCompensation::default(),
        }
    }

    /// Where the seat is. Nothing to tell.
    pub fn set_bounds(&self, x: i32, y: i32, width: u32, height: u32) -> Result<(), String> {
        let _ = (x, y, width, height);
        Ok(())
    }

    /// The scale a page rasterizes at. Nothing to tell.
    pub fn set_rasterization_scale(&self, scale: f64) -> Result<(), String> {
        let _ = scale;
        Ok(())
    }

    /// The window moved. Nothing to tell.
    pub fn notify_parent_window_moved(&self) -> Result<(), String> {
        Ok(())
    }

    /// On the glass, or off it. Nothing to show either way.
    pub fn set_visible(&self, visible: bool) -> Result<(), String> {
        let _ = visible;
        Ok(())
    }

    /// Go to an address. Unreachable: the seat has no engine and says so.
    pub fn navigate(&self, url: &str) -> Result<(), String> {
        let _ = url;
        Err(no_engine("the web preview"))
    }

    /// Whether a navigation is this host's from the call itself: there are none here.
    pub const NUMBERS_AT_THE_CALL: bool = true;

    /// How many navigations [`Self::navigate`] has asked. None, here.
    #[must_use]
    pub fn issued_navigations(&self) -> u64 {
        0
    }

    /// Read the page again. Unreachable.
    pub fn reload(&self) -> Result<(), String> {
        Err(no_engine("the web preview"))
    }

    /// Stop reading. There is nothing in flight.
    pub fn stop(&self) -> Result<(), String> {
        Ok(())
    }

    /// Back through the history. Unreachable.
    pub fn go_back(&self) -> Result<(), String> {
        Err(no_engine("the web preview"))
    }

    /// Forward through the history. Unreachable.
    pub fn go_forward(&self) -> Result<(), String> {
        Err(no_engine("the web preview"))
    }

    /// The engine's own inspector. Unreachable.
    pub fn open_dev_tools(&self) -> Result<(), String> {
        Err(no_engine("the web preview"))
    }

    /// The zoom the page is at. One, which is what a page nobody has zoomed is
    /// at — the row reads *100%* rather than blank.
    #[must_use]
    pub fn zoom(&self) -> f64 {
        1.0
    }

    /// Set the zoom. Unreachable.
    pub fn set_zoom(&self, factor: f64) -> Result<(), String> {
        let _ = factor;
        Err(no_engine("the web preview"))
    }

    /// Find in page. Unreachable.
    pub fn find(&self, term: &str, case_sensitive: bool) -> Result<(), String> {
        let _ = (term, case_sensitive);
        Err(no_engine("the web preview"))
    }

    /// The next match. Unreachable.
    pub fn find_step(&self, forwards: bool) -> Result<(), String> {
        let _ = forwards;
        Err(no_engine("the web preview"))
    }

    /// Put the find away. Nothing to put away.
    pub fn find_stop(&self) -> Result<(), String> {
        Ok(())
    }

    /// Give the page the keyboard. Unreachable.
    pub fn focus_page(&self) -> Result<(), String> {
        Err(no_engine("the web preview"))
    }

    /// The pointer, over a page that is not there.
    pub fn send_mouse(
        &self,
        event: WebMouseEvent,
        point: (i32, i32),
        buttons_down: u32,
    ) -> Result<(), String> {
        let _ = (event, point, buttons_down);
        Ok(())
    }

    /// A picture of the page, for the focus card. Unreachable.
    pub fn capture_preview(&self) -> Result<(), String> {
        Err(no_engine("the web preview"))
    }

    /// A picture of the page, for a browser tool. Unreachable.
    pub fn take_page_picture(&self, ask: u64, format: crate::PictureFormat) -> Result<(), String> {
        let _ = (ask, format);
        Err(no_engine("the browser tools"))
    }

    /// The page tools' script. Unreachable.
    pub fn run_page_tool(&self, ask: u64, request: &str) -> Result<(), String> {
        let _ = (ask, request);
        Err(no_engine("the browser tools"))
    }

    /// Where the page is. Never anywhere: no engine.
    #[must_use]
    pub fn current_address(&self) -> Option<String> {
        None
    }

    /// The page's icon. Unreachable.
    pub fn get_favicon(&self) -> Result<(), String> {
        Err(no_engine("the web preview"))
    }

    /// Close a controller nobody came for. There is none.
    pub fn close_pending_controller(&mut self) {}

    /// Close what one generation's controller request made. None was ever made.
    pub fn close_orphan_controller(&mut self, generation: u64) {
        let _ = generation;
    }

    /// Whether a creation call nobody will adopt has still not answered. Never here: this host
    /// makes no controller that can outlive the one who asked for it.
    #[must_use]
    pub fn has_orphans(&self) -> bool {
        false
    }

    /// Whether the engine has said something nobody has read yet.
    #[must_use]
    pub fn has_events(&self) -> bool {
        false
    }

    /// Close the host. Nothing to close, and it must not refuse: this runs on
    /// the way out of a seat and on the way out of the process.
    pub fn close(&mut self) {}

    /// The page's own process. There is none, and the number a host with no page
    /// answers on the other platforms is this one.
    #[must_use]
    pub fn browser_process_id(&self) -> u32 {
        0
    }

    /// Who owns this page's device scale. Nobody: there is no page.
    #[must_use]
    pub fn dpi_ownership(&self) -> Option<WebDpiOwnership> {
        None
    }
}

/// Drop the process-wide environment. There is none to drop.
///
/// `WKWebsiteDataStore`'s lifecycle is a different question with a different
/// answer, and M4-2 answered it in the macOS arm — see §4.5 of the plan and
/// `docs/DESIGN.md` §13.29.
pub fn forget_web_environment() {}

/// **Carry out what the Blank keepers reported.** This platform keeps none: a Blank
/// profile is not opened here until its own ticket (0.5.0 ticket 6; macOS: ticket 14).
pub fn pump_web_environments() {}

/// **Whether `profile` may be removed now** (BMI §4): never Folio's own. No other
/// profile's environment is open on this platform, so nothing else is in use.
///
/// # Errors
///
/// The refusal, with its reason.
pub fn may_remove_browser_profile(
    profile: &crate::BrowserProfile,
) -> Result<(), crate::RemovalRefusal> {
    if *profile == crate::BrowserProfile::Own {
        Err(crate::RemovalRefusal::FolioOwn)
    } else {
        Ok(())
    }
}

/// **Whether an agent's Blank browser may be asked for now** (0.5.0 ticket 20): never on
/// this platform, whose pages carry no endpoint (the coordinator's ruling 7).
///
/// # Errors
///
/// Always [`crate::AgentBlankRefusal::NotOnThisPlatform`].
pub fn agent_blank_admitted(
    request: &crate::EnvironmentRequest,
) -> Result<(), crate::AgentBlankRefusal> {
    let _ = request;
    Err(crate::AgentBlankRefusal::NotOnThisPlatform)
}

/// **Retire `profile`'s environment for the profile's removal.** No profile but Folio's own
/// is opened on this platform, so there is nothing to retire: refused only for Folio's own.
///
/// # Errors
///
/// The refusal, with its reason.
pub fn retire_browser_profile(
    profile: &crate::BrowserProfile,
) -> Result<(), crate::RemovalRefusal> {
    may_remove_browser_profile(profile)
}

/// **Whether this machine keeps browser profiles**: no engine here, so no.
#[must_use]
pub const fn browser_profile_stores_available() -> bool {
    false
}

/// **A new store identifier**: none, there being no engine to keep one.
#[must_use]
pub const fn mint_browser_store() -> Option<String> {
    None
}

/// **Remove a profile's store**: there is none here, so `answer` is told it was not.
pub fn remove_browser_store(
    profile: &crate::BrowserProfile,
    store: &str,
    answer: crate::StoreAnswer,
) {
    let _ = store;
    answer(Err(crate::EnvironmentRefusal::NotOnThisPlatform(
        profile.clone(),
    )
    .to_string()));
}

/// **The start's sweep of left-behind stores**: there are none here.
pub fn sweep_browser_stores(
    records: Vec<(std::path::PathBuf, Result<crate::BlankStoreRecord, String>)>,
    named: std::collections::BTreeSet<String>,
    say: Box<dyn Fn(String)>,
) {
    let _ = (records, named, say);
}

/// **Which environment the process has** (0.4.5 ticket 60). There is no process-wide environment
/// on this platform, so there is nothing to move: always `0`.
#[must_use]
pub fn web_environment_epoch() -> u64 {
    0
}

/// **The spare web controller's parent** (0.4.5 ticket 60), which this platform never makes: its
/// engine is made on the spot, so there is nothing to warm and no parent to hold it. Uninhabited —
/// [`spare_parent`] answers `None` — and declared so that `bt-app` names one type everywhere.
pub struct SpareParent(std::convert::Infallible);

impl SpareParent {
    /// The window. Unreachable: there is no parent.
    #[must_use]
    pub fn window(&self) -> NativeWindow {
        match self.0 {}
    }

    /// The parent's composition tree. Unreachable: there is no parent.
    #[must_use]
    pub fn compositor(&self) -> &Compositor {
        match self.0 {}
    }

    /// Whether the window exists. Unreachable: there is no parent.
    #[must_use]
    pub fn is_window(&self) -> bool {
        match self.0 {}
    }
}

/// **Make the spare's parent**: nothing to make on this platform.
///
/// Under the `CompositorBirth` door, the same signature as the Windows arm's.
pub fn spare_parent(
    token: WaitToken<'_, doors::CompositorBirth>,
) -> Result<Option<SpareParent>, String> {
    let _ = token;
    Ok(None)
}

/// **The warm-up's door** (ticket 54): nothing to warm on a platform with no
/// engine. The answer is dropped unheard, and the page's own ask is still the
/// one that says there is no web preview here.
pub fn warm_web_environment(
    folder: &Path,
    answered: EnvironmentAnswer,
) -> Result<WebWarmUp, String> {
    let _ = (folder, answered);
    Ok(WebWarmUp::NothingToWarm)
}

/// **Which engine is installed.**
///
/// On Windows this is *is the Evergreen runtime here at all*, and the honest
/// answer on a platform whose web engine ships with the operating system would
/// be `Ok`. It is an `Err` today because the question a caller asks with it is
/// not really "is WebKit present" but "can this build show a page", and this
/// build cannot. The macOS arm answers `Ok` and has the pages to go with it.
pub fn webview2_runtime_version() -> Result<String, String> {
    Err(no_engine("the web preview"))
}
