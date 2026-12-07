//! **Folio's own browser tools, asked of real WebKit inside a real `.app`** (0.5.0
//! T-05-BROWSER-TOOLS; the macOS half of ticket 25): the product's own `WebHost` on two named
//! profiles' `WKWebsiteDataStore`s, each page driven through the page tools' script in Folio's own
//! content world and pictured through WebKit's snapshot — and the two kept apart.
//!
//! # Why a target of its own, and why a bundle
//!
//! `macos_browser_stores`' three reasons, unchanged: WebKit is the main thread's (`harness =
//! false`); a store's area is the bundle's, so a run out of `target/debug/deps` would be about
//! another area; and an ssh session reaches no window server, so on the Mac mini the binary is
//! copied into a throwaway ad-hoc-signed `.app` with an identifier of its own and started with
//! `open`. Outside a bundle it prints one line and exits, on every platform.
//!
//! # What it shows
//!
//! ① a read in Folio's world names the form's elements, and the outline its heading; ② a type and
//! a click through the script reach the page — its own redefinition of `click` in its own world is
//! never reached; ③ what that wrote into profile A's `localStorage` is absent from profile B's
//! page, read by the same tools; ④ a picture in PNG and in JPEG; ⑤ a proposal's element kept,
//! located again where it was and clicked by its own token; ⑥ an act on a read of another
//! document, or of the same address loaded again, does nothing and says so; ⑦ **the very node**
//! (the rework of Codex's review, P1-1, P1-2): a removed row's *Delete* is refused and its
//! identical twin, now at its number, is not clicked, and a read whose page moved to another
//! address in the same document acts on nothing; ⑧ an outline past the answer's budget is a
//! marked prefix; ⑨–⑯ forms, frames, text, labels and the narrowed contract's refusals (one submission
//! per act; `obscured`, `not_supported`, `not_visible`); then both stores are removed. The report is written beside the bundle, at `tools-report.log`; every row says PASS
//! or FAIL, and `ALL_DONE` ends it.

#![allow(clippy::disallowed_methods)]

#[cfg(target_os = "macos")]
mod mac {
    use std::ffi::c_void;
    use std::io::{Read as _, Write as _};
    use std::path::{Path, PathBuf};
    use std::ptr::NonNull;
    use std::time::Instant;

    use bt_platform::admission::doors;
    use bt_platform::{
        Compositor, ElementRef, EnvironmentRequest, NativeWindow, PageToolAnswer, PageToolRequest,
        PageVisual, PictureFormat, WebEvent, WebHost, WebNavigationVerdict, WebRequestVerdict,
    };
    use objc2::rc::{Retained, autoreleasepool};
    use objc2::{MainThreadMarker, MainThreadOnly};
    use objc2_app_kit::{
        NSApplication, NSApplicationActivationPolicy, NSBackingStoreType, NSWindow,
        NSWindowStyleMask,
    };
    use objc2_foundation::{
        NSBundle, NSDate, NSDefaultRunLoopMode, NSPoint, NSRect, NSRunLoop, NSSize, ns_string,
    };

    /// The throwaway bundle's identifier, which keys the store area this file may touch.
    const PROBE_BUNDLE: &str = "dev.folio.t0525.tools";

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

    fn enclosing_bundle() -> Option<PathBuf> {
        let exe = std::env::current_exe().ok()?;
        let bundle = exe.parent()?.parent()?.parent()?;
        (bundle.extension()? == "app").then(|| bundle.to_path_buf())
    }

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

    /// The form page the tools act on: a field, a button whose click stores the field in
    /// `localStorage` and titles the page, a page script that redefines `click` in the page's
    /// world, and what `localStorage` holds, said in the page; `/next` is another document.
    const FORM: &str = "<!doctype html><title>form</title>\
        <script>HTMLElement.prototype.click = function () { document.title = 'hijacked'; };</script>\
        <h1>Probe</h1><label for=f>Message</label><input id=f value=''>\
        <button onclick=\"localStorage.setItem('who', document.getElementById('f').value); \
        document.title = 'clicked:' + document.getElementById('f').value\">Send</button>\
        <p id=who></p><script>document.getElementById('who').textContent = 'who=' + \
        (localStorage.getItem('who') || 'none');</script>";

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

    /// The rows page: two rows, each with a *Delete* that titles the page with its row; one button
    /// removes the first row, another moves the page to another address in the same document.
    const ROWS: &str = "<!doctype html><title>rows</title><main><ul>\
        <li id=r1>One <button onclick=\"document.title = 'deleted:1'\">Delete</button></li>\
        <li id=r2>Two <button onclick=\"document.title = 'deleted:2'\">Delete</button></li></ul>\
        <button onclick=\"document.getElementById('r1').remove(); document.title = 'removed'\">Remove first</button>\
        <button onclick=\"history.pushState(null, '', '/rows/moved'); document.title = 'moved'\">Move</button>\
        </main>";

    fn serve() -> String {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("a local port");
        let port = listener.local_addr().expect("its address").port();
        std::thread::spawn(move || {
            // One thread per connection: WebKit opens connections it does not use at once, and
            // a server that waited on one would answer nothing after it.
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { continue };
                std::thread::spawn(move || {
                    let mut asked = [0_u8; 2048];
                    let read = stream.read(&mut asked).unwrap_or(0);
                    let request = String::from_utf8_lossy(&asked[..read]);
                    let body = if request.starts_with("GET /next") {
                        "<!doctype html><title>next</title><p>Another page</p>".to_owned()
                    } else if request.starts_with("GET /rows") {
                        ROWS.to_owned()
                    } else if request.starts_with("GET /forms") {
                        TOOL_FORMS.to_owned()
                    } else if request.starts_with("GET /framed") {
                        TOOL_FRAMED.to_owned()
                    } else if request.starts_with("GET /counted") {
                        TOOL_COUNTED.to_owned()
                    } else if request.starts_with("GET /shapes") {
                        TOOL_SHAPES.to_owned()
                    } else if request.starts_with("GET /full") {
                        TOOL_FULL.to_owned()
                    } else if request.starts_with("GET /text") {
                        tool_text_page()
                    } else if request.starts_with("GET /labels17") {
                        format!(
                            "<!doctype html><title>labels</title><main><label>Wrapped <input></label>\
                             <input id=many>{}</main>",
                            "<label for=many>L</label>".repeat(17)
                        )
                    } else if request.starts_with("GET /spaces") {
                        // One text node, made by the page's script: WebKit's parser splits a long
                        // run of text at 65,536 characters.
                        format!(
                            "<!doctype html><title>spaces</title><p id=p></p>\
                             <script>document.getElementById('p').textContent = ' '.repeat({}) + 'lost';</script>",
                            bt_platform::PAGE_TOOL_LIMITS.text * 4
                        )
                    } else if request.starts_with("GET /wide") {
                        format!(
                            "<!doctype html><meta charset=utf-8><title>wide</title><main>{}</main>",
                            format!("<button>{}</button>", "\u{754c}".repeat(300)).repeat(3000)
                        )
                    } else {
                        FORM.to_owned()
                    };
                    let _ = write!(
                        stream,
                        "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nCache-Control: no-store\r\n\
                     Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                });
            }
        });
        format!("http://127.0.0.1:{port}/")
    }

    struct Page {
        host: WebHost,
        window: Retained<NSWindow>,
        _compositor: Compositor,
        seen: Vec<WebEvent>,
        /// The script's last answer as it said it, for the report.
        said: String,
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
        window.setTitle(ns_string!("Folio T-05-25 browser tools probe"));
        window.makeKeyAndOrderFront(None);
        window
    }

    fn handle_of(window: &NSWindow) -> NativeWindow {
        let content = window.contentView().expect("a window has a content view");
        NativeWindow::from_appkit(NonNull::from(&*content).cast::<c_void>())
    }

    /// A page on `request`'s profile, loaded at `url` — the product's two-step creation, install
    /// and navigation.
    fn open_page(
        mtm: MainThreadMarker,
        request: &EnvironmentRequest,
        url: &str,
        at: f64,
    ) -> Result<Page, String> {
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
            if !turn_until(4.0, || {
                seen.extend(host.drain().into_iter().map(|heard| heard.event));
                seen.iter()
                    .any(|event| matches!(event, WebEvent::Environment { generation: 1, .. }))
            }) {
                return Err(String::from("no environment answer"));
            }
            admit::<doors::WebController, _>(|token| host.request_controller(token, handle, 1))?;
            if !turn_until(10.0, || {
                seen.extend(host.drain().into_iter().map(|heard| heard.event));
                seen.iter()
                    .any(|event| matches!(event, WebEvent::Controller { generation: 1, .. }))
            }) {
                return Err(String::from("no controller answer"));
            }
            host.install(&compositor, visual, 1)?;
            let mut page = Page {
                host,
                window,
                _compositor: compositor,
                seen: Vec::new(),
                said: String::new(),
            };
            page.load(url)?;
            Ok(page)
        })
    }

    impl Page {
        fn load(&mut self, url: &str) -> Result<(), String> {
            self.seen.clear();
            self.host.navigate(url)?;
            // **Its own** navigation's completion, by the load's handle (the narrowed contract).
            let asked = Some(self.host.issued_navigations());
            let host = &self.host;
            let seen = &mut self.seen;
            if turn_until(10.0, || {
                seen.extend(host.drain().into_iter().map(|heard| heard.event));
                seen.iter().any(|event| {
                    matches!(event, WebEvent::NavigationCompleted { issued, .. } if *issued == asked)
                })
            }) {
                Ok(())
            } else {
                Err(format!("{url} did not load as the host's own navigation {asked:?}: {:?}", self.seen))
            }
            .map(|()| {
                self.said = format!("loaded {url}: {:?}", self.seen);
            })
        }

        fn tool(&mut self, ask: u64, request: &PageToolRequest) -> Result<PageToolAnswer, String> {
            autoreleasepool(|_| {
                self.host
                    .run_page_tool(ask, &request.to_json(bt_platform::PAGE_TOOL_LIMITS))
            })?;
            let host = &self.host;
            let seen = &mut self.seen;
            let mut answer = None;
            let _ = turn_until(10.0, || {
                for heard in host.drain() {
                    if let WebEvent::PageTool {
                        ask: said,
                        answer: said_answer,
                    } = &heard.event
                        && *said == ask
                    {
                        answer = Some(said_answer.clone());
                    }
                    seen.push(heard.event);
                }
                answer.is_some()
            });
            let said = answer.ok_or_else(|| String::from("no answer"))??;
            self.said = said.chars().take(300).collect();
            PageToolAnswer::parse(&said)
        }

        fn picture(&mut self, ask: u64, format: PictureFormat) -> Option<Vec<u8>> {
            autoreleasepool(|_| self.host.take_page_picture(ask, format)).ok()?;
            let host = &self.host;
            let mut bytes = None;
            let _ = turn_until(10.0, || {
                for heard in host.drain() {
                    if let WebEvent::PagePicture {
                        ask: said,
                        bytes: said_bytes,
                    } = heard.event
                        && said == ask
                    {
                        bytes = Some(said_bytes);
                    }
                }
                bytes.is_some()
            });
            bytes.flatten()
        }

        fn title(&self) -> String {
            autoreleasepool(|_| {
                self.window
                    .contentView()
                    .and_then(|content| {
                        let slots = content.subviews();
                        (0..slots.count()).find_map(|slot| {
                            let children = slots.objectAtIndex(slot).subviews();
                            (0..children.count()).find_map(|child| {
                                children
                                    .objectAtIndex(child)
                                    .downcast::<objc2_web_kit::WKWebView>()
                                    .ok()
                            })
                        })
                    })
                    // SAFETY: a live view on the main thread.
                    .and_then(|view| unsafe { view.title() })
                    .map(|text| text.to_string())
                    .unwrap_or_default()
            })
        }

        fn close(mut self) {
            autoreleasepool(|_| {
                self.host.close();
                self.window.close();
            });
        }
    }

    fn element_of(
        read: &PageToolAnswer,
        role: &str,
        name: &str,
    ) -> Option<bt_platform::ReadElement> {
        elements_named(read, role, name).into_iter().next()
    }

    fn elements_named(
        read: &PageToolAnswer,
        role: &str,
        name: &str,
    ) -> Vec<bt_platform::ReadElement> {
        let PageToolAnswer::Read { elements, .. } = read else {
            return Vec::new();
        };
        elements
            .iter()
            .filter(|element| element.role == role && element.name == name)
            .cloned()
            .collect()
    }

    /// `element` as the read `read` named it: the node the script kept for it.
    fn at(read: &PageToolAnswer, element: &bt_platform::ReadElement) -> ElementRef {
        let token = match read {
            PageToolAnswer::Read { read, .. } => read.clone(),
            _ => String::new(),
        };
        ElementRef::Read {
            read: token,
            element: element.element.clone(),
            fingerprint: element.fingerprint.clone(),
        }
    }

    fn click(at: ElementRef) -> PageToolRequest {
        PageToolRequest::Act {
            at,
            action: "click",
            text: None,
            submit: false,
        }
    }

    fn text_of(read: &Result<PageToolAnswer, String>) -> String {
        match read {
            Ok(PageToolAnswer::Read { text, .. }) => text.clone().unwrap_or_default(),
            other => format!("{other:?}"),
        }
    }

    pub fn run() {
        let Some(bundle) = enclosing_bundle() else {
            println!(
                "macos_browser_tools: skipped — this binary is not inside a .app, and a store's \
                 area is keyed on a bundle identifier"
            );
            return;
        };
        let work = bundle
            .parent()
            .expect("a bundle is inside a directory")
            .to_path_buf();
        let mut report = Report::at(&work.join("tools-report.log"));
        report.say(&format!("pid={}", std::process::id()));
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
        tools(mtm, &work, &mut report);
        report.done();
    }

    fn tools(mtm: MainThreadMarker, work: &Path, report: &mut Report) {
        report.verdict(
            "the engine has the stores",
            bt_platform::browser_profile_stores_available(),
            "macOS 14 or later",
        );
        let origin = serve();
        let rules = work.join("tools-rules");
        let (a, b) = (
            bt_platform::mint_browser_store().expect("a Mac mints a store"),
            bt_platform::mint_browser_store().expect("a Mac mints a store"),
        );
        let on_a = EnvironmentRequest::named_store("p1".to_owned(), a.clone(), rules.clone());
        let on_b = EnvironmentRequest::named_store("p2".to_owned(), b.clone(), rules.clone());
        let (mut page_a, mut page_b) = match (
            open_page(mtm, &on_a, &origin, 40.0),
            open_page(mtm, &on_b, &origin, 80.0),
        ) {
            (Ok(page_a), Ok(page_b)) => (page_a, page_b),
            (a, b) => {
                report.verdict(
                    "two named profiles' pages open",
                    false,
                    &format!("{:?} / {:?}", a.err(), b.err()),
                );
                return;
            }
        };
        report.verdict(
            "no endpoint on either named profile",
            page_a.host.debugging_endpoint().is_none()
                && page_b.host.debugging_endpoint().is_none(),
            "WebKit has none, and no request asks one",
        );

        // ① a read in Folio's world.
        let read = page_a.tool(1, &PageToolRequest::Read { outline: false });
        let field = read
            .as_ref()
            .ok()
            .and_then(|read| element_of(read, "textbox", "Message"));
        let button = read
            .as_ref()
            .ok()
            .and_then(|read| element_of(read, "button", "Send"));
        report.verdict(
            "① a read names the form's elements",
            field.is_some() && button.is_some() && text_of(&read).contains("who=none"),
            &format!("{read:?}"),
        );
        let outline = page_a.tool(2, &PageToolRequest::Read { outline: true });
        report.verdict(
            "① the outline names its heading",
            matches!(&outline, Ok(PageToolAnswer::Read { outline, .. })
                if outline.iter().any(|line| line.starts_with("heading 1 \"Probe\""))),
            &format!("{outline:?}"),
        );
        let (Some(field), Some(button), Ok(read)) = (field, button, read) else {
            return;
        };

        // ② type and click through the script; the page's own `click` is not reached.
        let typed = page_a.tool(
            3,
            &PageToolRequest::Act {
                at: at(&read, &field),
                action: "type",
                text: Some("one".to_owned()),
                submit: false,
            },
        );
        let typed_said = page_a.said.clone();
        let clicked = page_a.tool(4, &click(at(&read, &button)));
        let titled = turn_until(5.0, || page_a.title() == "clicked:one");
        report.verdict(
            "② typed and clicked in Folio's world, the page's own click never reached",
            matches!(typed, Ok(PageToolAnswer::Acted { .. }))
                && matches!(clicked, Ok(PageToolAnswer::Acted { .. }))
                && titled,
            &format!(
                "{typed:?} {clicked:?} title {:?}; said {typed_said} / {}",
                page_a.title(),
                page_a.said
            ),
        );

        // ③ A's storage is A's: B reads none, A after a reload reads its own.
        let reloaded = page_a.load(&origin);
        let read_a = page_a.tool(5, &PageToolRequest::Read { outline: false });
        let _ = page_b.load(&origin);
        let read_b = page_b.tool(6, &PageToolRequest::Read { outline: false });
        report.verdict(
            "③ what A's page stored is absent from B's",
            reloaded.is_ok()
                && text_of(&read_a).contains("who=one")
                && text_of(&read_b).contains("who=none"),
            &format!("A {:?} / B {:?}", text_of(&read_a), text_of(&read_b)),
        );

        // ④ pictures.
        let png = page_a.picture(7, PictureFormat::Png);
        let jpeg = page_b.picture(8, PictureFormat::Jpeg);
        report.verdict(
            "④ a picture in PNG and one in JPEG",
            png.as_deref()
                .is_some_and(|png| png.starts_with(b"\x89PNG\r\n\x1a\n"))
                && jpeg
                    .as_deref()
                    .is_some_and(|jpeg| jpeg.starts_with(b"\xff\xd8\xff")),
            &format!(
                "png {} bytes, jpeg {} bytes",
                png.as_ref().map_or(0, Vec::len),
                jpeg.as_ref().map_or(0, Vec::len)
            ),
        );

        // ⑤ a proposal's element kept, located again where it was, clicked by its token.
        let read = page_a.tool(9, &PageToolRequest::Read { outline: false });
        let (Ok(read), Some(button)) = (
            read.clone(),
            read.as_ref()
                .ok()
                .and_then(|read| element_of(read, "button", "Send")),
        ) else {
            report.verdict(
                "⑤ a read names the button again",
                false,
                &format!("{read:?}"),
            );
            return;
        };
        let located = page_a.tool(
            10,
            &PageToolRequest::Locate {
                at: at(&read, &button),
                scroll: true,
                submit: false,
            },
        );
        let (pin, again) = match &located {
            Ok(PageToolAnswer::Located { pin, .. }) => (
                pin.clone(),
                page_a.tool(
                    11,
                    &PageToolRequest::Locate {
                        at: ElementRef::Pin(pin.clone()),
                        scroll: false,
                        submit: false,
                    },
                ),
            ),
            other => (String::new(), Err(format!("{other:?}"))),
        };
        let performed = page_a.tool(12, &click(ElementRef::Pin(pin.clone())));
        report.verdict(
            "⑤ a proposal's element is kept, found where it was, and clicked by its token",
            matches!((&located, &again),
                (Ok(PageToolAnswer::Located { rect, viewport, .. }),
                 Ok(PageToolAnswer::Located { rect: now, viewport: seen, .. }))
                if rect[2] > 0.0 && rect == now && viewport == seen)
                && matches!(performed, Ok(PageToolAnswer::Acted { .. })),
            &format!(
                "{located:?} / {again:?} / {performed:?}; said {}",
                page_a.said
            ),
        );

        // ⑥ another document, then the same address loaded again.
        let refused = |answer: &Result<PageToolAnswer, String>| matches!(answer, Ok(PageToolAnswer::Refused { why }) if why == "page_changed");
        let next_loaded = page_a.load(&format!("{origin}next"));
        let next_said = page_a.said.clone();
        let other = page_a.tool(13, &click(at(&read, &button)));
        let _ = page_a.load(&origin);
        let again = page_a.tool(14, &click(at(&read, &button)));
        let pinned = page_a.tool(15, &click(ElementRef::Pin(pin)));
        report.verdict(
            "⑥ an act on another document, or on the same address loaded again, does nothing and says so",
            refused(&other) && refused(&again) && refused(&pinned),
            &format!("{other:?} / {again:?} / {pinned:?}; next {next_loaded:?} {next_said}"),
        );

        // ⑦ the very node, and the read's address.
        let rows_loaded = page_a.load(&format!("{origin}rows"));
        let rows = page_a.tool(16, &PageToolRequest::Read { outline: false });
        let rows = rows.unwrap_or(PageToolAnswer::Refused {
            why: String::from("no read"),
        });
        let deletes = elements_named(&rows, "button", "Delete");
        let remove = element_of(&rows, "button", "Remove first");
        let (twins, removed, first, second, deleted) = match (deletes.as_slice(), remove) {
            ([first, second], Some(remove)) => {
                let twins = first.fingerprint == second.fingerprint;
                let removed = page_a.tool(17, &click(at(&rows, &remove)));
                let removed = matches!(removed, Ok(PageToolAnswer::Acted { .. }))
                    && turn_until(5.0, || page_a.title() == "removed");
                let first = page_a.tool(18, &click(at(&rows, first)));
                let second = page_a.tool(19, &click(at(&rows, second)));
                let deleted = turn_until(5.0, || page_a.title() == "deleted:2");
                (twins, removed, first, second, deleted)
            }
            _ => (
                false,
                false,
                Err(format!("{rows:?}")),
                Err(String::new()),
                false,
            ),
        };
        report.verdict(
            "⑦ a removed row's Delete refuses, and its identical twin at its number is not clicked",
            twins
                && removed
                && refused(&first)
                && matches!(second, Ok(PageToolAnswer::Acted { .. }))
                && deleted,
            &format!(
                "{first:?} / {second:?} / title {:?}; loaded {rows_loaded:?}; said {}",
                page_a.title(),
                page_a.said
            ),
        );
        let fresh = page_a
            .tool(20, &PageToolRequest::Read { outline: false })
            .unwrap_or(PageToolAnswer::Refused {
                why: String::from("no read"),
            });
        let moved = match (
            element_of(&fresh, "button", "Move"),
            element_of(&fresh, "button", "Delete"),
        ) {
            (Some(moving), Some(delete)) => {
                let moving = page_a.tool(21, &click(at(&fresh, &moving)));
                let titled = turn_until(5.0, || page_a.title() == "moved");
                let after = page_a.tool(22, &click(at(&fresh, &delete)));
                matches!(moving, Ok(PageToolAnswer::Acted { .. })) && titled && refused(&after)
            }
            _ => false,
        };
        report.verdict(
            "⑦ a read whose page moved to another address in its document acts on nothing",
            moved,
            &format!("{fresh:?}"),
        );

        // ⑨ forms: a form sent elsewhere by its own handler refuses Folio's submit; a submit
        // control's submit is not supported; each act sends a form once (the narrowed contract).
        let _ = page_a.load(&format!("{origin}forms"));
        let again = page_a
            .tool(33, &PageToolRequest::Read { outline: false })
            .unwrap_or(PageToolAnswer::Refused {
                why: String::from("no read"),
            });
        let typed = element_of(&again, "textbox", "Note").map(|note| {
            page_a.tool(
                34,
                &PageToolRequest::Act {
                    at: at(&again, &note),
                    action: "type",
                    text: Some("hello".to_owned()),
                    submit: true,
                },
            )
        });
        let _ = page_a.load(&format!("{origin}forms"));
        let third = page_a
            .tool(40, &PageToolRequest::Read { outline: false })
            .unwrap_or(PageToolAnswer::Refused {
                why: String::from("no read"),
            });
        let retargeted = match (
            element_of(&third, "button", "Retarget"),
            element_of(&third, "textbox", "Note"),
        ) {
            (Some(retarget), Some(note)) => {
                let moved = page_a.tool(41, &click(at(&third, &retarget)));
                let titled = turn_until(5.0, || page_a.title() == "retargeted");
                let typed = page_a.tool(
                    42,
                    &PageToolRequest::Act {
                        at: at(&third, &note),
                        action: "type",
                        text: Some("x".to_owned()),
                        submit: true,
                    },
                );
                let unsupported = |answer: &Option<Result<PageToolAnswer, String>>| matches!(answer, Some(Ok(PageToolAnswer::Refused { why })) if why == "not_supported");
                let sent = element_of(&third, "button", "Send").map(|send| {
                    page_a.tool(
                        46,
                        &PageToolRequest::Act {
                            at: at(&third, &send),
                            action: "click",
                            text: None,
                            submit: true,
                        },
                    )
                });
                let proposed = element_of(&third, "button", "Send").map(|send| {
                    page_a.tool(
                        47,
                        &PageToolRequest::Locate {
                            at: at(&third, &send),
                            scroll: false,
                            submit: true,
                        },
                    )
                });
                // Codex's fifth review, P1-b: a form's plain button is neither proposed nor
                // clicked for Folio's submit.
                let plain_acted = element_of(&third, "button", "Plain").map(|plain| {
                    page_a.tool(
                        57,
                        &PageToolRequest::Act {
                            at: at(&third, &plain),
                            action: "click",
                            text: None,
                            submit: true,
                        },
                    )
                });
                let plain_proposed = element_of(&third, "button", "Plain").map(|plain| {
                    page_a.tool(
                        58,
                        &PageToolRequest::Locate {
                            at: at(&third, &plain),
                            scroll: false,
                            submit: true,
                        },
                    )
                });
                settle(0.5);
                matches!(moved, Ok(PageToolAnswer::Acted { .. }))
                    && titled
                    && refused(&typed)
                    && unsupported(&sent)
                    && unsupported(&proposed)
                    && unsupported(&plain_acted)
                    && unsupported(&plain_proposed)
                    && page_a.title() != "plain"
            }
            _ => false,
        };
        report.verdict(
            "⑨ a form sent elsewhere — by its own handler or before the act — refuses the submit; a submit control's submit, and a plain button's, is not supported and nothing is clicked",
            typed.as_ref().is_some_and(refused) && retargeted,
            &format!("{typed:?}; said {}", page_a.said),
        );

        // ⑬ one submission per act: a submit control's click, and a field's submit.
        let _ = page_a.load(&format!("{origin}counted"));
        let counted = page_a
            .tool(48, &PageToolRequest::Read { outline: false })
            .unwrap_or(PageToolAnswer::Refused {
                why: String::from("no read"),
            });
        let once = match (
            element_of(&counted, "button", "Go"),
            element_of(&counted, "textbox", "Query"),
        ) {
            (Some(go), Some(query)) => {
                let clicked = page_a.tool(49, &click(at(&counted, &go)));
                let first = turn_until(5.0, || page_a.title() == "submits:1");
                let typed = page_a.tool(
                    50,
                    &PageToolRequest::Act {
                        at: at(&counted, &query),
                        action: "type",
                        text: Some("q".to_owned()),
                        submit: true,
                    },
                );
                let second = turn_until(5.0, || page_a.title() == "submits:2");
                settle(0.5);
                matches!(clicked, Ok(PageToolAnswer::Acted { .. }))
                    && first
                    && matches!(typed, Ok(PageToolAnswer::Acted { .. }))
                    && second
                    && page_a.title() == "submits:2"
            }
            _ => false,
        };
        report.verdict(
            "⑬ a submit control's click and a field's submit each send the form once",
            once,
            &format!("title {}; said {}", page_a.title(), page_a.said),
        );

        // ⑭ the shapes 0.5.0 does not establish.
        let _ = page_a.load(&format!("{origin}shapes"));
        let shapes = page_a
            .tool(52, &PageToolRequest::Read { outline: false })
            .unwrap_or(PageToolAnswer::Refused {
                why: String::from("no read"),
            });
        let mut shaped = Vec::new();
        for (ask, name, why) in [
            (53, "Under", "obscured"),
            (54, "Slotted", "not_supported"),
            (55, "Tilted", "not_supported"),
            (56, "Ghost", "not_visible"),
            (60, "Deep", "not_supported"),
            (65, "Lifted", "not_supported"),
        ] {
            let answer = element_of(&shapes, "button", name).map(|element| {
                page_a.tool(
                    ask,
                    &PageToolRequest::Locate {
                        at: at(&shapes, &element),
                        scroll: false,
                        submit: false,
                    },
                )
            });
            let held =
                matches!(&answer, Some(Ok(PageToolAnswer::Refused { why: said })) if said == why);
            shaped.push((name, held, format!("{answer:?}")));
        }
        // Codex's sixth review: a `calc()` translation is one component, a flat move.
        let slid = element_of(&shapes, "button", "Slid").map(|slid| {
            page_a.tool(
                64,
                &PageToolRequest::Locate {
                    at: at(&shapes, &slid),
                    scroll: false,
                    submit: false,
                },
            )
        });
        let slid_held = matches!(&slid, Some(Ok(PageToolAnswer::Located { .. })));
        shaped.push(("Slid", slid_held, format!("{slid:?}")));
        // Codex's fifth review, P1-a: the act checks its centre in the task that acts.
        let acted_under = element_of(&shapes, "button", "Under")
            .map(|under| page_a.tool(61, &click(at(&shapes, &under))));
        settle(0.5);
        let under_held = matches!(&acted_under, Some(Ok(PageToolAnswer::Refused { why })) if why == "obscured")
            && page_a.title() == "shapes";
        shaped.push(("Under, acted", under_held, format!("{acted_under:?}")));
        report.verdict(
            "⑭ an overlaid centre is obscured, at the read and at the act (nothing clicked); a slot, a rotated frame and a frame scaled or moved in depth are not supported; a frame moved by calc() is located; a transparent frame is not visible",
            shaped.iter().all(|(_, held, _)| *held),
            &format!("{shaped:?}"),
        );

        // ⑮ a text node cut before its whitespace is collapsed says so (Codex's fifth review, P2-e).
        let _ = page_a.load(&format!("{origin}spaces"));
        let spaces = page_a.tool(63, &PageToolRequest::Read { outline: false });
        // ⑯ labels found within a bound: a seventeenth said cut, the label around a field found.
        let _ = page_a.load(&format!("{origin}labels17"));
        let labelled = page_a.tool(66, &PageToolRequest::Read { outline: false });
        let labelled_held = matches!(
            &labelled,
            Ok(PageToolAnswer::Read {
                truncated: true,
                ..
            })
        ) && labelled
            .as_ref()
            .is_ok_and(|read| element_of(read, "textbox", "Wrapped").is_some());
        report.verdict(
            "⑯ a seventeenth label is said cut, and the label around a field is found",
            labelled_held,
            &format!("{labelled:?}"),
        );
        report.verdict(
            "⑮ a run of spaces past four times the bound is cut, and said cut",
            matches!(&spaces, Ok(PageToolAnswer::Read { truncated: true, text, .. })
                if !text.as_deref().unwrap_or_default().contains("lost")),
            &format!("{spaces:?}"),
        );

        // ⑩ a scaled, bordered frame; a clipped element.
        let _ = page_a.load(&format!("{origin}framed"));
        let framed = page_a
            .tool(35, &PageToolRequest::Read { outline: false })
            .unwrap_or(PageToolAnswer::Refused {
                why: String::from("no read"),
            });
        let inner = element_of(&framed, "button", "Inner").map(|inner| {
            page_a.tool(
                36,
                &PageToolRequest::Locate {
                    at: at(&framed, &inner),
                    scroll: false,
                    submit: false,
                },
            )
        });
        let hidden = element_of(&framed, "button", "Hidden").map(|hidden| {
            page_a.tool(
                37,
                &PageToolRequest::Locate {
                    at: at(&framed, &hidden),
                    scroll: false,
                    submit: false,
                },
            )
        });
        let shadowed = element_of(&framed, "button", "InShadow").map(|in_shadow| {
            page_a.tool(
                43,
                &PageToolRequest::Locate {
                    at: at(&framed, &in_shadow),
                    scroll: false,
                    submit: false,
                },
            )
        });
        let _ = page_a.load(&format!("{origin}full"));
        let full = page_a
            .tool(44, &PageToolRequest::Read { outline: false })
            .unwrap_or(PageToolAnswer::Refused {
                why: String::from("no read"),
            });
        let whole = element_of(&full, "button", "Full").map(|filling| {
            page_a.tool(
                45,
                &PageToolRequest::Locate {
                    at: at(&full, &filling),
                    scroll: false,
                    submit: false,
                },
            )
        });
        report.verdict(
            "⑫ a shadow host's clip hides its button (obscured); a viewport-filling button is located whole",
            matches!(&shadowed, Some(Ok(PageToolAnswer::Refused { why })) if why == "obscured")
                && matches!(&whole, Some(Ok(PageToolAnswer::Located { rect, viewport, .. }))
                    if rect[0] == 0.0 && rect[1] == 0.0 && rect[2] == viewport[0] && rect[3] == viewport[1]),
            &format!("{shadowed:?} / {whole:?}"),
        );
        report.verdict(
            "⑩ an element in a scaled, bordered frame is located where the top viewport shows it; a clipped one is obscured",
            matches!(&inner, Some(Ok(PageToolAnswer::Located { rect, .. }))
                if rect.iter().zip([115.0, 70.0, 50.0, 20.0]).all(|(got, want)| (got - want).abs() <= 1.0))
                && matches!(&hidden, Some(Ok(PageToolAnswer::Refused { why })) if why == "obscured"),
            &format!("{inner:?} / {hidden:?}"),
        );

        // ⑪ a title cut at a scalar boundary, and the space between inline runs.
        let _ = page_a.load(&format!("{origin}text"));
        let text = page_a.tool(38, &PageToolRequest::Read { outline: false });
        report.verdict(
            "⑪ a 199-letter title and an emoji read to the scalar, and 'Hello world' keeps its space",
            matches!(&text, Ok(PageToolAnswer::Read { title, text: Some(text), truncated: true, elements, .. })
                if title.chars().count() == 199 && text.contains("Hello world")
                    && elements.iter().any(|element| element.name == "Spaced")),
            &format!("{text:?}"),
        );

        // ⑧ an outline past the answer's budget.
        let _ = page_a.load(&format!("{origin}wide"));
        let wide = page_a.tool(23, &PageToolRequest::Read { outline: true });
        report.verdict(
            "⑧ an outline past the answer's budget is a marked prefix, not a failure",
            matches!(&wide, Ok(PageToolAnswer::Read { outline, elements, truncated: true, .. })
                if !outline.is_empty() && !elements.is_empty()),
            &match &wide {
                Ok(PageToolAnswer::Read {
                    outline, elements, ..
                }) => format!("{} lines, {} elements", outline.len(), elements.len()),
                other => format!("{other:?}"),
            },
        );

        page_a.close();
        page_b.close();
        settle(1.0);
        // The two stores are the bundle's own area's, removed with it by the run's clean-up.
        report.say(&format!(
            "stores {a} and {b} are left to the run's clean-up of the bundle's area"
        ));
    }
}

fn main() {
    #[cfg(target_os = "macos")]
    mac::run();
    #[cfg(not(target_os = "macos"))]
    println!("macos_browser_tools: nothing to run on this platform");
}
