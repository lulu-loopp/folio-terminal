//! **The crate root: agents resumed after a restart** (0.4.9 plan row 195,
//! T-AGENT-RESUME-AFTER-RESTART). Tests of the road a recorded session takes — heard from a hook,
//! written with the layout, read back at a restore, composed into the vendor's resume, and ended
//! by the agent's own exit — through the crate root's own functions (`use super::*`), with their
//! shared fixtures from [`crate::test_support`].

use super::*;
use crate::agent_resume::{CouldNotResume, Heard, Restore, SeedAgent, VENDORS};
use crate::test_support::{BOTH_NOTIFICATION_ROWS_ON, on_a_screen, ringing_tab, saved_tab};
use bt_persist::AgentRecordV1;
use bt_platform::HostPlatform;
use bt_workbench::session::{ChildEnd, ChildLanding, ExitCause};
use std::ffi::OsString;

/// A made-up session id of the vendors' shape. No vendor has ever filed a session under it.
const SESSION: &str = "0b9c7e1a-4f3d-4c2b-9a8e-5d6f7a8b9c0d";

/// The folder the made-up session is filed under. Only a name: nothing here asks the disk.
const FOLDER: &str = r"C:\work\resume";

/// A Claude Code record of [`SESSION`] in [`FOLDER`].
fn claude_record() -> AgentRecordV1 {
    AgentRecordV1 {
        vendor: attention_map::CLAUDE_CODE.to_owned(),
        resume_id: SESSION.to_owned(),
        cwd: FOLDER.to_owned(),
        home: None,
        launch: None,
    }
}

/// **The program a birth of `row` starts**, as far as a resume's composition asks of it (whether
/// it is a batch file, [`agent_resume::replayed_launch`]): the row's path, or its id for a row that
/// names its program some other way.
fn started_program(row: &profiles::Profile) -> PathBuf {
    match &row.program {
        profiles::ProgramSource::Path(path) => path.clone(),
        _ => PathBuf::from(&row.id),
    }
}

/// A saved tab of one pane of `profile`, standing in `cwd`, with `last_command` and `agent`.
fn saved_agent_tab(profile: &str, last_command: &str, agent: Option<AgentRecordV1>) -> TabV1 {
    let mut tab = saved_tab(profile, r"C:\work\elsewhere", None, true);
    if let LayoutNodeV1::Leaf(LeafNodeV1::Term(leaf)) = &mut tab.root {
        leaf.last_command = last_command.to_owned();
        leaf.agent = agent.map(Box::new);
    }
    tab
}

/// The one terminal seed a revived one-pane tab is made of.
fn revived_seed(tab: &TabV1, restore: Restore) -> LeafSeed {
    let (seats, _, leaves, _, _) = revive_plan_with(tab, restore);
    leaves
        .get(&seats.identity())
        .cloned()
        .expect("the saved pane comes back as a terminal")
}

/// This build's switch on, on Windows: what a launch of 0.4.9 asks for by default there.
const RESUMING: Restore = Restore {
    switch: true,
    platform: HostPlatform::Windows,
};

/// **A child the registry holds as a seed says** (C1; the session-identity note's §2.7): reserved
/// the way `create_leaf_session` reserves a pane's child — the program it starts
/// ([`crate::agent_resume::child_program`]) and the resume a `SeedAgent::Resume` seed carries — and
/// committed with `landing`. Owns a registry of its own.
struct RegisteredChild {
    registry: SessionRegistry,
    session: bt_workbench::session::SessionId,
    incarnation: bt_workbench::session::Incarnation,
}

impl RegisteredChild {
    /// The child, landed running.
    fn of(agent: &SeedAgent, program: &Path) -> Self {
        Self::landed(agent, program, ChildLanding::Running)
    }

    fn landed(agent: &SeedAgent, program: &Path, landing: ChildLanding) -> Self {
        let mut registry = crate::test_support::fixture_registry();
        let session = registry
            .create(bt_platform::attention_pipe::unguessable_bits())
            .expect("fresh bits are no issued id");
        let resume = match agent {
            SeedAgent::Resume(resume) => Some(crate::agent_resume::resume_as_seed(resume)),
            SeedAgent::None | SeedAgent::CouldNotResume(_) => None,
        };
        let token = registry
            .reserve_child(
                session,
                bt_workbench::session::ChildPurpose::Spawn,
                crate::tool_credential::mint_child_credentials(None).fresh,
                crate::agent_resume::child_program(program),
                resume,
            )
            .expect("a new session takes its first child");
        let incarnation = registry
            .commit_child(token, landing)
            .expect("the token is the reservation")
            .incarnation;
        Self {
            registry,
            session,
            incarnation,
        }
    }

    /// The record the layout would write for the child.
    fn record(&self) -> Option<AgentRecordV1> {
        self.registry
            .record(self.session, self.incarnation)
            .map(crate::agent_resume::persisted_record)
    }

    fn is_resumed(&self) -> bool {
        self.registry.is_resumed(self.session, self.incarnation)
    }

    fn resume_runs(&self) -> bool {
        self.registry.resume_runs(self.session, self.incarnation)
    }

    /// The profile the layout writes for a pane launched as `launched` that shows the child.
    fn written_profile<'a>(&'a self, launched: &'a str) -> &'a str {
        self.registry
            .hand_back_profile(self.session, self.incarnation)
            .unwrap_or(launched)
    }

    /// What the child's program is, for the turn account.
    fn child(&self) -> crate::agent_resume::Child<'static> {
        crate::agent_resume::child_as_registered(
            self.registry
                .program(self.session, self.incarnation)
                .expect("the child is the session's"),
            &[],
        )
    }

    /// **`family`'s turn end naming `heard`**, as the verb sends one from inside the child's own
    /// program (no shell command), heard by the registry. Whether the record moved.
    fn turn(&mut self, family: &str, heard: &Heard) -> bool {
        let message = attention_wire::Message {
            capability: String::new(),
            family: family.to_owned(),
            event: "Stop".to_owned(),
            id: None,
            text: None,
            resume: Some(heard.clone()),
            another_client: false,
            ended: None,
            command: None,
            sent: Some(crate::test_support::next_sent()),
        };
        let line = crate::agent_resume::hook_line(&message, None);
        self.registry
            .hear(self.session, self.incarnation, vec![(message, line)])
            .record_changed
    }

    /// The child ended by `cause`: what its end asks of the pane, taken once.
    fn exit(&mut self, cause: ExitCause) -> Option<ChildEnd> {
        self.registry
            .child_exited(self.session, self.incarnation, cause);
        self.registry.take_effect(self.session, self.incarnation)
    }
}

/// RED (row 195) — **a saved pane whose agent named its session is born through that vendor's
/// resume**: as the vendor's program, in the folder the session is filed under, with the resume's
/// arguments and none of the profile's, owing nothing to a prompt — and holding the record from
/// its first moment, so a second restart before its first turn ends still has it. A shell pane
/// where the agent was typed is born the same way and remembers the shell it hands back.
///
/// The road is the product's from the saved leaf to the command line the birth worker is handed:
/// `revive_plan_with` → `birth_here` → `shell_integration::shell_command` → `compose_resume` →
/// the registry's reservation; only the spawn itself is not made.
///
/// MUTATION: `vendor.arguments(&record.resume_id, &launch)` in `compose_resume` → `Vec::new()`
/// (the id dropped), and the pane is born as the bare program: the arguments assertion goes red.
#[cfg(windows)]
#[test]
fn a_saved_agent_pane_with_a_recorded_session_is_born_through_its_vendors_resume() {
    let every_row =
        profiles::ProfilePrograms::with_only(&(0..profiles::count()).collect::<Vec<_>>());
    for (saved_as, hand_back) in [("claude", None), ("pwsh", Some("pwsh"))] {
        let tab = saved_agent_tab(saved_as, "claude", Some(claude_record()));
        let seed = revived_seed(&tab, RESUMING);
        assert_eq!(
            seed.profile, "claude",
            "{saved_as}: born as the vendor's program"
        );
        assert_eq!(
            seed.cwd.as_ref().map(profiles::SeedPlace::path),
            Some(Path::new(FOLDER)),
            "{saved_as}: in the folder the session is filed under"
        );
        assert_eq!(
            seed.prefill, None,
            "{saved_as}: nothing is typed at a resume"
        );
        let (born, started) = birth_here(&seed, "", &every_row).expect("every row is answered");
        assert_eq!(started, Started::AsAsked);
        let row = profiles::row_of(&born.profile).expect("the claude row is shipped");
        let mut command = shell_integration::shell_command(
            &row,
            &profiles::ShellProgram::Native,
            &[],
            shell_integration::Scripts::installed(),
            &bt_pty::SystemShellEnvironment,
        );
        let resumed = compose_resume(&mut command, &born, &started, &row, &started_program(&row));
        let expected = vec![OsString::from("--resume"), OsString::from(SESSION)];
        assert_eq!(
            command.arguments, expected,
            "{saved_as}: the vendor's resume, whole"
        );
        assert!(resumed, "{saved_as}: and the birth knows it is a resume");
        let child = RegisteredChild::of(&born.agent, &started_program(&row));
        assert_eq!(child.record(), Some(claude_record()), "{saved_as}");
        assert!(child.is_resumed());
        assert_eq!(
            child.written_profile("claude"),
            hand_back.unwrap_or("claude"),
            "{saved_as}: the layout goes on writing the pane as what it was"
        );
    }
    // The configuration folder the session was recorded under is the one it is started with.
    let tab = saved_agent_tab(
        "claude",
        "",
        Some(AgentRecordV1 {
            home: Some(r"C:\work\second-config".to_owned()),
            ..claude_record()
        }),
    );
    let seed = revived_seed(&tab, RESUMING);
    let (born, started) = birth_here(&seed, "", &every_row).expect("every row is answered");
    let row = profiles::row_of(&born.profile).expect("the claude row is shipped");
    let mut command = shell_integration::shell_command(
        &row,
        &profiles::ShellProgram::Native,
        &[],
        shell_integration::Scripts::installed(),
        &bt_pty::SystemShellEnvironment,
    );
    compose_resume(&mut command, &born, &started, &row, &started_program(&row));
    assert!(command.environment.contains(&(
        OsString::from("CLAUDE_CONFIG_DIR"),
        OsString::from(r"C:\work\second-config")
    )));
}

/// RED (A3d; the note's §2.5 and §2.6) — **a restore brings back the session and the resume,
/// and no standing**: a saved agent pane, revived with its session id and its record, is the same
/// session again and its child is born as the vendor's resume holding the record — but no run is
/// open until the resumed agent's own start, so a tool connection its child makes is a program in
/// the pane with no run's grants, and nothing waits on its fresh ledger.
///
/// MUTATION: open a run for a resume's child at its commit (the report's plant 4) and the
/// connection is bound to it.
#[test]
fn a_restored_resume_brings_back_its_session_and_no_grant() {
    let saved = bt_workbench::session::SessionId::parse("5ea55ed0000000000000000000a3d004")
        .expect("thirty-two hex digits");
    let mut tab = saved_agent_tab("claude", "", Some(claude_record()));
    if let LayoutNodeV1::Leaf(LeafNodeV1::Term(leaf)) = &mut tab.root {
        leaf.session = Some(saved.to_string());
    }
    let seed = revived_seed(&tab, RESUMING);
    let SeedAgent::Resume(resume) = &seed.agent else {
        panic!("the saved record is resumed: {:?}", seed.agent);
    };
    let mut registry = crate::test_support::fixture_registry();
    let session = readmitted_session(&mut registry, seed.saved_session).expect("readmitted");
    assert_eq!(session, saved, "the same session again");
    // The child `create_leaf_session` reserves for this seed's spawn.
    let token = registry
        .reserve_child(
            session,
            bt_workbench::session::ChildPurpose::Spawn,
            crate::tool_credential::mint_child_credentials(None).fresh,
            crate::agent_resume::child_program(Path::new("claude.exe")),
            Some(crate::agent_resume::resume_as_seed(resume)),
        )
        .expect("a readmitted session takes its first child");
    let incarnation = registry
        .commit_child(token, ChildLanding::Running)
        .expect("the token is the reservation")
        .incarnation;
    assert!(
        registry.is_resumed(session, incarnation),
        "born as the resume"
    );
    assert_eq!(
        registry
            .record(session, incarnation)
            .map(crate::agent_resume::persisted_record),
        Some(claude_record()),
        "holding the record"
    );
    assert_eq!(
        registry.run(session, incarnation),
        None,
        "no run is open before the agent's own start"
    );
    let connection = registry
        .connect(session, incarnation)
        .expect("a running child connects");
    assert_eq!(
        registry.connection(connection),
        bt_workbench::session::ConnectionStanding::ProgramInPane,
        "a program in the pane, with no run's grants"
    );
    assert_eq!(
        registry
            .child_attention_at(attention::Site {
                session,
                incarnation,
            })
            .map(|attention| attention.held_ledger().state()),
        Some(attention::State::Idle),
        "and nothing waits"
    );
}

/// RED (row 195) — **the switch off, a pane comes back as its shell**, exactly as before this
/// row: its own profile, its own folder, and its last typed line owed to its prompt, on Windows
/// and on a Mac alike (T-AGENT-RESUME-ON-MACOS). And on a platform this build does not resume on
/// (another Unix, which has no build), the same with the switch on.
///
/// MUTATION: drop `self.switch &&` from `Restore::resumes` and the switched-off pane is born as
/// the vendor's program.
#[test]
fn with_the_switch_off_a_recorded_pane_comes_back_as_its_shell() {
    for restore in [
        Restore {
            switch: false,
            platform: HostPlatform::Windows,
        },
        Restore {
            switch: false,
            platform: HostPlatform::MacOs,
        },
        Restore {
            switch: true,
            platform: HostPlatform::OtherUnix,
        },
        Restore::off(),
    ] {
        let tab = saved_agent_tab(
            profiles::fallback_profile_id(),
            "git status",
            Some(claude_record()),
        );
        let seed = revived_seed(&tab, restore);
        assert_eq!(seed.profile, profiles::fallback_profile_id(), "{restore:?}");
        assert_eq!(seed.agent, SeedAgent::None, "{restore:?}");
        assert_eq!(
            seed.cwd.as_ref().map(profiles::SeedPlace::path),
            Some(Path::new(r"C:\work\elsewhere")),
            "{restore:?}: the pane's own folder"
        );
        assert_eq!(seed.prefill.as_deref(), Some("git status"), "{restore:?}");
        assert_eq!(
            RegisteredChild::of(&seed.agent, Path::new("pwsh.exe")).record(),
            None,
            "{restore:?}"
        );
    }
    // And a record whose id is not a session is no resume, switch or no switch.
    let tab = saved_agent_tab(
        profiles::fallback_profile_id(),
        "",
        Some(AgentRecordV1 {
            resume_id: "--continue".to_owned(),
            ..claude_record()
        }),
    );
    assert_eq!(revived_seed(&tab, RESUMING).agent, SeedAgent::None);
}

/// RED (row 195) — **a resumed agent that exits before any hook has spoken from it did not come
/// back**: the pane is handed the shell it was, in the session's folder, and that shell's first
/// line says which session did not come back. The record is cleared, so the next restart does not
/// try again. No clock: Claude Code's refusal of an unknown id prints a sentence and exits 1
/// (measured 2026-11-02), which is this road's whole trigger.
///
/// MUTATION: in the registry's `AgentState::end`, answer the unheard arm with `failed: None` and
/// the line is not said: the banner assertion goes red.
#[test]
fn a_resumed_agent_that_exits_before_a_hook_hands_back_its_shell_with_one_line() {
    let seed = SeedAgent::Resume(crate::agent_resume::Resume {
        record: claude_record(),
        hand_back: Some(profiles::fallback_profile_id().to_owned()),
    });
    let mut child = RegisteredChild::of(&seed, Path::new("claude.exe"));
    let Some(ChildEnd::HandBack {
        profile,
        cwd,
        failed,
    }) = child.exit(ExitCause::Own)
    else {
        panic!("a resume that never ran hands back its shell");
    };
    assert_eq!(profile.as_deref(), Some(profiles::fallback_profile_id()));
    assert_eq!(cwd, FOLDER);
    assert_eq!(child.record(), None, "and the record is gone with it");
    let failed = CouldNotResume::of(failed.expect("a resume no hook spoke from did not come back"));
    // The hand-back's shell, born the way `Runtime::hand_back_shell` asks for it.
    let shell_seed = LeafSeed {
        agent: SeedAgent::CouldNotResume(failed),
        ..restart_seed(
            profiles::fallback_profile_id(),
            Some(profiles::SeedPlace::Carried(PathBuf::from(cwd))),
        )
    };
    let mut registry = crate::test_support::fixture_registry();
    let every_row =
        profiles::ProfilePrograms::with_only(&(0..profiles::count()).collect::<Vec<_>>());
    let wake = PtyWakeSignal::new(crate::headless::LoopEvents::default().proxy());
    let pane = create_leaf_session(
        LeafView {
            text_scale: TextScale::ACTUAL,
            metrics: fixture_cell_metrics(1.0, 16.0),
        },
        bt_render::SeatViewport::whole(800, 600),
        LeafId {
            tab: TabId(1),
            seat: SeatId(1),
        },
        Construction::New,
        &mut registry,
        &wake,
        Some(b"PS> ".as_slice()),
        &shell_seed,
        &every_row,
        "",
        FormulaSwitches::from_settings(&bt_persist::SettingsV1::default()),
        NonZeroUsize::new(1_000).unwrap(),
        true,
        &bt_pty::SystemShellEnvironment,
    )
    .expect("a pane with no shell behind it is born");
    let first = pane.session.terminal_model().terminal().visible_text()[0].clone();
    assert!(
        first.contains("[Folio]") && first.contains("Claude Code") && first.contains("0b9c7e1a"),
        "the shell's first line names the session that did not come back: {first:?}"
    );
    assert_eq!(
        pane.agent_record(&registry),
        None,
        "and the shell records nothing"
    );
    // A resume a hook spoke from ran: its end hands the shell back with nothing to say.
    let mut child = RegisteredChild::of(&seed, Path::new("claude.exe"));
    child.turn(
        attention_map::CLAUDE_CODE,
        &Heard {
            id: SESSION.to_owned(),
            cwd: FOLDER.to_owned(),
            home: None,
            launch: None,
        },
    );
    assert!(matches!(
        child.exit(ExitCause::Own),
        Some(ChildEnd::HandBack { failed: None, .. })
    ));
    // And the line, as the hand-back's seed says it.
    assert!(
        CouldNotResume {
            title: "Codex",
            id: SESSION.to_owned(),
        }
        .text()
        .contains("Codex session 0b9c7e1a")
    );
}

/// RED (row 195) — **a record ends with the agent's own exit, and `SessionEnd` ends nothing**: a
/// pane whose program is the agent records the session its `Stop` names; Claude Code's
/// `SessionEnd`, which also fires while the system is ending the agent, leaves it standing when it
/// says no reason a person chose (0.4.11 plan row 19); the child's own end clears it. A shell pane
/// that marks nothing records nothing at all.
///
/// MUTATION: in the registry's `AgentState::end`, keep the run's slot instead of ending it, and
/// the record outlives the agent's exit: the last assertion goes red.
#[test]
fn a_record_is_cleared_by_the_agents_own_exit_and_not_by_session_end() {
    let mut tabs = vec![ringing_tab(1, 2)];
    let seats = tabs[0].seats.terminals();
    let (agent, shell) = (seats[0], seats[1]);
    let mut capabilities = Vec::new();
    for (seat, program) in [(agent, "claude.exe"), (shell, "pwsh.exe")] {
        let pane = tabs[0]
            .sessions
            .get_mut(&seat)
            .expect("the fixture's seat holds a shell");
        pane.session.launch_for_test().program = Some(PathBuf::from(program));
        capabilities.push(crate::test_support::attended(pane));
    }
    let installed =
        attention_map::installed_rows(attention_map::ROWS, attention_map::CLAUDE_CODE, |_| true);
    let said = |capability: &str, event: &str, resume: Option<Heard>| attention_wire::Message {
        capability: capability.to_owned(),
        family: attention_map::CLAUDE_CODE.to_owned(),
        event: event.to_owned(),
        id: None,
        text: None,
        resume,
        another_client: false,
        ended: None,
        command: None,
        sent: None,
    };
    let heard = Heard {
        id: SESSION.to_owned(),
        cwd: FOLDER.to_owned(),
        home: None,
        launch: None,
    };
    let mut places = attention::Places::default();
    let now = Instant::now();
    let mut deliver = |tabs: &mut [TabState], message: attention_wire::Message| {
        crate::test_support::deliver_lines(
            tabs,
            1,
            on_a_screen(false),
            BOTH_NOTIFICATION_ROWS_ON,
            &mut places,
            &[message],
            &installed,
            now,
            None,
            &mut Vec::new(),
        )
    };
    let record = |tabs: &[TabState], seat: SeatId| {
        crate::test_support::attended_record(&tabs[0].sessions[&seat])
    };
    assert!(
        deliver(
            &mut tabs,
            said(&capabilities[0], "Stop", Some(heard.clone()))
        ),
        "a session named for the first time is owed to the layout"
    );
    assert_eq!(record(&tabs, agent), Some(claude_record()));
    assert!(
        !deliver(
            &mut tabs,
            said(&capabilities[0], "Stop", Some(heard.clone()))
        ),
        "the same session again changes nothing"
    );
    assert!(!deliver(
        &mut tabs,
        said(&capabilities[1], "Stop", Some(heard))
    ));
    assert_eq!(
        record(&tabs, shell),
        None,
        "a shell that marked no running command has no end to clear a typed agent's record at"
    );
    deliver(&mut tabs, said(&capabilities[0], "SessionEnd", None));
    assert_eq!(
        record(&tabs, agent),
        Some(claude_record()),
        "SessionEnd leaves the record standing"
    );
    assert_eq!(
        crate::test_support::attended_exit(&tabs[0].sessions[&agent], ExitCause::Own),
        Some(ChildEnd::Cleared)
    );
    assert_eq!(record(&tabs, agent), None, "the agent's own exit ends it");
}

/// A second made-up session id of the vendors' shape: the one a `/clear` or a `/resume` moves the
/// agent to.
const NEXT_SESSION: &str = "1c2d3e4f-5a6b-4c7d-8e9f-0a1b2c3d4e5f";

/// **Claude Code's `SessionStart` payload** for `session`, from `source`, on the fields the hooks
/// reference names (code.claude.com/docs/en/hooks: the common `session_id`, `transcript_path`,
/// `cwd`, `hook_event_name`, and its own `source`).
fn session_start(session: &str, source: &str) -> serde_json::Value {
    serde_json::json!({
        "session_id": session,
        "transcript_path": format!(r"{FOLDER}\{session}.jsonl"),
        "cwd": FOLDER,
        "hook_event_name": "SessionStart",
        "source": source,
    })
}

/// **Claude Code's `SessionEnd` payload** for `session`, ended for `reason`.
fn session_end(session: &str, reason: &str) -> serde_json::Value {
    serde_json::json!({
        "session_id": session,
        "transcript_path": format!(r"{FOLDER}\{session}.jsonl"),
        "cwd": FOLDER,
        "hook_event_name": "SessionEnd",
        "reason": reason,
    })
}

/// A one-pane tab whose pane's program is Claude Code — born as `resume` when one is given — and
/// the capability its hooks speak with.
fn a_claude_pane(resume: Option<&crate::agent_resume::Resume>) -> (Vec<TabState>, SeatId, String) {
    a_pane_of("claude.exe", resume)
}

/// A one-pane tab whose pane's program is `program`, its child reserved as `resume`.
fn a_pane_of(
    program: &str,
    resume: Option<&crate::agent_resume::Resume>,
) -> (Vec<TabState>, SeatId, String) {
    let mut tabs = vec![ringing_tab(1, 1)];
    let seat = tabs[0].seats.terminals()[0];
    let pane = tabs[0]
        .sessions
        .get_mut(&seat)
        .expect("the fixture's seat holds a shell");
    pane.session.launch_for_test().program = Some(PathBuf::from(program));
    let capability = crate::test_support::attended_resuming(pane, resume);
    (tabs, seat, capability)
}

/// The record the layout would write for the one pane of `tabs`.
fn record_of(tabs: &[TabState], seat: SeatId) -> Option<AgentRecordV1> {
    crate::test_support::attended_record(&tabs[0].sessions[&seat])
}

/// The one pane's child ended by itself: what its end asks of the pane.
fn own_exit(tabs: &[TabState], seat: SeatId) -> Option<ChildEnd> {
    crate::test_support::attended_exit(&tabs[0].sessions[&seat], ExitCause::Own)
}

/// **One Claude Code hook, as the verb reads its payload and the window takes the line** —
/// `attention_wire::message_for`, the verb's own reading, then `deliver_attention` — sent from
/// outside any numbered command. Whether the pane's record changed.
fn claude_says(
    tabs: &mut [TabState],
    capability: &str,
    event: &str,
    payload: &serde_json::Value,
) -> bool {
    hook_says(tabs, capability, attention_map::CLAUDE_CODE, event, payload)
}

/// [`claude_says`], for a hook sent inside the shell's command number `command`
/// (`FOLIO_COMMAND`).
fn claude_says_in(
    tabs: &mut [TabState],
    capability: &str,
    command: u64,
    event: &str,
    payload: &serde_json::Value,
) -> bool {
    hook_sent(
        tabs,
        capability,
        attention_map::CLAUDE_CODE,
        event,
        payload,
        Some(command),
        None,
    )
}

/// [`claude_says`], for a hook of `family`'s.
fn hook_says(
    tabs: &mut [TabState],
    capability: &str,
    family: &str,
    event: &str,
    payload: &serde_json::Value,
) -> bool {
    hook_sent(tabs, capability, family, event, payload, None, None)
}

/// **One hook of `family`'s, sent inside command `command` at machine tick `sent`** (`None`: the
/// next tick of the test's clock, `test_support::next_sent`).
fn hook_sent(
    tabs: &mut [TabState],
    capability: &str,
    family: &str,
    event: &str,
    payload: &serde_json::Value,
    command: Option<u64>,
    sent: Option<u64>,
) -> bool {
    let installed = attention_map::installed_rows(attention_map::ROWS, family, |_| true);
    let mut message =
        attention_wire::message_for(capability.to_owned(), family, event, Some(payload));
    message.command = command;
    message.sent = sent;
    crate::test_support::deliver_lines(
        tabs,
        1,
        on_a_screen(false),
        BOTH_NOTIFICATION_ROWS_ON,
        &mut attention::Places::default(),
        &[message],
        &installed,
        Instant::now(),
        None,
        &mut Vec::new(),
    )
}

/// RED (0.4.11 plan row 19) — **an agent is recorded at its session's start, follows its session,
/// and is ended by the person's `/exit`**, through the verb's reading of each payload and the
/// window's delivery: Claude Code's `SessionStart` records the session before any turn has ended;
/// a compaction's start (the same id) changes nothing; a `/clear` — `SessionEnd` `clear`, then the
/// next session's start — moves the record to the next session; the system's end (`other`) leaves
/// it; a typed `/exit` (`prompt_input_exit`) of a session the pane no longer records leaves it, and
/// of the recorded one clears it at once.
///
/// MUTATIONS: plant `plant-k19-P1.py` (`attention_map::names_a_session` answers only a turn end's
/// session), and the start records nothing: the first assertion goes red. Drop the `left` arm in
/// `deliver_attention`, and the record outlives the person's `/exit`: the last one goes red.
#[test]
fn an_agent_is_recorded_at_its_sessions_start_and_ended_by_the_persons_exit() {
    let (mut tabs, seat, capability) = a_claude_pane(None);
    let record = |tabs: &[TabState]| record_of(tabs, seat);
    assert!(
        claude_says(
            &mut tabs,
            &capability,
            "SessionStart",
            &session_start(SESSION, "startup")
        ),
        "a session's start is owed to the layout"
    );
    assert_eq!(
        record(&tabs),
        Some(claude_record()),
        "recorded before any turn has ended"
    );
    assert!(
        !claude_says(
            &mut tabs,
            &capability,
            "SessionStart",
            &session_start(SESSION, "compact")
        ),
        "a compaction keeps its session"
    );
    assert!(
        !claude_says(
            &mut tabs,
            &capability,
            "SessionEnd",
            &session_end(SESSION, "clear")
        ),
        "a /clear's end leaves the record to the next session's start"
    );
    assert_eq!(record(&tabs), Some(claude_record()));
    assert!(claude_says(
        &mut tabs,
        &capability,
        "SessionStart",
        &session_start(NEXT_SESSION, "clear")
    ));
    assert_eq!(
        record(&tabs).map(|record| record.resume_id),
        Some(NEXT_SESSION.to_owned()),
        "the record follows the agent to its next session"
    );
    assert!(!claude_says(
        &mut tabs,
        &capability,
        "SessionEnd",
        &session_end(NEXT_SESSION, "other")
    ));
    assert!(
        record(&tabs).is_some(),
        "the system's end, which says `other`, leaves the record"
    );
    assert!(!claude_says(
        &mut tabs,
        &capability,
        "SessionEnd",
        &session_end(SESSION, "prompt_input_exit")
    ));
    assert!(
        record(&tabs).is_some(),
        "the end of a session the pane no longer records leaves the one it does"
    );
    assert!(
        claude_says(
            &mut tabs,
            &capability,
            "SessionEnd",
            &session_end(NEXT_SESSION, "prompt_input_exit")
        ),
        "the person's /exit is owed to the layout"
    );
    assert_eq!(record(&tabs), None, "the person's /exit ends the record");
    // A pane whose program is the agent and was no resume (an agent profile's tab): its exit after
    // the `/exit` finds nothing left to clear (the review's S5).
    assert_eq!(
        own_exit(&tabs, seat),
        Some(ChildEnd::Unchanged),
        "the agent's exit after its /exit has nothing left to clear"
    );
}

/// RED (0.4.11 plan row 19) — **a resume is known to have run by its own `SessionStart`, and a
/// refused one's `SessionEnd` does not say it ran**: Claude Code refusing an id it does not know
/// fires no `SessionStart` and a `SessionEnd` whose reason is `other` (the row's report §3), and
/// the agent's exit then hands the pane its shell with the could-not-resume line; a resume whose
/// start was heard hands it back with no line — also after the person's `/exit` already cleared
/// the record, in the resumed session's folder.
///
/// MUTATIONS: in the registry's fold, mark the resume heard for every line (not only one that
/// names a conversation), and the refused resume's end reads as an agent that ran: the first case
/// goes red. In `AgentState::end`, take the hand-back's folder from the record again, and a
/// hand-back after `/exit` is born nowhere: the last case goes red.
#[test]
fn a_resume_is_heard_by_its_start_and_a_refused_ones_end_says_nothing() {
    let resume = crate::agent_resume::Resume {
        record: claude_record(),
        hand_back: Some(profiles::fallback_profile_id().to_owned()),
    };
    for (what, said, fails) in [
        (
            "a refused resume",
            vec![("SessionEnd", session_end(SESSION, "other"))],
            true,
        ),
        (
            "a resume that loaded",
            vec![("SessionStart", session_start(SESSION, "resume"))],
            false,
        ),
        (
            "a resume the person left",
            vec![
                ("SessionStart", session_start(SESSION, "resume")),
                ("SessionEnd", session_end(SESSION, "prompt_input_exit")),
            ],
            false,
        ),
    ] {
        let (mut tabs, seat, capability) = a_claude_pane(Some(&resume));
        for (event, payload) in &said {
            claude_says(&mut tabs, &capability, event, payload);
        }
        let Some(ChildEnd::HandBack {
            profile,
            cwd,
            failed,
        }) = own_exit(&tabs, seat)
        else {
            panic!("{what}: the agent's exit hands the pane its shell");
        };
        assert_eq!(
            profile.as_deref(),
            Some(profiles::fallback_profile_id()),
            "{what}"
        );
        assert_eq!(cwd, FOLDER, "{what}: in the session's folder");
        assert_eq!(failed.is_some(), fails, "{what}: the line");
        assert_eq!(
            record_of(&tabs, seat),
            None,
            "{what}: and the record is gone"
        );
    }
}

/// A third made-up session id of the vendors' shape: the one a fork or a second `/resume` moves
/// the agent to.
const THIRD_SESSION: &str = "2d3e4f5a-6b7c-4d8e-9f0a-1b2c3d4e5f6a";

/// Another folder, for a session the agent moved to after it `cd`'d.
const ELSEWHERE: &str = r"C:\work\elsewhere";

/// A one-pane tab whose pane's program is a shell, and the capability its hooks speak with.
fn a_shell_pane() -> (Vec<TabState>, SeatId, String) {
    a_pane_of("pwsh.exe", None)
}

/// **The shell in `seat` writes `bytes`** — its prompts and its marks (`OSC 133`) — and the drain
/// tells the registry what they marked (`runtime::terminal::tell_the_registry`). Whether a record
/// moved.
fn shell_writes(tabs: &mut [TabState], seat: SeatId, bytes: &[u8]) -> bool {
    tabs[0]
        .sessions
        .get_mut(&seat)
        .expect("the pane")
        .session
        .feed_locally(bytes)
        .expect("the marks parse");
    crate::test_support::tell_attended(tabs)
}

/// **A prompt, a typed `claude`, and its execution as Folio's command number `number`** — the
/// marks a shell with Folio's integration writes (`OSC 133;C;folio=<n>`).
fn typed_as_command(word: &str, number: u64) -> Vec<u8> {
    format!("\x1b]133;A\x07PS> \x1b]133;B\x07{word}\r\n\x1b]133;C;folio={number}\x07").into_bytes()
}

/// The typed command finished, and the shell's next prompt.
const COMMAND_DONE: &[u8] = b"\x1b]133;D;0\x07\x1b]133;A\x07PS> ";

/// RED (0.4.11 plan row 19, the review's M2) — **the owner's own road: `claude` typed in a shell
/// pane, an in-session `/resume`, then `/exit`**, through the verb's reading of each payload and
/// the window's delivery. The start of the typed command's session records it; the `/resume` —
/// `SessionEnd` `resume` of the first session and the picked one's `SessionStart` `resume`, sent
/// in that order and delivered in either, since two hooks' processes reach the window in either
/// (the note's §5 case 20, crossed) — moves the record to the picked session, keeping the run's
/// folder; the person's `/exit` clears it while the shell's command is still running, before the
/// shell's next prompt says the command ended.
///
/// MUTATIONS: plant P4 of T-05-05B (a `Moved` ends the run as a `Left` does), and the picked
/// session opens a new run whose folder is its own: both orders go red at the `/resume`'s
/// assertion. Insert each line at the end of the run's log instead of at its send stamp, and the
/// picked start delivered first is foreign for good: the start-first order goes red there too.
#[test]
fn a_claude_typed_in_a_shell_is_recorded_at_its_start_moved_by_its_resume_and_ended_by_its_exit() {
    for start_first in [false, true] {
        let order = if start_first {
            "the picked session's start first"
        } else {
            "the first session's end first"
        };
        let (mut tabs, seat, capability) = a_shell_pane();
        let record = |tabs: &[TabState]| record_of(tabs, seat);
        assert!(
            !claude_says(
                &mut tabs,
                &capability,
                "SessionStart",
                &session_start(SESSION, "startup")
            ),
            "{order}: a start outside a numbered command is pane-level"
        );
        shell_writes(&mut tabs, seat, &typed_as_command("claude", 1));
        assert!(
            claude_says_in(
                &mut tabs,
                &capability,
                1,
                "SessionStart",
                &session_start(SESSION, "startup")
            ),
            "{order}: the typed command's start is owed to the layout"
        );
        assert_eq!(
            record(&tabs),
            Some(claude_record()),
            "{order}: recorded before any turn has ended"
        );
        let mut picked = session_start(NEXT_SESSION, "resume");
        picked["cwd"] = serde_json::json!(ELSEWHERE);
        // The end is sent first, the start after it: their stamps say so whatever order the
        // window hears them in.
        let ended_at = crate::test_support::next_sent();
        let started_at = crate::test_support::next_sent();
        let resume: [(&str, serde_json::Value, u64); 2] = if start_first {
            [
                ("SessionStart", picked, started_at),
                ("SessionEnd", session_end(SESSION, "resume"), ended_at),
            ]
        } else {
            [
                ("SessionEnd", session_end(SESSION, "resume"), ended_at),
                ("SessionStart", picked, started_at),
            ]
        };
        for (event, payload, sent) in &resume {
            hook_sent(
                &mut tabs,
                &capability,
                attention_map::CLAUDE_CODE,
                event,
                payload,
                Some(1),
                Some(*sent),
            );
        }
        assert_eq!(
            record(&tabs),
            Some(AgentRecordV1 {
                resume_id: NEXT_SESSION.to_owned(),
                ..claude_record()
            }),
            "{order}: the /resume moves the record to the picked session, in the run's folder"
        );
        assert!(
            claude_says_in(
                &mut tabs,
                &capability,
                1,
                "SessionEnd",
                &session_end(NEXT_SESSION, "prompt_input_exit")
            ),
            "{order}: the person's /exit is owed to the layout"
        );
        assert_eq!(
            record(&tabs),
            None,
            "{order}: the /exit ends the record while the command still runs"
        );
        assert!(
            !shell_writes(&mut tabs, seat, COMMAND_DONE),
            "{order}: and the shell's next prompt has nothing left to end"
        );
    }
}

/// RED (0.4.11 plan row 19, the review's S5; the note's §5 case 7) — **a fork's start is a
/// conversation the pane's run is not in, and a `/resume` of another conversation moves the
/// record**: a fork's `SessionStart` (`fork`, a new id) while the pane's conversation is open,
/// with no end of it before, is a second conversation's start — foreign, as a second agent's in
/// the same scope is (decided by A3c, the note's §7) — and leaves the record; a `/resume` of
/// another conversation — `SessionEnd` `resume`, then its `SessionStart` `resume` — replaces it,
/// owed to the layout, and the folder stays the run's.
///
/// MUTATION: in the fold, take any start while a conversation is open as current, and the fork
/// replaces the pane's session: the second assertion goes red.
#[test]
fn a_fork_is_no_move_and_a_resume_of_another_conversation_moves_the_record() {
    let (mut tabs, seat, capability) = a_claude_pane(None);
    let session_of =
        |tabs: &[TabState]| record_of(tabs, seat).map(|record| (record.resume_id, record.cwd));
    assert!(claude_says(
        &mut tabs,
        &capability,
        "SessionStart",
        &session_start(SESSION, "startup")
    ));
    assert!(
        !claude_says(
            &mut tabs,
            &capability,
            "SessionStart",
            &session_start(NEXT_SESSION, "fork")
        ),
        "a fork with no end of the open conversation is not owed to the layout"
    );
    assert_eq!(
        session_of(&tabs),
        Some((SESSION.to_owned(), FOLDER.to_owned())),
        "the fork's start leaves the pane's session"
    );
    assert!(
        !claude_says(
            &mut tabs,
            &capability,
            "SessionEnd",
            &session_end(SESSION, "resume")
        ),
        "a /resume's end leaves the record to the picked session's start"
    );
    let mut picked = session_start(THIRD_SESSION, "resume");
    picked["cwd"] = serde_json::json!(ELSEWHERE);
    assert!(claude_says(&mut tabs, &capability, "SessionStart", &picked));
    assert_eq!(
        session_of(&tabs),
        Some((THIRD_SESSION.to_owned(), FOLDER.to_owned())),
        "the /resume of another conversation replaces it, in the run's folder"
    );
}

/// RED (0.4.11 plan row 19, the review's S4; the note's §5 case 15) — **the late end of a run
/// the person `/exit`ed leaves the same session's next run**: `claude` typed in a shell as
/// command 1, its session started, and the person's `/exit`; the shell's next prompt ends the run
/// and its record; `claude --resume` of the same session typed as command 2 opens a new run its
/// start records; then command 1's `SessionEnd` `prompt_input_exit`, carrying command 1's number,
/// reaches the window late. It ends nothing — command 1 has ended, so the line is pane-level —
/// and command 2's own `/exit` clears the record.
///
/// MUTATION: plant P1 of T-05-05B (a line placed in the command running when it arrives, not by
/// its number), and command 1's late `/exit` ends command 2's run: the assertion after it goes
/// red.
#[test]
fn the_late_end_of_an_exited_run_leaves_the_same_sessions_next_run() {
    let (mut tabs, seat, capability) = a_shell_pane();
    let record = |tabs: &[TabState]| record_of(tabs, seat);
    shell_writes(&mut tabs, seat, &typed_as_command("claude", 1));
    assert!(claude_says_in(
        &mut tabs,
        &capability,
        1,
        "SessionStart",
        &session_start(SESSION, "startup")
    ));
    // The person types `/exit`; its `SessionEnd` is on its way. The shell's next prompt comes
    // first, and the drain tells the registry the command ended.
    assert!(
        shell_writes(&mut tabs, seat, COMMAND_DONE),
        "the first run's command ended, and its record with it"
    );
    assert_eq!(record(&tabs), None, "the first run's command ended");
    shell_writes(&mut tabs, seat, &typed_as_command("claude --resume", 2));
    assert!(
        claude_says_in(
            &mut tabs,
            &capability,
            2,
            "SessionStart",
            &session_start(SESSION, "resume")
        ),
        "the second run's start records the same session"
    );
    assert!(
        !claude_says_in(
            &mut tabs,
            &capability,
            1,
            "SessionEnd",
            &session_end(SESSION, "prompt_input_exit")
        ),
        "the first run's late /exit is owed nothing"
    );
    assert_eq!(
        record(&tabs),
        Some(claude_record()),
        "the first run's late /exit leaves the second run's record"
    );
    assert!(
        claude_says_in(
            &mut tabs,
            &capability,
            2,
            "SessionEnd",
            &session_end(SESSION, "prompt_input_exit")
        ),
        "the second run's own /exit is owed to the layout"
    );
    assert_eq!(record(&tabs), None, "and it ends the record");
}

/// RED (C1; the session-identity note's §5 case 18a) — **the hook overtakes the terminal**:
/// command 2's first hook, carrying number 2, reaches the window while command 1 still runs and
/// before the shell's mark 2 is parsed. It is held — it opens nothing in command 1 and records
/// nothing — and the drain that parses command 1's end and mark 2 places it in command 2, where
/// it opens the run and records its session. A hook whose number the shell skipped (mark 3
/// parsed, no mark 2) is pane-level and records nothing.
///
/// MUTATION: plant P1 of T-05-05B (a line placed in the shell's running command by its arrival
/// instead of by its number), and command 2's start is recorded at once, in command 1: the first
/// assertion goes red.
#[test]
fn a_hook_that_overtakes_its_commands_mark_waits_for_it() {
    let (mut tabs, seat, capability) = a_shell_pane();
    shell_writes(&mut tabs, seat, &typed_as_command("vim notes.txt", 1));
    assert!(
        !claude_says_in(
            &mut tabs,
            &capability,
            2,
            "SessionStart",
            &session_start(SESSION, "startup")
        ),
        "a line for a command not marked yet is held"
    );
    assert_eq!(
        record_of(&tabs, seat),
        None,
        "and opens nothing in command 1"
    );
    let mut next = COMMAND_DONE.to_vec();
    next.extend_from_slice(&typed_as_command("claude", 2));
    assert!(
        shell_writes(&mut tabs, seat, &next),
        "the mark that names it places it, and its start is owed to the layout"
    );
    assert_eq!(record_of(&tabs, seat), Some(claude_record()));

    let (mut tabs, seat, capability) = a_shell_pane();
    shell_writes(&mut tabs, seat, &typed_as_command("vim notes.txt", 1));
    assert!(!claude_says_in(
        &mut tabs,
        &capability,
        2,
        "SessionStart",
        &session_start(SESSION, "startup")
    ));
    let mut skipped = COMMAND_DONE.to_vec();
    skipped.extend_from_slice(&typed_as_command("claude", 3));
    assert!(
        !shell_writes(&mut tabs, seat, &skipped),
        "a number the shell skipped is pane-level"
    );
    assert_eq!(record_of(&tabs, seat), None);
}

/// RED (C1; the session-identity note's §5 case 19) — **one drain, a notification, its command's
/// end and the next command's start**: an `OSC 9` row printed by command 1, command 1's end and
/// command 2's start parsed in one drain. The row was parsed while command 1 ran (the terminal
/// says so, `TerminalNotification::command`), so it belongs to command 1, which has ended by the
/// time the drain tells the registry: it opens nothing in command 2, and command 1's run, which
/// only that row would have opened, is never opened. The same row while its command still runs
/// opens an anonymous run, which command 2's start then does.
///
/// MUTATION: in `runtime::terminal::tell_the_registry`, tell the row with the shell's running
/// command at the drain's end (`agent_resume::running_command`) instead of the one the terminal
/// parsed it under, and the row opens a run in command 2: the first assertion goes red.
#[test]
fn a_notification_of_a_command_that_ended_in_the_same_drain_opens_nothing() {
    let run_of = |tabs: &[TabState], seat: SeatId| {
        let pane = &tabs[0].sessions[&seat];
        let crate::PaneChild::Committed(incarnation) = pane.child else {
            unreachable!("an attended pane shows its child")
        };
        crate::test_support::with_attended(|registry| registry.run(pane.identity, incarnation))
    };
    // What the drain does with one turn's bytes: parse them, then tell the registry the marks and
    // the rows its terminal parsed.
    let drain = |tabs: &mut [TabState], seat: SeatId, bytes: &[u8]| {
        let leaf = &mut tabs[0].sessions.get_mut(&seat).expect("the pane").session;
        leaf.feed_locally(bytes).expect("the bytes parse");
        let notifications: Vec<_> = leaf
            .terminal_for_test()
            .take_notifications()
            .into_iter()
            .map(|notification| (seat, notification))
            .collect();
        let mut released = Vec::new();
        crate::test_support::with_attended(|registry| {
            crate::runtime::terminal::tell_the_registry(
                &mut tabs[0],
                registry,
                &notifications,
                &mut released,
            )
        });
        notifications
    };
    let (mut tabs, seat, capability) = a_shell_pane();
    let mut bytes = typed_as_command("codex", 1);
    bytes.extend_from_slice(b"\x1b]9;done\x07");
    bytes.extend_from_slice(COMMAND_DONE);
    bytes.extend_from_slice(&typed_as_command("claude", 2));
    let rows = drain(&mut tabs, seat, &bytes);
    assert_eq!(
        rows.iter()
            .map(|(_, row)| row.command.and_then(|command| command.shell_number))
            .collect::<Vec<_>>(),
        [Some(1)],
        "the row was parsed while command 1 ran"
    );
    assert_eq!(
        run_of(&tabs, seat),
        None,
        "it opens nothing in command 2, and command 1's run is never opened"
    );
    assert!(claude_says_in(
        &mut tabs,
        &capability,
        2,
        "SessionStart",
        &session_start(SESSION, "startup")
    ));
    assert!(
        run_of(&tabs, seat).is_some(),
        "command 2's start opens its run"
    );

    let (mut tabs, seat, _) = a_shell_pane();
    let mut bytes = typed_as_command("codex", 1);
    bytes.extend_from_slice(b"\x1b]9;done\x07");
    drain(&mut tabs, seat, &bytes);
    assert!(
        run_of(&tabs, seat).is_some(),
        "a row of a command that still runs opens an anonymous run"
    );
}

/// RED (C1; the session-identity note's invariant I4) — **after an agent's end, its bound
/// connection is refused and the shell's capability still answers**: `claude` typed in a shell,
/// its session started, and a tool connection made while its run is open is bound to that run.
/// The person's `/exit` ends the run: the connection is gone, a connection made now is a program
/// in the pane with none of the old run's standing, and the pane's capability — the shell's,
/// which lives on — still resolves to the same current child.
///
/// MUTATION: in `Registry::follow_runs`, keep a connection whose run ended, and the old
/// connection still stands for the run: the second assertion goes red.
#[test]
fn after_an_agents_end_its_bound_connection_is_refused_and_the_shells_capability_still_answers() {
    let (mut tabs, seat, capability) = a_shell_pane();
    let pane = &tabs[0].sessions[&seat];
    let identity = pane.identity;
    let crate::PaneChild::Committed(incarnation) = pane.child else {
        unreachable!("an attended pane shows its child")
    };
    shell_writes(&mut tabs, seat, &typed_as_command("claude", 1));
    assert!(claude_says_in(
        &mut tabs,
        &capability,
        1,
        "SessionStart",
        &session_start(SESSION, "startup")
    ));
    let (connection, run) = crate::test_support::with_attended(|registry| {
        let connection = registry
            .connect(identity, incarnation)
            .expect("a running child connects");
        (connection, registry.run(identity, incarnation))
    });
    let run = run.expect("the start opened a run");
    assert_eq!(
        crate::test_support::with_attended(|registry| registry.connection(connection)),
        bt_workbench::session::ConnectionStanding::Run(run),
        "the connection is bound to the open run"
    );
    assert!(claude_says_in(
        &mut tabs,
        &capability,
        1,
        "SessionEnd",
        &session_end(SESSION, "prompt_input_exit")
    ));
    crate::test_support::with_attended(|registry| {
        assert_eq!(
            registry.connection(connection),
            bt_workbench::session::ConnectionStanding::Gone,
            "the ended run's connection is refused"
        );
        let after = registry
            .connect(identity, incarnation)
            .expect("the shell still runs");
        assert_eq!(
            registry.connection(after),
            bt_workbench::session::ConnectionStanding::ProgramInPane,
            "a new connection has none of the old run's standing"
        );
        let resolved = registry
            .by_attention(
                bt_workbench::session::AttentionCap::parse(&capability)
                    .expect("the capability as the child was told it"),
            )
            .expect("the shell's capability still answers");
        assert_eq!(
            (resolved.incarnation, resolved.phase),
            (incarnation, bt_workbench::session::ChildPhase::Current)
        );
    });
}

/// **Claude Code's `UserPromptSubmit` payload** for `session`: the hook that begins a turn.
fn prompt_submit(session: &str) -> serde_json::Value {
    serde_json::json!({
        "session_id": session,
        "transcript_path": format!(r"{FOLDER}\{session}.jsonl"),
        "cwd": FOLDER,
        "hook_event_name": "UserPromptSubmit",
        "prompt": "go on",
    })
}

/// The session façade of the one pane of `tabs` (A15).
fn facade_of(tabs: &[TabState], seat: SeatId) -> &crate::ShellSession {
    &tabs[0].sessions[&seat].session
}

/// RED (T-05-13, A15; Q37's fourth invariant through the session façade) — **an agent's exit
/// ends its run's access while the shell lives on, as the façade reads it**: `claude` typed in a
/// shell pane, its run opened and a turn under way, a connection bound to the run. The person's
/// `/exit` and the command's end, each through the façade's own roads (its output, the reaper's
/// `settle_turn_command`): the façade reads no agent turn any more, it still
/// takes the shell's output and marks, and the registry refuses the ended run's connection while
/// the shell's own child stands, the same current one.
///
/// MUTATION: plant P5 of T-05-13 (the façade's `settle_agent_turn_command` keeps the typed agent's
/// turns past its command's end), and the façade still reads the agent's turn after the exit:
/// the fourth assertion goes red.
#[test]
fn an_agents_exit_ends_its_runs_access_and_the_facade_keeps_the_shell() {
    let (mut tabs, seat, capability) = a_shell_pane();
    let pane = &tabs[0].sessions[&seat];
    let identity = pane.identity;
    let crate::PaneChild::Committed(incarnation) = pane.child else {
        unreachable!("an attended pane shows its child")
    };
    shell_writes(&mut tabs, seat, &typed_as_command("claude", 1));
    assert!(claude_says_in(
        &mut tabs,
        &capability,
        1,
        "SessionStart",
        &session_start(SESSION, "startup")
    ));
    claude_says_in(
        &mut tabs,
        &capability,
        1,
        "UserPromptSubmit",
        &prompt_submit(SESSION),
    );
    let connection = crate::test_support::with_attended(|registry| {
        registry
            .connect(identity, incarnation)
            .expect("a running child connects")
    });
    assert!(
        facade_of(&tabs, seat)
            .session_facts(false, true)
            .turn
            .is_some(),
        "the fixture's own precondition: the typed agent's turn is under way"
    );
    assert!(claude_says_in(
        &mut tabs,
        &capability,
        1,
        "SessionEnd",
        &session_end(SESSION, "prompt_input_exit")
    ));
    shell_writes(&mut tabs, seat, COMMAND_DONE);
    tabs[0]
        .sessions
        .get_mut(&seat)
        .expect("the pane")
        .session
        .settle_agent_turn_command();
    assert!(
        facade_of(&tabs, seat)
            .session_facts(false, true)
            .turn
            .is_none(),
        "the agent's exit and its command's end leave the façade no agent turn"
    );
    let marks = facade_of(&tabs, seat)
        .terminal_model()
        .command_marks_revision();
    shell_writes(&mut tabs, seat, &typed_as_command("dir", 2));
    assert!(
        facade_of(&tabs, seat)
            .terminal_model()
            .command_marks_revision()
            > marks,
        "the shell lives on: the façade still takes its output and its marks"
    );
    crate::test_support::with_attended(|registry| {
        assert_eq!(
            registry.connection(connection),
            bt_workbench::session::ConnectionStanding::Gone,
            "the ended run's connection is refused"
        );
        let resolved = registry
            .by_attention(
                bt_workbench::session::AttentionCap::parse(&capability)
                    .expect("the capability as the child was told it"),
            )
            .expect("the shell's capability still answers");
        assert_eq!(
            (resolved.incarnation, resolved.phase),
            (incarnation, bt_workbench::session::ChildPhase::Current),
            "the shell's child is the same current one"
        );
    });
}

/// RED (0.4.11 plan row 19, the review's S5 and N3) — **a start from another vendor, or from
/// inside the pane's agent, names no session of the pane's**: codex's `SessionStart` reaching a
/// pane whose program is Claude Code (a `codex` the agent started) records nothing, and neither
/// does a Claude Code start whose payload carries `agent_id` — a subagent's or an in-process
/// teammate's. The pane's own start then records as ever.
///
/// MUTATION: plant `plant-k19-P5.py` (drop the `nested` filter in `attention_wire::message_for`),
/// and the teammate's start names the pane's session: the third assertion goes red.
#[test]
fn a_start_from_another_vendor_or_inside_the_agent_names_no_session() {
    let (mut tabs, seat, capability) = a_claude_pane(None);
    let record = |tabs: &[TabState]| record_of(tabs, seat);
    let codex_start = serde_json::json!({
        "session_id": SESSION,
        "transcript_path": format!(r"{FOLDER}\{SESSION}.jsonl"),
        "cwd": FOLDER,
        "hook_event_name": "SessionStart",
        "source": "startup",
        "model": "gpt-5",
        "permission_mode": "default",
    });
    assert!(
        !hook_says(
            &mut tabs,
            &capability,
            attention_map::CODEX,
            "session-start",
            &codex_start
        ),
        "codex's start in Claude Code's pane is refused"
    );
    assert_eq!(record(&tabs), None);
    let mut teammate = session_start(SESSION, "startup");
    teammate["agent_id"] = serde_json::json!("a1b2c3d4");
    assert!(
        !claude_says(&mut tabs, &capability, "SessionStart", &teammate),
        "a start inside the pane's agent names no session"
    );
    assert_eq!(record(&tabs), None);
    assert!(claude_says(
        &mut tabs,
        &capability,
        "SessionStart",
        &session_start(SESSION, "startup")
    ));
    assert_eq!(record(&tabs), Some(claude_record()));
}

/// **Claude Code's `Stop` payload** for `session`, in `cwd`.
fn stop(session: &str, cwd: &str) -> serde_json::Value {
    serde_json::json!({
        "session_id": session,
        "transcript_path": format!(r"{FOLDER}\{session}.jsonl"),
        "cwd": cwd,
        "hook_event_name": "Stop",
    })
}

/// **Claude Code's `PermissionRequest` payload** for `session`: the hook that raises a wait.
fn permission_request(session: &str) -> serde_json::Value {
    serde_json::json!({
        "session_id": session,
        "transcript_path": format!(r"{FOLDER}\{session}.jsonl"),
        "cwd": FOLDER,
        "hook_event_name": "PermissionRequest",
    })
}

/// What the one pane's child's clock owes the loop next.
fn deadline_of(tabs: &[TabState], seat: SeatId) -> Option<Instant> {
    crate::test_support::attended_attention(&tabs[0].sessions[&seat], |attention| {
        attention.next_expiry()
    })
    .flatten()
}

/// RED (A4; the session-identity note's §5 case 21, the window's half) — **a foreign agent's end
/// cannot clear the run's wait**: the agent in the pane asks for permission, and another
/// conversation's `SessionEnd` arrives on the pane's capability — an agent a command inside it
/// started, which left. Through the verb's reading of each payload and the window's delivery, the
/// end is the pane's line and not the run's, so it clears the pane's waits and the run's wait
/// stands, with its ten minutes, and the run with it — whether the end gave a reason its row
/// declares (`prompt_input_exit`), one no row declares (`other`, the system's), or none at all: the
/// reason decides only whether an end may end a run, never whose the end is (review T-05-05C
/// item 1).
///
/// MUTATION: drop the owner test from `strong_clear`'s `removes` (`bt-workbench`; the report's
/// plant 1) and the foreign end takes the run's wait; have `session_ended` read the id only for a
/// declared reason (plant 6) and the `other` and reasonless ends take it.
#[test]
fn a_foreign_agents_end_leaves_the_runs_wait_standing() {
    let mut reasonless = session_end(NEXT_SESSION, "");
    reasonless
        .as_object_mut()
        .expect("a payload is an object")
        .remove("reason");
    for (case, end) in [
        (
            "a declared reason",
            session_end(NEXT_SESSION, "prompt_input_exit"),
        ),
        (
            "a reason no row declares",
            session_end(NEXT_SESSION, "other"),
        ),
        ("no reason", reasonless),
    ] {
        let (mut tabs, seat, capability) = a_claude_pane(None);
        let _ = claude_says(
            &mut tabs,
            &capability,
            "SessionStart",
            &session_start(SESSION, "startup"),
        );
        let _ = claude_says(
            &mut tabs,
            &capability,
            "PermissionRequest",
            &permission_request(SESSION),
        );
        let asking = crate::test_support::attended_state(&tabs[0].sessions[&seat]);
        assert_ne!(
            asking,
            attention::State::Idle,
            "{case}: the fixture's own precondition: the run asks"
        );
        let run = crate::test_support::attended_run(&tabs[0].sessions[&seat]);
        assert!(
            run.is_some(),
            "{case}: the fixture's own precondition: a run is open"
        );
        let _ = claude_says(&mut tabs, &capability, "SessionEnd", &end);
        assert_eq!(
            crate::test_support::attended_state(&tabs[0].sessions[&seat]),
            asking,
            "{case}: another conversation's end is not the run's: its wait stands"
        );
        assert!(
            deadline_of(&tabs, seat).is_some(),
            "{case}: and so do its ten minutes"
        );
        assert_eq!(
            crate::test_support::attended_run(&tabs[0].sessions[&seat]),
            run,
            "{case}: and the run itself"
        );
        assert_eq!(
            record_of(&tabs, seat),
            Some(claude_record()),
            "{case}: and its record"
        );
    }
}

/// RED (A4; §5 case 22, the window's half) — **a run's end removes its waits**: the person's
/// `/exit` of the conversation the pane's agent is in ends the run, and the wait it raised goes in
/// that step, with its deadline — nothing is left for the ten minutes to retire.
///
/// MUTATION: drop the `run_ended` call from the registry's `follow_runs` (`bt-workbench`) and the
/// deadline outlives the run.
#[test]
fn the_runs_own_end_takes_its_wait_and_its_deadline() {
    let (mut tabs, seat, capability) = a_claude_pane(None);
    let _ = claude_says(
        &mut tabs,
        &capability,
        "SessionStart",
        &session_start(SESSION, "startup"),
    );
    let _ = claude_says(
        &mut tabs,
        &capability,
        "PermissionRequest",
        &permission_request(SESSION),
    );
    assert!(
        deadline_of(&tabs, seat).is_some(),
        "the fixture's own precondition: the wait's clock runs"
    );
    let _ = claude_says(
        &mut tabs,
        &capability,
        "SessionEnd",
        &session_end(SESSION, "prompt_input_exit"),
    );
    assert_eq!(
        crate::test_support::attended_state(&tabs[0].sessions[&seat]),
        attention::State::Idle,
        "the run's end took its wait"
    );
    assert_eq!(deadline_of(&tabs, seat), None, "and its deadline");
}

/// RED (row 195, review F2) — **a typed agent's record belongs to its command**: heard in the
/// shell's numbered command, kept while that command goes on even when its mark is retired under
/// it (an `ED 3` from the agent's own redraw, Clear scrollback, eviction), heard on there — a
/// `/clear` moves it — and ended by the shell's next prompt, which the drain tells the registry.
///
/// MUTATION: the registry's `observe_commands` ending a command whose mark is no longer held (the
/// mark retired read as the command's end), and the record is gone after the `ED 3`.
#[test]
fn a_typed_agents_record_ends_with_the_command_it_was_typed_as() {
    let (mut tabs, seat, capability) = a_shell_pane();
    let record = |tabs: &[TabState]| record_of(tabs, seat);
    shell_writes(&mut tabs, seat, &typed_as_command("claude", 1));
    assert!(claude_says_in(
        &mut tabs,
        &capability,
        1,
        "Stop",
        &stop(SESSION, FOLDER)
    ));
    assert_eq!(record(&tabs), Some(claude_record()));
    // The agent writes a screenful and more, then clears the scrollback (`ED 3`): the command's
    // mark, now in the scrollback, is retired while the command runs.
    let mut output = "agent output\r\n".repeat(200).into_bytes();
    output.extend_from_slice(b"\x1b[3J");
    assert!(
        !shell_writes(&mut tabs, seat, &output),
        "a retired mark with no newer one is no command's end"
    );
    assert!(
        tabs[0].sessions[&seat]
            .session
            .terminal_model()
            .command_marks()
            .is_empty(),
        "the ED 3 retired the running command's mark"
    );
    assert_eq!(record(&tabs), Some(claude_record()));
    assert!(!claude_says_in(
        &mut tabs,
        &capability,
        1,
        "SessionEnd",
        &session_end(SESSION, "clear")
    ));
    assert!(
        claude_says_in(
            &mut tabs,
            &capability,
            1,
            "SessionStart",
            &session_start(NEXT_SESSION, "clear")
        ),
        "and the same command is heard on"
    );
    assert_eq!(
        record(&tabs).map(|record| record.resume_id),
        Some(NEXT_SESSION.to_owned())
    );
    assert!(shell_writes(&mut tabs, seat, COMMAND_DONE));
    assert_eq!(record(&tabs), None, "the shell's next prompt ends it");
}

/// **The record is written with the layout and read back as it was** (row 195): `term_leaf`
/// writes the record the registry composes for the pane's child, and a pane whose agent was
/// resumed in it is written as the shell it hands back. Since schema 18 the leaf also carries the
/// pane's session id, as the registry spells it (the session-identity note's §2.7).
///
/// MUTATION: `term_leaf` writing `session: None`, and the last assertion goes red.
#[test]
fn the_layout_writes_a_panes_record_and_the_shell_it_was() {
    let resume = crate::agent_resume::Resume {
        record: claude_record(),
        hand_back: Some("gitbash".to_owned()),
    };
    let (mut tabs, seat, _) = a_claude_pane(Some(&resume));
    tabs[0]
        .sessions
        .get_mut(&seat)
        .expect("the pane")
        .session
        .launch_for_test()
        .profile = "claude".to_owned();
    let saved =
        crate::test_support::with_attended(|registry| tabs[0].term_leaf(registry, seat, false));
    assert_eq!(saved.agent.as_deref(), Some(&claude_record()));
    assert_eq!(saved.profile_id, "gitbash");
    let identity = tabs[0].sessions[&seat].identity;
    assert_eq!(
        saved.session.as_deref().and_then(SessionId::parse),
        Some(identity),
        "the pane's session id, written as the registry spells it"
    );
    assert!(
        saved
            .session
            .as_deref()
            .is_some_and(bt_persist::session_id_is_well_formed)
    );
}

/// RED (row 195, review F1, F7) — **one run, one vendor, one folder**: a shell's command is bound
/// to the first vendor heard inside it, so the `codex` an agent typed into PowerShell starts is
/// pane-level while the command runs; the same vendor's next conversation (a `/clear`) is taken;
/// and every conversation after the run's first keeps the folder and configuration folder the
/// session was filed under, wherever the agent has `cd`'d since. The shell's next command is a
/// new run, and may be another vendor's.
///
/// MUTATION: in the registry's `place`, take a line of another vendor into the command's run, and
/// the pane records the `codex exec` the typed `claude` started — the first assertion after it
/// goes red.
#[test]
fn a_typed_agents_record_is_its_first_vendors_and_keeps_its_first_folder() {
    let (mut tabs, seat, capability) = a_shell_pane();
    let record = |tabs: &[TabState]| record_of(tabs, seat);
    shell_writes(&mut tabs, seat, &typed_as_command("claude", 1));
    assert!(claude_says_in(
        &mut tabs,
        &capability,
        1,
        "Stop",
        &stop(SESSION, FOLDER)
    ));
    let exec = Heard {
        id: THIRD_SESSION.to_owned(),
        cwd: r"C:\work\resume\scratch".to_owned(),
        home: None,
        launch: None,
    };
    let codex_turn = |command: u64| attention_wire::Message {
        capability: capability.clone(),
        family: attention_map::CODEX.to_owned(),
        event: "stop".to_owned(),
        id: None,
        text: None,
        resume: Some(exec.clone()),
        another_client: false,
        ended: None,
        command: Some(command),
        sent: None,
    };
    let deliver = |tabs: &mut [TabState], message: attention_wire::Message| {
        crate::test_support::deliver_lines(
            tabs,
            1,
            on_a_screen(false),
            BOTH_NOTIFICATION_ROWS_ON,
            &mut attention::Places::default(),
            &[message],
            &attention_map::installed_rows(attention_map::ROWS, attention_map::CODEX, |_| true),
            Instant::now(),
            None,
            &mut Vec::new(),
        )
    };
    assert!(
        !deliver(&mut tabs, codex_turn(1)),
        "another vendor's turn inside the command is pane-level"
    );
    assert_eq!(record(&tabs), Some(claude_record()));
    assert!(!claude_says_in(
        &mut tabs,
        &capability,
        1,
        "SessionEnd",
        &session_end(SESSION, "clear")
    ));
    let mut cleared = session_start(NEXT_SESSION, "clear");
    cleared["cwd"] = serde_json::json!(r"C:\work\resume\crates\bt-app");
    assert!(
        claude_says_in(&mut tabs, &capability, 1, "SessionStart", &cleared),
        "the same vendor's next conversation is taken"
    );
    assert_eq!(
        record(&tabs),
        Some(AgentRecordV1 {
            resume_id: NEXT_SESSION.to_owned(),
            ..claude_record()
        }),
        "with the run's first folder"
    );
    // The command ends; the next one is a run of its own, and may be another vendor's.
    shell_writes(&mut tabs, seat, COMMAND_DONE);
    shell_writes(&mut tabs, seat, &typed_as_command("codex", 2));
    assert!(deliver(&mut tabs, codex_turn(2)));
    assert_eq!(
        record(&tabs).map(|record| record.vendor),
        Some(attention_map::CODEX.to_owned())
    );
    // And a resumed pane keeps the folder its session was filed under at every conversation.
    let mut child = RegisteredChild::of(
        &SeedAgent::Resume(crate::agent_resume::Resume {
            record: claude_record(),
            hand_back: None,
        }),
        Path::new("claude.exe"),
    );
    assert!(child.turn(
        attention_map::CLAUDE_CODE,
        &Heard {
            id: NEXT_SESSION.to_owned(),
            cwd: r"C:\work\resume\crates\bt-app".to_owned(),
            home: Some(r"C:\work\elsewhere-config".to_owned()),
            launch: None,
        }
    ));
    assert_eq!(
        child.record().map(|record| (record.cwd, record.home)),
        Some((FOLDER.to_owned(), None))
    );
}

/// RED (row 195, review F3) — **a resume whose folder is gone is started nowhere**: the birth's
/// alternative for a gone folder starts nothing for a resume (a shell's starts where no folder
/// would have put it), the landing says so in `diagnostics.log` and leaves the pane where it was
/// put, and the account then owes the pane's shell, once, with the could-not-resume line and its
/// record cleared — the hand-back road every failed resume takes.
///
/// MUTATION: `birth_unless_gone` composing the alternative for a resume too — the resume would
/// then run in the profile's own folder — and the first assertion goes red.
#[test]
fn a_resume_whose_folder_is_gone_is_started_nowhere_and_hands_back_its_shell() {
    let gone = profiles::GoneFolder {
        folder: PathBuf::from(FOLDER),
        place: profiles::spawn_place(
            profiles::index_of_id(profiles::fallback_profile_id()),
            None,
            &bt_pty::SystemShellEnvironment,
        )
        .place,
    };
    let composed = || vec![OsString::from("-NoLogo")];
    assert_eq!(
        birth_unless_gone(Some(&gone), true, |_| composed()).map(|spec| spec.arguments),
        Some(None),
        "a resume starts nothing in the gone folder's stead"
    );
    assert_eq!(
        birth_unless_gone(Some(&gone), false, |_| composed()).map(|spec| spec.arguments),
        Some(Some(composed())),
        "a shell starts where no folder would have put it"
    );
    let mut notes = Vec::new();
    let decision = BirthDecision {
        started: Started::AsAsked,
        spawn_profile: "claude".to_owned(),
        spawn_place: Some(PathBuf::from(FOLDER)),
        at_shell_home: false,
        named: false,
        program: None,
        program_kind: profiles::ShellProgram::Native,
        unless_gone: Some(Box::new(gone)),
    }
    .with_resume_not_started(&mut |line| notes.push(line.to_owned()));
    assert_eq!(decision.spawn_place, Some(PathBuf::from(FOLDER)));
    assert!(
        notes.len() == 1 && notes[0].contains(FOLDER) && notes[0].contains("not resumed"),
        "{notes:?}"
    );
    let seed = SeedAgent::Resume(crate::agent_resume::Resume {
        record: claude_record(),
        hand_back: Some("gitbash".to_owned()),
    });
    assert_eq!(
        RegisteredChild::of(&seed, Path::new("claude.exe")).exit(ExitCause::System),
        Some(ChildEnd::Unchanged),
        "a resume that started owes nothing at the system's end"
    );
    // The landing found no child (the note's §5 case 23): the registry commits it not started,
    // and its effect is the hand-back.
    let mut child =
        RegisteredChild::landed(&seed, Path::new("claude.exe"), ChildLanding::NotStarted);
    assert!(
        !child.resume_runs(),
        "a resume that was not started never ran"
    );
    let Some(ChildEnd::HandBack {
        profile,
        cwd,
        failed,
    }) = child.registry.take_effect(child.session, child.incarnation)
    else {
        panic!("a resume that was not started hands back its shell");
    };
    assert_eq!(profile.as_deref(), Some("gitbash"));
    assert_eq!(cwd, FOLDER);
    assert!(
        failed.is_some_and(|failed| CouldNotResume::of(failed)
            .text()
            .contains("Claude Code session 0b9c7e1a")),
        "with the line"
    );
    assert_eq!(child.record(), None, "and the record cleared");
    assert_eq!(
        child.registry.take_effect(child.session, child.incarnation),
        None,
        "once"
    );
    assert_eq!(
        child.exit(ExitCause::Own),
        None,
        "and a later report asks nothing more"
    );
}

/// **A resume this machine cannot start comes back as the shell the pane hands back** (row 195,
/// review N2): a Git Bash pane whose typed `claude` was recorded, restored where no row but Git
/// Bash's is startable, is born as its Git Bash with the could-not-resume line — not as the
/// default profile.
#[cfg(windows)]
#[test]
fn a_resume_whose_program_is_missing_comes_back_as_the_shell_it_hands_back() {
    let only_gitbash = profiles::ProfilePrograms::with_only(&[profiles::index_of_id("gitbash")]);
    let seed = LeafSeed {
        agent: SeedAgent::Resume(crate::agent_resume::Resume {
            record: claude_record(),
            hand_back: Some("gitbash".to_owned()),
        }),
        ..restart_seed(
            "claude",
            Some(profiles::SeedPlace::Carried(PathBuf::from(FOLDER))),
        )
    };
    let (born, started) = birth_here(&seed, "", &only_gitbash).expect("every row is answered");
    assert_eq!(born.profile, "gitbash");
    assert_eq!(started, Started::AsAsked);
    assert!(
        could_not_resume_line(&born, &started, false)
            .is_some_and(|line| line.contains("Claude Code session 0b9c7e1a")),
        "and says which session did not come back"
    );
}

/// RED (row 195, review F5) — **a resumed shell pane's own profile is the shell it hands back**:
/// a Git Bash pane whose typed `claude` was resumed runs the `claude` profile, and its own profile
/// is the Git Bash the layout writes it as — the one accessor *Restart shell*, *Duplicate tab* and
/// a split read (`runtime::tabs::life_tests::a_resumed_shell_panes_restart_duplicate_and_split_start_its_shell`
/// drives the three).
///
/// MUTATION: `TerminalPane::own_profile` answering the launch's profile, and the first assertion
/// goes red.
#[test]
fn a_resumed_shell_panes_own_profile_is_the_shell_it_hands_back() {
    let resume = crate::agent_resume::Resume {
        record: claude_record(),
        hand_back: Some("gitbash".to_owned()),
    };
    for (resume, own) in [(Some(&resume), "gitbash"), (None, "claude")] {
        let (mut tabs, seat, _) = a_claude_pane(resume);
        let pane = tabs[0].sessions.get_mut(&seat).expect("the pane");
        pane.session.launch_for_test().profile = "claude".to_owned();
        assert_eq!(
            crate::test_support::with_attended(|registry| pane.own_profile(registry).to_owned()),
            own,
            "a resumed pane's own profile is the shell it hands back; any other's is its launch's"
        );
    }
}

/// A Codex record of [`SESSION`] in [`FOLDER`].
fn codex_record() -> AgentRecordV1 {
    AgentRecordV1 {
        vendor: attention_map::CODEX.to_owned(),
        ..claude_record()
    }
}

/// The shell environment a Mac whose account shell is `/bin/zsh` answers with: what
/// `profiles::shipped_for(SeedPlatform::MacOs, …)` reads to build that table on any machine.
struct ZshAccount;

impl bt_pty::ShellEnvironment for ZshAccount {
    fn var_os(&self, key: &str) -> Option<OsString> {
        (key == "SHELL").then(|| OsString::from("/bin/zsh"))
    }

    fn is_file(&self, _path: &Path) -> bool {
        true
    }
}

/// The macOS table's row `id`, built as a value on whichever machine runs the test (H1 rule 1).
fn mac_row(id: &str) -> profiles::Profile {
    profiles::shipped_for(profiles::SeedPlatform::MacOs, &ZshAccount)
        .into_iter()
        .find(|row| row.id == id)
        .unwrap_or_else(|| panic!("the macOS table ships {id}"))
}

/// A seed that resumes `record` in a pane of `profile`, handing that profile back.
fn resume_seed(profile: &str, record: AgentRecordV1) -> LeafSeed {
    LeafSeed {
        profile: profile.to_owned(),
        cwd: Some(profiles::SeedPlace::Carried(PathBuf::from(FOLDER))),
        agent: SeedAgent::Resume(crate::agent_resume::Resume {
            record,
            hand_back: Some(profile.to_owned()),
        }),
        ..LeafSeed::default()
    }
}

/// The scripts a shell's door names, as names only: nothing here asks the disk.
fn named_scripts() -> shell_integration::Scripts<'static> {
    shell_integration::Scripts {
        bash: Some(Path::new("/folio/folio.bash")),
        zdotdir: Some(Path::new("/folio/zdotdir")),
    }
}

/// RED (T-AGENT-RESUME-ON-MACOS) — **the road a resume takes is the platform's, and the vendor is
/// the record's**: on Windows a shell pane is born as the vendor's own profile, on a Mac as that
/// same shell (which `exec`s the vendor), and a pane whose own profile is the vendor's keeps it on
/// both. Asked of the platform as a value, so either machine checks the other (CONVENTIONS H1).
/// Another Unix has no build and resumes nothing.
///
/// MUTATION (plant `plant-15-mac-not-resumed.py`): `Capability::AgentResume` on Windows only, and
/// the Mac's shell pane comes back with no resume.
#[test]
fn the_resume_road_is_the_platforms() {
    use crate::agent_resume::{Resume, Road, revived};
    assert_eq!(Road::on(HostPlatform::Windows), Road::VendorProgram);
    assert_eq!(Road::on(HostPlatform::MacOs), Road::ThroughTheShell);
    for (platform, shell_pane_born_as) in [
        (HostPlatform::Windows, "claude"),
        (HostPlatform::MacOs, "zsh"),
    ] {
        let restore = Restore {
            switch: true,
            platform,
        };
        let (profile, folder, agent) = revived(
            "zsh".to_owned(),
            Some(PathBuf::from("/work/elsewhere")),
            Some(&claude_record()),
            restore,
        );
        assert_eq!(profile, shell_pane_born_as, "{platform:?}: a shell pane");
        assert_eq!(
            folder.as_deref(),
            Some(Path::new(FOLDER)),
            "{platform:?}: in the folder the session is filed under"
        );
        assert_eq!(
            agent,
            SeedAgent::Resume(Resume {
                record: claude_record(),
                hand_back: Some("zsh".to_owned()),
            }),
            "{platform:?}: resumed, handing the shell back"
        );
        let (profile, _, agent) =
            revived("claude".to_owned(), None, Some(&claude_record()), restore);
        assert_eq!(profile, "claude", "{platform:?}: the vendor's own pane");
        assert_eq!(
            agent,
            SeedAgent::Resume(Resume {
                record: claude_record(),
                hand_back: None,
            }),
            "{platform:?}: which hands nothing back"
        );
    }
    let (profile, _, agent) = revived(
        "zsh".to_owned(),
        None,
        Some(&claude_record()),
        Restore {
            switch: true,
            platform: HostPlatform::OtherUnix,
        },
    );
    assert_eq!((profile.as_str(), agent), ("zsh", SeedAgent::None));
}

/// RED (T-AGENT-RESUME-ON-MACOS) — **a shell pane's resume is its own shell, interactive,
/// `exec`ing the vendor's resume**: the shell's words stay as its door composed them (zsh's and
/// sh's `-l`, bash's `--init-file … -i`), `-i` is added once, and `-c` carries the one command,
/// `exec claude --resume <id>` / `exec codex resume <id>`. The configuration folder the session
/// was recorded under is set. The rows are the macOS table's, built as values, so this runs on
/// both machines.
///
/// MUTATIONS (plants `plant-15-shell-argv-replaced.py`, `plant-15-no-exec.py`,
/// `plant-15-login-only.py`): the shell's words replaced by the vendor's, the command without
/// `exec`, or the interactive flag dropped, and the argv assertion goes red.
#[test]
fn a_shell_panes_resume_keeps_its_shells_words_and_execs_the_vendor() {
    let exec =
        |vendor: &str, words: &str| OsString::from(format!("exec {vendor} {words} {SESSION}"));
    let cases = [
        (
            "zsh",
            claude_record(),
            vec![
                OsString::from("-l"),
                OsString::from("-i"),
                OsString::from("-c"),
                exec("claude", "--resume"),
            ],
        ),
        (
            "bash",
            codex_record(),
            vec![
                OsString::from("--init-file"),
                OsString::from("/folio/folio.bash"),
                OsString::from("-i"),
                OsString::from("-c"),
                exec("codex", "resume"),
            ],
        ),
        (
            "sh",
            claude_record(),
            vec![
                OsString::from("-l"),
                OsString::from("-i"),
                OsString::from("-c"),
                exec("claude", "--resume"),
            ],
        ),
    ];
    for (id, record, expected) in cases {
        let row = mac_row(id);
        let seed = resume_seed(id, record);
        let mut command = shell_integration::shell_command(
            &row,
            &profiles::shipped_kind(&row),
            &[],
            named_scripts(),
            &ZshAccount,
        );
        assert!(
            compose_resume(
                &mut command,
                &seed,
                &Started::AsAsked,
                &row,
                &started_program(&row)
            ),
            "{id}: the birth is a resume"
        );
        assert_eq!(command.arguments, expected, "{id}: the shell, told to exec");
    }
    let row = mac_row("zsh");
    let seed = resume_seed(
        "zsh",
        AgentRecordV1 {
            home: Some("/work/second-config".to_owned()),
            ..claude_record()
        },
    );
    let mut command = shell_integration::shell_command(
        &row,
        &profiles::shipped_kind(&row),
        &[],
        named_scripts(),
        &ZshAccount,
    );
    compose_resume(
        &mut command,
        &seed,
        &Started::AsAsked,
        &row,
        &started_program(&row),
    );
    assert!(
        command.environment.contains(&(
            OsString::from("CLAUDE_CONFIG_DIR"),
            OsString::from("/work/second-config")
        )),
        "the session's configuration folder"
    );
}

/// RED (T-AGENT-RESUME-ON-MACOS) — **a shell whose spelling is not verified comes back as that
/// shell, saying which session did not come back**: a fish pane is handed no command, its seed
/// carries the could-not-resume line in the session's folder, and the account it is born with
/// holds no record, so the next start does not try again. zsh, bash and sh are not refused, and
/// neither is a pane whose own profile is the vendor's.
///
/// MUTATION (plant `plant-15-unknown-family-composed.py`): `shell_cannot_resume` refusing nothing,
/// and the fish pane is answered with no seed.
#[test]
fn a_shell_without_a_known_spelling_comes_back_with_the_line() {
    let mut fish = mac_row("zsh");
    fish.id = profiles::USER_SHELL_ID.to_owned();
    fish.program = profiles::ProgramSource::Path(PathBuf::from("/opt/homebrew/bin/fish"));
    let seed = resume_seed(&fish.id, claude_record());
    let shell = shell_cannot_resume(&seed, Some(&fish), &Started::AsAsked)
        .expect("a fish pane is handed no command");
    assert_eq!(shell.profile, fish.id, "its own shell");
    assert_eq!(shell.cwd, seed.cwd, "in the session's folder");
    let SeedAgent::CouldNotResume(could) = &shell.agent else {
        panic!("with the line: {:?}", shell.agent);
    };
    assert!(
        could.text().contains("Claude Code session 0b9c7e1a"),
        "{}",
        could.text()
    );
    assert_eq!(
        RegisteredChild::of(&shell.agent, Path::new("/opt/homebrew/bin/fish")).record(),
        None,
        "and no record"
    );
    let mut command = shell_integration::shell_command(
        &fish,
        &profiles::shipped_kind(&fish),
        &[],
        named_scripts(),
        &ZshAccount,
    );
    let before = command.arguments.clone();
    assert!(
        !compose_resume(
            &mut command,
            &seed,
            &Started::AsAsked,
            &fish,
            &started_program(&fish)
        ),
        "and no resume is composed for it"
    );
    assert_eq!(command.arguments, before);
    for id in ["zsh", "bash", "sh"] {
        let row = mac_row(id);
        assert!(
            shell_cannot_resume(
                &resume_seed(id, claude_record()),
                Some(&row),
                &Started::AsAsked
            )
            .is_none(),
            "{id} is told the command"
        );
    }
    let mut claude = mac_row("zsh");
    claude.id = "claude".to_owned();
    claude.program = profiles::ProgramSource::Path(PathBuf::from("/usr/local/bin/claude"));
    assert!(
        shell_cannot_resume(
            &resume_seed("claude", claude_record()),
            Some(&claude),
            &Started::AsAsked
        )
        .is_none(),
        "the vendor's own pane is no shell"
    );
}

/// RED (T-AGENT-RESUME-ON-MACOS, ruling R4) — **a resumed pane is its vendor's agent whatever its
/// program is called**: on a Mac the pane's program is the shell that `exec`ed the vendor, and a
/// `/clear` there (a new id from the same vendor) is still recorded, while another vendor's turn
/// from inside it is refused (row 195's F1). A pane that is no resume is what its program says.
///
/// MUTATION (plant `plant-15-resumed-pane-heard-as-a-shell.py`): the registry's program for a
/// resume answering what the program's name says, and the `/clear` is pane-level.
#[test]
fn a_resumed_pane_is_its_vendors_agent_whatever_its_program() {
    let claude = &VENDORS[0];
    let zsh = Path::new("/bin/zsh");
    let mut child = RegisteredChild::of(
        &SeedAgent::Resume(crate::agent_resume::Resume {
            record: claude_record(),
            hand_back: Some("zsh".to_owned()),
        }),
        zsh,
    );
    let cleared = Heard {
        id: "1c9c7e1a-4f3d-4c2b-9a8e-5d6f7a8b9c0d".to_owned(),
        cwd: FOLDER.to_owned(),
        home: None,
        launch: None,
    };
    let program = child.child();
    assert!(
        matches!(program, crate::agent_resume::Child::Agent(vendor) if vendor.family == claude.family),
        "the resumed pane is Claude Code's: {program:?}"
    );
    assert!(
        child.turn(attention_map::CLAUDE_CODE, &cleared),
        "a /clear in the resumed pane is recorded"
    );
    assert_eq!(
        child.record().map(|record| record.resume_id),
        Some(cleared.id.clone())
    );
    assert!(
        !child.turn(
            attention_map::CODEX,
            &Heard {
                id: THIRD_SESSION.to_owned(),
                ..cleared.clone()
            }
        ),
        "another vendor's turn from inside it is pane-level"
    );
    assert!(
        matches!(
            RegisteredChild::of(&SeedAgent::None, zsh).child(),
            crate::agent_resume::Child::Shell(_)
        ),
        "a pane that is no resume is its program's"
    );
}

/// RED (T-AGENT-RESUME-ON-MACOS, ruling R4, review N3) — **the attention road asks the pane's
/// account which agent it is**: a resumed pane whose program is the shell that `exec`ed the vendor
/// (`/bin/zsh`, the Mac's road) hears its vendor's `Stop` with a new id (a `/clear`) through
/// `deliver_attention`, and the record moves to the new session, owed to the layout. Asked by the
/// program's name alone, the pane is a shell that marked no command, and the `/clear` is lost:
/// the next restart would resume the session the person left.
///
/// MUTATION (plant `plant-15-attention-asks-the-program.py`): `deliver_attention` asking
/// what the program's name says again, and the first assertion goes red.
#[test]
fn a_resumed_shell_panes_clear_is_heard_through_the_attention_road() {
    let mut tabs = vec![ringing_tab(1, 1)];
    let seat = tabs[0].seats.terminals()[0];
    let pane = tabs[0]
        .sessions
        .get_mut(&seat)
        .expect("the fixture's seat holds a shell");
    pane.session.launch_for_test().program = Some(PathBuf::from("/bin/zsh"));
    let SeedAgent::Resume(resume) = resume_seed("zsh", claude_record()).agent else {
        unreachable!("a resume seed carries its resume")
    };
    let capability = crate::test_support::attended_resuming(pane, Some(&resume));
    let installed =
        attention_map::installed_rows(attention_map::ROWS, attention_map::CLAUDE_CODE, |_| true);
    let cleared = Heard {
        id: "1c9c7e1a-4f3d-4c2b-9a8e-5d6f7a8b9c0d".to_owned(),
        cwd: FOLDER.to_owned(),
        home: None,
        launch: None,
    };
    let mut places = attention::Places::default();
    let owed = crate::test_support::deliver_lines(
        &mut tabs,
        1,
        on_a_screen(false),
        BOTH_NOTIFICATION_ROWS_ON,
        &mut places,
        &[attention_wire::Message {
            capability,
            family: attention_map::CLAUDE_CODE.to_owned(),
            event: "Stop".to_owned(),
            id: None,
            text: None,
            resume: Some(cleared.clone()),
            another_client: false,
            ended: None,
            command: None,
            sent: None,
        }],
        &installed,
        Instant::now(),
        None,
        &mut Vec::new(),
    );
    assert!(owed, "the resumed pane's /clear is owed to the layout");
    assert_eq!(
        record_of(&tabs, seat).map(|record| record.resume_id),
        Some(cleared.id.clone()),
        "and the record is the session the person is in now"
    );
}

/// RED (T-AGENT-RESUME-ON-MACOS, ruling R3, review N4) — **`birth_here` hands a resume on a shell
/// of no verified spelling its shell, with the line**: the call, not only the function. A resume
/// seed on the pane's own `pwsh` (a family with no `profiles::CommandFlags`) is born, through this
/// machine's table, as `pwsh` started as asked, in the session's folder, saying which session did
/// not come back. Windows-only by its fixture: the Mac's table ships only zsh, bash and sh, which
/// all have the spelling, so there it has no row to refuse; `shell_cannot_resume` itself is pinned
/// on both by `a_shell_without_a_known_spelling_comes_back_with_the_line`.
///
/// MUTATION (plant `plant-15-birth-skips-the-refusal.py`): the `.or_else(shell_cannot_resume…)`
/// dropped from `birth_here`, and the pane is born still holding the resume, saying nothing.
#[cfg(windows)]
#[test]
fn a_resume_on_a_shell_of_no_verified_spelling_is_born_as_that_shell_with_the_line() {
    let every_row =
        profiles::ProfilePrograms::with_only(&(0..profiles::count()).collect::<Vec<_>>());
    let row = profiles::row_of("pwsh").expect("the Windows table ships pwsh");
    assert_eq!(
        profiles::command_flags(&row.program),
        None,
        "pwsh's one-command spelling is not verified"
    );
    let (born, started) = birth_here(&resume_seed("pwsh", claude_record()), "", &every_row)
        .expect("every row is answered");
    assert_eq!(started, Started::AsAsked);
    assert_eq!(born.profile, "pwsh", "its own shell");
    assert_eq!(
        born.cwd.as_ref().map(profiles::SeedPlace::path),
        Some(Path::new(FOLDER)),
        "in the session's folder"
    );
    let SeedAgent::CouldNotResume(could) = &born.agent else {
        panic!("with the line: {:?}", born.agent);
    };
    assert!(
        could.text().contains("Claude Code session 0b9c7e1a"),
        "{}",
        could.text()
    );
}

/// RED (T-AGENT-RESUME-ON-MACOS) — **the macOS twin of
/// `a_saved_agent_pane_with_a_recorded_session_is_born_through_its_vendors_resume`**: a saved zsh
/// pane with a Claude Code record and a saved bash pane with a Codex record, through this Mac's own
/// table — `revive_plan_with` → `birth_here` → `shell_command` → `compose_resume` →
/// the registry's reservation — are born as their own shells in the session's folder, owing nothing to
/// a prompt, told to `exec` the vendor's resume, and remember the shell they hand back.
///
/// MUTATION (plants `plant-15-mac-not-resumed.py`, `plant-15-shell-argv-replaced.py`): the Mac
/// not resumed, and the pane comes back as its shell with its prefill; the shell's words replaced,
/// and the argv assertion goes red.
#[cfg(target_os = "macos")]
#[test]
fn a_saved_shell_pane_with_a_recorded_session_is_born_as_its_shell_execing_the_vendors_resume() {
    const ON_THIS_MAC: Restore = Restore {
        switch: true,
        platform: HostPlatform::MacOs,
    };
    let every_row =
        profiles::ProfilePrograms::with_only(&(0..profiles::count()).collect::<Vec<_>>());
    for (saved_as, record, command_word) in [
        (
            "zsh",
            claude_record(),
            format!("exec claude --resume {SESSION}"),
        ),
        (
            "bash",
            codex_record(),
            format!("exec codex resume {SESSION}"),
        ),
    ] {
        let tab = saved_agent_tab(saved_as, "claude", Some(record.clone()));
        let seed = revived_seed(&tab, ON_THIS_MAC);
        assert_eq!(seed.profile, saved_as, "{saved_as}: born as its own shell");
        assert_eq!(
            seed.cwd.as_ref().map(profiles::SeedPlace::path),
            Some(Path::new(FOLDER)),
            "{saved_as}: in the folder the session is filed under"
        );
        assert_eq!(
            seed.prefill, None,
            "{saved_as}: nothing is typed at a resume"
        );
        let (born, started) = birth_here(&seed, "", &every_row).expect("every row is answered");
        assert_eq!(started, Started::AsAsked);
        assert_eq!(born.profile, saved_as);
        let row = profiles::row_of(&born.profile).expect("this Mac ships the row");
        let mut command = shell_integration::shell_command(
            &row,
            &profiles::shipped_kind(&row),
            &[],
            named_scripts(),
            &bt_pty::SystemShellEnvironment,
        );
        let mut expected = command.arguments.clone();
        if !expected.iter().any(|word| word == "-i") {
            expected.push(OsString::from("-i"));
        }
        expected.push(OsString::from("-c"));
        expected.push(OsString::from(command_word));
        assert!(
            compose_resume(&mut command, &born, &started, &row, &started_program(&row)),
            "{saved_as}: the birth is a resume"
        );
        assert_eq!(
            command.arguments, expected,
            "{saved_as}: the shell's own words, then the vendor's resume"
        );
        let child = RegisteredChild::of(&born.agent, &started_program(&row));
        assert_eq!(child.record(), Some(record.clone()), "{saved_as}");
        assert!(child.is_resumed());
        assert_eq!(
            child.written_profile(saved_as),
            saved_as,
            "{saved_as}: the layout goes on writing the pane as its shell"
        );
    }
}

// ---------------------------------------------------------------------------
// Row 74: the resume carries the agent's launch arguments
// ---------------------------------------------------------------------------

/// The words of one command line.
fn launch_words(line: &[&str]) -> Vec<String> {
    line.iter().map(|word| (*word).to_owned()).collect()
}

/// A command line as the hook reads it off its parent.
fn agent_argv(line: &[&str]) -> Vec<OsString> {
    line.iter().map(OsString::from).collect()
}

/// What a vendor's table makes of `line`, the agent's whole command line.
fn launch_read(
    vendor: &crate::agent_resume::Vendor,
    line: &[&str],
) -> crate::agent_resume::LaunchRead {
    vendor.launch_of(&agent_argv(line))
}

/// A read launch that carried `args` and named `dropped`.
fn read_launch(args: &[&str], dropped: &[&str]) -> crate::agent_resume::LaunchRead {
    crate::agent_resume::LaunchRead::Read(bt_persist::AgentLaunchV1 {
        args: launch_words(args),
        dropped: launch_words(dropped),
        unread: false,
    })
}

/// A Claude Code record of [`SESSION`] whose agent was started with `args`, dropping `dropped`.
fn launched_claude(args: &[&str], dropped: &[&str]) -> AgentRecordV1 {
    AgentRecordV1 {
        launch: Some(Box::new(bt_persist::AgentLaunchV1 {
            args: launch_words(args),
            dropped: launch_words(dropped),
            unread: false,
        })),
        ..claude_record()
    }
}

/// The native Claude Code a Windows birth starts.
const NATIVE_CLAUDE: &str = r"C:\Users\someone\.local\bin\claude.exe";

/// RED (row 74, T1, Windows) — **a resume is composed from the recorded launch**: a saved pane
/// whose agent was started with `--dangerously-skip-permissions --model opus --add-dir "D:\a b"`
/// is born as the vendor's resume followed by exactly those words, in their order, the folder with
/// a space in it one word.
///
/// MUTATION (plant `plant-74-args-not-composed.py`): `compose_resume` hands the vendor an empty
/// launch, and the pane resumes with the vendor's defaults: the arguments assertion goes red.
#[cfg(windows)]
#[test]
fn a_resume_is_composed_from_the_recorded_launch() {
    let every_row =
        profiles::ProfilePrograms::with_only(&(0..profiles::count()).collect::<Vec<_>>());
    let launch = [
        "--dangerously-skip-permissions",
        "--model",
        "opus",
        "--add-dir",
        r"D:\a b",
    ];
    let tab = saved_agent_tab("claude", "", Some(launched_claude(&launch, &[])));
    let seed = revived_seed(&tab, RESUMING);
    let (born, started) = birth_here(&seed, "", &every_row).expect("every row is answered");
    assert_eq!(born.profile, "claude", "born as the vendor's program");
    let row = profiles::row_of(&born.profile).expect("the claude row is shipped");
    let mut command = shell_integration::shell_command(
        &row,
        &profiles::ShellProgram::Native,
        &[],
        shell_integration::Scripts::installed(),
        &bt_pty::SystemShellEnvironment,
    );
    assert!(compose_resume(
        &mut command,
        &born,
        &started,
        &row,
        Path::new(NATIVE_CLAUDE)
    ));
    let expected: Vec<OsString> = ["--resume", SESSION]
        .iter()
        .chain(&launch)
        .map(OsString::from)
        .collect();
    assert_eq!(command.arguments, expected, "the resume, then the launch");
}

/// RED (row 74, T1's shell arm) — **a shell's resume hands each launch word over in single
/// quotes**: the Mac's road `exec`s the vendor with its resume words bare and every launch word
/// quoted, so a folder with a space, a `;` and a quote of its own are each one word to the shell,
/// never syntax. Pinned for real on the Mac by `shell_integration`'s
/// `a_resume_through_the_shell_is_the_vendors_process_and_a_missing_vendor_hands_back_the_shell`.
///
/// MUTATION (plant `plant-74-mac-unquoted.py`): push each launch word into the command bare —
/// the `;` word ends the `exec` and the comparison goes red.
#[test]
fn a_shell_resume_quotes_each_launch_word() {
    let launch = ["--model", "opus; exit 3", "--add-dir", "/work/a b", "it's"];
    let row = mac_row("zsh");
    let seed = resume_seed("zsh", launched_claude(&launch, &[]));
    let mut command = shell_integration::shell_command(
        &row,
        &profiles::shipped_kind(&row),
        &[],
        named_scripts(),
        &ZshAccount,
    );
    assert!(compose_resume(
        &mut command,
        &seed,
        &Started::AsAsked,
        &row,
        &started_program(&row)
    ));
    assert_eq!(
        command.arguments.last(),
        Some(&OsString::from(format!(
            "exec claude --resume {SESSION} '--model' 'opus; exit 3' '--add-dir' '/work/a b' \
             'it'\\''s'"
        ))),
        "{:?}",
        command.arguments
    );
}

/// RED (row 74, T2) — **the table carries the session's flags, drops the one-time ones by name,
/// and drops a prompt and the resume's own words without a word**: `-w feat` makes a worktree
/// (named), `--fork-session` is the resume's (silent), `"fix the bug"` is the first prompt
/// (silent), `--model opus` comes back. A variadic flag takes every word up to the next flag, `--`
/// ends the flags, an attached long value stays one word, and inline JSON — `--settings`,
/// `--mcp-config`, `--agents` (review N2) — is dropped and named while a file is carried. A flag
/// the table does not know is
/// [`a_flag_newer_than_claudes_table_is_dropped_and_named_and_the_rest_read`]'s.
///
/// MUTATIONS: `-w` carried (plant `plant-74-one-shot-carried.py`) — the first case's `args` and
/// `dropped` go red; `name_dropped` writing nothing (plant `plant-74-drop-unsaid.py`) — every
/// `dropped` goes red, and so does the line; `--agents` carried whatever its value (plant
/// `plant-74-secret-carried.py`) — the inline-JSON case goes red.
#[test]
fn the_carry_table_drops_one_shot_words_and_names_the_flags() {
    let claude = &VENDORS[0];
    assert_eq!(
        launch_read(
            claude,
            &[
                NATIVE_CLAUDE,
                "-w",
                "feat",
                "--fork-session",
                "--model",
                "opus",
                "fix the bug"
            ]
        ),
        read_launch(&["--model", "opus"], &["-w"])
    );
    assert_eq!(
        launch_read(
            claude,
            &[
                "claude",
                "--add-dir",
                "a",
                "b c",
                "--debug=hooks",
                "--",
                "--verbose",
                "a prompt"
            ]
        ),
        read_launch(&["--add-dir", "a", "b c", "--debug=hooks"], &[]),
        "a variadic flag stops at the next flag, and `--` ends the flags"
    );
    assert_eq!(
        launch_read(claude, &["claude", "--bg", "--verbose", "-n", "mine"]),
        read_launch(&["--verbose"], &["--bg", "-n"]),
        "the one-time ones are named, never their values"
    );
    assert_eq!(
        launch_read(
            claude,
            &[
                "claude",
                "--settings",
                r#"{"apiKeyHelper": "secret"}"#,
                "--mcp-config",
                "servers.json",
                " {\"x\": 1}",
                "--settings=./team.json",
                "--agents",
                r#"{"reviewer": {"prompt": "token sk-1"}}"#,
                "--agents=./agents.json"
            ]
        ),
        read_launch(
            &[
                "--mcp-config",
                "servers.json",
                "--settings=./team.json",
                "--agents=./agents.json"
            ],
            &["--settings", "--mcp-config", "--agents"]
        ),
        "inline JSON is dropped and named; a file is carried"
    );
    assert_eq!(
        launch_read(claude, &["claude", "-cdhooks"]),
        read_launch(&["-dhooks"], &[]),
        "short flags run together: `-c` is the resume's, `-d` takes the rest of the word"
    );
    // The line names the dropped flags, never a value.
    let record = launched_claude(&["--model", "opus"], &["-w", "--bg"]);
    let replayed = crate::agent_resume::replayed_launch(claude, &record, Path::new(NATIVE_CLAUDE));
    assert_eq!(replayed.words, launch_words(&["--model", "opus"]));
    assert_eq!(
        replayed.said.map(|said| said.text()).as_deref(),
        Some("Claude Code resumed without -w, --bg.")
    );
}

/// RED (row 74, T3) — **a resumed agent's own command line carries the same launch**: the words
/// the resume itself put before the launch are the resume's (`--resume <id>`, `resume <id>`), so a
/// resumed pane's next turn records what it was resumed with, and restart after restart keeps it.
#[test]
fn a_resumed_agents_own_argv_carries_the_same_launch() {
    let (claude, codex) = (&VENDORS[0], &VENDORS[1]);
    let resumed: Vec<String> = claude
        .arguments(SESSION, &launch_words(&["--model", "opus"]))
        .iter()
        .map(|word| word.to_string_lossy().into_owned())
        .collect();
    let line: Vec<&str> = std::iter::once("claude")
        .chain(resumed.iter().map(String::as_str))
        .collect();
    assert_eq!(
        launch_read(claude, &line),
        read_launch(&["--model", "opus"], &[])
    );
    assert_eq!(
        launch_read(codex, &["codex", "resume", SESSION, "-a", "never"]),
        read_launch(&["-a", "never"], &[])
    );
}

/// RED (row 74, T5) — **a Codex launch is replayed after its subcommand**: `codex -m o3 -a never
/// "go"` carries `-m o3 -a never` and not the prompt, and the resume is `resume <id>` and then
/// those words — `-p` is Codex's profile, carried, where Claude Code's `-p` is a printed run; a
/// value attached by `=` to a short flag is clap's.
///
/// MUTATION (plant `plant-74-codex-before-subcommand.py`): `Vendor::arguments` puts the launch
/// before the resume's own words — `codex -m o3 … resume <id>` — and the composition goes red.
#[test]
fn a_codex_launch_is_replayed_after_its_subcommand() {
    let codex = &VENDORS[1];
    assert_eq!(
        launch_read(
            codex,
            &[
                r"C:\npm\node_modules\@openai\codex\vendor\x86_64-pc-windows-msvc\bin\codex.exe",
                "-m",
                "o3",
                "-a",
                "never",
                "-p",
                "work",
                "-s=workspace-write",
                "go"
            ]
        ),
        read_launch(
            &[
                "-m",
                "o3",
                "-a",
                "never",
                "-p",
                "work",
                "-s=workspace-write"
            ],
            &[]
        )
    );
    assert_eq!(
        codex.arguments(SESSION, &launch_words(&["-m", "o3", "-a", "never"])),
        agent_argv(&["resume", SESSION, "-m", "o3", "-a", "never"])
    );
    assert_eq!(
        launch_read(
            codex,
            &["codex", "--yolo", "-i", "a.png", "b.png", "--worktree"]
        ),
        read_launch(&["--yolo"], &["-i", "--worktree"]),
        "an image belongs to the first prompt, a worktree is made once"
    );
}

/// RED (row 74, review N2) — **a Codex `-c` is carried only for a key that holds no credential**:
/// `model`, `model_reasoning_effort`, `sandbox_mode` and the rest of the stated list come back in
/// every spelling clap takes (`-c v`, `-cv`, `-c=v`, `--config v`, `--config=v`), a key with spaces
/// around it as Codex trims it; an MCP server's environment, a provider's token, a header, any
/// other key, a dotted key under a listed one and a value with no `=` are dropped and named, their
/// value never written.
///
/// MUTATION (plant `plant-74-secret-carried.py`): `-c` carried whatever its key — the
/// `GITHUB_TOKEN` case goes red.
#[test]
fn a_codex_config_override_is_carried_only_for_a_key_with_no_secret() {
    let codex = &VENDORS[1];
    assert_eq!(
        launch_read(
            codex,
            &[
                "codex",
                "-c",
                r#"model="o3""#,
                "-cmodel_reasoning_effort=high",
                "-c=sandbox_mode=workspace-write",
                "--config",
                " approval_policy = \"never\"",
                "--config=profile=work",
                "-c",
                "web_search=live"
            ]
        ),
        read_launch(
            &[
                "-c",
                r#"model="o3""#,
                "-cmodel_reasoning_effort=high",
                "-c=sandbox_mode=workspace-write",
                "--config",
                " approval_policy = \"never\"",
                "--config=profile=work",
                "-c",
                "web_search=live"
            ],
            &[]
        )
    );
    for (spelled, value) in [
        ("-c", r#"mcp_servers.github.env.GITHUB_TOKEN="ghp_secret""#),
        (
            "-c",
            r#"model_providers.x.experimental_bearer_token="sk-secret""#,
        ),
        (
            "-c",
            r#"model_providers.x.http_headers.Authorization="Bearer t""#,
        ),
        ("--config", r#"shell_environment_policy.set.API_KEY="k""#),
        ("-c", r#"model.extra="x""#),
        ("-c", "model"),
        ("-c", r#"chatgpt_base_url="https://u:p@host""#),
    ] {
        assert_eq!(
            launch_read(codex, &["codex", "--yolo", spelled, value, "-m", "o3"]),
            read_launch(&["--yolo", "-m", "o3"], &[spelled]),
            "{spelled} {value}"
        );
        let attached = format!("{spelled}={value}");
        assert_eq!(
            launch_read(codex, &["codex", attached.as_str()]),
            read_launch(&[], &[spelled]),
            "{attached}"
        );
    }
}

/// RED (row 74, the coordinator's rulings of 2026-11-07) — **a Codex `--remote` is carried only
/// when its address has no userinfo, no query and no fragment**: `ws://host:port`,
/// `wss://host:port/`, a path after the authority, `unix://` and `unix://PATH` come back, split or
/// attached; `wss://user:pass@host`, `ws://token@host`, an address with a `?` or a `#` anywhere
/// (re-review F1: `wss://host/?token=…` names no user and still holds a secret) and a form Codex
/// does not document are dropped and named `--remote`, the address never written. An `@` past
/// the authority, or in a socket's path, is no userinfo.
///
/// MUTATION (plant `plant-74-secret-carried.py`, its third site): `--remote` carried whatever its
/// address — the userinfo cases go red.
#[test]
fn a_codex_remote_is_carried_only_without_userinfo() {
    let codex = &VENDORS[1];
    for address in [
        "ws://127.0.0.1:4500",
        "wss://example.com:443/",
        "wss://example.com/a@b",
        "unix://",
        "unix://codex.sock",
        "unix:///run/user/501/codex@daemon",
    ] {
        assert_eq!(
            launch_read(codex, &["codex", "--remote", address]),
            read_launch(&["--remote", address], &[]),
            "{address}"
        );
        let attached = format!("--remote={address}");
        assert_eq!(
            launch_read(codex, &["codex", attached.as_str()]),
            read_launch(&[attached.as_str()], &[]),
            "{attached}"
        );
    }
    for address in [
        "wss://user:pass@example.com:443/",
        "ws://token@127.0.0.1:4500",
        "wss://@example.com",
        "wss://example.com:443/?token=abc",
        "ws://127.0.0.1:4500#session",
        "wss://example.com/path?x",
        "unix:///run/user/501/codex.sock?token=x",
        "WSS://example.com",
        "example.com:443",
        "http://example.com",
    ] {
        assert_eq!(
            launch_read(codex, &["codex", "--remote", address, "--search"]),
            read_launch(&["--search"], &["--remote"]),
            "{address}"
        );
        let attached = format!("--remote={address}");
        assert_eq!(
            launch_read(codex, &["codex", attached.as_str()]),
            read_launch(&[], &["--remote"]),
            "{attached}"
        );
    }
}

/// RED (row 74, review N3) — **every flag a Codex launch carries is one `codex resume` takes**,
/// because the resume hands them after its own `resume <id>`, and a flag `resume` refused would end
/// the resume itself. The set is read off `codex resume`'s parser at `rust-v0.166.0`
/// (`ResumeCommand` in `codex-rs/cli/src/main.rs`, with `SessionTuiCli`, `SharedCliOptions` and
/// the root's global `-c`, `--enable` and `--disable`); a row added to the table and carried has
/// to be added here from that source, and one `resume` does not list is `Dropped`.
#[test]
fn every_carried_codex_flag_is_one_codex_resume_takes() {
    let resume_takes = [
        "-m",
        "--model",
        "--oss",
        "--local-provider",
        "-p",
        "--profile",
        "-s",
        "--sandbox",
        "--approve-for-me",
        "--not-so-yolo",
        "--dangerously-bypass-approvals-and-sandbox",
        "--yolo",
        "--dangerously-bypass-hook-trust",
        "-C",
        "--cd",
        "--add-dir",
        "--strict-config",
        "-a",
        "--ask-for-approval",
        "--search",
        "--no-alt-screen",
        "--no-daemon",
        "--remote",
        "--remote-auth-token-env",
        "-c",
        "--config",
        "--enable",
        "--disable",
    ];
    let mut carried: Vec<&str> = crate::agent_resume::CODEX_LAUNCH
        .flags
        .iter()
        .filter(|flag| flag.fate == crate::agent_resume::FlagFate::Carried)
        .flat_map(|flag| flag.names.iter().copied())
        .collect();
    carried.sort_unstable();
    let mut expected = resume_takes.to_vec();
    expected.sort_unstable();
    assert_eq!(carried, expected, "the carried set is `codex resume`'s");
}

/// RED (row 74, re-review F2, ruled (a)) — **a flag newer than Claude Code's table is dropped and
/// named, and the rest of the launch is read**: the owner's case, a bypass and a model beside a
/// flag 2.1.319's `--help` does not list, comes back with the bypass and the model, and the pane's
/// line names the new flag. Its arity is not known, so the word after it goes with it unless that
/// word is a flag — a value is never written, and a word that was the first prompt is dropped
/// anyway; `-p` after it is still seen. An unknown short letter with letters after it (`-Zp`)
/// still ends the read: those may be its value or more flags, `-p` among them. Codex keeps
/// "unknown ends the read" ([`a_headless_run_names_no_session`]).
///
/// MUTATIONS: Claude Code's table ending the read at an unknown flag (plant
/// `plant-74-claude-unknown-ends-read.py`) — the read cases go red; the bundle guard gone (plant
/// `plant-74-short-bundle-guessed.py`) — the `-Zp` and `-Zv` cases go red.
#[test]
fn a_flag_newer_than_claudes_table_is_dropped_and_named_and_the_rest_read() {
    let claude = &VENDORS[0];
    let read_as = |line: &[&str], args: &[&str], dropped: &[&str]| {
        assert_eq!(
            launch_read(claude, line),
            read_launch(args, dropped),
            "{line:?}"
        );
    };
    read_as(
        &[
            "claude",
            "--dangerously-skip-permissions",
            "--some-new-flag",
            "value",
            "--model",
            "opus",
        ],
        &["--dangerously-skip-permissions", "--model", "opus"],
        &["--some-new-flag"],
    );
    read_as(
        &["claude", "--some-new-flag", "--model", "opus"],
        &["--model", "opus"],
        &["--some-new-flag"],
    );
    read_as(
        &["claude", "--verbose", "--frobnicate=loud"],
        &["--verbose"],
        &["--frobnicate"],
    );
    read_as(
        &["claude", "--frobnicate", "loud", "--verbose", "fix the bug"],
        &["--verbose"],
        &["--frobnicate"],
    );
    read_as(&["claude", "-Z", "--verbose"], &["--verbose"], &["-Z"]);
    read_as(&["claude", "-Z", "fix the bug"], &[], &["-Z"]);
    for line in [
        &["claude", "--frobnicate", "loud", "-p", "summarise"][..],
        &["claude", "-Z", "-p"],
    ] {
        assert_eq!(
            launch_read(claude, line),
            crate::agent_resume::LaunchRead::Headless,
            "{line:?}"
        );
    }
    for line in [
        &["claude", "-Zp", "summarise"][..],
        &["claude", "-Zv", "--verbose"],
    ] {
        assert_eq!(
            launch_read(claude, line),
            crate::agent_resume::LaunchRead::Unread,
            "a bundled unknown letter ends the read: {line:?}"
        );
    }
}

/// RED (row 74, T6) — **a run that answers and exits names no session**: a Claude Code whose
/// command line holds `-p` (a nested `claude -p` inside the pane's own agent, row 195's named
/// limit) and a `codex exec` read as headless, and the hook's line goes without its `resume` — the
/// pane keeps the session it had.
///
/// A flag Codex's table does not know ends the read (review N4; kept by re-review F2's ruling):
/// the word after it may be its value or the subcommand, so `--newflag v exec` is not read.
///
/// MUTATIONS (plant `plant-74-headless-recorded.py`): `--print` carried like any switch, and the
/// headless run's turn is sent with its session; (plant `plant-74-unknown-flag-skipped.py`)
/// Codex's table reading an unknown flag as Claude Code's does, and the unknown-flag cases go
/// red.
#[test]
fn a_headless_run_names_no_session() {
    let (claude, codex) = (&VENDORS[0], &VENDORS[1]);
    for line in [
        &["claude", "-p", "summarise"][..],
        &["claude", "--model", "haiku", "--print"],
        &["claude", "-cp"],
    ] {
        assert_eq!(
            launch_read(claude, line),
            crate::agent_resume::LaunchRead::Headless,
            "{line:?}"
        );
    }
    for line in [
        &["codex", "exec", "--json", "go"][..],
        &["codex", "e", "go"],
        &["codex", "--yolo", "mcp-server"],
        &["codex", "-m", "o3", "app-server"],
        &["codex", "review"],
        &["codex", "cloud-tasks"],
        &["codex", "help"],
    ] {
        assert_eq!(
            launch_read(codex, line),
            crate::agent_resume::LaunchRead::Headless,
            "{line:?}"
        );
    }
    // A flag the table does not know may take the next word as its value or not: the read ends
    // there, and the subcommand after it is never taken for a prompt (review N4).
    for line in [
        &["codex", "--newflag", "v", "exec", "go"][..],
        &["codex", "--newflag", "--search"],
        &["codex", "-Z", "--search"],
    ] {
        assert_eq!(
            launch_read(codex, line),
            crate::agent_resume::LaunchRead::Unread,
            "{line:?}"
        );
    }
    // A session's own subcommands are no headless run.
    assert_eq!(
        launch_read(codex, &["codex", "fork", SESSION, "--search"]),
        read_launch(&["--search"], &[])
    );

    let message = attention_wire::Message {
        capability: "cap".to_owned(),
        family: attention_map::CLAUDE_CODE.to_owned(),
        event: "Stop".to_owned(),
        id: None,
        text: None,
        resume: Some(Heard {
            id: SESSION.to_owned(),
            cwd: FOLDER.to_owned(),
            home: None,
            launch: None,
        }),
        another_client: false,
        ended: None,
        command: None,
        sent: None,
    };
    let sent = attention_wire::with_launch(message.clone(), claude, || {
        Some(agent_argv(&["claude", "-p", "summarise"]))
    });
    assert_eq!(sent.resume, None, "a printed run's turn names no session");
    assert_eq!(sent.text, message.text, "and the line still goes");
}

/// RED (row 74, T8) — **a batch file is handed no word `cmd.exe` would rewrite**: through npm's
/// `claude.cmd` a launch with a `%`, a `"` or a `!` in any word is not carried at all, and the pane
/// says it came back without its launch arguments; the same launch through the native program is
/// carried whole, and a batch file is handed a launch with none of them.
///
/// MUTATION (plant `plant-74-cmd-unsafe-carried.py`): the batch-file refusal dropped from
/// `replayed_launch`, and `%PATH%` reaches `cmd`.
#[test]
fn a_cmd_shim_resume_carries_no_word_cmd_would_rewrite() {
    let claude = &VENDORS[0];
    let shim = Path::new(r"C:\Users\someone\AppData\Roaming\npm\claude.CMD");
    for word in ["%PATH%", r#"say "hi""#, "bang!"] {
        let record = launched_claude(&["--append-system-prompt", word], &[]);
        let through_cmd = crate::agent_resume::replayed_launch(claude, &record, shim);
        assert!(through_cmd.words.is_empty(), "{word}: not carried");
        assert_eq!(
            through_cmd.said.map(|said| said.text()).as_deref(),
            Some("Claude Code resumed without its launch arguments."),
            "{word}"
        );
        let native =
            crate::agent_resume::replayed_launch(claude, &record, Path::new(NATIVE_CLAUDE));
        assert_eq!(
            native.words,
            launch_words(&["--append-system-prompt", word])
        );
        assert_eq!(native.said, None);
    }
    let plain = launched_claude(&["--model", "opus"], &[]);
    assert_eq!(
        crate::agent_resume::replayed_launch(claude, &plain, shim).words,
        launch_words(&["--model", "opus"])
    );
}

/// RED (row 74) — **the pane opens with the one line, only for a resume its birth started**: the
/// flags the launch dropped, or that the launch could not be read; nothing for a launch carried
/// whole, for a record that never had one (an old record, T4's other half) and for a resume whose
/// folder was found gone, which says the could-not-resume line instead.
#[test]
fn a_resumed_pane_says_what_its_launch_came_back_without() {
    let decision = |program: &str| BirthDecision {
        started: Started::AsAsked,
        spawn_profile: "claude".to_owned(),
        spawn_place: Some(PathBuf::from(FOLDER)),
        at_shell_home: false,
        named: false,
        program: Some(PathBuf::from(program)),
        program_kind: profiles::ShellProgram::Native,
        unless_gone: None,
    };
    let line = |record: AgentRecordV1, started: bool| {
        let seed = resume_seed("claude", record);
        let landing = if started {
            ChildLanding::Running
        } else {
            ChildLanding::NotStarted
        };
        let child = RegisteredChild::landed(&seed.agent, Path::new(NATIVE_CLAUDE), landing);
        resumed_without_line(&seed, &decision(NATIVE_CLAUDE), child.resume_runs())
    };
    assert_eq!(
        line(launched_claude(&["--model", "opus"], &["-w"]), true).as_deref(),
        Some("Claude Code resumed without -w.")
    );
    assert_eq!(
        line(
            AgentRecordV1 {
                launch: Some(Box::new(bt_persist::AgentLaunchV1::unread())),
                ..claude_record()
            },
            true
        )
        .as_deref(),
        Some("Claude Code resumed without its launch arguments.")
    );
    assert_eq!(line(launched_claude(&["--model", "opus"], &[]), true), None);
    assert_eq!(
        line(claude_record(), true),
        None,
        "an old record says nothing"
    );
    assert_eq!(
        line(launched_claude(&[], &["-w"]), false),
        None,
        "a resume that was not started says the other line"
    );
    // An old record resumes exactly as it did before row 74.
    let old = crate::agent_resume::replayed_launch(
        &VENDORS[0],
        &claude_record(),
        Path::new(NATIVE_CLAUDE),
    );
    assert!(old.words.is_empty() && old.said.is_none());
    assert_eq!(
        VENDORS[0].arguments(SESSION, &old.words),
        agent_argv(&["--resume", SESSION])
    );
}

/// RED (row 74) — **a launch is read only off a shape the table names**: the vendor's own program
/// (any case, a Windows `.exe`, or a Codex named by its target), or `node` and the vendor's entry
/// script; a wrapper, a runtime flag before the script and another program are a launch not read.
#[test]
fn a_launch_is_read_only_off_a_shape_the_table_names() {
    let (claude, codex) = (&VENDORS[0], &VENDORS[1]);
    for line in [
        &[r"C:\Users\someone\.local\bin\CLAUDE.EXE", "--verbose"][..],
        &["/opt/homebrew/bin/claude", "--verbose"],
        &[
            r"C:\Program Files\nodejs\node.exe",
            r"C:\Users\someone\AppData\Roaming\npm\node_modules\@anthropic-ai\claude-code\cli.js",
            "--verbose",
        ],
        &["node", "/usr/local/bin/claude", "--verbose"],
    ] {
        assert_eq!(
            launch_read(claude, line),
            read_launch(&["--verbose"], &[]),
            "{line:?}"
        );
    }
    for line in [
        &[
            "node",
            "--inspect",
            "/usr/local/lib/claude-code/cli.js",
            "--verbose",
        ][..],
        &["npx", "@anthropic-ai/claude-code", "--verbose"],
        &["node", "/usr/local/lib/not-claude-code/cli.js"],
        &["node", "/usr/local/lib/claude-code/cli.js", "--verbose"],
        &["bash", "-c", "claude --verbose"],
        &[],
    ] {
        assert_eq!(
            launch_read(claude, line),
            crate::agent_resume::LaunchRead::Unread,
            "{line:?}"
        );
    }
    assert_eq!(
        launch_read(codex, &["codex-aarch64-apple-darwin", "--search"]),
        read_launch(&["--search"], &[])
    );
}

/// **Every shell the resume road runs a command through quotes the POSIX way** (row 74): the
/// launch words [`crate::agent_resume::Vendor::shell_command`] hands a shell are in POSIX single
/// quotes, which are literal only in a shell of that grammar. A family is given
/// [`profiles::CommandFlags`] — becomes a road — only with that grammar; one of another (fish's
/// quotes take a backslash, csh's a `!`) is added with its own quoting first.
#[test]
fn every_shell_the_resume_road_runs_quotes_the_posix_way() {
    for family in profiles::SHELL_FAMILIES {
        if family.command_flags.is_some() {
            assert_eq!(
                family.grammar,
                crate::shell_literal::ShellGrammar::Posix,
                "{:?}",
                family.stems
            );
        }
    }
}
