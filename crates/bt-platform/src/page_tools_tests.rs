//! The page tools' portable half (0.5.0 T-05-BROWSER-TOOLS): the request is data, the answers are
//! read as the script gives them, and an answer past the ceiling is refused unread.

use super::*;

fn at() -> ElementRef {
    ElementRef::Read {
        read: "9f\"00".to_owned(),
        element: "e3".to_owned(),
        fingerprint: "0|button|button|Post".to_owned(),
    }
}

/// **A request is never code**: it reaches the script as one JSON string literal, so a quote, a
/// backslash or a `</script>` in it ends nothing.
#[test]
fn a_request_reaches_the_script_as_one_string_literal() {
    let request = PageToolRequest::Act {
        at: at(),
        action: "type",
        text: Some("\"); alert(1); (\"\\\n</script>".to_owned()),
        submit: true,
    }
    .to_json(PAGE_TOOL_LIMITS);
    let parsed = JsonValue::parse(&request).expect("the request is JSON");
    assert_eq!(
        parsed.field("text").and_then(JsonValue::as_str),
        Some("\"); alert(1); (\"\\\n</script>")
    );
    assert_eq!(
        parsed.field("kind").and_then(JsonValue::as_str),
        Some("act")
    );
    let applied = expression(&request);
    assert!(applied.starts_with(&format!("({PAGE_TOOLS_SCRIPT})(\"")));
    let argument = &applied[PAGE_TOOLS_SCRIPT.len() + 3..applied.len() - 1];
    assert_eq!(
        JsonValue::parse(argument)
            .expect("one JSON string")
            .as_str(),
        Some(request.as_str()),
        "the argument is the request's text, whole"
    );
    let read = PageToolRequest::Read { outline: true }.to_json(PAGE_TOOL_LIMITS);
    let read = JsonValue::parse(&read).expect("JSON");
    assert_eq!(
        read.field("mode").and_then(JsonValue::as_str),
        Some("outline")
    );
    assert_eq!(
        read.field("limits")
            .and_then(|limits| limits.field("nodes"))
            .and_then(JsonValue::as_u64),
        Some(20_000)
    );
    let pinned = PageToolRequest::Locate {
        at: ElementRef::Pin("p1".to_owned()),
        scroll: false,
        submit: false,
    }
    .to_json(PAGE_TOOL_LIMITS);
    let pinned = JsonValue::parse(&pinned).expect("JSON");
    assert_eq!(pinned.field("pin").and_then(JsonValue::as_str), Some("p1"));
    assert_eq!(pinned.field("scroll"), Some(&JsonValue::Bool(false)));
    assert_eq!(pinned.field("read"), None);
    assert_eq!(
        JsonValue::parse(&request)
            .expect("JSON")
            .field("read")
            .and_then(JsonValue::as_str),
        Some("9f\"00")
    );
}

/// **The script's whole answer is budgeted under the ceiling**, with room for the JSON's own words.
#[test]
fn the_answer_budget_stays_under_the_ceiling() {
    const {
        assert!(PAGE_TOOL_LIMITS.bytes + 32 * 1024 < PAGE_TOOL_ANSWER_CEILING);
    }
}

/// Each answer the script gives is read; anything else is refused.
#[test]
fn the_scripts_answers_are_read_and_nothing_else_is() {
    let read = PageToolAnswer::parse(
        r#"{"kind":"read","read":"t1","elements":[{"element":"e2","role":"link","name":"Home","value":null,"frame":"0","fingerprint":"0|a|link|Home"}],"text":"Hello","truncated":true,"url":"https://example.org/","title":"T"}"#,
    )
    .expect("a read");
    assert_eq!(
        read,
        PageToolAnswer::Read {
            read: "t1".to_owned(),
            url: "https://example.org/".to_owned(),
            title: "T".to_owned(),
            text: Some("Hello".to_owned()),
            outline: Vec::new(),
            elements: vec![ReadElement {
                element: "e2".to_owned(),
                role: "link".to_owned(),
                name: "Home".to_owned(),
                value: None,
                frame: "0".to_owned(),
                fingerprint: "0|a|link|Home".to_owned(),
            }],
            truncated: true,
        }
    );
    assert_eq!(
        PageToolAnswer::parse(
            r#"{"kind":"located","pin":"p9","role":"button","name":"Post","rect":[10,20,30.5,40],"viewport":[800,600],"url":"u","title":""}"#
        ),
        Ok(PageToolAnswer::Located {
            pin: "p9".to_owned(),
            url: "u".to_owned(),
            role: "button".to_owned(),
            name: "Post".to_owned(),
            rect: [10.0, 20.0, 30.5, 40.0],
            viewport: [800.0, 600.0],
        })
    );
    assert_eq!(
        PageToolAnswer::parse(r#"{"kind":"refused","why":"page_changed","url":"u","title":""}"#),
        Ok(PageToolAnswer::Refused {
            why: "page_changed".to_owned()
        })
    );
    for text in [
        r#"{"kind":"acted"}"#,
        r#"{"kind":"posted","url":"u"}"#,
        r#"{"kind":"read","elements":[],"url":"u","title":""}"#,
        r#"{"kind":"located","role":"b","name":"n","rect":[1,2,3,4],"viewport":[1,2],"url":"u","title":""}"#,
        r#"{"kind":"located","role":"b","name":"n","rect":[1,2],"viewport":[1,2],"url":"u"}"#,
        "not JSON",
    ] {
        assert!(PageToolAnswer::parse(text).is_err(), "{text}");
    }
    let huge = format!(
        r#"{{"kind":"acted","url":"{}"}}"#,
        "a".repeat(PAGE_TOOL_ANSWER_CEILING)
    );
    assert!(
        PageToolAnswer::parse(&huge)
            .expect_err("past the ceiling")
            .contains("past")
    );
}

/// WebView2's road to Folio's world: the frame tree's main frame, the isolated world's context,
/// and the evaluated string — an exception said without its text.
#[test]
fn the_isolated_worlds_road_reads_each_answer() {
    assert_eq!(
        main_frame_of(
            r#"{"frameTree":{"frame":{"id":"F1","loaderId":"L7","url":"x"},"childFrames":[]}}"#
        ),
        Ok(("F1".to_owned(), "L7".to_owned()))
    );
    assert!(main_frame_of("{}").is_err());
    assert!(main_frame_of(r#"{"frameTree":{"frame":{"id":"F1"}}}"#).is_err());
    let world = JsonValue::parse(&isolated_world_parameters("F1")).expect("JSON");
    assert_eq!(
        world.field("worldName").and_then(JsonValue::as_str),
        Some(PAGE_TOOLS_WORLD)
    );
    assert_eq!(isolated_context_of(r#"{"executionContextId":7}"#), Ok(7));
    let evaluate = JsonValue::parse(&evaluate_parameters("1+1", 7)).expect("JSON");
    assert_eq!(
        evaluate.field("contextId").and_then(JsonValue::as_u64),
        Some(7)
    );
    assert_eq!(
        evaluated_string(r#"{"result":{"type":"string","value":"{\"kind\":\"acted\"}"}}"#),
        Ok(r#"{"kind":"acted"}"#.to_owned())
    );
    let thrown = evaluated_string(
        r#"{"result":{"type":"object"},"exceptionDetails":{"text":"Uncaught","exception":{"description":"Error: secret page text"}}}"#,
    )
    .expect_err("thrown");
    assert!(!thrown.contains("secret"), "{thrown}");
}
