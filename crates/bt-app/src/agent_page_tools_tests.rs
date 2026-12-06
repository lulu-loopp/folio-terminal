//! **Folio's own browser tools through the window's own roads** (0.5.0 T-05-BROWSER-TOOLS): the
//! checks at the moment of acting, a read's elements named and acted on, a proposal prepared into
//! its record and performed as it is, a named profile's pane — on a headless application whose
//! seats run no engine: each seat is given a test's engine that keeps the asks and says an
//! address, and its answers come back by the window's own road (`Runtime::agent_page_heard`).
//! What a real engine does with the script is the guest's probe and the Mac's bundle.

use std::cell::RefCell;
use std::rc::Rc;

use super::*;
use crate::agent_browsers::tests::{
    BOUNDS, browser_pane, callers_seat, operations, seated, the_caller_in_front,
};
use crate::headless::HeadlessApplication;
use crate::webhost::{ScriptedPage, WebOutcome, WebSeat};
use bt_persist::{BrowserProfileStateV1, BrowserProfileV1};
use bt_platform::JsonValue;
use bt_workbench::tool_face::BrowserOpened;

/// The person's profile `school Canvas`, `p3`, ready — with its two marks.
fn canvas_record(ask_before_acting: bool, social: bool) -> BrowserProfileV1 {
    BrowserProfileV1 {
        id: "p3".to_owned(),
        name: "school Canvas".to_owned(),
        made: 1_764_800_000,
        used: 0,
        ask_before_acting,
        social,
        state: BrowserProfileStateV1::Ready,
        store: None,
    }
}

/// The application's settings with `record` as its one named profile.
fn keep_profile(application: &mut HeadlessApplication, record: BrowserProfileV1) {
    let runtime = application.runtime();
    let mut settings = runtime.app.settings_store.loaded().clone();
    settings.browser.profiles = vec![record];
    settings.browser.minted = 3;
    assert!(runtime.app.settings_store.store(settings));
}

/// **The caller's own browser pane**, seated beside its pane — on a Blank, or on `p3` — with a
/// test's engine at `address`: the application, the caller, the pane's leaf, and the engine.
fn a_callers_pane(
    tag: &str,
    named: bool,
    address: &str,
) -> (
    HeadlessApplication,
    ToolCaller,
    LeafId,
    Rc<RefCell<ScriptedPage>>,
) {
    let (folio, caller) = the_caller_in_front(tag);
    let mut application = HeadlessApplication::of(folio);
    if named {
        keep_profile(&mut application, canvas_record(false, false));
    }
    let page = Rc::new(RefCell::new(ScriptedPage {
        address: Some(address.to_owned()),
        asked: Vec::new(),
    }));
    let leaf = {
        let mut runtime = application.runtime();
        let beside = callers_seat(&runtime, 0);
        let leaf = seated(&mut runtime, 0, beside, browser_pane(1), caller.opener());
        if named {
            let web_folder = runtime
                .app
                .profile_folders
                .web_folder()
                .expect("a web folder")
                .to_path_buf();
            let request = browser_profiles::agent_named_request(
                "p3",
                &web_folder,
                browser_profiles::ProfileKeeping::Folders,
                None,
                &caller.opener(),
            )
            .expect("a named request");
            let seat =
                WebSeat::shown_for_an_agent(BOUNDS, browser_pane(1), caller.opener(), request);
            runtime.window.web.insert(leaf, seat);
        }
        runtime
            .window
            .web
            .get_mut(&leaf)
            .expect("the seat")
            .script_the_page(Rc::clone(&page));
        leaf
    };
    (application, caller, leaf, page)
}

/// The script's request of the last ask, read, and its ask.
fn last_request(page: &Rc<RefCell<ScriptedPage>>) -> (u64, JsonValue) {
    let asked = page.borrow();
    let (ask, request) = asked.asked.last().expect("an ask").clone();
    (
        ask,
        JsonValue::parse(&request.expect("a script's request")).expect("JSON"),
    )
}

/// The engine answers `ask` with `json`, by the window's own road.
fn engine_says(application: &mut HeadlessApplication, leaf: LeafId, ask: u64, json: &str) {
    application.runtime().agent_page_heard(
        leaf,
        &WebOutcome::PageTool {
            ask,
            answer: Ok(json.to_owned()),
        },
    );
}

/// Every answer the tools have not taken.
fn answers(application: &mut HeadlessApplication) -> Vec<(OperationId, BrowserAnswer)> {
    application
        .folio
        .app
        .as_mut()
        .expect("the application")
        .page_tools
        .take_answers()
}

const ONE_BUTTON_READ: &str = r#"{"kind":"read","elements":[{"element":"e2","role":"button","name":"Post","value":null,"frame":"0","fingerprint":"0|button|button|Post"}],"text":"A page","truncated":false,"url":"https://news.example.org/","title":"News"}"#;

fn click_e2() -> PageAction {
    PageAction {
        read: "r1".to_owned(),
        element: "e2".to_owned(),
        action: bt_workbench::tool_face::browser_tools::ActKind::Click,
        text: None,
        submit: false,
    }
}

/// Read the caller's pane: the read's answer, the read named `r1`.
fn read_it(
    application: &mut HeadlessApplication,
    caller: &ToolCaller,
    leaf: LeafId,
    page: &Rc<RefCell<ScriptedPage>>,
    operation: OperationId,
) {
    application
        .folio
        .ask_agent_browser_page(
            caller,
            operation,
            browser_pane(1),
            BrowserPageCall::Read { outline: false },
        )
        .expect("asked");
    let (ask, request) = last_request(page);
    assert_eq!(
        request.field("kind").and_then(JsonValue::as_str),
        Some("read")
    );
    engine_says(application, leaf, ask, ONE_BUTTON_READ);
    let answered = answers(application);
    assert!(
        matches!(answered.as_slice(), [(held, BrowserAnswer::Read(read))]
            if *held == operation && read.read == "r1" && read.elements[0].name == "e2"),
        "{answered:?}"
    );
}

/// **A read names its elements and an act names one of them**: the script is asked with the
/// address the engine holds now and the element's fingerprint from the read, and its answer is
/// the act's.
#[test]
fn a_read_names_its_elements_and_an_act_reaches_the_one_named() {
    let (mut application, caller, leaf, page) =
        a_callers_pane("page-tools-read-act", false, "https://news.example.org/");
    let ops = operations(2);
    read_it(&mut application, &caller, leaf, &page, ops[0]);
    application
        .folio
        .ask_agent_browser_page(
            &caller,
            ops[1],
            browser_pane(1),
            BrowserPageCall::Act(click_e2()),
        )
        .expect("asked");
    let (ask, request) = last_request(&page);
    assert_eq!(
        request.field("kind").and_then(JsonValue::as_str),
        Some("act")
    );
    assert_eq!(
        request.field("href").and_then(JsonValue::as_str),
        Some("https://news.example.org/")
    );
    assert_eq!(
        request.field("fingerprint").and_then(JsonValue::as_str),
        Some("0|button|button|Post")
    );
    engine_says(
        &mut application,
        leaf,
        ask,
        r#"{"kind":"acted","url":"https://news.example.org/","title":""}"#,
    );
    assert!(matches!(
        answers(&mut application).as_slice(),
        [(held, BrowserAnswer::Acted { .. })] if *held == ops[1]
    ));
}

/// RED (plant P1) — **the social site is checked on the page's site at the moment of acting**: a
/// redirect between the read and the act to a site on the person's list refuses the act on a
/// named profile — nothing is asked of the page — whatever the profile's own marks; on a Blank the
/// same act goes on (BMI §6).
///
/// MUTATION: drop the site check from `ask_agent_browser_page`.
#[test]
fn a_redirect_to_a_listed_social_site_between_read_and_act_is_refused() {
    for named in [true, false] {
        let (mut application, caller, leaf, page) =
            a_callers_pane("page-tools-social", named, "https://news.example.org/");
        let ops = operations(2);
        read_it(&mut application, &caller, leaf, &page, ops[0]);
        page.borrow_mut().address = Some("https://www.weibo.com/home".to_owned());
        let asks = page.borrow().asked.len();
        let acted = application.folio.ask_agent_browser_page(
            &caller,
            ops[1],
            browser_pane(1),
            BrowserPageCall::Act(click_e2()),
        );
        if named {
            assert_eq!(
                acted.map_err(|refused| refused.refusal),
                Err(CallRefusal::SocialSite)
            );
            assert_eq!(page.borrow().asked.len(), asks, "nothing asked of the page");
        } else {
            assert!(acted.is_ok(), "a Blank is not checked");
            assert_eq!(page.borrow().asked.len(), asks + 1);
        }
    }
}

/// **A profile marked between the read and the act refuses it** — the marks read at the act, as
/// they stand then.
#[test]
fn a_mark_set_between_the_read_and_the_act_refuses_it() {
    let (mut application, caller, leaf, page) =
        a_callers_pane("page-tools-marked", true, "https://news.example.org/");
    let ops = operations(2);
    read_it(&mut application, &caller, leaf, &page, ops[0]);
    keep_profile(&mut application, canvas_record(true, false));
    assert_eq!(
        application
            .folio
            .ask_agent_browser_page(
                &caller,
                ops[1],
                browser_pane(1),
                BrowserPageCall::Act(click_e2())
            )
            .map_err(|refused| refused.refusal),
        Err(CallRefusal::AskBeforeActing)
    );
}

/// **Another document since the read refuses the act**, and an element the read did not name is
/// no element.
#[test]
fn another_document_since_the_read_refuses_the_act() {
    let (mut application, caller, leaf, page) =
        a_callers_pane("page-tools-document", false, "https://news.example.org/");
    let ops = operations(3);
    read_it(&mut application, &caller, leaf, &page, ops[0]);
    let mut stranger = click_e2();
    stranger.element = "e9".to_owned();
    assert_eq!(
        application
            .folio
            .ask_agent_browser_page(
                &caller,
                ops[1],
                browser_pane(1),
                BrowserPageCall::Act(stranger)
            )
            .map_err(|refused| refused.refusal),
        Err(CallRefusal::NoSuchElement)
    );
    let _ = application
        .runtime()
        .window
        .web
        .get_mut(&leaf)
        .expect("the seat")
        .heard(&bt_platform::WebEvent::NavigationCompleted {
            uri: "https://news.example.org/next".to_owned(),
            success: true,
            status: 0,
            http_status: Some(200),
        });
    assert_eq!(
        application
            .folio
            .ask_agent_browser_page(
                &caller,
                ops[2],
                browser_pane(1),
                BrowserPageCall::Act(click_e2())
            )
            .map_err(|refused| refused.refusal),
        Err(CallRefusal::PageChanged)
    );
}

/// The proposal prepared on the caller's pane: located, pictured, its record and its picture.
fn prepare(
    application: &mut HeadlessApplication,
    caller: &ToolCaller,
    leaf: LeafId,
    page: &Rc<RefCell<ScriptedPage>>,
    operation: OperationId,
) -> ProposalRecord {
    application
        .folio
        .ask_agent_browser_page(
            caller,
            operation,
            browser_pane(1),
            BrowserPageCall::Prepare(click_e2()),
        )
        .expect("asked");
    let (ask, request) = last_request(page);
    assert_eq!(
        request.field("kind").and_then(JsonValue::as_str),
        Some("locate")
    );
    engine_says(
        application,
        leaf,
        ask,
        r#"{"kind":"located","role":"button","name":"Post","rect":[100,50,40,20],"viewport":[400,200],"url":"https://news.example.org/","title":""}"#,
    );
    let (picture, none) = page
        .borrow()
        .asked
        .last()
        .expect("the picture's ask")
        .clone();
    assert_eq!(none, None, "a picture is asked next");
    application.runtime().agent_page_heard(
        leaf,
        &WebOutcome::PagePicture {
            ask: picture,
            bytes: Some(b"\x89PNG\r\n\x1a\npng".to_vec()),
        },
    );
    let answered = answers(application);
    let [(held, BrowserAnswer::Prepared(record))] = answered.as_slice() else {
        panic!("prepared: {answered:?}");
    };
    assert_eq!(*held, operation);
    let app = application.folio.app.as_ref().expect("the application");
    let kept = app
        .page_tools
        .proposal_picture(operation)
        .expect("its picture");
    assert_eq!(kept.element, [0.25, 0.25, 0.1, 0.1]);
    assert_eq!(
        record.picture,
        bt_winres::digest::hex(&bt_winres::digest::sha256(&kept.png))
    );
    assert_eq!(kept.digest, record.picture);
    record.clone()
}

/// **What the card showed is what runs**: the record performed reaches the page with the
/// record's own address, element and fingerprint, and its answer is `Performed`.
#[test]
fn a_proposal_performs_the_record_its_card_showed() {
    let (mut application, caller, leaf, page) =
        a_callers_pane("page-tools-perform", true, "https://news.example.org/");
    let ops = operations(3);
    read_it(&mut application, &caller, leaf, &page, ops[0]);
    let record = prepare(&mut application, &caller, leaf, &page, ops[1]);
    assert_eq!(
        record.profile.as_ref().map(|id| id.id().to_owned()),
        Some("p3".to_owned())
    );
    application
        .folio
        .ask_agent_browser_page(
            &caller,
            ops[2],
            browser_pane(1),
            BrowserPageCall::Perform(Box::new(record.clone())),
        )
        .expect("asked");
    let (ask, request) = last_request(&page);
    assert_eq!(
        request.field("href").and_then(JsonValue::as_str),
        Some(record.address.as_str())
    );
    assert_eq!(
        request.field("fingerprint").and_then(JsonValue::as_str),
        Some(record.fingerprint.as_str())
    );
    engine_says(
        &mut application,
        leaf,
        ask,
        r#"{"kind":"acted","url":"https://news.example.org/","title":""}"#,
    );
    assert!(matches!(
        answers(&mut application).as_slice(),
        [(held, BrowserAnswer::Performed { .. })] if *held == ops[2]
    ));
}

/// RED (plant P3, mine) — **a page that changed since the card refuses the proposal**: another
/// document, another address, or — the page's own word in the task that acts — another element,
/// and nothing is done.
///
/// MUTATION: drop the record's comparison with the page in `ask_agent_browser_page`'s `Perform`.
#[test]
fn a_page_changed_after_the_card_refuses_the_proposal() {
    let (mut application, caller, leaf, page) =
        a_callers_pane("page-tools-changed", true, "https://news.example.org/");
    let ops = operations(5);
    read_it(&mut application, &caller, leaf, &page, ops[0]);
    let record = prepare(&mut application, &caller, leaf, &page, ops[1]);
    // Another address.
    page.borrow_mut().address = Some("https://news.example.org/other".to_owned());
    let asks = page.borrow().asked.len();
    assert_eq!(
        application
            .folio
            .ask_agent_browser_page(
                &caller,
                ops[2],
                browser_pane(1),
                BrowserPageCall::Perform(Box::new(record.clone()))
            )
            .map_err(|refused| refused.refusal),
        Err(CallRefusal::PageChanged)
    );
    assert_eq!(page.borrow().asked.len(), asks, "nothing asked of the page");
    // Another document at the same address.
    page.borrow_mut().address = Some(record.address.clone());
    let _ = application
        .runtime()
        .window
        .web
        .get_mut(&leaf)
        .expect("the seat")
        .heard(&bt_platform::WebEvent::NavigationCompleted {
            uri: record.address.clone(),
            success: true,
            status: 0,
            http_status: Some(200),
        });
    assert_eq!(
        application
            .folio
            .ask_agent_browser_page(
                &caller,
                ops[3],
                browser_pane(1),
                BrowserPageCall::Perform(Box::new(record.clone()))
            )
            .map_err(|refused| refused.refusal),
        Err(CallRefusal::PageChanged)
    );
    assert_eq!(page.borrow().asked.len(), asks, "nothing asked of the page");
    // The same document, and the page's own word that the element changed.
    let mut current = record.clone();
    current.document = application
        .runtime()
        .window
        .web
        .get(&leaf)
        .expect("the seat")
        .document_stamp();
    application
        .folio
        .ask_agent_browser_page(
            &caller,
            ops[4],
            browser_pane(1),
            BrowserPageCall::Perform(Box::new(current)),
        )
        .expect("asked");
    let (ask, _) = last_request(&page);
    engine_says(
        &mut application,
        leaf,
        ask,
        r#"{"kind":"refused","why":"page_changed","url":"u","title":""}"#,
    );
    assert!(matches!(
        answers(&mut application).as_slice(),
        [(held, BrowserAnswer::Refused(refused))]
            if *held == ops[4] && refused.refusal == CallRefusal::PageChanged
    ));
}

/// **A pane out of sight is pictured by nothing**: a screenshot and a proposal are refused
/// `pane_not_shown` — a hidden WebView2 never answers a picture — and a read still runs.
#[test]
fn a_pane_out_of_sight_is_refused_a_picture() {
    let (mut application, caller, leaf, page) =
        a_callers_pane("page-tools-hidden", false, "https://news.example.org/");
    let ops = operations(3);
    read_it(&mut application, &caller, leaf, &page, ops[0]);
    application
        .runtime()
        .window
        .web
        .get_mut(&leaf)
        .expect("the seat")
        .put_out_of_sight();
    for (operation, call) in [
        (ops[1], BrowserPageCall::Screenshot),
        (ops[2], BrowserPageCall::Prepare(click_e2())),
    ] {
        assert_eq!(
            application
                .folio
                .ask_agent_browser_page(&caller, operation, browser_pane(1), call)
                .map_err(|refused| refused.refusal),
            Err(CallRefusal::PaneNotShown)
        );
    }
}

/// RED (plant P2) — **a named profile's pane has no endpoint, by any road**: its request asks
/// none, its seat tells none even to its opener, and it is ready when its first page lands —
/// answered with no endpoint.
///
/// MUTATION: build the named request through `EnvironmentRequest::blank(.., true)`.
#[test]
fn a_named_profile_opens_with_no_endpoint_in_any_reply() {
    let (mut application, caller, leaf, _) =
        a_callers_pane("page-tools-named-open", true, "about:blank");
    let operation = operations(1)[0];
    {
        let runtime = application.runtime();
        let web = runtime.window.web.get(&leaf).expect("the seat");
        assert_eq!(
            web.pane_profile(),
            browser_profiles::PaneProfile::Named("p3".to_owned())
        );
        assert!(!web.asks_an_endpoint());
        assert!(web.endpoint_for(&caller.opener()).is_none());
    }
    application
        .folio
        .app
        .as_mut()
        .expect("the application")
        .agent_browsers
        .wait(operation, browser_pane(1));
    application
        .runtime()
        .apply_web_outcomes(
            leaf,
            vec![WebOutcome::Loaded {
                uri: "about:blank".to_owned(),
                arrived: true,
            }],
        )
        .expect("applied");
    let answered = application
        .folio
        .app
        .as_mut()
        .expect("the application")
        .agent_browsers
        .take_answers();
    assert_eq!(
        answered,
        [(
            operation,
            BrowserOpened::Ready {
                pane: browser_pane(1),
                endpoint: None
            }
        )]
    );
    let listed = application
        .folio
        .agent_browser_panes(&caller)
        .expect("the caller's tab");
    assert!(
        listed.iter().all(|facts| facts.endpoint.is_none()),
        "{listed:?}"
    );
}

/// **A named pane whose opener's run ended stays on its profile, the person's now** (ruling 5 on
/// ticket 25's §1): its opener goes and no tool reaches it; it is not moved to a Blank.
#[test]
fn a_named_pane_whose_run_ended_stays_on_its_profile() {
    let (mut application, caller, leaf, _) = a_callers_pane(
        "page-tools-named-release",
        true,
        "https://news.example.org/",
    );
    application
        .runtime()
        .release_an_agent_browser(leaf)
        .expect("released");
    {
        let runtime = application.runtime();
        let web = runtime.window.web.get(&leaf).expect("the pane stays");
        assert_eq!(
            web.pane_profile(),
            browser_profiles::PaneProfile::Named("p3".to_owned())
        );
        assert!(web.opener().is_none());
    }
    assert_eq!(
        application
            .folio
            .agent_browser_profile(&caller, browser_pane(1))
            .err(),
        Some(CallRefusal::NotYours)
    );
}

/// **A pane that closes answers what waited on it**, and is told to the grant door.
#[test]
fn a_pane_that_closes_answers_what_waited_on_it() {
    let (mut application, caller, leaf, page) =
        a_callers_pane("page-tools-closed", false, "https://news.example.org/");
    let ops = operations(2);
    read_it(&mut application, &caller, leaf, &page, ops[0]);
    application
        .folio
        .ask_agent_browser_page(
            &caller,
            ops[1],
            browser_pane(1),
            BrowserPageCall::Read { outline: true },
        )
        .expect("asked");
    application.folio.settle_agent_page_tools();
    application.runtime().window.web.remove(&leaf);
    application.folio.settle_agent_page_tools();
    assert!(matches!(
        answers(&mut application).as_slice(),
        [(held, BrowserAnswer::Failed { detail })] if *held == ops[1] && detail == PANE_CLOSED
    ));
    let app = application.folio.app.as_mut().expect("the application");
    assert_eq!(app.page_tools.take_closed_panes(), [browser_pane(1)]);
}

/// **A navigation is an http or https address, answered when it loads or when the gate refuses
/// it**, and one replaced by another is answered `superseded`.
#[test]
fn a_navigation_is_an_address_answered_when_it_loads_or_is_refused() {
    let (mut application, caller, leaf, _) =
        a_callers_pane("page-tools-navigate", false, "https://news.example.org/");
    let ops = operations(4);
    assert_eq!(
        application
            .folio
            .ask_agent_browser_page(
                &caller,
                ops[0],
                browser_pane(1),
                BrowserPageCall::Navigate {
                    url: "file:///C:/Windows/win.ini".to_owned()
                }
            )
            .map_err(|refused| refused.refusal),
        Err(CallRefusal::NotAnAddress)
    );
    for operation in [ops[1], ops[2]] {
        application
            .folio
            .ask_agent_browser_page(
                &caller,
                operation,
                browser_pane(1),
                BrowserPageCall::Navigate {
                    url: "https://example.org/".to_owned(),
                },
            )
            .expect("asked");
    }
    application.runtime().agent_page_heard(
        leaf,
        &WebOutcome::Loaded {
            uri: "https://example.org/".to_owned(),
            arrived: true,
        },
    );
    let answered = answers(&mut application);
    assert!(
        matches!(
            answered.as_slice(),
            [
                (first, BrowserAnswer::Refused(refused)),
                (second, BrowserAnswer::Navigated { url, .. })
            ] if *first == ops[1] && refused.refusal == CallRefusal::Superseded
                && *second == ops[2] && url == "https://example.org/"
        ),
        "{answered:?}"
    );
    application
        .folio
        .ask_agent_browser_page(
            &caller,
            ops[3],
            browser_pane(1),
            BrowserPageCall::Navigate {
                url: "https://example.org/x".to_owned(),
            },
        )
        .expect("asked");
    application.runtime().agent_page_heard(
        leaf,
        &WebOutcome::Refused("https://example.org/x".to_owned()),
    );
    assert!(matches!(
        answers(&mut application).as_slice(),
        [(held, BrowserAnswer::Refused(refused))]
            if *held == ops[3] && refused.refusal == CallRefusal::NavigationRefused
    ));
}
