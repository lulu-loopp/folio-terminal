//! Folio's MCP entry (0.5.0 T-05-REGISTRATION; MCN §11 "Registration"): written, repaired and
//! removed on the hooks' fixture shapes and the spikes' (S-4, S-5), every other value of
//! `.claude.json` and every other byte of `config.toml` kept — in scratch folders only, never a
//! person's own files.

use std::cell::RefCell;
use std::path::{Path, PathBuf};

use bt_workbench::session::SessionId;
use serde_json::Value as Json;

use super::*;
use crate::mcp_offer::{Heard, McpOffers, OfferVerb};

/// A scratch folder of its own for one test, under `target/tb-tests`.
fn scratch(name: &str) -> crate::test_support::ScratchFolder {
    crate::test_support::ScratchFolder::create(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/tb-tests")
            .join(bt_testpath::unique_name(&format!("folio-mcp-{name}"))),
    )
}

/// This copy, as a test spells it: a `folio.exe` file standing in the scratch folder.
fn this_copy_in(dir: &Path) -> PathBuf {
    let exe = dir.join("Folio").join("folio.exe");
    std::fs::create_dir_all(exe.parent().unwrap()).unwrap();
    std::fs::write(&exe, b"this copy").unwrap();
    exe
}

/// A copy of Folio that is gone: its path, never written.
fn gone_copy_in(dir: &Path) -> PathBuf {
    dir.join("Old Folio").join("folio.exe")
}

/// Another living copy: a `folio.exe` standing elsewhere.
fn other_copy_in(dir: &Path) -> PathBuf {
    let exe = dir.join("Other Folio").join("folio.exe");
    std::fs::create_dir_all(exe.parent().unwrap()).unwrap();
    std::fs::write(&exe, b"another copy").unwrap();
    exe
}

/// A JSON string literal of a path.
fn quoted(path: &Path) -> String {
    Json::from(path.display().to_string()).to_string()
}

/// A TOML basic string of a path.
fn toml_quoted(path: &Path) -> String {
    toml_edit::Value::from(path.display().to_string())
        .decorated("", "")
        .to_string()
}

/// The data folder of a scratch folder.
fn data_of(dir: &Path) -> PathBuf {
    dir.join("data")
}

fn value_of(text: &str) -> Json {
    claude_value(text).expect("the text reads as JSON")
}

/// The value `mcpServers.folio` holds, if any.
fn folio_of(text: &str) -> Option<Json> {
    value_of(text)
        .get("mcpServers")
        .and_then(|servers| servers.get("folio"))
        .cloned()
}

/// **The hooks' layout shapes, as `.claude.json`s** — and the S-4 shape: a state key or two, a
/// `projects` table with a private server, another user-scope server.
fn claude_corpus() -> Vec<(&'static str, String)> {
    vec![
        ("empty", String::new()),
        ("whitespace", "\n\n".to_owned()),
        ("bom-empty-object", "\u{feff}{}\n".to_owned()),
        ("two-space", "{\n  \"numStartups\": 3,\n  \"theme\": \"dark\"\n}\n".to_owned()),
        (
            "four-space-crlf",
            "{\r\n@\"numStartups\": 3,\r\n@\"mcpServers\": {}\r\n}\r\n".replace('@', &" ".repeat(4)),
        ),
        ("tabs", "{\n\t\"mcpServers\": {\n\t\t\"glance\": {\n\t\t\t\"type\": \"stdio\",\n\t\t\t\"command\": \"glance\",\n\t\t\t\"args\": []\n\t\t}\n\t}\n}".to_owned()),
        ("minified", "{\"numStartups\":3,\"mcpServers\":{\"other\":{\"type\":\"stdio\",\"command\":\"other\",\"args\":[\"x\"],\"env\":{\"K\":\"v\"}}}}".to_owned()),
        ("odd-spacing", "{ \"a\" :1 , \"mcpServers\" : { \"b\" : { \"url\" : \"https://example.invalid/\" } } }".to_owned()),
        (
            "s4-shape",
            concat!(
                "{\n",
                "  \"numStartups\": 41,\n",
                "  \"userID\": \"0000\",\n",
                "  \"projects\": {\n",
                "    \"/work/repo\": {\n",
                "      \"mcpServers\": {\"folio\": {\"type\": \"stdio\", \"command\": \"/opt/tool/server\", \"args\": []}},\n",
                "      \"hasTrustDialogAccepted\": true\n",
                "    }\n",
                "  },\n",
                "  \"mcpServers\": {\n",
                "    \"playwright\": {\"type\": \"stdio\", \"command\": \"npx\", \"args\": [\"@playwright/mcp\"], \"env\": {}}\n",
                "  },\n",
                "  \"unicode\": \"\\u00e9\\u4e2d\"\n",
                "}"
            )
            .to_owned(),
        ),
    ]
}

/// RED (MCN §11 "Registration") — **Claude Code's entry goes in, and comes out, on every shape of
/// the corpus, and every value outside `mcpServers.folio` stays**: an install leaves this copy's
/// entry with no `env` map; a removal takes it, and the file reads as it did.
///
/// PLANT 05-21-P2: add an `env` map to Claude Code's entry — red here.
#[test]
fn claude_codes_entry_goes_in_and_out_keeping_every_other_value() {
    let dir = scratch("claude-corpus");
    let exe = this_copy_in(&dir);
    for (name, before) in claude_corpus() {
        let installed = claude_edited(&before, &exe, true)
            .unwrap_or_else(|reason| panic!("{name}: install refused: {reason}"))
            .unwrap_or_else(|| panic!("{name}: install changed nothing"));
        let entry = folio_of(&installed).unwrap_or_else(|| panic!("{name}: no entry"));
        assert_eq!(
            entry,
            claude_entry_value(&exe),
            "{name}: the entry is exactly Folio's"
        );
        assert!(
            entry.get("env").is_none(),
            "{name}: Claude Code's entry carries no env map"
        );
        if !before.trim().trim_start_matches('\u{feff}').is_empty() {
            assert_eq!(
                claude_outside(value_of(&before)),
                claude_outside(value_of(&installed)),
                "{name}: a value outside Folio's key moved"
            );
        }
        assert_eq!(
            claude_edited(&installed, &exe, true).unwrap(),
            None,
            "{name}: a second install has nothing to do"
        );
        let removed = claude_edited(&installed, &exe, false)
            .unwrap_or_else(|reason| panic!("{name}: removal refused: {reason}"))
            .unwrap_or_else(|| panic!("{name}: removal changed nothing"));
        assert!(folio_of(&removed).is_none(), "{name}: the entry is gone");
        if !before.trim().trim_start_matches('\u{feff}').is_empty() {
            assert_eq!(
                claude_outside(value_of(&before)),
                claude_outside(value_of(&removed)),
                "{name}: removal changed another value"
            );
        }
    }
}

/// RED — **the private project entry named `folio` is the person's**: an install writes only the
/// top-level `mcpServers`, never `projects.<path>.mcpServers`, and reports the project.
///
/// PLANT 05-21-P4: write Folio's entry into the shadowing project entry instead — red here.
#[test]
fn a_shadowing_local_entry_is_reported_and_never_written() {
    let dir = scratch("claude-shadow");
    let exe = this_copy_in(&dir);
    let before = claude_corpus()
        .into_iter()
        .find(|(name, _)| *name == "s4-shape")
        .unwrap()
        .1;
    let installed = claude_edited(&before, &exe, true).unwrap().unwrap();
    assert_eq!(
        value_of(&installed)["projects"],
        value_of(&before)["projects"],
        "the project's private entries are the person's"
    );
    assert_eq!(
        claude_local_shadows(&installed),
        vec!["/work/repo".to_owned()]
    );
}

/// RED (ruling Q-B) — **a file Claude Code reformatted is the same file; a changed value is not.**
///
/// PLANT 05-21-P1: compare `.claude.json` by bytes — red here and in the landing test below.
#[test]
fn claude_json_is_compared_by_value_and_not_by_bytes() {
    let read = "{\n\t\"numStartups\": 3,\n\t\"theme\": \"dark\",\n\t\"mcpServers\": {}\n}\n";
    let reformatted = "{\n  \"theme\": \"dark\",\n  \"mcpServers\": {},\n  \"numStartups\": 3\n}";
    let changed = "{\n  \"theme\": \"dark\",\n  \"mcpServers\": {},\n  \"numStartups\": 4\n}";
    assert!(claude_same(read, reformatted), "a reformat passes");
    assert!(
        !claude_same(read, changed),
        "a changed foreign value refuses"
    );
}

/// The fixture the landing tests start from.
const CLAUDE_STATE: &str = "{\n\t\"numStartups\": 3,\n\t\"theme\": \"dark\"\n}\n";

/// RED (ruling Q-B) — **a file reformatted between the read and the write lands on the first
/// attempt**; Folio's entry is in it and the values Claude Code holds are kept.
#[test]
fn a_file_reformatted_under_the_landing_still_lands() {
    let dir = scratch("claude-reformat");
    let exe = this_copy_in(&dir);
    let file = dir.join("config").join(".claude.json");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, CLAUDE_STATE).unwrap();
    let mut landings = 0;
    let outcome = apply_resolved(
        McpAgent::ClaudeCode,
        &Config::resolve(&file).unwrap_or_else(|_| panic!("resolves")),
        &Decision::Install,
        Purpose::Press,
        &exe,
        &data_of(&dir),
        &mut |target| {
            landings += 1;
            std::fs::write(target, "{\"theme\":\"dark\",\"numStartups\":3}").unwrap();
        },
    );
    assert_eq!(outcome, EntryOutcome::Installed);
    assert_eq!(landings, 1, "one attempt");
    let now = std::fs::read_to_string(&file).unwrap();
    assert_eq!(folio_of(&now), Some(claude_entry_value(&exe)));
    assert_eq!(value_of(&now)["numStartups"], 3);
}

/// RED (ruling Q-B) — **a value changed between the read and the write refuses that landing, and
/// the write is made again from a fresh read**: the change is kept and Folio's entry lands.
#[test]
fn a_changed_value_is_kept_and_the_write_is_made_again_from_a_fresh_read() {
    let dir = scratch("claude-changed");
    let exe = this_copy_in(&dir);
    let file = dir.join("config").join(".claude.json");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, CLAUDE_STATE).unwrap();
    let mut landings = 0;
    let outcome = apply_resolved(
        McpAgent::ClaudeCode,
        &Config::resolve(&file).unwrap_or_else(|_| panic!("resolves")),
        &Decision::Install,
        Purpose::Press,
        &exe,
        &data_of(&dir),
        &mut |target| {
            landings += 1;
            if landings == 1 {
                std::fs::write(target, "{\"theme\":\"dark\",\"numStartups\":4}").unwrap();
            }
        },
    );
    assert_eq!(outcome, EntryOutcome::Installed);
    assert_eq!(landings, 2, "made again once, from a fresh read");
    let now = std::fs::read_to_string(&file).unwrap();
    assert_eq!(
        value_of(&now)["numStartups"],
        4,
        "the change made meanwhile is kept"
    );
    assert_eq!(folio_of(&now), Some(claude_entry_value(&exe)));
}

/// RED (ruling Q-B) — **a file that changes at every attempt is refused after
/// [`LANDING_ATTEMPTS`], and nothing is written**: no entry, no dated copy, the last change kept.
///
/// PLANT 05-21-P5: make the retry unbounded — this test never returns (the watchdog names it).
#[test]
fn a_file_busy_at_every_attempt_is_refused_after_the_bound_and_nothing_is_written() {
    let dir = scratch("claude-busy");
    let exe = this_copy_in(&dir);
    let folder = dir.join("config");
    let file = folder.join(".claude.json");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(&file, CLAUDE_STATE).unwrap();
    let mut landings = 0;
    let outcome = apply_resolved(
        McpAgent::ClaudeCode,
        &Config::resolve(&file).unwrap_or_else(|_| panic!("resolves")),
        &Decision::Install,
        Purpose::Press,
        &exe,
        &data_of(&dir),
        &mut |target| {
            landings += 1;
            std::fs::write(target, format!("{{\"numStartups\":{}}}", 100 + landings)).unwrap();
        },
    );
    assert_eq!(
        outcome,
        EntryOutcome::Refused(Text::AgentConfigChanged.text())
    );
    assert_eq!(
        landings, LANDING_ATTEMPTS,
        "made exactly the bound's number of times"
    );
    let now = std::fs::read_to_string(&file).unwrap();
    assert_eq!(
        now,
        format!("{{\"numStartups\":{}}}", 100 + LANDING_ATTEMPTS)
    );
    let copies: Vec<_> = std::fs::read_dir(&folder)
        .unwrap()
        .filter_map(Result::ok)
        .filter(|entry| entry.file_name().to_string_lossy().contains(".bak-"))
        .collect();
    assert!(
        copies.is_empty(),
        "no dated copy of an attempt that did not land"
    );
    // The intent was recorded, the folder was not: it is offered again (finding 2).
    let record = EntryRecord::read(&data_of(&dir)).unwrap();
    assert!(record.attempting.holds(McpAgent::ClaudeCode, &folder));
    assert!(!record.written.holds(McpAgent::ClaudeCode, &folder));
}

/// RED (Q-F) — **a drifted entry of this copy is brought to today's form where it stands**, keeping
/// the keys the person added; an `env` naming Folio's variables goes, a person's own `env` stays.
#[test]
fn a_drifted_entry_is_brought_to_todays_form_keeping_the_persons_keys() {
    let dir = scratch("drift");
    let exe = this_copy_in(&dir);
    let drifted = format!(
        "{{\n\t\"mcpServers\": {{\n\t\t\"folio\": {{\n\t\t\t\"command\": {},\n\t\t\t\"args\": [\"mcp\", \"--old\"],\n\t\t\t\"timeout\": 30,\n\t\t\t\"env\": {{\"FOLIO_TOOL_PIPE\": \"x\"}}\n\t\t}}\n\t}}\n}}\n",
        quoted(&exe)
    );
    let repaired = claude_edited(&drifted, &exe, true).unwrap().unwrap();
    let entry = folio_of(&repaired).unwrap();
    assert_eq!(entry["type"], "stdio");
    assert_eq!(entry["args"], serde_json::json!(["mcp"]));
    assert_eq!(entry["timeout"], 30, "the person's key stays");
    assert!(
        entry.get("env").is_none(),
        "an env of Folio's variables goes"
    );
    let theirs = drifted.replace("FOLIO_TOOL_PIPE", "MY_VAR");
    let kept = claude_edited(&theirs, &exe, true).unwrap().unwrap();
    assert_eq!(
        folio_of(&kept).unwrap()["env"],
        serde_json::json!({"MY_VAR": "x"})
    );
    // Codex: a wrong `args` and a short `env_vars` are put right where they stand; the person's
    // key and approvals stay byte for byte.
    let toml = format!(
        "[mcp_servers.folio]\ncommand = {}\nargs = [\"mcp\", \"--old\"]\nenv_vars = [\"FOLIO_TOOL_CAP\"]\nstartup_timeout_sec = 20\n\n[mcp_servers.folio.tools.pane_read]\napproval_mode = \"approve\"\n",
        toml_quoted(&exe)
    );
    let repaired = codex_edited(&toml, &exe, true).unwrap().unwrap();
    assert!(repaired.contains("args = [\"mcp\"]"), "{repaired}");
    assert!(
        repaired.contains("env_vars = [\"FOLIO_TOOL_CAP\", \"FOLIO_TOOL_PIPE\"]"),
        "{repaired}"
    );
    assert!(
        repaired.contains("startup_timeout_sec = 20\n"),
        "{repaired}"
    );
    assert!(
        repaired
            .ends_with("\n\n[mcp_servers.folio.tools.pane_read]\napproval_mode = \"approve\"\n"),
        "{repaired}"
    );
}

/// **The hooks' layout shapes, as `config.toml`s**, and the spikes' (S-5).
fn codex_corpus() -> Vec<(&'static str, String)> {
    vec![
        ("empty", String::new()),
        ("bom-only", "\u{feff}".to_owned()),
        ("one-line", "model = \"o4\"\n".to_owned()),
        ("no-trailing-newline", "model = \"o4\"".to_owned()),
        (
            "crlf",
            "# mine\r\nmodel = \"o4\"\r\n\r\n[tui]\r\ntheme = \"x\"\r\n".to_owned(),
        ),
        ("blank-runs", "\n\n\nmodel = \"o4\"\n\n\n".to_owned()),
        (
            "s5-seeded",
            concat!(
                "# top comment\n",
                "model = \"o4\"\n",
                "\n",
                "[mcp_servers.node_repl]\n",
                "command = \"node\"\n",
                "args = ['repl.js'] # trailing\n",
                "\n",
                "[projects.'/work/repo']\n",
                "trust_level = \"trusted\"\n",
                "# trailing comment\n",
            )
            .to_owned(),
        ),
        (
            "notify-and-hooks",
            "notify = [\"x\", \"y\"]\n[features]\nhooks = true\n".to_owned(),
        ),
    ]
}

/// RED (MCN §11) — **Codex's table goes in and comes out on every shape of the corpus, every other
/// byte as it was**: install-then-remove hands back the file byte for byte; the table has
/// `env_vars` with both variables, no comment and no `approval_mode`.
///
/// PLANT 05-21-P3: write a marker comment into Folio's table — red here.
#[test]
fn codexs_table_goes_in_and_out_keeping_every_other_byte() {
    let dir = scratch("codex-corpus");
    let exe = this_copy_in(&dir);
    for (name, before) in codex_corpus() {
        let installed = codex_edited(&before, &exe, true)
            .unwrap_or_else(|reason| panic!("{name}: install refused: {reason}"))
            .unwrap_or_else(|| panic!("{name}: install changed nothing"));
        let document = installed.parse::<toml_edit::DocumentMut>().unwrap();
        let folio = &document["mcp_servers"]["folio"];
        assert_eq!(
            folio["command"].as_str(),
            Some(exe.display().to_string().as_str()),
            "{name}"
        );
        assert_eq!(folio["args"].as_array().unwrap().len(), 1, "{name}");
        let names: Vec<&str> = folio["env_vars"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(toml_edit::Value::as_str)
            .collect();
        assert_eq!(names, FORWARDED, "{name}: both variables forwarded");
        let extents = codex_extents(&installed, false).unwrap();
        for (start, end) in extents {
            let table = &installed[start..end];
            assert!(
                !table.contains('#'),
                "{name}: a comment inside Folio's table: {table:?}"
            );
            assert!(!table.contains("approval_mode"), "{name}: {table:?}");
        }
        assert_eq!(
            codex_edited(&installed, &exe, true).unwrap(),
            None,
            "{name}: idempotent"
        );
        let removed = codex_edited(&installed, &exe, false)
            .unwrap_or_else(|reason| panic!("{name}: removal refused: {reason}"))
            .unwrap_or_else(|| panic!("{name}: removal changed nothing"));
        assert_eq!(
            removed, before,
            "{name}: install then remove is the file byte for byte"
        );
    }
}

/// RED — **an edit that moved another byte of `config.toml` is refused** by the check, and one
/// that changed another value of `.claude.json`.
#[test]
fn the_self_checks_refuse_an_edit_that_moved_anything_else() {
    let dir = scratch("self-check");
    let exe = this_copy_in(&dir);
    let before = "# mine\nmodel = \"o4\"\n";
    let good = codex_edited(before, &exe, true).unwrap().unwrap();
    assert!(codex_kept(before, &good, &exe, true));
    let moved = good.replacen("# mine", "#  mine", 1);
    assert!(
        !codex_kept(before, &moved, &exe, true),
        "a comment's byte moved"
    );
    let claude_before = "{\"a\": 1}";
    let installed = claude_edited(claude_before, &exe, true).unwrap().unwrap();
    assert!(claude_kept(claude_before, &installed, &exe, true));
    let changed = installed.replacen("\"a\": 1", "\"a\": 2", 1);
    assert!(
        !claude_kept(claude_before, &changed, &exe, true),
        "a foreign value changed"
    );
}

/// RED (S-5) — **Folio's table survives Codex's own `mcp add` and `remove` of another server**:
/// the file Codex re-serialised still holds this copy's entry in today's form, and Folio's next
/// look at it writes nothing.
#[test]
fn folios_table_survives_codexs_rewrite_of_its_tables() {
    let dir = scratch("codex-rewrite");
    let exe = this_copy_in(&dir);
    // Codex's own serialisation after `mcp add other` and `mcp remove other` (S-5): the comment
    // inside the table dropped, the values kept.
    let rewritten = format!(
        "# top comment\nmodel = \"o4\"\n\n[mcp_servers.folio]\ncommand = {}\nargs = [\"mcp\"]\nenv_vars = [\"FOLIO_TOOL_CAP\", \"FOLIO_TOOL_PIPE\"]\n",
        toml_quoted(&exe)
    );
    assert_eq!(
        codex_entry_read(&rewritten, &exe).unwrap(),
        EntryRead::Ours {
            owner: exe.clone(),
            today: true
        }
    );
    assert_eq!(codex_edited(&rewritten, &exe, true).unwrap(), None);
}

/// RED (the analyser rule) — **a shape the splice does not edit is refused with its sentence**,
/// and the file is not touched.
#[test]
fn a_toml_shape_the_splice_does_not_edit_is_refused_by_name() {
    let dir = scratch("codex-shapes");
    let exe = this_copy_in(&dir);
    let ours = toml_quoted(&exe);
    for shape in [
        format!("mcp_servers = {{ folio = {{ command = {ours}, args = [\"mcp\"] }} }}\n"),
        format!("[mcp_servers]\nfolio = {{ command = {ours}, args = [\"mcp\"] }}\n"),
        format!("[mcp_servers]\nfolio.command = {ours}\nfolio.args = [\"mcp\"]\n"),
        "mcp_servers = { other = { command = \"x\" } }\n".to_owned(),
    ] {
        assert_eq!(
            codex_edited(&shape, &exe, true),
            Err(Text::McpEntryFormRefused.text()),
            "{shape}"
        );
    }
}

/// RED (Q-D) — **an entry named `folio` with another program is the person's**: never claimed,
/// never changed, reported; an install and a removal leave the file byte for byte.
///
/// PLANT 05-21-P6: claim an entry whose program is not a copy of Folio — red here.
#[test]
fn an_entry_with_another_program_is_never_claimed() {
    let dir = scratch("theirs");
    let exe = this_copy_in(&dir);
    let data = data_of(&dir);
    let claude = dir.join("c").join(".claude.json");
    let codex = dir.join("x").join("config.toml");
    std::fs::create_dir_all(claude.parent().unwrap()).unwrap();
    std::fs::create_dir_all(codex.parent().unwrap()).unwrap();
    let claude_text = "{\"mcpServers\": {\"folio\": {\"type\": \"stdio\", \"command\": \"/opt/tool/folio-notes\", \"args\": []}}}";
    let codex_text = "[mcp_servers.folio]\ncommand = \"/opt/tool/folio-notes\"\n";
    std::fs::write(&claude, claude_text).unwrap();
    std::fs::write(&codex, codex_text).unwrap();
    for decision in [Decision::Install, Decision::Remove] {
        assert_eq!(
            apply_at(McpAgent::ClaudeCode, &claude, decision.clone(), &exe, &data),
            EntryOutcome::LeftTheirs("/opt/tool/folio-notes".to_owned())
        );
        assert_eq!(
            apply_at(McpAgent::Codex, &codex, decision, &exe, &data),
            EntryOutcome::LeftTheirs("/opt/tool/folio-notes".to_owned())
        );
    }
    assert_eq!(std::fs::read_to_string(&claude).unwrap(), claude_text);
    assert_eq!(std::fs::read_to_string(&codex).unwrap(), codex_text);
}

/// RED — **ownership by operand**: another living copy's entry asks for the take-over and is
/// left by a removal; a gone copy's is this copy's to write over and to take out.
#[test]
fn another_living_copys_entry_is_asked_for_and_a_gone_copys_is_taken() {
    let dir = scratch("owners");
    let exe = this_copy_in(&dir);
    let other = other_copy_in(&dir);
    let gone = gone_copy_in(&dir);
    let data = data_of(&dir);
    let file = dir.join("c").join(".claude.json");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    let entry_of = |program: &Path| {
        format!(
            "{{\"mcpServers\": {{\"folio\": {{\"type\": \"stdio\", \"command\": {}, \"args\": [\"mcp\"]}}}}}}",
            quoted(program)
        )
    };
    std::fs::write(&file, entry_of(&other)).unwrap();
    assert_eq!(
        apply_at(McpAgent::ClaudeCode, &file, Decision::Install, &exe, &data),
        EntryOutcome::TakeOverRequired(vec![other.clone()])
    );
    assert_eq!(
        apply_at(McpAgent::ClaudeCode, &file, Decision::Remove, &exe, &data),
        EntryOutcome::LeftOther(vec![other.clone()])
    );
    assert_eq!(std::fs::read_to_string(&file).unwrap(), entry_of(&other));
    std::fs::write(&file, entry_of(&gone)).unwrap();
    assert_eq!(
        apply_at(McpAgent::ClaudeCode, &file, Decision::Install, &exe, &data),
        EntryOutcome::Installed
    );
    assert_eq!(
        folio_of(&std::fs::read_to_string(&file).unwrap()),
        Some(claude_entry_value(&exe))
    );
    assert_eq!(
        apply_at(McpAgent::ClaudeCode, &file, Decision::Remove, &exe, &data),
        EntryOutcome::Removed
    );
}

/// RED (MCN §11) — **the files Folio does not write stay byte for byte**: `settings.json`, a
/// project's `.mcp.json` and `.codex/config.toml` beside the files it does; the folder Folio wrote
/// in is recorded first; the uninstall's removal takes exactly the entry and the table.
#[test]
fn only_the_user_scope_file_is_written_and_the_uninstall_takes_exactly_the_entry() {
    let dir = scratch("scopes");
    let exe = this_copy_in(&dir);
    let data = data_of(&dir);
    let claude_dir = dir.join("claude-config");
    let codex_dir = dir.join("codex-home");
    let project = dir.join("project");
    std::fs::create_dir_all(&claude_dir).unwrap();
    std::fs::create_dir_all(&codex_dir).unwrap();
    std::fs::create_dir_all(project.join(".codex")).unwrap();
    let untouched = [
        (claude_dir.join("settings.json"), "{\"hooks\": {}}\n"),
        (project.join(".mcp.json"), "{\"mcpServers\": {}}\n"),
        (
            project.join(".codex").join("config.toml"),
            "model = \"x\"\n",
        ),
    ];
    for (path, text) in &untouched {
        std::fs::write(path, text).unwrap();
    }
    let claude = entry_file(McpAgent::ClaudeCode, &claude_dir);
    let codex = entry_file(McpAgent::Codex, &codex_dir);
    std::fs::write(&claude, "{\"numStartups\": 1}\n").unwrap();
    std::fs::write(&codex, "# mine\nmodel = \"o4\"\n").unwrap();
    let originals = [
        std::fs::read_to_string(&claude).unwrap(),
        std::fs::read_to_string(&codex).unwrap(),
    ];
    for (agent, file) in [(McpAgent::ClaudeCode, &claude), (McpAgent::Codex, &codex)] {
        assert_eq!(
            apply_at(agent, file, Decision::Install, &exe, &data),
            EntryOutcome::Installed,
            "{agent:?}"
        );
    }
    let record = EntryRecord::read(&data).unwrap();
    assert!(record.written.holds(McpAgent::ClaudeCode, &claude_dir));
    assert!(record.written.holds(McpAgent::Codex, &codex_dir));
    for (agent, file) in [(McpAgent::ClaudeCode, &claude), (McpAgent::Codex, &codex)] {
        assert_eq!(
            apply_at(agent, file, Decision::Remove, &exe, &data),
            EntryOutcome::Removed,
            "{agent:?}"
        );
    }
    assert_eq!(
        std::fs::read_to_string(&codex).unwrap(),
        originals[1],
        "byte for byte"
    );
    assert_eq!(
        value_of(&std::fs::read_to_string(&claude).unwrap()),
        serde_json::json!({"numStartups": 1, "mcpServers": {}}),
        "every value kept; an mcpServers left empty is Claude Code's own form"
    );
    for (path, text) in &untouched {
        assert_eq!(
            &std::fs::read_to_string(path).unwrap(),
            text,
            "{}",
            path.display()
        );
    }
}

/// RED (ruling Q-H) — **a project entry that shadows Folio's is read at the reported folder
/// only**: `.mcp.json` for Claude Code; `.codex/config.toml` for Codex only when the user's
/// configuration trusts that folder.
#[test]
fn a_shadowing_project_entry_is_read_at_the_reported_folder_only() {
    let dir = scratch("project-shadow");
    let project = dir.join("project");
    std::fs::create_dir_all(project.join(".codex")).unwrap();
    std::fs::write(
        project.join(".mcp.json"),
        "{\"mcpServers\": {\"folio\": {\"command\": \"x\"}}}",
    )
    .unwrap();
    std::fs::write(
        project.join(".codex").join("config.toml"),
        "[mcp_servers.folio]\ncommand = \"x\"\n",
    )
    .unwrap();
    assert!(project_shadow(McpAgent::ClaudeCode, &project, ""));
    assert!(
        !project_shadow(McpAgent::Codex, &project, ""),
        "untrusted: Codex reads no layer"
    );
    let trusted = format!(
        "[projects.{}]\ntrust_level = \"trusted\"\n",
        toml_quoted(&project)
    );
    assert!(project_shadow(McpAgent::Codex, &project, &trusted));
    assert!(
        !project_shadow(McpAgent::ClaudeCode, &dir, ""),
        "no walk to another folder"
    );
}

/// RED — **Claude Code's file is `.claude.json` in the folder `CLAUDE_CONFIG_DIR` names, else in
/// the home folder itself** — never inside `~/.claude`, where `settings.json` is.
#[test]
fn claude_codes_file_is_beside_the_settings_folder_not_in_it() {
    let home = PathBuf::from("home");
    assert_eq!(
        claude_folder_from(None, Some(home.clone().into_os_string())),
        Some(home.clone())
    );
    assert_eq!(
        claude_folder_from(Some("".into()), Some(home.clone().into_os_string())),
        Some(home.clone())
    );
    let named = home.join("accounts").join("work");
    assert_eq!(
        claude_folder_from(
            Some(named.clone().into_os_string()),
            Some(home.into_os_string())
        ),
        Some(named.clone())
    );
    assert_eq!(
        entry_file(McpAgent::ClaudeCode, &named),
        named.join(".claude.json")
    );
}

/// A session id for a test.
fn session(n: u8) -> SessionId {
    SessionId::parse(&format!("{n:032x}")).expect("a session id")
}

/// RED (V6a, Q36, rulings Q-A and Q-A2) — **the carry pass repairs a gone copy's entry and never
/// adds one**: a file with no entry of Folio's is not written; a folder a hook reported with no
/// entry is offered once; *Not now* is recorded and never offered again; *Add* writes the entry.
#[test]
fn the_carry_pass_repairs_a_gone_copys_entry_and_never_adds_one() {
    let dir = scratch("carry");
    let exe = this_copy_in(&dir);
    let gone = gone_copy_in(&dir);
    let data = data_of(&dir);
    let account = dir.join("account");
    let reported = dir.join("reported");
    let codex_home = dir.join("codex");
    for folder in [&account, &reported, &codex_home] {
        std::fs::create_dir_all(folder).unwrap();
    }
    let account_file = entry_file(McpAgent::ClaudeCode, &account);
    std::fs::write(
        &account_file,
        format!(
            "{{\"mcpServers\": {{\"folio\": {{\"type\": \"stdio\", \"command\": {}, \"args\": [\"mcp\"]}}}}}}",
            quoted(&gone)
        ),
    )
    .unwrap();
    let codex_file = entry_file(McpAgent::Codex, &codex_home);
    std::fs::write(&codex_file, "model = \"o4\"\n").unwrap();
    let reported_file = entry_file(McpAgent::ClaudeCode, &reported);
    std::fs::write(&reported_file, "{\"numStartups\": 2}").unwrap();
    let step = McpEntryStep::new();
    let lines = RefCell::new(Vec::new());
    let say = |line: String| lines.borrow_mut().push(line);
    let run = |step: &McpEntryStep| {
        step.scan_and_repair(
            [Some(account.clone()), Some(codex_home.clone())],
            &exe,
            &data,
            &ownership::what_stands,
            |_| false,
            &say,
        )
    };
    run(&step);
    assert_eq!(
        folio_of(&std::fs::read_to_string(&account_file).unwrap()),
        Some(claude_entry_value(&exe)),
        "a gone copy's entry is pointed at this copy"
    );
    assert_eq!(
        std::fs::read_to_string(&codex_file).unwrap(),
        "model = \"o4\"\n",
        "a file with no entry of Folio's is never written by the pass"
    );
    assert!(
        step.take_offers().is_empty(),
        "nothing offered for a folder no hook reported"
    );
    // A hook reports another folder: one offer, for that folder.
    let mut offers = McpOffers::default();
    step.ask(Asked {
        agent: McpAgent::ClaudeCode,
        folder: Some(reported.clone()),
        cwd: None,
        session: session(1),
    });
    run(&step);
    let offered = step.take_offers();
    assert_eq!(offered.len(), 1);
    assert_eq!(offered[0].file, reported_file);
    assert!(offers.adopt(offered));
    let strip = offers
        .strip_of(session(1))
        .expect("the reporting pane wears the offer");
    assert!(strip.sentence.contains("Claude Code"), "{}", strip.sentence);
    assert_eq!(
        offers.strip_of(session(2)),
        None,
        "only where it was reported"
    );
    assert_eq!(
        offers.press(
            &step,
            McpAgent::ClaudeCode,
            &reported,
            OfferVerb::NotNow,
            Some(&exe),
            &data
        ),
        Some(EntryOutcome::Unchanged)
    );
    assert_eq!(offers.strip_of(session(1)), None, "answered: gone");
    assert_eq!(
        std::fs::read_to_string(&reported_file).unwrap(),
        "{\"numStartups\": 2}"
    );
    step.ask(Asked {
        agent: McpAgent::ClaudeCode,
        folder: Some(reported.clone()),
        cwd: None,
        session: session(3),
    });
    run(&step);
    assert!(
        step.take_offers().is_empty(),
        "*Not now* is not offered again"
    );
    // *Add* writes the entry through the one writer.
    let other_folder = dir.join("another");
    std::fs::create_dir_all(&other_folder).unwrap();
    assert!(offers.adopt(vec![Offered {
        agent: McpAgent::ClaudeCode,
        folder: other_folder.clone(),
        file: entry_file(McpAgent::ClaudeCode, &other_folder),
        session: session(4),
    }]));
    assert_eq!(
        offers.press(
            &step,
            McpAgent::ClaudeCode,
            &other_folder,
            OfferVerb::Add,
            Some(&exe),
            &data
        ),
        Some(EntryOutcome::Installed)
    );
    assert_eq!(
        folio_of(
            &std::fs::read_to_string(entry_file(McpAgent::ClaudeCode, &other_folder)).unwrap()
        ),
        Some(claude_entry_value(&exe))
    );
    assert!(
        lines
            .borrow()
            .iter()
            .any(|line| line.starts_with("BT_MCP_ENTRY claude current repaired=dead")),
        "{:?}",
        lines.borrow()
    );
}

/// RED (Codex's review of 2026-12-05, finding 4) — **a report is asked about once per folder in a
/// process, and every pane that reported it wears the offer**: a second pane's report before the
/// carry pass answered is kept, and one after it wears the standing offer without another read.
///
/// PLANT 05-21-P10: keep only the first reporter's session — session 2 wears nothing, red here.
#[test]
fn a_reported_folder_is_asked_about_once() {
    let step = McpEntryStep::new();
    let mut offers = McpOffers::default();
    let folder = PathBuf::from("cfg");
    assert_eq!(
        offers.hear(
            &step,
            McpAgent::Codex,
            Some(folder.clone()),
            None,
            session(1)
        ),
        Heard::Asked
    );
    assert_eq!(
        offers.hear(
            &step,
            McpAgent::Codex,
            Some(folder.clone()),
            None,
            session(2)
        ),
        Heard::Nothing,
        "the folder's file is read once"
    );
    assert!(offers.adopt(vec![Offered {
        agent: McpAgent::Codex,
        folder: folder.clone(),
        file: entry_file(McpAgent::Codex, &folder),
        session: session(1),
    }]));
    assert!(offers.strip_of(session(1)).is_some());
    assert!(
        offers.strip_of(session(2)).is_some(),
        "a pane that reported before the answer wears the offer too"
    );
    assert_eq!(
        offers.hear(&step, McpAgent::Codex, Some(folder), None, session(5)),
        Heard::Shown
    );
    assert!(offers.strip_of(session(5)).is_some());
}

/// A standing offer for `folder`, reported by session 7, and the desk holding it.
fn offer_for(folder: &Path) -> McpOffers {
    let mut offers = McpOffers::default();
    assert!(offers.adopt(vec![Offered {
        agent: McpAgent::ClaudeCode,
        folder: folder.to_path_buf(),
        file: entry_file(McpAgent::ClaudeCode, folder),
        session: session(7),
    }]));
    offers
}

/// RED (finding 2; the coordinator's ruling of 2026-12-05) — **an *Add* that was not added keeps
/// the offer and says so**: a person's own `folio` entry standing there by the time of the press
/// is `LeftTheirs`, the strip reads *The entry was not added.* with both answers, and nothing is
/// recorded as written; a *Not now* whose record cannot be written keeps the offer too.
///
/// PLANT 05-21-P8: take the offer down before the answer is known — red here.
#[test]
fn an_answer_that_did_not_take_effect_keeps_the_offer_and_says_so() {
    let dir = scratch("offer-failed");
    let exe = this_copy_in(&dir);
    let data = data_of(&dir);
    let folder = dir.join("config");
    std::fs::create_dir_all(&folder).unwrap();
    let file = entry_file(McpAgent::ClaudeCode, &folder);
    let theirs = "{\"mcpServers\": {\"folio\": {\"command\": \"/opt/tool/folio-notes\"}}}";
    std::fs::write(&file, theirs).unwrap();
    let step = McpEntryStep::new();
    let mut offers = offer_for(&folder);
    assert_eq!(
        offers.press(
            &step,
            McpAgent::ClaudeCode,
            &folder,
            OfferVerb::Add,
            Some(&exe),
            &data
        ),
        Some(EntryOutcome::LeftTheirs("/opt/tool/folio-notes".to_owned()))
    );
    let strip = offers.strip_of(session(7)).expect("the offer stands");
    assert!(
        strip.sentence.ends_with(Text::McpOfferNotAdded.text()),
        "{}",
        strip.sentence
    );
    assert_eq!(strip.verbs.len(), 2, "both answers again");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), theirs);
    assert!(
        EntryRecord::read(&data)
            .is_ok_and(|record| !record.written.holds(McpAgent::ClaudeCode, &folder))
    );
    // A *Not now* whose record cannot be written: the data folder is a file.
    let blocked = dir.join("not-a-folder");
    std::fs::write(&blocked, "x").unwrap();
    assert!(matches!(
        offers.press(
            &step,
            McpAgent::ClaudeCode,
            &folder,
            OfferVerb::NotNow,
            Some(&exe),
            &blocked
        ),
        Some(EntryOutcome::Refused(_))
    ));
    assert!(offers.strip_of(session(7)).is_some(), "not dismissed");
    // The entry room cleared, an *Add* lands and the offer goes.
    std::fs::write(&file, "{}").unwrap();
    assert_eq!(
        offers.press(
            &step,
            McpAgent::ClaudeCode,
            &folder,
            OfferVerb::Add,
            Some(&exe),
            &data
        ),
        Some(EntryOutcome::Installed)
    );
    assert_eq!(offers.strip_of(session(7)), None);
    assert!(
        EntryRecord::read(&data)
            .is_ok_and(|record| record.written.holds(McpAgent::ClaudeCode, &folder))
    );
}

/// RED (finding 3) — **an *Add* while the carry pass's repair holds the agent's latch does not
/// enter the writer**: it is refused as a press beside a repair, the file is untouched, and the
/// offer stands saying it was not added.
///
/// PLANT 05-21-P9: write whether or not the latch was taken — red here.
#[test]
fn an_add_beside_a_repair_is_refused_without_writing() {
    let dir = scratch("offer-latch");
    let exe = this_copy_in(&dir);
    let data = data_of(&dir);
    let folder = dir.join("config");
    std::fs::create_dir_all(&folder).unwrap();
    let file = entry_file(McpAgent::ClaudeCode, &folder);
    std::fs::write(&file, "{}").unwrap();
    let step = McpEntryStep::new();
    let mut offers = offer_for(&folder);
    let held = step
        .take_latch(McpAgent::ClaudeCode)
        .expect("the repair's latch");
    assert_eq!(
        offers.press(
            &step,
            McpAgent::ClaudeCode,
            &folder,
            OfferVerb::Add,
            Some(&exe),
            &data
        ),
        Some(EntryOutcome::Refused(REPAIR_HOLDS_THE_AGENT))
    );
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        "{}",
        "the writer was not entered"
    );
    assert!(
        offers
            .strip_of(session(7))
            .is_some_and(|strip| strip.sentence.ends_with(Text::McpOfferNotAdded.text()))
    );
    drop(held);
    assert_eq!(
        offers.press(
            &step,
            McpAgent::ClaudeCode,
            &folder,
            OfferVerb::Add,
            Some(&exe),
            &data
        ),
        Some(EntryOutcome::Installed)
    );
}

/// RED (finding 1) — **a repair never adds, on any attempt**: the person removes Folio's entry
/// between the carry pass's scan and its landing; that landing is refused, and the fresh read finds
/// no entry, so the repair writes nothing and the entry stays removed.
///
/// PLANT 05-21-P7: drop the repair's check on the fresh read — the entry comes back, red here.
#[test]
fn a_repair_never_brings_back_an_entry_removed_under_it() {
    let dir = scratch("repair-removed");
    let exe = this_copy_in(&dir);
    let gone = gone_copy_in(&dir);
    let file = dir.join("config").join(".claude.json");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(
        &file,
        format!(
            "{{\"numStartups\": 1, \"mcpServers\": {{\"folio\": {{\"type\": \"stdio\", \"command\": {}, \"args\": [\"mcp\"]}}}}}}",
            quoted(&gone)
        ),
    )
    .unwrap();
    let config = Config::resolve(&file)
        .unwrap_or_else(|_| panic!("resolves"))
        .with_one_read();
    let mut landings = 0;
    let outcome = apply_resolved(
        McpAgent::ClaudeCode,
        &config,
        &Decision::Install,
        Purpose::Repair(&ownership::what_stands),
        &exe,
        &data_of(&dir),
        &mut |target| {
            landings += 1;
            std::fs::write(target, "{\"numStartups\": 2, \"mcpServers\": {}}").unwrap();
        },
    );
    assert_eq!(outcome, EntryOutcome::Unchanged);
    assert_eq!(landings, 1, "the fresh read found nothing a repair writes");
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        "{\"numStartups\": 2, \"mcpServers\": {}}",
        "the person's removal stands"
    );
}

/// **The evidence run's register step** (§5.0's acceptance; not a gate): writes, or with
/// `FOLIO_T0521_EVIDENCE_REMOVE` set takes out, both entries in the throwaway folders under the
/// folder `FOLIO_T0521_EVIDENCE` names — `claude/.claude.json` and `codex/config.toml` — as the
/// copy `folio.exe` standing in that folder. Run by hand on the build box only; it names no
/// person's file, and refuses to run when the variable is not set.
#[test]
#[ignore = "the evidence run's register step, run by hand on the build box with throwaway folders"]
fn evidence_run_registers_into_throwaway_folders() {
    let root = std::env::var_os("FOLIO_T0521_EVIDENCE")
        .map(PathBuf::from)
        .expect("FOLIO_T0521_EVIDENCE names the throwaway folder the evidence run registers in");
    let decision = if std::env::var_os("FOLIO_T0521_EVIDENCE_REMOVE").is_some() {
        Decision::Remove
    } else {
        Decision::Install
    };
    let exe = root.join("folio.exe");
    for agent in McpAgent::ALL {
        let folder = root.join(agent.tag());
        std::fs::create_dir_all(&folder).unwrap();
        let file = entry_file(agent, &folder);
        let outcome = apply_at(agent, &file, decision.clone(), &exe, &root.join("data"));
        println!("EVIDENCE {agent:?} {outcome:?} {}", file.display());
        println!("{}", std::fs::read_to_string(&file).unwrap_or_default());
        let expected = if decision.installs() {
            EntryOutcome::Installed
        } else {
            EntryOutcome::Removed
        };
        assert_eq!(outcome, expected, "{agent:?} at {}", file.display());
    }
}

/// RED (Codex's second pass of 2026-12-05) — **a folder only `attempting` names is still the carry
/// pass's to repair**: an *Add* that landed and never reached `written` (a crash, a record that could
/// not be written) left a gone copy's entry in a folder of its own, which no hook reports; the pass
/// repairs it. A folder `attempting` names with no entry of Folio's in it is left exactly as it is.
///
/// PLANT 05-21-P11: scan the `written` folders alone — the attempting folder's entry is left
/// pointing at the gone copy, red here.
#[test]
fn a_folder_only_attempting_names_is_repaired_and_one_with_no_entry_is_left() {
    let dir = scratch("attempting-only");
    let exe = this_copy_in(&dir);
    let gone = gone_copy_in(&dir);
    let data = data_of(&dir);
    let landed = dir.join("landed");
    let empty = dir.join("empty");
    for folder in [&landed, &empty] {
        std::fs::create_dir_all(folder).unwrap();
        drop(
            note_folder(&data, McpAgent::ClaudeCode, folder, |record| {
                &mut record.attempting
            })
            .expect("the attempt is recorded"),
        );
    }
    let landed_file = entry_file(McpAgent::ClaudeCode, &landed);
    std::fs::write(
        &landed_file,
        format!(
            "{{\"mcpServers\": {{\"folio\": {{\"type\": \"stdio\", \"command\": {}, \"args\": [\"mcp\"]}}}}}}",
            quoted(&gone)
        ),
    )
    .unwrap();
    let empty_file = entry_file(McpAgent::ClaudeCode, &empty);
    std::fs::write(&empty_file, "{\"numStartups\": 3}").unwrap();
    let step = McpEntryStep::new();
    step.scan_and_repair(
        [None, None],
        &exe,
        &data,
        &ownership::what_stands,
        |_| false,
        &|_| {},
    );
    assert_eq!(
        folio_of(&std::fs::read_to_string(&landed_file).unwrap()),
        Some(claude_entry_value(&exe)),
        "the gone copy's entry is pointed at this copy"
    );
    assert_eq!(
        std::fs::read_to_string(&empty_file).unwrap(),
        "{\"numStartups\": 3}",
        "a repair never adds"
    );
    assert!(
        step.take_offers().is_empty(),
        "no hook reported either folder"
    );
}
