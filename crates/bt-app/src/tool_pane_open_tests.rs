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

/// **The approved opens' shells landed** (Codex's part-2 r3 review, P1): each is born on its own
/// worker and landed as the window's loop lands it (`Runtime::land_births`), which
/// answers its open on the next turn.
fn land_the_approved_births(bench: &mut Bench) {
    while !bench.app().tool_desk.births.is_empty() {
        bench
            .folio
            .runtime()
            .land_births()
            .expect("the births land");
        std::thread::yield_now();
    }
}

/// **The profile the focused pane of the bench's tab `index` runs.**
fn shell_beside(bench: &mut Bench, index: usize) -> String {
    let runtime = bench.folio.runtime();
    let tab = &runtime.window.tabs[index];
    tab.sessions[&tab.focused_leaf]
        .own_profile(&runtime.app.session_registry)
        .to_owned()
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
    } else {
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
    // A machine whose walk answered the shell the pane beside runs: the birth is decided.
    let beside = shell_beside(&mut bench, other);
    bench.app().profile_programs =
        crate::profiles::ProfilePrograms::with_program(&beside, stub_program());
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
    assert!(
        app.grant_desk
            .press_grant_verb(asked, GrantVerb::Allow, |_| true, &app.grant_store,)
    );
    // The answer's turn carries the open out; its shell lands as the window's loop lands it,
    // and the next turn answers it.
    bench.folio.folio.serve_tools_turn();
    land_the_approved_births(&mut bench);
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

/// RED (plant P1-2) — **an open into another tab starts only the launch its card showed**: the
/// call names no profile and no folder, so the card shows what the tab's focused pane would hand
/// on, frozen when the card is painted. While the card waits the tab's focused pane becomes one of
/// another profile; the Allow then opens nothing — the answer says the tab changed — and the tab
/// holds only the pane the person made.
///
/// MUTATION: resolve the omitted profile and folder at the open, from the tab's then-focused pane
/// (no frozen launch) — the Allow opens a pane of the new profile, never shown on the card.
#[test]
fn pane_open_into_another_tab_opens_only_the_launch_its_card_showed() {
    let mut bench = Bench::start_in("pane-open-frozen", LogKind::Own, CallerTab::Behind);
    let mut mcp = bench.mcp();
    mcp.initialize(&mut bench);
    let callers = callers_index(&mut bench);
    let other = 1 - callers;
    let other_id = bench.folio.runtime().window.tabs[other].id;

    mcp.call(
        1,
        "pane_open",
        &json!({"kind": "shell", "tab": other_id.0.to_string()}),
    );
    bench.serve_until(|app| !app.host_roads.grant_asks.is_empty());
    let shown = {
        let runtime = bench.folio.runtime();
        let tab = &runtime.window.tabs[other];
        let stored_default = &runtime.app.settings_store.loaded().default_profile;
        crate::agent_panes_open::card_launch(
            &crate::agent_panes_open::seed_beside(
                tab,
                tab.focused_leaf,
                &runtime.app.session_registry,
                stored_default,
                &bt_workbench::tool_face::PaneLaunch {
                    kind: bt_workbench::tool_face::LaunchKind::Shell,
                    profile: None,
                    folder: None,
                    path: None,
                    tab: None,
                    resolved: None,
                },
            ),
            stored_default,
            &runtime.app.profile_programs,
        )
    };
    // The person makes a pane of another shell profile in that tab and focuses it.
    let another = crate::profiles::table()
        .profiles()
        .iter()
        .map(|profile| profile.id.clone())
        .find(|id| !crate::profiles::is_agent_id(id) && *id != shown.profile)
        .expect("a second shell profile in the build's table");
    let made = {
        let mut runtime = bench.folio.runtime();
        let seat = runtime.window.tabs[other].focused_leaf;
        let seed = crate::SplitSeed::Inherit.applied(&another, None);
        runtime
            .split_for_an_agents_shell(other, seat, seed, crate::Construction::New)
            .expect("the split")
            .expect("room for the person's pane")
    };
    {
        let runtime = bench.folio.runtime();
        let tab = &mut runtime.window.tabs[other];
        let seat = tab
            .sessions
            .iter()
            .find(|(_, pane)| pane.identity == made)
            .map(|(seat, _)| *seat)
            .expect("the person's pane");
        tab.focused_leaf = seat;
    }
    let panes_before = terminal_panes(&mut bench, other);
    // The walk has answered both shells by the Allow: the birth there is decided, as the other.
    let rows: Vec<usize> = [&shown.profile, &another]
        .into_iter()
        .filter_map(|id| crate::profiles::position_of(id))
        .collect();
    bench.app().profile_programs = crate::profiles::ProfilePrograms::with_only(&rows);

    let asked = *bench
        .app()
        .host_roads
        .grant_asks
        .values()
        .next()
        .expect("the operate card");
    let app = bench.app();
    assert!(
        app.grant_desk
            .press_grant_verb(asked, GrantVerb::Allow, |_| true, &app.grant_store,)
    );
    bench.folio.folio.serve_tools_turn();
    // A birth the open started anyway lands as the window's loop lands it, so a wrong open is
    // answered (and read red here) rather than left waiting.
    land_the_approved_births(&mut bench);
    bench.folio.folio.serve_tools_turn();
    let answered = bench.next();
    assert_eq!(answered["id"], 1);
    let said = answered.to_string();
    assert!(
        said.contains("open_failed") && said.contains("The tab changed"),
        "{answered}"
    );
    assert_eq!(
        terminal_panes(&mut bench, other),
        panes_before,
        "nothing of the new profile opened"
    );

    mcp.close();
    bench.serve_until(|app| app.tool_desk.connections.is_empty());
    let _ = bench.finish();
}

/// RED — **a cross-tab open's card shows the birth, not the seed** (Codex's part-2 r2 review,
/// P1-1): a shell standing in A whose profile starts in its fixed folder B is shown — and opened —
/// in B; the fixed folder moved while the card waits decides another birth, which the open
/// refuses; a folder named for the launch stands, and says it was named, where a carried one of
/// the same path does not; and a profile this machine cannot start is shown as the fallback that
/// would start instead.
///
/// MUTATION: freeze the seed's own folder (`place_of` not asked) — the card says A.
#[test]
fn a_cross_tab_cards_launch_is_the_birth_its_profile_decides() {
    use crate::profiles::{self, PathNamespace, SeedPlace, StartAt, StartingDir};
    use std::path::PathBuf;
    struct Nowhere;
    impl bt_pty::ShellEnvironment for Nowhere {
        fn var_os(&self, _: &str) -> Option<OsString> {
            None
        }
        fn is_file(&self, _: &std::path::Path) -> bool {
            false
        }
    }
    let shells: Vec<(usize, String)> = profiles::table()
        .profiles()
        .iter()
        .enumerate()
        .filter(|(_, profile)| !profiles::is_agent_id(&profile.id))
        .map(|(index, profile)| (index, profile.id.clone()))
        .take(2)
        .collect();
    let [(first, shell), (second, other)] =
        <[(usize, String); 2]>::try_from(shells).expect("two shell profiles in the build's table");
    let programs = profiles::ProfilePrograms::with_only(&[first, second]);
    let standing = PathBuf::from("standing-in-a");
    let fixed = |folder: &'static str| {
        move |_: &str, carried: Option<SeedPlace>| {
            profiles::place_for(
                &StartAt::Fixed(PathBuf::from(folder)),
                &StartingDir::AccountHome,
                PathNamespace::Windows,
                carried,
                &Nowhere,
            )
        }
    };
    let launch = |folder: Option<&str>| bt_workbench::tool_face::PaneLaunch {
        kind: bt_workbench::tool_face::LaunchKind::Shell,
        profile: None,
        folder: folder.map(str::to_owned),
        path: None,
        tab: None,
        resolved: None,
    };
    let seed = crate::agent_panes_open::agent_pane_seed(
        &launch(None),
        &shell,
        Some(SeedPlace::Carried(standing.clone())),
        &shell,
    );

    let card = crate::birth_as_decided_by(&seed, &shell, &programs, &fixed("starts-in-b"))
        .expect("a birth decided from the answers in hand");
    assert_eq!(card.profile, shell);
    assert_eq!(
        card.folder.as_deref(),
        Some("starts-in-b"),
        "the card says B"
    );
    assert!(
        !card.named,
        "B is the profile's place, not one named for the launch"
    );

    let moved = crate::birth_as_decided_by(&seed, &shell, &programs, &fixed("moved-to-c"));
    assert_ne!(
        moved.as_ref(),
        Ok(&card),
        "a fixed folder moved is another birth"
    );

    let named_seed = crate::agent_panes_open::agent_pane_seed(
        &launch(Some("standing-in-a")),
        &shell,
        Some(SeedPlace::Carried(standing.clone())),
        &shell,
    );
    let named = crate::birth_as_decided_by(&named_seed, &shell, &programs, &fixed("starts-in-b"))
        .expect("decided");
    assert_eq!(named.folder.as_deref(), Some("standing-in-a"));
    assert!(named.named, "a folder named for the launch says so");
    let inherit = |_: &str, carried: Option<SeedPlace>| {
        profiles::place_for(
            &StartAt::Inherit,
            &StartingDir::AccountHome,
            PathNamespace::Windows,
            carried,
            &Nowhere,
        )
    };
    let carried = crate::birth_as_decided_by(&seed, &shell, &programs, &inherit).expect("decided");
    assert_eq!(carried.folder, named.folder);
    assert_ne!(
        carried, named,
        "carried and named are two births of one path"
    );

    // The fallback is this build's own (`winps` on Windows, `sh` off it), not a row the
    // table happens to list second.
    let fallback = profiles::fallback_profile_id();
    let asked = if shell == fallback { &other } else { &shell };
    let asked_seed = crate::agent_panes_open::agent_pane_seed(
        &launch(None),
        asked,
        Some(SeedPlace::Carried(standing.clone())),
        asked,
    );
    let only_fallback = profiles::ProfilePrograms::with_only(&[profiles::index_of_id(fallback)]);
    let fell_back = crate::birth_as_decided_by(&asked_seed, asked, &only_fallback, &inherit)
        .expect("the fallback starts instead");
    assert_eq!(
        fell_back.profile, fallback,
        "the card names the fallback that starts"
    );
}

/// The Allow of the one *operate* card waiting, pressed on the real grant desk, and the open it
/// admits carried out on the next turn.
fn allow_the_card(bench: &mut Bench) {
    let asked = *bench
        .app()
        .host_roads
        .grant_asks
        .values()
        .next()
        .expect("the operate card");
    let app = bench.app();
    assert!(
        app.grant_desk
            .press_grant_verb(asked, GrantVerb::Allow, |_| true, &app.grant_store,)
    );
    bench.folio.folio.serve_tools_turn();
}

/// RED (Codex's part-2 r3 review, P1) — **an approved pane whose folder went before its birth
/// opens nothing**: the call names a folder in the person's tab; the card shows it; the folder is
/// removed before the Allow; the birth worker finds it gone and starts nothing — no stand-in
/// folder — so the pane is taken back and the open answers why.
///
/// MUTATION: let the approved birth take its stand-in (`exact` false in `create_leaf_session`)
/// — a shell starts in another folder and the open answers its pane.
#[test]
fn an_approved_pane_whose_folder_went_before_its_birth_opens_nothing() {
    let folder = bt_testpath::temp_path("bt-app-pane-open-approved-gone");
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).expect("the folder named");
    let mut bench = Bench::start_in("pane-open-approved-gone", LogKind::Own, CallerTab::Behind);
    let mut mcp = bench.mcp();
    mcp.initialize(&mut bench);
    let callers = callers_index(&mut bench);
    let other = 1 - callers;
    let other_id = bench.folio.runtime().window.tabs[other].id;
    let beside = shell_beside(&mut bench, other);
    bench.app().profile_programs =
        crate::profiles::ProfilePrograms::with_program(&beside, stub_program());
    let panes_before = terminal_panes(&mut bench, other);
    mcp.call(
        1,
        "pane_open",
        &json!({
            "kind": "shell",
            "tab": other_id.0.to_string(),
            "folder": folder.to_str().expect("a Unicode path"),
        }),
    );
    bench.serve_until(|app| !app.host_roads.grant_asks.is_empty());
    std::fs::remove_dir_all(&folder).expect("the folder goes");
    allow_the_card(&mut bench);
    land_the_approved_births(&mut bench);
    bench.folio.folio.serve_tools_turn();
    let answered = bench.next();
    assert_eq!(answered["id"], 1);
    let said = answered.to_string();
    assert!(
        said.contains("open_failed") && said.contains("did not start as the card showed"),
        "{said}"
    );
    assert_eq!(
        terminal_panes(&mut bench, other),
        panes_before,
        "nothing was born: the pane was taken back"
    );
    mcp.close();
    bench.serve_until(|app| app.tool_desk.connections.is_empty());
    let _ = bench.finish();
}

/// RED (Codex's part-2 r3 review, P1) — **an approved pane whose shell will not start opens
/// nothing, and no last-resort shell**: the walk answered the tab's shell with a program that is
/// not there; the Allow's birth fails to start it and takes no stand-in — the pane is taken back
/// and the open answers why.
///
/// MUTATION: let the approved birth fall back (`StandIns::Allowed` in `bear`) — the last-resort
/// shell starts and the open answers its pane.
#[test]
fn an_approved_pane_whose_shell_will_not_start_opens_nothing() {
    let folder = bt_testpath::temp_path("bt-app-pane-open-approved-missing");
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).expect("a scratch folder");
    let mut bench = Bench::start_in(
        "pane-open-approved-missing",
        LogKind::Own,
        CallerTab::Behind,
    );
    let mut mcp = bench.mcp();
    mcp.initialize(&mut bench);
    let callers = callers_index(&mut bench);
    let other = 1 - callers;
    let other_id = bench.folio.runtime().window.tabs[other].id;
    let beside = shell_beside(&mut bench, other);
    bench.app().profile_programs = crate::profiles::ProfilePrograms::with_program(
        &beside,
        folder.join("no-such-shell.exe").into_os_string(),
    );
    let panes_before = terminal_panes(&mut bench, other);
    mcp.call(
        1,
        "pane_open",
        &json!({"kind": "shell", "tab": other_id.0.to_string()}),
    );
    bench.serve_until(|app| !app.host_roads.grant_asks.is_empty());
    allow_the_card(&mut bench);
    land_the_approved_births(&mut bench);
    bench.folio.folio.serve_tools_turn();
    let answered = bench.next();
    assert_eq!(answered["id"], 1);
    let said = answered.to_string();
    assert!(
        said.contains("open_failed") && said.contains("did not start as the card showed"),
        "{said}"
    );
    assert_eq!(
        terminal_panes(&mut bench, other),
        panes_before,
        "no shell, and no last-resort shell, was left standing"
    );
    mcp.close();
    bench.serve_until(|app| app.tool_desk.connections.is_empty());
    let _ = bench.finish();
    let _ = std::fs::remove_dir_all(&folder);
}
