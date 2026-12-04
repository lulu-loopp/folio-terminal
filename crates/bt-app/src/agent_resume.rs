//! **An agent that was running in a pane comes back after Folio restarts, through its own
//! vendor's resume command** (0.4.9 plan row 195; 0.5's S1 in its smallest form; the
//! 2026-11-02 entry in `docs/DESIGN.md`).
//!
//! # What a pane remembers, and who tells it
//!
//! A pane remembers **program + folder + session id**, and it learns them from the one party
//! that knows: the agent's own hook, speaking from inside the pane. **First at the session's
//! start** (0.4.11 plan row 19): Claude Code's and codex's `SessionStart` (`session_id`, `cwd`;
//! [`attention_map::SESSION_EDGES`]) fire when the agent starts, when it is resumed by
//! `--resume` or an in-session `/resume`, and after a `/clear`, each naming the session it is now
//! in — so an agent started by hand, or moved to another conversation, is recorded in its first
//! second rather than at its first turn's end. **Then at the end of every turn**, as before:
//! Claude Code's `Stop` (`session_id`, `cwd`) and codex's `Stop` hook or `notify`
//! (`thread-id`, `cwd`). The fields cross the attention wire as the third declared field
//! ([`attention_map::Resume`], checked here by [`Heard::is_well_formed`]), the process's session
//! registry folds them into the run of the child they came from (C1, A3c:
//! `bt_workbench::session`'s run state, which this module feeds through [`hook_line`]), and the
//! layout writes the record the registry composes ([`bt_persist::TermLeafV1::agent`]).
//!
//! # Which runs are recorded, and when a record ends
//!
//! * **A pane whose own program is the agent** — an agent profile's tab, or a pane this module
//!   resumed — records every hook of that vendor. Its record ends when the agent ends by itself.
//! * **A shell pane where somebody typed the agent** records it only for the command its hook
//!   names: Folio's shell integration numbers each command (`FOLIO_COMMAND`, `OSC 133;C;folio=<n>`)
//!   and the hook says the number it inherited, so the line belongs to the command whose mark
//!   carries it whatever order the pipe and the terminal deliver them in (the note's §2.6). The
//!   command's end ends the run ([`observed_marks`]), and a mark retired while the command runs
//!   does not. A shell that numbers nothing — cmd, a shell without the integration — has no
//!   command to place a line in, so nothing is recorded there and the pane comes back as its
//!   shell, as before.
//! * **`SessionEnd` ends nothing, but for the one reason that is the person's leaving** (row 19).
//!   It can fire while the system is ending the agent, which would clear the record and autosave
//!   the loss before the shutdown's own question arrives, so its `other` is read as nobody's act.
//!   Its `prompt_input_exit` — a typed `/exit` — is the person ending the agent, and clears the
//!   record it names at once (the run ends); its `clear` and `resume` move the agent to another
//!   session, which the next `SessionStart` names, and leave the record to it.
//!
//! # What a restore does with it
//!
//! A restored pane whose record names a vendor this build can resume is born **as that vendor's
//! program with that vendor's resume arguments, in the recorded folder** ([`revived`],
//! [`Vendor::arguments`]). Folio starts the agent and never types anything into a shell. The
//! profile's environment comes along. When the resumed agent ends by itself, a pane that was a
//! shell gets its shell back in the same folder (`bt_workbench::session::ChildEnd::HandBack`).
//!
//! **And so do the words the agent was started with** (0.4.10 plan row 74; at the owner's wish,
//! the 2026-11-06 entry in `docs/DESIGN.md` reverses row 195's "a resume never resurrects a
//! grant"). The hook reads its agent's command line, exactly as the operating system started it,
//! past any alias or wrapper the person typed — its parent's, or, when its parent is the shell
//! Codex runs Folio's own `Stop` entry through, that shell's parent, one step and no further
//! (review N1, [`crate::attention_wire::agent_line`]) — and the vendor's table
//! ([`LaunchTable`]) keeps the flags a resume is handed again: a session started with
//! `--dangerously-skip-permissions` or `--model opus` comes back with them, after the resume's own
//! words. A prompt and the flags the resume itself replaces (`--resume`, `--continue`) are dropped
//! without a word; a one-time flag (`--worktree`) and a value that may hold a secret (inline
//! `--settings` or `--agents` JSON, a Codex `-c` whose key is not on the table's list) are dropped
//! and named, and the pane opens with one line saying what it came back without
//! ([`ResumedWithout`]). What a flag the table does not know takes is not known
//! ([`UnknownFlags`]): in a Codex launch it ends the read, since the word after it may be the
//! subcommand that makes the run headless (review N4); in a Claude Code launch it is dropped and
//! named with the word after it, unless that word is a flag, and the rest is read (re-review F2).
//! A launch the hook could not read carries nothing, and the line says so. The words
//! replayed are the launch's, so a `/model` or a mode changed mid-session comes back as it was at
//! the launch.
//!
//! **Which program starts it is the platform's road** ([`Road`], T-AGENT-RESUME-ON-MACOS): on
//! Windows the vendor's own shipped profile, whose program a fresh logon environment finds; on a
//! Mac the pane's own shell, told to `exec` the vendor's resume, because a child of a Folio started
//! from Finder inherits launchd's `PATH` and only the person's shell builds theirs. Either way the
//! agent is the pane's process and nothing is typed.
//!
//! **A resume whose folder is gone is not started** (review F3): no vendor's resume is run in a
//! folder nobody chose, so the birth starts nothing and the pane is handed its shell with the line
//! below (the registry's `ChildLanding::NotStarted`).
//!
//! **A resume has failed when the resumed agent exits before any hook has spoken from it** — any
//! hook, a submitted prompt's as much as a finished turn's, and first of all the resumed
//! session's own `SessionStart` (the registry's hearing) — no clock: the vendors' refusals
//! print text and exit (Claude Code: "No conversation found with session ID: …", exit 1, measured
//! 2026-11-02 in a scratch configuration folder; it fires no `SessionStart`, and only a
//! `SessionEnd` whose reason is `other`, measured 2026-11-30, which therefore does not speak), and
//! a pane that printed something is not a birth death. The pane's shell is then born in the
//! folder with one line saying which session did not come back, and the record is cleared. **The
//! line is decided from what the hooks said by the time the reaper sees the exit**, and needs no
//! wait: a resume that loaded said so in its `SessionStart`, seconds before anybody could type
//! `/exit`, and the `SessionEnd` a person's `/exit` sends, which Claude Code runs asynchronously
//! and which may reach the window after the reaper, is not what the line waits on.
//!
//! # How this maps onto 0.5's session identity (C1), which this does not build
//!
//! The record is C1's *vendor conversation / resume id* and nothing else; the leaf's place in the
//! saved tree stands in for C1's session id until C1 mints one; a resume is a new
//! [`crate::ShellSession`] incarnation; one record is one `agent_epoch`'s resume face, written at
//! its session's start (or, from a hook installed before 0.4.11, at its first turn's end) and
//! cleared at its end. Its launch is that epoch's launch words, read from the agent's own command
//! line by the hook that wrote the record.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use bt_persist::{AgentLaunchV1, AgentRecordV1};
use bt_platform::HostPlatform;
use bt_term::{CommandMark, CommandMarkId};

use crate::attention_map::{self, SessionEnded};
use crate::profiles;

/// **How one vendor's CLI is told to resume one session** — read off its own `--help`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ResumeForm {
    /// `<program> <flag> <id>`: Claude Code's `-r, --resume [value]` ("Resume a conversation by
    /// session ID or name").
    Flag(&'static str),
    /// `<program> <subcommand> <id>`: codex's `resume [SESSION_ID]` ("Session id (UUID) or
    /// session name. UUIDs take precedence").
    Subcommand(&'static str),
}

/// **One vendor whose sessions this build resumes** — data, one row each.
#[derive(Debug)]
pub(crate) struct Vendor {
    /// The attention family its hook speaks as ([`attention_map::CLAUDE_CODE`]).
    pub(crate) family: &'static str,
    /// The shipped agent profile that starts it on Windows (`profiles::windows_shipped`; a Mac
    /// ships none, and resumes through the pane's shell instead: [`Road`]).
    pub(crate) profile: &'static str,
    /// The file stem its program has, whatever the install route (`claude.cmd`, `claude.exe`): how
    /// a profile somebody made for it is told apart from a shell, and the name a shell is told to
    /// `exec` on the Mac's road ([`Vendor::shell_command`]).
    pub(crate) program_stem: &'static str,
    /// Its product name, as the failure line says it. Not localised, like every product name in
    /// the profile table.
    pub(crate) title: &'static str,
    /// The variable it reads its configuration folder from — the folder its sessions are filed in.
    pub(crate) home_variable: &'static str,
    pub(crate) form: ResumeForm,
    /// How its own command line is read, and which of its words a resume is handed again.
    pub(crate) launch: &'static LaunchTable,
}

/// **The vendors this build resumes**, in the order their adapters arrived. Copilot CLI, Kimi Code
/// and Gemini CLI also have resume commands; each lands vendor by vendor, from that vendor's
/// verified facts, as a row here and a [`attention_map::Resume`] on its turn-end row.
pub(crate) const VENDORS: &[Vendor] = &[
    Vendor {
        family: attention_map::CLAUDE_CODE,
        profile: "claude",
        program_stem: "claude",
        title: "Claude Code",
        home_variable: "CLAUDE_CONFIG_DIR",
        form: ResumeForm::Flag("--resume"),
        launch: &CLAUDE_LAUNCH,
    },
    Vendor {
        family: attention_map::CODEX,
        profile: "codex",
        program_stem: "codex",
        title: "Codex",
        home_variable: "CODEX_HOME",
        form: ResumeForm::Subcommand("resume"),
        launch: &CODEX_LAUNCH,
    },
];

/// The vendor a family name (a record's `vendor`, a hook's family) names, if this build resumes it.
#[must_use]
pub(crate) fn vendor(family: &str) -> Option<&'static Vendor> {
    VENDORS.iter().find(|vendor| vendor.family == family)
}

impl Vendor {
    /// **The resume command's arguments**: the vendor's resume words, then `launch` — the words
    /// the agent was started with that its table carries ([`replayed_launch`]), in their order. No
    /// profile argument and no flag of Folio's choosing. The launch comes after the id on both
    /// vendors: Claude Code's flags take any order, and `codex resume` reads the same interactive
    /// flags as `codex` after its id, its own taking precedence (no positional is ever carried, so
    /// none is read as a prompt).
    #[must_use]
    pub(crate) fn arguments(&self, id: &str, launch: &[String]) -> Vec<OsString> {
        let word = match self.form {
            ResumeForm::Flag(flag) => flag,
            ResumeForm::Subcommand(subcommand) => subcommand,
        };
        [OsString::from(word), OsString::from(id)]
            .into_iter()
            .chain(launch.iter().map(OsString::from))
            .collect()
    }

    /// **The one command a shell is handed to become this vendor's resume** (the Mac's road,
    /// [`Road::ThroughTheShell`]): `exec`, the program's name, the resume's words, and each launch
    /// word in POSIX single quotes. The name and the resume's words need none — they are this
    /// table's constants and an id [`session_is_well_formed`] passed, hex digits and hyphens — but
    /// a launch word is the person's own (a folder with a space in it, a `;`), and quoted it is one
    /// word, never syntax. Every shell this road starts quotes that way
    /// ([`crate::profiles::CommandFlags`] are POSIX shells'). `exec` makes the agent the pane's own
    /// process (the child the reaper waits on) and skips the shell's aliases and functions, so what
    /// the agent is handed is its launch and nothing an alias adds.
    #[must_use]
    pub(crate) fn shell_command(&self, id: &str, launch: &[String]) -> OsString {
        let mut command = OsString::from("exec");
        for word in
            std::iter::once(OsString::from(self.program_stem)).chain(self.arguments(id, &[]))
        {
            command.push(" ");
            command.push(word);
        }
        for word in launch {
            command.push(" ");
            command.push(crate::shell_literal::posix_literal(word));
        }
        command
    }

    /// **What this vendor's own command line, as the operating system holds it, says about how it
    /// was started** — the agent's words as the hook read them
    /// ([`crate::attention_wire::agent_line`]).
    ///
    /// The words are read only off a shape the table names
    /// ([`LaunchTable::launch_words_after_program`]); any other shape, and a word that is not text,
    /// is a launch not read. Then the table decides each word ([`LaunchTable::carried_launch`]).
    #[must_use]
    pub(crate) fn launch_of(&self, argv: &[OsString]) -> LaunchRead {
        let Some(argv) = argv
            .iter()
            .map(|word| word.to_str().map(str::to_owned))
            .collect::<Option<Vec<String>>>()
        else {
            return LaunchRead::Unread;
        };
        match self.launch.launch_words_after_program(&argv) {
            Some(words) => self.launch.carried_launch(words),
            None => LaunchRead::Unread,
        }
    }

    /// Whether `program` is this vendor's CLI, by its file stem (either case).
    #[must_use]
    pub(crate) fn runs(&self, program: &Path) -> bool {
        program
            .file_stem()
            .and_then(|stem| stem.to_str())
            .is_some_and(|stem| stem.eq_ignore_ascii_case(self.program_stem))
    }

    /// Whether the profile `id` starts this vendor's CLI: its shipped row, or a row somebody made
    /// that names the program by path.
    #[must_use]
    pub(crate) fn is_started_by(&self, id: &str) -> bool {
        id == self.profile
            || profiles::row_of(id).is_some_and(|row| match &row.program {
                profiles::ProgramSource::Path(path) => self.runs(path),
                _ => false,
            })
    }
}

// ---------------------------------------------------------------------------
// The launch: how each vendor's command line is read, and which words come back
// ---------------------------------------------------------------------------

/// **How many words a flag takes after it**, by the vendor's own parser (Claude Code's is
/// commander's, codex's is clap's).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum LaunchArity {
    /// A switch: `--verbose`.
    Nothing,
    /// One value, the next word whatever it looks like: `--model opus`.
    One,
    /// One value if the next word does not start with `-`: `--resume [value]`, `--debug [filter]`.
    OptionalOne,
    /// Every next word until one that starts with `-`: `--add-dir <directories...>`.
    Many,
}

/// **What becomes of a flag the agent was started with**, when it is resumed.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum FlagFate {
    /// Handed to the resume again, with its values, in its place.
    Carried,
    /// What the resume does instead (`--resume`, `--continue`, `--session-id`): dropped, and
    /// nothing said, because the resume is that flag.
    Superseded,
    /// A one-time thing, or one the resume must not repeat (`--worktree`, `--background`):
    /// dropped, and named in the pane's line.
    Dropped,
    /// The run answers and exits (`--print`): its turn names no session at all.
    Headless,
}

/// **Which values of a carried flag are carried.** The launch words are written to
/// `session.json` in the clear (row 74's R5), so a value that can hold a key or a token is not one
/// of them: it is dropped and its flag named, its value never stored.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum CarriedValues {
    /// Every value: a name, a mode, a folder, a file.
    Any,
    /// Every value but JSON written inline (its first character past any space is `{`): a
    /// settings, server or agents object can hold a key or a token. A value naming a file is
    /// carried.
    NotInlineJson,
    /// Only a `key=value` whose key — the text before the first `=`, trimmed, as Codex's own
    /// `CliConfigOverrides::parse_overrides` reads it — is one of these exactly: a stated list of
    /// keys that hold no credential (review N2, ruling (a)). A dotted key (`mcp_servers.x.env.…`),
    /// any other key and a value with no `=` are not carried.
    KeyIn(&'static [&'static str]),
    /// Only an address in a form the vendor documents and with no userinfo (the coordinator's
    /// rulings of 2026-11-07, for Codex's `--remote`): `ws://host[:port]` or `wss://host[:port]`,
    /// a path after it allowed, whose authority — the text after `://` up to the first `/` —
    /// holds no `@`, or `unix://` and an optional socket path, which names no host and so no user.
    /// An address with a `?` or a `#` anywhere is not carried (re-review F1): a query or a fragment
    /// is no form Codex documents, and either can hold a token. `wss://user:pass@host` is not
    /// carried, and nor is any other form.
    AddressWithoutUserinfo,
}

impl CarriedValues {
    /// Whether `value` is carried under this rule.
    #[must_use]
    fn carries(self, value: &str) -> bool {
        match self {
            Self::Any => true,
            Self::NotInlineJson => !value.trim_start().starts_with('{'),
            Self::KeyIn(keys) => value
                .split_once('=')
                .is_some_and(|(key, _)| keys.contains(&key.trim())),
            Self::AddressWithoutUserinfo => {
                !value.contains(['?', '#'])
                    && (value.starts_with("unix://")
                        || ["ws://", "wss://"]
                            .iter()
                            .find_map(|scheme| value.strip_prefix(scheme))
                            .is_some_and(|rest| {
                                !rest.split('/').next().unwrap_or_default().contains('@')
                            }))
            }
        }
    }
}

/// **One flag of a vendor's command line**: its spellings, what it takes, and its fate.
#[derive(Debug)]
pub(crate) struct LaunchFlag {
    /// Every spelling, a dash included: `["-r", "--resume"]`.
    pub(crate) names: &'static [&'static str],
    pub(crate) arity: LaunchArity,
    pub(crate) fate: FlagFate,
    /// Which of its values a carried flag carries ([`CarriedValues`]).
    pub(crate) values: CarriedValues,
}

/// One flag of a table, spelled out, every value of it carried if it is.
const fn flag(names: &'static [&'static str], arity: LaunchArity, fate: FlagFate) -> LaunchFlag {
    LaunchFlag {
        names,
        arity,
        fate,
        values: CarriedValues::Any,
    }
}

/// One carried flag of a table, only the values `values` allows carried.
const fn carried_flag(
    names: &'static [&'static str],
    arity: LaunchArity,
    values: CarriedValues,
) -> LaunchFlag {
    LaunchFlag {
        names,
        arity,
        fate: FlagFate::Carried,
        values,
    }
}

/// **What a flag a vendor's table does not name does to the read** (re-review F2, ruled (a)). A
/// table is read off one version's `--help`, so the vendor's next release brings flags it does
/// not name; what such a flag takes is not known.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum UnknownFlags {
    /// **The read ends as unread** (Codex, review N4): neither is it known whether the word after
    /// the flag is its value or the first positional, and Codex's first positional may be the
    /// subcommand that makes the run headless (`codex --new v exec …`).
    EndTheRead,
    /// **The flag is dropped and named, and the read goes on** (Claude Code): it is taken as a
    /// dropped flag of [`LaunchArity::OptionalOne`] — the next word goes with it unless that word
    /// starts with `-`, and an attached value (`--new=v`) is its own. A word taken so that was not
    /// its value is a positional, which this table drops anyway: Claude Code's only positional is
    /// the first prompt, it has no subcommand a session runs under, and its one headless switch,
    /// `-p`, is a flag. **A short letter with letters after it in its word still ends the read**:
    /// those may be its value or more flags, `-p` among them, and no table says which.
    DroppedWithTheNextWord,
}

/// The row a flag [`UnknownFlags::DroppedWithTheNextWord`] does not name is read by.
const UNKNOWN_FLAG: LaunchFlag = flag(&[], LaunchArity::OptionalOne, FlagFate::Dropped);

/// **How one vendor's command line is read** — data, one per vendor, read off the vendor's own
/// `--help` at a stated version (§ "M3" of row 74's report).
#[derive(Debug)]
pub(crate) struct LaunchTable {
    /// The file stems the vendor's own program has (`claude.exe`, `codex`): its words are
    /// everything after the first.
    pub(crate) programs: &'static [&'static str],
    /// The vendor's entry script when the program is `node`, by the end of its path with `/` for
    /// every separator, matched from a separator on: its words are everything after the script.
    /// npm's `claude.cmd` runs `node …\node_modules\@anthropic-ai\claude-code\cli.js`, the
    /// package's own path whole; a Mac's shebang runs `node …/bin/claude`, the name of npm's link
    /// to that file, and that tail is wider (review N6): it takes any node script at a path ending
    /// `/bin/claude`, which on a Mac is where npm and Homebrew put the link, and on Windows is no
    /// path npm writes.
    pub(crate) scripts: &'static [&'static str],
    /// Every flag the vendor's `--help` lists. What a flag not here does is [`Self::unknown_flags`].
    pub(crate) flags: &'static [LaunchFlag],
    /// What a flag [`Self::flags`] does not name does to the read (re-review F2).
    pub(crate) unknown_flags: UnknownFlags,
    /// The first positional words that make the run anything but the session a resume starts
    /// again: every subcommand of the vendor's but its resume's own (`codex exec`,
    /// `codex app-server`). The run's turn is recorded as no session.
    pub(crate) headless_subcommands: &'static [&'static str],
    /// Whether a short flag's attached value may be written after `=` (`-m=o3`, clap's rule);
    /// commander takes everything after the letter as the value.
    pub(crate) short_value_after_equals: bool,
}

/// **Claude Code's command line** — `claude --help`, version 2.1.319, read 2026-11-06 in a
/// scratch configuration folder; the `-file` system-prompt spellings are the CLI reference's (the
/// help names them in `--bare`'s text).
pub(crate) const CLAUDE_LAUNCH: LaunchTable = {
    use FlagFate::{Carried, Dropped, Headless, Superseded};
    use LaunchArity::{Many, Nothing, One, OptionalOne};
    LaunchTable {
        programs: &["claude"],
        scripts: &["@anthropic-ai/claude-code/cli.js", "bin/claude"],
        flags: &[
            // What the session is allowed, and what it runs on.
            flag(&["--dangerously-skip-permissions"], Nothing, Carried),
            flag(&["--allow-dangerously-skip-permissions"], Nothing, Carried),
            flag(&["--permission-mode"], One, Carried),
            flag(&["--model"], One, Carried),
            flag(&["--effort"], One, Carried),
            flag(&["--fallback-model"], One, Carried),
            carried_flag(&["--settings"], One, CarriedValues::NotInlineJson),
            flag(&["--setting-sources"], One, Carried),
            carried_flag(&["--mcp-config"], Many, CarriedValues::NotInlineJson),
            flag(&["--strict-mcp-config"], Nothing, Carried),
            flag(&["--plugin-dir"], One, Carried),
            flag(&["--plugin-url"], One, Carried),
            flag(&["--add-dir"], Many, Carried),
            flag(&["--allowedTools", "--allowed-tools"], Many, Carried),
            flag(&["--disallowedTools", "--disallowed-tools"], Many, Carried),
            flag(&["--tools"], Many, Carried),
            flag(&["--agent"], One, Carried),
            carried_flag(&["--agents"], One, CarriedValues::NotInlineJson),
            flag(&["--system-prompt"], One, Carried),
            flag(&["--system-prompt-file"], One, Carried),
            flag(&["--append-system-prompt"], One, Carried),
            flag(&["--append-system-prompt-file"], One, Carried),
            flag(&["--system-prompt-snapshot"], One, Carried),
            flag(
                &["--exclude-dynamic-system-prompt-sections"],
                Nothing,
                Carried,
            ),
            flag(&["--autocompact"], One, Carried),
            flag(&["--betas"], Many, Carried),
            flag(&["--brief"], Nothing, Carried),
            flag(&["--chrome"], Nothing, Carried),
            flag(&["--no-chrome"], Nothing, Carried),
            flag(&["--ide"], Nothing, Carried),
            flag(&["--verbose"], Nothing, Carried),
            flag(&["-d", "--debug"], OptionalOne, Carried),
            flag(&["--debug-file"], One, Carried),
            flag(&["--safe-mode"], Nothing, Carried),
            flag(&["--bare"], Nothing, Carried),
            flag(&["--restricted"], Nothing, Carried),
            flag(&["--disable-slash-commands"], Nothing, Carried),
            flag(&["--ax-screen-reader"], Nothing, Carried),
            flag(&["--prompt-suggestions"], OptionalOne, Carried),
            // What the resume is instead.
            flag(&["-r", "--resume"], OptionalOne, Superseded),
            flag(&["-c", "--continue"], Nothing, Superseded),
            flag(&["--session-id"], One, Superseded),
            flag(&["--fork-session"], Nothing, Superseded),
            // A run that answers and exits.
            flag(&["-p", "--print"], Nothing, Headless),
            // One-time things, a session's own name, and what only a printed run reads.
            flag(&["-w", "--worktree"], OptionalOne, Dropped),
            flag(&["--tmux"], Nothing, Dropped),
            flag(&["--bg", "--background"], Nothing, Dropped),
            flag(&["--cloud"], OptionalOne, Dropped),
            flag(&["--environment"], One, Dropped),
            flag(&["--desktop"], Nothing, Dropped),
            flag(&["--from-pr"], OptionalOne, Dropped),
            flag(&["--teleport"], OptionalOne, Dropped),
            flag(&["--file"], Many, Dropped),
            flag(&["-n", "--name"], One, Dropped),
            flag(&["--remote-control"], OptionalOne, Dropped),
            flag(&["--remote-control-session-name-prefix"], One, Dropped),
            flag(&["--output-format"], One, Dropped),
            flag(&["--input-format"], One, Dropped),
            flag(&["--json-schema"], One, Dropped),
            flag(&["--max-budget-usd"], One, Dropped),
            flag(&["--no-session-persistence"], Nothing, Dropped),
            flag(&["--include-partial-messages"], Nothing, Dropped),
            flag(&["--include-hook-events"], Nothing, Dropped),
            flag(&["--replay-user-messages"], Nothing, Dropped),
            flag(&["--forward-subagent-text"], Nothing, Dropped),
            flag(&["--permission-prompts"], One, Dropped),
            flag(&["--permission-prompt-tool"], One, Dropped),
            flag(&["-h", "--help"], Nothing, Dropped),
            flag(&["-v", "--version"], Nothing, Dropped),
        ],
        headless_subcommands: &[],
        unknown_flags: UnknownFlags::DroppedWithTheNextWord,
        short_value_after_equals: false,
    }
};

/// **The `-c`/`--config` keys a Codex launch carries** (review N2, ruling (a)): top-level keys of
/// codex's `ConfigToml` at `rust-v0.166.0` (`codex-rs/config/src/config_toml.rs`) whose value is
/// a name (of a model, of a provider in `model_providers`, of a profile in `profiles`), a switch,
/// a number, or one of a fixed set of words, so none holds a credential. Codex types each value
/// against its key and refuses a launch whose value is not of that type, and a refused launch ran
/// no hook. Credentials live under other keys (`mcp_servers.<x>.env`, `model_providers.<x>`'s
/// tokens and headers), and every key not here is dropped and named.
const CODEX_CARRIED_CONFIG_KEYS: &[&str] = &[
    // Named by the ruling: `model` (a model's name), `model_reasoning_effort` (`ReasoningEffort`),
    // `model_provider` (a key of `model_providers`), `sandbox_mode` (`SandboxMode`),
    // `approval_policy` (`AskForApproval`, whose granular form is five booleans) and `profile` (a
    // key of `profiles`).
    "model",
    "model_reasoning_effort",
    "model_provider",
    "sandbox_mode",
    "approval_policy",
    "profile",
    // Read off the same struct: `review_model` (the `/review` model's name), two `i64`s, five
    // enums (`ReasoningEffort`, `ReasoningSummary`, `Verbosity`, `ApprovalsReviewer`,
    // `WebSearchMode`) and two `bool`s.
    "review_model",
    "model_context_window",
    "model_auto_compact_token_limit",
    "plan_mode_reasoning_effort",
    "model_reasoning_summary",
    "model_verbosity",
    "approvals_reviewer",
    "web_search",
    "hide_agent_reasoning",
    "show_raw_agent_reasoning",
];

/// **Codex's command line** — `codex --help` and `codex resume --help`, version 0.166.0, read
/// 2026-11-06 in a scratch `CODEX_HOME`, and each carried row checked on 2026-11-07 against the
/// source at `rust-v0.166.0` (review N3): **every carried flag is one `codex resume` takes**,
/// since the resume hands them after its own `resume <id>` and a flag `resume` refused would end
/// the resume before any hook (row 74's R9 then clears the record). `codex resume` is
/// `ResumeCommand` in `codex-rs/cli/src/main.rs`: its own `--last`, `--all` and
/// `--include-non-interactive`, `InteractiveRemoteOptions` (`--remote`, `--remote-auth-token-env`)
/// and the whole interactive CLI (`SessionTuiCli`, `codex-rs/tui/src/cli.rs`'s `Cli`, which holds
/// `SharedCliOptions` from `codex-rs/utils/cli/src/shared_options.rs`); `-c` and the feature
/// toggles are the root's `global = true` arguments, which clap accepts after any subcommand. No
/// row of the root's is missing from `resume`'s, so none is dropped for it. `--yolo` and
/// `--not-so-yolo` are hidden aliases in that source. The npm package's `codex.js` starts the
/// native program with its own words (older packages named it by target).
pub(crate) const CODEX_LAUNCH: LaunchTable = {
    use FlagFate::{Carried, Dropped, Superseded};
    use LaunchArity::{Many, Nothing, One};
    LaunchTable {
        programs: &[
            "codex",
            "codex-x86_64-pc-windows-msvc",
            "codex-aarch64-pc-windows-msvc",
            "codex-x86_64-apple-darwin",
            "codex-aarch64-apple-darwin",
            "codex-x86_64-unknown-linux-musl",
            "codex-aarch64-unknown-linux-musl",
        ],
        scripts: &[],
        flags: &[
            // `SharedCliOptions` (`codex resume` takes it through `SessionTuiCli`).
            flag(&["-m", "--model"], One, Carried),
            flag(&["--oss"], Nothing, Carried),
            flag(&["--local-provider"], One, Carried),
            flag(&["-p", "--profile"], One, Carried),
            flag(&["-s", "--sandbox"], One, Carried),
            flag(&["--approve-for-me", "--not-so-yolo"], Nothing, Carried),
            flag(
                &["--dangerously-bypass-approvals-and-sandbox", "--yolo"],
                Nothing,
                Carried,
            ),
            flag(&["--dangerously-bypass-hook-trust"], Nothing, Carried),
            flag(&["-C", "--cd"], One, Carried),
            flag(&["--add-dir"], One, Carried),
            // The interactive CLI's own (`codex-rs/tui/src/cli.rs`).
            flag(&["--strict-config"], Nothing, Carried),
            flag(&["-a", "--ask-for-approval"], One, Carried),
            flag(&["--search"], Nothing, Carried),
            flag(&["--no-alt-screen"], Nothing, Carried),
            flag(&["--no-daemon"], Nothing, Carried),
            // `InteractiveRemoteOptions`: an address with no userinfo (the coordinator's ruling of
            // 2026-11-07), and the name of the variable that holds the token — never the token.
            carried_flag(&["--remote"], One, CarriedValues::AddressWithoutUserinfo),
            flag(&["--remote-auth-token-env"], One, Carried),
            // The root's global arguments (`CliConfigOverrides`, `FeatureToggles`).
            carried_flag(
                &["-c", "--config"],
                One,
                CarriedValues::KeyIn(CODEX_CARRIED_CONFIG_KEYS),
            ),
            flag(&["--enable"], One, Carried),
            flag(&["--disable"], One, Carried),
            // What the resume is instead (`resume`'s and `fork`'s own pickers).
            flag(&["--last"], Nothing, Superseded),
            flag(&["--all"], Nothing, Superseded),
            flag(&["--include-non-interactive"], Nothing, Superseded),
            // One-time things.
            flag(&["-i", "--image"], Many, Dropped),
            flag(&["--worktree"], Nothing, Dropped),
            flag(&["-h", "--help"], Nothing, Dropped),
            flag(&["-V", "--version"], Nothing, Dropped),
        ],
        // Every subcommand `codex --help` 0.166.0 lists, its aliases and the hidden ones of
        // `Subcommand` in `codex-rs/cli/src/main.rs` included, and clap's own `help`; but
        // `resume` and `fork`, whose session is the one a resume starts again. `mcp-server` is
        // the subcommand codex 0.120–0.147 had (`rust-v0.147.0`), whose turns still reach Folio
        // through the `notify` line below 0.148. `app` is a subcommand on Windows and macOS, the
        // platforms Folio runs on.
        headless_subcommands: &[
            "agents",
            "tcp-tunnel",
            "exec",
            "e",
            "review",
            "login",
            "logout",
            "mcp",
            "mcp-server",
            "plugin",
            "app-server",
            "remote-control",
            "app",
            "completion",
            "update",
            "doctor",
            "sandbox",
            "debug",
            "execpolicy",
            "apply",
            "a",
            "queue",
            "archive",
            "delete",
            "migrate-rollouts",
            "migrate-nfs-db",
            "unarchive",
            "cloud",
            "cloud-tasks",
            "responses-api-proxy",
            "stdio-to-uds",
            "exec-server",
            "features",
            "help",
        ],
        unknown_flags: UnknownFlags::EndTheRead,
        short_value_after_equals: true,
    }
};

/// **What the hook read of how its agent was started.**
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum LaunchRead {
    /// The run answers and exits (`claude -p`): its turn names no session, and none is recorded
    /// (row 74's R6, closing row 195's named limit of a nested headless run).
    Headless,
    /// The command line was not there to read, or not in a shape the table names.
    Unread,
    /// The words carried and the flags dropped.
    Read(AgentLaunchV1),
}

/// The last part of a path, by either platform's separator.
fn path_tail(word: &str) -> &str {
    word.rsplit(['/', '\\']).next().unwrap_or(word)
}

/// The file stem of a program word: its last part, without a Windows `.exe`.
pub(crate) fn program_word_stem(word: &str) -> &str {
    let name = path_tail(word);
    match name.len().checked_sub(4) {
        Some(at) if name.is_char_boundary(at) && name[at..].eq_ignore_ascii_case(".exe") => {
            &name[..at]
        }
        _ => name,
    }
}

impl LaunchTable {
    /// **The words after the program's own**, when `argv` is a shape this table names: the
    /// vendor's program and everything after it, or `node`, the vendor's entry script and
    /// everything after that. `None` for every other shape — a wrapper, a runtime flag before the
    /// script, a program of another name — which is not guessed at.
    #[must_use]
    pub(crate) fn launch_words_after_program<'a>(
        &self,
        argv: &'a [String],
    ) -> Option<&'a [String]> {
        let program = program_word_stem(argv.first()?);
        if self
            .programs
            .iter()
            .any(|stem| program.eq_ignore_ascii_case(stem))
        {
            return argv.get(1..);
        }
        let script = argv.get(1)?.replace('\\', "/");
        (program.eq_ignore_ascii_case("node")
            && self.scripts.iter().any(|tail| {
                script.len() >= tail.len()
                    && script.is_char_boundary(script.len() - tail.len())
                    && script[script.len() - tail.len()..].eq_ignore_ascii_case(tail)
                    && (script.len() == tail.len()
                        || script[..script.len() - tail.len()].ends_with('/'))
            }))
        .then(|| argv.get(2..))
        .flatten()
    }

    /// The flag one spelling names.
    fn launch_flag_named(&self, name: &str) -> Option<&LaunchFlag> {
        self.flags.iter().find(|flag| flag.names.contains(&name))
    }

    /// **Each of a launch's words, decided** (row 74's §2): a carried flag goes with the values it
    /// carries ([`CarriedValues`]), in its order; a superseded one and every positional word (a
    /// prompt, a subcommand's id) go without a word; a dropped one is named, its values never. A
    /// flag's values are taken by the table's arity and no other rule; **a flag this table does
    /// not know is read by the table's [`UnknownFlags`]** — Codex's ends the read as unread
    /// (review N4), Claude Code's drops and names it with the word after it (re-review F2).
    /// `--` ends the flags, and what follows it is positional. A short flag's letters may be run
    /// together (`-cp`), and the first that takes a value takes the rest of the word as it
    /// (`-mo3`). An attached long value (`--debug=hooks`) stays one word.
    #[must_use]
    pub(crate) fn carried_launch(&self, words: &[String]) -> LaunchRead {
        let mut launch = AgentLaunchV1::default();
        let mut positional = true;
        let mut index = 0;
        while let Some(word) = words.get(index) {
            index += 1;
            if word == "--" {
                break;
            }
            if let Some(long) = word.strip_prefix("--") {
                let (name, attached) = match long.split_once('=') {
                    Some((name, value)) => (format!("--{name}"), Some(value)),
                    None => (word.clone(), None),
                };
                let flag = match self.launch_flag_named(&name) {
                    Some(flag) => flag,
                    None if self.unknown_flags == UnknownFlags::DroppedWithTheNextWord => {
                        &UNKNOWN_FLAG
                    }
                    None => return LaunchRead::Unread,
                };
                let values = match attached {
                    Some(value) => vec![value.to_owned()],
                    None => values_after(flag.arity, words, &mut index),
                };
                let written = attached.is_some().then(|| word.clone());
                if flag_decided(flag, &name, written, values, &mut launch) {
                    return LaunchRead::Headless;
                }
            } else if word.len() > 1 && word.starts_with('-') {
                let letters = &word[1..];
                for (at, letter) in letters.char_indices() {
                    let name = format!("-{letter}");
                    let last = at + letter.len_utf8() == letters.len();
                    let flag = match self.launch_flag_named(&name) {
                        Some(flag) => flag,
                        None if last
                            && self.unknown_flags == UnknownFlags::DroppedWithTheNextWord =>
                        {
                            &UNKNOWN_FLAG
                        }
                        None => return LaunchRead::Unread,
                    };
                    if flag.arity == LaunchArity::Nothing {
                        if flag_decided(flag, &name, None, Vec::new(), &mut launch) {
                            return LaunchRead::Headless;
                        }
                        continue;
                    }
                    let rest = &letters[at + letter.len_utf8()..];
                    let value = if self.short_value_after_equals {
                        rest.strip_prefix('=').unwrap_or(rest)
                    } else {
                        rest
                    };
                    let (written, values) = if value.is_empty() {
                        (None, values_after(flag.arity, words, &mut index))
                    } else {
                        (Some(format!("{name}{rest}")), vec![value.to_owned()])
                    };
                    if flag_decided(flag, &name, written, values, &mut launch) {
                        return LaunchRead::Headless;
                    }
                    break;
                }
            } else if std::mem::take(&mut positional)
                && self.headless_subcommands.contains(&word.as_str())
            {
                return LaunchRead::Headless;
            }
        }
        LaunchRead::Read(launch)
    }
}

/// One flag occurrence's fate, written into `launch`: `written` is the one word it was written
/// as when its value was attached, `values` its value words otherwise. Answers whether the run
/// is headless.
fn flag_decided(
    flag: &LaunchFlag,
    name: &str,
    written: Option<String>,
    values: Vec<String>,
    launch: &mut AgentLaunchV1,
) -> bool {
    match flag.fate {
        FlagFate::Headless => return true,
        FlagFate::Superseded => {}
        FlagFate::Dropped => name_dropped(launch, name),
        FlagFate::Carried => {
            let carried = |value: &String| flag.values.carries(value);
            match written {
                Some(_) if !values.iter().all(carried) => name_dropped(launch, name),
                Some(word) => launch.args.push(word),
                None => {
                    let took = values.len();
                    let kept: Vec<String> = values.into_iter().filter(carried).collect();
                    if kept.len() < took {
                        name_dropped(launch, name);
                    }
                    if took == 0 || !kept.is_empty() {
                        launch.args.push(name.to_owned());
                        launch.args.extend(kept);
                    }
                }
            }
        }
    }
    false
}

/// The values a flag of `arity` takes from the words at `index`, which moves past them.
fn values_after(arity: LaunchArity, words: &[String], index: &mut usize) -> Vec<String> {
    let taken = match arity {
        LaunchArity::Nothing => 0,
        LaunchArity::One => usize::from(*index < words.len()),
        LaunchArity::OptionalOne => {
            usize::from(words.get(*index).is_some_and(|word| !word.starts_with('-')))
        }
        LaunchArity::Many => words[*index..]
            .iter()
            .take_while(|word| !word.starts_with('-'))
            .count(),
    };
    let values = words[*index..*index + taken].to_vec();
    *index += taken;
    values
}

/// A flag's name, said once among the dropped.
fn name_dropped(launch: &mut AgentLaunchV1, name: &str) {
    if !launch.dropped.iter().any(|dropped| dropped == name) {
        launch.dropped.push(name.to_owned());
    }
}

/// The most bytes a launch's words may hold together: no more than the attention line they
/// crossed in ([`bt_platform::attention_pipe::MAX_MESSAGE_BYTES`]) could carry.
pub(crate) const MAX_LAUNCH_BYTES: usize = bt_platform::attention_pipe::MAX_MESSAGE_BYTES;

/// **Whether one launch word is one this build could have sent**: nothing in it that moves text
/// about rather than being text — a control, format or bidirectional character, or a line or
/// paragraph separator — by [`folder_is_well_formed`]'s rule. An empty word is a word
/// (`--tools ""`).
#[must_use]
pub(crate) fn launch_word_is_well_formed(word: &str) -> bool {
    !word.chars().any(|character| {
        character.is_control()
            || crate::is_format_or_bidi_control(character)
            || matches!(character, '\u{2028}' | '\u{2029}')
    })
}

/// **Whether a launch is one this build could have written**: its own shape
/// ([`AgentLaunchV1::is_well_formed`]), every word and name [`launch_word_is_well_formed`], every
/// name a flag's (it starts with `-`), and no more bytes together than a line could carry.
#[must_use]
pub(crate) fn launch_is_well_formed(launch: &AgentLaunchV1) -> bool {
    launch.is_well_formed()
        && launch.dropped.iter().all(|name| name.starts_with('-'))
        && launch
            .args
            .iter()
            .chain(&launch.dropped)
            .all(|word| launch_word_is_well_formed(word))
        && launch
            .args
            .iter()
            .chain(&launch.dropped)
            .map(String::len)
            .sum::<usize>()
            <= MAX_LAUNCH_BYTES
}

/// **What a resume hands the vendor of its launch, and what the pane says of the rest.**
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ReplayedLaunch {
    /// The words after the resume's own ([`Vendor::arguments`], [`Vendor::shell_command`]).
    pub(crate) words: Vec<String>,
    /// The pane's line, when something was not carried.
    pub(crate) said: Option<ResumedWithout>,
}

/// **The launch `record` is resumed with, by `program`** — the program the pane's birth starts.
///
/// * A record with no launch (written before v17) resumes with none, and nothing is said.
/// * A launch that was not read, or that no build could have written, resumes with none, and the
///   pane says it came back without its launch arguments.
/// * **A batch file is no road for these words** (row 74's R7): `cmd.exe` runs it
///   ([`bt_pty::is_interpreted_script`]), expanding `%…%` even inside the quotes each token is
///   given, and the shim's own `%*` splits the words again. A launch with a `"`, a `%` or a `!` in
///   any word is not carried through one, and the line says so.
/// * Any other launch resumes with its words, and the line names the flags it dropped, if any.
#[must_use]
pub(crate) fn replayed_launch(
    vendor: &Vendor,
    record: &AgentRecordV1,
    program: &Path,
) -> ReplayedLaunch {
    let unread = || ReplayedLaunch {
        words: Vec::new(),
        said: Some(ResumedWithout {
            title: vendor.title,
            flags: Vec::new(),
        }),
    };
    let Some(launch) = &record.launch else {
        return ReplayedLaunch {
            words: Vec::new(),
            said: None,
        };
    };
    if launch.unread || !launch_is_well_formed(launch) {
        return unread();
    }
    if bt_pty::is_interpreted_script(program.as_os_str())
        && launch
            .args
            .iter()
            .any(|word| word.contains(['"', '%', '!']))
    {
        return unread();
    }
    ReplayedLaunch {
        words: launch.args.clone(),
        said: (!launch.dropped.is_empty()).then(|| ResumedWithout {
            title: vendor.title,
            flags: launch.dropped.clone(),
        }),
    }
}

/// **The one line a resumed pane says when its launch did not all come back**: the flags it came
/// back without, by name — or, with none named, that it came back without its launch arguments.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ResumedWithout {
    pub(crate) title: &'static str,
    pub(crate) flags: Vec<String>,
}

impl ResumedWithout {
    /// The line's text in the window's language.
    #[must_use]
    pub(crate) fn text(&self) -> String {
        crate::i18n::resumed_without_text(self.title, &self.flags)
    }
}

/// The most characters a folder may cross the wire as. A path a vendor reports is the folder it
/// was started in, and one longer than this is not a folder anybody works in.
pub(crate) const MAX_FOLDER_CHARS: usize = 1024;

/// **What a hook said about the session it is running in** — the attention wire's third declared
/// field (`attention_wire::Message::resume`).
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) struct Heard {
    /// The vendor's session id.
    pub(crate) id: String,
    /// The folder the vendor files the session under.
    pub(crate) cwd: String,
    /// The vendor's configuration folder, when the hook's own environment set one.
    pub(crate) home: Option<String>,
    /// How the agent was started, as the hook read the agent's command line (row 74): `None`
    /// from a hook that did not read it (a `folio.exe` older than this build).
    pub(crate) launch: Option<AgentLaunchV1>,
}

impl Heard {
    /// **Whether every part is one this build could have sent**: a UUID-shaped id
    /// ([`bt_persist::resume_id_is_well_formed`]), folders that are absolute, bounded and free
    /// of anything that moves text about rather than being text, and a launch
    /// [`launch_is_well_formed`] passes. Checked by the hook before it sends and by the window
    /// when it reads, because neither end has cause to trust the other.
    #[must_use]
    pub(crate) fn is_well_formed(&self) -> bool {
        session_is_well_formed(&self.id, &self.cwd, self.home.as_deref())
            && self.launch.as_ref().is_none_or(launch_is_well_formed)
    }
}

/// **The one rule a session's three facts are held to**, wherever they come from (review N5): the
/// wire's [`Heard`] and the saved record [`revived`] reads alike — a UUID-shaped id
/// ([`bt_persist::resume_id_is_well_formed`]) and folders [`folder_is_well_formed`] passes.
#[must_use]
pub(crate) fn session_is_well_formed(id: &str, cwd: &str, home: Option<&str>) -> bool {
    bt_persist::resume_id_is_well_formed(id)
        && folder_is_well_formed(cwd)
        && home.is_none_or(folder_is_well_formed)
}

/// An absolute folder of a bounded length with no control, format or separator character in it.
#[must_use]
pub(crate) fn folder_is_well_formed(folder: &str) -> bool {
    !folder.is_empty()
        && folder.chars().count() <= MAX_FOLDER_CHARS
        && !folder.chars().any(|character| {
            character.is_control()
                || crate::is_format_or_bidi_control(character)
                || matches!(character, '\u{2028}' | '\u{2029}')
        })
        && folder_is_absolute(folder)
}

/// Absolute on either platform's spelling — a drive or UNC path, or a POSIX root — because the
/// window that reads the folder may be checking a path a hook on the same machine wrote, and the
/// check must not depend on which build is doing it.
fn folder_is_absolute(folder: &str) -> bool {
    let bytes = folder.as_bytes();
    folder.starts_with('/')
        || folder.starts_with("\\\\")
        || (bytes.len() >= 3
            && bytes[0].is_ascii_alphabetic()
            && bytes[1] == b':'
            && matches!(bytes[2], b'\\' | b'/'))
}

/// **What the pane's own program is, for the question "whose hook is this"** — asked by the turn
/// account ([`crate::agent_turns::TurnAccount::hear_turn_step`]); the registry asks its own
/// ([`bt_workbench::session::ChildProgram`]), sampled when the child was reserved.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Child<'a> {
    /// The pane's program is this vendor's CLI.
    Agent(&'a Vendor),
    /// The pane's program is a shell (or anything else), and these are the commands it marked.
    Shell(&'a [CommandMark]),
}

/// **The child the registry says a pane's program is**, for the turn account: a resume is its
/// vendor's agent by its record whatever its program is called (T-AGENT-RESUME-ON-MACOS: on a Mac
/// the program is the shell that `exec`ed it), which the registry settled when the child was
/// reserved; a shell is asked with the commands it marked.
#[must_use]
pub(crate) fn child_as_registered<'a>(
    program: &bt_workbench::session::ChildProgram,
    marks: &'a [CommandMark],
) -> Child<'a> {
    match program {
        bt_workbench::session::ChildProgram::Agent { vendor: family } => {
            vendor(family).map_or(Child::Shell(marks), Child::Agent)
        }
        bt_workbench::session::ChildProgram::Shell => Child::Shell(marks),
    }
}

/// **What a child's program is, for the registry** (C1; the session-identity note's §2.1): the
/// vendor whose CLI `program` is, or a shell. Sampled once, when the child is reserved; a resume's
/// vendor is the registry's own reading of its seed.
#[must_use]
pub(crate) fn child_program(program: &Path) -> bt_workbench::session::ChildProgram {
    VENDORS.iter().find(|vendor| vendor.runs(program)).map_or(
        bt_workbench::session::ChildProgram::Shell,
        |vendor| bt_workbench::session::ChildProgram::Agent {
            vendor: vendor.family.to_owned(),
        },
    )
}

/// **The record a session file keeps, as the registry keeps it** (the note's §2.7): the same five
/// facts, in the registry's own types — `bt-workbench` depends on no workspace crate.
#[must_use]
pub(crate) fn registry_record(record: &AgentRecordV1) -> bt_workbench::session::AgentRecord {
    bt_workbench::session::AgentRecord {
        vendor: record.vendor.clone(),
        resume_id: record.resume_id.clone(),
        cwd: record.cwd.clone(),
        home: record.home.clone(),
        launch: record.launch.as_deref().map(registry_launch),
    }
}

/// **The record the registry composed, as the layout writes it** — [`registry_record`]'s other
/// direction.
#[must_use]
pub(crate) fn persisted_record(record: bt_workbench::session::AgentRecord) -> AgentRecordV1 {
    AgentRecordV1 {
        vendor: record.vendor,
        resume_id: record.resume_id,
        cwd: record.cwd,
        home: record.home,
        launch: record.launch.map(|launch| {
            Box::new(AgentLaunchV1 {
                args: launch.args,
                dropped: launch.dropped,
                unread: launch.unread,
            })
        }),
    }
}

fn registry_launch(launch: &AgentLaunchV1) -> bt_workbench::session::AgentLaunch {
    bt_workbench::session::AgentLaunch {
        args: launch.args.clone(),
        dropped: launch.dropped.clone(),
        unread: launch.unread,
    }
}

/// **The resume a child is reserved as** (the note's §2.7, "started"): the record it resumes and
/// the shell profile its end hands back.
#[must_use]
pub(crate) fn resume_as_seed(resume: &Resume) -> bt_workbench::session::ResumeSeed {
    bt_workbench::session::ResumeSeed {
        record: registry_record(&resume.record),
        hand_back: resume.hand_back.clone(),
    }
}

/// **One attention line, as the registry hears it** (C1; the note's §2.6): the vendor family that
/// sent it, what it says about its conversation — read off the session step the line's row
/// declares (`session`, [`crate::attention_wire::asks_of`]) and the session it names, when that
/// is one this build could have sent ([`Heard::is_well_formed`]) — the shell command it ran in
/// and when it was sent. A family this build cannot resume says nothing about a conversation.
#[must_use]
pub(crate) fn hook_line(
    message: &crate::attention_wire::Message,
    session: Option<attention_map::SessionStep>,
) -> bt_workbench::session::HookLine {
    use bt_workbench::session::LineSays;
    let named: Option<bt_workbench::session::NamedSession> = message
        .resume
        .as_ref()
        .filter(|heard| heard.is_well_formed())
        .map(|heard| bt_workbench::session::NamedSession {
            id: heard.id.clone(),
            cwd: heard.cwd.clone(),
            home: heard.home.clone(),
            launch: heard.launch.as_ref().map(registry_launch),
        });
    // **The conversation the line names, whatever it says** (A4; the note's §2.9): a run's wait is
    // its own only when the line naming one names one of the run's, so a foreign agent's end
    // cannot reach it — whether that end said how it ended or not.
    let conversation = match (&message.ended, &named) {
        (Some(ended), _) => Some(ended.id.clone()),
        (None, Some(named)) => Some(named.id.clone()),
        (None, None) => None,
    };
    let says = if vendor(&message.family).is_none() {
        LineSays::Other
    } else {
        match (session, named) {
            (Some(attention_map::SessionStep::Ended(how)), _) => {
                message
                    .ended
                    .as_ref()
                    .map_or(LineSays::Other, |ended| LineSays::Ended {
                        how: conversation_end(how),
                        id: ended.id.clone(),
                    })
            }
            (Some(attention_map::SessionStep::EndedUnsaid), _) => LineSays::EndedUnsaid,
            (Some(attention_map::SessionStep::Started), Some(named)) => LineSays::Started(named),
            (None, Some(named)) => LineSays::Turn(named),
            (_, None) => LineSays::Other,
        }
    };
    bt_workbench::session::HookLine {
        vendor: message.family.clone(),
        says,
        command: message.command,
        sent: message
            .sent
            .map(bt_workbench::session::SendStamp::from_ticks),
        conversation,
    }
}

/// The registry's word for how a person ended a conversation.
fn conversation_end(how: SessionEnded) -> bt_workbench::session::ConversationEnd {
    match how {
        SessionEnded::Left => bt_workbench::session::ConversationEnd::Left,
        SessionEnded::Moved => bt_workbench::session::ConversationEnd::Moved,
    }
}

/// **The command marks a shell has written, as the registry reads them** (the note's §2.6, adapter
/// 8): each mark's id, the number Folio's shell integration gave it, and whether it ran and
/// finished.
#[must_use]
pub(crate) fn observed_marks(marks: &[CommandMark]) -> Vec<bt_workbench::session::ObservedMark> {
    marks
        .iter()
        .map(|mark| bt_workbench::session::ObservedMark {
            mark: mark.id.0,
            number: mark.shell_number,
            executed: mark.executed.is_some(),
            finished: mark.finished.is_some(),
        })
        .collect()
}

/// The one line a pane says when its agent's session did not come back.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct CouldNotResume {
    pub(crate) title: &'static str,
    pub(crate) id: String,
}

impl CouldNotResume {
    /// The line's text in the window's language.
    #[must_use]
    pub(crate) fn text(&self) -> String {
        crate::i18n::could_not_resume_text(self.title, short_id(&self.id))
    }

    /// **The line for a resume the registry says never ran**: the vendor's title, from this
    /// build's tables (empty for a vendor it does not know), and the session's id.
    #[must_use]
    pub(crate) fn of(not_resumed: bt_workbench::session::NotResumed) -> Self {
        Self {
            title: vendor(&not_resumed.vendor).map_or("", |vendor| vendor.title),
            id: not_resumed.id,
        }
    }
}

/// The first eight characters of an id — enough to tell two sessions apart in one line.
#[must_use]
pub(crate) fn short_id(id: &str) -> &str {
    id.get(..8).unwrap_or(id)
}

/// The marked command the shell is running now: its last mark, executed and not finished.
pub(crate) fn running_command(marks: &[CommandMark]) -> Option<CommandMarkId> {
    marks
        .last()
        .filter(|mark| mark.executed.is_some() && mark.finished.is_none())
        .map(|mark| mark.id)
}

/// **Whether the marked command `command` may still be running**: the shell has marked no newer
/// command (mark ids are monotonic and never reused), and its own mark, if the session still holds
/// it, is not finished. A mark the session no longer holds — retired by Clear scrollback, an
/// `ED 3`, the scrollback quota or a reflow that could not reseat it — says nothing about the
/// command it stood for.
pub(crate) fn command_goes_on(command: CommandMarkId, marks: &[CommandMark]) -> bool {
    !marks.iter().any(|mark| mark.id > command)
        && marks
            .iter()
            .find(|mark| mark.id == command)
            .is_none_or(|mark| mark.finished.is_none())
}

/// **A resume a restored pane's seed carries**: the record, and the shell profile to hand back
/// when the pane was a shell.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Resume {
    pub(crate) record: AgentRecordV1,
    pub(crate) hand_back: Option<String>,
}

/// **What a seed says about an agent** (`crate::LeafSeed::agent`).
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) enum SeedAgent {
    #[default]
    None,
    /// Born as the vendor's resume ([`revived`]).
    Resume(Resume),
    /// A shell handed back after a resume that did not come back, saying so in its first line.
    CouldNotResume(CouldNotResume),
}

/// **Whether this run resumes agents at all, and by which road**: the Agents page's switch, on a
/// platform this build resumes on (Windows since 0.4.9, macOS since T-AGENT-RESUME-ON-MACOS), and
/// that platform's [`Road`].
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Restore {
    pub(crate) switch: bool,
    pub(crate) platform: HostPlatform,
}

impl Restore {
    /// No resume: what every revive that is not a launch's or the card's asks for — today only the
    /// tests' `revive_plan`, every product revive being one of those two.
    #[cfg(test)]
    #[must_use]
    pub(crate) fn off() -> Self {
        Self {
            switch: false,
            platform: bt_platform::host_platform(),
        }
    }

    /// This process's answer: `settings.json`'s `resume_agents` on this platform.
    #[must_use]
    pub(crate) fn of_this_run(settings: &bt_persist::SettingsV1) -> Self {
        Self {
            switch: settings.resume_agents,
            platform: bt_platform::host_platform(),
        }
    }

    fn resumes(self) -> bool {
        self.switch && crate::first_run::Capability::AgentResume.on(self.platform)
    }
}

/// **Which program a resume is started as** (T-AGENT-RESUME-ON-MACOS, 0.4.10 plan row 15): a
/// value of the platform, so a test on either machine asks what the other does.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Road {
    /// The vendor's own program, through its shipped profile ([`Vendor::profile`]), with the
    /// resume's arguments in place of the profile's. A child on Windows is given the account's
    /// fresh logon environment, so the `PATH` it is found on and runs with is the person's.
    VendorProgram,
    /// The pane's own shell, as its profile starts it, told to run [`Vendor::shell_command`] as
    /// an interactive shell ([`crate::profiles::CommandFlags`]). Off Windows a child inherits
    /// Folio's own environment (launchd's bare system `PATH` for an app opened from Finder), and
    /// the `PATH` an agent was typed under is the one the person's login and rc files build, so
    /// the shell that reads them is what starts it.
    ThroughTheShell,
}

impl Road {
    /// The road `platform` resumes by.
    #[must_use]
    pub(crate) const fn on(platform: HostPlatform) -> Self {
        match platform {
            HostPlatform::Windows => Self::VendorProgram,
            HostPlatform::MacOs | HostPlatform::OtherUnix => Self::ThroughTheShell,
        }
    }
}

/// **A saved pane's profile, folder and agent, as its seed is to carry them**: `(profile, folder,
/// agent)`. A well-formed record of a vendor this build resumes, while `restore` resumes, makes
/// the pane its vendor's resume in the recorded folder, handing back `profile` when that was a
/// shell; anything else leaves the pane as it was saved.
///
/// **The vendor is the record's, and the program is the road's** ([`Road::on`]): a pane whose own
/// profile starts the vendor keeps it on either road; a shell pane is born as the vendor's profile
/// on Windows, and as that same shell on a Mac, which `exec`s the vendor's resume.
#[must_use]
pub(crate) fn revived(
    profile: String,
    folder: Option<PathBuf>,
    record: Option<&AgentRecordV1>,
    restore: Restore,
) -> (String, Option<PathBuf>, SeedAgent) {
    let Some((record, vendor)): Option<(&AgentRecordV1, &'static Vendor)> = record
        .filter(|_| restore.resumes())
        .filter(|record| {
            record.is_well_formed()
                && session_is_well_formed(&record.resume_id, &record.cwd, record.home.as_deref())
        })
        .and_then(|record| vendor(&record.vendor).map(|vendor| (record, vendor)))
    else {
        return (profile, folder, SeedAgent::None);
    };
    let (started, hand_back) = if vendor.is_started_by(&profile) {
        (profile, None)
    } else {
        match Road::on(restore.platform) {
            Road::VendorProgram => (vendor.profile.to_owned(), Some(profile)),
            Road::ThroughTheShell => (profile.clone(), Some(profile)),
        }
    };
    (
        started,
        Some(PathBuf::from(&record.cwd)),
        SeedAgent::Resume(Resume {
            record: record.clone(),
            hand_back,
        }),
    )
}

/// The profile a hand-back's shell is started as: the pane's own, or the default when the pane's
/// own profile was the agent's.
#[must_use]
pub(crate) fn hand_back_profile(profile: Option<String>) -> String {
    profile.unwrap_or_else(|| profiles::DEFAULT_IDENTITY.to_owned())
}
