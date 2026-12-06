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
    let lines = entry_lines(McpAgent::ClaudeCode, claude_part);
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
    let said = words(&entry_lines(McpAgent::ClaudeCode, claude_part)).join("\n");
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
