//! Settings ▸ Agents: the rows about Folio's entry and the hosted servers (0.5.0
//! T-05-AGENTS-PAGE) — read from the agents' own files in scratch folders, never a person's own.
//! The *Authorized* table's tests stand beside `grants.json`'s owner's
//! (`grant_records_tests.rs`), where its desk and face fixtures are.

use std::path::{Path, PathBuf};

use bt_workbench::session::SessionId;

use super::*;
use crate::attention_ownership::Decision;
use crate::mcp_registration::{Asked, McpEntryStep};

/// A scratch folder of its own for one test, under `target/tb-tests`.
fn scratch(name: &str) -> crate::test_support::ScratchFolder {
    crate::test_support::ScratchFolder::create(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/tb-tests")
            .join(bt_testpath::unique_name(&format!("folio-agents-{name}"))),
    )
}

/// This copy, as a test spells it: a `folio.exe` file standing in the scratch folder.
fn this_copy_in(dir: &Path) -> PathBuf {
    let exe = dir.join("Folio").join("folio.exe");
    std::fs::create_dir_all(exe.parent().unwrap()).unwrap();
    std::fs::write(&exe, b"this copy").unwrap();
    exe
}

/// A JSON string literal of a path.
fn quoted(path: &Path) -> String {
    serde_json::Value::from(path.display().to_string()).to_string()
}

/// A TOML basic string of a path.
fn toml_quoted(path: &Path) -> String {
    toml_edit::Value::from(path.display().to_string())
        .decorated("", "")
        .to_string()
}

/// `.claude.json` with this copy's entry, and `private` as a project's own entry named `folio`.
fn claude_file_with_entry(exe: &Path, private: &Path) -> String {
    format!(
        "{{\"mcpServers\": {{\"folio\": {{\"type\": \"stdio\", \"command\": {}, \"args\": [\"mcp\"]}}}}, \
         \"projects\": {{{}: {{\"mcpServers\": {{\"folio\": {{\"command\": \"node\"}}}}}}}}}}",
        quoted(exe),
        quoted(private)
    )
}

fn session(n: u8) -> SessionId {
    SessionId::parse(&format!("{n:032x}")).expect("a session id")
}

/// One run of `step` over the two account folders, its answer for the page.
fn read(step: &McpEntryStep, accounts: [&Path; 2], exe: &Path, data: &Path) -> EntriesSnapshot {
    let _ = step.scan_and_repair(
        accounts.map(|folder| Some(folder.to_path_buf())),
        exe,
        data,
        &ownership::what_stands,
        |_| false,
        &|_| {},
    );
    step.take_snapshot().expect("every run answers")
}

/// No take-over consent stands for any file.
fn no_consent(_: &Path) -> bool {
    false
}

/// The words of every line of `lines`.
fn words(lines: &AgentLines) -> Vec<String> {
    lines
        .iter()
        .map(|(line, _)| format!("{} | {}", line.name, line.detail))
        .collect()
}

/// RED — **the rows reflect the agents' own files, read again each time**: Claude Code's switch is
/// on over this copy's entry and Codex's off over a file with none; a folder Folio wrote in is
/// listed with *Remove*, a folder answered *Not now* with *Add*; a project's private entry and a
/// project file at a folder a hook reported are listed as used instead — the second still on a
/// later run no hook reported anything in, and gone once the project file is; and a change to the
/// file is what the next read shows, with nothing kept from the one before.
///
/// MUTATION (plant P4): read the project shadows at this run's reports only — the second run
/// loses the project's line. MUTATION (plant P3): answer the switch from a value set at the
/// press rather than the read — the removed entry still reads On.
#[test]
fn the_rows_reflect_the_agents_own_files_read_again_each_time() {
    let dir = scratch("files");
    let exe = this_copy_in(&dir);
    let data = dir.join("data");
    let claude = dir.join("claude");
    let codex = dir.join("codex");
    let written = dir.join("written");
    let declined = dir.join("declined");
    let project = dir.join("project");
    let private = dir.join("private");
    for folder in [&claude, &codex, &written, &declined, &project] {
        std::fs::create_dir_all(folder).unwrap();
    }
    let claude_file = registration::entry_file(McpAgent::ClaudeCode, &claude);
    std::fs::write(&claude_file, claude_file_with_entry(&exe, &private)).unwrap();
    std::fs::write(
        registration::entry_file(McpAgent::Codex, &codex),
        "model = \"o4\"\n",
    )
    .unwrap();
    std::fs::write(
        registration::entry_file(McpAgent::ClaudeCode, &written),
        "{}",
    )
    .unwrap();
    assert_eq!(
        registration::apply_at(
            McpAgent::ClaudeCode,
            &registration::entry_file(McpAgent::ClaudeCode, &written),
            Decision::Install,
            &exe,
            &data,
        ),
        EntryOutcome::Installed
    );
    registration::note_not_now(&data, McpAgent::ClaudeCode, &declined).unwrap();
    std::fs::write(
        project.join(".mcp.json"),
        "{\"mcpServers\": {\"folio\": {\"command\": \"x\"}}}",
    )
    .unwrap();
    let step = McpEntryStep::new();
    step.ask(Asked {
        agent: McpAgent::ClaudeCode,
        folder: None,
        cwd: Some(project.clone()),
        session: session(1),
    });
    let entries = read(&step, [&claude, &codex], &exe, &data);
    let claude_part = &entries.agents[McpAgent::ClaudeCode.index()];
    assert_eq!(
        entry_switch(McpAgent::ClaudeCode, Some(claude_part)),
        settings::EntrySwitch {
            on: Some(true),
            enabled: true,
            line: None,
        }
    );
    assert_eq!(
        entry_switch(
            McpAgent::Codex,
            Some(&entries.agents[McpAgent::Codex.index()])
        )
        .on,
        Some(false)
    );
    let lines = entry_lines(McpAgent::ClaudeCode, claude_part, &no_consent);
    let actions: Vec<_> = lines.iter().map(|(_, action)| action.clone()).collect();
    assert!(
        actions.contains(&Some(AgentLineAction::Remove(
            McpAgent::ClaudeCode,
            written.to_path_buf()
        ))),
        "{:?}",
        words(&lines)
    );
    assert!(
        actions.contains(&Some(AgentLineAction::Add(
            McpAgent::ClaudeCode,
            declined.to_path_buf()
        ))),
        "{:?}",
        words(&lines)
    );
    let said = words(&lines).join("\n");
    assert!(said.contains(&private.display().to_string()), "{said}");
    assert!(said.contains(&project.display().to_string()), "{said}");

    // A later run that no hook asked for still reads the project file at the place reported.
    let again = read(&step, [&claude, &codex], &exe, &data);
    let said = words(&entry_lines(
        McpAgent::ClaudeCode,
        &again.agents[McpAgent::ClaudeCode.index()],
        &no_consent,
    ))
    .join("\n");
    assert!(
        said.contains(&project.display().to_string()),
        "the place is read again: {said}"
    );

    // The person removes the project's entry and Folio's own: the next read says so.
    std::fs::remove_file(project.join(".mcp.json")).unwrap();
    std::fs::write(&claude_file, "{\"numStartups\": 3}").unwrap();
    let after = read(&step, [&claude, &codex], &exe, &data);
    let claude_part = &after.agents[McpAgent::ClaudeCode.index()];
    assert_eq!(
        entry_switch(McpAgent::ClaudeCode, Some(claude_part)).on,
        Some(false),
        "the file's answer, not the last one"
    );
    let said = words(&entry_lines(McpAgent::ClaudeCode, claude_part, &no_consent)).join("\n");
    assert!(!said.contains(&project.display().to_string()), "{said}");
    assert!(!said.contains(&private.display().to_string()), "{said}");
}

/// RED — **a person's own `folio` entry is said, and the switch takes no press**; a file that does
/// not read is said by its own sentence, and no switch is drawn before a read has answered.
///
/// MUTATION: leave the person's entry's switch pressable — `enabled` reads true.
#[test]
fn a_persons_entry_is_said_and_its_switch_takes_no_press() {
    let dir = scratch("theirs");
    let exe = this_copy_in(&dir);
    let data = dir.join("data");
    let claude = dir.join("claude");
    let codex = dir.join("codex");
    std::fs::create_dir_all(&claude).unwrap();
    std::fs::create_dir_all(&codex).unwrap();
    std::fs::write(
        registration::entry_file(McpAgent::ClaudeCode, &claude),
        "{\"mcpServers\": {\"folio\": {\"command\": \"my-folio-server\"}}}",
    )
    .unwrap();
    std::fs::write(
        registration::entry_file(McpAgent::Codex, &codex),
        "this is = not = toml",
    )
    .unwrap();
    let entries = read(&McpEntryStep::new(), [&claude, &codex], &exe, &data);
    let theirs = entry_switch(
        McpAgent::ClaudeCode,
        Some(&entries.agents[McpAgent::ClaudeCode.index()]),
    );
    assert_eq!(theirs.on, Some(false));
    assert!(!theirs.enabled);
    assert!(
        theirs
            .line
            .is_some_and(|line| line.contains("my-folio-server")),
        "{theirs:?}"
    );
    let unread = entry_switch(
        McpAgent::Codex,
        Some(&entries.agents[McpAgent::Codex.index()]),
    );
    assert!(!unread.enabled);
    assert!(unread.line.is_some());
    assert_eq!(
        entry_switch(McpAgent::Codex, None),
        settings::EntrySwitch::default(),
        "nothing before a read"
    );
}

/// RED — **Codex's approval mode for Folio's tools is read off its file**: Folio's table's
/// `default_tools_approval_mode` as written, Codex's default `auto` when the table has none, and
/// no line where Codex has no Folio entry.
#[test]
fn codexs_approval_mode_is_read_off_its_file() {
    let dir = scratch("approval");
    let exe = this_copy_in(&dir);
    let data = dir.join("data");
    let claude = dir.join("claude");
    let codex = dir.join("codex");
    std::fs::create_dir_all(&claude).unwrap();
    std::fs::create_dir_all(&codex).unwrap();
    let codex_file = registration::entry_file(McpAgent::Codex, &codex);
    let table = format!(
        "[mcp_servers.folio]\ncommand = {}\nargs = [\"mcp\"]\nenv_vars = [\"FOLIO_TOOL_CAP\", \"FOLIO_TOOL_PIPE\"]\n",
        toml_quoted(&exe)
    );
    std::fs::write(&codex_file, &table).unwrap();
    let step = McpEntryStep::new();
    let lines = approval_lines(Some(&read(&step, [&claude, &codex], &exe, &data)));
    assert_eq!(
        words(&lines),
        [format!("{} | ", i18n::codex_approval_mode_line("auto"))]
    );
    std::fs::write(
        &codex_file,
        format!("{table}default_tools_approval_mode = \"prompt\"\n"),
    )
    .unwrap();
    let lines = approval_lines(Some(&read(&step, [&claude, &codex], &exe, &data)));
    assert_eq!(
        words(&lines),
        [format!("{} | ", i18n::codex_approval_mode_line("prompt"))]
    );
    std::fs::write(&codex_file, "model = \"o4\"\n").unwrap();
    assert!(approval_lines(Some(&read(&step, [&claude, &codex], &exe, &data))).is_empty());
}

/// RED (plant P1, the brief's) — **no line shows a secret**: a hosted server's command, arguments,
/// plain values and secret names never leave the reader, and its line is its name and whether it
/// is trusted; an empty list says *None.*, an unreadable one lists nothing.
///
/// MUTATION: put a server's arguments in its line — `--token=` appears.
#[test]
fn no_line_shows_a_servers_values_or_its_secret_names() {
    let dir = scratch("servers");
    let data = dir.join("data");
    std::fs::create_dir_all(&data).unwrap();
    assert_eq!(
        crate::hosted_servers::read_hosted_servers(&data),
        HostedServersRead::Listed(Vec::new()),
        "no file is no server"
    );
    std::fs::write(
        data.join(crate::hosted_servers::HOSTED_SERVERS_FILE),
        r#"{"version": 1, "servers": [
            {"id": "files", "name": "Files", "generation": 2, "command": "node",
             "args": ["server.js", "--token=abc123"], "env": {"API_TOKEN": "tok-456"},
             "secret_names": ["GITHUB_TOKEN"], "trusted": true},
            {"id": "notes", "name": "Notes", "generation": 1, "command": "notes-mcp"}
        ]}"#,
    )
    .unwrap();
    let servers = crate::hosted_servers::read_hosted_servers(&data);
    let lines = server_lines(Some(&servers));
    let said = words(&lines).join("\n");
    assert_eq!(
        words(&lines),
        [
            format!("Files | {}", Text::HostedTrusted.text()),
            format!("Notes | {}", Text::HostedNotTrusted.text()),
        ]
    );
    for secret in ["abc123", "tok-456", "GITHUB_TOKEN", "API_TOKEN", "node"] {
        assert!(!said.contains(secret), "{secret} in {said}");
    }
    let settings = bt_persist::SettingsV1::default();
    let names = ResourceNames {
        settings: &settings,
        settings_unread: false,
        servers: Some(&servers),
    };
    assert_eq!(
        names.resource_name_of(ResourceKind::Server, "files"),
        "Files"
    );
    assert_eq!(
        names.resource_name_of(ResourceKind::Server, "gone"),
        Text::GrantResourceRemoved.text()
    );
    assert_eq!(
        words(&server_lines(Some(&HostedServersRead::Listed(Vec::new())))),
        [format!("{} | ", Text::AgentsListNone.text())]
    );
    std::fs::write(
        data.join(crate::hosted_servers::HOSTED_SERVERS_FILE),
        r#"{"version": 1, "servers": [], "extra": true}"#,
    )
    .unwrap();
    let unreadable = crate::hosted_servers::read_hosted_servers(&data);
    assert_eq!(unreadable, HostedServersRead::Unreadable);
    assert!(server_lines(Some(&unreadable)).is_empty());
}

/// RED — **a calendar's grant is named by its name, never by anything its record does not show**;
/// a profile, a mail account and the tiers by theirs; a resource whose record is gone is
/// *Removed*.
#[test]
fn a_grants_resource_is_named_from_its_record() {
    let mut settings = bt_persist::SettingsV1::default();
    settings
        .connectors
        .calendar
        .push(bt_persist::CalendarAccountV1 {
            id: "c1".to_owned(),
            generation: 1,
            name: "Team".to_owned(),
            host: "calendar.example.com".to_owned(),
            refresh_minutes: 30,
            state: bt_persist::MailAccountStateV1::Kept,
        });
    settings
        .browser
        .profiles
        .push(bt_persist::BrowserProfileV1 {
            id: "p1".to_owned(),
            name: "school Canvas".to_owned(),
            made: 1,
            used: 0,
            ask_before_acting: false,
            social: false,
            state: bt_persist::BrowserProfileStateV1::Ready,
            store: None,
        });
    let names = ResourceNames {
        settings: &settings,
        settings_unread: false,
        servers: None,
    };
    assert_eq!(names.resource_name_of(ResourceKind::Calendar, "c1"), "Team");
    assert_eq!(
        names.resource_name_of(ResourceKind::Profile, "p1"),
        "school Canvas"
    );
    assert_eq!(
        names.resource_name_of(ResourceKind::Tier, "read_other"),
        Text::GrantResourceOtherTabs.text()
    );
    assert_eq!(
        names.resource_name_of(ResourceKind::Mail, "m9"),
        Text::GrantResourceRemoved.text()
    );
}

// ── The fix round of Codex's review (2026-12-06) ─────────────────────────────────────────────────

/// Another living Folio: a `folio.exe` standing in its own folder.
fn living_copy_in(dir: &Path, name: &str) -> PathBuf {
    let exe = dir.join(name).join("folio.exe");
    std::fs::create_dir_all(exe.parent().unwrap()).unwrap();
    std::fs::write(&exe, b"another copy").unwrap();
    exe
}

/// `.claude.json` whose entry runs `program`.
fn claude_entry_of(program: &Path) -> String {
    format!(
        "{{\"mcpServers\": {{\"folio\": {{\"type\": \"stdio\", \"command\": {}, \"args\": [\"mcp\"]}}}}}}",
        quoted(program)
    )
}

/// RED (plant P7, Codex's review P1-1) — **a take-over names whose entry a second press replaces,
/// from the press's own outcome, and never replaces a copy found since**: the first press over
/// copy A's entry writes nothing and its notice names A and the 30 seconds; the file now holds copy
/// B's entry (B took it after the last scan); the second press, within the 30 seconds, still writes
/// nothing — the consent was for A — and its notice names B; a third press, B's consent, replaces
/// B's entry with this copy's.
///
/// MUTATION (P7): say a take-over as a press that did not add — the copy is never named.
#[test]
fn a_take_over_names_the_copy_it_replaces_and_never_another() {
    let dir = scratch("takeover");
    let exe = this_copy_in(&dir);
    let data = dir.join("data");
    let first = living_copy_in(&dir, "Folio A");
    let second = living_copy_in(&dir, "Folio B");
    let folder = dir.join("claude");
    std::fs::create_dir_all(&folder).unwrap();
    let file = registration::entry_file(McpAgent::ClaudeCode, &folder);
    std::fs::write(&file, claude_entry_of(&first)).unwrap();
    let now = std::time::Instant::now();
    let mut takeover = None;
    let outcome = press_entry_at(
        &mut takeover,
        McpAgent::ClaudeCode,
        &file,
        true,
        &exe,
        &data,
        now,
    );
    assert_eq!(outcome, EntryOutcome::TakeOverRequired(vec![first.clone()]));
    let said = entry_press_notice(true, &outcome, true).expect("a take-over is said");
    assert_eq!(
        said,
        Text::McpEntryTakeOver
            .text()
            .replace("{path}", &first.display().to_string()),
        "the copy that owns the entry, then what a second press does"
    );

    std::fs::write(&file, claude_entry_of(&second)).unwrap();
    let outcome = press_entry_at(
        &mut takeover,
        McpAgent::ClaudeCode,
        &file,
        true,
        &exe,
        &data,
        now,
    );
    assert_eq!(
        outcome,
        EntryOutcome::TakeOverRequired(vec![second.clone()]),
        "the consent was for the first copy, not the one found since"
    );
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        claude_entry_of(&second)
    );
    let said = entry_press_notice(true, &outcome, true).expect("said again");
    assert!(said.contains(&second.display().to_string()), "{said}");
    assert!(!said.contains(&first.display().to_string()), "{said}");

    let outcome = press_entry_at(
        &mut takeover,
        McpAgent::ClaudeCode,
        &file,
        true,
        &exe,
        &data,
        now,
    );
    assert_eq!(
        outcome,
        EntryOutcome::Installed,
        "the second copy's consent takes it over"
    );
}

/// RED — **a press's notice says what happened**: nothing when the press took effect and its
/// record followed; that the record did not follow when the entry changed anyway; not added, not
/// removed otherwise; a removal that left another copy's entry names it.
#[test]
fn a_press_notice_says_what_happened() {
    assert_eq!(
        entry_press_notice(true, &EntryOutcome::Installed, true),
        None
    );
    assert_eq!(
        entry_press_notice(false, &EntryOutcome::Removed, true),
        None
    );
    assert_eq!(
        entry_press_notice(false, &EntryOutcome::Unchanged, true),
        None
    );
    assert_eq!(
        entry_press_notice(true, &EntryOutcome::Installed, false).as_deref(),
        Some(Text::McpEntryNotRecorded.text())
    );
    assert_eq!(
        entry_press_notice(false, &EntryOutcome::Removed, false).as_deref(),
        Some(Text::McpEntryNotRecorded.text())
    );
    assert_eq!(
        entry_press_notice(true, &EntryOutcome::LeftTheirs("x".to_owned()), true).as_deref(),
        Some(Text::McpOfferNotAdded.text())
    );
    assert_eq!(
        entry_press_notice(false, &EntryOutcome::Refused("no"), true).as_deref(),
        Some(Text::McpEntryNotRemoved.text())
    );
    let kept = entry_press_notice(
        false,
        &EntryOutcome::LeftOther(vec![PathBuf::from("Other Folio")]),
        true,
    )
    .expect("said");
    assert!(kept.starts_with(Text::McpEntryLeftOther.text()) && kept.contains("Other Folio"));
}

/// RED (Codex's review P2-2) — **a folder a hook reported once, and a folder declined, are read on
/// every later run**: a project shadow at a custom folder Folio never wrote stays listed on a run
/// no hook asked for; a declined folder the person has since put Folio's entry in is listed with
/// *Remove*, never offered *Add* over it.
///
/// MUTATION: scan only the account's, the record's and this run's folders — the custom folder's
/// shadow is lost on the second run, and the declined folder keeps its *Add*.
#[test]
fn a_reported_folder_and_a_declined_one_are_read_on_every_run() {
    let dir = scratch("retained");
    let exe = this_copy_in(&dir);
    let data = dir.join("data");
    let claude = dir.join("claude");
    let codex = dir.join("codex");
    let custom = dir.join("custom");
    let declined = dir.join("declined");
    let project = dir.join("project");
    for folder in [&claude, &codex, &custom, &declined, &project] {
        std::fs::create_dir_all(folder).unwrap();
    }
    std::fs::write(
        registration::entry_file(McpAgent::ClaudeCode, &custom),
        "{}",
    )
    .unwrap();
    std::fs::write(
        project.join(".mcp.json"),
        "{\"mcpServers\": {\"folio\": {\"command\": \"x\"}}}",
    )
    .unwrap();
    registration::note_not_now(&data, McpAgent::ClaudeCode, &declined).unwrap();
    let step = McpEntryStep::new();
    step.ask(Asked {
        agent: McpAgent::ClaudeCode,
        folder: Some(custom.clone()),
        cwd: Some(project.clone()),
        session: session(2),
    });
    let _ = read(&step, [&claude, &codex], &exe, &data);
    let _ = step.take_offers();
    std::fs::write(
        registration::entry_file(McpAgent::ClaudeCode, &declined),
        claude_entry_of(&exe),
    )
    .unwrap();
    let again = read(&step, [&claude, &codex], &exe, &data);
    let lines = entry_lines(
        McpAgent::ClaudeCode,
        &again.agents[McpAgent::ClaudeCode.index()],
        &no_consent,
    );
    let said = words(&lines).join("\n");
    assert!(said.contains(&project.display().to_string()), "{said}");
    let actions: Vec<_> = lines.into_iter().filter_map(|(_, action)| action).collect();
    assert!(
        actions.contains(&AgentLineAction::Remove(
            McpAgent::ClaudeCode,
            declined.to_path_buf()
        )),
        "{actions:?}"
    );
    assert!(
        !actions.contains(&AgentLineAction::Add(
            McpAgent::ClaudeCode,
            declined.to_path_buf()
        )),
        "{actions:?}"
    );
}

/// RED (Codex's review P2-8) — **Codex's mode is read only off Folio's own table**: the implicit
/// parent of the person's `[mcp_servers.folio.tools.x]` is no entry; a mode Codex does not take,
/// or a value of another type, says nothing; an omitted key on a real entry is `auto`.
#[test]
fn codexs_mode_is_read_only_off_a_real_entry() {
    use crate::mcp_registration::codex_approval_mode;
    assert_eq!(
        codex_approval_mode("[mcp_servers.folio.tools.example]\napproval_mode = \"approve\"\n"),
        None
    );
    assert_eq!(
        codex_approval_mode("[mcp_servers.folio]\ncommand = \"f\"\n").as_deref(),
        Some("auto")
    );
    assert_eq!(
        codex_approval_mode(
            "[mcp_servers.folio]\ncommand = \"f\"\ndefault_tools_approval_mode = \"writes\"\n"
        )
        .as_deref(),
        Some("writes")
    );
    assert_eq!(
        codex_approval_mode(
            "[mcp_servers.folio]\ncommand = \"f\"\ndefault_tools_approval_mode = \"sometimes\"\n"
        ),
        None
    );
    assert_eq!(
        codex_approval_mode(
            "[mcp_servers.folio]\ncommand = \"f\"\ndefault_tools_approval_mode = 3\n"
        ),
        None
    );
}

/// RED (Codex's review copy nits) — **an entry named `folio` with no command is not Folio's, and
/// its URL is never shown; one whose owner the machine will not say about takes no press**.
#[test]
fn an_entry_with_no_command_or_an_unknown_owner_takes_no_press() {
    let place = |found| AgentEntries {
        account: Some(EntryPlace {
            folder: PathBuf::from("C:/claude"),
            file: PathBuf::from("C:/claude/.claude.json"),
            found,
            held: false,
        }),
        ..AgentEntries::default()
    };
    let url = entry_switch(
        McpAgent::ClaudeCode,
        Some(&place(EntryFound::Theirs(String::new()))),
    );
    assert!(!url.enabled);
    assert_eq!(url.line, Some(Text::McpEntryNotFolios.text()));
    let unknown = entry_switch(
        McpAgent::ClaudeCode,
        Some(&place(EntryFound::Found(HooksFound::OwnerUnknown))),
    );
    assert!(!unknown.enabled);
    assert_eq!(unknown.line, Some(Text::McpEntryOwnerUnknown.text()));
    let other = AgentEntries {
        others: vec![EntryPlace {
            folder: PathBuf::from("C:/other"),
            file: PathBuf::from("C:/other/.claude.json"),
            found: EntryFound::Found(HooksFound::OwnerUnknown),
            held: false,
        }],
        ..AgentEntries::default()
    };
    let lines = entry_lines(McpAgent::ClaudeCode, &other, &no_consent);
    assert_eq!(lines[0].1, None, "no Remove the writer would refuse");
}

/// RED (Codex's review P2-6) — **a server's grant is *Removed* only once its list was read and
/// holds no such server**: before the read it says so, and an unreadable list says so.
#[test]
fn a_servers_grant_is_removed_only_when_the_list_says_so() {
    let settings = bt_persist::SettingsV1::default();
    let named = |servers| {
        ResourceNames {
            settings: &settings,
            settings_unread: false,
            servers,
        }
        .resource_name_of(ResourceKind::Server, "files")
    };
    assert_eq!(named(None), Text::GrantResourceNotRead.text());
    assert_eq!(
        named(Some(&HostedServersRead::Unreadable)),
        Text::GrantResourceUnreadable.text()
    );
    assert_eq!(
        named(Some(&HostedServersRead::Listed(Vec::new()))),
        Text::GrantResourceRemoved.text()
    );
}

/// RED (Codex's review P2-4) — **a line's identity is what it acts on**: two grants' revokes, two
/// folders' verbs and one folder's *Add* and *Remove* are told apart, and the same action is the
/// same identity on every derivation.
#[test]
fn a_lines_identity_is_what_it_acts_on() {
    let add = AgentLineAction::Add(McpAgent::ClaudeCode, PathBuf::from("C:/a"));
    let remove = AgentLineAction::Remove(McpAgent::ClaudeCode, PathBuf::from("C:/a"));
    let other = AgentLineAction::Add(McpAgent::ClaudeCode, PathBuf::from("C:/b"));
    assert_ne!(add.ident(), remove.ident());
    assert_ne!(add.ident(), other.ident());
    assert_eq!(add.ident(), add.clone().ident());
    assert_ne!(add.ident(), 0, "0 is no action's");
}

/// RED (Codex's review P2-3) — **a Settings answer for a folder takes its offer off every pane**:
/// an offer stands on two sessions' panes and another folder's on a third; the page answers for
/// the first folder; neither of its sessions wears a strip, and the other folder's stays.
///
/// MUTATION: leave the standing offer — both panes still offer *Add*.
#[test]
fn a_settings_answer_takes_the_folders_offer_off_every_pane() {
    use crate::mcp_offer::McpOffers;
    use crate::mcp_registration::Offered;

    let step = McpEntryStep::new();
    let folder = PathBuf::from("C:/reported");
    let elsewhere = PathBuf::from("C:/elsewhere");
    let offer = |folder: &Path, session| Offered {
        agent: McpAgent::ClaudeCode,
        folder: folder.to_path_buf(),
        file: registration::entry_file(McpAgent::ClaudeCode, folder),
        session,
    };
    let mut offers = McpOffers::default();
    offers.adopt(vec![offer(&folder, session(1)), offer(&folder, session(2))]);
    assert!(offers.strip_of(session(1)).is_some() && offers.strip_of(session(2)).is_some());
    offers.adopt(vec![offer(&elsewhere, session(3))]);
    assert!(offers.answered_in_settings(&step, McpAgent::ClaudeCode, &folder));
    assert!(offers.strip_of(session(1)).is_none());
    assert!(offers.strip_of(session(2)).is_none());
    assert!(
        offers.strip_of(session(3)).is_some(),
        "another folder's offer stays"
    );
}

// ── Codex's second pass (2026-12-06) ─────────────────────────────────────────────────────────────

/// RED (plant P10, Codex's second pass P2-1) — **a folder declined is never repaired, even when a
/// hook also reported it**: the same folder answered *Not now* and reported by a hook holds a gone
/// copy's entry; the run reads it and writes nothing there.
///
/// MUTATION (P10): let any report make a folder repairable (`|=`) — the gone copy's entry is
/// rewritten to this copy.
#[test]
fn a_declined_folder_is_never_repaired_even_when_reported() {
    let dir = scratch("declined-reported");
    let exe = this_copy_in(&dir);
    let data = dir.join("data");
    let claude = dir.join("claude");
    let codex = dir.join("codex");
    let declined = dir.join("declined");
    for folder in [&claude, &codex, &declined] {
        std::fs::create_dir_all(folder).unwrap();
    }
    let gone = dir.join("Old Folio").join("folio.exe");
    let file = registration::entry_file(McpAgent::ClaudeCode, &declined);
    let text = claude_entry_of(&gone);
    std::fs::write(&file, &text).unwrap();
    registration::note_not_now(&data, McpAgent::ClaudeCode, &declined).unwrap();
    let step = McpEntryStep::new();
    step.ask(Asked {
        agent: McpAgent::ClaudeCode,
        folder: Some(declined.clone()),
        cwd: None,
        session: session(4),
    });
    let _ = read(&step, [&claude, &codex], &exe, &data);
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        text,
        "a declined folder is read, never written"
    );
}

/// RED (Codex's second pass P2-2) — **a run that began before the page answered for a folder
/// publishes no offer for it**: a run stamped before the answer finds the folder's offer; the
/// page answers; the run's offer is refused at publication and nothing is adopted onto a pane. A
/// run that begins after the answer publishes again.
///
/// MUTATION: publish without the stamp's check — the answered folder's strip comes back.
#[test]
fn a_run_begun_before_a_settings_answer_publishes_no_offer_for_it() {
    use crate::mcp_offer::McpOffers;
    use crate::mcp_registration::Offered;

    let step = McpEntryStep::new();
    let folder = PathBuf::from("C:/reported");
    let offer = Offered {
        agent: McpAgent::ClaudeCode,
        folder: folder.clone(),
        file: registration::entry_file(McpAgent::ClaudeCode, &folder),
        session: session(5),
    };
    let stamp = step.run_begins();
    let mut offers = McpOffers::default();
    offers.answered_in_settings(&step, McpAgent::ClaudeCode, &folder);
    assert!(!step.publish_offer(offer.clone(), stamp));
    offers.adopt(step.take_offers());
    assert!(offers.strip_of(session(5)).is_none());
    let later = step.run_begins();
    assert!(step.publish_offer(offer, later), "a later run is not stale");
}

/// RED (plant P11, Codex's second pass P2-3) — **a take-over found through a folder's line is
/// confirmed on that line after the rescan**: *Add* on a declined folder meets another copy's
/// entry put there meanwhile; the rescan lists the folder as that copy's; while the consent stands
/// the line keeps *Add*, and that press — the second, on the same file — takes the entry over.
///
/// MUTATION (P11): drop the confirming verb — the line has none after the rescan.
#[test]
fn a_take_over_is_confirmed_on_the_folders_line_after_the_rescan() {
    let dir = scratch("confirm");
    let exe = this_copy_in(&dir);
    let data = dir.join("data");
    let claude = dir.join("claude");
    let codex = dir.join("codex");
    let folder = dir.join("declined");
    for each in [&claude, &codex, &folder] {
        std::fs::create_dir_all(each).unwrap();
    }
    let other = living_copy_in(&dir, "Folio C");
    let file = registration::entry_file(McpAgent::ClaudeCode, &folder);
    registration::note_not_now(&data, McpAgent::ClaudeCode, &folder).unwrap();
    std::fs::write(&file, claude_entry_of(&other)).unwrap();
    let now = std::time::Instant::now();
    let mut takeover = None;
    assert_eq!(
        press_entry_at(
            &mut takeover,
            McpAgent::ClaudeCode,
            &file,
            true,
            &exe,
            &data,
            now
        ),
        EntryOutcome::TakeOverRequired(vec![other.clone()])
    );
    let step = McpEntryStep::new();
    let entries = read(&step, [&claude, &codex], &exe, &data);
    let consent = |at: &Path| {
        takeover
            .as_ref()
            .is_some_and(|pending: &ownership::Pending| pending.covers(at, now))
    };
    let lines = entry_lines(
        McpAgent::ClaudeCode,
        &entries.agents[McpAgent::ClaudeCode.index()],
        &consent,
    );
    let action = lines
        .into_iter()
        .filter_map(|(_, action)| action)
        .find(|action| *action == AgentLineAction::Add(McpAgent::ClaudeCode, folder.clone()))
        .expect("the confirming Add stands on the folder's line");
    let AgentLineAction::Add(agent, at) = action else {
        unreachable!("found as an Add")
    };
    assert_eq!(
        press_entry_at(
            &mut takeover,
            agent,
            &registration::entry_file(agent, &at),
            true,
            &exe,
            &data,
            now
        ),
        EntryOutcome::Installed
    );
    let without = entry_lines(
        McpAgent::ClaudeCode,
        &read(&step, [&claude, &codex], &exe, &data).agents[McpAgent::ClaudeCode.index()],
        &no_consent,
    );
    assert!(
        without.iter().all(|(_, action)| *action
            != Some(AgentLineAction::Add(McpAgent::ClaudeCode, folder.clone()))),
        "this copy's entry now: no Add"
    );
}

/// RED (Codex's second pass P2-4) — **a written entry whose own record failed, and a press the file
/// already satisfied whose page record failed, are told apart**: the first says the entry changed
/// and was not recorded; the second says only that the record failed.
#[test]
fn a_record_failure_is_said_for_what_it_is() {
    assert_eq!(
        entry_press_notice(true, &EntryOutcome::InstalledUnrecorded, true).as_deref(),
        Some(Text::McpEntryNotRecorded.text())
    );
    assert_eq!(
        entry_press_notice(false, &EntryOutcome::Unchanged, false).as_deref(),
        Some(Text::AgentHooksRecordFailed.text()),
        "nothing changed: no claim that the entry did"
    );
    assert_eq!(
        entry_press_notice(true, &EntryOutcome::Unchanged, false).as_deref(),
        Some(Text::AgentHooksRecordFailed.text())
    );
}

/// RED (Codex's second pass P2-5) — **a profile, mail or calendar grant is *Removed* only when
/// `settings.json` read**: with the file unreadable, a record missing from the defaults in force is
/// said to be unreadable.
#[test]
fn a_grant_is_removed_only_when_the_settings_read() {
    let settings = bt_persist::SettingsV1::default();
    let names = |settings_unread| {
        ResourceNames {
            settings: &settings,
            settings_unread,
            servers: None,
        }
        .resource_name_of(ResourceKind::Profile, "p1")
    };
    assert_eq!(names(false), Text::GrantResourceRemoved.text());
    assert_eq!(names(true), Text::GrantResourceUnreadable.text());
}
