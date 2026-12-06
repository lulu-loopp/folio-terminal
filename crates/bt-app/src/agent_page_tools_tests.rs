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
        ..ScriptedPage::default()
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
        let seat = runtime.window.web.get_mut(&leaf).expect("the seat");
        seat.script_the_page(Rc::clone(&page));
        // The pane is at its page: the open that made it was answered.
        seat.its_open_answered();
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

const ONE_BUTTON_READ: &str = r#"{"kind":"read","read":"t1","elements":[{"element":"e2","role":"button","name":"Post","value":null,"frame":"0","fingerprint":"0|button|button|Post"}],"text":"A page","truncated":false,"url":"https://news.example.org/","title":"News"}"#;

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

/// **A read names its elements and an act names one of them**: the script is asked for the node
/// its read kept — the read's token, the element's name and its fingerprint, and no address of the
/// moment: the script holds the read's own — and its answer is the act's.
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
        request.field("read").and_then(JsonValue::as_str),
        Some("t1")
    );
    assert_eq!(
        request.field("element").and_then(JsonValue::as_str),
        Some("e2")
    );
    assert_eq!(request.field("href"), None);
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
            issued: None,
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

/// **A picture the engine could have taken**: a PNG of `width` × `height` pixels, one colour.
fn a_png(width: u32, height: u32) -> Vec<u8> {
    let mut png = Vec::new();
    image::RgbaImage::from_pixel(width, height, image::Rgba([40, 80, 120, 255]))
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .expect("a PNG");
    png
}

/// **The shrinker's answer for `operation`'s picture**, as the window's turn hands it over: the
/// picture decoded into the box the card draws it in, by the proposals' own decode.
fn decoded(application: &mut HeadlessApplication, operation: OperationId, png: &[u8]) {
    let controller_now = application
        .runtime()
        .window
        .web
        .values()
        .next()
        .map(crate::webhost::WebSeat::controller_stamp);
    let size = image::ImageReader::new(std::io::Cursor::new(png))
        .with_guessed_format()
        .expect("a picture")
        .into_dimensions()
        .ok();
    let picture = size
        .and_then(proposal_picture_cell)
        .and_then(|cell| crate::web_thumb::shrink_proposal(png, Some(cell)))
        .map(|(rgba, width_px, height_px)| crate::web_thumb::Picture {
            key: format!("proposal-picture:{}", operation.get()),
            rgba: rgba.into(),
            width_px,
            height_px,
        });
    application
        .folio
        .app
        .as_mut()
        .expect("the application")
        .page_tools
        .picture_decoded(operation.get(), picture, controller_now);
}

/// **A proposal on the caller's pane, up to its picture's decode**: the element located —
/// scrolled into view and kept under `pin` at `rect` in a viewport of `viewport` — the page
/// pictured as `png`, and the element asked again, unscrolled, answered at `again`.
fn prepare_up_to_the_decode(
    application: &mut HeadlessApplication,
    (caller, leaf, page): (&ToolCaller, LeafId, &Rc<RefCell<ScriptedPage>>),
    operation: OperationId,
    (pin, rect, viewport): (&str, [f64; 4], [f64; 2]),
    png: &[u8],
    again: [f64; 4],
) {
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
    assert_eq!(
        request.field("read").and_then(JsonValue::as_str),
        Some("t1")
    );
    assert_eq!(request.field("scroll"), Some(&JsonValue::Bool(true)));
    let located = |rect: [f64; 4]| {
        format!(
            r#"{{"kind":"located","pin":"{pin}","role":"button","name":"Post","rect":[{},{},{},{}],"viewport":[{},{}],"url":"https://news.example.org/","title":""}}"#,
            rect[0], rect[1], rect[2], rect[3], viewport[0], viewport[1]
        )
    };
    engine_says(application, leaf, ask, &located(rect));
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
            bytes: Some(png.to_vec()),
        },
    );
    let (verify, request) = last_request(page);
    assert_eq!(request.field("pin").and_then(JsonValue::as_str), Some(pin));
    assert_eq!(request.field("scroll"), Some(&JsonValue::Bool(false)));
    engine_says(application, leaf, verify, &located(again));
}

/// **The proposal prepared on the caller's pane**: located, pictured, found again where it was,
/// its picture decoded — and only then its record answered, its picture kept under its call.
fn prepare(
    application: &mut HeadlessApplication,
    (caller, leaf, page): (&ToolCaller, LeafId, &Rc<RefCell<ScriptedPage>>),
    operation: OperationId,
    (pin, rect, viewport): (&str, [f64; 4], [f64; 2]),
    png: &[u8],
) -> ProposalRecord {
    prepare_up_to_the_decode(
        application,
        (caller, leaf, page),
        operation,
        (pin, rect, viewport),
        png,
        rect,
    );
    assert!(
        answers(application).is_empty(),
        "no record is answered — no card raised — before its picture is decoded"
    );
    decoded(application, operation, png);
    let answered = answers(application);
    let [(held, BrowserAnswer::Prepared(record))] = answered.as_slice() else {
        panic!("prepared: {answered:?}");
    };
    assert_eq!(*held, operation);
    assert_eq!(record.pin, pin);
    let app = application.folio.app.as_ref().expect("the application");
    let kept = app
        .page_tools
        .proposal_picture(operation)
        .expect("its picture");
    assert_eq!(
        kept.element,
        [
            rect[0] / viewport[0],
            rect[1] / viewport[1],
            rect[2] / viewport[0],
            rect[3] / viewport[1]
        ]
    );
    assert_eq!(
        record.picture,
        bt_winres::digest::hex(&bt_winres::digest::sha256(&kept.png))
    );
    assert!(kept.decoded.is_some(), "its picture is ready to be drawn");
    record.clone()
}

/// The ordinary proposal: a 960 × 640 viewport, the element at (240, 160).
const ORDINARY: (&str, [f64; 4], [f64; 2]) = ("p1", [240.0, 160.0, 96.0, 32.0], [960.0, 640.0]);

/// **What the card showed is what runs**: the record performed reaches the page as the node the
/// proposal kept — its own token — and its answer is `Performed`.
#[test]
fn a_proposal_performs_the_record_its_card_showed() {
    let (mut application, caller, leaf, page) =
        a_callers_pane("page-tools-perform", true, "https://news.example.org/");
    let ops = operations(3);
    read_it(&mut application, &caller, leaf, &page, ops[0]);
    let record = prepare(
        &mut application,
        (&caller, leaf, &page),
        ops[1],
        ORDINARY,
        &a_png(960, 640),
    );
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
        request.field("pin").and_then(JsonValue::as_str),
        Some(record.pin.as_str())
    );
    assert_eq!(
        request.field("read"),
        None,
        "the kept node, not a read's number"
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
/// document refuses it before the page is asked; the page's own word in the task that acts — the
/// kept node gone, the read's address left, the same address loaded again — refuses it too, and
/// nothing is done.
///
/// MUTATION: drop the record's comparison with the page in `ask_agent_browser_page`'s `Perform`.
#[test]
fn a_page_changed_after_the_card_refuses_the_proposal() {
    let (mut application, caller, leaf, page) =
        a_callers_pane("page-tools-changed", true, "https://news.example.org/");
    let ops = operations(4);
    read_it(&mut application, &caller, leaf, &page, ops[0]);
    let record = prepare(
        &mut application,
        (&caller, leaf, &page),
        ops[1],
        ORDINARY,
        &a_png(960, 640),
    );
    // Another document.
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
            issued: None,
            http_status: Some(200),
        });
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
    // The same document, and the page's own word that the kept node is not what it was.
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
            ops[3],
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
            if *held == ops[3] && refused.refusal == CallRefusal::PageChanged
                && refused.detail == PROPOSAL_PAGE_CHANGED
    ));
}

/// RED (plant P7) — **an ordinary viewport's proposal is shown, and nothing is asked before it
/// is** (the rework of Codex's review, P1-3): a 960 × 640 viewport — past a card thumbnail's
/// 263 × 320 budget once fitted to the card — and a narrow pane's are decoded by the proposals'
/// own budget and their records answered; a picture that will not decode answers no record and
/// raises no card.
///
/// MUTATION: decode a proposal's picture under the card thumbnails' budget — `shrink_proposal`
/// calling `shrink`.
#[test]
fn an_ordinary_and_a_narrow_viewport_are_shown_and_an_undecodable_picture_raises_no_card() {
    for (tag, png, viewport) in [
        ("page-tools-ordinary", a_png(960, 640), [960.0, 640.0]),
        ("page-tools-narrow", a_png(300, 900), [300.0, 900.0]),
    ] {
        let (mut application, caller, leaf, page) =
            a_callers_pane(tag, false, "https://news.example.org/");
        let ops = operations(2);
        read_it(&mut application, &caller, leaf, &page, ops[0]);
        let _ = prepare(
            &mut application,
            (&caller, leaf, &page),
            ops[1],
            ("p1", [10.0, 20.0, 30.0, 40.0], viewport),
            &png,
        );
    }
    let (mut application, caller, leaf, page) =
        a_callers_pane("page-tools-undecodable", false, "https://news.example.org/");
    let ops = operations(3);
    read_it(&mut application, &caller, leaf, &page, ops[0]);
    // A whole header, and data a decoder cannot read: its size is known, its pixels are not.
    let mut broken = a_png(960, 640);
    let middle = broken.len() / 2;
    for byte in &mut broken[middle..middle + 16] {
        *byte ^= 0xff;
    }
    prepare_up_to_the_decode(
        &mut application,
        (&caller, leaf, &page),
        ops[1],
        ORDINARY,
        &broken,
        ORDINARY.1,
    );
    assert!(answers(&mut application).is_empty());
    decoded(&mut application, ops[1], &broken);
    assert!(matches!(
        answers(&mut application).as_slice(),
        [(held, BrowserAnswer::Failed { detail })] if *held == ops[1] && detail == PICTURE_UNSHOWN
    ));
    let app = application.folio.app.as_ref().expect("the application");
    assert!(app.page_tools.proposal_picture(ops[1]).is_none());
    // No PNG at all: no record, at once.
    prepare_up_to_the_decode(
        &mut application,
        (&caller, leaf, &page),
        ops[2],
        ORDINARY,
        b"\x89PNG\r\n\x1a\npng",
        ORDINARY.1,
    );
    assert!(matches!(
        answers(&mut application).as_slice(),
        [(held, BrowserAnswer::Failed { detail })] if *held == ops[2] && detail == PICTURE_UNSHOWN
    ));
}

/// **Each proposal's card draws its own picture and its own outline** (the rework of Codex's
/// review, P1-4): a second proposal prepared while the first's record waits on its card, of the
/// same page — the same pixels, the same digest — for another element; each card's picture is
/// found by its own call and outlines its own element.
#[test]
fn two_proposals_of_the_same_pixels_each_outline_their_own_element() {
    let (mut application, caller, leaf, page) = a_callers_pane(
        "page-tools-two-proposals",
        false,
        "https://news.example.org/",
    );
    let ops = operations(3);
    read_it(&mut application, &caller, leaf, &page, ops[0]);
    let png = a_png(960, 640);
    let first = prepare(
        &mut application,
        (&caller, leaf, &page),
        ops[1],
        ORDINARY,
        &png,
    );
    let second = prepare(
        &mut application,
        (&caller, leaf, &page),
        ops[2],
        ("p2", [480.0, 320.0, 96.0, 32.0], [960.0, 640.0]),
        &png,
    );
    assert_eq!(first.picture, second.picture, "the same pixels");
    let app = application.folio.app.as_ref().expect("the application");
    let shown = |operation: OperationId, digest: &str| {
        app.page_tools
            .proposal_picture_of(&operation.to_string(), digest)
            .map(|picture| picture.element)
    };
    assert_eq!(shown(ops[1], &first.picture), Some([0.25, 0.25, 0.1, 0.05]));
    assert_eq!(shown(ops[2], &second.picture), Some([0.5, 0.5, 0.1, 0.05]));
    assert_eq!(shown(ops[0], &first.picture), None, "no other call's");
}

/// **The element must be where the picture shows it** (the rework of Codex's review, P1-4): asked
/// again after the picture, unscrolled, somewhere else — the page moved under it — and no card is
/// raised.
#[test]
fn an_element_that_moved_while_the_picture_was_taken_raises_no_card() {
    let (mut application, caller, leaf, page) =
        a_callers_pane("page-tools-moved", false, "https://news.example.org/");
    let ops = operations(2);
    read_it(&mut application, &caller, leaf, &page, ops[0]);
    prepare_up_to_the_decode(
        &mut application,
        (&caller, leaf, &page),
        ops[1],
        ORDINARY,
        &a_png(960, 640),
        [240.0, 200.0, 96.0, 32.0],
    );
    assert!(matches!(
        answers(&mut application).as_slice(),
        [(held, BrowserAnswer::Refused(refused))]
            if *held == ops[1] && refused.refusal == CallRefusal::PageChanged
                && refused.detail == PROPOSAL_MOVED
    ));
    let app = application.folio.app.as_ref().expect("the application");
    assert!(app.page_tools.proposal_picture(ops[1]).is_none());
}

/// **A pane out of sight is pictured by nothing**: a screenshot and a proposal are refused
/// `pane_not_shown` when asked — a hidden WebView2 never answers a picture — and a read still
/// runs; a proposal whose pane went out of sight after its element was found is refused when its
/// picture would be asked (the rework of Codex's review, P2-c); and a picture asked while the pane
/// was on the glass, the pane hidden before the engine answered, is refused at the tools' turn
/// rather than waited on for ever.
#[test]
fn a_pane_out_of_sight_is_refused_a_picture() {
    let (mut application, caller, leaf, page) =
        a_callers_pane("page-tools-hidden", false, "https://news.example.org/");
    let ops = operations(6);
    read_it(&mut application, &caller, leaf, &page, ops[0]);
    let hide = |application: &mut HeadlessApplication| {
        application
            .runtime()
            .window
            .web
            .get_mut(&leaf)
            .expect("the seat")
            .put_out_of_sight();
    };
    // Asked on the glass; hidden while it waits.
    application.folio.settle_agent_page_tools();
    application
        .folio
        .ask_agent_browser_page(
            &caller,
            ops[1],
            browser_pane(1),
            BrowserPageCall::Screenshot,
        )
        .expect("asked on the glass");
    // Found on the glass; hidden before its picture is asked.
    application
        .folio
        .ask_agent_browser_page(
            &caller,
            ops[2],
            browser_pane(1),
            BrowserPageCall::Prepare(click_e2()),
        )
        .expect("asked on the glass");
    let (locate, _) = last_request(&page);
    hide(&mut application);
    let asks = page.borrow().asked.len();
    engine_says(
        &mut application,
        leaf,
        locate,
        r#"{"kind":"located","pin":"p1","role":"button","name":"Post","rect":[1,2,3,4],"viewport":[960,640],"url":"u","title":""}"#,
    );
    assert_eq!(
        page.borrow().asked.len(),
        asks,
        "no picture asked of a hidden page"
    );
    application.folio.settle_agent_page_tools();
    let answered = answers(&mut application);
    for operation in [ops[1], ops[2]] {
        assert!(
            answered.iter().any(|(held, answer)| *held == operation
                && matches!(answer, BrowserAnswer::Refused(refused)
                    if refused.refusal == CallRefusal::PaneNotShown)),
            "{operation}: {answered:?}"
        );
    }
    // Asked out of sight.
    for (operation, call) in [
        (ops[3], BrowserPageCall::Screenshot),
        (ops[4], BrowserPageCall::Prepare(click_e2())),
    ] {
        assert_eq!(
            application
                .folio
                .ask_agent_browser_page(&caller, operation, browser_pane(1), call)
                .map_err(|refused| refused.refusal),
            Err(CallRefusal::PaneNotShown)
        );
    }
    application
        .folio
        .ask_agent_browser_page(
            &caller,
            ops[5],
            browser_pane(1),
            BrowserPageCall::Read { outline: false },
        )
        .expect("a read runs out of sight");
}

/// **What waits on a pane whose controller changed is answered** (the rework of Codex's review,
/// P2-c): the old controller will answer nothing it was asked, so the tools' turn answers it.
#[test]
fn a_pane_that_moved_to_another_controller_answers_what_waited_on_it() {
    let (mut application, caller, leaf, page) =
        a_callers_pane("page-tools-controller", false, "https://news.example.org/");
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
    application
        .runtime()
        .window
        .web
        .get_mut(&leaf)
        .expect("the seat")
        .leave_its_controller();
    application.folio.settle_agent_page_tools();
    assert!(matches!(
        answers(&mut application).as_slice(),
        [(held, BrowserAnswer::Failed { detail })]
            if *held == ops[1] && detail == PAGE_ENGINE_CHANGED
    ));
}

// RED (plant P2) — **a named profile's pane has no endpoint, by any road**: its request asks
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
        .apply_web_outcomes(leaf, vec![WebOutcome::Opened { arrived: true }])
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

/// **An endpoint-free open whose first page did not arrive fails, its pane closed** (the rework
/// of Codex's review, P2-d): a load cancelled or refused is no page to hand over.
#[test]
fn an_endpoint_free_open_whose_first_page_did_not_arrive_fails() {
    let (mut application, _caller, leaf, _) =
        a_callers_pane("page-tools-named-open-failed", true, "about:blank");
    let operation = operations(1)[0];
    application
        .folio
        .app
        .as_mut()
        .expect("the application")
        .agent_browsers
        .wait(operation, browser_pane(1));
    application
        .runtime()
        .apply_web_outcomes(leaf, vec![WebOutcome::Opened { arrived: false }])
        .expect("applied");
    let answered = application
        .folio
        .app
        .as_mut()
        .expect("the application")
        .agent_browsers
        .take_answers();
    assert!(
        matches!(answered.as_slice(), [(held, BrowserOpened::Failed { detail })]
            if *held == operation && detail == PAGE_DID_NOT_LOAD),
        "{answered:?}"
    );
}

/// **A named pane whose opener's run ended stays on its profile, the person's now** (ruling 5 on
/// ticket 25's §1): its opener goes and no tool reaches it; it is not moved to a Blank; what its
/// agent still waited on is answered, and the pane is told to the grant door — whose Allows for
/// it and whose record of having opened it go, so no revoke closes the person's pane (the rework
/// of Codex's review, P2-b).
#[test]
fn a_named_pane_whose_run_ended_stays_on_its_profile() {
    let (mut application, caller, leaf, page) = a_callers_pane(
        "page-tools-named-release",
        true,
        "https://news.example.org/",
    );
    let ops = operations(2);
    // No turn has seen the pane as the agent's before it is handed over (Codex's second review,
    // P2-b): the door is told at the handoff itself.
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
    application.folio.settle_agent_page_tools();
    assert!(matches!(
        answers(&mut application).as_slice(),
        [(held, BrowserAnswer::Failed { detail })] if *held == ops[1] && detail == PANE_HANDED_OVER
    ));
    let app = application.folio.app.as_mut().expect("the application");
    assert_eq!(
        app.page_tools.take_closed_panes(),
        [browser_pane(1)],
        "told once"
    );
    application.folio.settle_agent_page_tools();
    let app = application.folio.app.as_mut().expect("the application");
    assert!(
        app.page_tools.take_closed_panes().is_empty(),
        "and not again"
    );
}

/// **A proposal decoding when its pane's controller changes raises no card** (Codex's second
/// review, P2-c): its pin lives in the old controller's page.
#[test]
fn a_proposal_decoding_across_a_controller_change_raises_no_card() {
    let (mut application, caller, leaf, page) = a_callers_pane(
        "page-tools-decoding-controller",
        false,
        "https://news.example.org/",
    );
    let ops = operations(2);
    read_it(&mut application, &caller, leaf, &page, ops[0]);
    let png = a_png(960, 640);
    prepare_up_to_the_decode(
        &mut application,
        (&caller, leaf, &page),
        ops[1],
        ORDINARY,
        &png,
        ORDINARY.1,
    );
    application
        .runtime()
        .window
        .web
        .get_mut(&leaf)
        .expect("the seat")
        .leave_its_controller();
    application.folio.settle_agent_page_tools();
    assert!(matches!(
        answers(&mut application).as_slice(),
        [(held, BrowserAnswer::Failed { detail })] if *held == ops[1] && detail == PAGE_ENGINE_CHANGED
    ));
    decoded(&mut application, ops[1], &png);
    assert!(
        answers(&mut application).is_empty(),
        "its decode answers nobody"
    );
}

/// **An element not in view raises no card** (Codex's second review, P1-4): the script's word
/// that nothing of it is visible, and a box the host is handed outside the viewport, each refuse
/// the proposal.
#[test]
fn an_element_not_in_view_raises_no_card() {
    let (mut application, caller, leaf, page) =
        a_callers_pane("page-tools-not-visible", false, "https://news.example.org/");
    let ops = operations(3);
    read_it(&mut application, &caller, leaf, &page, ops[0]);
    application
        .folio
        .ask_agent_browser_page(
            &caller,
            ops[1],
            browser_pane(1),
            BrowserPageCall::Prepare(click_e2()),
        )
        .expect("asked");
    let (ask, _) = last_request(&page);
    engine_says(
        &mut application,
        leaf,
        ask,
        r#"{"kind":"refused","why":"not_visible","because":"clipped","url":"u","title":""}"#,
    );
    assert!(matches!(
        answers(&mut application).as_slice(),
        [(held, BrowserAnswer::Refused(refused))]
            if *held == ops[1] && refused.detail == NOT_VISIBLE
    ));
    let outside = ("p2", [900.0, 160.0, 96.0, 32.0], [960.0, 640.0]);
    prepare_up_to_the_decode(
        &mut application,
        (&caller, leaf, &page),
        ops[2],
        outside,
        &a_png(960, 640),
        outside.1,
    );
    assert!(matches!(
        answers(&mut application).as_slice(),
        [(held, BrowserAnswer::Refused(refused))]
            if *held == ops[2] && refused.detail == NOT_VISIBLE
    ));
}

/// RED — **the narrowed contract's refusals reach the agent in their own words** (BMI §6): the
/// proposal's Locate carries whether Folio would submit, so the script can refuse a submit
/// control's submit before any card; its `obscured`, `not_supported` and `not_visible` are said
/// as such.
///
/// MUTATION: map `not_visible` to `page_changed` in `script_refusal`.
#[test]
fn the_narrowed_contracts_refusals_are_said_in_their_own_words() {
    let (mut application, caller, leaf, page) =
        a_callers_pane("page-tools-narrowed", false, "https://news.example.org/");
    let ops = operations(4);
    read_it(&mut application, &caller, leaf, &page, ops[0]);
    for (operation, submit, why, refusal) in [
        (ops[1], true, "not_supported", CallRefusal::NotSupported),
        (ops[2], false, "obscured", CallRefusal::Obscured),
        (ops[3], false, "not_visible", CallRefusal::NotVisible),
    ] {
        application
            .folio
            .ask_agent_browser_page(
                &caller,
                operation,
                browser_pane(1),
                BrowserPageCall::Prepare(PageAction {
                    submit,
                    ..click_e2()
                }),
            )
            .expect("asked");
        let (ask, request) = last_request(&page);
        assert_eq!(
            request.field("submit"),
            Some(&JsonValue::Bool(submit)),
            "the Locate says whether Folio would submit"
        );
        engine_says(
            &mut application,
            leaf,
            ask,
            &format!(
                r#"{{"kind":"refused","why":"{why}","because":"{why}","url":"u","title":""}}"#
            ),
        );
        let answered = answers(&mut application);
        assert!(
            matches!(answered.as_slice(),
                [(held, BrowserAnswer::Refused(refused))]
                    if *held == operation && refused.refusal == refusal),
            "{why}: {answered:?}"
        );
    }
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

/// The seat on `leaf` said `ask`'s navigation ended so.
fn navigation_ends(
    application: &mut HeadlessApplication,
    leaf: LeafId,
    ask: u64,
    end: crate::webhost::AgentNavigationEnd,
) {
    let said = application
        .runtime()
        .window
        .web
        .get_mut(&leaf)
        .expect("the seat")
        .end_its_agents_navigation(end);
    assert!(
        matches!(said.as_slice(), [WebOutcome::AgentNavigation { ask: said, .. }] if *said == ask),
        "the seat's navigation was {ask}: {said:?}"
    );
    application.runtime().agent_page_heard(leaf, &said[0]);
}

/// **A navigation is an http or https address, answered by its own end** — loaded, failed or
/// refused — and **one at a time** on a pane: a second asked while the first is on its way is
/// refused `busy`, and the first is still answered by its own end (the narrowed contract; the
/// seat's half is `webhost`'s `agent_navigation_tests`).
///
/// MUTATION: drop the `busy` refusal from `navigate_agent_browser`.
#[test]
fn a_navigation_is_an_address_answered_by_its_own_end() {
    use crate::webhost::AgentNavigationEnd;
    let (mut application, caller, leaf, _) =
        a_callers_pane("page-tools-navigate", false, "https://news.example.org/");
    let ops = operations(7);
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
    let navigate = |application: &mut HeadlessApplication, operation, url: &str| {
        application
            .folio
            .ask_agent_browser_page(
                &caller,
                operation,
                browser_pane(1),
                BrowserPageCall::Navigate {
                    url: url.to_owned(),
                },
            )
            .expect("asked");
        application
            .folio
            .app
            .as_ref()
            .expect("the application")
            .page_tools
            .last_ask()
    };
    let first = navigate(&mut application, ops[1], "https://example.org/");
    assert_eq!(
        application
            .folio
            .ask_agent_browser_page(
                &caller,
                ops[2],
                browser_pane(1),
                BrowserPageCall::Navigate {
                    url: "https://example.org/other".to_owned()
                }
            )
            .map_err(|refused| refused.refusal),
        Err(CallRefusal::Busy),
        "one at a time"
    );
    navigation_ends(
        &mut application,
        leaf,
        first,
        AgentNavigationEnd::Loaded {
            uri: "https://example.org/".to_owned(),
            arrived: true,
        },
    );
    assert!(matches!(
        answers(&mut application).as_slice(),
        [(held, BrowserAnswer::Navigated { url, .. })]
            if *held == ops[1] && url == "https://example.org/"
    ));
    let third = navigate(&mut application, ops[3], "https://example.org/x");
    navigation_ends(&mut application, leaf, third, AgentNavigationEnd::Refused);
    assert!(matches!(
        answers(&mut application).as_slice(),
        [(held, BrowserAnswer::Refused(refused))]
            if *held == ops[3] && refused.refusal == CallRefusal::NavigationRefused
    ));
    let fourth = navigate(&mut application, ops[4], "https://example.org/y");
    navigation_ends(
        &mut application,
        leaf,
        fourth,
        AgentNavigationEnd::Loaded {
            uri: "https://example.org/y".to_owned(),
            arrived: false,
        },
    );
    assert!(matches!(
        answers(&mut application).as_slice(),
        [(held, BrowserAnswer::Failed { detail })] if *held == ops[4] && detail == PAGE_DID_NOT_LOAD
    ));
    // Codex's fifth review: a person's navigation interrupts it (P2-a), and an engine failure is
    // said with the engine's words (P1-d).
    let fifth = navigate(&mut application, ops[5], "https://example.org/z");
    navigation_ends(
        &mut application,
        leaf,
        fifth,
        AgentNavigationEnd::Interrupted,
    );
    assert!(matches!(
        answers(&mut application).as_slice(),
        [(held, BrowserAnswer::Refused(refused))]
            if *held == ops[5] && refused.refusal == CallRefusal::Interrupted
                && refused.refusal.word() == "interrupted"
    ));
    let sixth = navigate(&mut application, ops[6], "https://example.org/w");
    navigation_ends(
        &mut application,
        leaf,
        sixth,
        AgentNavigationEnd::Failed {
            error: "E_FAIL".to_owned(),
        },
    );
    assert!(matches!(
        answers(&mut application).as_slice(),
        [(held, BrowserAnswer::Failed { detail })]
            if *held == ops[6] && *detail == format!("{NAVIGATION_FAILED}E_FAIL")
    ));
}

/// RED — **a decode that completes in the drive that rebuilt the controller raises no card**
/// (Codex's third review, P2-c): no turn settled in between; the picture is handed over and the
/// live seat's controller is compared there.
///
/// MUTATION: drop the comparison with `controller_now` from `picture_decoded`.
#[test]
fn a_decode_after_a_rebuild_with_no_turn_between_raises_no_card() {
    let (mut application, caller, leaf, page) = a_callers_pane(
        "page-tools-decode-rebuild",
        false,
        "https://news.example.org/",
    );
    let ops = operations(2);
    read_it(&mut application, &caller, leaf, &page, ops[0]);
    let png = a_png(960, 640);
    prepare_up_to_the_decode(
        &mut application,
        (&caller, leaf, &page),
        ops[1],
        ORDINARY,
        &png,
        ORDINARY.1,
    );
    application
        .runtime()
        .window
        .web
        .get_mut(&leaf)
        .expect("the seat")
        .leave_its_controller();
    decoded(&mut application, ops[1], &png);
    assert!(matches!(
        answers(&mut application).as_slice(),
        [(held, BrowserAnswer::Failed { detail })] if *held == ops[1] && detail == PAGE_ENGINE_CHANGED
    ));
}
