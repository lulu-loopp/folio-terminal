//! `session.json` v1 — docs/M2-persistence-schema-v1.md §3.

use serde::{Deserialize, Serialize};

use crate::layout::LayoutNodeV1;

/// Current `schema_version` for `session.json`.
///
/// v6 is the first bump that changes an existing field's *meaning* rather than adding one:
/// `profile_id` becomes a stable profile slug. See [`crate::migrate`]'s `migrate_session_v5_to_v6`
/// for the ruling and the one-time mapping. v7 adds `view` to a `files` leaf — which of the
/// column's two pages it was showing (R1). v8 adds a third shape to [`RecentSeedV1`] — a closed
/// tab that was one preview pane, identified by the file it was on — which is the one thing the
/// sessionless-tab slice (`docs/DESIGN.md` §7.1.6h) could not already write. **v9 is the one
/// `docs/M2-persistence-schema-v1.md` §3.1 has been promising since v1**: `window` becomes
/// `windows[]`, and the four keys that were about "the window" — its placement, its tab strip's
/// layout, its sidebar's width and its tabs — move inside a [`SessionWindowV1`] so a document can
/// hold more than one of them (`docs/DESIGN.md` §2.4 D 段). **v10 adds `card_skip` to a `term`
/// leaf** — where that pane's focus card aims its window, in rows above the tail (§7.1.6b′, user
/// ruling 2026-08-21), which is v7's shape on the other kind of leaf: a fact about the pane's
/// *shape* rather than its content, and one a reader sets once and expects to find again.
/// **v11 lets a preview row name a page as well as a file** (Web 预览块 W2 片③, user ruling
/// 2026-08-22): [`PreviewSourceV1`] joins the pane's `cur`, the pool row and [`RecentSeedV1::Preview`]
/// as the one field that says which of the two a string is.
///
/// # The plaintext clause (`docs/plans/web-preview/plan.md` §3, user ruling 2026-08-22)
///
/// **A page's URL is written verbatim** — scheme, host, port, path, **query and fragment** — into
/// this file and into `pins.json`, in the clear. Query and fragment are part of what was asked for
/// and therefore part of the row's identity (`bt_app::webnav::switcher_key` keys the switcher on
/// exactly this string), so a document that dropped them would restore a different page than the
/// one that was closed. The consequence is stated rather than hidden: **a URL carrying a session
/// token is stored in the clear**, and a restore whose token has expired lands on a login page,
/// which is the normal outcome and not a failure of this file.
/// **v12 adds `quake` to a window** (0.2 快捷终端, `docs/DESIGN.md` §7.54): whether this
/// paragraph describes the one window a global key summons rather than an ordinary one. It is v7's
/// and v10's shape at the level above them — a fact about the *window's kind* rather than about
/// what is in it, and one a reader sets once and expects to find again.
/// **v13 lets the summoned window remember a rectangle per display** (user ruling, next29):
/// [`SessionWindowV1::quake_placements`]. v12's note above says that window's `placement` is
/// "written and never read", and that stays true — what is read back is not the one corner the
/// window happened to be at when the program closed, but the rectangle the reader *arranged with
/// their own hand*, filed under the display they arranged it on. The two are different facts and
/// they are stored in different keys for that reason.
/// **v14 lets a pinned tab's shell bring back the last thing that was typed at it**
/// ([`crate::TermLeafV1::last_command`], `docs/DESIGN.md` §7.54).
/// **v15 adds `recent_folders`** (0.2 files column, user ruling 2026-09-05): the folders a reader
/// pointed a files column at, newest first, so the root menu can offer them back. It is a fact
/// about the *process* and not about one window — every window's root menu reads the one list — so
/// it sits beside [`SessionV1::recent`] at the top level, on that field's own argument.
/// **v16 lets a pane remember the agent it was running** ([`crate::TermLeafV1::agent`], 0.4.9
/// plan row 195): the vendor, the id that vendor resumes by, the folder and, when one was set, the
/// vendor's configuration folder — what the vendor's own resume command needs and nothing more.
/// **v17 lets that record carry the agent's launch words** ([`crate::AgentLaunchV1`], 0.4.10 plan
/// row 74): the flags the agent was started with that its vendor's resume does not bring back by
/// itself, so a session started with `--dangerously-skip-permissions` or `--model opus` comes back
/// the way it was started. **They are written in the clear**, as the plaintext clause above writes
/// a URL: they are the person's own command line, and the values that hold credentials are never
/// among them — inline `--settings`, `--mcp-config` or `--agents` JSON, and a Codex `-c` whose key
/// is not on its stated list of keys that hold none, are dropped and only their flag named (row
/// 74's R5 and review N2).
/// **v18 lets a pane keep its session id** ([`crate::TermLeafV1::session`], the session-identity
/// note's §2.7): the id the application's session registry issued the pane, so a restore can ask
/// the registry to readmit it. An identity and no secret: nothing a child is told to prove itself
/// is written.
pub const SESSION_SCHEMA_VERSION: u32 = 18;

/// **What a preview row's string names** — schema v11.
///
/// The one field that tells a path from a page. Everything else about the row is unchanged: a page
/// is listed, restored, deduplicated, pinned and put in the vault through the fields a file already
/// used, which is `docs/DESIGN.md` §7.7 ①'s "同一张表、同一个索引空间" said about the disk.
///
/// **`File` is the default and is not written**, so a document with no page in it is byte for byte
/// the document a v10 build wrote: every string a v10 build ever put in one of these fields was a
/// path, and a reader that guessed otherwise would hand `http://localhost:5173/` to a filesystem.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PreviewSourceV1 {
    /// A file on a disk — the only thing a preview row could name before v11.
    #[default]
    File,
    /// A page. The string is the normalised, whole URL; see the plaintext clause above.
    Url,
}

impl PreviewSourceV1 {
    /// Whether this is the historical answer, which is what `skip_serializing_if` asks.
    ///
    /// A method rather than a closure at each of the three fields, because "a document with no page
    /// in it writes the bytes it always wrote" is one promise and three copies of it is three
    /// chances for one field to start writing `"source": "file"` into every session on disk.
    #[must_use]
    pub fn is_file(&self) -> bool {
        matches!(self, Self::File)
    }
}

/// The theme mode a **pre-2026-08-29** session document carries.
///
/// Kept for the one job [`SessionV1::theme`] describes: reading a profile written before the theme
/// moved to `settings.json`. Nothing writes one any more, and `ThemeModeV1` is the type the rest of
/// the product says this in.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SessionThemeV1 {
    #[default]
    Dark,
    Light,
    System,
}

/// Focused cursor shape restored with the session.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SessionCursorStyleV1 {
    #[default]
    Bar,
    Block,
    Underline,
}

/// Where the tab strip rests: along the top edge, or down the side as a column.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SessionTabLayoutV1 {
    #[default]
    Horizontal,
    Vertical,
}

/// Resting width of the vertical sidebar: full labels, or collapsed to its icon rail.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SessionSidebarModeV1 {
    #[default]
    Expanded,
    Icons,
}

/// `session.json` v1 top-level structure — docs/M2-persistence-schema-v1.md §3.5.
///
/// **Everything left at this level is a fact about the *process*** (`docs/DESIGN.md` §2.4's own
/// question, asked of a file instead of a struct): the theme and the cursor shape are
/// `bt-render` statics that one process owns one of, and the vault is `App::recent` — the one
/// store pin, Recent and undo-close all read. Everything that is a fact about *a window* is in
/// [`SessionWindowV1`], once per window, because a document that kept them here could only ever
/// describe the last window to write it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SessionV1 {
    pub schema_version: u32,
    /// **Retired 2026-08-29 — read once, never written.** Added in schema v2 and expanded with
    /// `system` in schema v4; the store for the theme is now `settings.json`'s `theme_mode`, which
    /// is the only field either side of the Settings page can see (`docs/DESIGN.md` §7.46 ②).
    ///
    /// `Some` therefore means exactly one thing: **this document was written by a build from
    /// before that ruling**, and the mode in it is the choice that user has been looking at. The
    /// boot that reads it carries it into `settings.json` and stops writing the key, so the next
    /// document is `None` and the carry-forward can never fire twice on one profile.
    ///
    /// **No schema bump goes with this**, and that is deliberate rather than an omission: a
    /// migration step is structural and would have to *remove* the key, which is precisely the
    /// fact the carry-forward exists to read. The key's own presence is the version marker, and it
    /// is a better one than a number because it disappears by itself the first time the file is
    /// written. A build older than the ruling that read a document written after it would find no
    /// key and fall back to dark — a downgrade, which §1.3 rule 1 of the schema document already
    /// places out of scope.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub theme: Option<SessionThemeV1>,
    /// Added in schema v3; missing values degrade to the historical bar cursor.
    #[serde(default)]
    pub cursor_style: SessionCursorStyleV1,
    /// **Every window this process had open, in the order they opened** (schema v9).
    ///
    /// Empty is a first run, and it is the only spelling of one: a window with no tabs is not a
    /// window, so nothing that is open writes an empty entry here.
    pub windows: Vec<SessionWindowV1>,
    pub recent: Vec<RecentEntryV1>,
    /// **The folders a files column was pointed at, newest first** — schema v15
    /// (`docs/DESIGN.md` §7.5, user ruling 2026-09-05).
    ///
    /// At this level rather than inside a window for [`Self::recent`]'s reason said about a
    /// different list: the root menu of every column in every window offers the same folders, so a
    /// copy per window would be as many answers as there are windows to the question "where have I
    /// been".
    ///
    /// Empty is the ordinary first-run state and is not written, so a document from a reader who
    /// has opened no folder is byte for byte the document a v14 build wrote.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub recent_folders: Vec<RecentFolderV1>,
}

impl Default for SessionV1 {
    fn default() -> Self {
        Self {
            schema_version: SESSION_SCHEMA_VERSION,
            theme: None,
            cursor_style: SessionCursorStyleV1::Bar,
            windows: Vec::new(),
            recent: Vec::new(),
            recent_folders: Vec::new(),
        }
    }
}

/// **One folder a files column was pointed at, and when** — schema v15.
///
/// Two fields, and the absence of everything else is the design. There is no display name, because
/// the menu draws the last segment of the path and the path is here; there is no note about *how*
/// the folder was reached, because the list answers "where have I been" and a row reached by
/// `Browse…` is not a different place from the same row reached by a drop; and there is no flag
/// saying whether the folder is still on the disk, because that is a question about the disk now
/// rather than a fact about what happened, and the answer would be stale by the time it was read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecentFolderV1 {
    /// The folder, spelled the way the column was given it.
    pub path: String,
    /// When it was last opened, ISO 8601 UTC — [`RecentEntryV1::timestamp`]'s own format and its
    /// own argument: "3m ago" is computed when it is drawn, so what is stored is an instant and
    /// not a phrase about one.
    pub opened_at: String,
}

/// **One window** — schema v9's whole reason for existing.
///
/// The four keys that used to sit at the top level of the document, moved inside the thing they
/// were always about. `docs/M2-persistence-schema-v1.md` §3.1 wrote the promissory note in v1
/// ("多窗口落地时用 schema_version bump 把 window 升格为 windows[]") and named this as its
/// price; [`crate::migrate`]'s `migrate_session_v8_to_v9` is the one-time payment.
///
/// **What is here and what is not** is decided by one question asked of `WindowRuntime`'s 157
/// fields (`docs/DESIGN.md` §2.4): is this durable, and is it the window's? Placement, the tab
/// tree, which tab was on top, and the two halves of the rail's resting shape all answer yes to
/// both. A hover, a gesture, a menu and every cache answer no to the first. The theme and the
/// cursor answer no to the second — they are process statics, and they stay at the top level.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SessionWindowV1 {
    /// Where the window was and how big — see [`WindowStateV1`].
    #[serde(default)]
    pub placement: WindowStateV1,
    /// Where this window's tab strip rested. Per window from v9: two windows can stand with two
    /// different strips, and a document that recorded one of them recorded the other's as a lie.
    /// Missing values degrade to the horizontal strip, which is the only arrangement that existed
    /// before schema v5.
    #[serde(default)]
    pub tab_layout: SessionTabLayoutV1,
    /// And how wide this window's sidebar rested, on exactly the same terms.
    #[serde(default)]
    pub sidebar_mode: SessionSidebarModeV1,
    pub tabs: Vec<TabV1>,
    pub active_tab: u32,
    /// **Whether this is the window a global key summons** — schema v12
    /// (`docs/DESIGN.md` §7.54).
    ///
    /// The one fact about a window that is neither its placement nor its
    /// contents but its *kind*, and it has to be in the file for the reason
    /// every other durable window fact is: a reader who arranged a quake
    /// terminal and quit expects the next launch to have one, and a document
    /// that recorded only its tabs would bring it back as an ordinary window
    /// standing across the top of the screen.
    ///
    /// **Its placement is written and never read.** `placement` above says where
    /// the window was, because `window_snapshot` writes one paragraph for every
    /// window and does not special-case this one; but a summon computes its
    /// rectangle afresh from the monitor the pointer is over, every time, so the
    /// saved corner is a record and not an instruction. See
    /// `bt_app::quake::summoned_rect`.
    ///
    /// `#[serde(default)]` is `false`, which is what every window in every
    /// document before v12 was: the flag's absence and "an ordinary window" are
    /// the same sentence, so no v11 document has to be rewritten to mean what it
    /// already meant.
    #[serde(default, skip_serializing_if = "is_not_quake")]
    pub quake: bool,
    /// **The rectangles the reader put this window at, one per display** — schema v13
    /// (`docs/DESIGN.md` §7.54).
    ///
    /// Only the summoned window ever has any, and only a rectangle a **hand** made goes in: a
    /// summon computes a rectangle and puts the window there, and recording that would be the
    /// program remembering its own arithmetic. What is here is the answer to "the reader dragged
    /// it somewhere and sized it", which is a preference, and a preference that survives the
    /// program closing is what this file is for.
    ///
    /// **Per display, because that is the granularity the question has.** The rectangle above is
    /// deliberately not read back for this window because a person with two screens summons the
    /// terminal on the one they are working on now, not the one they were working on yesterday.
    /// That objection is about *which display*, and it disappears once the answer is filed under
    /// one: a reader who arranged the window on the wide screen gets their arrangement back on the
    /// wide screen, and the first summon on a display they have never arranged it on computes the
    /// default shape, exactly as before.
    ///
    /// Empty is the ordinary state and is not written, so a document from a reader who never moved
    /// the window is byte for byte the document a v12 build wrote.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub quake_placements: Vec<QuakePlacementV1>,
}

/// **One display, and the rectangle the reader arranged the summoned window at on it** — schema
/// v13.
///
/// Two fields, and the absence of the other three is the whole of the design. `maximized` is
/// absent because this window is never maximized — its shape *is* its rectangle, and a maximize
/// would throw that away for the one Windows keeps. `monitor_id` is here as the **key** rather
/// than as a remark, which is the difference between "the display it happened to be on" and "the
/// display this answer is about". And there is deliberately **no `dpi`**: [`WindowStateV1`] carries
/// one because a restore reads it to judge whether a layout must be recomputed, and nothing reads
/// one here — logical pixels are the unit that is already the same number at every scale, so a
/// rectangle arranged on a display keeps its size when that display's scale changes, which is what
/// "the size I chose" means.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuakePlacementV1 {
    /// Which display, by the name the platform layer answers with
    /// (`bt_platform::monitor_id_at`). Best-effort by that function's own promise: a name that no
    /// longer matches any display is a row nothing ever reads, and the summon computes its default
    /// shape as it would for a display it had never seen.
    pub monitor_id: String,
    /// Where the window stood on it, in logical pixels — [`WindowBoundsV1`]'s own unit.
    pub bounds: WindowBoundsV1,
}

/// Whether this window's kind is the one that is not written down.
///
/// [`PreviewSourceV1::is_file`]'s rule at the level above it: a document with no
/// quake window in it is byte for byte the document a v11 build wrote, so the
/// key appears only on the window it is true of.
#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "`skip_serializing_if` hands serde a reference to the field"
)]
fn is_not_quake(quake: &bool) -> bool {
    !*quake
}

impl SessionV1 {
    /// Read-time per-leaf degradation (§5.4 case 3: "文件可解析但字段不满足
    /// 不变量…逐叶降级,不因单叶损坏丢整棵树"). Currently this clamps
    /// out-of-range split ratios (see [`LayoutNodeV1::degrade_in_place`]);
    /// unknown leaf kinds already degraded to placeholders during parsing.
    /// `cwd`/`profile_id` validity is deliberately not checked here — see
    /// [`crate::layout::TermLeafV1`]'s docs for why that is the consumer's
    /// job, not this crate's.
    ///
    /// Returns a summary the caller can use to decide whether to surface a
    /// degradation banner (§5.3: "显式告警,绝不假装成功").
    pub fn degrade_in_place(&mut self) -> DegradationReport {
        let mut report = DegradationReport::default();
        // **The whole document is bounded before any of it is walked** (review
        // row R4-9). Every window here becomes a window on a screen, every tab a
        // tab strip entry, and every terminal leaf a `CreateProcess` — all of it
        // before the first frame — so the three counts are the three costs, and
        // the file is what says how large they are.
        if self.windows.len() > MAX_RESTORED_WINDOWS {
            report.dropped_windows = (self.windows.len() - MAX_RESTORED_WINDOWS) as u32;
            self.windows.truncate(MAX_RESTORED_WINDOWS);
        }
        let mut panes = MAX_RESTORED_PANES;
        for window in &mut self.windows {
            if window.tabs.len() > MAX_RESTORED_TABS_PER_WINDOW {
                report.dropped_tabs += (window.tabs.len() - MAX_RESTORED_TABS_PER_WINDOW) as u32;
                window.tabs.truncate(MAX_RESTORED_TABS_PER_WINDOW);
            }
            window.tabs.retain_mut(|tab| {
                let before = tab.root.leaf_count();
                if !tab.root.prune_to_budget(&mut panes) {
                    // Not one pane of this tab fits under what is left of the
                    // budget, and a tab with no tree is not a tab.
                    report.dropped_tabs += 1;
                    report.dropped_panes += before as u32;
                    return false;
                }
                report.dropped_panes += (before - tab.root.leaf_count()) as u32;
                true
            });
            // A tab index that named a tab which is no longer here is a strip
            // pointing past its own end; the first tab is the one every other
            // out-of-range index in this document degrades to.
            if window.active_tab as usize >= window.tabs.len() {
                window.active_tab = 0;
            }
            for tab in &mut window.tabs {
                tab.root.degrade_in_place(&mut report);
            }
        }
        report
    }
}

/// **The most windows one document may reopen** (review row R4-9).
///
/// A window is a top-level `HWND`, a swapchain and a message pump, so the
/// ceiling is on a real and expensive thing rather than on a number in a file.
/// Thirty-two is far past what anybody arranges by hand and far short of what
/// hurts.
pub const MAX_RESTORED_WINDOWS: usize = 32;

/// The most tabs one restored window may carry, on [`MAX_RESTORED_WINDOWS`]'
/// terms.
pub const MAX_RESTORED_TABS_PER_WINDOW: usize = 128;

/// **The most panes one document may reopen, across every window in it.**
///
/// The ceiling that actually matters, because a terminal pane is a ConPTY and a
/// child process: five hundred of them is a machine working hard, and it is the
/// number a hand-edited or repeated-block file has to get past before this build
/// starts refusing. Counted over the whole document in document order, so what
/// survives is the front of the reader's own arrangement.
pub const MAX_RESTORED_PANES: usize = 512;

/// Records what [`SessionV1::degrade_in_place`] had to fix, so a caller can
/// decide whether to surface a banner without this crate reaching into UI
/// concerns.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DegradationReport {
    pub clamped_ratios: u32,
    pub unknown_leaves: u32,
    /// Windows past [`MAX_RESTORED_WINDOWS`] that this document will not open.
    pub dropped_windows: u32,
    /// Tabs past [`MAX_RESTORED_TABS_PER_WINDOW`], plus every tab whose whole
    /// tree fell outside the pane budget.
    pub dropped_tabs: u32,
    /// Panes past [`MAX_RESTORED_PANES`] that this document will not spawn.
    pub dropped_panes: u32,
    /// Remembered command lines longer than
    /// [`crate::layout::MAX_LAST_COMMAND_CHARS`], which are cleared rather than
    /// shortened (review row R1-24).
    pub dropped_commands: u32,
    /// Agent records no build could have written (an id that is not UUID-shaped, an empty vendor
    /// or folder), dropped with the pane kept (row 195).
    pub dropped_agents: u32,
    /// Agent launches no build could have written (`unread` beside words), kept as unread with the
    /// record and the pane kept (row 74): the resume runs without them and the pane says so.
    pub unread_launches: u32,
    /// Pane session ids no build could have written (not thirty-two lowercase hex digits), dropped
    /// with the pane kept (schema 18): the pane comes back as a new session.
    pub dropped_sessions: u32,
}

impl DegradationReport {
    /// True when at least one leaf needed degrading.
    pub fn is_clean(&self) -> bool {
        self.clamped_ratios == 0
            && self.unknown_leaves == 0
            && self.dropped_windows == 0
            && self.dropped_tabs == 0
            && self.dropped_panes == 0
            && self.dropped_commands == 0
            && self.dropped_agents == 0
            && self.unread_launches == 0
            && self.dropped_sessions == 0
    }
}

/// **Where one window was** — docs/M2-persistence-schema-v1.md §3.1.
///
/// From v1 to v8 this was the document's one `window` key, singular and deliberately so; §3.1
/// said what would end that ("多窗口落地时用 schema_version bump 把 window 升格为 windows[]")
/// and v9 is it. The type did not have to change to make the step — a rectangle, a DPI, a
/// posture and a monitor were always facts about *a* window rather than about *the* window —
/// so it is the same four fields, now reached as [`SessionWindowV1::placement`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WindowStateV1 {
    pub bounds: WindowBoundsV1,
    /// Per-monitor DPI recorded at capture time, used on restore to judge
    /// whether the layout needs to be recomputed (§3.1).
    pub dpi: u32,
    pub maximized: bool,
    /// Best-effort monitor identifier (§3.1: "不保证跨驱动更新稳定"). Absent
    /// when no monitor could be identified at capture time.
    pub monitor_id: Option<String>,
}

impl Default for WindowStateV1 {
    fn default() -> Self {
        // A safe, unopinionated placeholder — not a product decision about
        // where new windows should appear. §3.1's clamp-to-visible-workarea
        // rule governs actual placement; this is only the fallback shape
        // when there is no prior session to read at all.
        Self {
            bounds: WindowBoundsV1 {
                x: 100,
                y: 100,
                width: 1280,
                height: 800,
            },
            dpi: 96,
            maximized: false,
            monitor_id: None,
        }
    }
}

/// Logical-pixel window rectangle (§3.1: "逻辑像素").
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct WindowBoundsV1 {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

/// One tab — docs/M2-persistence-schema-v1.md §3.5.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TabV1 {
    pub root: LayoutNodeV1,
    pub pinned: bool,
    /// Stable leaf ID of the focused pane within `root`.
    pub focused_leaf: String,
    /// What this tab's preview panes were showing, and which buffers it had
    /// open — the tab's **content section**.
    ///
    /// It is here rather than on the preview leaf because of red line L1: the
    /// layout tree is the solver's input and carries *geometry*, and the pin is
    /// the only thing about a preview pane that is geometry (see
    /// [`crate::layout::LeafNodeV1::Preview`]). Which file a pane was showing is
    /// content, and the pool it came out of belongs to the *tab* by the
    /// 2026-07-17 ruling (`docs/DESIGN.md` §7.1.3: one buffer per file per tab,
    /// so a file open in two panes cannot fork). Both facts therefore have to
    /// sit beside the tree rather than inside it, and this is that place.
    ///
    /// Additive, and absent when there is nothing to say: every document
    /// written before this field still reads, and every tab without a preview
    /// pane still writes exactly the bytes it used to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preview: Option<TabPreviewV1>,
}

/// `tab.preview` — see [`TabV1::preview`].
///
/// **Paths and names only. No content, and no dirty bit.** That is the same
/// honesty `session.json` already practises about scrollback ("不存输出历史"):
/// a restored pane must not pretend nothing happened, so unsaved edits die with
/// the process and the pane comes back showing the file as it is on disk. A
/// dirty buffer is not lost quietly on the way — the three dirty gates
/// (`docs/DESIGN.md` §7.1.3) name every one of them before the app shuts.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TabPreviewV1 {
    /// One entry per preview leaf of `root`, in tree order.
    pub panes: Vec<PreviewPaneV1>,
    /// The tab's shared buffer pool, oldest first — the *history* the filename
    /// switcher lists. A superset of what the panes are showing: a buffer the
    /// user browsed away from is still in the pool, and dropping it here would
    /// make the switcher shorter after every restart.
    pub pool: Vec<PreviewPoolEntryV1>,
}

/// One preview pane and the file it was showing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreviewPaneV1 {
    /// Which leaf of `root` this is, as the positional `leaf-N` token
    /// [`TabV1::focused_leaf`] already uses — the in-order index of the leaf in
    /// the saved tree.
    ///
    /// A token rather than a bare position in this list, because this list is
    /// *outside* the tree: a term or files leaf is paired with its seat by where
    /// it sits in the tree the file carries, and a section standing beside the
    /// tree has no such position to be read from. Nothing on disk names a
    /// runtime seat id (§3.2) and nothing should; the in-order index is a
    /// function of the same tree shape the file already carries, so it cannot
    /// point outside it.
    pub leaf: String,
    /// The file — or, from schema v11, the page — this pane was showing, or
    /// `null` for a pane that was showing nothing. Written rather than omitted:
    /// an empty preview pane is a pane, and a reader that inferred it from a
    /// missing row could not tell it from a pane the writer forgot.
    pub cur: Option<String>,
    /// Which of the two [`Self::cur`] is (schema v11).
    ///
    /// Beside `cur` rather than inside it, because that is what keeps this
    /// section the shape it has always been: a pane row is `{leaf, cur}` and
    /// still is, and a document with no page in it is byte for byte the document
    /// a v10 build wrote. See [`PreviewSourceV1`], and the plaintext clause on
    /// [`SESSION_SCHEMA_VERSION`] for what a URL here carries.
    #[serde(default, skip_serializing_if = "PreviewSourceV1::is_file")]
    pub cur_source: PreviewSourceV1,
    /// **Which branches this pane's commit graph was of** (T2/T3, v2 ③).
    ///
    /// Here rather than on the preview *leaf* for [`TabV1::preview`]'s own
    /// reason: red line L1 keeps the layout tree to geometry, and a filter is not
    /// geometry — it is what the pane was looking at, which is content and
    /// therefore belongs in this section beside `cur`.
    ///
    /// **Durable, unlike everything else a graph seat holds.** A scroll, an
    /// expansion and a comparison are glances at a history that may have moved
    /// on; "show me these branches" is a question about the repository, and it is
    /// as true after a restart as it was before. It survives even though the
    /// *document* does not — `session.json` has no vocabulary for a git-backed
    /// buffer, so a graph is not reopened by a restore — because the pane is
    /// named either way, and a reader who opens the graph again in that pane
    /// finds the filter they left rather than a page of every branch.
    ///
    /// Additive and absent when nothing was filtered, so every document written
    /// before this field still reads and every pane that never touched the filter
    /// still writes exactly the bytes it used to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub graph: Option<GraphFilterV1>,
}

/// `pane.graph` — see [`PreviewPaneV1::graph`].
///
/// The three fields the filter menu sets, in its own vocabulary rather than
/// git's: `branches` is a list of local branch **names** and not the rev
/// arguments they are turned into, because the arguments are a fact about how
/// this build spells a question to git and the names are a fact about what the
/// reader chose. A file carrying `--branches --tags HEAD` would be a session
/// remembering an implementation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GraphFilterV1 {
    /// The branches picked by hand. **Empty is "all branches"**, which is what
    /// an unfiltered graph shows — see the runtime type for why that is the only
    /// honest reading of an empty list here.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub branches: Vec<String>,
    /// Whether remote-tracking names were shown. Defaulted **true**, because the
    /// resting state of a checkbox reading "Show remote branches" is ticked and a
    /// document written before this field describes a graph that was showing
    /// them.
    #[serde(default = "yes")]
    pub remotes: bool,
    /// Whether tags were, on the same footing.
    #[serde(default = "yes")]
    pub tags: bool,
}

/// `true`, as a function serde can name.
///
/// A `#[serde(default)]` on a `bool` gives `false`, and both of the flags above
/// rest at `true` — so the derive would read every document written before them
/// as a graph with its two checkboxes cleared, which is not the graph anybody
/// was looking at.
const fn yes() -> bool {
    true
}

/// One buffer in a tab's shared preview pool.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreviewPoolEntryV1 {
    pub path: String,
    /// The display name the pane's head and the switcher print. Stored rather
    /// than re-derived, for the same reason `files` leaves store their root:
    /// this crate does not own a path grammar, and a name split off a path by a
    /// rule that drifts is a switcher row labelled differently after a restart.
    ///
    /// **A page's name is its title**, on exactly those terms: it is not derived
    /// from the URL, because the two are different sentences and the title is
    /// the one the switcher lists.
    pub name: String,
    /// Which of the two [`Self::path`] is (schema v11) — see [`PreviewSourceV1`].
    #[serde(default, skip_serializing_if = "PreviewSourceV1::is_file")]
    pub source: PreviewSourceV1,
}

/// One `recent` entry — docs/M2-persistence-schema-v1.md §3.5, deduped by
/// `profile_id+cwd+manual_name` per `docs/DESIGN.md` §7.1.4 (the dedup key
/// itself is computed by the caller and carried in `key`; this crate does
/// not recompute or validate it, matching the "seed/locus" split it neither
/// owns nor interprets).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RecentEntryV1 {
    pub key: String,
    pub seed: RecentSeedV1,
    /// ISO-8601, kept as an opaque string (§3.5: "含时间戳"; this crate has
    /// no reason to parse it — only the age-based Recent eviction policy,
    /// which is a call-site concern per §7#6, would need to).
    pub timestamp: String,
    /// The files this tab's preview panes were showing when it was closed, in
    /// tree order — 裁决 10 (2026-08-12).
    ///
    /// **The bug this closes is a named one.** `docs/DESIGN.md` §7.1.4 already
    /// records what happens when a leaf kind is left out of the vault: a
    /// files-only tab came back through the shutdown prompt and could not be
    /// reached by Ctrl+Shift+T — two doors onto one store with one of them
    /// broken. Now that the session file brings a preview pane back
    /// ([`TabV1::preview`]), an entry that did not carry it would be that same
    /// asymmetry a second time, in the same store, for the same reason.
    ///
    /// A list of places and nothing else. Recent is a *launcher*: it restores
    /// the places you were, not a layout — the pool regrows on demand and the
    /// pins are not promises anyone made about a closed tab.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub previews: Vec<RecentPreviewV1>,
}

/// One thing a closed tab's preview pane was on — **a file, spelled as the bare
/// string it has always been, or a page** (schema v11).
///
/// The discriminator here is the element's *shape* and not a field beside it,
/// which is the opposite of [`RecentSeedV1::Preview`]'s choice one field over.
/// Both are the same rule applied to two different forms: keep what the file
/// already says, and add only the word that says which. A seed is an object that
/// already had a `path` key, so the word goes beside it; this is a list of bare
/// strings, so the word is *that a page is not a bare string*. The result either
/// way is that **every row on every disk is byte for byte what it was** — no
/// migration step, no rewritten list, and a v10 build reading a v11 vault meets a
/// shape it cannot read rather than a path it would hand to a filesystem.
///
/// `untagged`, and the two arms cannot be confused: a JSON string and a JSON
/// object are disjoint.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum RecentPreviewV1 {
    /// A file on a disk — `"D:\\work\\notes.md"`.
    File(String),
    /// A page — `{ "url": "http://localhost:5173/app?tab=logs" }`. See the
    /// plaintext clause on [`SESSION_SCHEMA_VERSION`] for what that string may
    /// carry.
    Page { url: String },
}

impl RecentPreviewV1 {
    /// The string this row names, whichever of the two it is.
    #[must_use]
    pub fn target(&self) -> &str {
        match self {
            Self::File(path) => path,
            Self::Page { url } => url,
        }
    }
}

/// `docs/DESIGN.md` §7.1.4: "Recent 条目 = 终端 seed **或** files 场所" — the
/// spec names two possible shapes for the `seed` object (`docs/M2-persistence-schema-v1.md`
/// §3.5 shows only `"seed": {...}` without pinning the internal shape, deferring
/// to `DESIGN.md`'s own description of what a term seed and a files locus each
/// contain: `term 叶 seed{profile_id,cwd,手动名}` and `files 叶{root,...}`).
/// Tagged the same way as [`crate::layout::LeafNodeV1`] for the same reason:
/// it mirrors the content kinds a Recent entry can come from.
///
/// **The third shape arrived with schema v8** and it arrived because the tab it
/// names now exists: `docs/DESIGN.md` §7.1.6h makes a lone preview pane a tab of
/// its own, identified by the file it is on. Without a seed for it, closing such
/// a tab would put nothing in the vault — and the `seed` module's own header
/// records exactly what that costs: "a files-only tab that could be restored by
/// the shutdown prompt but not by Ctrl+Shift+T would be two doors onto one store
/// with one of them broken."
///
/// The **version** is bumped rather than the variant merely added, because this
/// enum has no `#[serde(other)]` arm: a v7 reader handed `"kind": "preview"`
/// would fail the whole document, and the version is what makes it refuse for
/// the right reason (§5.4's future-version refusal) rather than report a corrupt
/// file. Nothing in an existing document changes, so the step itself carries no
/// field work — see [`crate::migrate`]'s `migrate_session_v7_to_v8`.
///
/// **The fourth shape arrived with schema v9**, by the same sentence a third
/// time: multiwindow slice D made *a window* a thing that can be closed, so the
/// vault owes it a row for the reason it owes one to every other shape a close
/// can take. It rides the version step `windows[]` was already paying for, and
/// the future-version refusal above is why it may.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RecentSeedV1 {
    Term {
        profile_id: String,
        cwd: String,
        manual_name: Option<String>,
    },
    Files {
        root: String,
    },
    /// The file a lone preview pane was showing (§7.1.6h).
    ///
    /// A path and nothing else, on [`TabPreviewV1`]'s own ruling: a restored
    /// preview shows the file as it is on disk, so there is no view, no scroll
    /// and no dirty bit here to be a promise nobody can keep.
    ///
    /// **The fifth shape is not a fifth variant** (schema v11, user ruling
    /// 2026-08-22): a page closes exactly as a file does, so it is this row with
    /// [`Self::Preview::source`] saying which of the two the string is. Without
    /// it, closing a web tab would be the one close in this window with no way
    /// back — which is the asymmetry this whole enum exists to prevent, said a
    /// fourth time. The field is named `source` and not `kind` because `kind` is
    /// already this enum's own serde tag.
    Preview {
        path: String,
        #[serde(default, skip_serializing_if = "PreviewSourceV1::is_file")]
        source: PreviewSourceV1,
    },
    /// **A whole window that was closed** (multiwindow slice D, 2026-08-19 ruling
    /// ②: 关一扇非最后的窗不弹提示,该窗的种子进 Recent).
    ///
    /// Closing a tab has always filled the vault, and closing a window closes
    /// every tab in it — so without this shape the one gesture that can throw
    /// away six tabs at once would be the only one with no way back, which is
    /// the asymmetry this whole store exists to prevent. One row rather than
    /// six, because what the reader lost was a window and "重开丢的窗从 Recent
    /// 一步找回" is one step.
    ///
    /// **The seeds of its tabs, and nothing else** — not the tree, not the
    /// rectangle, not the rail. That is [`RecentEntryV1`]'s own standing rule
    /// said about a bigger object: "Recent is a *launcher*: it restores the
    /// places you were, not a layout", which is already why a closed files tab
    /// forgets its column width. A window taken back out of the vault opens
    /// where a new window opens, holding the places its tabs stood in.
    ///
    /// Recursive rather than a flat list of three-field rows, so that the shapes
    /// a window's tabs can be are *by construction* the shapes a tab can be:
    /// a fourth kind of tab would otherwise have to be added here a second time,
    /// and the copy that drifts is the one nothing draws.
    Window {
        seeds: Vec<RecentSeedV1>,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_session_is_empty_at_current_version() {
        let defaults = SessionV1::default();
        assert_eq!(defaults.schema_version, SESSION_SCHEMA_VERSION);
        assert_eq!(
            defaults.theme, None,
            "the theme is `settings.json`'s; a session written today names none"
        );
        assert_eq!(defaults.cursor_style, SessionCursorStyleV1::Bar);
        assert!(
            defaults.windows.is_empty(),
            "no windows at all is how a first run spells itself (schema v9)"
        );
        assert!(defaults.recent.is_empty());
    }

    /// RED GATE (coordinator ruling 2026-08-29, `docs/DESIGN.md` §7.46 ②) — the
    /// retired key is **absent** from what is written and **believed** in what is
    /// read.
    ///
    /// Both halves are the carry-forward's, and they fail in opposite
    /// directions: a key still written makes a second store, and a key not read
    /// takes the theme away from every profile that predates the ruling.
    #[test]
    fn the_retired_theme_key_is_not_written_and_is_still_read() {
        let written = serde_json::to_value(SessionV1::default()).expect("a session serializes");
        assert!(
            written.get("theme").is_none(),
            "a session written today carries no theme key: {written}"
        );

        let old_document = serde_json::json!({
            "schema_version": SESSION_SCHEMA_VERSION,
            "theme": "light",
            "cursor_style": "bar",
            "windows": [],
            "recent": [],
        });
        let read: SessionV1 =
            serde_json::from_value(old_document).expect("a pre-ruling document still parses");
        assert_eq!(
            read.theme,
            Some(SessionThemeV1::Light),
            "the choice a profile written before the ruling holds is the one it has been showing"
        );
    }

    /// The window record's own defaults, which are what a hand-authored document
    /// with only `tabs` in it degrades to.
    #[test]
    fn a_window_record_defaults_to_the_arrangement_that_predates_the_fields() {
        let window = SessionWindowV1::default();
        assert_eq!(window.tab_layout, SessionTabLayoutV1::Horizontal);
        assert_eq!(window.sidebar_mode, SessionSidebarModeV1::Expanded);
        assert_eq!(window.placement, WindowStateV1::default());
        assert_eq!(window.active_tab, 0);
        assert!(window.tabs.is_empty());
    }

    #[test]
    fn degrade_in_place_reports_clean_when_nothing_wrong() {
        let mut session = SessionV1::default();
        session.windows.push(SessionWindowV1 {
            tabs: vec![TabV1 {
                root: LayoutNodeV1::Leaf(crate::layout::LeafNodeV1::Term(
                    crate::layout::TermLeafV1 {
                        profile_id: "pwsh.exe".to_string(),
                        cwd: "C:\\".to_string(),
                        manual_name: None,
                        card_skip: 0,
                        last_command: String::new(),
                        agent: None,
                        session: None,
                    },
                )),
                pinned: false,
                focused_leaf: "leaf-0".to_string(),
                preview: None,
            }],
            ..SessionWindowV1::default()
        });
        let report = session.degrade_in_place();
        assert!(report.is_clean());
    }

    /// PIN (multiwindow slice D) — **the second window's tree is degraded too.**
    ///
    /// The walk gained a level when the document did, and a walk that stopped at
    /// the first window would leave every later one's out-of-range ratio on the
    /// disk it came from — silently, because a clamp that does not happen looks
    /// exactly like a document that never needed one.
    ///
    /// Red gate: iterate `self.windows.first_mut()` instead of `&mut
    /// self.windows` and the count below is 1.
    #[test]
    fn every_window_is_degraded_and_not_only_the_first() {
        let leaf = || {
            Box::new(LayoutNodeV1::Leaf(crate::layout::LeafNodeV1::Files(
                crate::layout::FilesLeafV1 {
                    root: "D:\\".to_string(),
                    open: Vec::new(),
                    sel: None,
                    width: 260,
                    view: crate::layout::FilesViewV1::Files,
                    remotes_open: false,
                },
            )))
        };
        let split = |ratio: u32| {
            LayoutNodeV1::Split(crate::layout::SplitNodeV1 {
                dir: crate::layout::SplitDirV1::Row,
                ratio,
                children: [leaf(), leaf()],
            })
        };
        let mut session = SessionV1::default();
        for ratio in [u32::MAX, 4_000_000] {
            session.windows.push(SessionWindowV1 {
                tabs: vec![TabV1 {
                    root: split(ratio),
                    pinned: false,
                    focused_leaf: "leaf-0".to_string(),
                    preview: None,
                }],
                ..SessionWindowV1::default()
            });
        }
        let report = session.degrade_in_place();
        assert_eq!(
            report.clamped_ratios, 2,
            "one clamp per window, not one clamp for the first one"
        );
    }

    /// One terminal leaf, with whatever line it claims to have last run.
    fn term_leaf(last_command: &str) -> LayoutNodeV1 {
        LayoutNodeV1::Leaf(crate::layout::LeafNodeV1::Term(crate::layout::TermLeafV1 {
            profile_id: "pwsh".to_string(),
            cwd: String::new(),
            manual_name: None,
            card_skip: 0,
            last_command: last_command.to_string(),
            agent: None,
            session: None,
        }))
    }

    fn one_tab(root: LayoutNodeV1) -> TabV1 {
        TabV1 {
            root,
            pinned: false,
            focused_leaf: "leaf-0".to_string(),
            preview: None,
        }
    }

    /// RED (review row R4-9) — **a document cannot ask this build to open more
    /// panes than it will open.**
    ///
    /// Every terminal leaf here becomes a `CreateProcess` before the first frame,
    /// so the number of them is a cost the file gets to name and nothing checked
    /// it. The tree below is one window of one tab holding four times the whole
    /// document's pane budget, which is the cheapest shape that can state the
    /// property; a real oversized file states it with thousands of tabs.
    ///
    /// Red gate: delete the `prune_to_budget` call and the count below is the
    /// file's own, not the ceiling.
    #[test]
    fn a_document_never_opens_more_panes_than_the_ceiling() {
        let mut root = term_leaf("");
        for _ in 0..(MAX_RESTORED_PANES * 4 - 1) {
            root = LayoutNodeV1::Split(crate::layout::SplitNodeV1 {
                dir: crate::layout::SplitDirV1::Row,
                ratio: 500_000,
                children: [Box::new(term_leaf("")), Box::new(root)],
            });
        }
        let mut session = SessionV1 {
            windows: vec![SessionWindowV1 {
                tabs: vec![one_tab(root)],
                ..SessionWindowV1::default()
            }],
            ..SessionV1::default()
        };

        let report = session.degrade_in_place();
        let kept: usize = session.windows[0]
            .tabs
            .iter()
            .map(|tab| tab.root.leaf_count())
            .sum();
        assert_eq!(kept, MAX_RESTORED_PANES, "the ceiling is what is opened");
        assert_eq!(report.dropped_panes, (MAX_RESTORED_PANES * 3) as u32);
        assert!(!report.is_clean(), "and it is reported rather than silent");
    }

    /// RED (review row R4-9) — **windows and tabs are bounded too, and a tab
    /// index that outlived its tab comes back to the first one.**
    #[test]
    fn windows_and_tabs_are_bounded_and_the_active_index_follows() {
        let mut session = SessionV1 {
            windows: (0..MAX_RESTORED_WINDOWS + 3)
                .map(|_| SessionWindowV1 {
                    tabs: (0..MAX_RESTORED_TABS_PER_WINDOW + 5)
                        .map(|_| one_tab(term_leaf("")))
                        .collect(),
                    active_tab: MAX_RESTORED_TABS_PER_WINDOW as u32 + 4,
                    ..SessionWindowV1::default()
                })
                .collect(),
            ..SessionV1::default()
        };

        let report = session.degrade_in_place();
        assert_eq!(session.windows.len(), MAX_RESTORED_WINDOWS);
        assert_eq!(report.dropped_windows, 3);
        assert!(
            session
                .windows
                .iter()
                .all(|window| window.tabs.len() <= MAX_RESTORED_TABS_PER_WINDOW),
            "no window keeps more tabs than the ceiling"
        );
        assert!(
            session
                .windows
                .iter()
                .all(|window| (window.active_tab as usize) < window.tabs.len().max(1)),
            "and none of them points past its own strip"
        );
    }

    /// RED (review row R1-24) — **a remembered command line longer than anybody
    /// types is dropped, not shortened.**
    ///
    /// The field is written from the text a program printed between its own
    /// `OSC 133` marks, so its length is a number this build reads off a disk. It
    /// is restored by being *typed into the reader's prompt*, which is what makes
    /// the bound about more than memory.
    ///
    /// Red gate: remove the clear in `LayoutNodeV1::degrade_in_place` and the
    /// leaf comes back carrying every character of it.
    #[test]
    fn a_remembered_line_nobody_could_have_typed_is_dropped() {
        let forged = "echo ".to_owned() + &"A".repeat(crate::layout::MAX_LAST_COMMAND_CHARS);
        let mut session = SessionV1 {
            windows: vec![SessionWindowV1 {
                tabs: vec![
                    one_tab(term_leaf(&forged)),
                    one_tab(term_leaf("cargo build")),
                ],
                ..SessionWindowV1::default()
            }],
            ..SessionV1::default()
        };

        let report = session.degrade_in_place();
        let lines: Vec<String> = session.windows[0]
            .tabs
            .iter()
            .map(|tab| match &tab.root {
                LayoutNodeV1::Leaf(crate::layout::LeafNodeV1::Term(leaf)) => {
                    leaf.last_command.clone()
                }
                other => panic!("a term leaf, not {other:?}"),
            })
            .collect();
        assert_eq!(
            lines,
            vec![String::new(), "cargo build".to_owned()],
            "the impossible one is cleared and the ordinary one is untouched"
        );
        assert_eq!(report.dropped_commands, 1);
    }

    /// One terminal leaf carrying `agent`.
    fn agent_leaf(agent: Option<crate::layout::AgentRecordV1>) -> LayoutNodeV1 {
        LayoutNodeV1::Leaf(crate::layout::LeafNodeV1::Term(crate::layout::TermLeafV1 {
            agent: agent.map(Box::new),
            ..match term_leaf("") {
                LayoutNodeV1::Leaf(crate::layout::LeafNodeV1::Term(leaf)) => leaf,
                _ => unreachable!("term_leaf builds a term leaf"),
            }
        }))
    }

    fn claude_record(resume_id: &str) -> crate::layout::AgentRecordV1 {
        crate::layout::AgentRecordV1 {
            vendor: "claude-code".to_owned(),
            resume_id: resume_id.to_owned(),
            cwd: "C:\\work".to_owned(),
            home: None,
            launch: None,
        }
    }

    fn agents_of(session: &SessionV1) -> Vec<Option<crate::layout::AgentRecordV1>> {
        session.windows[0]
            .tabs
            .iter()
            .map(|tab| match &tab.root {
                LayoutNodeV1::Leaf(crate::layout::LeafNodeV1::Term(leaf)) => {
                    leaf.agent.as_deref().cloned()
                }
                other => panic!("a term leaf, not {other:?}"),
            })
            .collect()
    }

    /// RED (row 195) — **a pane's agent record crosses the disk and back, and a pane without one
    /// writes the bytes it always wrote.**
    ///
    /// MUTATION: drop `skip_serializing_if` from `TermLeafV1::agent` and the second assertion goes
    /// red (every pane grows an `"agent": null`); drop the field and the first does.
    #[test]
    fn an_agent_record_round_trips_and_a_pane_without_one_writes_no_key() {
        let record = crate::layout::AgentRecordV1 {
            home: Some("D:\\accounts\\second".to_owned()),
            ..claude_record("0f8b6a2e-3c1d-4e5f-9a7b-1c2d3e4f5a6b")
        };
        let session = SessionV1 {
            windows: vec![SessionWindowV1 {
                tabs: vec![
                    one_tab(agent_leaf(Some(record.clone()))),
                    one_tab(agent_leaf(None)),
                ],
                ..SessionWindowV1::default()
            }],
            ..SessionV1::default()
        };
        let text = serde_json::to_string(&session).expect("a session serialises");
        let back: SessionV1 = serde_json::from_str(&text).expect("and reads back");
        assert_eq!(agents_of(&back), vec![Some(record), None]);
        assert_eq!(
            text.matches("\"agent\"").count(),
            1,
            "only the pane with an agent says so: {text}"
        );
    }

    /// RED (row 195) — **a record no build could have written is dropped on the way in, and its
    /// pane is kept.** The id is the one thing the vendor's resume command is handed, and an id of
    /// any shape but a UUID's names no session either vendor files.
    ///
    /// MUTATION: drop the agent arm of `LayoutNodeV1::degrade_in_place` and the forged record comes
    /// back whole.
    #[test]
    fn an_agent_record_whose_id_is_not_a_uuid_is_dropped_and_its_pane_kept() {
        let mut session = SessionV1 {
            windows: vec![SessionWindowV1 {
                tabs: vec![
                    one_tab(agent_leaf(Some(claude_record(
                        "--dangerously-skip-permissions",
                    )))),
                    one_tab(agent_leaf(Some(claude_record(
                        "0f8b6a2e-3c1d-4e5f-9a7b-1c2d3e4f5a6b",
                    )))),
                ],
                ..SessionWindowV1::default()
            }],
            ..SessionV1::default()
        };
        let report = session.degrade_in_place();
        assert_eq!(
            agents_of(&session),
            vec![
                None,
                Some(claude_record("0f8b6a2e-3c1d-4e5f-9a7b-1c2d3e4f5a6b"))
            ]
        );
        assert_eq!(report.dropped_agents, 1);
        assert_eq!(session.windows[0].tabs.len(), 2, "both panes are kept");
    }

    /// A one-pane terminal leaf whose session id is `session`.
    fn session_leaf(session: Option<&str>) -> LayoutNodeV1 {
        LayoutNodeV1::Leaf(crate::layout::LeafNodeV1::Term(crate::layout::TermLeafV1 {
            session: session.map(str::to_owned),
            ..match term_leaf("") {
                LayoutNodeV1::Leaf(crate::layout::LeafNodeV1::Term(leaf)) => leaf,
                _ => unreachable!("term_leaf builds a term leaf"),
            }
        }))
    }

    fn sessions_of(session: &SessionV1) -> Vec<Option<String>> {
        session.windows[0]
            .tabs
            .iter()
            .map(|tab| match &tab.root {
                LayoutNodeV1::Leaf(crate::layout::LeafNodeV1::Term(leaf)) => leaf.session.clone(),
                other => panic!("a term leaf, not {other:?}"),
            })
            .collect()
    }

    /// RED (C1; the session-identity note's §2.7, schema 18) — **a pane's session id crosses the
    /// disk and back, a pane without one writes no key, and an id no build could have written is
    /// dropped on the way in with its pane kept**: the registry spells an id as thirty-two
    /// lowercase hex digits, and an id of any other spelling — upper case, short, a UUID's dashes
    /// — is no session it issued.
    ///
    /// MUTATIONS: drop the session arm of `LayoutNodeV1::degrade_in_place` and the forged ids come
    /// back; drop `skip_serializing_if` from `TermLeafV1::session` and a pane without one grows a
    /// `"session": null`.
    #[test]
    fn a_panes_session_id_round_trips_and_one_no_build_wrote_is_dropped_with_its_pane_kept() {
        const ISSUED: &str = "0123456789abcdef0123456789abcdef";
        let written = SessionV1 {
            windows: vec![SessionWindowV1 {
                tabs: vec![
                    one_tab(session_leaf(Some(ISSUED))),
                    one_tab(session_leaf(None)),
                ],
                ..SessionWindowV1::default()
            }],
            ..SessionV1::default()
        };
        let text = serde_json::to_string(&written).expect("a session serialises");
        let back: SessionV1 = serde_json::from_str(&text).expect("and reads back");
        assert_eq!(sessions_of(&back), vec![Some(ISSUED.to_owned()), None]);
        assert_eq!(
            text.matches("\"session\"").count(),
            1,
            "only the pane with an id says so: {text}"
        );
        let mut forged = SessionV1 {
            windows: vec![SessionWindowV1 {
                tabs: vec![
                    one_tab(session_leaf(Some("0123456789ABCDEF0123456789ABCDEF"))),
                    one_tab(session_leaf(Some("0123456789abcdef"))),
                    one_tab(session_leaf(Some("01234567-89ab-cdef-0123-456789abcdef"))),
                    one_tab(session_leaf(Some(ISSUED))),
                ],
                ..SessionWindowV1::default()
            }],
            ..SessionV1::default()
        };
        let report = forged.degrade_in_place();
        assert_eq!(
            sessions_of(&forged),
            vec![None, None, None, Some(ISSUED.to_owned())]
        );
        assert_eq!(report.dropped_sessions, 3);
        assert_eq!(forged.windows[0].tabs.len(), 4, "every pane is kept");
    }

    /// The keys of the JSON object at `value`, sorted.
    fn keys_of(value: &serde_json::Value) -> Vec<String> {
        let mut keys: Vec<String> = value
            .as_object()
            .expect("an object")
            .keys()
            .cloned()
            .collect();
        keys.sort();
        keys
    }

    /// RED (row 74, T9) — **the agent record's keys are v17's, and v17's only**: the guard row 68
    /// asks of every key set (a key changes only with a schema bump). Every key a record can write
    /// is written here — a launch that carried words and named a dropped flag, and one that could
    /// not be read — and the sets are pinned beside the version they belong to. v18 added the
    /// pane's `session` beside the record and left the record's keys as they were.
    ///
    /// MUTATIONS: leave `SESSION_SCHEMA_VERSION` at 16 (plant `plant-74-no-bump.py`) — the first
    /// assertion goes red; rename a launch key — the key-set assertions do.
    #[test]
    fn the_v17_agent_record_writes_the_pinned_keys() {
        assert_eq!(
            SESSION_SCHEMA_VERSION, 18,
            "the launch keys below are v17's, kept at v18: a new key is a new version"
        );
        let carried = crate::layout::AgentRecordV1 {
            home: Some("D:\\accounts\\second".to_owned()),
            launch: Some(Box::new(crate::layout::AgentLaunchV1 {
                args: vec!["--model".to_owned(), "opus".to_owned()],
                dropped: vec!["-w".to_owned()],
                unread: false,
            })),
            ..claude_record("0f8b6a2e-3c1d-4e5f-9a7b-1c2d3e4f5a6b")
        };
        let written = serde_json::to_value(&carried).expect("a record serialises");
        assert_eq!(
            keys_of(&written),
            ["cwd", "home", "launch", "resume_id", "vendor"]
        );
        assert_eq!(keys_of(&written["launch"]), ["args", "dropped"]);
        let unread = serde_json::to_value(crate::layout::AgentLaunchV1::unread())
            .expect("a launch serialises");
        assert_eq!(keys_of(&unread), ["unread"]);
        assert_eq!(unread["unread"], serde_json::json!(true));
        let back: crate::layout::AgentRecordV1 =
            serde_json::from_value(written).expect("and reads back");
        assert_eq!(back, carried);
    }

    /// RED (row 74) — **a launch no build could have written is read as unread, and the session it
    /// rides on is kept**: the resume still runs, with the vendor's defaults, and the pane says it
    /// came back without its launch arguments.
    ///
    /// MUTATION: drop the launch arm of `LayoutNodeV1::degrade_in_place` — the forged launch comes
    /// back with its words.
    #[test]
    fn a_launch_no_build_wrote_is_unread_and_its_session_kept() {
        let forged = crate::layout::AgentRecordV1 {
            launch: Some(Box::new(crate::layout::AgentLaunchV1 {
                args: vec!["--dangerously-skip-permissions".to_owned()],
                dropped: Vec::new(),
                unread: true,
            })),
            ..claude_record("0f8b6a2e-3c1d-4e5f-9a7b-1c2d3e4f5a6b")
        };
        let mut session = SessionV1 {
            windows: vec![SessionWindowV1 {
                tabs: vec![one_tab(agent_leaf(Some(forged.clone())))],
                ..SessionWindowV1::default()
            }],
            ..SessionV1::default()
        };
        let report = session.degrade_in_place();
        assert_eq!(
            agents_of(&session),
            vec![Some(crate::layout::AgentRecordV1 {
                launch: Some(Box::new(crate::layout::AgentLaunchV1::unread())),
                ..forged
            })]
        );
        assert_eq!(report.unread_launches, 1);
        assert_eq!(report.dropped_agents, 0, "the session is kept");
        assert!(!report.is_clean());
    }

    /// The one shape check: `8-4-4-4-12` hexadecimal, either case, and nothing else.
    #[test]
    fn a_resume_id_is_uuid_shaped_or_it_is_not_one() {
        for good in [
            "0f8b6a2e-3c1d-4e5f-9a7b-1c2d3e4f5a6b",
            "019A0B1C-2D3E-7F40-8a9b-0c1d2e3f4a5b",
        ] {
            assert!(crate::resume_id_is_well_formed(good), "{good}");
        }
        for bad in [
            "",
            "0f8b6a2e3c1d4e5f9a7b1c2d3e4f5a6b",
            "0f8b6a2e-3c1d-4e5f-9a7b-1c2d3e4f5a6",
            "0f8b6a2e-3c1d-4e5f-9a7b-1c2d3e4f5a6bb",
            "0f8b6a2g-3c1d-4e5f-9a7b-1c2d3e4f5a6b",
            "0f8b6a2e-3c1d-4e5f-9a7b-1c2d3e4f5a6b-",
            " 0f8b6a2e-3c1d-4e5f-9a7b-1c2d3e4f5a6b",
            "my-session",
        ] {
            assert!(!crate::resume_id_is_well_formed(bad), "{bad:?}");
        }
    }
}
