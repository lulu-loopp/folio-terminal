//! **The environment's two events reach the owner and every pane after a pane has
//! closed** (0.5.0 ticket 6b) — engine-free, against a COM environment of the
//! tests' own that keeps the rule WebView2 runtime 158.0.4370.61 was measured to
//! keep on 2026-12-05: taking **one** handler of an event off an environment
//! drops **every** handler of that event there. Ticket 6's real-engine Blank
//! probe hung on exactly that (`trace/tickets-05/reports/T-05-06B-BLANK-CLEANUP-HANG.md`
//! §1): each pane put its own `BrowserProcessExited` on the environment and took
//! it off in its close, and the owner's watch never heard the browser exit.
//!
//! The environment here is real COM (`#[implement]`), driven through the product's
//! own roads: the map's ask, [`environment_arrived`] (which puts the owner's watch
//! on), [`WebHost::adopt_environment`], [`WebHost::attach_environment_events`] and
//! [`WebHost::close`]. Nothing of the engine runs.

use std::cell::{Cell, RefCell};

use webview2_com::Microsoft::Web::WebView2::Win32::{
    COREWEBVIEW2_BROWSER_PROCESS_EXIT_KIND, ICoreWebView2BrowserProcessExitedEventArgs,
    ICoreWebView2BrowserProcessExitedEventArgs_Impl, ICoreWebView2BrowserProcessExitedEventHandler,
    ICoreWebView2CreateCoreWebView2CompositionControllerCompletedHandler,
    ICoreWebView2CreateCoreWebView2ControllerCompletedHandler, ICoreWebView2Environment,
    ICoreWebView2Environment_Impl, ICoreWebView2Environment2_Impl, ICoreWebView2Environment3_Impl,
    ICoreWebView2Environment4_Impl, ICoreWebView2Environment5_Impl, ICoreWebView2Environment6_Impl,
    ICoreWebView2Environment7, ICoreWebView2Environment7_Impl,
    ICoreWebView2NewBrowserVersionAvailableEventHandler, ICoreWebView2PointerInfo,
    ICoreWebView2PrintSettings, ICoreWebView2WebResourceRequest, ICoreWebView2WebResourceResponse,
};
use windows::Win32::Foundation::{E_NOTIMPL, HWND};
use windows::Win32::System::Com::IStream;
use windows::core::{ComObject, IUnknown, PCWSTR, PWSTR, Ref, implement};

use super::*;

/// **An environment that keeps runtime 158's measured rule**: any removal of an
/// event's handler drops every handler of that event. It counts the removals,
/// and raises its two events when the test says so. It answers the user data
/// folder it was made for (`ICoreWebView2Environment7`), which the product checks
/// on a named profile's environment.
#[implement(ICoreWebView2Environment7)]
struct MeasuredEnvironment {
    exits: RefCell<Vec<ICoreWebView2BrowserProcessExitedEventHandler>>,
    versions: RefCell<Vec<ICoreWebView2NewBrowserVersionAvailableEventHandler>>,
    next_token: Cell<i64>,
    removals: Cell<u32>,
    folder: RefCell<String>,
}

impl MeasuredEnvironment {
    fn new() -> ComObject<Self> {
        ComObject::new(Self {
            exits: RefCell::new(Vec::new()),
            versions: RefCell::new(Vec::new()),
            next_token: Cell::new(20),
            removals: Cell::new(0),
            folder: RefCell::new(String::new()),
        })
    }

    fn token(&self, out: *mut i64) {
        let token = self.next_token.get();
        self.next_token.set(token + 1);
        unsafe { *out = token };
    }
}

/// The environment as the product holds it: its base interface, asked for as any
/// caller asks a COM object.
fn as_environment(environment: &ComObject<MeasuredEnvironment>) -> ICoreWebView2Environment {
    environment
        .to_interface::<ICoreWebView2Environment7>()
        .cast()
        .expect("the environment answers for its base interface")
}

/// Raise `BrowserProcessExited` of `kind` on `environment`, to the handlers it
/// still holds.
fn raise_exit(environment: &ComObject<MeasuredEnvironment>, kind: i32) {
    let sender = as_environment(environment);
    let args: ICoreWebView2BrowserProcessExitedEventArgs = ExitArgs { kind }.into();
    let handlers = environment.exits.borrow().clone();
    for handler in handlers {
        unsafe { handler.Invoke(&sender, &args) }.expect("the handler answered");
    }
}

/// Raise `NewBrowserVersionAvailable` on `environment`, to the handlers it still
/// holds.
fn raise_version(environment: &ComObject<MeasuredEnvironment>) {
    let sender = as_environment(environment);
    let handlers = environment.versions.borrow().clone();
    for handler in handlers {
        unsafe { handler.Invoke(&sender, None::<&IUnknown>) }.expect("the handler answered");
    }
}

impl ICoreWebView2Environment_Impl for MeasuredEnvironment_Impl {
    fn CreateCoreWebView2Controller(
        &self,
        _parent: HWND,
        _handler: Ref<ICoreWebView2CreateCoreWebView2ControllerCompletedHandler>,
    ) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn CreateWebResourceResponse(
        &self,
        _content: Ref<IStream>,
        _status: i32,
        _reason: &PCWSTR,
        _headers: &PCWSTR,
    ) -> windows::core::Result<ICoreWebView2WebResourceResponse> {
        Err(E_NOTIMPL.into())
    }

    fn BrowserVersionString(&self, _version: *mut PWSTR) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn add_NewBrowserVersionAvailable(
        &self,
        handler: Ref<ICoreWebView2NewBrowserVersionAvailableEventHandler>,
        token: *mut i64,
    ) -> windows::core::Result<()> {
        self.versions.borrow_mut().push(handler.ok()?.clone());
        self.token(token);
        Ok(())
    }

    fn remove_NewBrowserVersionAvailable(&self, _token: i64) -> windows::core::Result<()> {
        self.removals.set(self.removals.get() + 1);
        self.versions.borrow_mut().clear();
        Ok(())
    }
}

impl ICoreWebView2Environment2_Impl for MeasuredEnvironment_Impl {
    fn CreateWebResourceRequest(
        &self,
        _uri: &PCWSTR,
        _method: &PCWSTR,
        _post: Ref<IStream>,
        _headers: &PCWSTR,
    ) -> windows::core::Result<ICoreWebView2WebResourceRequest> {
        Err(E_NOTIMPL.into())
    }
}

impl ICoreWebView2Environment3_Impl for MeasuredEnvironment_Impl {
    fn CreateCoreWebView2CompositionController(
        &self,
        _parent: HWND,
        _handler: Ref<ICoreWebView2CreateCoreWebView2CompositionControllerCompletedHandler>,
    ) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn CreateCoreWebView2PointerInfo(&self) -> windows::core::Result<ICoreWebView2PointerInfo> {
        Err(E_NOTIMPL.into())
    }
}

impl ICoreWebView2Environment4_Impl for MeasuredEnvironment_Impl {
    fn GetAutomationProviderForWindow(&self, _window: HWND) -> windows::core::Result<IUnknown> {
        Err(E_NOTIMPL.into())
    }
}

impl ICoreWebView2Environment7_Impl for MeasuredEnvironment_Impl {
    fn UserDataFolder(&self, value: *mut PWSTR) -> windows::core::Result<()> {
        unsafe { *value = webview2_com::pwstr_from_str(&self.folder.borrow()) };
        Ok(())
    }
}

impl ICoreWebView2Environment6_Impl for MeasuredEnvironment_Impl {
    fn CreatePrintSettings(&self) -> windows::core::Result<ICoreWebView2PrintSettings> {
        Err(E_NOTIMPL.into())
    }
}

impl ICoreWebView2Environment5_Impl for MeasuredEnvironment_Impl {
    fn add_BrowserProcessExited(
        &self,
        handler: Ref<ICoreWebView2BrowserProcessExitedEventHandler>,
        token: *mut i64,
    ) -> windows::core::Result<()> {
        self.exits.borrow_mut().push(handler.ok()?.clone());
        self.token(token);
        Ok(())
    }

    /// The measured rule: one removal, and nobody hears the event any more.
    fn remove_BrowserProcessExited(&self, _token: i64) -> windows::core::Result<()> {
        self.removals.set(self.removals.get() + 1);
        self.exits.borrow_mut().clear();
        Ok(())
    }
}

/// The exit's arguments: its kind; no process id.
#[implement(ICoreWebView2BrowserProcessExitedEventArgs)]
struct ExitArgs {
    kind: i32,
}

impl ICoreWebView2BrowserProcessExitedEventArgs_Impl for ExitArgs_Impl {
    fn BrowserProcessExitKind(
        &self,
        value: *mut COREWEBVIEW2_BROWSER_PROCESS_EXIT_KIND,
    ) -> windows::core::Result<()> {
        unsafe { *value = COREWEBVIEW2_BROWSER_PROCESS_EXIT_KIND(self.kind) };
        Ok(())
    }

    fn BrowserProcessId(&self, value: *mut u32) -> windows::core::Result<()> {
        unsafe { *value = 0 };
        Ok(())
    }
}

/// A host with no page: what a pane is to the environment.
fn a_pane() -> WebHost {
    WebHost::new(
        Box::new(|_| WebNavigationVerdict::Proceed),
        Box::new(|_| WebRequestVerdict::Allow),
        Box::new(|| {}),
    )
}

/// **Folio's own environment, arrived as `environment`** through the map and
/// [`environment_arrived`] — the owner's watch put on it — with a browser started
/// on it. Answers the entry and the environment's lifetime.
fn arrived(environment: &ComObject<MeasuredEnvironment>) -> (u64, u64) {
    arrived_as(
        environment,
        &EnvironmentRequest::own(bt_testpath::temp_path("folio-environment-watch")),
    )
}

/// **`request`'s profile's environment, arrived as `environment`**, the way
/// [`arrived`] brings Folio's own.
fn arrived_as(
    environment: &ComObject<MeasuredEnvironment>,
    request: &EnvironmentRequest,
) -> (u64, u64) {
    let request = request.clone();
    *environment.folder.borrow_mut() = request.folder().to_string_lossy().into_owned();
    let asked = ENVIRONMENTS
        .with(|cell| cell.borrow_mut().map.ask(&request, Box::new(|_| {})))
        .expect("the map takes the ask");
    let MapAsk::Create(ticket) = asked else {
        panic!("the first ask is a creation");
    };
    environment_arrived(&request, &ticket, Ok(as_environment(environment)));
    let profile = request.profile().clone();
    ENVIRONMENTS.with(|cell| {
        let mut environments = cell.borrow_mut();
        let entry = environments.map.entry_id(&profile).expect("an entry");
        let (_, lifetime) = environments
            .map
            .environment(&profile)
            .expect("the environment was adopted");
        environments.map.controller_asked(&profile, entry);
        environments
            .map
            .controller_answered(&profile, entry, Some(lifetime));
        assert!(
            environments
                .map
                .may_have_a_browser(&profile, entry, lifetime)
        );
        (entry, lifetime)
    })
}

/// A pane on the environment, listening to its events.
fn a_pane_on_it() -> WebHost {
    let mut pane = a_pane();
    pane.adopt_environment()
        .expect("the pane is on the environment");
    pane.attach_environment_events()
        .expect("the pane listens to the environment");
    pane
}

/// What `pane` was told, each event with the epoch it was told under.
fn told(pane: &WebHost) -> Vec<(Option<u64>, WebEvent)> {
    pane.drain()
        .into_iter()
        .map(|heard| (heard.epoch, heard.event))
        .collect()
}

/// Whether the owner still takes a browser to run on Folio's own environment.
fn owner_sees_a_browser(entry: u64, lifetime: u64) -> bool {
    ENVIRONMENTS.with(|cell| {
        cell.borrow()
            .map
            .may_have_a_browser(&BrowserProfile::Own, entry, lifetime)
    })
}

/// RED without ticket 6b (a pane's close took its own `BrowserProcessExited` off
/// the environment) — **a pane's close takes no handler off its environment, and
/// the owner still hears the browser exit**: under runtime 158's rule a single
/// removal leaves the owner deaf, the browser "running" for good, and a Blank's
/// folder never deleted.
#[test]
fn a_panes_close_leaves_the_owner_hearing_its_environments_exit() {
    let environment = MeasuredEnvironment::new();
    let (entry, lifetime) = arrived(&environment);
    let mut pane = a_pane_on_it();

    pane.close();
    assert_eq!(
        environment.removals.get(),
        0,
        "a pane's close takes nothing off the environment"
    );
    raise_exit(&environment, 0);
    assert!(
        !owner_sees_a_browser(entry, lifetime),
        "the owner heard its environment's browser exit after the pane closed"
    );

    forget_web_environment();
    assert!(
        environment.exits.borrow().is_empty() && environment.versions.borrow().is_empty(),
        "the environment let go of, its handlers are taken off"
    );
}

/// RED without ticket 6b — **three panes on one environment; one closes; the two
/// left still hear the next exit and the version notice, each under the epoch it
/// joined the watch with, and the closed one hears nothing**: the owner fans the
/// environment's two events out to the panes on it, as their page events
/// (ticket 10's epoch, Codex review of 6b, nit 1).
#[test]
fn the_panes_left_on_an_environment_hear_its_exit_and_version_after_one_closes() {
    let environment = MeasuredEnvironment::new();
    let (entry, lifetime) = arrived(&environment);
    let mut closed = a_pane_on_it();
    let mut first = a_pane_on_it();
    let mut second = a_pane_on_it();

    closed.close();
    raise_version(&environment);
    raise_exit(&environment, 1);

    for (pane, name) in [(&first, "the first"), (&second, "the second")] {
        let epoch = Some(pane.page_epoch());
        assert_eq!(
            told(pane),
            vec![
                (epoch, WebEvent::NewBrowserVersionAvailable),
                (epoch, WebEvent::BrowserProcessExited { kind: 1 }),
            ],
            "{name} pane left on the environment hears both, once each, under its own epoch"
        );
    }
    assert!(told(&closed).is_empty(), "the closed pane is told nothing");
    assert!(
        !owner_sees_a_browser(entry, lifetime),
        "the owner heard the exit too"
    );
    assert_eq!(environment.removals.get(), 0);

    first.close();
    second.close();
    forget_web_environment();
}

/// **A pane moved from one profile's environment to another's hears only the new
/// one, under its new epoch, while the two panes left on the old one hear the
/// old one's** (ticket 10's profile move through ticket 6b's watch; Codex review of
/// 6b, nit 1): the listener the pane left behind is gone with its close, and the
/// one it joined carries the epoch after the close, not before.
#[test]
fn a_pane_moved_to_another_profile_hears_only_its_new_environment_under_its_new_epoch() {
    let old = MeasuredEnvironment::new();
    let new = MeasuredEnvironment::new();
    let (old_entry, old_lifetime) = arrived(&old);
    let named = EnvironmentRequest::named(
        "p1".to_owned(),
        bt_testpath::temp_path("folio-environment-watch-named"),
    );
    let (new_entry, new_lifetime) = arrived_as(&new, &named);
    let mut moved = a_pane_on_it();
    let mut first = a_pane_on_it();
    let mut second = a_pane_on_it();
    let before = moved.page_epoch();

    moved.close();
    moved.asked_for = Some(named.clone());
    moved
        .adopt_environment()
        .expect("the pane is on the named profile's environment");
    moved
        .attach_environment_events()
        .expect("the pane listens to the named profile's environment");
    let after = moved.page_epoch();
    assert_ne!(before, after, "the move closed the pane's controller epoch");

    raise_exit(&old, 1);
    assert!(
        told(&moved).is_empty(),
        "the old environment's exit is not told to the pane that left it"
    );
    for (pane, name) in [(&first, "the first"), (&second, "the second")] {
        assert_eq!(
            told(pane),
            vec![(
                Some(pane.page_epoch()),
                WebEvent::BrowserProcessExited { kind: 1 }
            )],
            "{name} pane left on the old environment hears its exit"
        );
    }
    assert!(!owner_sees_a_browser(old_entry, old_lifetime));

    raise_version(&new);
    raise_exit(&new, 2);
    assert_eq!(
        told(&moved),
        vec![
            (Some(after), WebEvent::NewBrowserVersionAvailable),
            (Some(after), WebEvent::BrowserProcessExited { kind: 2 }),
        ],
        "the moved pane hears its new environment, under the epoch after its move"
    );
    assert!(told(&first).is_empty() && told(&second).is_empty());
    assert!(ENVIRONMENTS.with(|cell| {
        !cell
            .borrow()
            .map
            .may_have_a_browser(named.profile(), new_entry, new_lifetime)
    }));
    assert_eq!(old.removals.get() + new.removals.get(), 0);

    moved.close();
    first.close();
    second.close();
    forget_web_environment();
}
