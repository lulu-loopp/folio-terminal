//! The browser tools' pure parts (0.5.0 T-05-BROWSER-TOOLS): the arguments each verb takes, the
//! record a proposal freezes, and a read's bounds — a huge page cut, with the envelope's mark.

use super::*;
use crate::tool_face::source_envelope::{ContentBlock, IMAGE_DATA_BOUND, base64};

fn object(members: &[(&str, WireValue)]) -> Vec<(String, WireValue)> {
    members
        .iter()
        .map(|(key, value)| ((*key).to_owned(), value.clone()))
        .collect()
}

fn pane() -> BrowserPaneId {
    BrowserPaneId::parse(&"ab".repeat(16)).expect("an id")
}

fn pane_text() -> WireValue {
    WireValue::Text("ab".repeat(16))
}

/// Each verb takes its own members once, of their own types and bounds, and nothing else.
#[test]
fn each_verb_reads_its_own_arguments_and_refuses_the_rest() {
    assert_eq!(
        open_arguments(&[]),
        Some(BrowserArguments::Open { profile: None })
    );
    assert_eq!(
        open_arguments(&object(&[("profile", WireValue::text("school Canvas"))])),
        Some(BrowserArguments::Open {
            profile: Some("school Canvas".to_owned())
        })
    );
    assert_eq!(
        open_arguments(&object(&[("profile", WireValue::text(&"x".repeat(81)))])),
        None,
        "a name past its bound"
    );
    assert_eq!(
        open_arguments(&object(&[("opener", WireValue::text("x"))])),
        None
    );
    assert_eq!(
        read_arguments(&object(&[
            ("pane", pane_text()),
            ("mode", WireValue::text("outline"))
        ])),
        Some(BrowserArguments::Page {
            pane: pane(),
            call: BrowserPageCall::Read { outline: true }
        })
    );
    assert_eq!(
        read_arguments(&object(&[
            ("pane", pane_text()),
            ("mode", WireValue::text("all"))
        ])),
        None
    );
    assert_eq!(
        navigate_arguments(&object(&[
            ("pane", pane_text()),
            ("url", WireValue::text("https://example.org/"))
        ])),
        Some(BrowserArguments::Page {
            pane: pane(),
            call: BrowserPageCall::Navigate {
                url: "https://example.org/".to_owned()
            }
        })
    );
    assert_eq!(
        screenshot_arguments(&object(&[("pane", pane_text()), ("pane", pane_text())])),
        None,
        "a member said twice"
    );
    let act = |members: &[(&str, WireValue)]| {
        let mut all = vec![
            ("pane", pane_text()),
            ("read", WireValue::text("r3")),
            ("element", WireValue::text("e12")),
        ];
        all.extend(members.iter().cloned());
        act_arguments(&object(&all))
    };
    assert_eq!(
        act(&[("action", WireValue::text("click"))]),
        Some(BrowserArguments::Page {
            pane: pane(),
            call: BrowserPageCall::Act(PageAction {
                read: "r3".to_owned(),
                element: "e12".to_owned(),
                action: ActKind::Click,
                text: None,
                submit: false,
            })
        })
    );
    assert_eq!(
        act(&[
            ("action", WireValue::text("click")),
            ("text", WireValue::text("x"))
        ]),
        None,
        "a click types nothing"
    );
    assert_eq!(
        act(&[("action", WireValue::text("type"))]),
        None,
        "a type needs its text"
    );
    assert!(
        act(&[
            ("action", WireValue::text("type")),
            ("text", WireValue::text("hello")),
            ("submit", WireValue::Bool(true))
        ])
        .is_some()
    );
    assert_eq!(
        act_arguments(&object(&[
            ("pane", pane_text()),
            ("read", WireValue::text("3")),
            ("element", WireValue::text("e12")),
            ("action", WireValue::text("click"))
        ])),
        None,
        "a read is named r<n>"
    );
    assert_eq!(
        propose_arguments(&object(&[
            ("pane", pane_text()),
            ("read", WireValue::text("r1")),
            ("element", WireValue::text("e1")),
            ("action", WireValue::text("click"))
        ])),
        None,
        "a proposal carries its description"
    );
}

fn record() -> ProposalRecord {
    ProposalRecord {
        pane: pane(),
        profile: ResourceId::new(crate::grant::ResourceKind::Profile, "p3"),
        address: "https://www.example.org/post".to_owned(),
        document: 7,
        frame: "0".to_owned(),
        read: "r2".to_owned(),
        element: "e4".to_owned(),
        role: "button".to_owned(),
        name: "Post".to_owned(),
        fingerprint: "0|button|button|Post".to_owned(),
        pin: "9c1f".to_owned(),
        action: ActKind::Click,
        text: None,
        submit: false,
        picture: "00ff".to_owned(),
    }
}

/// **The record is what the card shows and what runs**: two records equal only when every field
/// that bears on the effect is; any one changed is another record.
#[test]
fn a_proposals_record_holds_every_field_it_depends_on() {
    let operation = OperationId(4);
    let frozen = execution_record(operation, &record());
    assert_eq!(frozen.target(), "https://www.example.org/post");
    assert_eq!(
        frozen.effect(),
        [
            ("action".to_owned(), "click".to_owned()),
            ("element".to_owned(), "button \"Post\"".to_owned())
        ]
    );
    assert_eq!(frozen, execution_record(operation, &record()));
    let changes: [fn(&mut ProposalRecord); 10] = [
        |r| r.address.push('x'),
        |r| r.document += 1,
        |r| r.frame.push('1'),
        |r| r.element = "e5".to_owned(),
        |r| r.fingerprint.push('x'),
        |r| r.pin.push('0'),
        |r| r.action = ActKind::Type,
        |r| r.text = Some("hi".to_owned()),
        |r| r.picture.push('0'),
        |r| r.profile = None,
    ];
    for change in changes {
        let mut changed = record();
        change(&mut changed);
        assert_ne!(execution_record(operation, &changed), frozen);
    }
}

/// RED (plant P5) — **a huge page is cut with the envelope's mark**: the text cut to its bound
/// before it is serialised, the outline's lines and the elements to theirs, each with `truncated`.
#[test]
fn a_huge_page_is_cut_with_the_envelopes_mark() {
    let huge = "a".repeat(5 * 1024 * 1024);
    let read = PageRead {
        url: "https://example.org/".to_owned(),
        title: "t".to_owned(),
        read: "r1".to_owned(),
        text: Some(huge),
        outline: Vec::new(),
        elements: (0..10_000)
            .map(|n| PageElement {
                name: format!("e{n}"),
                role: "link".to_owned(),
                label: "x".repeat(1_000),
                value: None,
            })
            .collect(),
        truncated: false,
    };
    let source = read_source(&read);
    let Some(WireValue::Text(text)) = source.member("text") else {
        panic!("the text");
    };
    assert_eq!(text.chars().count(), BROWSER_TEXT_BOUND);
    let Some(WireValue::Array(elements)) = source.member("elements") else {
        panic!("the elements");
    };
    assert_eq!(elements.len(), BROWSER_ELEMENTS_LIMIT);
    assert_eq!(source.member("truncated"), Some(&WireValue::Bool(true)));
    let ToolReply::Result(result) = folio_source_reply("browser_read", &source) else {
        panic!("a result");
    };
    let [ContentBlock::Text(line)] = result.content.as_slice() else {
        panic!("one block");
    };
    assert!(line.len() < 2 * 1024 * 1024, "{}", line.len());
    assert!(!line.contains('\n'));

    let outline = PageRead {
        text: None,
        outline: vec!["x".repeat(1_000); 3_000],
        elements: Vec::new(),
        ..read
    };
    let source = read_source(&outline);
    let Some(WireValue::Array(lines)) = source.member("outline") else {
        panic!("the outline");
    };
    assert_eq!(lines.len(), BROWSER_OUTLINE_LIMIT);
    assert_eq!(source.member("truncated"), Some(&WireValue::Bool(true)));
}

/// A picture follows the envelope as an MCP `image` block the envelope names; one that is not
/// the type it says is not forwarded, and the envelope says why.
#[test]
fn a_picture_follows_its_envelope_or_says_why_not() {
    let png = b"\x89PNG\r\n\x1a\nrest of it".to_vec();
    let ToolReply::Result(result) = shot_reply("https://example.org/", "t", &png, "image/png")
    else {
        panic!("a result");
    };
    assert_eq!(result.content.len(), 2);
    let ContentBlock::Text(line) = &result.content[0] else {
        panic!("the envelope first");
    };
    assert!(
        line.ends_with(r#""attached":[{"index":1,"type":"image"}]}"#),
        "{line}"
    );
    assert_eq!(
        result.content[1],
        ContentBlock::Image {
            data: base64(&png),
            mime_type: "image/png".to_owned()
        }
    );
    let ToolReply::Result(refused) =
        shot_reply("https://example.org/", "t", b"not a png", "image/png")
    else {
        panic!("a result");
    };
    assert_eq!(refused.content.len(), 1);
    assert!(
        matches!(&refused.content[0], ContentBlock::Text(line) if line.contains("not the declared type"))
    );
    // **Past the bound, judged by its size before anything is encoded** (the rework, P2-e): the
    // largest picture that encodes within the bound is forwarded, one byte more is not.
    let largest = IMAGE_DATA_BOUND / 4 * 3;
    for (size, forwarded) in [(largest, true), (largest + 1, false)] {
        let mut picture = png.clone();
        picture.resize(size, 0);
        let ToolReply::Result(result) =
            shot_reply("https://example.org/", "t", &picture, "image/png")
        else {
            panic!("a result");
        };
        assert_eq!(
            result.content.len(),
            if forwarded { 2 } else { 1 },
            "{size}"
        );
        if !forwarded {
            assert!(
                matches!(&result.content[0], ContentBlock::Text(line) if line.contains("too large"))
            );
        }
    }
}

/// RFC 4648's own vectors.
#[test]
fn base64_is_rfc_4648s() {
    for (plain, coded) in [
        ("", ""),
        ("f", "Zg=="),
        ("fo", "Zm8="),
        ("foo", "Zm9v"),
        ("foob", "Zm9vYg=="),
        ("fooba", "Zm9vYmE="),
        ("foobar", "Zm9vYmFy"),
    ] {
        assert_eq!(base64(plain.as_bytes()), coded);
    }
}
