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
    ICoreWebView2Environment4_Impl, ICoreWebView2Environment5, ICoreWebView2Environment5_Impl,
    ICoreWebView2NewBrowserVersionAvailableEventHandler, ICoreWebView2PointerInfo,
    ICoreWebView2WebResourceRequest, ICoreWebView2WebResourceResponse,
};
use windows::Win32::Foundation::{E_NOTIMPL, HWND};
use windows::Win32::System::Com::IStream;
use windows::core::{ComObject, IUnknown, PCWSTR, PWSTR, Ref, implement};

use super::*;

/// **An environment that keeps runtime 158's measured rule**: any removal of an
/// event's handler drops every handler of that event. It counts the removals,
/// and raises its two events when the test says so.
#[implement(ICoreWebView2Environment5)]
struct MeasuredEnvironment {
    exits: RefCell<Vec<ICoreWebView2BrowserProcessExitedEventHandler>>,
    versions: RefCell<Vec<ICoreWebView2NewBrowserVersionAvailableEventHandler>>,
    next_token: Cell<i64>,
    removals: Cell<u32>,
}

impl MeasuredEnvironment {
    fn new() -> ComObject<Self> {
        ComObject::new(Self {
            exits: RefCell::new(Vec::new()),
            versions: RefCell::new(Vec::new()),
            next_token: Cell::new(20),
            removals: Cell::new(0),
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
        .to_interface::<ICoreWebView2Environment5>()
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
    let request = EnvironmentRequest::own(bt_testpath::temp_path("folio-environment-watch"));
    let asked = ENVIRONMENTS
        .with(|cell| cell.borrow_mut().map.ask(&request, Box::new(|_| {})))
        .expect("the map takes the ask");
    let MapAsk::Create(ticket) = asked else {
        panic!("the first ask is a creation");
    };
    environment_arrived(&request, &ticket, Ok(as_environment(environment)));
    let profile = BrowserProfile::Own;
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

/// RED without ticket 6b — **two panes on one environment; one closes; the other
/// still hears the next exit and the version notice, and the closed one hears
/// nothing**: the owner fans the environment's two events out to the panes on it.
#[test]
fn the_panes_left_on_an_environment_hear_its_exit_and_version_after_one_closes() {
    let environment = MeasuredEnvironment::new();
    let (entry, lifetime) = arrived(&environment);
    let mut closed = a_pane_on_it();
    let mut left = a_pane_on_it();

    closed.close();
    raise_version(&environment);
    raise_exit(&environment, 1);

    assert_eq!(
        left.drain()
            .into_iter()
            .map(|heard| heard.event)
            .collect::<Vec<_>>(),
        vec![
            WebEvent::NewBrowserVersionAvailable,
            WebEvent::BrowserProcessExited { kind: 1 },
        ],
        "the pane left on the environment hears both, once each"
    );
    assert!(closed.drain().is_empty(), "the closed pane is told nothing");
    assert!(
        !owner_sees_a_browser(entry, lifetime),
        "the owner heard the exit too"
    );
    assert_eq!(environment.removals.get(), 0);

    left.close();
    forget_web_environment();
}
