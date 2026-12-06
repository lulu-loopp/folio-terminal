//! **The configuration-root hop on the real host** (0.5.0 T-05-MCP-PANE-TOOLS, the coordinator's
//! ruling of 2026-12-05; the note's §5, *the canonical root*): a run's call that the grant door
//! decides is held between its arrival and its admission while a worker asks the file system for
//! its run's configuration root, the door is handed the canonical root, a root that does not
//! resolve refuses the call `root_moved`, and a card's answer waits for the roots again before it
//! is applied. Through `folio mcp`'s loop and the real endpoint, the worker the product's.

use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use super::{Bench, CallerTab, LogKind, Resolver};
use crate::grant_card::GrantVerb;
use bt_platform::admission::WorkerCtx;

/// A scratch folder for one test's configuration folders, empty.
fn scratch(tag: &str) -> PathBuf {
    let folder = bt_testpath::temp_path(&format!("bt-app-root-hop-{tag}"));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).expect("a scratch folder");
    folder
}

/// The root the file system resolves `folder` to, as a grant's key spells it.
fn canonical(folder: &Path) -> String {
    let real = std::fs::canonicalize(folder).expect("the folder resolves");
    bt_platform::handoff::strip_verbatim_prefix(&real)
        .into_os_string()
        .into_string()
        .expect("a Unicode path")
}

/// Folio's status line of a refused tool call.
fn status_of(answered: &Value) -> Value {
    serde_json::from_str(
        answered["result"]["content"][0]["text"]
            .as_str()
            .unwrap_or_else(|| panic!("Folio's status line in {answered}")),
    )
    .expect("one line of JSON")
}

/// The grant card waiting, pressed with `verb`, and the window's turn that carries its answer.
fn answer_the_card(bench: &mut Bench, verb: GrantVerb) {
    let asked = *bench
        .app()
        .host_roads
        .grant_asks
        .values()
        .next()
        .expect("the card");
    let app = bench.app();
    assert!(
        app.grant_desk
            .press_grant_verb(asked, verb, |_| true, &app.grant_store)
    );
    bench.folio.folio.serve_tools_turn();
}

/// RED — **a call the door decides waits for its run's root, and the door is handed the
/// canonical root**: `pane_list {"tabs":"all"}` (*read other*) is held, no card raised, until the
/// worker answers; the card then asks under the folder's final path, not the hook's spelling. Its
/// *Always allow* waits for the roots again before it is applied — no row kept meanwhile — and
/// then the call runs and its row is kept.
///
/// MUTATION: admit the arrival at once (no hop) — the host has no root for it and the call is
/// refused `root_moved`; hand the door the spelling — the card's root is not the canonical one.
#[test]
fn a_call_the_door_decides_waits_for_its_runs_root_and_its_card_carries_the_canonical_root() {
    let folder = scratch("canonical");
    std::fs::create_dir_all(folder.join("cfg")).expect("the agent's folder");
    let spelled = folder.join("cfg").join("..").join("cfg");
    let root = canonical(&folder.join("cfg"));
    assert_ne!(
        spelled.to_str(),
        Some(root.as_str()),
        "a spelling, not the root"
    );
    let mut bench = Bench::start_at_home(
        "root-hop-canonical",
        LogKind::Own,
        CallerTab::Behind,
        Some(spelled.to_str().expect("a Unicode path").to_owned()),
    );
    let mut mcp = bench.mcp();
    mcp.initialize(&mut bench);
    mcp.call(1, "pane_list", &json!({"tabs": "all"}));
    bench.serve_until(|app| !app.tool_desk.held.is_empty());
    assert!(
        bench.app().host_roads.grant_asks.is_empty(),
        "no card is raised before the root is resolved"
    );
    bench.serve_until(|app| !app.host_roads.grant_asks.is_empty());
    assert!(bench.app().tool_desk.held.is_empty(), "the hop is over");
    let session = bench.session;
    let asked = bench
        .app()
        .grant_desk
        .shown_request_of(session)
        .and_then(|request| request.requester().root())
        .map(|root| root.as_str().to_owned());
    assert_eq!(asked.as_deref(), Some(root.as_str()), "the door's root");
    answer_the_card(&mut bench, GrantVerb::AlwaysAllow);
    assert_eq!(
        bench.app().tool_desk.held.len(),
        1,
        "the Always allow waits for the roots before it is applied"
    );
    assert!(
        bench
            .app()
            .grant_store
            .document()
            .projection()
            .grants
            .is_empty(),
        "its row is not kept while the call waits for its root"
    );
    let answered = bench.next();
    assert_eq!(answered["id"], 1);
    assert!(answered["error"].is_null(), "{answered}");
    assert_ne!(answered["result"]["isError"], true, "{answered}");
    assert_eq!(
        bench.app().grant_store.document().projection().grants.len(),
        1,
        "the row is kept once the call stood again"
    );
    mcp.close();
    bench.serve_until(|app| app.tool_desk.connections.is_empty());
    let _ = bench.finish();
    let _ = std::fs::remove_dir_all(&folder);
}

/// RED — **a root the hook named that does not resolve refuses the call `root_moved`**, before
/// any card: the door decides nothing under no root.
///
/// MUTATION: read a root that does not resolve as no root — a card is raised.
#[test]
fn a_root_that_does_not_resolve_refuses_the_call_root_moved() {
    let folder = scratch("missing");
    let missing = folder.join("not-there");
    let mut bench = Bench::start_at_home(
        "root-hop-missing",
        LogKind::Own,
        CallerTab::Behind,
        Some(missing.to_str().expect("a Unicode path").to_owned()),
    );
    let mut mcp = bench.mcp();
    mcp.initialize(&mut bench);
    mcp.call(1, "pane_list", &json!({"tabs": "all"}));
    let answered = bench.next_unless(|app| {
        (!app.host_roads.grant_asks.is_empty())
            .then_some("a card was raised for a root that does not resolve")
    });
    assert_eq!(answered["id"], 1);
    let status = status_of(&answered);
    assert_eq!(status["outcome"], "not_executed", "{answered}");
    assert_eq!(status["reason"], "root_moved", "{answered}");
    mcp.close();
    bench.serve_until(|app| app.tool_desk.connections.is_empty());
    let _ = bench.finish();
    let _ = std::fs::remove_dir_all(&folder);
}

/// RED (plant P1-1 for *Always allow*) — **the root is resolved again before a card's answer is
/// applied**: the agent's folder removed while its card waits, the person's Allow — or *Always
/// allow* — refuses the call `root_moved`, nothing runs, and an *Always allow* leaves no row in
/// `grants.json`: its row rides with the answer and is kept only once the call stands again.
///
/// MUTATION: apply the answer at once, under the root of the arrival — the call runs; or keep the
/// row at the press (`GrantDesk::press_grant_verb`) — the refused call leaves its row behind.
#[test]
fn a_folder_gone_while_its_card_waits_refuses_the_allow_root_moved() {
    for (tag, verb) in [
        ("gone", GrantVerb::Allow),
        ("gone-always", GrantVerb::AlwaysAllow),
    ] {
        let folder = scratch(tag);
        let home = folder.join("cfg");
        std::fs::create_dir_all(&home).expect("the agent's folder");
        let mut bench = Bench::start_at_home(
            &format!("root-hop-{tag}"),
            LogKind::Own,
            CallerTab::Behind,
            Some(home.to_str().expect("a Unicode path").to_owned()),
        );
        let mut mcp = bench.mcp();
        mcp.initialize(&mut bench);
        mcp.call(1, "pane_list", &json!({"tabs": "all"}));
        bench.serve_until(|app| !app.host_roads.grant_asks.is_empty());
        std::fs::remove_dir_all(&home).expect("the folder goes");
        answer_the_card(&mut bench, verb);
        let answered = bench.next();
        assert_eq!(answered["id"], 1);
        let status = status_of(&answered);
        assert_eq!(status["outcome"], "not_executed", "{tag}: {answered}");
        assert_eq!(status["reason"], "root_moved", "{tag}: {answered}");
        assert!(
            bench
                .app()
                .grant_store
                .document()
                .projection()
                .grants
                .is_empty(),
            "{tag}: no row is kept for a refused call"
        );
        mcp.close();
        bench.serve_until(|app| app.tool_desk.connections.is_empty());
        let _ = bench.finish();
        let _ = std::fs::remove_dir_all(&folder);
    }
}

/// RED (review P2-6) — **a cancelled hop keeps its worker's place in the resolver lane**: a
/// resolver the test holds back stands for a file system that does not answer. Each call that
/// meets the door is held for its root, and cancelled: it is withdrawn before its admission and
/// its slot let go, but its worker still runs and keeps its place. Once every place is taken
/// ([`crate::tool_wire::MAX_RESOLVERS`]) the next call's hop is answered at once, its root
/// unresolved — refused `root_moved` — and no further worker starts; let go, every worker ends,
/// its answer finds nothing held, and no card was ever raised.
///
/// A page `pane_open` met while the lane is full is answered `busy` with no seat made (Codex's
/// part-2 r2 review, P2-5).
///
/// MUTATION: give the lane's place back when the call is cancelled (or start a worker per hop
/// unbounded) — more workers run than the lane allows; split the page's seat before its place is
/// taken — a seat is made and the open answers a disk refusal.
#[test]
fn a_cancelled_hop_keeps_its_place_in_the_bounded_resolver_lane() {
    use crate::tool_wire::MAX_RESOLVERS;

    let (release, held) = std::sync::mpsc::channel::<()>();
    let held = std::sync::Mutex::new(held);
    let resolver: Resolver = std::sync::Arc::new(move |_: &WorkerCtx, _spelled: &str| {
        let _ = held.lock().expect("the gate").recv();
        None
    });
    let folder = scratch("lane");
    let home = folder.join("cfg");
    std::fs::create_dir_all(&home).expect("the agent's folder");
    let mut bench = Bench::start_resolving(
        "root-hop-lane",
        LogKind::Own,
        CallerTab::Behind,
        Some(home.to_str().expect("a Unicode path").to_owned()),
        Some(resolver),
    );
    let mut mcp = bench.mcp();
    mcp.initialize(&mut bench);
    for id in 1..=MAX_RESOLVERS as u64 {
        mcp.call(id, "pane_list", &json!({"tabs": "all"}));
        bench.serve_until(|app| !app.tool_desk.held.is_empty());
        mcp.cancel(id);
        bench.serve_until(|app| app.tool_desk.held.is_empty());
        assert_eq!(
            bench.endpoint.resolvers_running(),
            id as usize,
            "the cancelled hop's worker keeps its place"
        );
    }
    let past = MAX_RESOLVERS as u64 + 1;
    mcp.call(past, "pane_list", &json!({"tabs": "all"}));
    let answered = loop {
        let heard = bench.next();
        if heard["id"] == past {
            break heard;
        }
    };
    assert_eq!(answered["id"], past);
    let status = status_of(&answered);
    assert_eq!(status["outcome"], "not_executed", "{answered}");
    assert_eq!(status["reason"], "root_moved", "{answered}");
    assert_eq!(bench.endpoint.resolvers_running(), MAX_RESOLVERS);
    // A page opened while the lane is full is refused `busy` before any seat is made — no file
    // asked, no disk answer invented, no pane (Codex's part-2 r2 review, P2-5).
    let callers = super::callers_index(&mut bench);
    let seats_before = bench.folio.runtime().window.tabs[callers]
        .seats
        .pane_count();
    let page = folder.join("page.html");
    let opened = past + 1;
    mcp.call(
        opened,
        "pane_open",
        &json!({"kind": "preview", "path": page.to_str().expect("a Unicode path")}),
    );
    let answered = loop {
        let heard = bench.next();
        if heard["id"] == opened {
            break heard;
        }
    };
    let status = status_of(&answered);
    assert_eq!(status["reason"], "busy", "{answered}");
    assert_eq!(
        bench.folio.runtime().window.tabs[callers]
            .seats
            .pane_count(),
        seats_before,
        "no seat was split for a page the lane had no room for"
    );
    assert!(bench.app().tool_desk.pages.is_empty(), "no page waits");
    for _ in 0..MAX_RESOLVERS {
        release.send(()).expect("a worker waits");
    }
    // Each worker parks its answer and wakes the loop: the wakes are the completion signal.
    while bench.endpoint.inbox_len() < MAX_RESOLVERS {
        let _ = bench.events.recv().expect("a wake");
    }
    bench.folio.folio.serve_tool_endpoint();
    assert!(bench.app().tool_desk.held.is_empty());
    assert!(
        bench.app().host_roads.grant_asks.is_empty(),
        "no card was raised for a withdrawn call"
    );
    mcp.close();
    bench.serve_until(|app| app.tool_desk.connections.is_empty());
    let _ = bench.finish();
    let _ = std::fs::remove_dir_all(&folder);
}
