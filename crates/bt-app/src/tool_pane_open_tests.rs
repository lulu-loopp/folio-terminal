//! **`pane_open` end to end on the real headless host** (0.5.0 T-05-MCP-PANE-TOOLS): an agent's
//! pane opened beside the caller, its profile's program a stub that stands for an agent's CLI (the
//! system's command interpreter — never a real agent); and a pane opened into another tab behind
//! its *operate* card, the card answered on the real grant desk. Through `folio mcp`'s loop and
//! the real endpoint.

use std::ffi::OsString;

use serde_json::json;

use super::{Bench, CallerTab, LogKind, callers_index, envelope, focus_of, pane_opened};
use crate::grant_card::GrantVerb;

/// **The stub that stands for an agent's program**: the system's command interpreter, which
/// starts, waits at its prompt and does nothing an agent does.
fn stub_program() -> OsString {
    // The platform is asked of `bt-platform`, not decided by a `cfg` here: this file is not one
    // of those that may name a platform.
    match bt_platform::host_platform() {
        bt_platform::HostPlatform::Windows => {
            std::env::var_os("ComSpec").expect("Windows names its command interpreter")
        }
        bt_platform::HostPlatform::MacOs | bt_platform::HostPlatform::OtherUnix => {
            OsString::from("/bin/sh")
        }
    }
}

/// The ids of the terminal panes of the bench's tab `index`.
fn terminal_panes(bench: &mut Bench, index: usize) -> Vec<String> {
    bench.folio.runtime().window.tabs[index]
        .panes()
        .map(|(_, pane)| pane.identity.to_string())
        .collect()
}

/// RED — **an agent's pane opens beside the caller, unfocused, with its own minted id**: the
/// agent profile's program (a stub here) starts in a split of the caller's tab, the answer names
/// the new pane's id and the caller's tab, the pane is that profile's, and no focus moved.
///
/// A build whose table ships no agent rows (macOS and other Unix ship shells only:
/// `profiles::unix_shipped`) refuses the same open `no_such_profile`, and nothing opens or moves.
///
/// MUTATION: open an agent's launch as the beside pane's profile — the new pane is not the agent
/// profile's; focus the new seat — the focus moves.
#[test]
fn pane_open_of_an_agent_starts_its_profiles_program_beside_the_caller_unfocused() {
    let mut bench = Bench::start_in("pane-open-agent", LogKind::Own, CallerTab::Alone);
    bench.app().profile_programs =
        crate::profiles::ProfilePrograms::with_program("claude", stub_program());
    let mut mcp = bench.mcp();
    mcp.initialize(&mut bench);
    let index = callers_index(&mut bench);
    let tab_id = bench.folio.runtime().window.tabs[index].id;
    let before = focus_of(&mut bench);
    let panes_before = terminal_panes(&mut bench, index);

    let opened = pane_opened(
        &mut bench,
        &mut mcp,
        1,
        &json!({"kind": "agent", "profile": "claude"}),
    );
    if crate::profiles::position_of("claude").is_none() {
        assert_eq!(opened["outcome"], "not_executed", "{opened}");
        assert_eq!(opened["reason"], "no_such_profile", "{opened}");
        assert_eq!(
            terminal_panes(&mut bench, index),
            panes_before,
            "nothing opened"
        );
        assert_eq!(focus_of(&mut bench), before, "a refusal moved no focus");
        mcp.close();
        bench.serve_until(|app| app.tool_desk.connections.is_empty());
        let _ = bench.finish();
        return;
    }
    assert_eq!(opened["source"]["tab"], tab_id.0.to_string(), "{opened}");
    let pane = opened["source"]["pane"]
        .as_str()
        .expect("the new pane's id")
        .to_owned();
    assert_eq!(pane.len(), 32, "a minted id: {opened}");
    assert!(!panes_before.contains(&pane), "a new pane: {opened}");
    let panes = terminal_panes(&mut bench, index);
    assert_eq!(
        panes.len(),
        2,
        "the agent's pane beside the caller: {panes:?}"
    );
    assert!(panes.contains(&pane), "{panes:?}");
    {
        let runtime = bench.folio.runtime();
        let tab = &runtime.window.tabs[index];
        let profile = tab
            .sessions
            .values()
            .find(|held| held.identity.to_string() == pane)
            .map(|held| held.own_profile(&runtime.app.session_registry).to_owned());
        assert_eq!(
            profile.as_deref(),
            Some("claude"),
            "the agent profile's pane"
        );
    }
    assert_eq!(
        focus_of(&mut bench),
        before,
        "an agent's open moved no focus"
    );

    mcp.close();
    bench.serve_until(|app| app.tool_desk.connections.is_empty());
    let _ = bench.finish();
}

/// RED — **`pane_open` into another tab waits on its *operate* card, and its Allow opens the
/// pane there, unfocused**: the caller stands in the tab behind and names the person's tab in
/// front; nothing opens before the card is answered on the real grant desk; after the Allow the
/// pane is in the named tab, answered with its id and that tab, and no focus moved.
///
/// MUTATION: let a named tab that is not the caller's skip the door — the pane opens with no card.
#[test]
fn pane_open_into_another_tab_waits_on_its_operate_card_and_its_allow_opens_it_there() {
    let mut bench = Bench::start_in("pane-open-elsewhere", LogKind::Own, CallerTab::Behind);
    let mut mcp = bench.mcp();
    mcp.initialize(&mut bench);
    let callers = callers_index(&mut bench);
    let other = 1 - callers;
    let other_id = bench.folio.runtime().window.tabs[other].id;
    let before = focus_of(&mut bench);
    let panes_before = terminal_panes(&mut bench, other);

    mcp.call(
        1,
        "pane_open",
        &json!({"kind": "shell", "tab": other_id.0.to_string()}),
    );
    bench.serve_until(|app| !app.host_roads.grant_asks.is_empty());
    assert_eq!(
        terminal_panes(&mut bench, other),
        panes_before,
        "nothing opens before the card is answered"
    );
    let asked = *bench
        .app()
        .host_roads
        .grant_asks
        .values()
        .next()
        .expect("the operate card");
    let app = bench.app();
    assert!(app.grant_desk.press_grant_verb(
        asked,
        GrantVerb::Allow,
        |_| true,
        &mut app.grant_store,
        0,
    ));
    // The answer's turn carries the open out; the next turn answers it, as the loop's turns do.
    bench.folio.folio.serve_tools_turn();
    bench.folio.folio.serve_tools_turn();
    let answered = bench.next();
    assert_eq!(answered["id"], 1);
    let opened = envelope(&answered);
    assert_eq!(opened["source"]["tab"], other_id.0.to_string(), "{opened}");
    let pane = opened["source"]["pane"]
        .as_str()
        .expect("the new pane's id")
        .to_owned();
    assert_eq!(pane.len(), 32, "a minted id: {opened}");
    let panes = terminal_panes(&mut bench, other);
    assert_eq!(panes.len(), panes_before.len() + 1, "{panes:?}");
    assert!(
        panes.contains(&pane),
        "the pane is in the named tab: {panes:?}"
    );
    assert_eq!(focus_of(&mut bench), before, "the Allow moved no focus");

    mcp.close();
    bench.serve_until(|app| app.tool_desk.connections.is_empty());
    let _ = bench.finish();
}
