//! **The browser profiles' stores, asked of real WebKit inside a real `.app`** (0.5.0
//! T-05-BROWSER-PROFILES-MACOS; BMI §10's macOS rows) — what no `#[test]` can hold: the
//! product's own `WebHost` on a named profile's `WKWebsiteDataStore`, its removal ordered by
//! the pages it holds, a removed identifier never opened again, a Blank's store gone after its
//! pane, and the start's sweep.
//!
//! # Why a target of its own, and why a bundle
//!
//! `macos_webview`'s three reasons, unchanged: WebKit is the main thread's and libtest hands a
//! case no such thread (`harness = false`); a store's identity is the bundle's — every store of
//! an application lives under `~/Library/WebKit/<bundle identifier>/WebsiteDataStore/` — so a
//! proof run out of `target/debug/deps` would be about another area; and an ssh session reaches
//! no window server, so on the Mac mini the binary is copied into a throwaway ad-hoc-signed
//! `.app` with an identifier of its own and started with `open`. Outside a bundle it prints one
//! line and exits, on every platform.
//!
//! # Three processes
//!
//! The sweep and a recovered deletion are a start's, and their first rule is a fresh process's:
//! `+fetchAllDataStoreIdentifiers:` as the first WebKit call crashes it (measured on macOS
//! 26.6.2, 2026-12-05). So the run is three starts of the same bundle, by the argument
//! `open --args` hands it:
//!
//! - **`stores`** — ① two named profiles and Folio's own keep apart what a page writes; ② a
//!   named profile's store is refused while its page is open, ③ refused still as the browser not
//!   yet having let go of it in the turn its page closed, ④ removed once released — gone from
//!   WebKit's list and from the disk — and ⑤ never opened again; ⑥ a Blank's store and its
//!   record go after its pane, on the turn that follows. Then it plants what ⑦ sweeps: a Blank
//!   record naming a Folio that has exited and the store it names, a store no record names, and
//!   a named profile's store whose deletion ⑧ recovers.
//! - **`sweep`** — ⑦ the sweep as the process's first WebKit call: the recorded store and its
//!   record removed, the unnamed store counted and left, no identifier in a line it said; then
//!   this file removes what it left.
//! - **`recover`** — ⑧ a named profile's deletion recovered at a cold start, as the process's
//!   first WebKit operation: the removal's own bootstrap makes WebKit's first object, and the
//!   store goes (Codex review of ticket 14, item 1).
//!
//! The report is written beside the bundle, at `stores-report.log`; every row says PASS or FAIL,
//! and `ALL_DONE` ends a phase.

#![allow(clippy::disallowed_methods)]

#[cfg(target_os = "macos")]
mod mac {
    use std::cell::RefCell;
    use std::collections::BTreeSet;
    use std::ffi::c_void;
    use std::io::{Read as _, Write as _};
    use std::path::{Path, PathBuf};
    use std::ptr::NonNull;
    use std::rc::Rc;
    use std::time::Instant;

    use block2::RcBlock;
    use bt_platform::admission::doors;
    use bt_platform::{
        BlankStoreRecord, BrowserProfile, Compositor, EnvironmentRequest, NativeWindow, PageVisual,
        ProcessIdentity, RemovalRefusal, WebEvent, WebHost, WebNavigationVerdict,
        WebRequestVerdict,
    };
    use objc2::rc::{Retained, autoreleasepool};
    use objc2::{AnyThread, MainThreadMarker, MainThreadOnly};
    use objc2_app_kit::{
        NSApplication, NSApplicationActivationPolicy, NSBackingStoreType, NSWindow,
        NSWindowStyleMask,
    };
    use objc2_foundation::{
        NSArray, NSBundle, NSDate, NSDefaultRunLoopMode, NSPoint, NSRect, NSRunLoop, NSSize,
        NSString, NSUUID, ns_string,
    };
    use objc2_web_kit::{WKWebView, WKWebsiteDataStore};

    /// Where a removal's answer is kept for this file to read back.
    type RemovalSlot = Rc<RefCell<Option<Result<(), String>>>>;

    /// **One admitted call of door `D` on this thread**, which is the window thread
    /// (`macos_webview`'s own helper).
    fn admit<D: bt_platform::admission::Door, R>(
        work: impl for<'scope> FnOnce(bt_platform::admission::WaitToken<'scope, D>) -> R,
    ) -> R {
        use bt_platform::admission::{Role, admitted, enter_window_thread, loop_running, role};
        if role() != Role::Window {
            assert!(
                enter_window_thread(),
                "this thread enters as the window thread"
            );
            assert!(loop_running(), "and its loop is running");
        }
        admitted::<D, R>(work).expect("admitted on the window thread")
    }

    // ── the report ─────────────────────────────────────────────────────────

    struct Report {
        file: std::fs::File,
        started: Instant,
        failures: usize,
    }

    impl Report {
        fn at(path: &Path) -> Self {
            let file = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(path)
                .expect("the report is beside the bundle, which this process can write to");
            Self {
                file,
                started: Instant::now(),
                failures: 0,
            }
        }

        fn say(&mut self, line: &str) {
            let at = self.started.elapsed().as_millis();
            let _ = writeln!(self.file, "[{at:>7}ms] {line}");
            let _ = self.file.flush();
        }

        fn verdict(&mut self, row: &str, held: bool, detail: &str) {
            if held {
                self.say(&format!("PASS {row} — {detail}"));
            } else {
                self.failures += 1;
                self.say(&format!("FAIL {row} — {detail}"));
            }
        }

        fn done(&mut self) {
            self.say(&format!("failures={}", self.failures));
            self.say("ALL_DONE");
        }
    }

    /// `…/Something.app/Contents/MacOS/<binary>`.
    fn enclosing_bundle() -> Option<PathBuf> {
        let exe = std::env::current_exe().ok()?;
        let bundle = exe.parent()?.parent()?.parent()?;
        (bundle.extension()? == "app").then(|| bundle.to_path_buf())
    }

    // ── the loop ───────────────────────────────────────────────────────────

    /// Turn the main run loop for `seconds`, each step in a pool of its own — so what a step
    /// let go of is released when it ends, as an AppKit event's is.
    fn settle(seconds: f64) {
        let loops = NSRunLoop::currentRunLoop();
        let until = Instant::now() + std::time::Duration::from_secs_f64(seconds);
        while Instant::now() < until {
            autoreleasepool(|_| {
                let date = NSDate::dateWithTimeIntervalSinceNow(0.01);
                // SAFETY: AppKit's own default-mode constant and a live date, on the thread that
                // owns the loop.
                unsafe { loops.runMode_beforeDate(NSDefaultRunLoopMode, &date) };
            });
        }
    }

    /// Turn the loop until `done` answers true, or `seconds` pass; answers whether it did.
    fn turn_until(seconds: f64, mut done: impl FnMut() -> bool) -> bool {
        let deadline = Instant::now() + std::time::Duration::from_secs_f64(seconds);
        loop {
            if done() {
                return true;
            }
            if Instant::now() >= deadline {
                return done();
            }
            settle(0.02);
        }
    }

    // ── a page origin, served out of this process ──────────────────────────

    /// **One origin for every page**: `localStorage` is per origin and per store, so the pages
    /// of the three profiles below are on the same origin and only the store tells them apart.
    /// Every request is answered with the same small document.
    fn serve() -> String {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("a local port");
        let port = listener.local_addr().expect("its address").port();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { continue };
                let mut asked = [0_u8; 2048];
                let _ = stream.read(&mut asked);
                let body = "<!doctype html><title>ready</title><p>store</p>";
                let _ = write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\n\
                     Connection: close\r\n\r\n{body}",
                    body.len()
                );
            }
        });
        format!("http://127.0.0.1:{port}/")
    }

    // ── a page on a profile, through the product's host ────────────────────

    struct Page {
        host: WebHost,
        window: Retained<NSWindow>,
        _compositor: Compositor,
    }

    fn a_window(mtm: MainThreadMarker, at: f64) -> Retained<NSWindow> {
        let frame = NSRect::new(NSPoint::new(at, at), NSSize::new(480.0, 320.0));
        // SAFETY: a window made on the main thread with a documented style and backing store.
        let window = unsafe {
            NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(mtm),
                frame,
                NSWindowStyleMask::Titled | NSWindowStyleMask::Closable,
                NSBackingStoreType::Buffered,
                false,
            )
        };
        // SAFETY: the window is held by this file, not released when closed.
        unsafe { window.setReleasedWhenClosed(false) };
        window.setTitle(ns_string!("Folio T-05-14 stores probe"));
        window.makeKeyAndOrderFront(None);
        window
    }

    fn handle_of(window: &NSWindow) -> NativeWindow {
        let content = window.contentView().expect("a window has a content view");
        NativeWindow::from_appkit(NonNull::from(&*content).cast::<c_void>())
    }

    /// **A page on `request`'s profile, loaded at `origin`** — the product's two-step creation,
    /// install and navigation, inside a pool of its own; or why it did not come up.
    fn open_profile_page(
        mtm: MainThreadMarker,
        request: &EnvironmentRequest,
        origin: &str,
        at: f64,
    ) -> Result<Page, String> {
        // **Every WebKit call in a pool that drains** — AppKit's per-event pool in the product
        // (report §1.2 item 5): what is autoreleased into the process's top-level pool, which a
        // `harness = false` main never drains, would keep the page alive for good.
        autoreleasepool(|_| {
            let mut host = WebHost::new(
                Box::new(|_: &str| WebNavigationVerdict::Proceed),
                Box::new(|_: &str| WebRequestVerdict::Allow),
                Box::new(|| {}),
            );
            host.set_request_rules(
                r#"[{"trigger":{"url-filter":"^file://[^/]"},"action":{"type":"block"}}]"#,
            )?;
            let window = a_window(mtm, at);
            let handle = handle_of(&window);
            let compositor =
                admit::<doors::CompositorBirth, _>(|token| Compositor::new(token, handle))?;
            let visual = PageVisual { tab: 1, seat: 1 };
            compositor.attach_web_visual(visual)?;
            let _ = compositor.place_web_visual(visual, (0, 0), (0.0, 0.0, 960.0, 640.0));
            admit::<doors::WebEnvironment, _>(|token| host.request_environment(token, request, 1))?;
            let mut seen = Vec::new();
            let environment = turn_until(4.0, || {
                seen.extend(host.drain().into_iter().map(|heard| heard.event));
                seen.iter()
                    .any(|event| matches!(event, WebEvent::Environment { generation: 1, .. }))
            });
            if !environment {
                return Err(String::from("no environment answer"));
            }
            admit::<doors::WebController, _>(|token| host.request_controller(token, handle, 1))?;
            let controller = turn_until(10.0, || {
                seen.extend(host.drain().into_iter().map(|heard| heard.event));
                seen.iter()
                    .any(|event| matches!(event, WebEvent::Controller { generation: 1, .. }))
            });
            if !controller {
                return Err(String::from("no controller answer"));
            }
            if let Some(error) = seen.iter().find_map(|event| match event {
                WebEvent::Controller { error, .. } => error.clone(),
                _ => None,
            }) {
                return Err(error);
            }
            host.install(&compositor, visual, 1)?;
            host.navigate(origin)?;
            let page = Page {
                host,
                window,
                _compositor: compositor,
            };
            let loaded = turn_until(10.0, || {
                let _ = page.host.drain();
                title(&page.window) == "ready"
            });
            if loaded {
                Ok(page)
            } else {
                Err(format!(
                    "the page did not load (title {:?})",
                    title(&page.window)
                ))
            }
        })
    }

    /// The page's own view, found in the window rather than asked of the host
    /// (`macos_webview::page_view`).
    fn page_view(window: &NSWindow) -> Option<Retained<WKWebView>> {
        let content = window.contentView()?;
        let slots = content.subviews();
        for slot in 0..slots.count() {
            let children = slots.objectAtIndex(slot).subviews();
            for child in 0..children.count() {
                if let Ok(view) = children.objectAtIndex(child).downcast::<WKWebView>() {
                    return Some(view);
                }
            }
        }
        None
    }

    fn title(window: &NSWindow) -> String {
        autoreleasepool(|_| {
            page_view(window)
                // SAFETY: a live view on the main thread.
                .and_then(|view| unsafe { view.title() })
                .map(|text| text.to_string())
                .unwrap_or_default()
        })
    }

    /// **Run `script` in the page and read what it put in the title** — the one channel a seat
    /// with no bridge has (`macos_webview`'s rule).
    fn ask(page: &Page, script: &str) -> String {
        autoreleasepool(|_| {
            if let Some(view) = page_view(&page.window) {
                // SAFETY: a live view, a string this call made, and no completion handler.
                unsafe {
                    view.evaluateJavaScript_completionHandler(&NSString::from_str(script), None);
                }
            }
        });
        let mut said = String::new();
        let _ = turn_until(3.0, || {
            let _ = page.host.drain();
            said = title(&page.window);
            said.starts_with("said:")
        });
        let answer = said.trim_start_matches("said:").to_owned();
        autoreleasepool(|_| {
            if let Some(view) = page_view(&page.window) {
                // SAFETY: as above.
                unsafe {
                    view.evaluateJavaScript_completionHandler(
                        ns_string!("document.title = 'ready'"),
                        None,
                    );
                }
            }
        });
        let _ = turn_until(3.0, || title(&page.window) == "ready");
        answer
    }

    fn write_who(page: &Page, who: &str) -> String {
        ask(
            page,
            &format!(
                "localStorage.setItem('who', '{who}'); \
                 document.title = 'said:' + localStorage.getItem('who')"
            ),
        )
    }

    fn read_who(page: &Page) -> String {
        ask(
            page,
            "document.title = 'said:' + String(localStorage.getItem('who'))",
        )
    }

    /// **Close a page the product's way**: the host's close, then the window let go of.
    fn close(page: Page) {
        let Page {
            mut host,
            window,
            _compositor,
        } = page;
        autoreleasepool(|_| {
            host.close();
            window.close();
        });
        drop(host);
        drop(_compositor);
        drop(window);
    }

    // ── what WebKit and the disk say ───────────────────────────────────────

    /// The identifiers WebKit lists for this bundle, lowercase.
    fn stores_listed(mtm: MainThreadMarker) -> Option<BTreeSet<String>> {
        let answer: Rc<RefCell<Option<BTreeSet<String>>>> = Rc::new(RefCell::new(None));
        let into = Rc::clone(&answer);
        let block = RcBlock::new(move |list: NonNull<NSArray<NSUUID>>| {
            // SAFETY: a live array WebKit handed to this block, read before it returns.
            let all = unsafe { list.as_ref() }
                .to_vec()
                .iter()
                .map(|uuid| uuid.UUIDString().to_string().to_lowercase())
                .collect();
            *into.borrow_mut() = Some(all);
        });
        // SAFETY: a block kept alive across the call, on the main thread, after a WebKit object
        // exists (every caller has made one).
        unsafe { WKWebsiteDataStore::fetchAllDataStoreIdentifiers(&block, mtm) };
        let _ = turn_until(5.0, || answer.borrow().is_some());
        answer.borrow_mut().take()
    }

    /// Where WebKit keeps the store `store` of this bundle.
    fn store_area_folder(store: &str) -> Option<PathBuf> {
        let home = std::env::var_os("HOME")?;
        let identifier = NSBundle::mainBundle().bundleIdentifier()?.to_string();
        Some(
            Path::new(&home)
                .join("Library/WebKit")
                .join(identifier)
                .join("WebsiteDataStore")
                .join(store),
        )
    }

    fn remove_store_raw(mtm: MainThreadMarker, store: &str) -> Result<(), String> {
        let uuid = NSUUID::initWithUUIDString(NSUUID::alloc(), &NSString::from_str(store))
            .ok_or_else(|| String::from("not a UUID"))?;
        let answer: RemovalSlot = Rc::new(RefCell::new(None));
        let into = Rc::clone(&answer);
        let block = RcBlock::new(move |error: *mut objc2_foundation::NSError| {
            *into.borrow_mut() = Some(if error.is_null() {
                Ok(())
            } else {
                // SAFETY: a live error WebKit handed to this block.
                Err(unsafe { &*error }.localizedDescription().to_string())
            });
        });
        // SAFETY: a UUID made here and a block kept alive across the call, on the main thread.
        unsafe {
            WKWebsiteDataStore::removeDataStoreForIdentifier_completionHandler(&uuid, &block, mtm);
        }
        let _ = turn_until(5.0, || answer.borrow().is_some());
        answer
            .borrow_mut()
            .take()
            .unwrap_or_else(|| Err(String::from("no answer")))
    }

    // ── the phases ─────────────────────────────────────────────────────────

    pub fn run() {
        let Some(bundle) = enclosing_bundle() else {
            println!(
                "macos_browser_stores: skipped — this binary is not inside a .app, and a store's \
                 area is keyed on a bundle identifier"
            );
            return;
        };
        let work = bundle
            .parent()
            .expect("a bundle is inside a directory")
            .to_path_buf();
        let phase = std::env::args().nth(1).unwrap_or_default();
        let mut report = Report::at(&work.join("stores-report.log"));
        report.say(&format!("phase {phase} pid={}", std::process::id()));
        // **The bundle's own identifier, before any WebKit call** (Codex review of ticket 14): a
        // store's area is keyed on it, so this file runs only in its throwaway bundle and can
        // never reach Folio.app's stores or its default store.
        let identifier = NSBundle::mainBundle()
            .bundleIdentifier()
            .map(|identifier| identifier.to_string());
        if identifier.as_deref() != Some(PROBE_BUNDLE) {
            report.verdict(
                "the bundle is the probe's own",
                false,
                &format!("{identifier:?}, not {PROBE_BUNDLE}"),
            );
            report.done();
            return;
        }
        let mtm = MainThreadMarker::new().expect("harness = false gives this file the main thread");
        let application = NSApplication::sharedApplication(mtm);
        let _ = application.setActivationPolicy(NSApplicationActivationPolicy::Regular);
        let root = work.join("stores-records");
        match phase.as_str() {
            "stores" => stores(mtm, &work, &root, &mut report),
            "sweep" => sweep(mtm, &work, &root, &mut report),
            "recover" => recover(mtm, &work, &mut report),
            other => report.verdict("the phase is named", false, &format!("{other:?}")),
        }
        report.done();
    }

    /// The throwaway bundle's identifier, which keys the store area this file may touch.
    const PROBE_BUNDLE: &str = "dev.folio.t0514.stores";

    fn mint() -> String {
        bt_platform::mint_browser_store().expect("a Mac mints a store")
    }

    fn stores(mtm: MainThreadMarker, work: &Path, root: &Path, report: &mut Report) {
        report.verdict(
            "the engine has the stores",
            bt_platform::browser_profile_stores_available(),
            "dataStoreForIdentifier:, removeDataStoreForIdentifier:… and fetchAll… answer",
        );
        let origin = serve();
        let rules = work.join("stores-rules");
        let (a, b) = (mint(), mint());
        let p1 = BrowserProfile::Named(String::from("p1"));

        // ① three profiles keep apart what a page of each writes.
        let opened = (
            open_profile_page(
                mtm,
                &EnvironmentRequest::named_store("p1".into(), a.clone(), rules.clone()),
                &origin,
                60.0,
            ),
            open_profile_page(
                mtm,
                &EnvironmentRequest::named_store("p2".into(), b.clone(), rules.clone()),
                &origin,
                90.0,
            ),
            open_profile_page(mtm, &EnvironmentRequest::own(rules.clone()), &origin, 120.0),
        );
        let (page_a, page_b, page_own) = match opened {
            (Ok(page_a), Ok(page_b), Ok(page_own)) => (page_a, page_b, page_own),
            (a, b, own) => {
                report.verdict(
                    "three pages come up",
                    false,
                    &format!("{:?} {:?} {:?}", a.err(), b.err(), own.err()),
                );
                return;
            }
        };
        let wrote = write_who(&page_a, "A");
        let b_read = read_who(&page_b);
        let own_read = read_who(&page_own);
        let b_wrote = write_who(&page_b, "B");
        let a_read = read_who(&page_a);
        report.verdict(
            "① two named profiles and Folio's own keep their localStorage apart",
            wrote == "A" && b_read == "null" && own_read == "null" && b_wrote == "B" && a_read == "A",
            &format!("A wrote {wrote}; B read {b_read}; own read {own_read}; B wrote {b_wrote}; A read {a_read}"),
        );
        close(page_own);
        close(page_b);

        // ② refused while its page is open.
        let open_refusal = bt_platform::may_remove_browser_profile(&p1);
        let early: RemovalSlot = Rc::new(RefCell::new(None));
        let into = Rc::clone(&early);
        bt_platform::remove_browser_store(
            &p1,
            &a,
            Box::new(move |outcome| *into.borrow_mut() = Some(outcome)),
        );
        let early_answer = early.borrow_mut().take();
        report.verdict(
            "② a store with its page open is refused, with its reason, and not asked of WebKit",
            open_refusal == Err(RemovalRefusal::InUse { panes: 1 })
                && matches!(early_answer, Some(Err(_)))
                && stores_listed(mtm).is_some_and(|all| all.contains(&a)),
            &format!("may_remove {open_refusal:?}; removal answered {early_answer:?}"),
        );

        // ③ the turn its page closed: not yet let go of.
        let Page {
            mut host,
            window,
            _compositor,
        } = page_a;
        // This file's own weak look at the page's view and its store, to say which one a
        // failure of ④ was still held.
        let (view_seen, store_seen) = autoreleasepool(|_| {
            let view = page_view(&window);
            // SAFETY: a live view's configuration and its store, on the main thread.
            let store = view
                .as_ref()
                .map(|view| unsafe { view.configuration().websiteDataStore() });
            (
                objc2::rc::Weak::from_retained(&view.expect("the page's view")),
                objc2::rc::Weak::from_retained(&store.expect("its store")),
            )
        });
        let same_turn = autoreleasepool(|_| {
            host.close();
            window.close();
            bt_platform::may_remove_browser_profile(&p1)
        });
        drop(host);
        drop(_compositor);
        drop(window);
        report.verdict(
            "③ in the turn its page closed, the store is not yet let go of",
            same_turn == Err(RemovalRefusal::BrowserRunning),
            &format!("{same_turn:?}"),
        );

        // ④ once released: removed — from WebKit's list and from the disk.
        let released = turn_until(5.0, || bt_platform::may_remove_browser_profile(&p1).is_ok());
        report.say(&format!(
            "   ④ after the turns: view released {}, store released {}",
            view_seen.load().is_none(),
            store_seen.load().is_none()
        ));
        let retired = bt_platform::retire_browser_profile(&p1);
        let removed: RemovalSlot = Rc::new(RefCell::new(None));
        let into = Rc::clone(&removed);
        bt_platform::remove_browser_store(
            &p1,
            &a,
            Box::new(move |outcome| *into.borrow_mut() = Some(outcome)),
        );
        let _ = turn_until(5.0, || removed.borrow().is_some());
        let answer = removed.borrow_mut().take();
        let gone_from_list = stores_listed(mtm).is_some_and(|all| !all.contains(&a));
        let gone_from_disk = store_area_folder(&a).is_some_and(|folder| !folder.exists());
        report.verdict(
            "④ once its page is released, the store is removed: off WebKit's list, off the disk",
            released
                && retired.is_ok()
                && answer == Some(Ok(()))
                && gone_from_list
                && gone_from_disk,
            &format!(
                "released {released}; retired {retired:?}; answer {answer:?}; off the list \
                 {gone_from_list}; off the disk {gone_from_disk}"
            ),
        );

        // ⑤ never opened again.
        let mut host = WebHost::new(
            Box::new(|_: &str| WebNavigationVerdict::Proceed),
            Box::new(|_: &str| WebRequestVerdict::Allow),
            Box::new(|| {}),
        );
        let again = admit::<doors::WebEnvironment, _>(|token| {
            host.request_environment(
                token,
                &EnvironmentRequest::named_store("p1".into(), a.clone(), rules.clone()),
                1,
            )
        });
        report.verdict(
            "⑤ a removed store is never opened again",
            again.as_ref().is_err_and(|why| why.contains("removed"))
                && stores_listed(mtm).is_some_and(|all| !all.contains(&a)),
            &format!("{again:?}"),
        );
        drop(host);

        // ⑥ a Blank: its record before its store, both gone after its pane, on a later turn.
        let c = mint();
        let blank =
            EnvironmentRequest::blank_store(root, "person-probe-1", c.clone(), rules.clone())
                .expect("a Blank's request");
        let record = blank.record().expect("a Blank has a record").to_path_buf();
        match open_profile_page(mtm, &blank, &origin, 150.0) {
            Ok(page) => {
                let recorded = std::fs::read_to_string(&record)
                    .ok()
                    .and_then(|text| BlankStoreRecord::read_store_record(&text).ok());
                let wrote = write_who(&page, "C");
                let listed_open = stores_listed(mtm).is_some_and(|all| all.contains(&c));
                close(page);
                // No pump of this file's own (Codex review item 4): the close asks for the
                // stores' later turns itself, and only the loop turns here.
                let gone = turn_until(5.0, || !record.exists());
                let off_list = stores_listed(mtm).is_some_and(|all| !all.contains(&c));
                let off_disk = store_area_folder(&c).is_some_and(|folder| !folder.exists());
                report.verdict(
                    "⑥ a Blank's store and then its record go after its pane closes",
                    recorded.as_ref().is_some_and(|r| r.store == c)
                        && wrote == "C"
                        && listed_open
                        && gone
                        && off_list
                        && off_disk,
                    &format!(
                        "record read {}; wrote {wrote}; listed while open {listed_open}; record \
                         gone {gone}; off the list {off_list}; off the disk {off_disk}",
                        recorded.is_some()
                    ),
                );
            }
            Err(why) => report.verdict("⑥ a Blank's page comes up", false, &why),
        }

        // p2's store goes too — its page closed at ① — so that the store ⑦ counts as unnamed is
        // the one it plants, and nothing of ①'s is left in the area.
        let p2 = BrowserProfile::Named(String::from("p2"));
        let b_removed: RemovalSlot = Rc::new(RefCell::new(None));
        let into = Rc::clone(&b_removed);
        let _ = turn_until(5.0, || bt_platform::may_remove_browser_profile(&p2).is_ok());
        let _ = bt_platform::retire_browser_profile(&p2);
        bt_platform::remove_browser_store(
            &p2,
            &b,
            Box::new(move |outcome| *into.borrow_mut() = Some(outcome)),
        );
        let _ = turn_until(5.0, || b_removed.borrow().is_some());
        let b_answer = b_removed.borrow_mut().take();
        report.verdict(
            "the second named profile's store is removed after its page",
            b_answer == Some(Ok(())) && stores_listed(mtm).is_some_and(|all| !all.contains(&b)),
            &format!("{b_answer:?}"),
        );

        // What ⑦ sweeps: a Blank record of a Folio that has exited, with its store holding data,
        // and a store no record names.
        let (recorded, unnamed, deleted) = (mint(), mint(), mint());
        let planted = (
            open_profile_page(
                mtm,
                &EnvironmentRequest::named_store("p8".into(), recorded.clone(), rules.clone()),
                &origin,
                60.0,
            ),
            open_profile_page(
                mtm,
                &EnvironmentRequest::named_store("p9".into(), unnamed.clone(), rules.clone()),
                &origin,
                90.0,
            ),
        );
        let marked = open_profile_page(
            mtm,
            &EnvironmentRequest::named_store("p7".into(), deleted.clone(), rules.clone()),
            &origin,
            120.0,
        );
        let (Ok(page_r), Ok(page_u), Ok(page_d)) = (planted.0, planted.1, marked) else {
            report.verdict(
                "⑦'s and ⑧'s stores are planted",
                false,
                "a page did not come up",
            );
            return;
        };
        let _ = write_who(&page_r, "R");
        let _ = write_who(&page_u, "U");
        let _ = write_who(&page_d, "D");
        close(page_r);
        close(page_u);
        close(page_d);
        settle(0.5);
        let exited = std::process::Command::new("/usr/bin/true")
            .spawn()
            .and_then(|mut child| child.wait().map(|_| child.id()))
            .expect("a process that exits");
        let text = BlankStoreRecord {
            id: String::from("person-gone-1"),
            store: recorded.clone(),
            folio: ProcessIdentity {
                pid: exited,
                created: 1,
            },
        }
        .store_record_text()
        .expect("a record's text");
        let record = bt_platform::blank_record_path(root, "person-gone-1");
        let wrote = std::fs::create_dir_all(root).and_then(|()| std::fs::write(&record, text));
        let both_listed = stores_listed(mtm).is_some_and(|all| {
            all.contains(&recorded) && all.contains(&unnamed) && all.contains(&deleted)
        });
        let _ = std::fs::write(
            work.join("stores-planted.txt"),
            format!("{recorded}\n{unnamed}\n{deleted}\n"),
        );
        report.verdict(
            "⑦'s record and stores, and ⑧'s named store, are planted",
            wrote.is_ok() && both_listed,
            &format!(
                "record written {:?}; both listed {both_listed}",
                wrote.err()
            ),
        );
    }

    fn sweep(mtm: MainThreadMarker, work: &Path, root: &Path, report: &mut Report) {
        let planted = std::fs::read_to_string(work.join("stores-planted.txt")).unwrap_or_default();
        let mut lines = planted.lines();
        let (Some(recorded), Some(unnamed), Some(deleted)) =
            (lines.next(), lines.next(), lines.next())
        else {
            report.verdict("⑦ the plant is found", false, "no stores-planted.txt");
            return;
        };
        let record = bt_platform::blank_record_path(root, "person-gone-1");
        let said: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
        let into = Rc::clone(&said);
        // The records read on a worker, as the product reads them; then the process's first
        // WebKit call: the sweep's own object first, then the list.
        let records = {
            let root = root.to_path_buf();
            bt_platform::spawn_at_priority(
                "stores-probe-records",
                bt_platform::ThreadPriority::BelowNormal,
                move |worker| bt_platform::read_blank_store_records(worker, &root),
            )
            .expect("the door starts a thread")
            .join()
            .expect("the worker did not panic")
        };
        // p7's store is a named profile's: named, so neither removed nor counted.
        bt_platform::sweep_browser_stores(
            records,
            [deleted.to_owned()].into(),
            Box::new(move |line| into.borrow_mut().push(line)),
        );
        let record_gone = turn_until(8.0, || !record.exists());
        let all = stores_listed(mtm).unwrap_or_default();
        let lines = said.borrow().clone();
        let no_identifier = lines
            .iter()
            .all(|line| !line.contains(recorded) && !line.contains(unnamed));
        report.verdict(
            "⑦ the sweep, first in its process, removes the recorded store and then its record, \
             and counts the unnamed one and leaves it",
            record_gone
                && !all.contains(recorded)
                && store_area_folder(recorded).is_some_and(|folder| !folder.exists())
                && all.contains(unnamed)
                && lines
                    .iter()
                    .any(|line| line.contains("1 browser store(s) no record"))
                && no_identifier,
            &format!(
                "record gone {record_gone}; recorded listed {}; unnamed listed {}; lines {lines:?}",
                all.contains(recorded),
                all.contains(unnamed)
            ),
        );
        // This file's own clean-up: the store the sweep rightly left.
        let cleaned = remove_store_raw(mtm, unnamed);
        report.verdict(
            "the unnamed store is cleaned up by this file",
            cleaned.is_ok(),
            &format!("{cleaned:?}"),
        );
    }

    /// **⑧ A named profile's deletion recovered at a cold start** (Codex review item 1): a third
    /// process whose first WebKit operation is the deletion a start finds marked — no page made,
    /// no listing — goes through WebKit's bootstrap and removes the store, off the list and the
    /// disk, without a crash.
    fn recover(mtm: MainThreadMarker, work: &Path, report: &mut Report) {
        let planted = std::fs::read_to_string(work.join("stores-planted.txt")).unwrap_or_default();
        let Some(deleted) = planted.lines().nth(2).map(str::to_owned) else {
            report.verdict(
                "⑧ the plant is found",
                false,
                "no third store in stores-planted.txt",
            );
            return;
        };
        let removed: RemovalSlot = Rc::new(RefCell::new(None));
        let into = Rc::clone(&removed);
        bt_platform::remove_browser_store(
            &BrowserProfile::Named(String::from("p7")),
            &deleted,
            Box::new(move |outcome| *into.borrow_mut() = Some(outcome)),
        );
        let _ = turn_until(5.0, || removed.borrow().is_some());
        let answer = removed.borrow_mut().take();
        let off_list = stores_listed(mtm).is_some_and(|all| !all.contains(&deleted));
        let off_disk = store_area_folder(&deleted).is_some_and(|folder| !folder.exists());
        report.verdict(
            "⑧ a named deletion recovered as a fresh process's first WebKit call removes its store",
            answer == Some(Ok(())) && off_list && off_disk,
            &format!("answer {answer:?}; off the list {off_list}; off the disk {off_disk}"),
        );
    }
}

fn main() {
    #[cfg(target_os = "macos")]
    mac::run();
    #[cfg(not(target_os = "macos"))]
    println!("macos_browser_stores: nothing to run on this platform");
}
