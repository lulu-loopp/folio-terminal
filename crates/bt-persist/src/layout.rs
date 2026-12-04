//! The `split{dir,ratio}|leaf` tree persisted as part of `session.json`.
//!
//! docs/M2-persistence-schema-v1.md §3.2: "session.json 持久化的是**求解器的输入**
//! (树形状 + `ratio`)" — the runtime `id` on each split is not persisted (§3.2:
//! "`id` 字段…不持久化——它是运行时句柄,恢复时按树形状重新铸造"); only shape and
//! ratio survive to disk.

use serde::{Deserialize, Serialize};

/// Upper bound of [`SplitNodeV1::ratio`] — the ratio is the fraction (of the
/// split's first child) encoded as parts-per-million, so it is always a
/// `u32` in `0..=RATIO_PPM_MAX`.
///
/// docs/M2-persistence-schema-v1.md §3.2 explicitly defers the *solver's*
/// clamp algorithm and precision to `docs/M2-layout-solver-spec.md` (not yet
/// written), promising only that "`session.json` 里 `ratio` 就是一个 JSON
/// number". This crate pins the on-disk *representation* — an integer
/// parts-per-million count rather than a float — because floats are not
/// guaranteed to round-trip byte-for-byte through `serde_json`, which would
/// break the bit-stable round-trip this crate must guarantee (§4 of the
/// implementation brief). `RATIO_PPM_MAX` is therefore the boundary of what
/// this crate can honestly own: "is this a valid fraction at all", not the
/// solver's eventual min-pane-size clamp.
pub const RATIO_PPM_MAX: u32 = 1_000_000;

/// `split { "dir": "row" | "col", "ratio": number, "children": [node, node] }`
/// or `leaf { "kind": "term" | "files", ... }` — docs/M2-persistence-schema-v1.md §3.2.
///
/// Untagged: the wire format distinguishes the two shapes structurally (a
/// split has `dir`/`ratio`/`children`, a leaf has `kind`), matching the
/// literal JSON shown in the spec rather than introducing a wrapper
/// discriminant the spec does not document.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum LayoutNodeV1 {
    Split(SplitNodeV1),
    Leaf(LeafNodeV1),
}

/// `dir: "row" | "col"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SplitDirV1 {
    Row,
    Col,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SplitNodeV1 {
    pub dir: SplitDirV1,
    /// Parts-per-million; see [`RATIO_PPM_MAX`]. May be out of range after a
    /// hand-edit or a future writer with a wider notion of "valid" — see
    /// [`SessionV1::degrade_in_place`](crate::SessionV1::degrade_in_place),
    /// which clamps it back into range at read time (§5.4 "非法 `ratio`").
    pub ratio: u32,
    pub children: [Box<LayoutNodeV1>; 2],
}

/// `leaf { "kind": "term" | "files", ... }` — docs/M2-persistence-schema-v1.md §3.3/§3.4.
///
/// Internally tagged on `kind` so the wire format matches the spec's literal
/// JSON exactly (the tag sits alongside the leaf's own fields, not wrapping
/// them). [`LeafNodeV1::Unknown`] is the §5.4 "未知 `leaf.kind`" placeholder:
/// serde routes any `kind` value this build does not recognize here instead
/// of failing the whole document — that is the per-leaf degradation the
/// persistence brief calls for, and it falls naturally out of `#[serde(other)]`
/// rather than needing a hand-rolled dispatcher.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum LeafNodeV1 {
    Term(TermLeafV1),
    Files(FilesLeafV1),
    /// `preview { "kind": "preview", "pinned": bool }`.
    ///
    /// docs/M2-persistence-schema-v1.md §3.2 lists only `term` and `files`,
    /// because it was written before the layout solver's seat family was
    /// ruled. `docs/M2-layout-solver-spec.md` §5 then put "the preview seat's
    /// `pinned` flag" in the durable column outright — a field that cannot be
    /// written is a ruling that cannot be kept, and the tree that
    /// `session.json` exists to carry is by §3.2's own words "the solver's
    /// input", whose leaf kinds are the solver's. This variant closes that gap
    /// in the direction the later, more specific document requires; it is
    /// additive, so every v1 document written before it still reads.
    ///
    /// No content field: red line L1 keeps content identity out of the layout
    /// tree, and *which file* the preview was showing is content. `pinned` is
    /// geometry — it decides whether a new preview reuses this seat (§1.3 tier
    /// ①) or opens a column beside it.
    Preview(PreviewLeafV1),
    /// A leaf kind this build does not recognize (written by a newer
    /// Folio). Read-time placeholder only — this crate never
    /// constructs it on purpose, and the consumer is expected to render it
    /// as an inert placeholder pane (§5.4: "占位 pane(可见但不可用)").
    #[serde(other)]
    Unknown,
}

/// `term { "kind": "term", "profile_id": ..., "cwd": ..., "manual_name": ... }`
/// — docs/M2-persistence-schema-v1.md §3.3.
///
/// `cwd` is carried through unvalidated: whether the path still exists is a
/// filesystem question, and per the implementation brief that check is *not*
/// this crate's job — it is surfaced to the consumer to degrade (fall back to
/// `HOME` and show a banner) at the point where a filesystem is actually
/// available to ask. Same for `profile_id`: this crate has no profile
/// registry to validate against.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TermLeafV1 {
    pub profile_id: String,
    pub cwd: String,
    pub manual_name: Option<String>,
    /// **Where this pane's focus card aims its window**, in rows above the tail
    /// (`docs/DESIGN.md` §7.1.6b′, user ruling 2026-08-21). `0` is the tail.
    ///
    /// Durable on [`FilesLeafV1::view`]'s own footing and for its reason: this
    /// is a shape of the *pane* rather than a piece of its content, so red line
    /// L1 lets it in, and a reader who aims a card past an agent's status block
    /// every morning is being told the product did not notice.
    ///
    /// Defaulted, so every document written before v10 still reads. It is
    /// **not** skipped when zero, unlike `remotes_open`: the v9 → v10 step
    /// writes the key into every `term` leaf, and a writer that then dropped it
    /// again would make the migration's own output differ from what the next
    /// save produces.
    #[serde(default)]
    pub card_skip: u32,
    /// **The last line this pane's shell was told to run** — session schema v14, and the third
    /// rung of `SettingsV1::quake_restore` (`docs/DESIGN.md` §7.54e).
    ///
    /// Read off the pane's command marks, which means it exists only where shell integration is
    /// installed: a shell that never sends `OSC 133` leaves this empty, and empty is the honest
    /// answer rather than a guess scraped off the screen.
    ///
    /// **Written by exactly one kind of pane and read by exactly one**: a pinned tab of the
    /// summoned terminal. That is narrower than "every pane that ran something", and deliberately —
    /// this is a line a person typed, and a document that collected one for every pane in every
    /// window would be keeping a command history nobody asked it to keep. The pin is the request:
    /// a pinned summoned tab is a standing thing, and what it last ran is part of what it is.
    ///
    /// **What comes back is typed, never submitted.** The restore writes these bytes to the pty
    /// with no newline of any kind; see `bt_persist::QuakeRestoreV1`.
    ///
    /// Additive and absent when empty, so every document written before v14 still reads and every
    /// pane without one writes exactly the bytes it used to.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub last_command: String,
    /// **The agent this pane was running, as the vendor's own resume command needs it** — session
    /// schema v16 (0.4.9 plan row 195; its `docs/DESIGN.md` entry of 2026-11-02).
    ///
    /// Written only when an agent's own hook named its session from inside this pane, and cleared
    /// when that agent ends by itself; what the restore does with it is the application's (a
    /// resume through the vendor's command, never a line typed into a shell). A session id is a
    /// filing key that opens nothing without the account's own sign-in, which stays in the
    /// vendor's folder; since v17 the record also carries the agent's launch words
    /// ([`AgentRecordV1::launch`]), the person's own command line, of which the flags whose values
    /// hold credentials are dropped and only named: inline `--settings`, `--mcp-config` or
    /// `--agents` JSON, and a Codex `-c` whose key is not on its stated list of keys that hold none
    /// (`bt-app`'s `agent_resume::CarriedValues`, row 74's R5 and review N2).
    ///
    /// Additive and absent when there is none, so every document written before v16 still reads
    /// and every pane without an agent writes exactly the bytes it used to. A record whose id is
    /// not UUID-shaped is dropped on the way in ([`LayoutNodeV1::degrade_in_place`]) and the pane
    /// is kept.
    ///
    /// Boxed: most panes have none, and a record held in place would make every layout leaf as
    /// large as one that has (the leaf is a variant of [`LayoutNodeV1`]). The box changes nothing
    /// on disk.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<Box<AgentRecordV1>>,
    /// **The pane's session id** — session schema v18 (C1; the session-identity note's §2.7):
    /// thirty-two lowercase hex digits, the id the application's session registry issued the pane
    /// and will be asked to readmit at a restore.
    ///
    /// An identity and nothing else: it names no process, no folder and no account, and it opens
    /// nothing; the attention capability a child is told is never written. Additive and absent
    /// when there is none, so every document written before v18 still reads and a pane read
    /// without one is a new session. An id that is not thirty-two lowercase hex digits is dropped
    /// on the way in ([`LayoutNodeV1::degrade_in_place`]) and the pane is kept.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session: Option<String>,
}

/// `agent { "vendor": ..., "resume_id": ..., "cwd": ..., "home"?: ..., "launch"?: ... }` — see
/// [`TermLeafV1::agent`].
///
/// The first four fields are the vendor's resume command's own inputs: which vendor (the attention
/// family name its hook spoke as), the id that vendor resumes by, the folder the vendor files the
/// session under, and — only when the hook's environment set one — the vendor's configuration
/// folder, because a session kept under a second account's folder is not found under the first.
///
/// **The fifth is how the agent was started** (session schema v17, 0.4.10 plan row 74): the launch
/// words its vendor's resume is handed again, so a session started in a permission mode or on a
/// model comes back in it. `None` is a record written before v17, or by a hook that did not read
/// the launch — not a launch that was read and held nothing — and resumes as v16 did: with the
/// vendor's own defaults and nothing said.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentRecordV1 {
    pub vendor: String,
    pub resume_id: String,
    pub cwd: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub home: Option<String>,
    /// Boxed: most records hold none, and the leaf this rides in stays the size the layout's
    /// other nodes are.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub launch: Option<Box<AgentLaunchV1>>,
}

impl AgentRecordV1 {
    /// Whether this record is one a build could have written: a UUID-shaped id
    /// ([`resume_id_is_well_formed`]), a vendor name and a folder. Its launch is asked separately
    /// ([`AgentLaunchV1::is_well_formed`]): a launch no build wrote costs the launch, not the
    /// session.
    #[must_use]
    pub fn is_well_formed(&self) -> bool {
        resume_id_is_well_formed(&self.resume_id)
            && !self.vendor.is_empty()
            && !self.cwd.is_empty()
            && self.home.as_ref().is_none_or(|home| !home.is_empty())
    }
}

/// `launch { "args"?: [...], "dropped"?: [...], "unread"?: true }` — see
/// [`AgentRecordV1::launch`] (session schema v17, 0.4.10 plan row 74).
///
/// * **`args`**: the words the resume is handed after the vendor's own resume words, in the order
///   the agent was started with them — the flags the vendor's table carries and their values. A
///   prompt, a flag the resume itself replaces (`--resume`, `--continue`) and a flag that makes a
///   one-time thing (`--worktree`) are never among them.
/// * **`dropped`**: the names of the flags the agent was started with that are not carried (the
///   name alone, never its value), which the resumed pane says it came back without.
/// * **`unread`**: the launch could not be read — the agent's command line was not there to ask,
///   or did not fit — and the resumed pane says it came back without its launch arguments.
///
/// Each field is absent when empty, so a launch that carried everything and dropped nothing is
/// `{}`. The words are the person's own command line, kept in the clear like every other string in
/// this file (the session document's plaintext clause).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentLaunchV1 {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub args: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dropped: Vec<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unread: bool,
}

impl AgentLaunchV1 {
    /// **The launch that could not be read** (`{"unread": true}`).
    #[must_use]
    pub fn unread() -> Self {
        Self {
            args: Vec::new(),
            dropped: Vec::new(),
            unread: true,
        }
    }

    /// Whether this launch is one a build could have written: an unread launch carries no word,
    /// and no flag name is empty. What a word may hold is the application's rule, asked where it
    /// is handed to a command line.
    #[must_use]
    pub fn is_well_formed(&self) -> bool {
        (!self.unread || (self.args.is_empty() && self.dropped.is_empty()))
            && self.dropped.iter().all(|flag| !flag.is_empty())
    }
}

/// **Whether `id` is spelled as a session file spells a pane's session id** — thirty-two
/// lowercase hex digits ([`TermLeafV1::session`]), the spelling the application's session registry
/// writes and reads back.
#[must_use]
pub fn session_id_is_well_formed(id: &str) -> bool {
    id.len() == 32
        && id
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

/// **Whether `id` is shaped like the UUID both resuming vendors file sessions under** —
/// `8-4-4-4-12` hexadecimal digits, either case.
///
/// The one check the record's id passes at every boundary: the hook's process before it sends,
/// the window's endpoint when it reads the line, and this crate when it reads the file. Claude
/// Code's `--session-id` says "must be a valid UUID", and `codex resume` takes a "Session id
/// (UUID)"; an id of any other shape is not one either of them could have handed us.
#[must_use]
pub fn resume_id_is_well_formed(id: &str) -> bool {
    let groups: Vec<&str> = id.split('-').collect();
    groups.len() == 5
        && groups.iter().zip([8, 4, 4, 4, 12]).all(|(group, width)| {
            group.len() == width && group.bytes().all(|byte| byte.is_ascii_hexdigit())
        })
}

/// `preview { "kind": "preview", "pinned": bool }` — see [`LeafNodeV1::Preview`]
/// for why this leaf exists and why it carries nothing but the flag.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreviewLeafV1 {
    pub pinned: bool,
}

/// `files { "kind": "files", "root": ..., "open": [...], "sel": ..., "width": number, "view": "files" | "git" }`
/// — docs/M2-persistence-schema-v1.md §3.4.
///
/// `open`/`sel` are opaque stable IDs (§3.4: reuses the node-stable-ID
/// mechanism from `docs/DESIGN.md` §7.1.3); this crate does not interpret
/// them, only stores and returns them unchanged.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FilesLeafV1 {
    pub root: String,
    pub open: Vec<String>,
    pub sel: Option<String>,
    /// Logical pixels (matches `DESIGN.md`'s `FILES_W`/`FILES_W_MIN`
    /// constants, both whole pixel counts).
    pub width: u32,
    /// Which of the column's two pages was showing (R1, ruled 2026-08-15).
    ///
    /// **Durable, and that is the ruling.** A Files column is a *place's* view
    /// and the repository is the same place seen another way (mock-up 1577), so
    /// which way you were looking at it is the same kind of fact as which folders
    /// were expanded — a shape of the column, not a piece of its content, and red
    /// line L1 lets it in on exactly that footing. The alternative the mock-up
    /// happens to implement is a lazy JavaScript property that dies with the page;
    /// a user who works in the Git page all morning and finds a file tree every
    /// time the window reopens is being told the product did not notice.
    ///
    /// It is *not* gated on the "Git panel" setting. A column whose page was Git
    /// while the panel was on, and which comes back while it is off, shows the
    /// tree — the reader decides that, because it is the reader that knows the
    /// setting. What is written here stays what the user last chose, so turning
    /// the panel back on restores the page rather than resetting it.
    pub view: FilesViewV1,
    /// Whether the Git page's **REMOTES** sub-group is unfolded (T9, v2 ③).
    ///
    /// Durable on [`Self::view`]'s own footing and for its own reason: this is a
    /// shape of the column rather than a piece of its content, so red line L1
    /// lets it in, and a reader who works against a fork and finds the remotes
    /// folded away at every restart is being told the product did not notice.
    ///
    /// Defaulted and skipped when false, so every document written before this
    /// field still reads and every column that has never opened the sub-group
    /// still writes exactly the bytes it used to.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub remotes_open: bool,
}

/// `view: "files" | "git"`.
///
/// Spelled like [`SplitDirV1`] and defaulted like it is not: this is the only
/// field of a leaf whose absence has a right answer. Every document written
/// before v7 was written by a build with one page, and one page is `Files`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FilesViewV1 {
    #[default]
    Files,
    Git,
}

impl LayoutNodeV1 {
    /// Walks the tree, clamping any [`SplitNodeV1::ratio`] outside
    /// `0..=RATIO_PPM_MAX` back into range. Returns how many splits were
    /// touched and how many `Unknown` leaves were found, so the caller can
    /// decide whether to surface a degradation banner — see
    /// [`crate::DegradationReport`].
    ///
    /// This is the only per-leaf degradation this crate performs itself
    /// (§5.4 "非法 `ratio`" → clamp). Unknown leaf kinds are already
    /// resolved to [`LeafNodeV1::Unknown`] during parsing (see that
    /// variant's docs); invalid `cwd`/unknown `profile_id` are deliberately
    /// left untouched — see [`TermLeafV1`]'s docs.
    pub(crate) fn degrade_in_place(&mut self, report: &mut crate::DegradationReport) {
        match self {
            LayoutNodeV1::Split(split) => {
                if split.ratio > RATIO_PPM_MAX {
                    split.ratio = RATIO_PPM_MAX;
                    report.clamped_ratios += 1;
                }
                for child in &mut split.children {
                    child.degrade_in_place(report);
                }
            }
            LayoutNodeV1::Leaf(LeafNodeV1::Unknown) => {
                report.unknown_leaves += 1;
            }
            LayoutNodeV1::Leaf(LeafNodeV1::Term(leaf)) => {
                if leaf.last_command.chars().count() > MAX_LAST_COMMAND_CHARS {
                    // **Cleared and not shortened** (review row R1-24). What this
                    // field is for is a line the restored pane puts back on the
                    // prompt, and half of a command line is not a shorter command
                    // — it is a different one, standing under the reader's cursor
                    // with the Enter key one press away. A line nobody could have
                    // typed is dropped whole and said out loud.
                    leaf.last_command.clear();
                    report.dropped_commands += 1;
                }
                // **Dropped and the pane kept** (row 195): a record no build could have written
                // names no session the vendor could resume, and the pane comes back as its profile.
                if leaf
                    .agent
                    .as_ref()
                    .is_some_and(|agent| !agent.is_well_formed())
                {
                    leaf.agent = None;
                    report.dropped_agents += 1;
                }
                // **A launch no build could have written is unread, and the session kept** (row
                // 74): the resume runs with the vendor's defaults and the pane says so, which is
                // what a launch that could not be read does.
                if let Some(launch) = leaf
                    .agent
                    .as_mut()
                    .and_then(|agent| agent.launch.as_mut())
                    .filter(|launch| !launch.is_well_formed())
                {
                    **launch = AgentLaunchV1::unread();
                    report.unread_launches += 1;
                }
                // **Dropped and the pane kept** (schema 18): an id no build could have written is
                // no session the registry issued, and the pane comes back as a new one.
                if leaf
                    .session
                    .as_deref()
                    .is_some_and(|id| !session_id_is_well_formed(id))
                {
                    leaf.session = None;
                    report.dropped_sessions += 1;
                }
            }
            LayoutNodeV1::Leaf(_) => {}
        }
    }

    /// **Keep the leaves this budget can afford, in the tree's own order**
    /// (review row R4-9).
    ///
    /// Answers whether this node survives at all. A split keeps both children
    /// when both survive, becomes the survivor when one does, and does not
    /// survive when neither does — which is the only shape a two-child split can
    /// degrade into without inventing a node the file never held.
    ///
    /// Depth-first in document order, so what a reader keeps is the front of
    /// their own layout rather than an arbitrary half of it.
    pub(crate) fn prune_to_budget(&mut self, budget: &mut usize) -> bool {
        match self {
            LayoutNodeV1::Leaf(_) => {
                if *budget == 0 {
                    return false;
                }
                *budget -= 1;
                true
            }
            LayoutNodeV1::Split(split) => {
                let first = split.children[0].prune_to_budget(budget);
                let second = split.children[1].prune_to_budget(budget);
                match (first, second) {
                    (true, true) => true,
                    (true, false) => {
                        let kept = std::mem::replace(
                            &mut split.children[0],
                            Box::new(LayoutNodeV1::Leaf(LeafNodeV1::Unknown)),
                        );
                        *self = *kept;
                        true
                    }
                    (false, true) => {
                        let kept = std::mem::replace(
                            &mut split.children[1],
                            Box::new(LayoutNodeV1::Leaf(LeafNodeV1::Unknown)),
                        );
                        *self = *kept;
                        true
                    }
                    (false, false) => false,
                }
            }
        }
    }

    /// How many leaves this tree holds.
    pub(crate) fn leaf_count(&self) -> usize {
        match self {
            LayoutNodeV1::Leaf(_) => 1,
            LayoutNodeV1::Split(split) => {
                split.children[0].leaf_count() + split.children[1].leaf_count()
            }
        }
    }
}

/// **The longest line a restored pane will put back on its prompt** (review row
/// R1-24).
///
/// The field it bounds is written from what the terminal saw between one
/// `OSC 133;B` and the `C` after it, and a program printing those markers itself
/// decides both the marks and the text between them — so its length is a number
/// this build reads off a disk rather than one it chose. Two thousand characters
/// is well past any command a person types and well short of anything that costs
/// a frame; a line longer than it is dropped rather than shortened, because half
/// a command line is a different command line.
pub const MAX_LAST_COMMAND_CHARS: usize = 2_000;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::DegradationReport;

    fn leaf(kind: LeafNodeV1) -> Box<LayoutNodeV1> {
        Box::new(LayoutNodeV1::Leaf(kind))
    }

    fn term() -> LeafNodeV1 {
        LeafNodeV1::Term(TermLeafV1 {
            profile_id: "pwsh.exe".to_string(),
            cwd: "C:\\Users\\test".to_string(),
            manual_name: None,
            card_skip: 0,
            last_command: String::new(),
            agent: None,
            session: None,
        })
    }

    #[test]
    fn ratio_within_range_is_untouched() {
        let mut tree = LayoutNodeV1::Split(SplitNodeV1 {
            dir: SplitDirV1::Row,
            ratio: 500_000,
            children: [leaf(term()), leaf(term())],
        });
        let mut report = DegradationReport::default();
        tree.degrade_in_place(&mut report);
        assert_eq!(report.clamped_ratios, 0);
        let LayoutNodeV1::Split(split) = &tree else {
            unreachable!("tree was constructed as a split")
        };
        assert_eq!(split.ratio, 500_000);
    }

    #[test]
    fn illegal_ratio_clamps_to_max() {
        let mut tree = LayoutNodeV1::Split(SplitNodeV1 {
            dir: SplitDirV1::Col,
            ratio: 4_000_000,
            children: [leaf(term()), leaf(term())],
        });
        let mut report = DegradationReport::default();
        tree.degrade_in_place(&mut report);
        assert_eq!(report.clamped_ratios, 1);
        let LayoutNodeV1::Split(split) = &tree else {
            unreachable!("tree was constructed as a split")
        };
        assert_eq!(split.ratio, RATIO_PPM_MAX);
    }

    #[test]
    fn unknown_leaf_kind_parses_to_placeholder() {
        let raw = r#"{"kind":"quake_overlay","some_future_field":42}"#;
        let node: LeafNodeV1 = serde_json::from_str(raw).expect("unknown kind must still parse");
        assert_eq!(node, LeafNodeV1::Unknown);
    }

    #[test]
    fn nested_ratio_is_clamped_deep_in_the_tree() {
        let mut tree = LayoutNodeV1::Split(SplitNodeV1 {
            dir: SplitDirV1::Row,
            ratio: 300_000,
            children: [
                leaf(term()),
                Box::new(LayoutNodeV1::Split(SplitNodeV1 {
                    dir: SplitDirV1::Col,
                    ratio: u32::MAX,
                    children: [leaf(term()), leaf(term())],
                })),
            ],
        });
        let mut report = DegradationReport::default();
        tree.degrade_in_place(&mut report);
        assert_eq!(report.clamped_ratios, 1);
        let LayoutNodeV1::Split(outer) = &tree else {
            unreachable!("tree was constructed as a split")
        };
        let LayoutNodeV1::Split(inner) = outer.children[1].as_ref() else {
            unreachable!("second child was constructed as a split")
        };
        assert_eq!(inner.ratio, RATIO_PPM_MAX);
    }
}
