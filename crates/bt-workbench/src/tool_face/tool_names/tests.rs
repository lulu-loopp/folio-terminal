//! The namespace's grammar (C6 finding 10): plain names never hold `__`, a server id never holds an
//! underscore, the first `__` always ends the id, and nothing exported overwrites a route.

use super::*;

/// Folio's own names are plain, and a name holding `__` is not.
#[test]
fn every_folio_name_is_plain_and_holds_no_double_underscore() {
    for verb in FolioVerb::ALL {
        let name = verb.spec().name;
        assert!(is_plain_name(name), "{name}");
        assert!(!name.contains("__"), "{name}");
        assert_eq!(split_hosted(name), None, "{name} reads as no server's");
    }
    for refused in [
        "pane__list",
        "Pane_list",
        "_pane",
        "pane_",
        "1pane",
        "pane-list",
        "",
    ] {
        assert!(!is_plain_name(refused), "{refused}");
    }
    assert!(is_plain_name("mail_search"));
}

/// A server id: lowercase letters, digits and single hyphens, from a letter, at most 32, no
/// underscore.
#[test]
fn a_server_id_never_holds_an_underscore() {
    for good in ["a", "github", "my-server-2", &"a".repeat(SERVER_ID_LIMIT)] {
        assert!(ServerId::parse(good).is_some(), "{good}");
    }
    for bad in [
        "a_b",
        "a__b",
        "A",
        "2fa",
        "-a",
        "a-",
        "a--b",
        "",
        &"a".repeat(SERVER_ID_LIMIT + 1),
    ] {
        assert_eq!(ServerId::parse(bad), None, "{bad}");
    }
}

/// **The first `__` ends the id**: server `a` with tool `b__c` is `a__b__c`, and it splits back to
/// exactly that server and tool.
#[test]
fn the_first_double_underscore_always_ends_the_server_id() {
    let server = ServerId::parse("a").expect("an id");
    let name = hosted_name(&server, "b__c").expect("exported");
    assert_eq!(name, "a__b__c");
    let (split, tool) = split_hosted(&name).expect("a hosted name");
    assert_eq!(split, server);
    assert_eq!(tool, "b__c");
}

/// The client-facing rules: a character the clients refuse, and a name past the limit, are not
/// exported.
#[test]
fn a_name_the_clients_refuse_is_not_exported() {
    let server = ServerId::parse("srv").expect("an id");
    assert_eq!(hosted_name(&server, "a.b"), Err(NotExported::Characters));
    assert_eq!(hosted_name(&server, "a b"), Err(NotExported::Characters));
    assert_eq!(hosted_name(&server, "é"), Err(NotExported::Characters));
    let long = "t".repeat(EXPORTED_NAME_LIMIT);
    assert_eq!(hosted_name(&server, &long), Err(NotExported::TooLong));
    assert!(hosted_name(&server, "search-all_items").is_ok());
}

/// **A later entry never overwrites an earlier route**: a duplicate without case is not
/// exported, and Folio's own routes stand.
#[test]
fn a_duplicate_without_case_is_not_exported_and_routes_stand() {
    let mut namespace = ToolNamespace::new();
    let server = ServerId::parse("srv").expect("an id");
    assert_eq!(
        namespace.add_hosted(&server, "Search", ToolClass::Write, Generation::new(1)),
        Ok("srv__Search".to_owned())
    );
    assert_eq!(
        namespace.add_hosted(&server, "search", ToolClass::Read, Generation::new(1)),
        Err(NotExported::Duplicate)
    );
    assert_eq!(
        namespace.route("srv__Search"),
        Some(&ToolRoute::Hosted {
            server,
            tool: "Search".to_owned(),
            class: ToolClass::Write,
            generation: Generation::new(1),
        })
    );
    assert_eq!(namespace.route("srv__search"), None, "exactly as spelled");
    assert_eq!(
        namespace.route("pane_list"),
        Some(&ToolRoute::Folio(FolioVerb::PaneList))
    );
    let names: Vec<_> = namespace.names().collect();
    assert_eq!(
        names,
        [
            "pane_list",
            "pane_read",
            "recent_files",
            "card_ask",
            "pane_open",
            "pane_focus",
            "browser_open",
            "browser_list",
            "browser_close",
            "browser_navigate",
            "browser_read",
            "browser_screenshot",
            "browser_act",
            "browser_propose",
            "srv__Search"
        ],
        "every routed name, Folio's verbs first"
    );
}
