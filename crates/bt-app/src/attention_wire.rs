//! **What crosses the endpoint, and what a pane is called on the other side of it.**
//!
//! `bt_platform::attention_pipe` owns the kernel object and knows nothing about grammar; this
//! module owns the grammar and knows nothing about the kernel. The split is deliberate — the unsafe
//! boundary should not have to be reopened to change a field name.
//!
//! # A capability, not an address
//!
//! `docs/plans/attention/plan.md` §10.6's first clause is that `FOLIO_PANE` is **diagnostic** and
//! routes nothing. That is kept literally: the variable exists, it says `<window>.<tab>.<seat>`,
//! it is what a user reads in `env` to see which pane they are in — and **it is not in the
//! message**. What is in the message is [`CAPABILITY_VARIABLE`]'s value: 128 unguessable bits
//! minted when the pane's child was reserved, held only in the session registry
//! (`bt_workbench::session`, C1), and refused the instant that child is superseded or its session
//! ends.
//!
//! The difference is the whole of red line 13. Coordinates can be *guessed*, incremented, and
//! walked: a caller holding `1.2.0` can try `1.2.1`. A capability cannot be walked, so a hook that
//! inherited one pane's environment can raise a hand for **that** pane and has no way to name
//! another — not because it is refused, but because it cannot say the words.
//!
//! # The payload never crosses
//!
//! `folio attention <family>:<event> --json <payload>` takes the hook's own payload, and the only
//! things it ever sends onward are the **two fields the mapping table declared**: the identifier a
//! row names an `IdSource` for — today no row does — and the sentence a turn ended on, where a row
//! names a [`Words`](crate::attention_map::Words) source. Both are bounded and checked; everything
//! else in a payload stays in the hook process and dies with it. That is not an optimisation: a
//! channel that carried payloads would be a channel worth attacking.
//!
//! **And a third, since 0.4.9 plan row 195**: the session a turn ended in, where a turn-end row
//! names a [`Resume`](crate::attention_map::Resume) source — the vendor's session id, the folder it
//! is filed under, and the vendor's configuration folder when the hook's own environment set one.
//! The same rule holds: named fields only, checked at both ends
//! ([`crate::agent_resume::Heard::is_well_formed`]); a line whose `resume` is anything else is a
//! line from something that is not `folio attention`, and is dropped whole.
//!
//! **And beside it, since 0.4.10 plan row 74, how that session's agent was started**: `launch`,
//! the words of the agent's own command line its vendor's table carries and the names of the
//! flags it does not (`{"args": […], "dropped": […]}`), or `{"unread": true}` when the hook could
//! not read it. The verb reads it from its own parent process — the agent that ran the hook —
//! and only on a line that carries a `resume`. A key of its own rather than one inside `resume`,
//! whose keys are closed: a window older than this build reads past a key it does not know and
//! still records the session, where a fourth key inside `resume` would make it drop the line.
//! The same rules hold — named fields, checked at both ends, the whole line within the endpoint's
//! frame — and a launch that would not fit is sent as unread.
//!
//! The words are the wider of the two doors and are worth stating exactly. What crosses is at most
//! eighty-one characters of prose with no control character in it, produced by
//! [`crate::attention_words`] from a source a row declared, and the far end refuses a line whose
//! `text` is anything else. What it is *for* is the whole of §11.7's wording clause: a program that
//! wrote a sentence has said this better than anything composed from a pane name. What it is not is
//! a general text channel — a family with nothing declared cannot put a byte through it.
//!
//! # Failure is silent, and counted
//!
//! There is no reply channel — the endpoint's pipe is inbound-only — so a malformed line cannot be
//! answered. It is dropped and counted. The counters are the only evidence such a line arrived, and
//! `BT_ATTENTION_TRACE` is where a line that *was* understood leaves its mark.

use std::{
    sync::{Mutex, OnceLock, PoisonError},
    time::Duration,
};

use bt_platform::attention_pipe::AttentionPipe;

use crate::attention::{Event, IdSource, wait_key_is_well_formed};
use crate::attention_map::{self, TURN_END};

/// **Diagnostic only.** `<window>.<tab>.<seat>`, so a person in a pane can see which one they are
/// in; nothing reads it back.
///
/// It is deliberately the *stale-able* one. A pane torn out to another window, moved between
/// seats or merged has a different address afterwards, and a channel that routed by this would
/// route to whatever now sits at the old coordinates. The plan says so in as many words, and the
/// way to make sure a rule like that is kept is to make the thing it forbids impossible rather than
/// discouraged — which is why the message below has no field this could go in.
pub(crate) const PANE_VARIABLE: &str = "FOLIO_PANE";

/// The endpoint's name, for a child that wants to speak to its window.
pub(crate) const ENDPOINT_VARIABLE: &str = "FOLIO_ATTENTION_PIPE";

/// **The capability.** One child of one pane's session, 128 bits, minted by the registry when the
/// child is reserved and refused once it is no longer the session's reserved or current child.
pub(crate) const CAPABILITY_VARIABLE: &str = "FOLIO_ATTENTION";

/// **The number of the shell command a process was started by** (C1; the session-identity note's
/// §2.6). Folio's shell integration sets it before each command it runs, and writes the same
/// number on that command's `OSC 133;C` mark; an agent the command starts inherits it, and so do
/// that agent's hooks, which send it on the line. Folio itself never says it to a child: every
/// spawn takes it off (`child_pane_environment`), so a child's number is only ever its own
/// shell's.
pub(crate) const COMMAND_VARIABLE: &str = "FOLIO_COMMAND";

/// How many lines may wait for the window thread before the oldest are dropped.
///
/// A bound rather than a growing queue: the only way to reach it is a window thread that has
/// stopped answering, and in that situation an unbounded queue turns one stuck frame into memory
/// growth. Dropping the **oldest** because the newest is the one that is actually happening.
const INBOX_BOUND: usize = 256;

/// One arrival, in the words it crosses the pipe in.
///
/// Seven fields and four of them are usually absent. `family` and `event` together name a row of
/// the mapping table; `capability` names the pane; `id` is present only when that row declared a
/// field path, which today no row does; `text` is present only when a turn-end row declared where
/// its words live **and** they were there to be found; `resume` only when a turn-end row declared
/// where its session is named and the payload named a well-formed one; `another_client` only when
/// a turn-end row declared the interactive client and the payload named another.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Message {
    pub capability: String,
    pub family: String,
    pub event: String,
    pub id: Option<String>,
    /// **The sentence the turn ended on**, already cleaned and bounded by
    /// [`crate::attention_words`]. `None` is the ordinary answer and costs the reader only the
    /// wording the toast had before this field existed.
    pub text: Option<String>,
    /// **The session the turn ended in** (row 195), already checked. `None` for every row that
    /// declares no [`Resume`](crate::attention_map::Resume) source and for a payload that named
    /// none this build could resume. Its `launch` (row 74) crosses as the line's own `launch` key.
    pub resume: Option<crate::agent_resume::Heard>,
    /// **The turn was another client's** (0.4.10 plan row 75, review N1): a turn-end row declares
    /// the vendor's interactive client (`only_client`) and the payload names another, or none —
    /// codex's `notify` from a `codex exec` an agent in the pane started. Decided in the verb, the
    /// only process that holds the payload, by the check [`heard`] makes for the session
    /// ([`ran_in_the_interactive_client`]), and crossing as `"another_client": true`. Such a turn
    /// end is no step of the pane's agent's turns ([`asks_of`]).
    pub another_client: bool,
    /// **The session that ended, and whose act its end was** (0.4.11 plan row 19): on a session
    /// end whose payload named a well-formed session ([`attention_map::Edge::End`]), crossing as
    /// `"ended": {"how": "left"|"moved", "id": …}`. `how` is there only for a reason its row
    /// declares; an end for any other reason, or for none, still names its session (`"ended":
    /// {"id": …}`), so a foreign agent's end is never taken for the pane's run's (A4; the
    /// session-identity note's §2.9). `None` for every other line.
    pub ended: Option<EndedSession>,
    /// **The shell command the call ran in** (C1; the session-identity note's §2.6): the number
    /// the pane's shell integration exported to that command as [`COMMAND_VARIABLE`], which the
    /// agent the command started and the agent's hooks inherited. The window places the line in
    /// the command whose `C` mark carries the same number, whatever order this pipe and the
    /// terminal's stream arrive in. `None` from a call no Folio shell numbered — an agent started
    /// as the pane's own program, cmd, a shell without the integration — and from a verb of a build
    /// before A3c.
    pub command: Option<u64>,
    /// **When the call sent the line**, on the machine's one tick count
    /// ([`bt_platform::system_ticks::system_ticks`]), read as the last thing before the send.
    /// The window orders one command's lines by it, since two hooks of one command are two
    /// processes whose lines can reach the endpoint in either order. `None` from a verb of a build before A3c, and where
    /// the machine answered no reading; such a line is one the window cannot order.
    pub sent: Option<u64>,
}

/// **One session's end, as the verb read it** ([`Message::ended`]).
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct EndedSession {
    /// Whose act the end was, when the payload gave a reason its row declares; `None` for an end
    /// nothing says a person chose, which ends no run ([`attention_map::SessionStep::EndedUnsaid`]).
    pub how: Option<attention_map::SessionEnded>,
    /// The session that ended: the vendor's id, UUID-shaped
    /// ([`bt_persist::resume_id_is_well_formed`]), so a pane clears only the record it names.
    pub id: String,
}

/// The wire's version, and the reason for it: a `folio.exe` on `PATH` may be a different build from
/// the one that spawned the shell — a user upgrading Folio while a long-lived agent is running is
/// the ordinary way that happens. A line from a version this build does not know is dropped rather
/// than half-understood.
const WIRE_VERSION: u64 = 1;

impl Message {
    /// The line this message crosses as.
    #[must_use]
    pub(crate) fn encode(&self) -> String {
        let mut value = serde_json::Map::new();
        value.insert("v".to_owned(), WIRE_VERSION.into());
        value.insert("cap".to_owned(), self.capability.clone().into());
        value.insert("family".to_owned(), self.family.clone().into());
        value.insert("event".to_owned(), self.event.clone().into());
        if let Some(id) = &self.id {
            value.insert("id".to_owned(), id.clone().into());
        }
        if let Some(text) = &self.text {
            value.insert("text".to_owned(), text.clone().into());
        }
        if let Some(resume) = &self.resume {
            let mut session = serde_json::Map::new();
            session.insert("id".to_owned(), resume.id.clone().into());
            session.insert("cwd".to_owned(), resume.cwd.clone().into());
            if let Some(home) = &resume.home {
                session.insert("home".to_owned(), home.clone().into());
            }
            value.insert("resume".to_owned(), serde_json::Value::Object(session));
            if let Some(launch) = &resume.launch {
                value.insert("launch".to_owned(), launch_value(launch));
            }
        }
        if self.another_client {
            value.insert("another_client".to_owned(), true.into());
        }
        if let Some(ended) = &self.ended {
            let mut session = serde_json::Map::new();
            if let Some(how) = ended.how {
                session.insert("how".to_owned(), how.word().into());
            }
            session.insert("id".to_owned(), ended.id.clone().into());
            value.insert("ended".to_owned(), serde_json::Value::Object(session));
        }
        if let Some(command) = self.command {
            value.insert("command".to_owned(), command.into());
        }
        if let Some(sent) = self.sent {
            value.insert("sent".to_owned(), sent.into());
        }
        serde_json::Value::Object(value).to_string()
    }

    /// One line, read back — or `None`, which is the answer to every kind of nonsense.
    ///
    /// Deliberately total and deliberately unforgiving. There is no partial success here: a line
    /// that is not exactly one JSON object with a version this build knows and three non-empty
    /// strings is not a request that arrived slightly wrong, it is a line from something that is
    /// not `folio attention`.
    #[must_use]
    pub(crate) fn decode(line: &str) -> Option<Self> {
        let value: serde_json::Value = serde_json::from_str(line.trim()).ok()?;
        let object = value.as_object()?;
        if object.get("v")?.as_u64()? != WIRE_VERSION {
            return None;
        }
        let text = |key: &str| -> Option<String> {
            let text = object.get(key)?.as_str()?;
            (!text.is_empty() && text.len() <= 128).then(|| text.to_owned())
        };
        let id = match object.get("id") {
            None => None,
            Some(value) => {
                let id = value.as_str()?;
                // The same bound the association key has, checked on the way in as well as on the
                // way out: this end has no reason to trust that the far end applied it.
                if !wait_key_is_well_formed(id) {
                    return None;
                }
                Some(id.to_owned())
            }
        };
        let words = match object.get("text") {
            None => None,
            Some(value) => {
                let words = value.as_str()?;
                // The same bound and the same shape the verb minted it to, checked again here for
                // `id`'s reason: this end has no cause to trust that the far end applied either.
                if !words_are_quotable(words) {
                    return None;
                }
                Some(words.to_owned())
            }
        };
        let launch = match object.get("launch") {
            None => None,
            Some(value) => Some(launch_of_value(value)?),
        };
        let resume = match object.get("resume") {
            // A launch is a session's; one with no session is no line `folio attention` sends.
            None if launch.is_some() => return None,
            None => None,
            Some(value) => {
                let session = value.as_object()?;
                let field = |key: &str| -> Option<Option<String>> {
                    match session.get(key) {
                        None => Some(None),
                        Some(value) => value.as_str().map(|text| Some(text.to_owned())),
                    }
                };
                let heard = crate::agent_resume::Heard {
                    id: field("id")??,
                    cwd: field("cwd")??,
                    home: field("home")?,
                    launch,
                };
                // **Checked again here**, for `id`'s reason: this end has no cause to trust that
                // the far end applied the shape, and the id is handed to a vendor's command line.
                if !heard.is_well_formed()
                    || !session
                        .keys()
                        .all(|key| matches!(key.as_str(), "id" | "cwd" | "home"))
                {
                    return None;
                }
                Some(heard)
            }
        };
        // Absent from every line but a turn end another client ran, and from a verb of a build
        // before row 75's review, which is read as it always was.
        let another_client = match object.get("another_client") {
            None => false,
            Some(value) => value.as_bool()?,
        };
        // Absent from every line but a session end a person chose (row 19), and from a verb of a
        // build before it. Checked here for `resume`'s reason: the id decides which record a pane
        // clears.
        let ended = match object.get("ended") {
            None => None,
            Some(value) => {
                let session = value.as_object()?;
                if !session
                    .keys()
                    .all(|key| matches!(key.as_str(), "how" | "id"))
                {
                    return None;
                }
                let id = session.get("id")?.as_str()?;
                if !bt_persist::resume_id_is_well_formed(id) {
                    return None;
                }
                let how = match session.get("how") {
                    None => None,
                    Some(how) => Some(attention_map::SessionEnded::of_word(how.as_str()?)?),
                };
                Some(EndedSession {
                    how,
                    id: id.to_owned(),
                })
            }
        };
        // Absent from a line no Folio shell numbered and from a verb of a build before A3c. A
        // command is numbered from 1 ([`command_number`]); anything else is no line the verb sends.
        let command = match object.get("command") {
            None => None,
            Some(value) => Some(value.as_u64().filter(|number| *number != 0)?),
        };
        let sent = match object.get("sent") {
            None => None,
            Some(value) => Some(value.as_u64()?),
        };
        Some(Self {
            capability: text("cap")?,
            family: text("family")?,
            event: text("event")?,
            id,
            text: words,
            resume,
            another_client,
            ended,
            command,
            sent,
        })
    }
}

/// **A launch as it crosses**: its record's own shape (`bt_persist::AgentLaunchV1`), each key
/// absent when empty.
fn launch_value(launch: &bt_persist::AgentLaunchV1) -> serde_json::Value {
    let mut value = serde_json::Map::new();
    let words = |words: &[String]| {
        serde_json::Value::Array(words.iter().cloned().map(serde_json::Value::from).collect())
    };
    if !launch.args.is_empty() {
        value.insert("args".to_owned(), words(&launch.args));
    }
    if !launch.dropped.is_empty() {
        value.insert("dropped".to_owned(), words(&launch.dropped));
    }
    if launch.unread {
        value.insert("unread".to_owned(), true.into());
    }
    serde_json::Value::Object(value)
}

/// **A launch read back** — or `None` for anything [`launch_value`] could not have written: a
/// key beyond the three, a word that is not a string, a launch
/// [`crate::agent_resume::launch_is_well_formed`] refuses. Checked here for the resume's own
/// reason: these words are handed to a vendor's command line.
fn launch_of_value(value: &serde_json::Value) -> Option<bt_persist::AgentLaunchV1> {
    let object = value.as_object()?;
    if !object
        .keys()
        .all(|key| matches!(key.as_str(), "args" | "dropped" | "unread"))
    {
        return None;
    }
    let words = |key: &str| -> Option<Vec<String>> {
        match object.get(key) {
            None => Some(Vec::new()),
            Some(value) => value
                .as_array()?
                .iter()
                .map(|word| word.as_str().map(str::to_owned))
                .collect(),
        }
    };
    let launch = bt_persist::AgentLaunchV1 {
        args: words("args")?,
        dropped: words("dropped")?,
        unread: match object.get("unread") {
            None => false,
            Some(value) => value.as_bool()?,
        },
    };
    crate::agent_resume::launch_is_well_formed(&launch).then_some(launch)
}

/// A process this one descends from, by its pid and start instant.
type AncestorProcess = bt_platform::install_flip::Running;

/// **The command line of the agent that ran this hook** (row 74; review N1): this process's
/// parent's, which is the agent for Claude Code's exec-form hook and for codex's `notify` program
/// — or, when that parent is the shell codex runs Folio's own `Stop` entry through
/// ([`crate::attention_codex::hook_shell_runs`], on `platform`) and the entry names this very
/// program, that shell's parent: **one generation up, and no further**, because on Windows no
/// shell `exec`s what it runs. Any other parent is answered as it is, and the vendor's table reads
/// a shell, a wrapper or anybody else's program as a launch not read. `None` when the parent was
/// not read, or the shell's parent was not.
///
/// Pure but for its doors, so a test hands it any line: `parent` is this process's parent as the
/// door read it, `is_this_program` says whether a path names the running program, and
/// `parent_line_of` reads the parent of a process this one descends from
/// ([`bt_platform::process_folder::arguments_of_parent_of`], whose pid and start checks hold the
/// shell and its parent alike).
#[must_use]
pub(crate) fn agent_line(
    family: &str,
    parent: Option<bt_platform::process_folder::AncestorLine>,
    platform: bt_platform::HostPlatform,
    is_this_program: impl FnOnce(&std::path::Path) -> bool,
    parent_line_of: impl FnOnce(AncestorProcess) -> Option<Vec<std::ffi::OsString>>,
) -> Option<Vec<std::ffi::OsString>> {
    let parent = parent?;
    let through_our_hook = family == attention_map::CODEX
        && parent
            .words
            .iter()
            .map(|word| word.to_str().map(str::to_owned))
            .collect::<Option<Vec<String>>>()
            .and_then(|words| crate::attention_codex::hook_shell_runs(&words, platform))
            .is_some_and(|path| is_this_program(path.as_path()));
    if through_our_hook {
        parent_line_of(parent.process)
    } else {
        Some(parent.words)
    }
}

/// **The line with its agent's launch** (row 74): what `parent_line` — the agent's command line
/// ([`agent_line`]), asked only for a line that names a session — says about how the agent was
/// started, by `vendor`'s table ([`crate::agent_resume::Vendor::launch_of`]).
///
/// Pure but for `parent_line`, so a test hands it any command line, or none. A run that answers and
/// exits (`claude -p`) names no session, so its line goes without its `resume`. A command line that
/// was not there, or not in a shape the table names, is an unread launch; so is one whose line would
/// not fit the endpoint's frame ([`bt_platform::attention_pipe::MAX_MESSAGE_BYTES`]) — the
/// session still crosses, and the resumed pane says it came back without its launch arguments.
#[must_use]
pub(crate) fn with_launch(
    mut message: Message,
    vendor: &crate::agent_resume::Vendor,
    parent_line: impl FnOnce() -> Option<Vec<std::ffi::OsString>>,
) -> Message {
    let Some(resume) = message.resume.as_mut() else {
        return message;
    };
    let launch = match parent_line().map(|argv| vendor.launch_of(&argv)) {
        Some(crate::agent_resume::LaunchRead::Headless) => {
            message.resume = None;
            return message;
        }
        Some(crate::agent_resume::LaunchRead::Read(launch))
            if crate::agent_resume::launch_is_well_formed(&launch) =>
        {
            launch
        }
        Some(_) | None => bt_persist::AgentLaunchV1::unread(),
    };
    resume.launch = Some(launch);
    if message.encode().len() > bt_platform::attention_pipe::MAX_MESSAGE_BYTES
        && let Some(resume) = message.resume.as_mut()
    {
        resume.launch = Some(bt_persist::AgentLaunchV1::unread());
    }
    message
}

/// The most characters a quoted sentence may cross as: [`crate::attention_words::LIMIT`] of
/// somebody's own words plus the one mark this build adds when it shortens them.
const MAX_QUOTED_CHARACTERS: usize = crate::attention_words::LIMIT + 1;

/// **Whether a `text` field is a sentence this build could have written.**
///
/// Three clauses and each is a different attack surface. Non-empty, because an empty quotation
/// would raise a toast with a blank body — worse than the wording it replaced. Bounded in
/// *characters*, matching the bound the verb cut it to, so a sentence in Chinese is allowed the
/// same eighty words as one in English rather than a quarter of them. And nothing in it that moves
/// text about rather than being text — see [`is_unquotable`].
#[must_use]
pub(crate) fn words_are_quotable(words: &str) -> bool {
    !words.is_empty()
        && words.chars().count() <= MAX_QUOTED_CHARACTERS
        && !words.chars().any(is_unquotable)
}

/// **A character that has no business in a desktop notification's body** (R2-21).
///
/// Three categories, and the second and third were missing. `char::is_control` is Unicode's `Cc`
/// alone — a newline, a `\r`, an escape byte — which is the half about a *line* of somebody else's
/// making inside a card Folio put up.
///
/// The other half is about what a reader is made to *believe*, and it is `crate::
/// is_format_or_bidi_control`'s subject one surface along: `Cf` includes `U+202E`, which reverses
/// the run after it, and `U+200B`, `U+00AD` and `U+FEFF`, which draw as nothing at all — so a
/// notification carrying Folio's own name can be made to read as a sentence nobody wrote. A toast
/// is exactly the surface that matters for: it wears this product's identity, it appears over
/// whatever the reader is doing, and there is nothing beside it to compare against.
///
/// `U+2028` and `U+2029` are the third, and they are neither of the first two: Unicode's `Zl` and
/// `Zp` are separators rather than controls, `char::is_control` says nothing about them, and the
/// notification renderer breaks a line on both. A program that could not put a `\n` in a toast
/// could put one of these there instead.
#[must_use]
fn is_unquotable(character: char) -> bool {
    character.is_control()
        || crate::is_format_or_bidi_control(character)
        || matches!(character, '\u{2028}' | '\u{2029}')
}

/// **The one place a `<family>:<event>` is split**, so the two ends cannot come to disagree.
///
/// The qualified spelling is what makes a family cost data alone: the hook's command line carries
/// its own family name, so this build never has to work out which upstream a bare `Stop` came from
/// — a question that has no answer, since two families spell two different events the same way.
#[must_use]
pub(crate) fn split_event(qualified: &str) -> Option<(&str, &str)> {
    let (family, event) = qualified.split_once(':')?;
    (!family.is_empty() && !event.is_empty()).then_some((family, event))
}

/// What one understood message asks of a pane — **on each of two lanes, independently.**
///
/// Not one answer or the other, and that is the correction the shipped tables force: `Stop` is a
/// boundary that ends every wait this pane was holding **and** the announcement that a turn is
/// over. Those are two different sentences about the same instant, they go to two different places,
/// and a lookup that returned the first and stopped would silently drop the second on the one
/// family the block was written for.
///
/// Both being `None` is not an error. It is a hook this build has no mapping for — which is what an
/// unrecognised upstream event ought to be, and the reason the endpoint answers nobody: there is
/// nothing to say back that would help.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) struct Asks {
    /// The queue lane: an arrival for the ledger.
    pub ledger: Option<Event>,
    /// The event lane: a turn ended, and this is who said so.
    pub turn_end: Option<crate::attention::Via>,
    /// **What the arrival says about the pane's turn** (0.4.10 plan row 75): ended, begun, or
    /// heard from inside one — [`attention_map::turn_step`], read off the same tables as the two
    /// lanes above. It is what an agent pane's blue dot is read from ([`crate::agent_turns`]).
    pub turn: Option<attention_map::TurnStep>,
    /// **What the arrival says about the agent's session** (0.4.11 plan row 19): begun, or ended
    /// and by whom — [`attention_map::SESSION_EDGES`] and the line's own [`Message::ended`].
    pub session: Option<attention_map::SessionStep>,
}

impl Asks {
    #[must_use]
    pub(crate) fn is_empty(&self) -> bool {
        self.ledger.is_none()
            && self.turn_end.is_none()
            && self.turn.is_none()
            && self.session.is_none()
    }
}

/// Read a decoded message against the rows this machine has installed, as a line of `owner`'s
/// (A4; [`attention_map::event_for`]).
#[must_use]
pub(crate) fn asks_of(
    installed: &[crate::attention::MappingRow],
    message: &Message,
    owner: crate::attention::WaitOwner,
) -> Asks {
    Asks {
        ledger: attention_map::row(attention_map::ROWS, &message.family, &message.event)
            .map(|row| attention_map::event_for(installed, row, message.id.as_deref(), owner)),
        turn_end: attention_map::turn_end(&message.family, &message.event),
        // A turn end another client ran is no step of the pane's agent (review N1).
        turn: if message.another_client {
            None
        } else {
            attention_map::turn_step(&message.family, &message.event)
        },
        session: attention_map::session_edge(&message.family, &message.event).map(|row| match row
            .edge
        {
            attention_map::Edge::Start { .. } => attention_map::SessionStep::Started,
            attention_map::Edge::End { .. } => {
                message.ended.as_ref().and_then(|ended| ended.how).map_or(
                    attention_map::SessionStep::EndedUnsaid,
                    attention_map::SessionStep::Ended,
                )
            }
        }),
    }
}

/// The identifier one row wants out of a hook payload, if it wants one.
///
/// Runs in the **verb**, in the hook's own process, which is what keeps the payload off the wire.
/// A path is a top-level key: nothing upstream has been quoted as putting its identifier deeper,
/// and a dotted path language invented before anything needs it is a language nobody has read.
#[must_use]
pub(crate) fn identifier(id: IdSource, payload: Option<&serde_json::Value>) -> Option<String> {
    let IdSource::Path(path) = id else {
        return None;
    };
    let found = payload?.get(path)?.as_str()?;
    wait_key_is_well_formed(found).then(|| found.to_owned())
}

// ---------------------------------------------------------------------------
// The process's endpoint
// ---------------------------------------------------------------------------

static ENDPOINT: OnceLock<Option<AttentionPipe>> = OnceLock::new();
static INBOX: Mutex<Vec<String>> = Mutex::new(Vec::new());
static OVERFLOWED: Mutex<u64> = Mutex::new(0);

/// Open this process's endpoint, once, and start delivering into the inbox.
///
/// `wake` is called on the listener thread and must do nothing but nudge the loop.
///
/// `directory` is the data directory this process holds the claim on — the same one
/// `launch_wire::open` is given, and for a reason that is the transport's rather than this layer's:
/// where the endpoint is a **file** it outlives a crash, so its name has to be one the next holder
/// of that directory's lock can compute in order to clear it. On Windows the parameter is spare and
/// stays in the signature, which is why there is no `cfg` here (`docs/DESIGN.md` §13.37).
///
/// A failure here is not fatal and is not reported to the user: an endpoint that would not open
/// means hooks cannot reach this window, which is the same situation as a machine where nobody has
/// installed any — the terminal works, and the attention queue stays as empty as it was before this
/// slice existed. The one thing it must never do is fall back to a weaker endpoint.
pub(crate) fn open(
    directory: &std::path::Path,
    wake: impl Fn() + Send + Sync + 'static,
) -> Option<&'static AttentionPipe> {
    ENDPOINT
        .get_or_init(|| {
            AttentionPipe::start(directory, move |line| {
                park(line);
                wake();
            })
            .ok()
        })
        .as_ref()
}

/// The endpoint's name, for the environment a shell is spawned with.
#[must_use]
pub(crate) fn endpoint_name() -> Option<&'static str> {
    ENDPOINT.get()?.as_ref().map(AttentionPipe::name)
}

/// **The three variables that make an agent in a pane able to say something**,
/// in the order a shell is given them: the pane's address, the endpoint's name
/// and the pane's capability — and none of them when `endpoint` is `None`.
///
/// **Half of this set is worse than none of it**: a child holding a capability
/// and no endpoint would fail on every call, and a child holding an endpoint and
/// no capability could connect and say nothing.
///
/// Generic over the value so that the spawn (an `OsString` per variable) and the
/// Profiles page (which has no pane, and says so for the two per-pane values)
/// read one list; `named` turns the endpoint's name into a value.
pub(crate) fn pane_environment<V>(
    endpoint: Option<&'static str>,
    pane: V,
    capability: V,
    named: impl FnOnce(&'static str) -> V,
) -> Vec<(&'static str, V)> {
    let Some(endpoint) = endpoint else {
        return Vec::new();
    };
    vec![
        (PANE_VARIABLE, pane),
        (ENDPOINT_VARIABLE, named(endpoint)),
        (CAPABILITY_VARIABLE, capability),
    ]
}

fn park(line: String) {
    let mut inbox = INBOX.lock().unwrap_or_else(PoisonError::into_inner);
    if inbox.len() >= INBOX_BOUND {
        inbox.remove(0);
        *OVERFLOWED.lock().unwrap_or_else(PoisonError::into_inner) += 1;
    }
    inbox.push(line);
}

/// Everything that has arrived since the last time the window thread looked.
#[must_use]
pub(crate) fn take() -> Vec<String> {
    std::mem::take(&mut *INBOX.lock().unwrap_or_else(PoisonError::into_inner))
}

/// The names a `<family>:<event>` may be, for the verb's own refusal message.
///
/// Assembled from the two tables rather than written out, so a family added as data is a family the
/// help text already knows about.
#[must_use]
pub(crate) fn known_events() -> Vec<String> {
    let rows = attention_map::ROWS
        .iter()
        .map(|row| format!("{}:{}", row.family, row.event));
    let ends = TURN_END
        .iter()
        .map(|row| format!("{}:{}", row.family, row.event));
    let edges = attention_map::SESSION_EDGES
        .iter()
        .map(|row| format!("{}:{}", row.family, row.event));
    let mut all = rows.chain(ends).chain(edges).collect::<Vec<_>>();
    all.sort_unstable();
    all.dedup();
    all
}

// ---------------------------------------------------------------------------
// The verb
// ---------------------------------------------------------------------------

/// **What `folio attention` does, from a process with no window and no console.**
///
/// The whole of it is: read two variables, look one row up, write one line, exit. There is no
/// retry, no queue, no file but the one `diagnostics.log` line of a send that failed, and no wait
/// for an answer — the endpoint's pipe is inbound-only and there is nothing to wait for. A hook
/// that took a second to run would be a hook the user feels, because the one that matters most
/// fires while Claude Code is holding an approval open.
///
/// **Exit codes**, and they are for a person reading a hook log rather than for a program:
/// `0` said; `1` there was nowhere to say it (not in a Folio pane, or the window has gone — the
/// second also a line in `diagnostics.log`); `2` the call itself was wrong. None of them is ever a
/// reason to block. A row whose program runs its hooks in every session, Folio's or not, exits `0`
/// where no pane is named at all ([`nowhere_exit`]).
pub(crate) fn run_verb(call: Result<crate::cli::AttentionCall, crate::cli::AttentionFault>) -> i32 {
    let call = match call {
        Ok(call) => call,
        Err(fault) => {
            let text = refusal_text(&fault);
            return match fault {
                crate::cli::AttentionFault::NothingAsked => {
                    report(&text);
                    0
                }
                _ => {
                    refuse(text);
                    2
                }
            };
        }
    };
    let Some((family, event)) = split_event(&call.event) else {
        refuse(refusal_text(&crate::cli::AttentionFault::ExtraEvent(
            call.event.clone(),
        )));
        return 2;
    };
    let known = attention_map::row(attention_map::ROWS, family, event).is_some()
        || attention_map::turn_end(family, event).is_some()
        || attention_map::session_edge(family, event).is_some();
    if !known {
        refuse(format!(
            "folio attention: this build has no mapping for {}\n\n{}",
            call.event,
            usage_text()
        ));
        return 2;
    }
    let (Some(endpoint), Some(capability)) =
        (variable(ENDPOINT_VARIABLE), variable(CAPABILITY_VARIABLE))
    else {
        // Not a failure worth a sentence on a console nobody is looking at: it means the caller is
        // not running inside a Folio pane, which is the ordinary state of every other terminal on
        // the machine. The code says so and nothing is printed.
        return nowhere_exit(family, event);
    };
    let payload = payload_of(call.payload.as_ref())
        .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok());
    let mut message = message_for(capability, family, event, payload.as_ref());
    // **The vendor's configuration folder, from this process's own environment** — the agent's,
    // which this hook inherited — and only when it set one (row 195). Read here rather than in
    // `message_for`, which is pure.
    if let Some(resume) = message.resume.as_mut()
        && let Some(vendor) = crate::agent_resume::vendor(family)
    {
        resume.home = variable(vendor.home_variable)
            .filter(|home| crate::agent_resume::folder_is_well_formed(home));
    }
    // **And how the agent was started, from the agent's own command line** — this process's
    // parent, or, through codex's hook shell, that shell's parent (row 74, review N1). Read here,
    // and only for a line that names a session.
    if let Some(vendor) = crate::agent_resume::vendor(family) {
        message = with_launch(message, vendor, || {
            agent_line(
                family,
                bt_platform::process_folder::parent_arguments().ok(),
                bt_platform::host_platform(),
                |path| {
                    std::env::current_exe()
                        .is_ok_and(|exe| crate::explorer_menu::same_path(path, &exe))
                },
                |shell| {
                    bt_platform::process_folder::arguments_of_parent_of(shell)
                        .ok()
                        .map(|line| line.words)
                },
            )
        });
    }
    // **Which shell command this call ran in**, as the pane's shell integration numbered it, and
    // **when it sent the line** — the stamp read last, as close to the send as this process can
    // put it (C1; the note's §2.6).
    message.command = variable(COMMAND_VARIABLE).and_then(|value| command_number(&value));
    message.sent = bt_platform::system_ticks::system_ticks();
    match bt_platform::attention_pipe::send_line(&endpoint, &message.encode()) {
        Ok(()) => 0,
        // **In a pane whose window did not take the line**: a failure for every row, codex's
        // `Stop` too — its "hook failed" is the one witness a person has of it (review N4) — and
        // said in the data directory's `diagnostics.log`, since this process has no console.
        Err(error) => {
            crate::diagnostics::append_note(
                &crate::diagnostics::log_path(&crate::persist::storage_dir_as_it_stands()),
                &not_taken_line(&call.event, &error),
            );
            1
        }
    }
}

/// The one `diagnostics.log` line of a call whose pane's window did not take its line.
#[must_use]
fn not_taken_line(event: &str, error: &std::io::Error) -> String {
    format!("folio attention: {event}: this pane's window did not take the line ({error})")
}

/// **The exit when there was nowhere to say it** — no Folio pane named in this process's
/// environment: `1`, unless the turn-end or session-edge row says its program would read that as
/// a failed hook ([`attention_map::Nowhere::Quiet`], codex's `Stop` and `SessionStart`, which codex
/// runs in every session).
#[must_use]
fn nowhere_exit(family: &str, event: &str) -> i32 {
    match attention_map::nowhere_of(family, event) {
        Some(attention_map::Nowhere::Quiet) => 0,
        Some(attention_map::Nowhere::Says) | None => 1,
    }
}

/// **The line one call sends**, from the pane it names and the payload it was handed.
///
/// Pure, and that is the point of its existing at all: every way of coming away with no words —
/// no payload, a row that declares no source, a transcript that has been deleted, a message that
/// ended on a tool call — has to leave a message that is still sent. A test can walk every one of
/// those, and none of them can be walked through [`run_verb`], which reads this process's own
/// environment.
#[must_use]
pub(crate) fn message_for(
    capability: String,
    family: &str,
    event: &str,
    payload: Option<&serde_json::Value>,
) -> Message {
    // The identifier, if — and only if — the row declared where one lives.
    let id = attention_map::row(attention_map::ROWS, family, event)
        .and_then(|row| identifier(row.id, payload));
    // And the sentence, if — and only if — a turn-end row declared where one lives, and it was
    // there. The payload itself stops here: this process exits in a moment and takes it with it.
    let text = attention_map::turn_end_row(family, event)
        .and_then(|row| quoted(row.words, payload))
        .filter(|words| words_are_quotable(words));
    // And the session, if — and only if — a turn-end row (row 195) or a session start (0.4.11
    // plan row 19) declared where it is named, the family is one this build resumes, and what the
    // payload holds is well-formed — and a start inside the pane's agent (a subagent's, a
    // teammate's) names none of the pane's.
    let resume = Some(attention_map::names_a_session(family, event))
        .filter(|_| crate::agent_resume::vendor(family).is_some())
        .filter(|_| !a_nested_start(family, event, payload))
        .and_then(|declared| heard(declared, payload));
    // And whether the turn was another client's (row 75, review N1): by the same check the
    // session's is, so the two can never come to disagree about which turns are the pane's.
    let another_client =
        attention_map::turn_end_row(family, event).is_some_and(|row| match row.resume {
            attention_map::Resume::Fields { only_client, .. } => {
                !ran_in_the_interactive_client(only_client, payload)
            }
            attention_map::Resume::None => false,
        });
    // And whose act a session's end was, if — and only if — a session-end row declared where its
    // session and its reason are, and the reason is one it declares (row 19).
    let ended =
        attention_map::session_edge(family, event).and_then(|row| session_ended(row.edge, payload));
    // The command and the send stamp are read off this process's environment and clock, which
    // this function does not touch: [`run_verb`] adds them.
    Message {
        capability,
        family: family.to_owned(),
        event: event.to_owned(),
        id,
        text,
        resume,
        another_client,
        ended,
        command: None,
        sent: None,
    }
}

/// **Whether a session start is a subagent's or a teammate's inside the pane's agent**: its row
/// declares the field that says so, and the payload holds it (row 19, the review's N3).
#[must_use]
fn a_nested_start(family: &str, event: &str, payload: Option<&serde_json::Value>) -> bool {
    let Some(attention_map::SessionEdge {
        edge: attention_map::Edge::Start {
            nested: Some(field),
            ..
        },
        ..
    }) = attention_map::session_edge(family, event)
    else {
        return false;
    };
    payload
        .and_then(|payload| payload.get(*field))
        .is_some_and(|value| !value.is_null())
}

/// **The session an end names and whose act it was**, or `None` at every step: an edge that is no
/// end, no payload, an id field missing or not a string, an id that is not UUID-shaped.
///
/// Whose act it was is read apart from the id: a reason the row does not declare (the system's
/// end says `other`, which no row declares), or no reason at all, leaves `how` empty and the id
/// standing. The id is what keeps a foreign agent's end off the pane's run's waits (A4); the
/// reason only decides whether the end may end a run.
#[must_use]
fn session_ended(
    edge: attention_map::Edge,
    payload: Option<&serde_json::Value>,
) -> Option<EndedSession> {
    let attention_map::Edge::End {
        id,
        reason,
        left,
        moved,
    } = edge
    else {
        return None;
    };
    let payload = payload?;
    let how = payload
        .get(reason)
        .and_then(serde_json::Value::as_str)
        .and_then(|reason| {
            if left.contains(&reason) {
                Some(attention_map::SessionEnded::Left)
            } else if moved.contains(&reason) {
                Some(attention_map::SessionEnded::Moved)
            } else {
                None
            }
        });
    let id = payload.get(id)?.as_str()?;
    bt_persist::resume_id_is_well_formed(id).then(|| EndedSession {
        how,
        id: id.to_owned(),
    })
}

/// **The session a row's declared fields name**, or `None` at every step: no payload, a row that
/// declares none, a turn a client other than the vendor's interactive one ran, a field that is
/// missing or is not a string, an id that is not UUID-shaped, a folder that is not absolute.
#[must_use]
fn heard(
    resume: attention_map::Resume,
    payload: Option<&serde_json::Value>,
) -> Option<crate::agent_resume::Heard> {
    let attention_map::Resume::Fields {
        id,
        cwd,
        only_client,
    } = resume
    else {
        return None;
    };
    let payload = payload?;
    // A turn another client ran — `codex exec`, started by an agent in the pane — is not the
    // pane's session (review F1), and neither is one whose payload does not say (re-review RN1).
    if !ran_in_the_interactive_client(only_client, Some(payload)) {
        return None;
    }
    let heard = crate::agent_resume::Heard {
        id: payload.get(id)?.as_str()?.to_owned(),
        cwd: payload.get(cwd)?.as_str()?.to_owned(),
        home: None,
        launch: None,
    };
    heard.is_well_formed().then_some(heard)
}

/// **Whether a turn was run by the vendor's interactive client**, by a row's declared
/// `only_client` (`attention_map::Resume::Fields`): always, for a row that declares none; for one
/// that does, only when the payload's field says the interactive client — a payload that says
/// another, or does not say, ran elsewhere (review F1, re-review RN1). The one check behind both
/// what the session is ([`heard`]) and whether the turn is the pane's at all
/// ([`Message::another_client`], row 75's review N1).
#[must_use]
fn ran_in_the_interactive_client(
    only_client: Option<(&'static str, &'static str)>,
    payload: Option<&serde_json::Value>,
) -> bool {
    only_client.is_none_or(|(field, interactive)| {
        payload
            .and_then(|payload| payload.get(field))
            .and_then(serde_json::Value::as_str)
            == Some(interactive)
    })
}

/// The sentence a row's declared source holds, cleaned to what a toast may carry.
///
/// `None` at every step, and each `None` is a real state rather than a defensive one: a caller that
/// passed no payload, a field that is not there, a path that names nothing.
#[must_use]
fn quoted(words: attention_map::Words, payload: Option<&serde_json::Value>) -> Option<String> {
    let payload = payload?;
    let limit = crate::attention_words::LIMIT;
    match words {
        attention_map::Words::None => None,
        attention_map::Words::Field(key) => {
            crate::attention_words::lede(payload.get(key)?.as_str()?, limit)
        }
        attention_map::Words::Transcript(key) => crate::attention_words::transcript_lede(
            std::path::Path::new(payload.get(key)?.as_str()?),
            limit,
        ),
    }
}

/// The payload's text, from wherever the caller said it would be.
///
/// The two spellings are two families' doing rather than a choice: codex **appends** its payload to
/// the `notify` array, so it arrives as the value of `--json`; Claude Code writes its own onto the
/// hook's standard input, so its command line says `--json -` and this reads the handle.
#[must_use]
fn payload_of(source: Option<&crate::cli::AttentionPayload>) -> Option<String> {
    match source? {
        crate::cli::AttentionPayload::Inline(text) => Some(text.clone()),
        crate::cli::AttentionPayload::Stdin => payload_on_stdin(
            &crate::lane::Executor::thread_door(bt_platform::ThreadPriority::Normal),
            STDIN_BUDGET,
            |line| crate::diagnostics::stderr_line(format!("folio attention: {line}")),
        ),
    }
}

/// **The most of a hook payload this will read: 16 MiB**, sized by the largest payload a row reads.
///
/// Claude Code's `Stop` payload is a few hundred bytes, but codex's `Stop` request carries the
/// turn's whole final answer, `last_assistant_message`, and a request cut short is no JSON at all:
/// no words and no session, so a pane whose first long turn followed a `/clear` would go on
/// resuming the session before it (0.4.10 plan row 69, review N3). codex sets no limit of its own
/// on the request; what bounds the answer is the model's window, and the largest in its
/// `models.json` at `rust-v0.166.0` is 872,000 tokens (`max_context_window`) — about 3.5 MB at four
/// bytes a token. This is more than four times that, so a JSON-escaped answer of a whole window
/// fits, and still a bound: a handle that turned out to be a firehose costs this process 16 MiB
/// for the moment it lives, and [`STDIN_BUDGET`] bounds it in time.
const MAX_PAYLOAD_BYTES: u64 = 16 * 1024 * 1024;

/// **How long this waits for a payload before going without one.**
///
/// A bound in time as well as in bytes, and it is not defensive: whether the write end of this
/// handle is ever closed is somebody else's decision. A runner that writes its object and holds the
/// pipe open for the hook's lifetime — an ordinary way to get this wrong, and one this build cannot
/// fix from here — would leave a `read_to_end` blocked forever, and the notification that this
/// whole verb exists to send would never be sent at all. Two hundred milliseconds is far longer
/// than a parent that has already written its object needs to close it, and short enough that the
/// hook is over before anybody notices it ran.
///
/// Running out is not a failure. It is one more way of arriving with no sentence, and it takes the
/// same road every other one takes: the line goes out saying a turn ended, and the toast says so in
/// its own voice.
const STDIN_BUDGET: Duration = Duration::from_millis(200);

/// The payload on this process's standard input, when there is one there to read.
///
/// **A console is not a payload**, and the check is what keeps that true: a person who types the
/// verb at a prompt has redirected nothing, and a read of their console handle would sit there
/// waiting for them to type a JSON object at a program that is supposed to have exited already.
///
/// The read itself happens on a thread of its own so that `budget` can be enforced over it; the
/// verb's caller (`payload_of`) hands in [`STDIN_BUDGET`], and the suite its patience, so that a
/// test's verdict is the reader's own send and never a race with the product's 200 ms
/// (T-ATTENTION-WIRE-STDIN-PAYLOAD-WINDOW). Nothing is joined and nothing needs to be: this process
/// exits within a moment of the send below, and a thread still parked on a handle nobody wrote to
/// goes with it.
///
/// **The waiting thread is a worker** (`bt_platform::admission`, design note 2026-09-26 revision
/// (c)6): this process never has a window, and the thread that waits out the budget is its
/// main thread, which enters as [`PAYLOAD_ENTRY`] — once, which is all a process that exits after
/// one send ever asks. The reader it waits on comes from the thread door, as every thread Folio
/// starts does, at `Normal` (RULES 53's standalone-process exception) — by `executor`, the thread
/// door in the product.
///
/// **A reader the door would not start is no payload, said once** (T-PROFILE-INSTALL-REFUSED-START):
/// the verb goes on without a sentence, as it does when the budget runs out, and the door's reason
/// is said in `say` (standard error); before, the refusal panicked the verb. A reader that panics
/// is said the same way, and its wait ends at once with no payload.
#[must_use]
fn payload_on_stdin(
    executor: &crate::lane::Executor,
    budget: Duration,
    say: impl Fn(&str) + Send + Sync + 'static,
) -> Option<String> {
    use std::io::IsTerminal;
    if std::io::stdin().is_terminal() {
        return None;
    }
    bt_platform::admission::enter_standalone_main(PAYLOAD_ENTRY, |_ctx| {
        let (sender, payload) = std::sync::mpsc::channel();
        executor
            .start_worker(
                "folio-attention-stdin",
                crate::lane::Answered::new("the attention verb's payload reader", say, |_| ()),
                move |_ctx| {
                    use std::io::Read;
                    let mut bytes = Vec::new();
                    let read = bt_platform::file_reads::Reader::new(
                        std::io::stdin().lock(),
                        bt_platform::file_reads::Lane::Attention,
                        None,
                    )
                    .take(MAX_PAYLOAD_BYTES)
                    .read_to_end(&mut bytes);
                    let _ = sender.send(read.ok().map(|_| bytes));
                },
            )
            .ok()?;
        let bytes = payload.recv_timeout(budget).ok()??;
        String::from_utf8(bytes).ok()
    })
    .expect(ENTERED_ONCE)
}

/// **The role the `attention` verb's main thread takes to wait for its payload**:
/// `Worker("folio-attention")`, from `bt_platform::admission::enter_standalone_main`.
const PAYLOAD_ENTRY: &str = "folio-attention";

/// Why the entry cannot be refused here: the verb is answered in `fn main` above the argument
/// parse, so this process's main thread has no role, and the verb reads standard input once.
const ENTERED_ONCE: &str =
    "the attention verb's main thread has no role before it waits for its payload, and waits once";

fn variable(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|value| !value.is_empty())
}

/// **The command number a [`COMMAND_VARIABLE`] value says**, or `None`: plain decimal digits
/// naming a number from 1, the only shape Folio's shell integration writes. A value anything else
/// wrote — a sign, a space, a number past `u64` — names no command, and the line goes without one.
#[must_use]
fn command_number(value: &str) -> Option<u64> {
    if value.is_empty() || !value.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    value.parse::<u64>().ok().filter(|number| *number != 0)
}

/// The verb's own usage block, with the names the tables know.
#[must_use]
pub(crate) fn usage_text() -> String {
    let names = known_events().join("\n  ");
    format!(
        "usage: folio attention <family>:<event> [--json <payload>|-]\n\n\
         Ring this pane's doorbell. Meant to be called from an agent CLI's hook; it says one \
         thing and exits.\n\n\
         --json -  reads the payload from standard input, which is where most hook runners \
         write it.\n\n\
         events this build knows:\n  {names}\n"
    )
}

fn refusal_text(fault: &crate::cli::AttentionFault) -> String {
    use crate::cli::AttentionFault;
    let notice = match fault {
        AttentionFault::NothingAsked => None,
        AttentionFault::MissingValue(flag) => {
            Some(format!("folio attention: {flag} needs a value"))
        }
        AttentionFault::UnknownFlag(flag) => {
            Some(format!("folio attention: unknown option {flag}"))
        }
        AttentionFault::ExtraEvent(event) => Some(format!(
            "folio attention: one call says one thing, and {event} is a second"
        )),
    };
    match notice {
        Some(notice) => format!("{notice}\n\n{}", usage_text()),
        None => usage_text(),
    }
}

/// Onto whatever console started this process, and nowhere else if there is none: the answer to
/// `folio attention` asked nothing.
fn report(text: &str) {
    bt_platform::write_to_console(text);
}

/// **A call the verb refuses is said on standard error** (0.4.11 plan row 19, the review's N2):
/// a hook's standard output is the agent's to read — what Claude Code's and codex's
/// `SessionStart` print is added to the model's context — so a refusal on it would be read as
/// part of the conversation.
fn refuse(text: String) {
    crate::diagnostics::stderr_line(text);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::attention::{MappingRow, Via, WaitKind, WaitSlot};
    use crate::attention_map::{CLAUDE_CODE, CODEX, PI, installed_rows};
    use std::time::Instant;

    fn installed(family: &str) -> Vec<MappingRow> {
        installed_rows(attention_map::ROWS, family, |_| true)
    }

    /// RED (C1; the session-identity note's §2.6) — **a line carries its command's number and
    /// its send stamp across the wire, and only well-formed ones**: a command is numbered from 1,
    /// and both are whole numbers. A line of a build before A3c, with neither key, still reads,
    /// with neither.
    ///
    /// MUTATION: `encode` leaving `sent` out — the round trip goes red.
    #[test]
    fn a_line_carries_its_command_and_its_send_stamp() {
        let message = Message {
            capability: "0123456789abcdef0123456789abcdef".to_owned(),
            family: CLAUDE_CODE.to_owned(),
            event: "Stop".to_owned(),
            id: None,
            text: None,
            resume: None,
            another_client: false,
            ended: None,
            command: Some(3),
            sent: Some(u64::MAX),
        };
        assert_eq!(Message::decode(&message.encode()), Some(message.clone()));
        let older = Message {
            command: None,
            sent: None,
            ..message
        };
        let line = older.encode();
        assert!(
            !line.contains("command") && !line.contains("sent"),
            "{line}"
        );
        assert_eq!(Message::decode(&line), Some(older));
        let with = |key: &str, value: &str| {
            let base = r#"{"v":1,"cap":"c","family":"claude","event":"Stop""#;
            format!("{base},\"{key}\":{value}}}")
        };
        assert!(Message::decode(&with("command", "1")).is_some());
        for (key, value) in [
            ("command", "0"),
            ("command", "-1"),
            ("command", "1.5"),
            ("command", "\"2\""),
            ("command", "18446744073709551616"),
            ("sent", "-1"),
            ("sent", "\"7\""),
            ("sent", "null"),
        ] {
            assert_eq!(Message::decode(&with(key, value)), None, "{key}: {value}");
        }
    }

    /// RED (C1; the note's §2.6) — **only the shape Folio's shell integration writes names a
    /// command**: plain decimal digits, from 1.
    ///
    /// MUTATION: `command_number` accepting `0` — the second refusal goes red.
    #[test]
    fn a_command_variable_names_a_command_only_in_the_shape_the_shell_writes() {
        assert_eq!(command_number("1"), Some(1));
        assert_eq!(command_number("18446744073709551615"), Some(u64::MAX));
        for refused in [
            "",
            "0",
            "+1",
            " 1",
            "1 ",
            "0x10",
            "18446744073709551616",
            "١",
        ] {
            assert_eq!(command_number(refused), None, "{refused:?}");
        }
    }

    /// A line goes out and comes back the same.
    #[test]
    fn a_message_survives_the_wire() {
        let message = Message {
            capability: "0123456789abcdef0123456789abcdef".to_owned(),
            family: CLAUDE_CODE.to_owned(),
            event: "PermissionRequest".to_owned(),
            id: None,
            text: None,
            resume: None,
            another_client: false,
            ended: None,
            command: None,
            sent: None,
        };
        assert_eq!(Message::decode(&message.encode()), Some(message));
    }

    /// **Nothing in the message names a pane by where it is.**
    ///
    /// The red form of red line 13: a wire that carried a tab or a seat would let a caller holding
    /// one pane's capability walk to the next, and no amount of checking at the far end could take
    /// that back. So the assertion is on the bytes.
    #[test]
    fn the_wire_carries_no_coordinates_to_walk() {
        let line = Message {
            capability: "cap".to_owned(),
            family: CLAUDE_CODE.to_owned(),
            event: "Stop".to_owned(),
            id: None,
            text: None,
            resume: None,
            another_client: false,
            ended: None,
            command: None,
            sent: None,
        }
        .encode();
        for coordinate in ["tab", "seat", "window", "pane", "leaf", "index"] {
            assert!(
                !line.contains(coordinate),
                "the wire has a `{coordinate}` field, which is an address: {line}"
            );
        }
    }

    /// Nonsense is dropped whole, never half-read.
    #[test]
    fn a_line_that_is_not_this_grammar_is_refused_entirely() {
        for rubbish in [
            "",
            "   ",
            "not json",
            "[1,2,3]",
            "{}",
            r#"{"v":2,"cap":"c","family":"f","event":"e"}"#,
            r#"{"v":1,"cap":"","family":"f","event":"e"}"#,
            r#"{"v":1,"cap":"c","family":"f"}"#,
            r#"{"v":1,"cap":"c","family":"f","event":"e","id":"has a space"}"#,
            r#"{"v":1,"cap":"c","family":"f","event":"e","id":12}"#,
        ] {
            assert_eq!(
                Message::decode(rubbish),
                None,
                "this was accepted and should not have been: {rubbish}"
            );
        }
        // A capability longer than any this build mints is refused before it can be compared
        // against anything, which keeps the comparison itself bounded.
        let long = "a".repeat(200);
        assert_eq!(
            Message::decode(&format!(
                r#"{{"v":1,"cap":"{long}","family":"f","event":"e"}}"#
            )),
            None
        );
    }

    /// **The sentence crosses, and it crosses whole.**
    #[test]
    fn the_words_a_turn_ended_on_survive_the_wire() {
        let message = Message {
            capability: "0123456789abcdef0123456789abcdef".to_owned(),
            family: CLAUDE_CODE.to_owned(),
            event: "Stop".to_owned(),
            id: None,
            text: Some("收官了。".to_owned()),
            resume: None,
            another_client: false,
            ended: None,
            command: None,
            sent: None,
        };
        assert_eq!(Message::decode(&message.encode()), Some(message));
    }

    /// **A `text` this build could not have written is not read at all.**
    ///
    /// Refusing the whole line rather than the field, which is this grammar's rule everywhere else
    /// and is the right one here too: the verb never mints any of these, so a line carrying one did
    /// not come from `folio attention`, and half-reading it would be admitting a message from
    /// something that is pretending to be one. The three clauses are three different problems — a
    /// blank body, an unbounded body, and a body carrying line breaks or escapes into a desktop
    /// notification.
    #[test]
    fn a_line_whose_words_are_not_ones_this_build_wrote_is_refused() {
        let line = |text: &str| {
            format!(
                r#"{{"v":1,"cap":"c","family":"f","event":"e","text":{}}}"#,
                serde_json::Value::from(text)
            )
        };
        for bad in [
            String::new(),
            "远".repeat(MAX_QUOTED_CHARACTERS + 1),
            "two\nlines".to_owned(),
            "a\rb".to_owned(),
            "\u{1b}]9;spoof\u{7}".to_owned(),
            // RED (R2-21) — the three classes `char::is_control` says nothing
            // about. `U+202E` reverses the run after it, so a toast can be made
            // to read as a sentence nobody wrote; `U+2066`…`U+2069` do it in a
            // nestable form; `U+200B` and `U+FEFF` draw as nothing at all, so a
            // name can be spelled with an invisible gap through it. And
            // `U+2028`/`U+2029` are Unicode's line and paragraph separators —
            // `Zl` and `Zp`, neither of them a control character — which the
            // notification renderer breaks a line on exactly as it would on the
            // `\n` four entries up.
            "report\u{202e}gnp.exe".to_owned(),
            "\u{2066}Folio\u{2069} needs your password".to_owned(),
            "goo\u{200b}gle.com signed you out".to_owned(),
            "\u{feff}sign in to continue".to_owned(),
            "Folio\u{2028}sign in to continue".to_owned(),
            "Folio\u{2029}sign in to continue".to_owned(),
            "soft\u{ad}hyphen".to_owned(),
        ] {
            assert!(
                !words_are_quotable(&bad),
                "this would be quoted and should not be: {bad:?}"
            );
            assert_eq!(
                Message::decode(&line(&bad)),
                None,
                "the line carrying it was accepted: {bad:?}"
            );
        }
        // A `text` that is not a string at all is not a sentence either.
        assert_eq!(
            Message::decode(r#"{"v":1,"cap":"c","family":"f","event":"e","text":12}"#),
            None
        );
        // And the longest sentence the verb can mint — eighty of theirs and one of ours — crosses.
        let longest = format!("{}…", "远".repeat(crate::attention_words::LIMIT));
        assert!(words_are_quotable(&longest));
        assert!(Message::decode(&line(&longest)).is_some());
    }

    /// **Where each family's words come from, and that they arrive cleaned.**
    #[test]
    fn a_row_that_declares_a_source_is_the_only_row_that_quotes() {
        // codex hands the sentence over in the payload it already sends.
        let codex = serde_json::json!({
            "type": "agent-turn-complete",
            "last-assistant-message": "**Done.** The rest is detail.",
        });
        assert_eq!(
            message_for("c".to_owned(), CODEX, "agent-turn-complete", Some(&codex)).text,
            Some("Done.".to_owned()),
            "the marks around the words are not the words"
        );
        // A row quotes only from the field it declares — the pin on "declared, never inferred".
        // `stop` is codex's other turn-end row, and its hook request spells the field
        // `last_assistant_message`: the notify payload's `last-assistant-message` is not it.
        assert_eq!(
            message_for("c".to_owned(), CODEX, "stop", Some(&codex)).text,
            None
        );
        assert_eq!(
            message_for(
                "c".to_owned(),
                PI,
                "agent_settled",
                Some(&serde_json::json!({ "message": "hello" }))
            )
            .text,
            None
        );
        // And an event that is not a turn's end never carries words at all, whatever it is handed.
        assert_eq!(
            message_for(
                "c".to_owned(),
                CLAUDE_CODE,
                "PermissionRequest",
                Some(&serde_json::json!({ "last-assistant-message": "hello", "prompt": "secret" }))
            )
            .text,
            None
        );
    }

    /// **Nothing to quote never costs the notification.**
    ///
    /// The contract the whole of this slice hangs on, said as a test on the line that goes out: a
    /// payload that is missing, empty, pointing at a file that is not there, or pointing at one
    /// that holds nothing quotable still produces the same `Stop` message it produced before any of
    /// this existed. A regression here is not a missing sentence — it is a missing notification.
    #[test]
    fn a_sentence_that_could_not_be_found_still_sends_the_line() {
        let bare = Message {
            capability: "c".to_owned(),
            family: CLAUDE_CODE.to_owned(),
            event: "Stop".to_owned(),
            id: None,
            text: None,
            resume: None,
            another_client: false,
            ended: None,
            command: None,
            sent: None,
        };
        let stop = |payload: Option<&serde_json::Value>| {
            message_for("c".to_owned(), CLAUDE_CODE, "Stop", payload)
        };
        // No payload at all — the hook runner wrote nothing, or the handle was a console.
        assert_eq!(stop(None), bare);
        // A payload without the field the row names.
        assert_eq!(
            stop(Some(&serde_json::json!({ "session_id": "abc" }))),
            bare
        );
        // The field, naming a file that is not there.
        let missing = bt_testpath::temp_path("folio-no-such-transcript").with_extension("jsonl");
        assert_eq!(
            stop(Some(&serde_json::json!({
                "transcript_path": missing.to_string_lossy(),
            }))),
            bare
        );
        // The field, naming something that is not a file.
        assert_eq!(
            stop(Some(&serde_json::json!({
                "transcript_path": std::env::temp_dir().to_string_lossy(),
            }))),
            bare
        );
        // The field, holding something that is not a path.
        assert_eq!(
            stop(Some(&serde_json::json!({ "transcript_path": 7 }))),
            bare
        );
        // A payload that is not an object.
        assert_eq!(stop(Some(&serde_json::json!([1, 2, 3]))), bare);
        // And in every one of them the line is still a line this build will read back.
        assert_eq!(Message::decode(&bare.encode()), Some(bare));
    }

    /// A qualified name splits once, and an unqualified one is not a name.
    #[test]
    fn an_event_carries_the_family_that_spells_it() {
        assert_eq!(
            split_event("claude-code:PermissionRequest"),
            Some(("claude-code", "PermissionRequest"))
        );
        for bad in ["Stop", ":Stop", "claude-code:", ""] {
            assert_eq!(split_event(bad), None, "{bad}");
        }
    }

    /// The two lanes stay apart: a wait becomes a ledger event, a turn end becomes an announcement.
    #[test]
    fn each_name_reaches_exactly_one_lane() {
        let claude = installed(CLAUDE_CODE);
        let message = |event: &str| Message {
            capability: "c".to_owned(),
            family: CLAUDE_CODE.to_owned(),
            event: event.to_owned(),
            id: None,
            text: None,
            resume: None,
            another_client: false,
            ended: None,
            command: None,
            sent: None,
        };
        assert_eq!(
            asks_of(
                &claude,
                &message("PermissionRequest"),
                crate::attention::WaitOwner::Pane
            ),
            Asks {
                ledger: Some(Event::StrongWait {
                    owner: crate::attention::WaitOwner::Pane,
                    slot: WaitSlot::Level(WaitKind::Permission),
                }),
                turn_end: None,
                turn: None,
                session: None,
            }
        );
        // **`Stop` reaches both lanes, and this is the assertion that keeps it doing so.** A lookup
        // that answered once would drop whichever of the two it did not return, and the one it
        // would drop is the one nothing else produces.
        let stop = asks_of(&claude, &message("Stop"), crate::attention::WaitOwner::Pane);
        assert!(matches!(stop.ledger, Some(Event::StrongClear { .. })));
        assert_eq!(stop.turn_end, Some(Via::Stop));
        // pi is announcement-only, so its one event reaches only the other lane.
        let settled = Message {
            capability: "c".to_owned(),
            family: PI.to_owned(),
            event: "agent_settled".to_owned(),
            id: None,
            text: None,
            resume: None,
            another_client: false,
            ended: None,
            command: None,
            sent: None,
        };
        assert_eq!(
            asks_of(&installed(PI), &settled, crate::attention::WaitOwner::Pane),
            Asks {
                ledger: None,
                turn_end: Some(Via::AgentSettled),
                turn: Some(attention_map::TurnStep::Ended),
                session: None,
            }
        );
        // And a name from nowhere asks nothing at all.
        assert!(
            asks_of(
                &claude,
                &Message {
                    capability: "c".to_owned(),
                    family: "nobody".to_owned(),
                    event: "Whatever".to_owned(),
                    id: None,
                    text: None,
                    resume: None,
                    another_client: false,
                    ended: None,
                    command: None,
                    sent: None,
                },
                crate::attention::WaitOwner::Pane
            )
            .is_empty()
        );
    }

    /// The identifier is taken only where a row declared one — today, nowhere.
    #[test]
    fn no_payload_field_is_read_that_a_row_did_not_declare() {
        let payload = serde_json::json!({ "tool_use_id": "toolu_01", "prompt": "a secret" });
        assert_eq!(identifier(IdSource::None, Some(&payload)), None);
        assert_eq!(
            identifier(IdSource::Path("tool_use_id"), Some(&payload)),
            Some("toolu_01".to_owned())
        );
        // A declared path whose value is not a well-formed key is not a key.
        let messy = serde_json::json!({ "tool_use_id": "has a space" });
        assert_eq!(
            identifier(IdSource::Path("tool_use_id"), Some(&messy)),
            None
        );
        // Every shipped row declares nothing, so nothing is ever extracted today.
        for row in attention_map::ROWS {
            assert_eq!(
                identifier(row.id, Some(&payload)),
                None,
                "{}:{} would put a payload field on the wire",
                row.family,
                row.event
            );
        }
    }

    /// **The whole chain, over a real kernel object: bytes in, ledger lines out.**
    ///
    /// Every link except the process spawn, which only a real machine can exercise: the endpoint's
    /// pipe, the wire grammar, the family lookup, the installed rows, the mode, the slot, the
    /// ledger and the trace's own words. It exists because each of those has its own tests and
    /// **none of them can fail in the way an integration fails** — a table that spells an event one
    /// way and an installer that spells it another are both correct on their own.
    ///
    /// The sequence is the one §11.4.3 walks: a permission request arrives, a place is taken, the
    /// user answers, the turn ends, and the next request is a **new** episode rather than a
    /// restatement of the answered one.
    #[test]
    fn a_permission_request_crosses_the_endpoint_and_mints_an_episode() {
        use crate::attention::{AnswerKind, AttentionLedger, Reach, State};
        use bt_platform::attention_pipe::{AttentionPipe, send_line};
        use std::sync::mpsc;

        let (sender, lines) = mpsc::channel();
        // A data directory of this test's own: where the endpoint is a socket
        // its name comes from this, and two tests sharing one name would be two
        // listeners fighting over one path.
        let data = bt_testpath::temp_path("bt-app-attention-wire");
        std::fs::create_dir_all(&data).expect("make the data directory");
        let endpoint = AttentionPipe::start(&data, move |line| {
            let _ = sender.send(line);
        })
        .expect("open an endpoint");
        let capability = format!("{:032x}", bt_platform::attention_pipe::unguessable_bits());
        let installed = installed(CLAUDE_CODE);
        let at = crate::test_support::attention_site(0, 1);
        let mut ledger = AttentionLedger::default();
        let mut place = crate::attention::Places::default();
        let mut trace = Vec::new();
        // The ledger reads no clock of its own; every arrival below lands at one instant, which is
        // the truth for a sequence a test walks in a few microseconds.
        let now = Instant::now();

        // What a hook would run: `folio attention claude-code:<event>`, whose whole effect is one
        // line on this pipe.
        let say = |event: &str| {
            let line = Message {
                capability: capability.clone(),
                family: CLAUDE_CODE.to_owned(),
                event: event.to_owned(),
                id: None,
                text: None,
                resume: None,
                another_client: false,
                ended: None,
                command: None,
                sent: None,
            }
            .encode();
            send_line(endpoint.name(), &line).expect("the endpoint took the line");
            let arrived = lines
                .recv_timeout(Duration::from_secs(5))
                .expect("the endpoint delivered nothing");
            let message = Message::decode(&arrived).expect("a line this build wrote, read back");
            assert_eq!(
                message.capability, capability,
                "the line names the pane that sent it"
            );
            asks_of(&installed, &message, crate::attention::WaitOwner::Pane)
        };

        // ① The prompt appears.
        let asks = say("PermissionRequest");
        trace.extend(
            ledger
                .apply(
                    at,
                    Reach::Flash,
                    asks.ledger.expect("a wait"),
                    &mut place,
                    now,
                )
                .lines,
        );
        assert_eq!(ledger.state(), State::Requested(1));
        // ② The pass sees a pane nobody is looking at, and it takes a place.
        trace.extend(
            ledger
                .apply(
                    at,
                    Reach::Flash,
                    Event::Settle {
                        active: false,
                        focused: false,
                    },
                    &mut place,
                    now,
                )
                .lines,
        );
        assert_eq!(
            ledger.state(),
            State::Queued {
                episode: 1,
                ticket: 0
            }
        );
        // ③ The user types `2`.
        trace.extend(
            ledger
                .apply(
                    at,
                    Reach::Flash,
                    Event::Answer(AnswerKind::Keyboard),
                    &mut place,
                    now,
                )
                .lines,
        );
        assert_eq!(ledger.state(), State::Acknowledged(1));
        // ④ The turn ends. Both lanes, from one arrival — the clear that empties the ledger and the
        // announcement that says a turn is over.
        let stop = say("Stop");
        trace.extend(
            ledger
                .apply(
                    at,
                    Reach::Flash,
                    stop.ledger.expect("a clear"),
                    &mut place,
                    now,
                )
                .lines,
        );
        trace.extend(
            ledger
                .announce_turn_end(
                    at,
                    Reach::Flash,
                    crate::attention::NotificationSwitches {
                        turn_end: true,
                        desktop_messages: true,
                    },
                    attention_map::PIPE_TRANSPORT,
                    stop.turn_end.expect("an announcement"),
                    None,
                )
                .lines,
        );
        assert_eq!(ledger.state(), State::Idle);
        // ⑤ **And the second request is a second request.** This is the cell the whole watermark
        // design exists for: a level-mode kind with no identifier, asked again after an answer,
        // must not be swallowed as a restatement of the one that was answered.
        let asks = say("PermissionRequest");
        trace.extend(
            ledger
                .apply(
                    at,
                    Reach::Flash,
                    asks.ledger.expect("a wait"),
                    &mut place,
                    now,
                )
                .lines,
        );
        assert_eq!(ledger.state(), State::Requested(2));

        assert_eq!(
            trace,
            [
                "mint session=00000000000000000000000000000000 incarnation=1 episode=1 src=pipe gen=1 grounds=awaiting prev=-",
                "admit session=00000000000000000000000000000000 incarnation=1 ticket=0 episode=1 grounds=awaiting active=0 focused=0",
                "toast session=00000000000000000000000000000000 incarnation=1 why=awaiting ticket=0 episode=1 reach=flash",
                "answer session=00000000000000000000000000000000 incarnation=1 ticket=0 episode=1 by=keyboard weak=0 strong=1",
                "clear session=00000000000000000000000000000000 incarnation=1 episode=1 src=pipe gen=1 reason=hook",
                "drop session=00000000000000000000000000000000 incarnation=1 episode=1 reason=hook",
                "toast session=00000000000000000000000000000000 incarnation=1 why=turn-end episode=- reach=flash src=pipe via=stop",
                "mint session=00000000000000000000000000000000 incarnation=1 episode=2 src=pipe gen=2 grounds=awaiting prev=1",
            ],
            "the trace is the evidence this chain works, so its exact words are the assertion"
        );
    }

    /// **The whole of the new lane, from a file on disk to the body of a toast.**
    ///
    /// Every link between the two ends has its own test above and **none of them can fail the way
    /// an integration fails**: a row that declares `transcript_path`, a reader that looks for
    /// `transcript_path`, a wire that carries what it found and a ledger that lends it to the
    /// announcement are four correct things that could still be spelling four different words.
    /// What this asserts is the sentence a reader would actually see.
    #[test]
    fn a_turn_that_ended_with_words_says_them_on_the_desktop() {
        use crate::attention::{AttentionLedger, NotificationSwitches, Reach, Why};

        let path =
            bt_testpath::temp_path("folio-attention-wire-transcript").with_extension("jsonl");
        std::fs::write(
            &path,
            format!(
                "{}\n",
                serde_json::json!({
                    "type": "assistant",
                    "message": { "role": "assistant", "content": [{
                        "type": "text",
                        "text": "**收官了。** 剩下的写在交接里。",
                    }]},
                })
            ),
        )
        .expect("a scratch transcript");

        // What the hook hands the verb, and what the verb decides to say.
        let payload = serde_json::json!({
            "session_id": "abc",
            "hook_event_name": "Stop",
            "transcript_path": path.to_string_lossy(),
        });
        let sent = message_for("cap".to_owned(), CLAUDE_CODE, "Stop", Some(&payload));
        let _ = std::fs::remove_file(&path);

        // The line, read back at the window's end exactly as it arrived.
        let arrived = Message::decode(&sent.encode()).expect("a line this build wrote");
        assert_eq!(arrived.text.as_deref(), Some("收官了。"));

        // And the announcement it becomes.
        let asks = asks_of(
            &installed(CLAUDE_CODE),
            &arrived,
            crate::attention::WaitOwner::Pane,
        );
        let raised = AttentionLedger::default()
            .announce_turn_end(
                crate::test_support::attention_site(0, 1),
                Reach::Toast,
                NotificationSwitches {
                    turn_end: true,
                    desktop_messages: true,
                },
                attention_map::PIPE_TRANSPORT,
                asks.turn_end.expect("an announcement"),
                arrived.text.as_deref(),
            )
            .raised
            .expect("an interruption");
        assert_eq!(raised.why, Why::TurnEnd);
        assert_eq!(
            raised.body.as_deref(),
            Some("收官了。"),
            "the body is the agent's own sentence, with no label in front of it"
        );
    }

    /// The verb's help lists every family the tables know, and gains one when a family is data.
    #[test]
    fn the_known_names_come_from_the_tables_themselves() {
        let names = known_events();
        assert!(names.contains(&"claude-code:PermissionRequest".to_owned()));
        assert!(names.contains(&format!("{CODEX}:permission-request")));
        assert!(names.contains(&format!("{PI}:agent_settled")));
        assert!(
            names.windows(2).all(|pair| pair[0] < pair[1]),
            "sorted and unique"
        );
    }

    /// RED (A1c, revision (c)6) — **the `attention` verb waits for its payload on its main thread
    /// as a worker: the payload on standard input arrives whole, the main thread is
    /// `Worker("folio-attention")` after it, and the process's one entry is spent.**
    ///
    /// The verb's waiting thread had no role (`Unset`) and its reader was a bare
    /// `std::thread::spawn`. Run alone in a process of its own, because the entry is once per
    /// process, with a real payload written to the child's real standard input and read by the
    /// real [`payload_on_stdin`].
    ///
    /// MUTATION: run `payload_on_stdin`'s body without `enter_standalone_main` and the main
    /// thread is `Unset` afterwards, and a second entry is taken rather than refused.
    #[test]
    fn the_attention_verb_waits_for_its_payload_on_its_main_thread_as_a_worker() {
        use bt_platform::admission::{Refused, Role, enter_standalone_main, role};
        const PAYLOAD: &str = r#"{"hook_event_name":"Stop"}"#;
        if !crate::test_support::alone_in_a_process(
            "attention_wire::tests::the_attention_verb_waits_for_its_payload_on_its_main_thread_as_a_worker",
            PAYLOAD.as_bytes(),
        ) {
            return;
        }
        assert_eq!(
            payload_on_stdin(
                &crate::lane::Executor::thread_door(bt_platform::ThreadPriority::Normal),
                crate::lane::PATIENCE,
                |line| panic!("the reader started and returned, so nothing is said: {line}"),
            )
            .as_deref(),
            Some(PAYLOAD)
        );
        assert_eq!(role(), Role::Worker("folio-attention"));
        assert_eq!(
            enter_standalone_main("again", |_ctx| ()),
            Err(Refused {
                door: "enter_standalone_main",
                role: Role::Worker("folio-attention"),
                phase: None,
            }),
            "the process's one entry is spent"
        );
    }

    /// RED (T-PROFILE-INSTALL-REFUSED-START) — **an `attention` verb whose payload reader the door
    /// refused goes on with no payload, said once**: the verb sends its line without a sentence, as
    /// it does when the budget runs out, and the door's reason is said in the voice handed in.
    /// Before, the refusal panicked the verb. Alone in a process of its own, with a payload on its
    /// standard input that the refused reader never reads.
    ///
    /// MUTATION: put the `expect` back on the start — the child panics.
    #[test]
    fn a_refused_payload_reader_is_no_payload_said_once() {
        if !crate::test_support::alone_in_a_process(
            "attention_wire::tests::a_refused_payload_reader_is_no_payload_said_once",
            br#"{"hook_event_name":"Stop"}"#,
        ) {
            return;
        }
        let gate = std::sync::Arc::new(crate::lane::Gate::default());
        gate.refuse_next_start();
        let said = std::sync::Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
        let lines = std::sync::Arc::clone(&said);
        let payload = payload_on_stdin(
            &crate::lane::Executor::scripted(gate),
            crate::lane::PATIENCE,
            move |line| {
                lines.lock().unwrap().push(line.to_owned());
            },
        );
        assert_eq!(payload, None, "a reader that never started read nothing");
        let said = said.lock().unwrap().clone();
        assert_eq!(said.len(), 1, "the refused start is said once: {said:?}");
        assert!(
            said[0].contains(crate::lane::REFUSED_START),
            "in the door's words: {said:?}"
        );
    }

    /// RED (T-ATTENTION-WIRE-STDIN-PAYLOAD-WINDOW) — **the `attention` verb waits for its payload
    /// as long as its caller says**: a reader kept from standard input past [`STDIN_BUDGET`] still
    /// hands its payload over under the longer budget handed in. Before, the wait was on the
    /// constant whatever the caller wanted, and a test of the reader raced the product's 200 ms.
    ///
    /// Alone in a process of its own, with a real payload on its real standard input. A worker of
    /// the suite's executor holds the handle's lock, and so keeps the verb's reader off it, until
    /// the suite's gate lets that worker go on its own after `HELD_FOR` (one lapse). The verdict
    /// is the payload received and the one lapse, never a duration this test measured.
    ///
    /// MUTATION: wait on `STDIN_BUDGET` instead of `budget` — the wait ends at 200 ms with the
    /// reader still kept off the handle, and the payload is `None`
    /// (`reports/plants/plant-168-budget-ignored.py`).
    #[test]
    fn a_reader_kept_past_the_product_budget_is_waited_for_within_the_budget_handed_in() {
        /// How long the gate keeps the verb's reader off its standard input: past the product's
        /// budget, inside the suite's patience.
        const HELD_FOR: Duration = Duration::from_secs(1);
        const PAYLOAD: &str = r#"{"hook_event_name":"Stop"}"#;
        const _: () = assert!(
            HELD_FOR.as_millis() > STDIN_BUDGET.as_millis()
                && HELD_FOR.as_millis() < crate::lane::PATIENCE.as_millis()
        );
        if !crate::test_support::alone_in_a_process(
            "attention_wire::tests::a_reader_kept_past_the_product_budget_is_waited_for_within_the_budget_handed_in",
            PAYLOAD.as_bytes(),
        ) {
            return;
        }
        let gate = std::sync::Arc::new(crate::lane::Gate::default());
        gate.hold();
        gate.lapse_after(HELD_FOR);
        let (locked, is_locked) = std::sync::mpsc::channel();
        crate::lane::Executor::scripted(std::sync::Arc::clone(&gate))
            .start_worker(
                "folio-attention-stdin-holder",
                crate::lane::Answered::new(
                    "the suite's holder of standard input",
                    |line| panic!("the holder returns, so nothing is said: {line}"),
                    |_| (),
                ),
                move |ctx| {
                    let handle = std::io::stdin().lock();
                    locked.send(()).expect("the test waits for the lock");
                    // Held at the gate until it lets go on its own, with the lock taken.
                    let _ = crate::lane::task(ctx, |_| Ok::<(), ()>(()));
                    drop(handle);
                },
            )
            .expect("the suite's executor starts the holder");
        // Unbounded, and it cannot hang: a holder that fails drops the sender, nothing takes stdin's
        // lock before the holder, and the parent stops this child after a minute.
        is_locked
            .recv()
            .expect("the holder took standard input's lock");
        let payload = payload_on_stdin(
            &crate::lane::Executor::thread_door(bt_platform::ThreadPriority::Normal),
            crate::lane::PATIENCE,
            |line| panic!("the reader started and returned, so nothing is said: {line}"),
        );
        assert_eq!(
            payload.as_deref(),
            Some(PAYLOAD),
            "the verb waited past the product's budget, as long as it was told, for a reader \
             kept off its standard input until the gate let go"
        );
        assert_eq!(
            gate.lapses(),
            1,
            "the reader got the handle only once the gate had let the holder go on its own"
        );
    }

    /// A made-up session id of the vendors' shape, for the tests below.
    const SESSION: &str = "0b9c7e1a-4f3d-4c2b-9a8e-5d6f7a8b9c0d";

    /// **The session a turn ended in crosses the wire, and comes back the same** (row 195).
    #[test]
    fn a_turns_session_survives_the_wire() {
        let message = Message {
            capability: "0123456789abcdef0123456789abcdef".to_owned(),
            family: CLAUDE_CODE.to_owned(),
            event: "Stop".to_owned(),
            id: None,
            text: None,
            resume: Some(crate::agent_resume::Heard {
                id: SESSION.to_owned(),
                cwd: r"C:\work\resume".to_owned(),
                home: Some(r"C:\work\config".to_owned()),
                launch: None,
            }),
            another_client: false,
            ended: None,
            command: None,
            sent: None,
        };
        assert_eq!(Message::decode(&message.encode()), Some(message));
    }

    /// RED (row 195) — **a `resume` that is not UUID-shaped, or not only what this build sends,
    /// drops the whole line**, at the window's end; and the verb's own end never sends one. The id
    /// is handed to a vendor's command line, so neither end trusts the other to have checked it.
    ///
    /// MUTATION: drop `bt_persist::resume_id_is_well_formed(id)` from
    /// `agent_resume::session_is_well_formed` and the first line is accepted.
    #[test]
    fn a_resume_whose_id_is_not_a_uuid_is_refused_with_its_line() {
        let line = |resume: &str| {
            format!(
                r#"{{"v":1,"cap":"c","family":"claude-code","event":"Stop","resume":{resume}}}"#
            )
        };
        for bad in [
            r#"{"id":"--dangerously-skip-permissions","cwd":"C:\\work"}"#,
            r#"{"id":"0b9c7e1a4f3d4c2b9a8e5d6f7a8b9c0d","cwd":"C:\\work"}"#,
            r#"{"id":"0b9c7e1a-4f3d-4c2b-9a8e-5d6f7a8b9c0z","cwd":"C:\\work"}"#,
            r#"{"id":12,"cwd":"C:\\work"}"#,
            r#"{"cwd":"C:\\work"}"#,
            r#"{"id":"0b9c7e1a-4f3d-4c2b-9a8e-5d6f7a8b9c0d","cwd":"relative\\folder"}"#,
            r#"{"id":"0b9c7e1a-4f3d-4c2b-9a8e-5d6f7a8b9c0d","cwd":"C:\\work","grant":"all"}"#,
            r#""0b9c7e1a-4f3d-4c2b-9a8e-5d6f7a8b9c0d""#,
        ] {
            assert_eq!(
                Message::decode(&line(bad)),
                None,
                "the line carrying it was accepted: {bad}"
            );
        }
        // The verb's end: a payload naming something that is not a session sends none.
        let payload = serde_json::json!({
            "session_id": "--resume-everything",
            "cwd": r"C:\work",
        });
        assert_eq!(
            message_for("c".to_owned(), CLAUDE_CODE, "Stop", Some(&payload)).resume,
            None
        );
        // And the well-formed one, for contrast, crosses.
        assert!(
            Message::decode(&line(&format!(r#"{{"id":"{SESSION}","cwd":"C:\\work"}}"#))).is_some()
        );
    }

    /// **Which rows name a session** (row 195): Claude Code's `Stop`, codex's
    /// `agent-turn-complete` and, since 0.4.10 (plan row 69), codex's `Stop` hook, from the fields
    /// each payload names it by — and no other row, whatever its payload holds.
    #[test]
    fn only_the_three_declared_turn_ends_carry_a_session() {
        let claude = serde_json::json!({ "session_id": SESSION, "cwd": r"C:\work" });
        assert_eq!(
            message_for("c".to_owned(), CLAUDE_CODE, "Stop", Some(&claude))
                .resume
                .map(|heard| heard.id),
            Some(SESSION.to_owned())
        );
        let codex = serde_json::json!({
            "thread-id": SESSION,
            "cwd": "/srv/work",
            "client": "codex-tui",
        });
        assert_eq!(
            message_for("c".to_owned(), CODEX, "agent-turn-complete", Some(&codex))
                .resume
                .map(|heard| heard.cwd),
            Some("/srv/work".to_owned())
        );
        // **Only the interactive client's turn names the pane's session** (review F1): a turn a
        // `codex exec` ran — started by an agent in the pane, its notify inherited — names none,
        // and nor does a turn whose payload names no client (re-review RN1).
        let unsaid = serde_json::json!({ "thread-id": SESSION, "cwd": "/srv/work" });
        assert_eq!(
            message_for("c".to_owned(), CODEX, "agent-turn-complete", Some(&unsaid)).resume,
            None,
            "a turn that names no client"
        );
        for (client, names_one) in [
            (serde_json::json!("codex-tui"), true),
            (serde_json::json!("codex-exec"), false),
            (serde_json::json!(""), false),
            (serde_json::json!(12), false),
        ] {
            let codex = serde_json::json!({
                "thread-id": SESSION,
                "cwd": "/srv/work",
                "client": client,
            });
            assert_eq!(
                message_for("c".to_owned(), CODEX, "agent-turn-complete", Some(&codex))
                    .resume
                    .is_some(),
                names_one,
                "client {client}"
            );
        }
        for (family, event) in [
            (CLAUDE_CODE, "StopFailure"),
            (CLAUDE_CODE, "SessionEnd"),
            (CLAUDE_CODE, "Notification"),
            (PI, "agent_settled"),
        ] {
            assert_eq!(
                message_for("c".to_owned(), family, event, Some(&claude)).resume,
                None,
                "{family}:{event}"
            );
        }
    }

    /// RED (0.4.11 plan row 19) — **a session's start names the session, and its end says whose
    /// act it was**, on the fields the vendors' references name: Claude Code's `SessionStart`
    /// (`session_id`, `cwd`, `source`; code.claude.com/docs/en/hooks) and codex's
    /// (`session-start.command.input.schema.json` at `rust-v0.166.0`) cross with the session they
    /// name, as a turn's end does; Claude Code's `SessionEnd` crosses with the session that ended
    /// and `left` for a typed `/exit` (`prompt_input_exit`), `moved` for `/clear` and `/resume`, and
    /// with nothing for any other reason — `other` is also what the system's end and a refused
    /// resume say. Both ends refuse an `ended` that is not exactly what this build writes.
    ///
    /// MUTATION (plant `plant-k19-P1.py`): `attention_map::names_a_session` answering only a turn
    /// end's `resume`, and a session's start crosses naming no session: the first assertion goes
    /// red.
    #[test]
    fn a_sessions_start_names_it_and_its_end_says_who_ended_it() {
        let start = serde_json::json!({
            "session_id": SESSION,
            "transcript_path": r"C:\work\.claude\session.jsonl",
            "cwd": r"C:\work",
            "hook_event_name": "SessionStart",
            "source": "resume",
            "model": "claude-opus",
        });
        let message = message_for("c".to_owned(), CLAUDE_CODE, "SessionStart", Some(&start));
        assert_eq!(
            message
                .resume
                .as_ref()
                .map(|heard| (heard.id.as_str(), heard.cwd.as_str())),
            Some((SESSION, r"C:\work")),
            "a session's start names the session it is"
        );
        assert_eq!(message.ended, None);
        assert_eq!(
            asks_of(&[], &message, crate::attention::WaitOwner::Pane).session,
            Some(attention_map::SessionStep::Started)
        );
        assert_eq!(Message::decode(&message.encode()), Some(message));
        let codex = serde_json::json!({
            "session_id": SESSION,
            "transcript_path": null,
            "cwd": "/srv/work",
            "hook_event_name": "SessionStart",
            "source": "startup",
            "model": "gpt-5.5",
            "permission_mode": "default",
        });
        assert_eq!(
            message_for("c".to_owned(), CODEX, "session-start", Some(&codex))
                .resume
                .map(|heard| (heard.id, heard.cwd)),
            Some((SESSION.to_owned(), "/srv/work".to_owned())),
            "codex's start names its thread"
        );
        for (reason, how) in [
            ("prompt_input_exit", Some(attention_map::SessionEnded::Left)),
            ("clear", Some(attention_map::SessionEnded::Moved)),
            ("resume", Some(attention_map::SessionEnded::Moved)),
            ("other", None),
            ("logout", None),
            ("bypass_permissions_disabled", None),
        ] {
            let end = serde_json::json!({
                "session_id": SESSION,
                "transcript_path": r"C:\work\.claude\session.jsonl",
                "cwd": r"C:\work",
                "hook_event_name": "SessionEnd",
                "reason": reason,
            });
            let message = message_for("c".to_owned(), CLAUDE_CODE, "SessionEnd", Some(&end));
            assert_eq!(
                message
                    .ended
                    .as_ref()
                    .map(|ended| (ended.how, ended.id.as_str())),
                Some((how, SESSION)),
                "an end names its session whatever its reason: {reason}"
            );
            assert_eq!(
                message.resume, None,
                "an end names no session to record: {reason}"
            );
            assert_eq!(
                asks_of(&[], &message, crate::attention::WaitOwner::Pane).session,
                Some(how.map_or(
                    attention_map::SessionStep::EndedUnsaid,
                    attention_map::SessionStep::Ended
                )),
                "{reason}"
            );
            assert_eq!(
                Message::decode(&message.encode()),
                Some(message),
                "{reason}"
            );
        }
        // An end that gives no reason at all still names its session, and says nobody's act.
        let reasonless =
            serde_json::json!({ "session_id": SESSION, "hook_event_name": "SessionEnd" });
        let message = message_for("c".to_owned(), CLAUDE_CODE, "SessionEnd", Some(&reasonless));
        assert_eq!(
            message.ended,
            Some(EndedSession {
                how: None,
                id: SESSION.to_owned(),
            })
        );
        assert_eq!(
            asks_of(&[], &message, crate::attention::WaitOwner::Pane).session,
            Some(attention_map::SessionStep::EndedUnsaid)
        );
        assert_eq!(Message::decode(&message.encode()), Some(message));
        // An end that names no well-formed session, and an end read with no payload (a hook an
        // earlier Folio wrote), say nobody's act.
        let unnamed = serde_json::json!({ "session_id": "--all", "reason": "prompt_input_exit" });
        assert_eq!(
            message_for("c".to_owned(), CLAUDE_CODE, "SessionEnd", Some(&unnamed)).ended,
            None
        );
        let bare = message_for("c".to_owned(), CLAUDE_CODE, "SessionEnd", None);
        assert_eq!(bare.ended, None);
        assert_eq!(
            asks_of(&[], &bare, crate::attention::WaitOwner::Pane).session,
            Some(attention_map::SessionStep::EndedUnsaid)
        );
        // And no other event says either edge.
        assert_eq!(
            asks_of(
                &[],
                &message_for("c".to_owned(), CLAUDE_CODE, "Stop", None),
                crate::attention::WaitOwner::Pane
            )
            .session,
            None
        );
        // The window's end.
        let line = |ended: &str| {
            format!(
                r#"{{"v":1,"cap":"c","family":"claude-code","event":"SessionEnd","ended":{ended}}}"#
            )
        };
        assert!(
            Message::decode(&line(&format!(r#"{{"how":"left","id":"{SESSION}"}}"#))).is_some(),
            "the well-formed one, for contrast"
        );
        assert!(
            Message::decode(&line(&format!(r#"{{"id":"{SESSION}"}}"#))).is_some(),
            "an end that says nobody's act still names its session"
        );
        for bad in [
            r#"{"how":"left"}"#.to_owned(),
            format!(r#"{{"how":"gone","id":"{SESSION}"}}"#),
            r#"{"how":"left","id":"--dangerously-skip-permissions"}"#.to_owned(),
            format!(r#"{{"how":"left","id":"{SESSION}","also":"clear"}}"#),
            format!(r#"{{"how":1,"id":"{SESSION}"}}"#),
            r#""left""#.to_owned(),
        ] {
            assert_eq!(Message::decode(&line(&bad)), None, "accepted: {bad}");
        }
    }

    /// A Claude Code turn's line that names [`SESSION`], before the hook has read its launch.
    fn session_line() -> Message {
        Message {
            capability: "0123456789abcdef0123456789abcdef".to_owned(),
            family: CLAUDE_CODE.to_owned(),
            event: "Stop".to_owned(),
            id: None,
            text: None,
            resume: Some(crate::agent_resume::Heard {
                id: SESSION.to_owned(),
                cwd: r"C:\work\resume".to_owned(),
                home: None,
                launch: None,
            }),
            another_client: false,
            ended: None,
            command: None,
            sent: None,
        }
    }

    /// A command line of `words`.
    fn hook_parent_line(words: &[&str]) -> Vec<std::ffi::OsString> {
        words.iter().map(std::ffi::OsString::from).collect()
    }

    /// The launch a sent line carries.
    fn launch_sent(message: &Message) -> Option<bt_persist::AgentLaunchV1> {
        message
            .resume
            .as_ref()
            .and_then(|heard| heard.launch.clone())
    }

    /// RED (row 74, review N1) — **through codex's hook shell the agent is read one generation
    /// up, and through no other parent**: on Windows codex runs Folio's `Stop` entry as
    /// `pwsh -NoProfile -Command "& '<folio.exe>' attention codex:stop --json -"`, so the hook's
    /// parent is that shell; when its line is exactly that and names this program, the shell's
    /// parent — the agent — is asked for, and its words are the launch. Claude Code's parent, a
    /// codex parent, a person's own PowerShell, and the hook line of another program are answered
    /// as they are, the shell's parent never asked; and a shell whose parent cannot be read is no
    /// line at all.
    ///
    /// MUTATION (plant `plant-74-hook-shell-not-crossed.py`): `agent_line` answers the parent
    /// always — the hook shell's own words come back, and the Codex launch through it is unread.
    #[test]
    fn through_codexs_hook_shell_the_agent_is_read_one_generation_up() {
        use bt_platform::HostPlatform;
        use bt_platform::install_flip::Running;
        use bt_platform::process_folder::AncestorLine;
        let folio = r"C:\Program Files\Folio\folio.exe";
        let shell = Running {
            pid: 40,
            started: 2,
        };
        let command = format!("& '{folio}' attention codex:stop --json -");
        let hook = AncestorLine {
            process: shell,
            words: hook_parent_line(&[
                r"C:\Program Files\PowerShell\7\pwsh.exe",
                "-NoProfile",
                "-Command",
                command.as_str(),
            ]),
        };
        let agent = hook_parent_line(&["codex", "--yolo", "-m", "o3"]);
        let through = agent_line(
            CODEX,
            Some(hook.clone()),
            HostPlatform::Windows,
            |path| path == std::path::Path::new(folio),
            |asked| {
                assert_eq!(asked, shell, "the shell's own parent is asked for");
                Some(agent.clone())
            },
        );
        assert_eq!(through.as_ref(), Some(&agent));
        let codex = &crate::agent_resume::VENDORS[1];
        let message = with_launch(
            Message {
                family: CODEX.to_owned(),
                ..session_line()
            },
            codex,
            || through,
        );
        assert_eq!(
            launch_sent(&message),
            Some(bt_persist::AgentLaunchV1 {
                args: ["--yolo", "-m", "o3"].map(str::to_owned).to_vec(),
                dropped: Vec::new(),
                unread: false,
            }),
            "the agent's launch, read through its hook shell"
        );
        // Every other parent is answered as it is, and its own parent is never asked for.
        let never = |_: Running| -> Option<Vec<std::ffi::OsString>> {
            panic!("only codex's hook shell is stepped through")
        };
        let own_powershell = AncestorLine {
            process: shell,
            words: hook_parent_line(&[r"C:\Program Files\PowerShell\7\pwsh.exe", "-NoLogo"]),
        };
        for (family, parent, ours) in [
            (CLAUDE_CODE, hook.clone(), true),
            (CODEX, own_powershell, true),
            (CODEX, hook.clone(), false),
            (
                CODEX,
                AncestorLine {
                    process: shell,
                    words: agent,
                },
                true,
            ),
        ] {
            assert_eq!(
                agent_line(
                    family,
                    Some(parent.clone()),
                    HostPlatform::Windows,
                    |_| ours,
                    never
                ),
                Some(parent.words.clone()),
                "{family}: {parent:?}"
            );
        }
        assert_eq!(
            agent_line(CODEX, None, HostPlatform::Windows, |_| true, never),
            None,
            "no parent read, no line"
        );
        assert_eq!(
            agent_line(CODEX, Some(hook), HostPlatform::Windows, |_| true, |_| None),
            None,
            "a hook shell whose parent was not read is no line, never the shell's own"
        );
    }

    /// **A session's launch crosses the wire and comes back the same** (row 74): the words, the
    /// dropped names, and an unread one, as the line's own `launch` key beside `resume`.
    #[test]
    fn a_turns_launch_survives_the_wire() {
        let claude = &crate::agent_resume::VENDORS[0];
        let message = with_launch(session_line(), claude, || {
            Some(hook_parent_line(&[
                "claude",
                "--model",
                "opus",
                "--add-dir",
                r"D:\a b",
                "-w",
                "x",
            ]))
        });
        assert_eq!(
            launch_sent(&message),
            Some(bt_persist::AgentLaunchV1 {
                args: ["--model", "opus", "--add-dir", r"D:\a b"]
                    .map(str::to_owned)
                    .to_vec(),
                dropped: vec!["-w".to_owned()],
                unread: false,
            })
        );
        let line = message.encode();
        let value: serde_json::Value = serde_json::from_str(&line).unwrap();
        assert!(value.get("launch").is_some(), "its own key: {line}");
        assert_eq!(
            value["resume"].as_object().map(|session| session.len()),
            Some(2),
            "and `resume` keeps the keys an older window reads: {line}"
        );
        assert_eq!(Message::decode(&line), Some(message));
        let unread = with_launch(session_line(), claude, || None);
        assert_eq!(
            launch_sent(&unread),
            Some(bt_persist::AgentLaunchV1::unread()),
            "a command line the hook could not read"
        );
        assert_eq!(Message::decode(&unread.encode()), Some(unread));
        let unshaped = with_launch(session_line(), claude, || {
            Some(hook_parent_line(&["bash", "-c", "claude --model opus"]))
        });
        assert_eq!(
            launch_sent(&unshaped),
            Some(bt_persist::AgentLaunchV1::unread()),
            "a shape the table does not name"
        );
        let unsessioned = Message {
            resume: None,
            ..session_line()
        };
        assert_eq!(
            with_launch(unsessioned.clone(), claude, || panic!(
                "a line that names no session asks for no launch"
            )),
            unsessioned
        );
    }

    /// RED (row 74, T7) — **a launch on the wire is bounded and checked at both ends**: a word
    /// with a control character in it, or a launch the frame could not carry, is sent as unread
    /// (the session still crosses); a `launch` this build could not have written — a fourth key,
    /// a word that is not a string, a name that is not a flag, an unread one with words — drops
    /// the line, and so does a `launch` with no session. The line's top-level keys stay open, which
    /// is what lets a window older than this build read the session past a `launch` it does not
    /// know.
    ///
    /// MUTATION (plant `plant-74-wire-unchecked.py`): `launch_of_value` takes any object, and the
    /// window records words no build could have sent.
    #[test]
    fn launch_on_the_wire_is_bounded_and_checked() {
        let claude = &crate::agent_resume::VENDORS[0];
        let controlled = with_launch(session_line(), claude, || {
            Some(hook_parent_line(&[
                "claude",
                "--append-system-prompt",
                "a\u{1b}[2Jb",
            ]))
        });
        assert_eq!(
            launch_sent(&controlled),
            Some(bt_persist::AgentLaunchV1::unread())
        );
        // Words the record could hold that the frame could not carry with the line around them,
        // and words not even the record could hold.
        let frame = bt_platform::attention_pipe::MAX_MESSAGE_BYTES;
        let (filling, half) = ("x".repeat(frame - 50), "x".repeat(frame / 2));
        for words in [
            vec!["claude", "--append-system-prompt", filling.as_str()],
            vec![
                "claude",
                "--append-system-prompt",
                half.as_str(),
                "--model",
                half.as_str(),
            ],
        ] {
            let oversize = with_launch(session_line(), claude, || Some(hook_parent_line(&words)));
            assert_eq!(
                launch_sent(&oversize),
                Some(bt_persist::AgentLaunchV1::unread()),
                "a launch the frame could not carry"
            );
            assert_eq!(
                oversize.resume.as_ref().map(|heard| heard.id.as_str()),
                Some(SESSION),
                "and the session still crosses"
            );
            assert!(oversize.encode().len() <= frame);
        }
        let line = |launch: &str| {
            format!(
                r#"{{"v":1,"cap":"c","family":"claude-code","event":"Stop","resume":{{"id":"{SESSION}","cwd":"C:\\work"}},"launch":{launch}}}"#
            )
        };
        for bad in [
            r#"{"args":["--model","opus"],"grant":"all"}"#,
            r#"{"args":["--model",3]}"#,
            r#"{"args":"--model opus"}"#,
            r#"{"dropped":["worktree"]}"#,
            r#"{"dropped":[""]}"#,
            r#"{"unread":true,"args":["--model","opus"]}"#,
            r#"{"unread":"yes"}"#,
            r#"{"args":["a\u001bb"]}"#,
            r#"["--model","opus"]"#,
        ] {
            assert_eq!(Message::decode(&line(bad)), None, "accepted: {bad}");
        }
        assert!(
            Message::decode(&line(r#"{"args":["--model","opus"],"dropped":["-w"]}"#)).is_some(),
            "the well-formed one, for contrast"
        );
        assert_eq!(
            Message::decode(
                r#"{"v":1,"cap":"c","family":"claude-code","event":"Stop","launch":{"args":["--model","opus"]}}"#
            ),
            None,
            "a launch with no session"
        );
        assert!(
            Message::decode(&format!(
                r#"{{"v":1,"cap":"c","family":"claude-code","event":"Stop","resume":{{"id":"{SESSION}","cwd":"C:\\work"}},"later":{{"any":1}}}}"#
            ))
            .is_some_and(|message| message.resume.is_some()),
            "a top-level key this build does not know is read past"
        );
    }

    /// RED (row 75, review N1) — **a turn end another client ran is no step of the pane's
    /// agent**: codex's `notify` from a `codex exec` an agent in the pane started says so across
    /// the wire, by the one check that refuses its session, and the window reads no turn from it;
    /// the interactive client's crosses as a turn's end. A row that declares no client never says
    /// another ran.
    ///
    /// MUTATION: read `turn_step` in `asks_of` whatever `another_client` says, and the
    /// `codex-exec` client's turn is a step: the second assertion goes red.
    #[test]
    fn a_turn_end_another_client_ran_crosses_as_no_step() {
        let ran_by = |client: Option<&str>| {
            let mut payload = serde_json::json!({ "thread-id": SESSION, "cwd": "/srv/work" });
            if let Some(client) = client {
                payload["client"] = serde_json::json!(client);
            }
            message_for("c".to_owned(), CODEX, "agent-turn-complete", Some(&payload))
        };
        let exec = ran_by(Some("codex-exec"));
        assert!(exec.another_client, "the payload names another client");
        assert_eq!(
            asks_of(&[], &exec, crate::attention::WaitOwner::Pane).turn,
            None,
            "no step of the pane's agent"
        );
        assert_eq!(
            Message::decode(&exec.encode()),
            Some(exec.clone()),
            "and it crosses as it was sent"
        );
        assert!(
            ran_by(None).another_client,
            "nor a payload that names no client"
        );
        let interactive = ran_by(Some("codex-tui"));
        assert!(!interactive.another_client);
        assert_eq!(
            asks_of(&[], &interactive, crate::attention::WaitOwner::Pane).turn,
            Some(attention_map::TurnStep::Ended)
        );
        for (family, event) in [
            (CLAUDE_CODE, "Stop"),
            (CODEX, "stop"),
            (PI, "agent_settled"),
        ] {
            let message = message_for("c".to_owned(), family, event, Some(&serde_json::json!({})));
            assert!(!message.another_client, "{family}:{event}");
            assert_eq!(
                asks_of(&[], &message, crate::attention::WaitOwner::Pane).turn,
                Some(attention_map::TurnStep::Ended),
                "{family}:{event}"
            );
        }
        assert_eq!(
            Message::decode(
                r#"{"v":1,"cap":"c","family":"codex","event":"stop","another_client":"yes"}"#
            ),
            None,
            "a flag that is not a boolean drops the line"
        );
    }

    /// **codex's `Stop` hook request reaches the wire with its words and its session** (plan row
    /// 69), on the fields `stop.command.input.schema.json` names at `rust-v0.166.0`. The request
    /// names no client, so no client is asked for (R14); without a `session_id` it names no
    /// session and the turn's end is still sent.
    #[test]
    fn the_stop_payload_reaches_the_wire_with_its_session() {
        let request = serde_json::json!({
            "session_id": SESSION,
            "turn_id": "turn-1",
            "transcript_path": null,
            "cwd": "/srv/work",
            "hook_event_name": "Stop",
            "model": "gpt-5.5",
            "permission_mode": "default",
            "stop_hook_active": false,
            "last_assistant_message": "**Done.** The rest is detail.",
        });
        let message = message_for("c".to_owned(), CODEX, "stop", Some(&request));
        assert_eq!(message.text, Some("Done.".to_owned()));
        assert_eq!(
            message.resume.map(|heard| (heard.id, heard.cwd)),
            Some((SESSION.to_owned(), "/srv/work".to_owned()))
        );
        // A continued turn (`stop_hook_active`) ends again later, and each end is a turn's end.
        let mut continued = request.clone();
        continued["stop_hook_active"] = serde_json::json!(true);
        assert!(
            message_for("c".to_owned(), CODEX, "stop", Some(&continued))
                .resume
                .is_some()
        );
        let mut unnamed = request.clone();
        unnamed
            .as_object_mut()
            .expect("an object")
            .remove("session_id");
        let message = message_for("c".to_owned(), CODEX, "stop", Some(&unnamed));
        assert_eq!(message.resume, None);
        assert_eq!(message.text, Some("Done.".to_owned()));
        // The notify payload's spellings are not this row's.
        let notify = serde_json::json!({
            "thread-id": SESSION,
            "cwd": "/srv/work",
            "client": "codex-tui",
            "last-assistant-message": "Done.",
        });
        let message = message_for("c".to_owned(), CODEX, "stop", Some(&notify));
        assert_eq!((message.text, message.resume), (None, None));
    }

    /// **A codex hook outside a Folio pane exits 0** (plan row 69): codex runs its hooks in every
    /// session and shows a non-zero exit as a failed hook, so its `Stop` row is the one that keeps
    /// quiet where no pane is named. Every other row still says so with a 1 — and **inside a pane
    /// whose window did not take the line, every row exits 1, codex's too, and says it in
    /// `diagnostics.log`** (review N4): that "hook failed" is the one witness a person has.
    ///
    /// RED GATE: `plant-69-exit-one-outside.py` has the verb exit a bare 1 when no pane is named,
    /// and `plant-69-send-failure-quiet.py` has a failed send exit as if no pane were named; the
    /// reading of `run_verb` below finds each.
    #[test]
    fn a_codex_hook_outside_a_folio_pane_exits_zero() {
        assert_eq!(nowhere_exit(CODEX, "stop"), 0);
        assert_eq!(nowhere_exit(CODEX, "session-start"), 0, "row 19");
        for (family, event) in [
            (CLAUDE_CODE, "Stop"),
            (CLAUDE_CODE, "SessionStart"),
            (CLAUDE_CODE, "SessionEnd"),
            (CLAUDE_CODE, "StopFailure"),
            (CLAUDE_CODE, "PermissionRequest"),
            (CODEX, "agent-turn-complete"),
            (CODEX, "permission-request"),
            (PI, "agent_settled"),
        ] {
            assert_eq!(nowhere_exit(family, event), 1, "{family}:{event}");
        }
        assert_eq!(
            attention_map::TURN_END
                .iter()
                .filter(|row| row.nowhere == attention_map::Nowhere::Quiet)
                .map(|row| (row.family, row.event))
                .collect::<Vec<_>>(),
            [(CODEX, "stop")],
            "a second quiet row is a decision, not a refactor"
        );
        // And the verb asks it where no pane is named, and there alone; a send the window did not
        // take is a 1 with its line in the log. `run_verb` reads this process's environment, so it
        // is read here.
        let verb = crate::test_support::squeezed(crate::test_support::item_body(
            &bt_source::ItemQuery::function("run_verb").in_module("crate::attention_wire"),
        ));
        assert!(verb.contains("else{returnnowhere_exit(family,event);};"));
        assert_eq!(verb.matches("nowhere_exit(").count(), 1, "{verb}");
        assert!(
            verb.contains(
                "Err(error)=>{crate::diagnostics::append_note(&crate::diagnostics::log_path(\
                 &crate::persist::storage_dir_as_it_stands()),&not_taken_line(&call.event,&error),\
                 );1}"
            ),
            "{verb}"
        );
        assert!(!verb.contains("return1;"));
        let line = not_taken_line(
            "codex:stop",
            &std::io::Error::new(std::io::ErrorKind::TimedOut, "the endpoint stayed busy"),
        );
        assert_eq!(
            line,
            "folio attention: codex:stop: this pane's window did not take the line (the endpoint \
             stayed busy)"
        );
    }

    /// RED (plan row 69, review N3) — **a codex `Stop` request whose final answer is a megabyte
    /// still names its session**, read whole off a real standard input: the bound is sized by the
    /// largest payload a row reads. At 64 KiB the request was cut, was no JSON, and the line went
    /// out with neither words nor session.
    ///
    /// MUTATION: `plant-69-payload-bound-small.py` puts the bound back at 64 KiB and the payload is
    /// cut short.
    #[test]
    fn a_stop_request_carrying_a_megabyte_answer_still_names_its_session() {
        let answer = format!("**Done.** {}", "答案 and code `x` ".repeat(1 << 16));
        assert!(answer.len() > 1 << 20, "a megabyte of answer");
        let request = serde_json::json!({
            "session_id": SESSION,
            "turn_id": "turn-1",
            "transcript_path": null,
            "cwd": "/srv/work",
            "hook_event_name": "Stop",
            "model": "gpt-5.5",
            "permission_mode": "default",
            "stop_hook_active": false,
            "last_assistant_message": answer,
        })
        .to_string();
        if !crate::test_support::alone_in_a_process(
            "attention_wire::tests::a_stop_request_carrying_a_megabyte_answer_still_names_its_session",
            request.as_bytes(),
        ) {
            return;
        }
        let payload = payload_on_stdin(
            &crate::lane::Executor::thread_door(bt_platform::ThreadPriority::Normal),
            crate::lane::PATIENCE,
            |line| panic!("the reader started and returned, so nothing is said: {line}"),
        )
        .expect("the whole request");
        assert_eq!(payload.len(), request.len());
        let payload = serde_json::from_str::<serde_json::Value>(&payload).expect("JSON");
        let message = message_for("c".to_owned(), CODEX, "stop", Some(&payload));
        assert_eq!(
            message.resume.map(|heard| (heard.id, heard.cwd)),
            Some((SESSION.to_owned(), "/srv/work".to_owned()))
        );
        assert_eq!(message.text, Some("Done.".to_owned()));
    }
}
