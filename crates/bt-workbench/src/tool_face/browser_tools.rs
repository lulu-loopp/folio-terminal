//! **Folio's own browser tools: what the face reads, asks and answers** (0.5.0 T-05-BROWSER-TOOLS;
//! `docs/plans/design/browser-multi-instance-2026-11-30.md` §5–§6, "BMI" below).
//!
//! `browser_navigate`, `browser_read`, `browser_screenshot`, `browser_act` and `browser_propose`
//! reach one of the caller's own browser panes — one it opened, on a Blank or, through the grant
//! door, on a named profile — through the host's calls into the engine, never through a debugging
//! endpoint, so a named profile (which has none, Q34) is driven only here.
//!
//! - **Classes** (BMI §5, the coordinator's ruling of 2026-12-05): on a named profile a read and a
//!   picture are *read*, a navigation and an act *operate* — an Allow holds for the pane — and a
//!   proposal a *write* asked every time. On a Blank nothing is asked but the proposal.
//! - **Naming an element**: a read names the page's interactive elements `e1`, `e2`, … under its
//!   own id (`r<n>`); an act names an element of **the pane's latest read**. Whether the page is
//!   still the one that read named, and whether the element is still the one it named, is the
//!   host's and its engine's to check at the moment of acting; a difference refuses the act
//!   ([`super::CallRefusal::PageChanged`]).
//! - **A proposal** is prepared first (the host scrolls the element into view, takes its picture
//!   and answers the [`ProposalRecord`]), then asked on the grant card, every time, its record
//!   frozen ([`execution_record`]); on Allow the host performs **the record**, not the call, and a
//!   page that changed since refuses it.
//! - **Reads are bounded** here, field by field, before they are serialised, each cut said beside
//!   it, and the answer is the untrusted envelope's.

use super::source_envelope::{
    ToolReply, WireValue, bounded_text, folio_image_reply, folio_source_reply,
};
use super::{BrowserRefused, OperationId, PANE_TITLE_BOUND};
use crate::grant::{ExecutionRecord, Generation, ResourceId};
use crate::session::BrowserPaneId;

// ---------------------------------------------------------------------------
// Bounds
// ---------------------------------------------------------------------------

/// **The longest page text `browser_read` answers**, in characters: the page's first ones.
pub const BROWSER_TEXT_BOUND: usize = 32_768;

/// **The most outline lines `browser_read` answers.**
pub const BROWSER_OUTLINE_LIMIT: usize = 2_000;

/// **The longest outline line**, in characters.
pub const BROWSER_LINE_BOUND: usize = 400;

/// **The most elements one read names.**
pub const BROWSER_ELEMENTS_LIMIT: usize = 500;

/// **The longest role, name or value of an element**, in characters.
pub const BROWSER_LABEL_BOUND: usize = 200;

/// **The longest address a navigation takes or an answer says**, in characters.
pub const BROWSER_ADDRESS_BOUND: usize = 2_048;

/// **The longest text an act types or selects by**, in characters.
pub const BROWSER_TYPED_BOUND: usize = 4_000;

/// **The longest description a proposal carries**, in characters — shown on the card as the
/// agent's words, like a card's line.
pub const PROPOSAL_DESCRIPTION_BOUND: usize = 240;

/// **The longest profile name `browser_open` takes**, in characters.
pub const PROFILE_NAME_BOUND: usize = 80;

/// **The tier a proposal on a Blank is asked under**: a Blank is no named profile, and its
/// proposal is still asked every time (the coordinator's ruling of 2026-12-05, §1.12 Q7).
pub const PROPOSE_TIER: &str = "browser_propose";

/// **What the card names a Blank's proposal by** — a Blank has no name of the person's (EN; zh
/// pending, for the Chinese pass).
pub const BLANK_PROPOSAL_LABEL: &str = "your blank browser pane";

// ---------------------------------------------------------------------------
// What an act does
// ---------------------------------------------------------------------------

/// **What `browser_act` or `browser_propose` does to its element.**
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum ActKind {
    /// Click it.
    Click,
    /// Type `text` into it (a field, or an element that edits its own content).
    Type,
    /// Choose the option `text` names, by its value or its label.
    Select,
}

impl ActKind {
    /// The word a call and a record say.
    #[must_use]
    pub const fn word(self) -> &'static str {
        match self {
            Self::Click => "click",
            Self::Type => "type",
            Self::Select => "select",
        }
    }

    fn named(word: &str) -> Option<Self> {
        [Self::Click, Self::Type, Self::Select]
            .into_iter()
            .find(|kind| kind.word() == word)
    }
}

/// **One act, as the call named it**: the read whose element it names, the element, what to do,
/// the text to type or select by, and whether to submit the element's form after.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct PageAction {
    pub read: String,
    pub element: String,
    pub action: ActKind,
    pub text: Option<String>,
    pub submit: bool,
}

/// **What a page tool asks of the host for one of the caller's browser panes.**
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum BrowserPageCall {
    /// Load `url` in the pane, through its navigation gate.
    Navigate { url: String },
    /// The page's text, or its outline, and the elements it names.
    Read { outline: bool },
    /// A picture of the page as the pane shows it.
    Screenshot,
    /// Act on an element of the pane's latest read.
    Act(PageAction),
    /// Prepare a proposal: scroll the element into view, take the picture, answer the record.
    Prepare(PageAction),
    /// Perform what the card showed — the record, not the call.
    Perform(Box<ProposalRecord>),
}

/// **A proposal's execution record** (BMI §6, *frozen on the card*; MCN §5): the profile (none on
/// a Blank), the pane, the page's address and the document it read, the element — its read and
/// name, its role and accessible name, the frame it is in, its fingerprint and the token the page
/// tools' world keeps the very node under (`pin`) — the action and its text, and the picture's
/// digest. The card is drawn from it and it is what runs.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct ProposalRecord {
    pub pane: BrowserPaneId,
    pub profile: Option<ResourceId>,
    pub address: String,
    pub document: u64,
    pub frame: String,
    pub read: String,
    pub element: String,
    pub role: String,
    pub name: String,
    pub fingerprint: String,
    pub pin: String,
    pub action: ActKind,
    pub text: Option<String>,
    pub submit: bool,
    pub picture: String,
}

/// **The record the grant card shows and the door freezes**, for operation `operation`: the
/// page's address as its target; the action, the element as the person reads it and the text as
/// its effect; everything else it depends on as its revisions.
#[must_use]
pub fn execution_record(operation: OperationId, record: &ProposalRecord) -> ExecutionRecord {
    let mut written =
        ExecutionRecord::new(&operation.to_string(), "browser_propose", &record.address)
            .with_effect("action", record.action.word())
            .with_effect("element", &format!("{} \"{}\"", record.role, record.name));
    if let Some(text) = &record.text {
        written = written.with_effect("text", text);
    }
    if record.submit {
        written = written.with_effect("submit", "yes");
    }
    written
        .with_revision("pane", &record.pane.to_string())
        .with_revision(
            "profile",
            &record
                .profile
                .as_ref()
                .map_or_else(|| "blank".to_owned(), ToString::to_string),
        )
        .with_revision("document", &record.document.to_string())
        .with_revision("frame", &record.frame)
        .with_revision("read", &record.read)
        .with_revision("ref", &record.element)
        .with_revision("fingerprint", &record.fingerprint)
        .with_revision("pin", &record.pin)
        .with_revision("picture", &record.picture)
}

// ---------------------------------------------------------------------------
// What the host says
// ---------------------------------------------------------------------------

/// **A named browser profile, as the door asks for it**: its typed id (`profile:p<n>`), the
/// generation it stands at, and the label the card names it by.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NamedProfile {
    pub resource: ResourceId,
    pub generation: Generation,
    pub label: String,
}

/// **What one of the caller's browser panes is on**: a Blank — no door — or a named profile.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PaneProfileFacts {
    Blank,
    Named(NamedProfile),
}

/// **One element a read names**: its name in the read (`e3`), its role, its accessible name and
/// its value, if it has one.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PageElement {
    pub name: String,
    pub role: String,
    pub label: String,
    pub value: Option<String>,
}

/// **What a read found**: the page's address and title, the read's id, its text or its outline,
/// the elements it named, and whether the engine's own bounds cut anything first.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PageRead {
    pub url: String,
    pub title: String,
    pub read: String,
    pub text: Option<String>,
    pub outline: Vec<String>,
    pub elements: Vec<PageElement>,
    pub truncated: bool,
}

/// **How a page tool's call came back**, by its operation id ([`super::ToolFace::browser_answered`]).
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum BrowserAnswer {
    /// The navigation committed: where the page is now, and its title.
    Navigated { url: String, title: String },
    /// The read.
    Read(PageRead),
    /// The picture, encoded as `mime_type` says.
    Shot {
        url: String,
        title: String,
        image: Vec<u8>,
        mime_type: String,
    },
    /// The act ran; where the page is now.
    Acted { url: String },
    /// A proposal, prepared: its record, for the card.
    Prepared(ProposalRecord),
    /// The record the card showed ran; where the page is now.
    Performed { url: String },
    /// Nothing ran: the word and its sentence.
    Refused(BrowserRefused),
    /// The engine failed the call after it was asked; what it did is not known.
    Failed { detail: String },
}

// ---------------------------------------------------------------------------
// Arguments
// ---------------------------------------------------------------------------

/// A string of at most `bound` characters, not empty.
fn text_of(value: &WireValue, bound: usize) -> Option<String> {
    value
        .as_text()
        .filter(|text| !text.is_empty() && text.chars().count() <= bound)
        .map(str::to_owned)
}

/// Whether `text` is `prefix` and decimal digits, as a read's or an element's name is.
fn numbered(text: &str, prefix: char) -> bool {
    text.strip_prefix(prefix).is_some_and(|digits| {
        !digits.is_empty() && digits.len() <= 9 && digits.bytes().all(|byte| byte.is_ascii_digit())
    })
}

/// **What a browser verb was called with**, read against its schema.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum BrowserArguments {
    Open {
        profile: Option<String>,
    },
    Page {
        pane: BrowserPaneId,
        call: BrowserPageCall,
    },
    Propose {
        pane: BrowserPaneId,
        action: PageAction,
        description: String,
    },
}

/// The members a call named, each once, or nothing when one repeats or is not `allowed`.
fn named_members<'a>(
    members: &'a [(String, WireValue)],
    allowed: &[&str],
) -> Option<Vec<(&'a str, &'a WireValue)>> {
    let mut seen: Vec<(&str, &WireValue)> = Vec::new();
    for (key, value) in members {
        if !allowed.contains(&key.as_str()) || seen.iter().any(|(held, _)| *held == key) {
            return None;
        }
        seen.push((key.as_str(), value));
    }
    Some(seen)
}

fn member<'a>(seen: &[(&str, &'a WireValue)], key: &str) -> Option<&'a WireValue> {
    seen.iter()
        .find(|(held, _)| *held == key)
        .map(|(_, value)| *value)
}

/// An act's members: `read`, `element`, `action`, and `text` where the action takes one, `submit`
/// where it is set. A click takes no text; a type and a select need one.
fn action_of(seen: &[(&str, &WireValue)]) -> Option<PageAction> {
    let read = member(seen, "read")?.as_text()?.to_owned();
    let element = member(seen, "element")?.as_text()?.to_owned();
    if !numbered(&read, 'r') || !numbered(&element, 'e') {
        return None;
    }
    let action = ActKind::named(member(seen, "action")?.as_text()?)?;
    let text = match member(seen, "text") {
        None => None,
        Some(value) => Some(text_of(value, BROWSER_TYPED_BOUND)?),
    };
    match (action, &text) {
        (ActKind::Click, Some(_)) | (ActKind::Type | ActKind::Select, None) => return None,
        _ => {}
    }
    let submit = match member(seen, "submit") {
        None => false,
        Some(WireValue::Bool(submit)) => *submit,
        Some(_) => return None,
    };
    Some(PageAction {
        read,
        element,
        action,
        text,
        submit,
    })
}

/// The pane a page tool names.
fn pane_of(seen: &[(&str, &WireValue)]) -> Option<BrowserPaneId> {
    BrowserPaneId::parse(member(seen, "pane")?.as_text()?)
}

/// **`browser_open`'s arguments**: none, or a profile's name.
pub(super) fn open_arguments(members: &[(String, WireValue)]) -> Option<BrowserArguments> {
    let seen = named_members(members, &["profile"])?;
    let profile = match member(&seen, "profile") {
        None => None,
        Some(value) => Some(text_of(value, PROFILE_NAME_BOUND)?),
    };
    Some(BrowserArguments::Open { profile })
}

/// **`browser_navigate`'s arguments**: the pane and an address.
pub(super) fn navigate_arguments(members: &[(String, WireValue)]) -> Option<BrowserArguments> {
    let seen = named_members(members, &["pane", "url"])?;
    Some(BrowserArguments::Page {
        pane: pane_of(&seen)?,
        call: BrowserPageCall::Navigate {
            url: text_of(member(&seen, "url")?, BROWSER_ADDRESS_BOUND)?,
        },
    })
}

/// **`browser_read`'s arguments**: the pane, and `mode` `text` (the default) or `outline`.
pub(super) fn read_arguments(members: &[(String, WireValue)]) -> Option<BrowserArguments> {
    let seen = named_members(members, &["pane", "mode"])?;
    let outline = match member(&seen, "mode").map(WireValue::as_text) {
        None => false,
        Some(Some("text")) => false,
        Some(Some("outline")) => true,
        Some(_) => return None,
    };
    Some(BrowserArguments::Page {
        pane: pane_of(&seen)?,
        call: BrowserPageCall::Read { outline },
    })
}

/// **`browser_screenshot`'s arguments**: the pane.
pub(super) fn screenshot_arguments(members: &[(String, WireValue)]) -> Option<BrowserArguments> {
    let seen = named_members(members, &["pane"])?;
    Some(BrowserArguments::Page {
        pane: pane_of(&seen)?,
        call: BrowserPageCall::Screenshot,
    })
}

/// **`browser_act`'s arguments**: the pane and the act.
pub(super) fn act_arguments(members: &[(String, WireValue)]) -> Option<BrowserArguments> {
    let seen = named_members(
        members,
        &["pane", "read", "element", "action", "text", "submit"],
    )?;
    Some(BrowserArguments::Page {
        pane: pane_of(&seen)?,
        call: BrowserPageCall::Act(action_of(&seen)?),
    })
}

/// **`browser_propose`'s arguments**: the pane, the act, and the description the card shows as
/// the agent's words.
pub(super) fn propose_arguments(members: &[(String, WireValue)]) -> Option<BrowserArguments> {
    let seen = named_members(
        members,
        &[
            "pane",
            "read",
            "element",
            "action",
            "text",
            "submit",
            "description",
        ],
    )?;
    Some(BrowserArguments::Propose {
        pane: pane_of(&seen)?,
        action: action_of(&seen)?,
        description: text_of(member(&seen, "description")?, PROPOSAL_DESCRIPTION_BOUND)?,
    })
}

// ---------------------------------------------------------------------------
// Answers
// ---------------------------------------------------------------------------

/// A source string bounded to `bound`, and the cut noted in `cut`.
fn bounded(text: &str, bound: usize, cut: &mut bool) -> WireValue {
    let (kept, was_cut) = bounded_text(text, bound, false);
    *cut |= was_cut;
    WireValue::Text(kept)
}

/// The page's address and title, bounded.
fn where_it_is(url: &str, title: &str, cut: &mut bool) -> Vec<(String, WireValue)> {
    vec![
        ("url".to_owned(), bounded(url, BROWSER_ADDRESS_BOUND, cut)),
        ("title".to_owned(), bounded(title, PANE_TITLE_BOUND, cut)),
    ]
}

/// **`browser_read`'s source**, every field bounded before it is serialised: the address, the
/// title, the read's id, the text or the outline, the elements, and `truncated` when the engine
/// or a bound here cut anything.
#[must_use]
pub fn read_source(read: &PageRead) -> WireValue {
    let mut cut = read.truncated;
    let mut members = where_it_is(&read.url, &read.title, &mut cut);
    members.push(("read".to_owned(), WireValue::Text(read.read.clone())));
    if let Some(text) = &read.text {
        members.push((
            "text".to_owned(),
            bounded(text, BROWSER_TEXT_BOUND, &mut cut),
        ));
    } else {
        if read.outline.len() > BROWSER_OUTLINE_LIMIT {
            cut = true;
        }
        let lines = read
            .outline
            .iter()
            .take(BROWSER_OUTLINE_LIMIT)
            .map(|line| bounded(line, BROWSER_LINE_BOUND, &mut cut))
            .collect();
        members.push(("outline".to_owned(), WireValue::Array(lines)));
    }
    if read.elements.len() > BROWSER_ELEMENTS_LIMIT {
        cut = true;
    }
    let elements = read
        .elements
        .iter()
        .take(BROWSER_ELEMENTS_LIMIT)
        .map(|element| {
            let mut entry = vec![
                ("element".to_owned(), WireValue::Text(element.name.clone())),
                (
                    "role".to_owned(),
                    bounded(&element.role, BROWSER_LABEL_BOUND, &mut cut),
                ),
                (
                    "name".to_owned(),
                    bounded(&element.label, BROWSER_LABEL_BOUND, &mut cut),
                ),
            ];
            if let Some(value) = &element.value {
                entry.push((
                    "value".to_owned(),
                    bounded(value, BROWSER_LABEL_BOUND, &mut cut),
                ));
            }
            WireValue::Object(entry)
        })
        .collect();
    members.push(("elements".to_owned(), WireValue::Array(elements)));
    members.push(("truncated".to_owned(), WireValue::Bool(cut)));
    WireValue::Object(members)
}

/// **Where a page is after a navigation, an act or a performed proposal**, in the envelope — the
/// address and the title are the page's, so source.
#[must_use]
pub fn page_reply(tool: &str, url: &str, title: Option<&str>) -> ToolReply {
    let mut cut = false;
    let mut members = vec![(
        "url".to_owned(),
        bounded(url, BROWSER_ADDRESS_BOUND, &mut cut),
    )];
    if let Some(title) = title {
        members.push((
            "title".to_owned(),
            bounded(title, PANE_TITLE_BOUND, &mut cut),
        ));
    }
    members.push(("truncated".to_owned(), WireValue::Bool(cut)));
    folio_source_reply(tool, &WireValue::Object(members))
}

/// **`browser_screenshot`'s answer**: the envelope (the page's address and title) and the picture
/// after it.
#[must_use]
pub fn shot_reply(url: &str, title: &str, image: &[u8], mime_type: &str) -> ToolReply {
    let mut cut = false;
    let mut members = where_it_is(url, title, &mut cut);
    members.push(("truncated".to_owned(), WireValue::Bool(cut)));
    folio_image_reply(
        "browser_screenshot",
        WireValue::Object(members),
        image,
        mime_type,
    )
}

#[cfg(test)]
#[path = "browser_tools/tests.rs"]
mod tests;
