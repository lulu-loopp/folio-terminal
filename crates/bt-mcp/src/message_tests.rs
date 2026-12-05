use super::*;

/// **A number id stays a number and a string id a string**, as written, through a read and a
/// reply (MCN §2: "a string stays a string, a number a number").
#[test]
fn an_id_is_answered_as_the_type_and_spelling_it_came_in() {
    for (line, written) in [
        (r#"{"jsonrpc":"2.0","id":7,"method":"ping"}"#, "7"),
        (r#"{"jsonrpc":"2.0","id":"7","method":"ping"}"#, r#""7""#),
        (r#"{"jsonrpc":"2.0","id":-3,"method":"ping"}"#, "-3"),
        (
            r#"{"jsonrpc":"2.0","id":"a\"b","method":"ping"}"#,
            r#""a\"b""#,
        ),
    ] {
        let Ok(McpIncoming::Request { id, .. }) = parse_mcp_line(line) else {
            panic!("{line} is a request");
        };
        let reply = mcp_result_line(&id, Value::Null);
        assert!(
            reply.contains(&format!(r#""id":{written}"#)),
            "{reply} carries the id {written}"
        );
    }
    let number = McpId::from_value(&Value::from(1)).expect("a number");
    let text = McpId::from_value(&Value::from("1")).expect("a string");
    assert_ne!(number.key(), text.key(), "1 and \"1\" are two ids");
}

/// **What is not a message is told apart from what is not JSON**, and an id is kept where one
/// could be read.
#[test]
fn a_line_that_is_not_a_message_says_why() {
    assert_eq!(parse_mcp_line("{not json"), Err(McpLineFault::Parse));
    assert_eq!(
        parse_mcp_line(r#"[{"jsonrpc":"2.0","id":1,"method":"ping"}]"#),
        Err(McpLineFault::Invalid { id: None }),
        "a batch is refused"
    );
    assert_eq!(
        parse_mcp_line(r#"{"jsonrpc":"1.0","id":4,"method":"ping"}"#),
        Err(McpLineFault::Invalid {
            id: Some(McpId::Number(4.into()))
        })
    );
    assert_eq!(
        parse_mcp_line(r#"{"jsonrpc":"2.0","id":null,"method":"ping"}"#),
        Err(McpLineFault::Invalid { id: None }),
        "MCP forbids a null id"
    );
    assert_eq!(
        parse_mcp_line(r#"{"jsonrpc":"2.0","id":{"x":1},"method":"ping"}"#),
        Err(McpLineFault::Invalid { id: None })
    );
    assert_eq!(
        parse_mcp_line(r#"{"jsonrpc":"2.0","id":2,"method":7}"#),
        Err(McpLineFault::Invalid {
            id: Some(McpId::Number(2.into()))
        })
    );
}

/// **The three kinds read, and each written back as one line with no line break in it.**
#[test]
fn requests_notifications_and_responses_round_trip_on_one_line() {
    let id = McpId::Text("q\nr".to_owned());
    let request = mcp_request_line(&id, "tools/call", Some(serde_json::json!({"name": "a\nb"})));
    assert!(!request.contains('\n'), "{request} is one line");
    assert_eq!(
        parse_mcp_line(&request),
        Ok(McpIncoming::Request {
            id: id.clone(),
            method: "tools/call".to_owned(),
            params: Some(serde_json::json!({"name": "a\nb"})),
        })
    );
    let notification = mcp_notification_line("notifications/tools/list_changed", None);
    assert_eq!(
        parse_mcp_line(&notification),
        Ok(McpIncoming::Notification {
            method: "notifications/tools/list_changed".to_owned(),
            params: None,
        })
    );
    let error = McpError::new(-32_001, "Folio is not running.", "folio_not_running");
    let line = mcp_error_line(Some(&id), &error);
    assert_eq!(
        parse_mcp_line(&line),
        Ok(McpIncoming::Response {
            id: Some(id),
            outcome: Err(error),
        })
    );
    assert!(
        mcp_error_line(None, &McpError::new(PARSE_ERROR, "x", "parse_error"))
            .contains(r#""id":null"#)
    );
}
