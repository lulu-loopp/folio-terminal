//! **The four facts a ledger answers, as a test writes them** (audit 3 C-2).
//!
//! The routing table used to take a predicate that asked the disk; it takes a read of the pane's
//! own [`bt_term::PathVerdict`] ledger now, and `None` is a real answer — *nobody has asked yet*,
//! which the table reads as "not a link". These three are the whole vocabulary the tables below
//! need, spelled once so that a test that cares about an arm does not have to spell a struct.

// ── `bt-source`, and the one set of helpers every reader in this module asks
//    it through (`docs/plans/bt-app-split-prep.md` §6.3, tickets P3 and P14)
//
// **This file is one flat `mod tests`, and it holds eighty-two readers that
// used to ask `main.rs` for its text.** Each one is being moved to ask
// `bt-source` about an *item* of this crate instead, so that no fact written
// here is bound to the file the item happens to live in today. The pattern is
// `main.rs`'s `pty_drain_budget_tests`, copied once rather than eighty times:
//
// 1. **One index per process** — [`source`], which is
//    `bt_source::Index::of_package("bt-app")`: this package's own `src/`,
//    reached through its declarations. The package is named there and nowhere
//    else in this module.
// 2. **A body pin names an identity, not a file.** [`method_body`] takes the
//    type that owns the method, because the tuple of §2.4 is what stays the
//    same when the method moves to another file. The owner is an argument and
//    not a guess: what the deleted finders did was take the first
//    `\n    fn name(` in `main.rs`, which is a method of *whatever `impl`
//    happens to come first*.
// 3. **A whole-source count or negative becomes a `Search`**, with its view
//    said out loud and the scope that matches the claim.
// 4. **A refusal is never an answer.** Every helper here panics on a
//    `bt_source::QueryFailure`. An item that is not there, or is not unique,
//    is the failure this preparation exists to make loud.
//
// **`Index::body_of` answers with the braces**, while every finder being
// replaced began after the `{` the signature ends with — so a reader that
// reasons about the first statement of a body strips the brace and says so,
// and the equivalence commit compared the two readings on the body's interior,
// the text they really share.

use super::*;
use bt_source::{Found, Index, ItemQuery, Needle, Pattern, Scope, Search, View, needle};
use std::time::Duration;
use winit::keyboard::Key;

// ── a fixture's path, in the spelling of the platform the test runs on (H1)
//
// A test that is not limited to one platform asserts a fact of every platform
// (`docs/CONVENTIONS.md`). Its absolute fixtures are written once, in their
// Windows spelling, and these spell them the way this platform does; an
// expected value is built through the same helper from the same fixture.

/// **A Windows-spelled absolute fixture, spelled the way this platform spells
/// one.**
///
/// On Windows the fixture is the path, byte for byte. Everywhere else a drive
/// letter is no root and `\` is no separator — `D:\proj\README.md` is one
/// relative file name there — so the same names stand under `/`:
/// `/proj/README.md`, and `D:\` is `/`.
pub(crate) fn host_spelling(windows: &str) -> String {
    match bt_platform::host_platform() {
        bt_platform::HostPlatform::Windows => windows.to_owned(),
        bt_platform::HostPlatform::MacOs | bt_platform::HostPlatform::OtherUnix => {
            let bytes = windows.as_bytes();
            let below_drive =
                if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
                    &windows[2..]
                } else {
                    windows
                };
            below_drive.replace('\\', "/")
        }
    }
}

/// [`host_spelling`] as a path.
pub(crate) fn host_path(windows: &str) -> PathBuf {
    PathBuf::from(host_spelling(windows))
}

/// The `file:` URI a shell on this platform prints for [`host_spelling`]'s
/// path, names written as they are (no escaping) with `/` between them:
/// `file:///D:/proj/README.md` on Windows, `file:///proj/README.md` elsewhere.
pub(crate) fn host_file_uri(windows: &str) -> String {
    let path = host_spelling(windows).replace('\\', "/");
    if path.starts_with('/') {
        format!("file://{path}")
    } else {
        format!("file:///{path}")
    }
}

/// The path part of [`host_file_uri`]'s URI, the scheme and its `//` left out:
/// `/D:/proj/README.md` on Windows, `/proj/README.md` elsewhere.
pub(crate) fn host_uri_path(windows: &str) -> String {
    let path = host_spelling(windows).replace('\\', "/");
    if path.starts_with('/') {
        path
    } else {
        format!("/{path}")
    }
}

/// The value a test expects on this platform, for the few facts whose answer is
/// the platform's own: `windows` on Windows, `elsewhere` on a Mac and on any
/// other Unix. It chooses an expected value, never an assertion.
pub(crate) fn on_this_host<T>(windows: T, elsewhere: T) -> T {
    match bt_platform::host_platform() {
        bt_platform::HostPlatform::Windows => windows,
        bt_platform::HostPlatform::MacOs | bt_platform::HostPlatform::OtherUnix => elsewhere,
    }
}

/// **This crate, indexed once per process** — the workspace read, this
/// package's own `src/` declared as the universe and lowered, on the first ask
/// of the process, behind one call.
pub(crate) fn source() -> &'static Index {
    Index::of_package("bt-app")
}

/// The body of one item, braces included — the identity of §2.4 rather than a
/// line of a file.
pub(crate) fn item_body(query: &ItemQuery) -> &'static str {
    source()
        .body_of(query)
        .unwrap_or_else(|failure| panic!("{failure}"))
}

/// The body of one inherent method of `owner`.
pub(crate) fn method_body(owner: &str, name: &str) -> &'static str {
    item_body(&ItemQuery::method(owner, name))
}

/// The body of one free function of this crate.
pub(crate) fn free_fn_body(name: &str) -> &'static str {
    item_body(&ItemQuery::function(name))
}

/// One item's text with its comments and its whitespace taken out.
///
/// The reading the deleted `method_text` made, lifted off the file it used to
/// cut so that it can be made of an item's body instead: the claims it serves
/// are about which *statement* is there, and a paragraph explaining why it is
/// there is not a statement.
pub(crate) fn squeezed(text: &str) -> String {
    text.lines()
        .map(|line| match line.find("//") {
            Some(at) => &line[..at],
            None => line,
        })
        .collect::<String>()
        .chars()
        .filter(|character| !character.is_whitespace())
        .collect()
}

/// One inherent method's body, squeezed.
pub(crate) fn squeezed_body(owner: &str, name: &str) -> String {
    squeezed(method_body(owner, name))
}

/// **One document's rows of the key-set register** (`docs/plans/DOCUMENT-KEYS.tsv`, 0.4.10 plan
/// row 68d): each `(version, type, shape)`, in the register's order. The register's header,
/// columns and reasons are held by bt-persist's `document_keys_tests`, and its history by
/// `scripts/ci/check-document-keys.ps1`.
pub(crate) fn document_key_rows(document: &str) -> Vec<(u32, &'static str, &'static str)> {
    const KEY_REGISTER: &str = include_str!("../../../docs/plans/DOCUMENT-KEYS.tsv");
    KEY_REGISTER
        .lines()
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .skip(1)
        .filter_map(|line| {
            let columns: Vec<&str> = line.split('\t').collect();
            let [named, version, type_name, shape, _reason] = columns[..] else {
                panic!("a register row is five columns: {line}");
            };
            (named == document).then(|| {
                let version = version
                    .parse()
                    .unwrap_or_else(|_| panic!("a register row's version is a number: {line}"));
                (version, type_name, shape)
            })
        })
        .collect()
}

/// **Every data type each root reaches in this crate, by name, with its shape as the key-set
/// register pins it** (0.4.10 plan row 68d), one map per root: the type, then the types its
/// fields and its variants' payloads name, walked to a fixed point
/// (`Resolver::data_types_reached`); a shape is the declaration and the body, [`squeezed`] —
/// bt-persist's `document_keys_tests` reads its documents by the same rule.
pub(crate) fn record_shapes_reached(
    roots: &[ItemQuery],
) -> Vec<std::collections::BTreeMap<String, String>> {
    let index = source();
    let resolver = bt_source::call_graph::Resolver::new(
        &[("bt-app", index)],
        bt_source::call_graph::Arms::product(),
    )
    .unwrap_or_else(|refusals| panic!("{refusals:?}"));
    roots
        .iter()
        .map(|root| {
            let record = index
                .one(root)
                .unwrap_or_else(|failure| panic!("{failure}"));
            let id = resolver
                .id_of("bt-app", record)
                .expect("the root is an item of bt-app");
            let reached = resolver.data_types_reached(id).unwrap_or_else(|unread| {
                panic!("{root} reaches a type the resolver cannot read: {unread:?}")
            });
            let mut shapes = std::collections::BTreeMap::new();
            for id in reached {
                let record = resolver.record(id);
                let body = record.body().map_or("", |body| index.text(body));
                let shape = squeezed(index.text(record.declaration())) + &squeezed(body);
                if let Some(other) = shapes.insert(record.name().to_owned(), shape.clone()) {
                    assert_eq!(
                        other,
                        shape,
                        "{root} reaches two types named {}; a row names a type by its name",
                        record.name()
                    );
                }
            }
            shapes
        })
        .collect()
}

/// The declaration of one item — its attributes, its visibility and its
/// signature, stopping in front of the body.
///
/// The reader that pins the answer `create_files_row` gives back is asking
/// about a signature, and a body reading cannot see one.
pub(crate) fn item_declaration(query: &ItemQuery) -> &'static str {
    source()
        .declaration_of(query)
        .unwrap_or_else(|failure| panic!("{failure}"))
}

/// One search over the whole crate, refusing loudly rather than answering a
/// smaller question.
pub(crate) fn found(needle: Needle, view: View) -> Found {
    source()
        .search(&Search::new(needle, view))
        .unwrap_or_else(|failure| panic!("{failure}"))
}

/// One search over a named scope — a Rust path, never a file.
pub(crate) fn found_in(needle: Needle, view: View, scope: Scope) -> Found {
    source()
        .search(&Search::new(needle, view).in_scope(scope))
        .unwrap_or_else(|failure| panic!("{failure}"))
}

/// One search over a named scope of **another** package of this workspace —
/// the reading that used to be a relative path from this file to that crate's
/// source. The scope is a Rust path in *that* crate, so `crate` is
/// `bt-platform`'s root module however its file is spelled.
pub(crate) fn found_in_package(package: &str, needle: Needle, view: View, scope: Scope) -> Found {
    Index::of_package(package)
        .search(&Search::new(needle, view).in_scope(scope))
        .unwrap_or_else(|failure| panic!("{failure}"))
}

/// The body of one item of another package of this workspace.
pub(crate) fn package_item_body(package: &str, query: &ItemQuery) -> &'static str {
    Index::of_package(package)
        .body_of(query)
        .unwrap_or_else(|failure| panic!("{failure}"))
}

/// Every call of `owner::name`, with the line that declares it left out
/// (§2.5) — the question "how many places reach this door" as a question
/// about names rather than about a spelling.
pub(crate) fn calls_of(owner: &str, name: &str) -> Found {
    source()
        .search(
            &Search::new(needle!(Pattern::call(name)), View::Identifiers)
                .exempting_declarations_of(ItemQuery::method(owner, name)),
        )
        .unwrap_or_else(|failure| panic!("{failure}"))
}

/// Every call of one free function of this crate, with the line that declares
/// it left out (§2.5) — [`calls_of`] for an owner that is no type.
pub(crate) fn free_calls_of(name: &str) -> Found {
    source()
        .search(
            &Search::new(needle!(Pattern::call(name)), View::Identifiers)
                .exempting_declarations_of(ItemQuery::function(name)),
        )
        .unwrap_or_else(|failure| panic!("{failure}"))
}

/// **How many of these occurrences a product build contains** —
/// `bt_source::Found::in_the_product`, which owns that rule.
///
/// It is what replaces a count taken over `main.rs`, which stopped being this
/// crate's product text on 2026-09-18. It reads at two grains, §2.3's file and
/// §2.4's item, where this module used to read only the first; both answer the
/// same number here, measured needle by needle before the readings were joined.
pub(crate) fn in_product(found: &Found) -> usize {
    found.in_the_product(source()).len()
}

/// **The names of the items these occurrences stand in** (§4.1), each named
/// once and in one order.
///
/// What it replaces is a backwards search for the nearest `\n    fn `, which
/// answers with the *previous* method for any occurrence that does not stand
/// in a method's own body.
pub(crate) fn reader_names(found: &Found) -> Vec<String> {
    let mut names: Vec<String> = found
        .owners(source())
        .into_keys()
        .map(|identity| identity.name)
        .collect();
    names.sort();
    names.dedup();
    names
}

/// A shell a forwarded press can be handed to.
pub(crate) fn a_shell() -> PasteTarget {
    PasteTarget {
        tab: TabId(1),
        seat: SeatId(1),
        child: child_key(1, 1),
    }
}

/// A file on a volume this machine holds.
pub(crate) fn a_local_file() -> bt_term::PathVerdict {
    bt_term::PathVerdict {
        exists: true,
        bytes: Some(0),
        ..bt_term::PathVerdict::absent()
    }
}

/// A folder on a volume this machine holds.
pub(crate) fn a_local_folder() -> bt_term::PathVerdict {
    bt_term::PathVerdict {
        directory: true,
        ..a_local_file()
    }
}

/// A preview surface on one tab, spelled the way a test means it (§7.12 ⓑ).
///
/// Every one of these used to be `PreviewSurface::Seat(SeatId(n))`, which
/// stopped compiling on the day a seat number stopped being a name. A test
/// that does not care which tab says `TAB_ONE` and means it — and the two
/// that do care say two different tabs, which is the whole point.
/// **A test shortcut, and nothing a product path does**: the name a view
/// stands on, minted by a pool that is dropped as soon as it has answered — for
/// a test whose subject is the panes and not the pool. The view it builds
/// names a buffer nobody keeps, which is exactly what the product's two
/// keepers ([`preview::PreviewPool`], [`preview::GlanceSlot`]) never hand out.
pub(crate) fn test_shortcut_held(source: preview::PreviewSource) -> preview::Held {
    preview::PreviewPool::default().insert(preview::PreviewBuffer::new(source, String::new()))
}

pub(crate) fn seat_of(tab: TabId, seat: SeatId) -> PreviewSurface {
    PreviewSurface::Seat(LeafId { tab, seat })
}

/// The tab a test that has only ever had one tab is talking about.
pub(crate) const TAB_ONE: TabId = TabId(1);

// ── T4: the press promise (J105) and the tab-name editor (J99-J104) ──

pub(crate) const A: TabId = TabId(1);

pub(crate) fn at(x: f64, y: f64) -> PhysicalPosition<f64> {
    PhysicalPosition::new(x, y)
}

/// No modifier held, which is most of what this editor is typed at with.
pub(crate) const NO_MODIFIERS: ModifiersState = ModifiersState::empty();

/// One key press, through the door the window uses, with an empty clipboard.
///
/// Every verb of this editor is reached through [`rename_key`] since the 0.3
/// migration — the motions and the edits live in `text_field` now, so a test
/// that called them directly would be testing that module rather than this
/// editor's answer to a key.
pub(crate) fn press(editor: &mut TabRename, key: &Key, modifiers: ModifiersState) -> RenameVerdict {
    rename_key(editor, key, modifiers, &mut RenameClipboard::default())
}

// ── T3: one vault, three doors ──

pub(crate) fn saved_tab(profile_id: &str, cwd: &str, name: Option<&str>, pinned: bool) -> TabV1 {
    TabV1 {
        root: LayoutNodeV1::Leaf(LeafNodeV1::Term(TermLeafV1 {
            profile_id: profile_id.to_owned(),
            cwd: cwd.to_owned(),
            manual_name: name.map(str::to_owned),
            card_skip: 0,
            last_command: String::new(),
            agent: None,
            session: None,
        })),
        pinned,
        focused_leaf: "leaf-0".to_owned(),
        preview: None,
    }
}

/// What one revived tab is made of: its leaves' kinds in tree order, and the
/// folder each terminal leaf's shell is started in.
pub(crate) type RevivedShape = (Vec<bt_layout::SeatKind>, Vec<Option<PathBuf>>);

/// **What the next launch opens from the session file at `session_path`**: the real reader,
/// `plan_windows`, `plan_launch` and `revive_plan` — the first window's plan and the shape each
/// opened tab is revived as.
pub(crate) fn launch_plan_on_disk(session_path: &Path) -> (LaunchPlan, Vec<RevivedShape>) {
    let (read, _, degradation) = bt_persist::read_session(session_path);
    assert!(degradation.is_clean(), "the document reads back whole");
    let windows = plan_windows(
        &read.windows,
        bt_persist::SettingsV1::default().quake_restore,
    );
    let first = windows.first.expect("a window opens");
    let plan = plan_launch(&first.tabs, first.active_tab as usize, false);
    let shapes = plan
        .open
        .iter()
        .map(|tab| {
            let (seats, _, leaves, _, _) = revive_plan(tab);
            let kinds = seats
                .tree()
                .seats_in_order()
                .iter()
                .map(|seat| seat.kind)
                .collect();
            let folders = seats
                .terminals()
                .iter()
                .map(|seat| {
                    leaves
                        .get(seat)
                        .and_then(|leaf| leaf.cwd.as_ref().map(|place| place.path().to_path_buf()))
                })
                .collect();
            (kinds, folders)
        })
        .collect();
    (plan, shapes)
}

// ── B-ENDSESSION: a shutdown, a restart or a sign-out is a quit ──

/// A pinned tab of `shells` shells side by side, every one standing in `cwd`: two for the tab
/// as the reader left it, one for what is left of it once the system has ended the other shell
/// and the ordinary "this shell has exited" road has closed its pane.
fn shells_tab(cwd: &Path, shells: usize) -> TabV1 {
    let cwd = cwd.to_string_lossy().into_owned();
    let shell = || {
        Box::new(LayoutNodeV1::Leaf(LeafNodeV1::Term(TermLeafV1 {
            profile_id: "pwsh".to_owned(),
            cwd: cwd.clone(),
            manual_name: None,
            card_skip: 0,
            last_command: String::new(),
            agent: None,
            session: None,
        })))
    };
    let root = if shells == 2 {
        LayoutNodeV1::Split(bt_persist::SplitNodeV1 {
            dir: bt_persist::SplitDirV1::Row,
            ratio: 500_000,
            children: [shell(), shell()],
        })
    } else {
        *shell()
    };
    TabV1 {
        root,
        pinned: true,
        focused_leaf: "leaf-1".to_owned(),
        preview: None,
    }
}

/// One window of two pinned tabs, each of `shells` shells.
pub(crate) fn shells_document(cwd: &Path, shells: usize) -> bt_persist::SessionV1 {
    bt_persist::SessionV1 {
        windows: vec![bt_persist::SessionWindowV1 {
            tabs: vec![shells_tab(cwd, shells), shells_tab(cwd, shells)],
            ..bt_persist::SessionWindowV1::default()
        }],
        ..bt_persist::SessionV1::default()
    }
}

/// **What `App::record_session` does with a document**, asked the question it asks: nothing
/// while the system's end holds the document, the store's `record` otherwise. That the app asks
/// it — and asks it before the store is handed anything — is held on `App::record_session`'s own
/// text by [`a_shell_the_system_ends_after_the_freeze_keeps_its_pane_in_the_document`].
pub(crate) fn record_as_the_app_does(
    store: &mut persist::SessionStore,
    document: bt_persist::SessionV1,
) {
    if session_end::holds_the_document() {
        return;
    }
    store.record(document, Instant::now());
}

/// The windows `session.json` holds right now, read by the real reader.
pub(crate) fn windows_on_disk(session_path: &Path) -> Vec<bt_persist::SessionWindowV1> {
    bt_persist::read_session(session_path).0.windows
}

/// A scratch home for one of these tests, emptied, and the system's news forgotten on the way in
/// and on the way out — one thread can run every test (`--test-threads=1`), and a hold left
/// standing would stop the next test's recordings.
pub(crate) struct EndSessionHome(pub(crate) PathBuf);

impl EndSessionHome {
    pub(crate) fn new(name: &str) -> Self {
        session_end::forget();
        let home = bt_testpath::temp_path(&format!("bt-endsession-{name}"));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(&home).expect("a scratch home");
        Self(home)
    }

    pub(crate) fn session(&self) -> PathBuf {
        self.0.join("session.json")
    }

    pub(crate) fn sentinel(&self) -> PathBuf {
        self.0.join("session.lock")
    }
}

impl Drop for EndSessionHome {
    fn drop(&mut self) {
        session_end::forget();
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The system asks, through the platform's own answer to `WM_QUERYENDSESSION` and the `hear` the
/// window procedure is given; answers what the window procedure returns.
pub(crate) fn resolved_callers_of(
    type_owner: &str,
    name: &str,
) -> std::collections::BTreeSet<String> {
    crate::pointer_app_tests::resolved_callers_of(type_owner, name)
}

pub(crate) fn the_system_asks() -> Option<isize> {
    bt_platform::session_end::answer(
        bt_platform::session_end::WM_QUERYENDSESSION,
        0,
        0,
        &session_end::hear,
    )
}

/// The strip a launch composes, as the flags F57 is asked about: the revived
/// tabs in `plan.open` order with the command line's tab inserted where
/// [`cli_tab_slot`] puts it — the one line `Runtime::create` does with the
/// roots themselves.
pub(crate) fn strip_with_cli_tab(revived_pinned: &[bool], cli_pinned: bool) -> Vec<bool> {
    let mut strip = revived_pinned.to_vec();
    strip.insert(cli_tab_slot(revived_pinned), cli_pinned);
    strip
}

/// A tab of two terminals side by side, each standing where it was told.
pub(crate) fn saved_row_of_two(left: &str, right: &str) -> TabV1 {
    let term = |cwd: &str| {
        Box::new(LayoutNodeV1::Leaf(LeafNodeV1::Term(TermLeafV1 {
            profile_id: "pwsh".to_owned(),
            cwd: cwd.to_owned(),
            manual_name: None,
            card_skip: 0,
            last_command: String::new(),
            agent: None,
            session: None,
        })))
    };
    TabV1 {
        root: LayoutNodeV1::Split(bt_persist::SplitNodeV1 {
            dir: bt_persist::SplitDirV1::Row,
            ratio: 500_000,
            children: [term(left), term(right)],
        }),
        pinned: false,
        focused_leaf: "leaf-0".to_owned(),
        preview: None,
    }
}

/// A tree carrying a files leaf, saved the way the runtime saves one.
///
/// `[files | terminal]`, which is also the shape `add_files_pane` produces:
/// the column takes the whole left edge and the shell keeps the rest.
pub(crate) fn saved_files_and_terminal(files: bt_persist::FilesLeafV1) -> TabV1 {
    TabV1 {
        root: LayoutNodeV1::Split(bt_persist::SplitNodeV1 {
            dir: bt_persist::SplitDirV1::Row,
            ratio: 300_000,
            children: [
                Box::new(LayoutNodeV1::Leaf(LeafNodeV1::Files(files))),
                Box::new(LayoutNodeV1::Leaf(LeafNodeV1::Term(TermLeafV1 {
                    profile_id: "pwsh".to_owned(),
                    cwd: String::new(),
                    manual_name: None,
                    card_skip: 0,
                    last_command: String::new(),
                    agent: None,
                    session: None,
                }))),
            ],
        }),
        pinned: false,
        focused_leaf: "leaf-1".to_owned(),
        preview: None,
    }
}

/// The shape slice 7's restore actually produces on a narrow window: a
/// terminal and two preview panes, which by the metrics table wants
/// 260 + 360 + 360 and cannot have it.
pub(crate) fn restored_two_previews_and_a_terminal() -> (seats::Seats, SeatMetrics, LogicalRect) {
    let dpi_milli = 2_000_u32;
    let metrics = seats::seat_metrics(dpi_milli);
    // 1920x1200 physical at 2x — the very window the real-machine capture
    // was taken in, which is 960x560 of usable logical room.
    let viewport = seats::logical_viewport(
        1920,
        1200,
        seats::scale_ppm(dpi_milli),
        0,
        seats::folio_band_device_px(seats::scale_ppm(dpi_milli)),
    );
    let mut seats = seats::Seats::lone_terminal();
    let pinned = seats
        .add_preview(&metrics)
        .expect("the first preview lands");
    assert!(seats.toggle_preview_lock(pinned));
    let second = seats
        .add_preview(&metrics)
        .expect("a pinned pane is not a reuse target");
    // The focused leaf a restore writes: the pane the user was last on.
    assert!(seats.set_focus(second));
    (seats, metrics, viewport)
}

pub(crate) fn logical_width(layout: &SeatLayout, seat: SeatId) -> i64 {
    layout
        .rects
        .iter()
        .find(|placement| placement.id == seat)
        .and_then(|placement| placement.rect)
        .expect("the seat was placed")
        .extent(bt_layout::Axis::Row)
        .floor_px()
}

pub(crate) fn presentation_of(layout: &SeatLayout, seat: SeatId) -> bt_layout::Presentation {
    layout
        .rects
        .iter()
        .find(|placement| placement.id == seat)
        .expect("the seat was placed")
        .presentation
}

/// The window a restore opens in on the machine the report came off: 960x600
/// logical at 200%, which is the *normal* rectangle `session.json` records
/// beside `maximized: true`, and the tree that window is asked to hold —
/// three terminals side by side, which by the metrics table want 260 apiece
/// and cannot have it once the focus column has taken its 280.
pub(crate) fn restored_three_terminals_before_the_window_is_maximized()
-> (seats::Seats, SeatMetrics, SeatLayout) {
    let dpi_milli = 2_000_u32;
    let metrics = seats::seat_metrics(dpi_milli);
    let scale_ppm = seats::scale_ppm(dpi_milli);
    // Focus mode, which is what the report's `settings.json` says and what
    // costs the stage the card column's own width.
    let rail = seats::RailState {
        focus: true,
        ..seats::RailState::default()
    };
    let viewport = seats::logical_viewport(
        1920,
        1200,
        scale_ppm,
        seats::rail_inset_device_px(rail, scale_ppm),
        seats::folio_band_device_px(scale_ppm),
    );
    let mut seats = seats::Seats::lone_terminal();
    let first = seats.identity();
    let second = seats
        .split_terminal(&metrics, first, bt_layout::Axis::Row, false)
        .expect("a second terminal seats beside the first");
    seats
        .split_terminal(&metrics, second, bt_layout::Axis::Row, false)
        .expect("and a third beside that");
    let layout = seats
        .solve(viewport, &metrics, SizePolicy::Lawful)
        .expect("L3 buys the room rather than refusing");
    (seats, metrics, layout)
}

/// Every combination of the three facts [`wheel_route`] turns on.
pub(crate) fn every_wheel_situation() -> impl Iterator<Item = (bool, bt_term::TerminalModes, bool)>
{
    use bt_term::{MouseTracking, TerminalModes};
    let trackings = [
        MouseTracking::Off,
        MouseTracking::Click,
        MouseTracking::Drag,
        MouseTracking::Motion,
    ];
    [true, false].into_iter().flat_map(move |shift| {
        [true, false].into_iter().flat_map(move |alternate_screen| {
            [true, false].into_iter().flat_map(move |alternate_scroll| {
                trackings.into_iter().flat_map(move |mouse_tracking| {
                    [true, false].into_iter().map(move |scrolled| {
                        (
                            shift,
                            TerminalModes {
                                alternate_screen,
                                alternate_scroll,
                                sgr_mouse: true,
                                mouse_tracking,
                                focus_reporting: false,
                                keyboard: bt_term::KeyboardProtocol::default(),
                            },
                            scrolled,
                        )
                    })
                })
            })
        })
    })
}

// ── T2: the tab strip's state channels ──

/// The facts the strip reads for one shell.
///
/// `output_revision` and `last_seen_revision` are handed over separately
/// because they are separate facts — what the shell has said, and how much of
/// that has been painted — and the status carries neither. See [`quiet`].
pub(crate) fn facts_with(
    status: SessionStatus,
    output_revision: u64,
    last_seen_revision: u64,
    tab_is_active: bool,
) -> SessionFacts {
    SessionFacts {
        status,
        output_revision,
        last_seen_revision,
        tab_is_active,
        // Not in the queue: the fixtures below are about the *output*
        // ledger, and a place in the queue outranks every one of its rules.
        // The tests that are about the queue say so ([`waiting`]).
        awaiting: false,
        // A shell's rule: no agent's turns are heard here. The tests about an agent pane's turns
        // say so ([`agent_turn_facts`]).
        turn: None,
    }
}

/// **An agent pane read by its turns** (0.4.10 plan row 75): `ended_at` is the output revision
/// its latest turn ended at, `running` whether a turn is under way, and `output` / `seen` the
/// bytes it drew and how much of them was painted.
pub(crate) fn agent_turn_facts(
    ended_at: Option<u64>,
    running: bool,
    output_revision: u64,
    last_seen_revision: u64,
    tab_is_active: bool,
) -> SessionFacts {
    SessionFacts {
        turn: Some(crate::agent_turns::AgentTurn { ended_at, running }),
        ..facts_with(quiet(), output_revision, last_seen_revision, tab_is_active)
    }
}

/// The same shell, standing unanswered in the attention queue.
pub(crate) fn waiting(status: SessionStatus, tab_is_active: bool) -> SessionFacts {
    SessionFacts {
        awaiting: true,
        ..facts_with(status, 0, 0, tab_is_active)
    }
}

/// The ordinary case: nothing latched, nothing running, `output` said and
/// `seen` painted.
pub(crate) fn facts(
    output_revision: u64,
    last_seen_revision: u64,
    tab_is_active: bool,
) -> SessionFacts {
    facts_with(quiet(), output_revision, last_seen_revision, tab_is_active)
}

/// A session with nothing latched and nothing running.
///
/// Its `published_revision` is deliberately absurd, and that is the point.
/// bt-term counts *frames put on the glass* there, and frames are published
/// for a blinking cursor, a repainted chrome and the tab switch itself —
/// none of which is a program saying anything. Pinning it to a number no
/// ledger can reach means any code that goes back to measuring unread
/// against it fails every test in this section at once, instead of passing
/// them all because the two numbers happened to be given the same value.
pub(crate) fn quiet() -> SessionStatus {
    SessionStatus {
        progress: None,
        bell: None,
        failure_exit_code: None,
        working: false,
        alternate_screen: false,
        published_revision: u64::MAX,
        attention_request: None,
    }
}

/// A session whose bell has rung and whose last command failed — the two
/// latches [`DualPlaneSession::clear_attention`] retires together.
pub(crate) fn latched() -> SessionStatus {
    SessionStatus {
        bell: Some(bt_term::BellSource::Bel),
        failure_exit_code: Some(1),
        ..quiet()
    }
}

/// Apply the ledger's attention rule the way the runtime's own loop does,
/// and report what the tab ends up claiming.
///
/// The clearing is `clear_attention`'s two field writes, which is all the
/// runtime does with the answer — so this exercises the real decision
/// rather than a second copy of it.
pub(crate) fn claim_after_a_look(
    mut status: SessionStatus,
    tab_is_active: bool,
    window_is_focused: bool,
) -> StatusClaim {
    if attention_is_consumed(tab_is_active, window_is_focused) {
        status.bell = None;
        status.failure_exit_code = None;
    }
    // Behind by a mile, so nothing here is hidden by the ledger being up to
    // date: whatever survives is the attention rule's own doing.
    facts_with(status, 50, 0, tab_is_active).claim()
}

/// The mark state of a tab whose session is running, sampled mid-breath.
pub(crate) fn breathing(motion: Motion) -> seats::TabMarkState {
    let elapsed = Duration::from_millis(WINDOW_TAB_BREATHE_PERIOD_MS).mul_f32(0.5);
    seats::TabMarkState {
        opacity: mark_opacity(true, false, elapsed, motion),
        ..seats::TabMarkState::default()
    }
}

/// The same tab one instant after its command returned.
pub(crate) fn settled(motion: Motion) -> seats::TabMarkState {
    let elapsed = Duration::from_millis(WINDOW_TAB_BREATHE_PERIOD_MS).mul_f32(0.5);
    seats::TabMarkState {
        opacity: mark_opacity(false, false, elapsed, motion),
        ..seats::TabMarkState::default()
    }
}

/// A tab of `panes` shells, with a name that says which pane is which.
pub(crate) fn ringing_tab(id: u64, panes: usize) -> TabState {
    let names: Vec<&str> = ["A", "B", "C", "D"][..panes].to_vec();
    cross_tab(id, &names)
}

/// **A shell landed in a fixture's pane**: its phase Live, as a birth's landing leaves it, so the
/// one reader of running work reads the pane (0.4.10 plan row 87, part 87e; the review's P2-1).
/// The pseudoconsole stands for a process no fixture starts (`PtySession::fake_exited`'s); a test
/// that takes no reaper turn never reads its exit.
pub(crate) fn land_a_live_shell(shell: &mut ShellSession) {
    shell.life.land(Some(bt_pty::PtySession::fake_exited(
        Duration::from_secs(60),
        0,
        b"",
        false,
    )));
    assert!(
        shell.life.shell_is_live(),
        "the fixture's own precondition: the shell is live"
    );
}

/// The `BEL` byte, arriving in one pane's shell.
///
/// It used to be the whole of this queue's signal. Since A2 it is an **announcement** — the end
/// of a turn, which is what `attention` plan §2's four recordings established it is — and the
/// tests below use it to show that it no longer opens the door it used to.
pub(crate) fn ring(tab: &mut TabState, seat: SeatId) {
    tab.sessions
        .get_mut(&seat)
        .expect("the fixture's seat holds a shell")
        .session
        .session
        .feed(b"\x07")
        .expect("a bell parses");
    assert!(
        tab.sessions[&seat].session.session.status().bell_latched(),
        "the fixture's own precondition: the bell really latched"
    );
}

/// `OSC 1337;RequestAttention=<value>` — the weak tier's whole vocabulary, in one pane's shell.
///
/// A real sequence through the real parser, because the thing under test is that a *standing*
/// request behaves differently from a bell, and a hand-set field would prove only that a field
/// can be set.
pub(crate) fn request_attention(tab: &mut TabState, seat: SeatId, value: &str) {
    let bytes = format!("\x1b]1337;RequestAttention={value}\x07");
    tab.sessions
        .get_mut(&seat)
        .expect("the fixture's seat holds a shell")
        .session
        .session
        .feed(bytes.as_bytes())
        .expect("the sequence parses");
}

// ---------------------------------------------------------------------------
// The wire itself: bytes a program wrote, and the lines they decided
// ---------------------------------------------------------------------------
//
// **Where `bt-term` meets the ledger**, and why these three live here rather than beside the ledger
// in `bt-workbench`: they feed a real `bt_term::DualPlaneSession`, and the ledger's crate may not
// name `bt-term` (`docs/plans/design/ownership-census-2026-09-25.md` §5.4). This crate is where
// the two halves are joined in the product (`deliver_osc_attention`), so this is where the join
// is pinned.

/// One pane's ledger and the window serial it draws places from, for the wire pins below — the
/// ledger's own grid (`bt_workbench::attention`'s tests) uses the same shape.
pub(crate) struct LedgerPane {
    pub(crate) ledger: attention::AttentionLedger,
    places: attention::Places,
    now: Instant,
}

impl LedgerPane {
    pub(crate) fn new() -> Self {
        Self {
            ledger: attention::AttentionLedger::default(),
            places: attention::Places::default(),
            now: Instant::now(),
        }
    }

    /// One arrival, and the lines it decided.
    pub(crate) fn at(&mut self, event: attention::Event) -> Vec<String> {
        let site = attention_site(10, 1);
        self.ledger
            .apply(
                site,
                attention::Reach::Flash,
                event,
                &mut self.places,
                self.now,
            )
            .lines
    }

    pub(crate) fn state(&self) -> attention::State {
        self.ledger.state()
    }

    pub(crate) fn away(&mut self) -> Vec<String> {
        self.at(attention::Event::Settle {
            active: false,
            focused: false,
        })
    }
}

/// **This machine's names and the SVG codec, installed for a test** — what `main` installs before
/// its first session (`host_answers::install`), less the resample pool's thread-start hook, which
/// installs once. Every fixture here that makes a session calls it first: a working-directory
/// report reads the names (`bt_term::local_host_names`) and a picture whose bytes no raster
/// container claims reads the codec, and each read panics before an installation; the same names
/// and the same codec again install as nothing, so every test may call it.
pub(crate) fn install_host_answers() {
    crate::host_answers::install_the_repeatable_answers();
}

/// One session fed real bytes, the way a pane's child writes them.
pub(crate) fn wired() -> bt_term::DualPlaneSession {
    install_host_answers();
    bt_term::DualPlaneSession::new(
        std::num::NonZeroU32::new(80).expect("a width"),
        std::num::NonZeroU32::new(8).expect("a height"),
    )
}

/// One turn of the event loop's attention pass over one window's tabs.
///
/// Both notification rows on, which is what a fresh install is.
pub(crate) const BOTH_NOTIFICATION_ROWS_ON: attention::NotificationSwitches =
    attention::NotificationSwitches {
        turn_end: true,
        desktop_messages: true,
    };

/// A window that is on a screen and a turn-end lane that is switched on, which is what a fresh
/// install is. The deliveries are collected and dropped: what these tests are about is the
/// ledger's own bookkeeping, and `raise_attention` is the window's.
/// A window on a screen with something on top of it, on a desktop whose taskbar is where
/// Windows puts it — which is what these fixtures are about when they say nothing about any of
/// them.
///
/// **Covered rather than in plain sight**, deliberately: these tests are about the ledger's own
/// bookkeeping and use the reach only as an observable, and the covered row is the one that
/// still tells `Flash` and `Toast` apart. A window the reader can see answers `Marks` for every
/// unfocused position and would flatten the very distinction they read.
pub(crate) fn on_a_screen(focused: bool) -> notify::WindowPlace {
    notify::WindowPlace {
        focused,
        hidden: false,
        exposed: false,
        taskbar_is_auto_hidden: false,
        icon_stands_while_hidden: false,
        application_is_active: false,
    }
}

pub(crate) fn one_turn(
    tabs: &mut [TabState],
    active: usize,
    focused: bool,
    next: &mut attention::Places,
) {
    with_attended(|registry| {
        settle_attention(
            tabs,
            registry,
            active,
            on_a_screen(focused),
            BOTH_NOTIFICATION_ROWS_ON,
            next,
            Instant::now(),
            None,
            &mut Vec::new(),
        )
    });
}

/// The out door, over a bare tab — **the runtime's own function**, so a fixture cannot drift
/// away from what the window does. `Runtime::answer_attention` is this call plus the borrow
/// split a window needs and a one-tab fixture does not.
pub(crate) fn answer(
    tabs: &mut [TabState],
    index: usize,
    seat: SeatId,
    by: UserInputKind,
    next: &mut attention::Places,
    trace: Option<&attention_trace::Trace>,
) {
    with_attended(|registry| {
        answer_attention_in(
            &mut tabs[index],
            registry,
            seat,
            by,
            attention::Reach::Nothing,
            next,
            Instant::now(),
            trace,
        );
    });
}

/// The same window, in logical pixels, on a 200% display and on a 150% one —
/// which is what a drag across that seam leaves behind (§7.50: the system's
/// suggested rectangle is a similarity of the one the window had).
pub(crate) const CARDS_AT_200: (f32, f32) = (1000.0, 2.0);

pub(crate) const CARDS_AT_150: (f32, f32) = (750.0, 1.5);

/// The card column of a window holding `tabs` tabs, scrolled `scroll`
/// physical pixels, on a display of a stated height and scale.
pub(crate) fn cards_column(
    (height, scale): (f32, f32),
    tabs: usize,
    scroll: f32,
) -> seats::FocusRailGeometry {
    seats::focus_rail_geometry(
        height,
        scale,
        seats::FOLIO_BAR,
        tabs,
        0,
        scroll,
        seats::RailState {
            focus: true,
            ..seats::RailState::default()
        },
    )
    .expect("focus mode puts a column on screen")
}

pub(crate) fn placement(bounds: WindowBoundsV1, maximized: bool) -> RestoredPlacement {
    RestoredPlacement {
        size: LogicalSize::new(f64::from(bounds.width), f64::from(bounds.height)),
        position: Some(LogicalPosition::new(
            f64::from(bounds.x),
            f64::from(bounds.y),
        )),
        maximized,
    }
}

pub(crate) fn hyperlink_hit(uri: &str) -> HyperlinkHit {
    HyperlinkHit {
        id: None,
        uri: uri.to_owned(),
        start: bt_doc::ContentAnchor::Live {
            screen: bt_doc::ScreenId::Primary,
            point: bt_doc::GridPoint { row: 1, column: 2 },
            bias: Bias::Before,
            generation: bt_doc::GridGeneration(1),
        },
        end: bt_doc::ContentAnchor::Live {
            screen: bt_doc::ScreenId::Primary,
            point: bt_doc::GridPoint { row: 1, column: 5 },
            bias: Bias::After,
            generation: bt_doc::GridGeneration(1),
        },
    }
}

/// **A ledger in which every name is an ordinary local file**, for the arms whose subject is not
/// the folder question (audit 3 C-2). It was `fn no_directories(_: &Path) -> bool { false }` until
/// the routing table stopped asking a disk and started reading a pane's ledger; `None` is a real
/// answer now — *nobody has asked yet* — so a test about some other arm has to say which.
pub(crate) fn no_directories(_: &Path) -> Option<bt_term::PathVerdict> {
    Some(a_local_file())
}

pub(crate) struct PtyPresentationHarness {
    pub(crate) session: DualPlaneSession,
    pub(crate) projection: ViewportProjection,
    pub(crate) pending: LatestFrameSlot,
    pub(crate) last_presented: Option<ViewportFrame>,
    pub(crate) publications: usize,
    /// **What the P0 fix is measured in.** Every call this harness makes to
    /// `DualPlaneSession::viewport_frame` — the whole-grid capture, the
    /// projection and the decoration pass that an animation tick used to
    /// pay for sixty times a second.
    pub(crate) viewport_frames: usize,
    /// [`WindowRuntime::terminal_content_revision`], on the same bump: a frame
    /// that actually entered the slot.
    pub(crate) content_revision: u64,
    /// [`WindowRuntime::presented_picture_revision`], on the same bump: a frame
    /// that actually reached the glass.
    pub(crate) presented_revision: u64,
}

impl PtyPresentationHarness {
    pub(crate) fn new(columns: u32, rows: u32) -> Self {
        install_host_answers();
        let session = DualPlaneSession::new(
            NonZeroU32::new(columns).unwrap(),
            NonZeroU32::new(rows).unwrap(),
        );
        let projection = session.new_projection(session.layout_key());
        Self {
            session,
            projection,
            pending: LatestFrameSlot::default(),
            last_presented: None,
            publications: 0,
            viewport_frames: 0,
            content_revision: 0,
            presented_revision: 0,
        }
    }

    /// What `Runtime::picture_on_glass` reads, off this harness's mirror of
    /// the same five facts.
    fn picture_on_glass(&self) -> PictureOnGlass {
        PictureOnGlass {
            frame_pending: self.pending.pending_frame().is_some(),
            has_presented_frame: self.last_presented.is_some(),
            presentation_hold: self.projection.presentation_hold(),
            content_revision: self.content_revision,
            presented_revision: self.presented_revision,
        }
    }

    /// One turn of the tab strip's indeterminate ring.
    ///
    /// `reuse` is the policy under test, injected rather than called
    /// directly so a test can run the *mutant* — the unconditional
    /// reprojection this window shipped with — through the identical loop
    /// and show what it costs.
    pub(crate) fn chrome_tick(&mut self, reuse: fn(PictureOnGlass) -> bool) {
        if reuse(self.picture_on_glass()) {
            // `Runtime::present_retained_picture`: the glass is redrawn
            // from the frame it already holds. No session, no projection.
            self.present_pending();
            return;
        }
        self.publish_expose_frame();
        self.present_pending();
    }

    /// `publish_frame_inner` for a source that is not PTY output: composes
    /// unconditionally, with no unchanged-frame gate to fall back on.
    pub(crate) fn publish_expose_frame(&mut self) -> bool {
        self.publish_expose_frame_inner(false)
    }

    fn publish_expose_frame_inner(&mut self, skip_unchanged: bool) -> bool {
        self.session.refresh_projection(&mut self.projection);
        self.viewport_frames += 1;
        let frame = self.session.viewport_frame(&mut self.projection).unwrap();
        if self.projection.presentation_hold() && self.last_presented.is_some() {
            return false;
        }
        if skip_unchanged
            && pty_frame_is_unchanged(
                self.pending.pending_frame(),
                self.last_presented.as_ref(),
                &frame,
            )
        {
            return false;
        }
        self.content_revision += 1;
        self.pending
            .publish(
                frame,
                FrameTrigger {
                    occurred_at: Instant::now(),
                    source: FrameSource::Expose,
                },
            )
            .unwrap();
        self.publications += 1;
        true
    }

    pub(crate) fn feed_drain(&mut self, bytes: &[u8]) -> bool {
        self.session.feed(bytes).unwrap();
        self.publish_pty_frame()
    }

    pub(crate) fn finish_synchronized_update(&mut self) -> (bool, bool) {
        let finished = self
            .session
            .finish_synchronized_update(Instant::now())
            .unwrap();
        let published = finished && self.publish_pty_frame();
        (finished, published)
    }

    pub(crate) fn publish_pty_frame(&mut self) -> bool {
        self.session.refresh_projection(&mut self.projection);
        self.viewport_frames += 1;
        let frame = self.session.viewport_frame(&mut self.projection).unwrap();
        // Mirror publish_frame_inner's combined review/exact-source presentation hold.
        if self.projection.presentation_hold() && self.last_presented.is_some() {
            return false;
        }
        if pty_frame_is_unchanged(
            self.pending.pending_frame(),
            self.last_presented.as_ref(),
            &frame,
        ) {
            return false;
        }
        self.pending
            .publish(
                frame,
                FrameTrigger {
                    occurred_at: Instant::now(),
                    source: FrameSource::PtyOutput,
                },
            )
            .unwrap();
        self.content_revision += 1;
        self.publications += 1;
        true
    }

    pub(crate) fn present_pending(&mut self) -> bool {
        let Some((frame, _)) = self.pending.take() else {
            return false;
        };
        self.last_presented = Some(frame);
        self.presented_revision = self.content_revision;
        true
    }
}

pub(crate) fn frame_row_text(frame: &ViewportFrame, row: usize) -> String {
    let columns = frame.columns.get() as usize;
    frame.cells[row * columns..(row + 1) * columns]
        .iter()
        .map(|cell| cell.text.as_str())
        .collect()
}

/// Everything a pane is showing, as one string, so a test can ask whether a
/// word is on the glass without knowing which row it landed on.
fn frame_text(frame: &ViewportFrame) -> String {
    (0..frame.drawable_rows())
        .map(|row| frame_row_text(frame, row))
        .collect::<Vec<_>>()
        .join("\n")
}

/// **The window this bug lives in**: the pane holding the keyboard, and a
/// pane beside it.
///
/// Driven through the same three steps the runtime takes on every turn of
/// its loop, in the same order and with the same dependency between them:
/// `drain_pty` hears every shell, `publish_frame_inner` composes **the
/// focused leaf only** and may drop the frame, and `redraw` — which runs for
/// a frame that reached the slot and for nothing else — is the one and only
/// place the *other* pane is projected and drawn.
///
/// That last sentence is the whole bug: judge the drain by the focused
/// pane's picture and a sibling that has just spoken loses the pass it is
/// painted in.
pub(crate) struct TwoPaneHarness {
    focused: DualPlaneSession,
    focused_projection: ViewportProjection,
    sibling: DualPlaneSession,
    sibling_projection: ViewportProjection,
    pending: LatestFrameSlot,
    /// `WindowRuntime::last_presented_frame` — the focused leaf's copy, and what
    /// the unchanged-frame gate compares against.
    focused_on_glass: Option<ViewportFrame>,
    /// `TermView::last_presented_frame` for the pane beside it: what the
    /// user can actually read in that half of the window.
    sibling_on_glass: Option<ViewportFrame>,
    /// [`WindowRuntime::unpainted_pane_output`].
    unpainted_pane_output: bool,
    pub(crate) presents: usize,
    /// Every projection this window paid for, both panes counted — the P0
    /// meter, so that a repair for one pane can be shown not to have bought
    /// back the whole-window recompose P0 removed.
    pub(crate) viewport_frames: usize,
}

impl TwoPaneHarness {
    pub(crate) fn new(columns: u32, rows: u32) -> Self {
        install_host_answers();
        let pane = || {
            let session = DualPlaneSession::new(
                NonZeroU32::new(columns).unwrap(),
                NonZeroU32::new(rows).unwrap(),
            );
            let projection = session.new_projection(session.layout_key());
            (session, projection)
        };
        let (focused, focused_projection) = pane();
        let (sibling, sibling_projection) = pane();
        Self {
            focused,
            focused_projection,
            sibling,
            sibling_projection,
            pending: LatestFrameSlot::default(),
            focused_on_glass: None,
            sibling_on_glass: None,
            unpainted_pane_output: false,
            presents: 0,
            viewport_frames: 0,
        }
    }

    /// One turn of `about_to_wait`: drain both shells, publish if anything
    /// arrived, then the redraw that publish asked for.
    pub(crate) fn turn(
        &mut self,
        focused_bytes: &[u8],
        sibling_bytes: &[u8],
        says_nothing_new: fn(bool, bool) -> bool,
    ) {
        let mut arrived = false;
        if !focused_bytes.is_empty() {
            self.focused.feed(focused_bytes).unwrap();
            arrived = true;
        }
        if !sibling_bytes.is_empty() {
            self.sibling.feed(sibling_bytes).unwrap();
            arrived = true;
            // `drain_tab_pty`: a leaf that is not this tab's focused leaf
            // has spoken, which is what `Runtime::drain_pty` raises the bit
            // for.
            self.unpainted_pane_output = true;
        }
        if arrived {
            self.publish_pty_frame(says_nothing_new);
        }
        self.redraw();
    }

    /// `publish_frame_inner` for a PTY drain: compose the focused leaf, then
    /// drop the frame only if the whole window has nothing to say.
    fn publish_pty_frame(&mut self, says_nothing_new: fn(bool, bool) -> bool) {
        self.focused
            .refresh_projection(&mut self.focused_projection);
        self.viewport_frames += 1;
        let frame = self
            .focused
            .viewport_frame(&mut self.focused_projection)
            .unwrap();
        if says_nothing_new(
            pty_frame_is_unchanged(
                self.pending.pending_frame(),
                self.focused_on_glass.as_ref(),
                &frame,
            ),
            self.unpainted_pane_output,
        ) {
            return;
        }
        self.pending
            .publish(
                frame,
                FrameTrigger {
                    occurred_at: Instant::now(),
                    source: FrameSource::PtyOutput,
                },
            )
            .unwrap();
    }

    /// `Runtime::redraw`. No frame in the slot, no pass — and the sibling
    /// goes on showing whatever it last showed.
    fn redraw(&mut self) {
        let Some((frame, _)) = self.pending.take() else {
            return;
        };
        self.sibling
            .refresh_projection(&mut self.sibling_projection);
        self.viewport_frames += 1;
        self.sibling_on_glass = Some(
            self.sibling
                .viewport_frame(&mut self.sibling_projection)
                .unwrap(),
        );
        self.focused_on_glass = Some(frame);
        self.unpainted_pane_output = false;
        self.presents += 1;
    }

    pub(crate) fn sibling_shows(&self, needle: &str) -> bool {
        self.sibling_on_glass
            .as_ref()
            .is_some_and(|frame| frame_text(frame).contains(needle))
    }

    pub(crate) fn focused_shows(&self, needle: &str) -> bool {
        self.focused_on_glass
            .as_ref()
            .is_some_and(|frame| frame_text(frame).contains(needle))
    }
}

// Runtime needs a window and a GPU. Exercise real terminal bytes,
// projection, equivalence and frame slots here; the wiring test below
// checks the Runtime doors that the headless harness cannot call.
pub(crate) fn wheel_pane_at_top() -> PtyPresentationHarness {
    let mut pane = PtyPresentationHarness::new(20, 3);
    pane.feed_drain(b"zero\r\none\r\ntwo\r\nthree\r\nfour\r\nfive");
    pane.projection.scroll_to_top();
    pane.publish_expose_frame();
    pane.present_pending();
    assert!(pane.projection.scroll_offset_subpixels() > 0);
    pane.publications = 0;
    pane
}

pub(crate) fn flush_test_wheel(pane: &mut PtyPresentationHarness, notches: f32) -> bool {
    let burst = WheelBurst::of(MouseScrollDelta::LineDelta(0.0, notches / 2.0))
        .plus(MouseScrollDelta::LineDelta(0.0, notches / 2.0))
        .unwrap();
    let MouseScrollDelta::LineDelta(_, lines) = burst.delta() else {
        panic!("line reports stay in their own currency");
    };
    let before = pane.projection.scroll_offset_subpixels();
    let mut remainder = f64::from(lines) * pane.projection.cell_height_subpixels().get() as f64;
    pane.projection
        .scroll_by_subpixels(drain_whole_units(&mut remainder, 1.0));
    let moved = pane.projection.scroll_offset_subpixels() != before;
    pane.publish_expose_frame_inner(true);
    moved
}

pub(crate) fn scale_task(content_key: &str, width: u32) -> bt_term::InlineImageScaleTask {
    bt_term::InlineImageScaleTask {
        occurrence_id: 0,
        content_key: content_key.to_owned(),
        rgba: Arc::from([0_u8, 0, 0, 255]),
        width_px: 1,
        height_px: 1,
        display_width_px: width,
        display_height_px: width,
    }
}

pub(crate) fn assert_close(left: f32, right: f32, what: &str) {
    assert!((left - right).abs() < 0.01, "{what}: {left} is not {right}");
}

// ── the window's title, once a frame at most (0.4.5 ticket 49) ────────────
//
// `Runtime` cannot be built without a window, so the policy is run on the real
// `TitleSlot` the window keeps — the same `want` the five roads call and the same
// `take_due` `Runtime::flush_title` spends — and the two facts about the runtime
// that a slot cannot show are read through `bt_source`.

/// The display frame the title tests are paced to: 60 Hz, as `FrameClock` is
/// born with.
pub(crate) const TITLE_FRAME: Duration = pace::DEFAULT_FRAME_INTERVAL;

/// A tab holding two terminal leaves at a deliberately lopsided ratio, solved
/// against a real viewport.
///
/// Uneven on purpose: two equal panes would let a mixed-up rectangle answer
/// the right number by accident, and the pin below would prove nothing. The
/// persisted shape is the one `seats.rs` documents for a row split, which is
/// also the only constructor that lets a test choose the ratio.
pub(crate) fn solved_lopsided_split(
    dpi_milli: u32,
    render_physical: PhysicalSize<u32>,
) -> (seats::Seats, SeatLayout) {
    let term = || {
        Box::new(bt_persist::LayoutNodeV1::Leaf(
            bt_persist::LeafNodeV1::Term(bt_persist::TermLeafV1 {
                profile_id: "pwsh.exe".to_owned(),
                cwd: String::new(),
                manual_name: None,
                card_skip: 0,
                last_command: String::new(),
                agent: None,
                session: None,
            }),
        ))
    };
    let node = bt_persist::LayoutNodeV1::Split(bt_persist::SplitNodeV1 {
        dir: bt_persist::SplitDirV1::Row,
        ratio: 800_000,
        children: [term(), term()],
    });
    let seats = seats::Seats::from_persisted(&node);
    let metrics = seats::seat_metrics(dpi_milli);
    let viewport = seats::logical_viewport(
        render_physical.width,
        render_physical.height,
        seats::scale_ppm(dpi_milli),
        0,
        seats::folio_band_device_px(seats::scale_ppm(dpi_milli)),
    );
    let layout = seats
        .solve(viewport, &metrics, SizePolicy::Lawful)
        .expect("a 1600x900 window divides four to one");
    (seats, layout)
}

/// The scheduling half of `Runtime`, with no GPU in it.
///
/// Every decision below is taken by the *production* functions — `plan_grid_change`,
/// `service_pending_pty_resize`, `commit_leaf_resize`, `pty_resize_wake_deadline` — driven
/// against a real `DualPlaneSession` fed real OSC 133 bytes. What the harness itself owns is
/// only the bookkeeping the runtime does around them, and the fake ConPTY: this leaf has no
/// child, so the `PtySession::resize` call `commit_leaf_resize` makes is recorded from the
/// decision that makes it rather than from the call.
pub(crate) struct ResizeGateHarness {
    pub(crate) session: DualPlaneSession,
    pending: Option<PendingPtyResize>,
    pub(crate) grid: GridSize,
    pub(crate) conpty: GridSize,
    /// **What the child was actually told**, in order. A release is not a notification: a
    /// gesture that ends on the grid the child already holds is released like any other and
    /// tells it nothing, which is why this reads `commit_leaf_resize`'s own answer.
    pub(crate) requests: Vec<GridSize>,
    /// Releases that ended the other way: the transaction was settled and the child was left
    /// alone. Counted so a test can say the gesture *did* end, rather than only that the child
    /// heard nothing about it.
    pub(crate) settlements: usize,
    /// Whether a button is still held on the thing that is moving this rectangle — a
    /// divider, or the window's own frame in the OS's modal loop.
    pub(crate) hand_down: bool,
}

impl ResizeGateHarness {
    pub(crate) fn new(columns: u16, rows: u16) -> Self {
        install_host_answers();
        let grid = grid_of(columns, rows);
        Self {
            session: DualPlaneSession::new(
                NonZeroU32::from(grid.columns),
                NonZeroU32::from(grid.rows),
            ),
            pending: None,
            grid,
            conpty: grid,
            requests: Vec::new(),
            settlements: 0,
            hand_down: false,
        }
    }

    pub(crate) fn feed(&mut self, bytes: &[u8], at: Instant) {
        self.session.feed_at(bytes, at).unwrap();
    }

    /// One `WindowEvent::Resized` worth of work: the seat has already moved, the solve has
    /// answered `columns`, and this is everything `Runtime::resize` does with that answer.
    pub(crate) fn drag_to(&mut self, columns: u16, at: Instant) {
        let next = grid_of(columns, self.grid.rows.get());
        if let Some(reflow) = plan_grid_change(
            &mut self.pending,
            next,
            self.conpty,
            self.grid,
            PhysicalSize::new(u32::from(columns) * 8, 600),
            at,
        ) {
            self.session
                .resize_at(
                    NonZeroU32::from(reflow.columns),
                    NonZeroU32::from(reflow.rows),
                    at,
                )
                .unwrap();
            self.grid = reflow;
        }
    }

    /// One `WindowEvent::Resized` **from the top**: the gate `Runtime::resize` opens with,
    /// then the solve, then everything [`Self::drag_to`] already models.
    ///
    /// The solve is stood in for rather than run — it wants a GPU — by the arithmetic it
    /// actually performed on the machine this bug came off: this pane is the middle third of
    /// a three-pane window, and a cell of the shipped face at 200% is 19 physical pixels
    /// wide. `CellMetrics::grid_for_pixels`' own floor is applied, because the floor is where
    /// the reported "约 2-4 列" came from.
    pub(crate) fn window_resized(
        &mut self,
        physical: PhysicalSize<u32>,
        minimized: bool,
        at: Instant,
    ) {
        if !resize_worth_solving(minimized, physical) {
            return;
        }
        let columns = ((physical.width / 3) / 19)
            .clamp(
                u32::from(bt_render::CellMetrics::MIN_COLUMNS),
                u32::from(u16::MAX),
            )
            .try_into()
            .expect("clamped into u16 immediately above");
        self.drag_to(columns, at);
    }

    /// One `about_to_wait`: drain has already happened, and this is what the loop then owes.
    pub(crate) fn tick(&mut self, at: Instant) {
        let (pending, _) = service_pending_pty_resize(&mut self.pending, at, self.hand_down);
        let Some(pending) = pending else {
            return;
        };
        let mut reanchor_debt = false;
        let commit = commit_leaf_resize(
            &mut self.session,
            None,
            ResizeReanchor {
                pending: &mut reanchor_debt,
                integration: profiles::Integration::PowerShellOptIn,
            },
            ReleaseGrids {
                local: self.grid,
                conpty: self.conpty,
                next: pending.grid,
            },
            pending.physical,
            at,
        )
        .unwrap();
        // Exactly what `ShellSession::release_due_size` writes back.
        self.grid = pending.grid;
        self.conpty = pending.grid;
        if commit.told_the_child {
            self.requests.push(pending.grid);
        } else if commit.reconciled {
            self.settlements += 1;
        }
    }

    /// One turn of `Runtime::finish_resize_if_quiescent`: whether this closed a transaction.
    pub(crate) fn quiesce(&mut self, at: Instant) -> bool {
        self.session.finish_resize_if_quiescent(at).unwrap()
    }
}

/// One shell's address, for the dispatch probes that only care that work is routed somewhere.
pub(crate) fn probe_leaf() -> ShellAddress {
    ShellAddress {
        window: WindowId::from(1_u64),
        leaf: LeafId {
            tab: TabId(1),
            seat: SeatId(1),
        },
    }
}

pub(crate) fn grid_of(columns: u16, rows: u16) -> GridSize {
    GridSize {
        columns: std::num::NonZeroU16::new(columns).unwrap(),
        rows: std::num::NonZeroU16::new(rows).unwrap(),
    }
}

/// A tab of two terminal panes and the geometry that made them, at 1x in a
/// 1600x900 window.
///
/// `leading` decides which side the *arriving* pane takes, and the tests
/// below use `true` deliberately: with the new pane on the left, the
/// survivor's corner genuinely travels, and a FLIP that only ever changed an
/// extent would leave two of the three clauses of the counter-scale untested.
pub(crate) fn split_window(
    leading: bool,
) -> (seats::Seats, SeatLayout, SeatLayout, SeatId, SeatId) {
    let metrics = seats::seat_metrics(1_000);
    let viewport = seats::logical_viewport(
        1600,
        900,
        seats::scale_ppm(1_000),
        0,
        seats::folio_band_device_px(seats::scale_ppm(1_000)),
    );
    let mut seats = seats::Seats::lone_terminal();
    let survivor = seats.identity();
    let before = seats
        .solve(viewport, &metrics, SizePolicy::Lawful)
        .expect("a lone leaf solves");
    let arriving = seats
        .split_terminal(&metrics, survivor, bt_layout::Axis::Row, leading)
        .expect("a 1600x900 window divides");
    let after = seats
        .solve(viewport, &metrics, SizePolicy::Lawful)
        .expect("the split solves");
    (seats, before, after, survivor, arriving)
}

/// Every pane's box in physical pixels, in the solver's own order — the
/// shape [`Runtime::pane_rects`] hands [`PaneMotion`].
pub(crate) fn pane_rects_of(layout: &SeatLayout) -> Vec<(SeatId, [f32; 4])> {
    layout
        .rects
        .iter()
        .filter_map(|placement| {
            let device = placement.device_rect?;
            Some((
                placement.id,
                [
                    device.left as f32,
                    device.top as f32,
                    device.right as f32,
                    device.bottom as f32,
                ],
            ))
        })
        .collect()
}

pub(crate) fn pane_box_of(layout: &SeatLayout, seat: SeatId) -> [f32; 4] {
    pane_rects_of(layout)
        .into_iter()
        .find(|(id, _)| *id == seat)
        .expect("the seat was placed")
        .1
}

/// A tab holding one files column and one terminal, with the column rooted.
pub(crate) fn tab_with_a_files_column(id: u64, root: &str) -> TabState {
    let (seats, _, _, files, _preview) =
        revive_plan(&saved_files_and_terminal(bt_persist::FilesLeafV1 {
            view: bt_persist::FilesViewV1::Files,
            root: root.to_owned(),
            open: Vec::new(),
            sel: None,
            width: 240,
            remotes_open: false,
        }));
    let terminals = seats.terminals();
    let focused = terminals[0];
    let sessions: BTreeMap<SeatId, TerminalPane> = terminals
        .iter()
        .map(|s| (*s, leaf_saying("SHELL")))
        .collect();
    let (layout, overflow) = cross_solve(&seats);
    assemble_tab_state(
        TabId(id),
        sessions,
        files,
        preview::PreviewPool::default(),
        PreviewPanes::default(),
        BTreeMap::new(),
        focused,
        TabSeed::default(),
        seats,
        layout,
        overflow,
    )
}

// ── C36-C38 / L157-L167: the tree's state, lazily fed ──────────────────

pub(crate) fn dir_entry(name: &str, is_dir: bool) -> files::DirEntry {
    files::DirEntry {
        name: name.to_owned(),
        is_dir,
        is_symlink: false,
    }
}

pub(crate) fn listed(entries: Vec<files::DirEntry>) -> files::DirOutcome {
    files::DirOutcome::Listed(files::DirListing {
        entries,
        omitted: 0,
        canonical: None,
    })
}

/// A tab holding one files column, and that column's seat.
pub(crate) fn files_column(root: &str) -> (TabState, SeatId) {
    let tab = tab_with_a_files_column(1, root);
    let seat = tab.seats.files()[0];
    (tab, seat)
}

/// One formula's picture, without an engine.
///
/// The pixels are never looked at — every assertion about a formula is about
/// the *box*: how much room the page gave it and where it put it. A test that
/// needed real pixels would be a test of Typst.
pub(crate) fn one_picture(
    source: &str,
    mode: MathMode,
    em_px: f32,
    (width_px, height_px, baseline_px): (u32, u32, f32),
) -> DocumentMath {
    let mut math = DocumentMath::default();
    math.insert(
        &PreviewMathKey {
            source: source.to_owned(),
            mode,
            em_milli_px: math_em_milli(em_px),
            foreground_rgb: [0, 0, 0],
        },
        PreviewMathPicture {
            key: format!("test:{source}"),
            rgba: Arc::from(vec![0_u8; (width_px * height_px * 4) as usize].into_boxed_slice()),
            width_px,
            height_px,
            baseline_px,
        },
    );
    math
}

/// The words a card is drawing, in the order it draws them.
pub(crate) fn card_text(rendered: &BuiltMarkdown) -> Vec<String> {
    rendered
        .body
        .paragraphs
        .iter()
        .map(|paragraph| {
            paragraph
                .runs
                .iter()
                .map(|run| run.text.as_str())
                .collect::<String>()
        })
        .collect()
}

/// One decode, in the shape the store holds it.
pub(crate) fn a_decode(content: &str, native: (u32, u32), bytes: usize) -> PeekCacheEntry {
    PeekCacheEntry::Ready {
        key: content.to_owned(),
        rgba: Arc::from(vec![0_u8; bytes].into_boxed_slice()),
        width_px: native.0,
        height_px: native.1,
        native_size: None,
    }
}

/// **A read of a file's pixels out under an identity of its own**, as the computation lane admits
/// each request — the record a surface's ask files, for the tests whose subject is not which read
/// an answer is for. No two calls in the process share one.
pub(crate) fn a_read_out() -> PeekCacheEntry {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    PeekCacheEntry::Pending {
        asked: computation_lane::ComputationId::from(
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
        ),
        once_more: false,
    }
}

/// One exact-size raster, in the shape a picture surface holds it.
pub(crate) fn a_held_raster(content: &str, (width_px, height_px): (u32, u32)) -> PeekThumbnail {
    PeekThumbnail {
        content_key: content.to_owned(),
        key: bt_term::display_texture_key(content, width_px, height_px),
        rgba: Arc::from(
            vec![0_u8; (width_px as usize) * (height_px as usize) * 4].into_boxed_slice(),
        ),
        width_px,
        height_px,
    }
}

/// The page in the sharpening fixture: one screenshot, drawn in a column
/// 800 physical pixels wide.
const SHARPEN_SOURCE: &str = "![a shot](shots/one.png)\n";

const SHARPEN_DOCUMENT: &str = r"D:\proj\README.md";

pub(crate) const SHARPEN_CONTENT: &str = "content-a";

const SHARPEN_MEASURE: f32 = 800.0;

pub(crate) const SHARPEN_NATIVE: [u32; 2] = [1024, 768];

/// The raster the page is standing on: sharpened to some earlier, narrower
/// column.
const SOFT: [u32; 2] = [240, 180];

/// One rebuild of that page, resolved the way the window resolves it: the
/// real [`answer_one_picture`] in front of two real stores, and every read
/// it asks for latched by the decode store's own `Pending`.
pub(crate) fn resolve_sharpening_page(
    peek: &mut PeekCache,
    rasters: &mut MarkdownPictures,
    standing: &DocumentPictures,
    reads: &mut usize,
) -> DocumentPictures {
    let blocks = preview::parse_markdown(SHARPEN_SOURCE);
    resolve_document_pictures(
        &blocks,
        Some(&host_path(SHARPEN_DOCUMENT)),
        bt_render::Theme::Dark,
        PictureReach::from_the_top(),
        standing,
        &mut |path, fill, standing| {
            let mut needs_pixels = false;
            let answer = answer_one_picture(
                peek,
                rasters,
                standing,
                path,
                fill,
                SHARPEN_MEASURE,
                Instant::now(),
                &mut needs_pixels,
            );
            if needs_pixels {
                *reads += 1;
                peek.insert(bt_term::normalized_local_image_path_key(path), a_read_out());
            }
            answer
        },
    )
}

/// **A page drawing a soft raster whose decode the store has let go of**, one
/// rebuild in — the fixture both halves of the sharpening rule are asked of.
pub(crate) struct Sharpening {
    pub(crate) page: DocumentPictures,
    pub(crate) peek: PeekCache,
    pub(crate) rasters: MarkdownPictures,
    pub(crate) file: PathBuf,
    pub(crate) reads: usize,
}

pub(crate) fn a_page_that_wants_a_sharper_picture() -> Sharpening {
    let file = host_path(r"D:\proj\shots/one.png");
    let mut standing = DocumentPictures::default();
    standing.by_source.insert(
        "shots/one.png".to_owned(),
        MarkdownPicture::Ready {
            key: bt_term::display_texture_key(SHARPEN_CONTENT, SOFT[0], SOFT[1]),
            content: SHARPEN_CONTENT.to_owned(),
            rgba: Arc::from(
                vec![0_u8; (SOFT[0] as usize) * (SOFT[1] as usize) * 4].into_boxed_slice(),
            ),
            raster: SOFT,
            native: SHARPEN_NATIVE,
        },
    );
    standing.files.insert(file.clone());
    let mut peek = PeekCache::with_budget(4 * 1024 * 1024);
    let mut rasters = MarkdownPictures::default();
    let mut reads = 0_usize;
    let page = resolve_sharpening_page(&mut peek, &mut rasters, &standing, &mut reads);
    Sharpening {
        page,
        peek,
        rasters,
        file,
        reads,
    }
}

/// The same, standing between two given rows of the page.
pub(crate) fn row_box(
    at: preview_select::Place,
    len: usize,
    text: &str,
    top: f32,
    bottom: f32,
) -> PreviewTextBox {
    PreviewTextBox {
        piece: PreviewTextPiece {
            at,
            len,
            lead: 0,
            atoms: Vec::new(),
            atomic: false,
        },
        rect: [0.0, top, 200.0, bottom],
        clip: [0.0, 0.0, 400.0, 400.0],
        paragraph: Some(bt_render::PreviewParagraph {
            runs: vec![bt_render::PreviewRun {
                text: text.to_owned(),
                color: [0, 0, 0],
                mono: false,
                bold: false,
                italic: false,
                font_scale: 1.0,
                inline_box_px: None,
            }],
            rect: [0.0, top, 200.0, bottom],
            font_size_px: 14.0,
            line_height_px: 20.0,
            wrap: true,
            letter_spacing_em: 0.0,
            align_right: false,
            align_center: false,
            cell_advance: None,
        }),
    }
}

/// A source block standing at a given index, in a face eight pixels wide and
/// twenty tall — the numbers a test can do arithmetic in its head with.
pub(crate) fn source_block(index: usize, at: usize, text: &str) -> MarkdownSourceBlock {
    MarkdownSourceBlock {
        index,
        range: at..at + text.len() + 1,
        lines: preview_edit::display_lines(text),
        text: text.to_owned(),
        font_size: 14.0,
        line_height: 20.0,
        advance: 8.0,
    }
}

/// The same block in the slot the document carries it in — the monospace
/// face, which is what a fence, a table and a formula wear (§7.1.3w).
pub(crate) fn mono_caret_block(index: usize, at: usize, text: &str) -> MarkdownCaretBlock {
    MarkdownCaretBlock::Mono(source_block(index, at, text))
}

/// **The caret's block in the prose face**: the same bytes, the same range,
/// set in the body face at twenty pixels a line (§7.1.3w).
pub(crate) fn prose_caret_block(index: usize, at: usize, text: &str) -> MarkdownCaretBlock {
    let metrics = seats::preview_markdown_metrics(1.0);
    MarkdownCaretBlock::Prose(MarkdownProseBlock {
        index,
        range: at..at + text.len() + 1,
        lines: prose_source_lines(text),
        text: text.to_owned(),
        heading: text.starts_with('#'),
        font_size: metrics.font_size,
        line_height: metrics.line_height,
    })
}

/// A page of paragraphs, one word each.
pub(crate) fn prose(words: &[&str]) -> Vec<preview::MarkdownBlock> {
    words
        .iter()
        .map(|word| preview::MarkdownBlock::Paragraph(vec![preview::Span::plain(word)]))
        .collect()
}

/// How wide a run of text is in a face eight pixels to the character — the
/// half of a stub shaper that is worth naming once. The counting closure
/// around it stays in each test, because what a test asserts about a shaper
/// is how often *it* asked.
pub(crate) fn cell_ink(runs: &[bt_render::PreviewRun]) -> f32 {
    runs.iter()
        .map(|run| run.text.chars().count())
        .sum::<usize>() as f32
        * 8.0
}

/// Just the pixels a document renders to, for the tests that are about
/// pixels. The links beside them are measured by the shaper and asked for
/// where a `Renderer` is, which is not here.
pub(crate) fn markdown_body(
    body: [f32; 4],
    metrics: seats::PreviewMarkdownMetrics,
    scroll: [f32; 2],
    bars: BlockScrollPaint<'_>,
    document: (&[preview::MarkdownBlock], &preview_viewport::Layout),
    palette: &bt_render::ChromePalette,
) -> bt_render::PreviewBody {
    // The intrinsics are the fences' highlighting and nothing else here, so
    // a test about pixels can pass none and get the ink it always got.
    let document = MarkdownPage {
        blocks: document.0,
        intrinsic: &[],
        layout: document.1,
        live: MarkdownLive::default(),
    };
    build_preview_markdown_body(
        body,
        metrics,
        scroll,
        bars,
        document,
        palette,
        PageArt {
            math: &DocumentMath::default(),
            pictures: &DocumentPictures::default(),
            theme: bt_render::Theme::Dark,
        },
    )
    .body
}

/// The bars at rest: the offsets under test, nothing lit, one device pixel
/// to the logical one.
/// A document key with both generations and the theme at rest.
///
/// Every test below that is not about a formula or a picture wants the same
/// four answers — the buffer, the face, the width and the scale — and naming
/// the other four at each of fourteen call sites said nothing except that
/// they were still zero.
pub(crate) fn document_key(
    buffer: &preview::PreviewBuffer,
    md_source: bool,
    width_px: f32,
    scale: f32,
) -> PreviewDocumentKey {
    preview_document_key(
        buffer,
        md_source,
        width_px,
        scale,
        PageArtKey {
            math_generation: 0,
            body_ink: [0, 0, 0],
            picture_generation: 0,
            picture_reach: PictureReach::from_the_top(),
            theme: bt_render::Theme::Dark,
        },
        None,
    )
}

pub(crate) fn rested_bars(offsets: &[f32]) -> BlockScrollPaint<'_> {
    BlockScrollPaint {
        offsets,
        lit: None,
        scale: 1.0,
    }
}

/// Whether one rectangle is wholly inside another.
pub(crate) fn inside(rect: [f32; 4], outer: [f32; 4]) -> bool {
    rect[0] >= outer[0] && rect[1] >= outer[1] && rect[2] <= outer[2] && rect[3] <= outer[3]
}

/// A measurer for the foot tests: every glyph half the point size wide,
/// which is about what Segoe UI averages and is exact enough to do
/// arithmetic with.
///
/// Deliberately not the real shaper. What these tests are about is the
/// *division* of a strip between two runs, and a fixture whose widths a
/// reader cannot compute in their head would be measuring the font instead
/// of the rule.
pub(crate) fn ruler(text: &str, size: f32) -> f32 {
    text.chars().count() as f32 * size / 2.0
}

// ── slice 3: quick edit ─────────────────────────────────────────────────

/// The surface a test's save is pressed on — any one will do: the answer is
/// said wherever the press was made.
pub(crate) const PRESSED_ON: PreviewSurface = PreviewSurface::Peek;

/// **One preview save on the request road, waited for** (S-6a): the press
/// (`PreviewBuffer::request_save`), the storage worker's answer within the
/// suite's patience (`PreviewSaves::settle`), and the answer heard by the
/// buffer — what `Ctrl+S` and the `DocumentsAnswered` turn after it do.
/// Answers what the pane that pressed is told; `None` for a press that was the
/// pending slot.
pub(crate) fn save_through(
    buffer: &mut preview::PreviewBuffer,
    saves: &mut preview::PreviewSaves,
) -> Option<preview::SaveOutcome> {
    match buffer.request_save(saves, PRESSED_ON) {
        preview::SaveAsked::Sent => {}
        preview::SaveAsked::Pending => return None,
        preview::SaveAsked::Refused(why) => return Some(preview::SaveOutcome::Failed(why)),
    }
    let mut said = None;
    for answer in saves.settle() {
        said = buffer.hear_save_answer(answer, saves);
    }
    said
}

/// **Every dirty buffer of `pool` saved as `Save all`, the quit and a stop hand it over** (S-6b,
/// S-6c): `PreviewPool::save_for_a_shut` on a storage lane the test holds, each job served by
/// the worker's own step, the answers heard by the buffers; what each buffer a close would lose
/// came to, by name (`PreviewPool::at_the_close`).
pub(crate) fn the_saves_of(pool: &mut preview::PreviewPool) -> Vec<(String, preview::AtTheClose)> {
    let (lane, jobs) = persist::StorageLane::scripted();
    let mut saves = preview::PreviewSaves::on(lane);
    let _ = pool.save_for_a_shut(&mut saves, |_| PRESSED_ON);
    let awaited = pool.close_awaited();
    while let Some(persist::ScriptedJob::Document(job)) = jobs.next() {
        let _ = serve_on_a_worker(job, None);
    }
    let mut answers = saves.take_answers();
    let _ = saves.deliver(&mut answers, &mut [&mut *pool]);
    awaited
        .into_iter()
        .filter_map(|awaited| {
            pool.at_the_close(awaited)
                .map(|(name, at)| (name.to_owned(), at))
        })
        .collect()
}

/// **A stop that cannot ask, over `pool`** (S-6c): every dirty buffer's save handed to a
/// storage lane the test holds, as the stop hands it (`PreviewPool::save_for_a_shut`, held in
/// `preview::StopKeeps` with what it waits for); each queued job then served by the worker's
/// own step, `crossings[n]` written into the file under the `n`th — the worker draining its
/// queue before its end — and a job past the list left unanswered, as one a worker let go at
/// its bound never answers; then what no file took kept in `recovered`
/// (`preview::StopKeeps::keep`). On a clone of `pool`, which the stop holds as its own.
pub(crate) fn the_stops_keep(
    pool: &preview::PreviewPool,
    recovered: &std::path::Path,
    at: std::time::SystemTime,
    crossings: &[Option<&[u8]>],
) -> Vec<preview::Kept> {
    the_stops_keep_and_its_pool(pool, recovered, at, crossings).0
}

/// [`the_stops_keep`], with the pool the stop held as it stands after the answers: the
/// buffers a test asks about once the stop has kept what it kept.
pub(crate) fn the_stops_keep_and_its_pool(
    pool: &preview::PreviewPool,
    recovered: &std::path::Path,
    at: std::time::SystemTime,
    crossings: &[Option<&[u8]>],
) -> (Vec<preview::Kept>, preview::PreviewPool) {
    let (lane, jobs) = persist::StorageLane::scripted();
    let mut saves = preview::PreviewSaves::on(lane);
    let mut held = pool.clone();
    let refused = held.save_for_a_shut(&mut saves, |_| PRESSED_ON);
    let mut keeps = preview::StopKeeps::default();
    keeps.handed(
        recovered,
        preview::HandedOver {
            awaited: held.close_awaited(),
            refused: refused
                .into_iter()
                .map(|(_, source, why)| (source, why))
                .collect(),
        },
    );
    keeps.hold(held);
    for crossing in crossings {
        let Some(persist::ScriptedJob::Document(job)) = jobs.next() else {
            break;
        };
        let _ = serve_on_a_worker(job, crossing.map(<[u8]>::to_vec));
    }
    let kept = keeps.keep(&mut saves, at);
    drop(jobs);
    let held = keeps
        .held()
        .first()
        .cloned()
        .expect("the stop held the pool");
    (kept, held)
}

/// **Serve one document request on a thread the thread door started** — the
/// storage worker's own step (`document_request::serve_document_between`) —
/// with `crossing` written into the file between the precondition read and the
/// exchange: a writer that crosses the save. Answers the role of the thread the
/// write ran on — this helper's own thread, a worker by construction, so the
/// answer says where the test ran the step and proves nothing about the
/// product's thread. Waits within the suite's patience.
pub(crate) fn serve_on_a_worker(
    job: document_request::DocumentJob,
    crossing: Option<Vec<u8>>,
) -> bt_platform::admission::Role {
    serve_on_a_volume(job, document_request::TheVolume, crossing)
}

/// **A drive without the exchange, as a test scripts it**
/// (T-PREVIEW-NO-EXCHANGE-RULING): its exchange answers `ERROR_NOT_SUPPORTED`
/// (50), the code a Windows volume without `ReplaceFileW`'s operation gives,
/// classified by the platform's own rule (`bt_platform::volume_cannot_replace`),
/// and touches nothing; it names itself drive `drive`. The plain road's rename
/// is the disk's own (`bt_persist::commit_staged`). `seen` records the staged
/// copy each refused exchange was handed and the copy each rename put in place,
/// so a test sees whether the copy staged before the check is what went in.
/// Every other call is the disk's own.
pub(crate) struct NoExchangeDrive {
    pub(crate) drive: u64,
    pub(crate) seen: std::sync::Arc<std::sync::Mutex<StagedCopies>>,
}

/// What a [`NoExchangeDrive`] was handed, in order.
#[derive(Debug, Default)]
pub(crate) struct StagedCopies {
    /// The staged copy each exchange was asked to put in place.
    pub(crate) exchanged: Vec<std::path::PathBuf>,
    /// The staged copy each plain rename put in place.
    pub(crate) committed: Vec<std::path::PathBuf>,
}

impl NoExchangeDrive {
    /// Drive `drive`, no rename made on it yet.
    pub(crate) fn new(drive: u64) -> Self {
        Self {
            drive,
            seen: std::sync::Arc::default(),
        }
    }
}

impl document_request::Volume for NoExchangeDrive {
    fn exchange(
        &self,
        _worker: &bt_platform::admission::WorkerCtx,
        temp: &std::path::Path,
        _target: &std::path::Path,
    ) -> Result<bt_platform::Displaced, bt_platform::ExchangeRefusal> {
        self.seen
            .lock()
            .expect("the drive's record")
            .exchanged
            .push(temp.to_path_buf());
        let answer = std::io::Error::from_raw_os_error(50);
        Err(
            if bt_platform::volume_cannot_replace(answer.raw_os_error()) {
                bt_platform::ExchangeRefusal::ExchangeUnavailable(answer)
            } else {
                bt_platform::ExchangeRefusal::Failed(answer)
            },
        )
    }

    fn drive(&self, _file: &std::path::Path) -> document_request::Drive {
        document_request::Drive(Some(self.drive))
    }

    fn commit(&self, staged: &std::path::Path, target: &std::path::Path) -> Result<(), String> {
        self.seen
            .lock()
            .expect("the drive's record")
            .committed
            .push(staged.to_path_buf());
        bt_persist::commit_staged(staged, target).map_err(|error| error.to_string())
    }
}

/// [`serve_on_a_worker`] on `volume` — the product's ([`document_request::TheVolume`])
/// or one a test scripts ([`NoExchangeDrive`]).
pub(crate) fn serve_on_a_volume(
    job: document_request::DocumentJob,
    volume: impl document_request::Volume + Send + 'static,
    crossing: Option<Vec<u8>>,
) -> bt_platform::admission::Role {
    let path = job.which.clone();
    let (done, served) = std::sync::mpsc::channel();
    bt_platform::spawn_at_priority(
        "bt-preview-save-test",
        bt_platform::ThreadPriority::BelowNormal,
        move |worker| {
            document_request::serve_document_on(worker, &volume, &job, &mut |step| {
                if step == document_request::Step::Read
                    && let Some(crossing) = &crossing
                {
                    std::fs::write(&path, crossing).expect("the crossing writer writes");
                }
            });
            let _ = done.send(bt_platform::admission::role());
        },
    )
    .expect("the thread door starts a thread");
    lane::receive(&served, "the storage worker's write")
}

/// The next request a scripted storage lane holds, which must be a document's
/// write.
pub(crate) fn next_document(jobs: &persist::ScriptedJobs) -> document_request::DocumentJob {
    let Some(persist::ScriptedJob::Document(job)) = jobs.next() else {
        panic!("a document's write is on the lane");
    };
    job
}

/// A desk for preview saves on a storage worker of its own.
pub(crate) fn a_save_desk() -> preview::PreviewSaves {
    preview::PreviewSaves::on(persist::StorageLane::of_its_own())
}

/// A buffer with a body, for the document tests below.
pub(crate) fn text_buffer(name: &str, body: &str) -> preview::PreviewBuffer {
    let mut buffer = preview::PreviewBuffer::new(
        preview::PreviewSource::file(format!(r"C:\w\{name}")),
        name.to_owned(),
    );
    buffer.accept(preview::HeadOutcome::Read {
        text: body.to_owned(),
        truncated: false,
        mtime: None,
        bytes: Some(std::sync::Arc::from(body.as_bytes())),
        content_says_text: true,
        encoding: preview::HeadEncoding::Utf8,
        lossy: false,
    });
    buffer
}

/// One lone-terminal tab holding exactly this shell.
pub(crate) fn tab_holding(leaf: TerminalPane) -> TabState {
    let seats = seats::Seats::lone_terminal();
    let identity = seats.identity();
    let (layout, overflow) = cross_solve(&seats);
    assemble_tab_state(
        TabId(1),
        BTreeMap::from([(identity, leaf)]),
        BTreeMap::new(),
        preview::PreviewPool::default(),
        PreviewPanes::default(),
        BTreeMap::new(),
        identity,
        TabSeed::default(),
        seats,
        layout,
        overflow,
    )
}

/// A buffer with a body already in it, so a test can talk about content
/// without a disk. `dirty` is the caller's — it is the field every clause of
/// the migration law turns on.
pub(crate) fn buffer_saying(path: &str, name: &str, body: &str) -> preview::PreviewBuffer {
    let mut buffer =
        preview::PreviewBuffer::new(preview::PreviewSource::file(path), name.to_owned());
    buffer.accept(preview::HeadOutcome::Read {
        text: body.to_owned(),
        truncated: false,
        mtime: None,
        bytes: Some(std::sync::Arc::from(body.as_bytes())),
        content_says_text: true,
        encoding: preview::HeadEncoding::Utf8,
        lossy: false,
    });
    buffer
}

/// A tab of one terminal and one preview pane, the pane showing the **first**
/// buffer of the pool it is handed and the rest of the pool standing behind
/// it as history.
pub(crate) fn tab_with_a_preview(
    id: u64,
    buffers: Vec<preview::PreviewBuffer>,
) -> (TabState, SeatId) {
    let mut seats = seats::Seats::lone_terminal();
    let preview_seat = seats
        .add_preview(&cross_metrics())
        .expect("the preview seat lands");
    let focused = seats.identity();
    let mut pool = preview::PreviewPool::default();
    let mut showing = None;
    for buffer in buffers {
        let held = pool.insert(buffer);
        showing.get_or_insert(held);
    }
    let mut panes = PreviewPanes::default();
    let pane = panes.entry(seat_of(TabId(id), preview_seat));
    if let Some(held) = showing {
        pane.show_source(held);
    }
    let (layout, overflow) = cross_solve(&seats);
    let tab = assemble_tab_state(
        TabId(id),
        BTreeMap::from([(focused, leaf_saying("SHELL"))]),
        BTreeMap::new(),
        pool,
        panes,
        BTreeMap::new(),
        focused,
        TabSeed::default(),
        seats,
        layout,
        overflow,
    );
    (tab, preview_seat)
}

/// A folder of this test's own, emptied first so a previous run cannot
/// answer for this one.
pub(crate) fn disk_scratch(name: &str) -> PathBuf {
    let dir = bt_testpath::temp_path(&format!("bt-disk-{name}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a scratch folder");
    dir
}

/// Open a real file into a buffer the way this window does: name it, then
/// give it the head the disk answered.
pub(crate) fn buffer_read_from(path: &Path) -> preview::PreviewBuffer {
    let mut buffer = preview::PreviewBuffer::new(
        preview::PreviewSource::file(path),
        files_row_display_name(path),
    );
    buffer.accept(preview::read_head(path));
    buffer
}

/// NTFS records the last-write time on a coarse tick, so two writes inside
/// one tick carry the same mtime and the rule under test never fires. The
/// disk is moved forward by hand so the test reads the rule, not the clock.
pub(crate) fn move_the_disk_forward(path: &Path) {
    let later = std::time::SystemTime::now() + std::time::Duration::from_secs(2);
    std::fs::File::options()
        .write(true)
        .open(path)
        .expect("open for touch")
        .set_modified(later)
        .expect("set mtime");
}

/// Every seat of `tab`, paired with the id it will answer to after the
/// renumbering — the `arrived` list a real merge hands over.
pub(crate) fn arriving_as(tab: &TabState, first: u64) -> Vec<(SeatId, SeatId)> {
    tab.seats
        .tree()
        .seats_in_order()
        .iter()
        .enumerate()
        .map(|(index, seat)| (seat.id, SeatId(first + index as u64)))
        .collect()
}

// ── U12 stage C: the cross-boundary gestures, over real tabs ─────────────
//
// `Runtime` owns a `Renderer` and cannot be stood up in a unit test, which
// is the whole reason the three verbs below are free functions over
// `TabState` rather than methods on the window: everything a tear-out, a
// merge and a replace *decide* is a fact about two tabs, and the only thing
// the window contributes is the solved rectangles and the tab ids. Those are
// arguments here. What follows therefore runs the real verbs against real
// `Seats` built by the real `Edit` chain, real plans built by the real
// `plan_drop`, and real `DualPlaneSession`s with distinct bytes fed into
// each one — so "the session travelled" is checked against something only
// that session knows, rather than against a count that any freshly spawned
// shell would also satisfy.

pub(crate) const CROSS_DPI: u32 = 1_000;

const CROSS_W: u32 = 1_600;

const CROSS_H: u32 = 900;

pub(crate) fn cross_metrics() -> SeatMetrics {
    seats::seat_metrics(CROSS_DPI)
}

fn cross_view() -> LogicalRect {
    seats::logical_viewport(
        CROSS_W,
        CROSS_H,
        seats::scale_ppm(CROSS_DPI),
        0,
        seats::folio_band_device_px(seats::scale_ppm(CROSS_DPI)),
    )
}

/// The window's contribution, supplied by hand: the real solver against a
/// real viewport (red line L10 — nothing here invents a rectangle).
pub(crate) fn cross_solve(seats: &seats::Seats) -> (SeatLayout, Option<seats::FitOverflow>) {
    (
        seats
            .solve(cross_view(), &cross_metrics(), SizePolicy::Lawful)
            .expect("the constructed trees all fit 1600x900"),
        None,
    )
}

pub(crate) fn card_restore_fixture() -> TerminalPane {
    install_host_answers();
    let mut leaf = leaf_saying("");
    leaf.session.session = DualPlaneSession::new(nonzero_u32(10), nonzero_u32(40));
    leaf.session.grid = GridSize {
        columns: std::num::NonZeroU16::new(10).unwrap(),
        rows: std::num::NonZeroU16::new(40).unwrap(),
    };
    leaf.session.conpty_grid = leaf.session.grid;
    for number in 1..=100 {
        leaf.session
            .session
            .feed(format!("H{number:03}\r\n").as_bytes())
            .unwrap();
    }
    let live = (1..=20)
        .map(|number| format!("L{number:03}:abcdefghijk"))
        .collect::<Vec<_>>()
        .join("\r\n");
    assert!(live.split("\r\n").all(|line| line.len() == 16));
    leaf.session.session.feed(live.as_bytes()).unwrap();
    leaf.view.card_skip = 130;
    assert_eq!(leaf.session.session.document().entries().len(), 100);
    assert_eq!(
        (0..40)
            .filter(|row| leaf
                .session
                .session
                .live_row(*row)
                .is_some_and(|row| row.cells.iter().any(|cell| !cell.text.trim().is_empty())))
            .count(),
        40
    );
    assert_eq!(
        focus_thumb::transcript_tail(&leaf.session.session, 40, 200, 0)
            .0
            .len(),
        140
    );
    assert_eq!(card_restore_first(&leaf), "H007");
    leaf
}

/// The top row of this leaf's four-row card, drawn exactly as the product
/// draws it — and, since T-CARD-NO-PASSIVE-CLAMP, drawn without touching the
/// leaf's number: the draw's own clamp lives in `transcript_tail` and writes
/// nothing back, so looking at a card is not a way to move it.
pub(crate) fn card_restore_first(leaf: &TerminalPane) -> String {
    focus_thumb::transcript_tail(&leaf.session.session, 40, 4, leaf.view.card_skip).0[0].clone()
}

pub(crate) fn card_restore_widen(leaf: &mut TerminalPane) {
    leaf.session
        .propose_size(GridChange {
            next: GridSize {
                columns: std::num::NonZeroU16::new(40).unwrap(),
                rows: std::num::NonZeroU16::new(40).unwrap(),
            },
            physical: PhysicalSize::new(400, 400),
            observed_at: Instant::now(),
            on_stage: LeafOnStage::Shown,
            context: "resize card skip fixture",
            pane: card_trace::Pane::untraced(),
        })
        .unwrap();
    assert_eq!(
        focus_thumb::transcript_tail(&leaf.session.session, 40, 200, 0)
            .0
            .len(),
        120
    );
}

pub(crate) fn card_restore_resize(
    leaf: &mut TerminalPane,
    columns: u16,
    rows: u16,
    stage: LeafOnStage,
) {
    let next = GridSize {
        columns: std::num::NonZeroU16::new(columns).unwrap(),
        rows: std::num::NonZeroU16::new(rows).unwrap(),
    };
    leaf.session
        .propose_size(GridChange {
            next,
            physical: PhysicalSize::new(400, 400),
            observed_at: Instant::now(),
            on_stage: stage,
            context: "card skip resize",
            pane: card_trace::Pane::untraced(),
        })
        .unwrap();
    if stage == LeafOnStage::Behind {
        let mut pending = false;
        commit_leaf_resize(
            &mut leaf.session.session,
            None,
            ResizeReanchor {
                pending: &mut pending,
                integration: profiles::Integration::None,
            },
            ReleaseGrids {
                local: leaf.session.grid,
                conpty: leaf.session.conpty_grid,
                next,
            },
            PhysicalSize::new(400, 400),
            Instant::now(),
        )
        .unwrap();
        leaf.session.grid = next;
        leaf.session.conpty_grid = next;
    }
}

pub(crate) fn card_restore_settle(leaf: &mut TerminalPane) {
    leaf.session.session.mark_pty_resize_requested_at(
        nonzero_u32(leaf.session.grid.columns.get()),
        nonzero_u32(leaf.session.grid.rows.get()),
        Instant::now(),
    );
    let deadline = leaf.session.session.resize_finish_deadline().unwrap();
    leaf.session
        .session
        .finish_resize_if_quiescent(deadline)
        .unwrap();
}

/// **A real shell on a pseudoconsole that is born at once**, through the test-shell door: `cmd`
/// on Windows, `sh` elsewhere — neither keeps a history the account owns, so neither owes the
/// history refusal a PowerShell is read back for before it is handed over (plan row 167: a
/// default-shell birth waited ~18 s for that proof). For a test whose claim needs a live
/// pseudoconsole and not any one program. Drop the [`bt_pty::test_shell::Hygiene`] after the
/// session, so the child is ended before its directory is removed.
pub(crate) fn a_quiet_shell(
    size: bt_pty::PtySize,
) -> Result<(PtySession, bt_pty::test_shell::Hygiene), PtyError> {
    // The platform is asked of `bt-platform` (as `host_spelling` asks it), not decided by a `cfg`
    // here: this file is not one of those that may name a platform
    // (`platform_gate_tests::only_the_named_files_decide_what_platform_this_is`).
    let command = match bt_platform::host_platform() {
        bt_platform::HostPlatform::Windows => bt_pty::PtyCommand::new("cmd.exe").arg("/D"),
        // A pane's shell is told the system's locale when the environment names none
        // (`shell_integration::locale_declaration`); this one is told it the same way, or a
        // test process with no `LANG` (an `ssh` session, a CI runner) hands `/bin/sh` the `C`
        // locale and its line editor reads typed CJK as meta keys.
        bt_platform::HostPlatform::MacOs | bt_platform::HostPlatform::OtherUnix => {
            bt_platform::spawn_at_priority(
                "bt-locale-test",
                bt_platform::ThreadPriority::Normal,
                |worker| bt_platform::read_system_locale_declaration(worker).declaration,
            )
            .expect("a worker")
            .join()
            .expect("the reading answers")
            .iter()
            .flat_map(bt_platform::LocaleDeclaration::variables)
            .fold(
                bt_pty::PtyCommand::new("/bin/sh"),
                |command, (name, value)| command.env(*name, value),
            )
        }
    };
    bt_pty::test_shell::TestShell::spawn(command, size)
        .map(bt_pty::test_shell::TestShell::into_session)
}

/// **A pane whose real shell is reaped when the pane is dropped** (plan row 188), on a passing
/// run and on an unwinding one alike. A pane's own drop kills its shell and waits for nothing
/// (`PtySession`'s `Drop`, D-81), so a shell's [`bt_pty::test_shell::Hygiene`] dropped straight
/// after it could still find the dying child holding its files (a Windows PowerShell's module
/// analysis cache was measured left behind). This waits for the seated shell to end before the
/// pane goes: within `PtySession::shutdown`'s budgets for the reap and the reader, while the
/// pseudoconsole's close (`ClosePseudoConsole`) has none — the same wait `TestShell`'s `Drop`
/// makes. Declare it after the channel or binding that holds the shell's `Hygiene`, so it is
/// dropped first.
pub(crate) struct ReapedPane(pub(crate) TerminalPane);

impl std::ops::Deref for ReapedPane {
    type Target = TerminalPane;

    fn deref(&self) -> &TerminalPane {
        &self.0
    }
}

impl std::ops::DerefMut for ReapedPane {
    fn deref_mut(&mut self) -> &mut TerminalPane {
        &mut self.0
    }
}

impl Drop for ReapedPane {
    fn drop(&mut self) {
        if let Some(pty) = self.0.session.life.pty_mut() {
            // A drop cannot answer an error, so the reap's result is not read: the shell's
            // folder is what the reap is for. A reader thread that panicked is still re-raised
            // here (`shutdown` joins it), which aborts the test process if this drop runs while
            // unwinding — the same exposure `TestShell`'s `Drop` has.
            let _ = pty.shutdown();
        }
    }
}

/// One shell with a word in it that no other shell in the test has.
///
/// `pty: None` — this is the same shell-less mode `BT_PROBE_INPUT` uses, so
/// nothing here spawns a ConPTY, and the scrollback is still a real
/// `DualPlaneSession`'s.
pub(crate) fn leaf_saying(text: &str) -> TerminalPane {
    install_host_answers();
    let columns = NonZeroU32::new(40).unwrap();
    let rows = NonZeroU32::new(4).unwrap();
    let mut session = DualPlaneSession::with_quotas_and_cell_height(
        columns,
        rows,
        DEFAULT_STAGING_QUOTA,
        DEFAULT_FROZEN_LINE_QUOTA,
        std::num::NonZeroI64::new(22 * bt_viewport::SUBPIXELS_PER_PX).unwrap(),
    );
    session
        .feed(text.as_bytes())
        .expect("feed the marker bytes");
    let projection = session.new_projection(session.layout_key());
    let grid = GridSize {
        columns: std::num::NonZeroU16::new(40).unwrap(),
        rows: std::num::NonZeroU16::new(4).unwrap(),
    };
    TerminalPane {
        // A fixture is a pane for the purposes of being told apart from the next one, so it is a
        // session of its own — one no runtime's registry issued, which is the honest shape of a pane
        // nothing made: a road that asks the registry about it is answered "unknown". A test that
        // walks a fixture through a road that reserves a child admits it first
        // ([`admit_fixture`]).
        identity: fixture_session(),
        // And it has no child: nothing was started, so nothing was told a capability.
        child: crate::PaneChild::None,
        session: ShellSession {
            life: crate::ShellLife::shellless(),
            foreground_program_cadence: foreground_program::Cadence::default(),
            process_folder: crate::pane_folder::ProcessFolderMemo::default(),
            // No ConPTY, so no reader thread, so nothing to wake — see the field.
            wake: None,
            launch: crate::LaunchFacts {
                // A shell-less fixture is not a shell of some other kind: these
                // panes exist to carry scrollback, and the default profile is what
                // the pane they stand in for would have been started as.
                profile: profiles::fallback_profile_id().to_owned(),
                paste_recipient: profiles::paste_recipient(
                    profiles::fallback_profile(),
                    &profiles::ShellProgram::Native,
                    &bt_pty::SystemShellEnvironment,
                ),
                // And the door that profile is served through, which is the one the
                // spawn would have read for it.
                integration: profiles::row_of(profiles::fallback_profile_id())
                    .map_or(profiles::Integration::None, |row| profiles::served_by(&row)),
                // And no program either, which is the honest shape of the same
                // fact: nothing was started, so nothing can have announced itself.
                program: None,
                program_kind: profiles::ShellProgram::Native,
                // Nor a place: a fixture was never put down anywhere.
                spawn_place: None,
                born_named: false,
            },
            session,
            attention: crate::AttentionAccount {
                bell_reported: false,
            },
            attention_ended: false,
            grid,
            conpty_grid: grid,
            last_finished_command: None,
            // A fixture's bytes were fed before it was a leaf; whether they marked a
            // prompt is heard the way the drain hears it, by asking.
            has_rail: false,
            pending_pty_resize: None,
            pending_psreadline_resize_reanchor: false,
            output_revision: 0,
            last_seen_revision: 0,
            // Nothing has been pasted into a fixture.
            pending_paste: None,
            paste_hold: None,
            // A fixture is not a restore, so nothing is owed to its prompt.
            pending_typing: None,
            // Nothing marked, so nothing told the registry.
            marks_told: 0,
            // Nor are its turns any agent's: a fixture is read by the shell's rule until a test
            // delivers it a hook.
            turn_account: crate::agent_turns::TurnAccount::default(),
        },
        view: TermView {
            projection,
            // A fixture is a new view, so it is at 100 % (ticket 37), at the default face measured
            // by the production service. Its session keeps the fixture's own 22-pixel rows; a
            // test that needs the two to agree applies these through `apply_leaf_metrics`.
            text_scale: TextScale::ACTUAL,
            metrics: fixture_cell_metrics(1.0, 16.0),
            last_presented_frame: None,
            thumb_awake: Instant::now(),
            column_awake: Instant::now(),
            // Aimed at the tail, like every shell that has not been aimed.
            card_skip: 0,
            presented_metrics: fixture_cell_metrics(1.0, 16.0),
            frame_image_references: FrameImageReferences::default(),
        },
        // Nor a shell being restarted.
        successor: None,
    }
}

thread_local! {
    /// **The registry a test's free-standing panes are sessions of** — the stand-in, for a test
    /// that walks the attention pass over tabs it holds itself, for the registry `App` holds.
    static ATTENDED: std::cell::RefCell<crate::SessionRegistry> =
        std::cell::RefCell::new(fixture_registry());
}

/// **A fixture pane given a running child its hooks can name**: the pane is made a session of this
/// thread's registry ([`admit_fixture`]) and the child's attention capability is answered,
/// spelled as it crosses the wire. The child is what the pane's program says, so a test sets the
/// program first.
pub(crate) fn attended(pane: &mut TerminalPane) -> String {
    attended_resuming(pane, None)
}

/// [`attended`], for a child reserved as `resume` — a pane born as its agent's resume.
pub(crate) fn attended_resuming(
    pane: &mut TerminalPane,
    resume: Option<&crate::agent_resume::Resume>,
) -> String {
    ATTENDED.with(|registry| {
        admit_fixture_resuming(&mut registry.borrow_mut(), pane, resume).to_string()
    })
}

/// **This thread's registry, lent** to a test that asks it about a pane it attended, or tells it
/// something a road of the window would.
pub(crate) fn with_attended<R>(ask: impl FnOnce(&mut crate::SessionRegistry) -> R) -> R {
    ATTENDED.with(|registry| ask(&mut registry.borrow_mut()))
}

/// **What the attention of the child an attended pane shows answers** (A4: the ledger is the
/// child's and lives in the registry) — `None` for a pane that shows no committed child.
pub(crate) fn attended_attention<R>(
    pane: &TerminalPane,
    read: impl FnOnce(&bt_workbench::attention::ChildAttention) -> R,
) -> Option<R> {
    with_attended(|registry| pane.child_attention(registry).map(read))
}

/// The state of an attended pane's ledger — `Idle` for a pane that shows no child, which holds
/// none.
pub(crate) fn attended_state(pane: &TerminalPane) -> attention::State {
    attended_attention(pane, |attention| attention.held_ledger().state())
        .unwrap_or(attention::State::Idle)
}

/// The facts an attended pane's shell reports to its tab's mark, its standing in the queue read
/// from the registry as the window reads it.
pub(crate) fn attended_facts(pane: &TerminalPane, tab_is_active: bool) -> crate::SessionFacts {
    let awaiting = with_attended(|registry| pane.awaiting(registry));
    pane.session.session_facts(awaiting, tab_is_active)
}

/// **A pane made from `seed` by the product's own builder, with no shell behind it** — the
/// probe's bytes stand in for a process — so the session it is (minted, or read back from a
/// saved one, A3d) is the registry's answer to `create_leaf_session` and nothing else.
pub(crate) fn born_without_a_shell(
    registry: &mut crate::SessionRegistry,
    seed: &LeafSeed,
) -> TerminalPane {
    let every_row =
        profiles::ProfilePrograms::with_only(&(0..profiles::count()).collect::<Vec<_>>());
    let wake = PtyWakeSignal::new(crate::headless::LoopEvents::default().proxy());
    create_leaf_session(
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
        registry,
        &wake,
        Some(b"PS> ".as_slice()),
        seed,
        &every_row,
        "",
        FormulaSwitches::from_settings(&bt_persist::SettingsV1::default()),
        NonZeroUsize::new(1_000).expect("a capacity"),
        true,
        &bt_pty::SystemShellEnvironment,
    )
    .expect("a pane with no shell behind it is born")
}

/// **The agent record the layout would write for an attended pane** — the one the registry
/// composes for the child the pane shows.
pub(crate) fn attended_record(pane: &TerminalPane) -> Option<bt_persist::AgentRecordV1> {
    with_attended(|registry| pane.agent_record(registry))
}

/// **The run an attended pane's child has open**, as the registry answers it — `None` for a pane
/// that shows no committed child, or whose child has no run open.
pub(crate) fn attended_run(pane: &TerminalPane) -> Option<bt_workbench::session::AgentEpoch> {
    let crate::PaneChild::Committed(incarnation) = &pane.child else {
        return None;
    };
    with_attended(|registry| registry.run(pane.identity, *incarnation))
}

/// **An attended pane's child ended by `cause`**, as the reaper reports it: what its end asks of
/// the pane, taken once.
pub(crate) fn attended_exit(
    pane: &TerminalPane,
    cause: bt_workbench::session::ExitCause,
) -> Option<bt_workbench::session::ChildEnd> {
    let crate::PaneChild::Committed(incarnation) = &pane.child else {
        return None;
    };
    with_attended(|registry| {
        registry.child_exited(pane.identity, *incarnation, cause);
        registry.take_effect(pane.identity, *incarnation)
    })
}

thread_local! {
    /// The machine tick a test's next unstamped line is sent at ([`deliver_lines`]).
    static SENT: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// **The send stamp of a line a test delivers**, as the verb stamps one: read off this thread's
/// clock, which moves ten ticks per line — far more than the reader's ambiguity window — so lines
/// delivered one after another were sent one after another.
pub(crate) fn next_sent() -> u64 {
    SENT.with(|sent| {
        sent.set(sent.get() + 10);
        sent.get()
    })
}

/// **The window's attention pass over tabs a test holds** — `messages` resolved by this thread's
/// registry as the application resolves them ([`crate::resolve_attention`]), then delivered. Each
/// line the test did not stamp is stamped as the verb stamps it when it sends ([`next_sent`]), in
/// the order given; the command a line ran in is the test's to say.
#[allow(clippy::too_many_arguments)]
pub(crate) fn deliver_lines(
    tabs: &mut [TabState],
    active_tab: usize,
    place: notify::WindowPlace,
    switches: attention::NotificationSwitches,
    next_place: &mut attention::Places,
    messages: &[attention_wire::Message],
    installed: &[attention::MappingRow],
    now: Instant,
    trace: Option<&attention_trace::Trace>,
    raised: &mut Vec<crate::AttentionDelivery>,
) -> bool {
    let stamped = messages
        .iter()
        .cloned()
        .map(|mut message| {
            message.sent = message.sent.or_else(|| Some(next_sent()));
            message
        })
        .collect();
    with_attended(|registry| {
        let arrivals = crate::resolve_attention(registry, stamped);
        crate::deliver_attention(
            tabs, registry, active_tab, place, switches, next_place, &arrivals, installed, now,
            trace, raised,
        )
    })
}

/// **What the drain tells the registry of tabs a test holds**, through the drain's own function
/// (`runtime::terminal::tell_the_registry`): the command marks their shells wrote, and no OSC row.
/// The lines a mark releases are delivered as the drain delivers them. Answers whether a record
/// moved, and whether a released line's delivery moved one.
pub(crate) fn tell_attended(tabs: &mut [TabState]) -> bool {
    let mut released = Vec::new();
    let mut recorded = false;
    with_attended(|registry| {
        for tab in tabs.iter_mut() {
            recorded |=
                crate::runtime::terminal::tell_the_registry(tab, registry, &[], &mut released);
        }
    });
    if !released.is_empty() {
        recorded |= with_attended(|registry| {
            crate::deliver_attention(
                tabs,
                registry,
                0,
                on_a_screen(false),
                BOTH_NOTIFICATION_ROWS_ON,
                &mut attention::Places::default(),
                &released,
                &[],
                Instant::now(),
                None,
                &mut Vec::new(),
            )
        });
    }
    recorded
}

/// **A registry of a test's own**, for a road that takes one and a pane that holds no session of
/// it: a birth landed with no reservation is installed and tells the registry nothing.
pub(crate) fn fixture_registry() -> crate::SessionRegistry {
    crate::SessionRegistry::new(bt_workbench::session::Boot::from_bits(
        bt_platform::attention_pipe::unguessable_bits(),
    ))
}

/// **A session id for a fixture pane**: fresh bits, spelled as the registry spells one.
pub(crate) fn fixture_session() -> SessionId {
    SessionId::parse(&format!(
        "{:032x}",
        bt_platform::attention_pipe::unguessable_bits()
    ))
    .expect("32 lowercase hex digits are a session id")
}

/// **A fixture pane's session, made one of `registry`'s** as a pane `create_leaf_session` made
/// would be: a session with no child yet, which a restart, a hand-back or a split may give one. A
/// pane already the registry's is left as it is.
pub(crate) fn admit_session(registry: &mut crate::SessionRegistry, pane: &mut TerminalPane) {
    if registry.is_live(pane.identity) {
        return;
    }
    pane.identity = registry
        .create(bt_platform::attention_pipe::unguessable_bits())
        .expect("fresh bits are no issued id");
    pane.child = crate::PaneChild::None;
}

/// **A fixture pane made a session of `registry`'s**, so a road that reserves its next child (a
/// restart, a hand-back, a fallback) finds it: the pane is given a session the registry created
/// and a running child the registry committed, whose attention capability is returned — what a
/// pane born through `create_leaf_session` and landed would hold. The child is what the pane's
/// program says it is ([`crate::agent_resume::child_program`]; a shell when it names none).
pub(crate) fn admit_fixture(
    registry: &mut crate::SessionRegistry,
    pane: &mut TerminalPane,
) -> bt_workbench::session::AttentionCap {
    admit_fixture_resuming(registry, pane, None)
}

/// [`admit_fixture`], for a child reserved as `resume`. A pane that is already a session of
/// `registry` with no child (a headless window's fixture pane, [`admit_session`]) keeps its session
/// and is given its first child; any other pane is given a new session.
pub(crate) fn admit_fixture_resuming(
    registry: &mut crate::SessionRegistry,
    pane: &mut TerminalPane,
    resume: Option<&crate::agent_resume::Resume>,
) -> bt_workbench::session::AttentionCap {
    let session = if matches!(pane.child, crate::PaneChild::None) && registry.is_live(pane.identity)
    {
        pane.identity
    } else {
        registry
            .create(bt_platform::attention_pipe::unguessable_bits())
            .expect("fresh bits are no issued id")
    };
    let token = registry
        .reserve_child(
            session,
            bt_workbench::session::ChildPurpose::Spawn,
            crate::fresh_child_credentials(),
            pane.session.launch.program.as_deref().map_or(
                bt_workbench::session::ChildProgram::Shell,
                crate::agent_resume::child_program,
            ),
            resume.map(crate::agent_resume::resume_as_seed),
        )
        .expect("a new session takes its first child");
    let capability = registry
        .attention_of(&token)
        .expect("a reserved child has its capability");
    let committed = registry
        .commit_child(token, bt_workbench::session::ChildLanding::Running)
        .expect("the token is the reservation");
    pane.identity = session;
    pane.child = crate::PaneChild::Committed(committed.incarnation);
    capability
}

/// **A registry of a test's own in which `pane`'s birth is reserved**, as `create_leaf_session`
/// reserves one: the pane is made one of its sessions and its next child reserved, so the birth it
/// holds lands through the registry as a production pane's does.
pub(crate) fn reserved_registry(pane: &mut TerminalPane) -> crate::SessionRegistry {
    let mut registry = fixture_registry();
    admit_session(&mut registry, pane);
    pane.child = crate::PaneChild::Reserved(
        registry
            .reserve_child(
                pane.identity,
                bt_workbench::session::ChildPurpose::Spawn,
                crate::fresh_child_credentials(),
                bt_workbench::session::ChildProgram::Shell,
                None,
            )
            .expect("a new session takes its first child"),
    );
    registry
}

/// **A child key naming child `incarnation` of session `session`** — a value, made by walking a
/// registry of its own, for the rules that compare one key with another.
pub(crate) fn child_key(session: u128, incarnation: u32) -> crate::ChildKey {
    let mut registry = crate::SessionRegistry::new(bt_workbench::session::Boot::from_bits(0));
    let id = registry.create(session).expect("an empty registry");
    let mut last = None;
    for credential in 0..incarnation {
        let token = registry
            .reserve_child(
                id,
                bt_workbench::session::ChildPurpose::Spawn,
                bt_workbench::session::FreshCredentials {
                    attention: u128::from(credential) + 1,
                    tool: None,
                },
                bt_workbench::session::ChildProgram::Shell,
                None,
            )
            .expect("a live session takes a child");
        last = Some(
            registry
                .commit_child(token, bt_workbench::session::ChildLanding::Running)
                .expect("the token is the reservation")
                .incarnation,
        );
    }
    crate::ChildKey {
        session: id,
        incarnation: last,
    }
}

/// **The site child `incarnation` of session `session` is to the attention ledger** — a value, made
/// by walking a registry of its own ([`child_key`]), for a line that names one.
pub(crate) fn attention_site(session: u128, incarnation: u32) -> attention::Site {
    let key = child_key(session, incarnation);
    attention::Site {
        session: key.session,
        incarnation: key
            .incarnation
            .expect("a session walked to a child has one"),
    }
}

/// What the shell filed under `seat` has on its screen — the identity check.
pub(crate) fn leaf_says(tab: &TabState, seat: SeatId) -> String {
    tab.sessions
        .get(&seat)
        .unwrap_or_else(|| panic!("no session filed under {seat:?}"))
        .session
        .session
        .terminal()
        .visible_text()
        .join("")
        .trim()
        .to_string()
}

pub(crate) fn tab_texts(tab: &TabState) -> Vec<String> {
    tab.seats
        .terminals()
        .into_iter()
        .map(|seat| leaf_says(tab, seat))
        .collect()
}

/// A tree of `panes` terminals, built by the same `SplitSeat` edit the split
/// verb runs, so its ids and its ratios are the ones a real tab would have.
pub(crate) fn cross_seats(panes: usize) -> seats::Seats {
    let mut seats = seats::Seats::lone_terminal();
    let mut last = SeatId(1);
    for _ in 1..panes {
        last = seats
            .split_terminal(&cross_metrics(), last, Axis::Row, false)
            .expect("the split fits");
    }
    seats
}

/// A tab of `texts.len()` panes, each shell saying its own word. Each pane shows a running child of
/// this thread's registry ([`attended`]), as a landed pane shows one, so what its shell writes
/// reaches an attention ledger.
pub(crate) fn cross_tab(id: u64, texts: &[&str]) -> TabState {
    let seats = cross_seats(texts.len());
    let terminals = seats.terminals();
    let sessions: BTreeMap<SeatId, TerminalPane> = terminals
        .iter()
        .zip(texts)
        .map(|(seat, text)| {
            let mut pane = leaf_saying(text);
            let _ = attended(&mut pane);
            (*seat, pane)
        })
        .collect();
    let focused = terminals[0];
    let (layout, overflow) = cross_solve(&seats);
    assemble_tab_state(
        TabId(id),
        sessions,
        // `cross_seats` builds a row of terminals and nothing else.
        BTreeMap::new(),
        preview::PreviewPool::default(),
        PreviewPanes::default(),
        BTreeMap::new(),
        focused,
        TabSeed::default(),
        seats,
        layout,
        overflow,
    )
}

/// `commit_layout_drop`'s two lines that do not need a window: build the
/// plan the preview drew, adopt exactly it (D4), and answer the renaming.
pub(crate) fn cross_merge(
    source: &seats::Seats,
    target: &mut TabState,
    aim: seats::LayoutAim,
) -> Vec<(SeatId, SeatId)> {
    let plan = target
        .seats
        .plan_drop(
            &cross_metrics(),
            cross_view(),
            aim,
            seats::DropCargo::Layout(source.tree()),
        )
        .expect("the aim names a seat this tree has");
    assert!(plan.fits(), "the constructed merge fits 1600x900");
    let arrived = plan.arrived.clone();
    target.seats.adopt_drop(plan).expect("a fitting plan lands");
    arrived
}

// ── §7.1.6k: a pane moved into another tab, over real tabs ──────────────

/// The window's contribution to [`pane_into_tab`], supplied by hand — the
/// same shape [`cross_solve`] has, and the same viewport.
pub(crate) fn cross_move_at(
    from: &mut TabState,
    into: &mut TabState,
    seat: SeatId,
    aim: seats::LayoutAim,
    watched: bool,
) -> Option<PaneMove> {
    let metrics = cross_metrics();
    // Which tab the window is showing. `watched` here has always meant "the
    // tab the pane is going to is the one on screen", so the tab it names is
    // the target's — and since B4 the function works both halves out for
    // itself from the two tabs it was handed.
    let watching = watched.then_some(into.id);
    pane_into_tab(
        from,
        into,
        seat,
        &PaneArrival {
            metrics: &metrics,
            viewport: cross_view(),
            aim,
        },
        watching,
        cross_solve,
    )
}

/// The tab list's door: *"追加为树末尾分屏"*, which is the rim and nothing
/// else. Stated once here so that the older §7.1.6k tests go on saying what
/// they always said while §7.1.6k′'s say something wider.
pub(crate) fn cross_move(
    from: &mut TabState,
    into: &mut TabState,
    seat: SeatId,
    edge: seats::DropEdge,
    watched: bool,
) -> Option<PaneMove> {
    cross_move_at(from, into, seat, seats::LayoutAim::Rim(edge), watched)
}

// ── the document travels with the pane (defect #187, 2026-08-29) ─────────
//
// §7.1.3 has said "pane 拆出/被顶出时携带其当前缓冲(同一对象)" since it was
// written, and [`pane_into_new_tab`] has done it since it was written. The
// *other* door — [`pane_into_tab`], which every cross-tab move that is not a
// tear-out goes through — carried the view and left the buffer, on the older
// reading that "buffers live in the tab's pool, which does not migrate". A
// view is a `PreviewSource` and a pool lookup, so the pane arrived naming a
// document its new tab had never heard of: the empty state, and the file
// gone.
//
// The four cells below are the four ways a preview pane changes tab, and
// they are four because the user's ruling names four and not because the
// code has four paths — it has two, and the point of the last cell is to say
// which of them each gesture is.

/// A buffer with an unsaved edit in it, through the one door an edit takes.
pub(crate) fn edited_buffer(
    path: &str,
    name: &str,
    body: &str,
    added: &str,
) -> preview::PreviewBuffer {
    let mut buffer = buffer_saying(path, name, body);
    let added = added.to_owned();
    assert!(
        buffer.edit_content(|content| {
            content.push_str(&added);
            true
        }),
        "the fixture's own edit landed"
    );
    assert!(buffer.dirty(), "so the buffer is dirty, which is the point");
    buffer
}

/// What a preview pane is showing, read the way the window reads it: the
/// source the *pane* names, resolved in the pool the *tab* holds.
///
/// `None` is exactly the defect — a pane naming a document nobody in this
/// tab can find is a pane that draws the empty state.
pub(crate) fn document_on(tab: &TabState, seat: SeatId) -> Option<&str> {
    let pane = tab.preview_panes.get(tab.preview_here(seat))?;
    let source = pane.source()?;
    tab.preview_pool.get(source)?.text()
}

// ── §7.1.6k⁗: the picture follows its pane, and the lane follows with it ─

/// A tab of one terminal and one preview pane **holding a picture** — the
/// shape [`tab_with_a_preview`] cannot make, because a picture is not a
/// buffer and lives on [`PreviewPane::image`] instead of in the pool.
pub(crate) fn tab_with_a_picture(id: u64, path: &str) -> (TabState, SeatId) {
    let mut seats = seats::Seats::lone_terminal();
    let preview_seat = seats
        .add_preview(&cross_metrics())
        .expect("the preview seat lands");
    let focused = seats.identity();
    let mut panes = PreviewPanes::default();
    panes
        .entry(seat_of(TabId(id), preview_seat))
        .show_picture(PathBuf::from(path));
    let (layout, overflow) = cross_solve(&seats);
    let tab = assemble_tab_state(
        TabId(id),
        BTreeMap::from([(focused, leaf_saying("SHELL"))]),
        BTreeMap::new(),
        preview::PreviewPool::default(),
        panes,
        BTreeMap::new(),
        focused,
        TabSeed::default(),
        seats,
        layout,
        overflow,
    );
    (tab, preview_seat)
}

/// The two files this family of gates is written about, spelled once.
pub(crate) const SHOT_PATH: &str = r"D:\shots\B1-rest.png";

/// The files this tab is drawing, as the pictures its panes are holding
/// name them — [`TabState::seat_pictures`] read through to the disk.
pub(crate) fn pictures_drawn(tab: &TabState) -> Vec<&Path> {
    tab.seat_pictures()
        .into_iter()
        .filter_map(|surface| Some(tab.preview_panes.get(surface)?.image()?.path.as_path()))
        .collect()
}

// ── peek and pin (owner ruling 2026-09-23, ticket 35) ───────────────────

/// A trigger that is a plain button, as the popup register writes one.
pub(crate) fn chevron_button(control: PopoverTrigger) -> Option<OwnTrigger> {
    Some(OwnTrigger {
        control,
        keeps_the_press: false,
    })
}

/// The three `⌄` controls, each with the popup it raises.
pub(crate) fn the_three_chevrons() -> [(Popup, PopoverTrigger); 3] {
    [
        (
            Popup::Profile,
            PopoverTrigger::Chrome(seats::ChromeTarget::NewTabMenu),
        ),
        (
            Popup::Pane,
            PopoverTrigger::Chrome(seats::ChromeTarget::PaneMenu(SeatId(1))),
        ),
        (
            Popup::File,
            PopoverTrigger::Rail(
                PreviewSurface::Seat(LeafId {
                    tab: TabId(1),
                    seat: SeatId(1),
                }),
                seats::PreviewRailPart::OpenWith,
            ),
        ),
    ]
}

/// The gates after a rest on `popup`'s `⌄` has matured and opened a peek —
/// the rest told through the one `observe`, the `Open` read through `due` and
/// answered by clearing the clocks, as `advance_chevrons` does.
pub(crate) fn peek_open(popup: Popup, start: Instant) -> ChevronGates {
    use profiles::ChevronPointer::{Away, Button};
    let mut gates = ChevronGates::default();
    let on = |this: Popup| {
        if this == popup {
            (Button, false)
        } else {
            (Away, false)
        }
    };
    gates.observe(on(Popup::Profile), on(Popup::Pane), on(Popup::File), start);
    let gate = gates.gate(popup).expect("a `⌄` governs this menu");
    assert_eq!(
        gate.due(start + profiles::CHEVRON_HOVER_OPEN_DELAY),
        Some(profiles::ChevronAction::Open)
    );
    gate.clear();
    assert!(!gate.is_pinned(), "a rest opens a peek");
    gates
}

/// The hand leaving every button and every menu, with `popup`'s menu up.
pub(crate) fn hand_leaves(gates: &mut ChevronGates, popup: Popup, now: Instant) {
    use profiles::ChevronPointer::Away;
    let up = |this: Popup| (Away, this == popup);
    gates.observe(up(Popup::Profile), up(Popup::Pane), up(Popup::File), now);
}

pub(crate) const TARGET: bt_layout::SeatId = bt_layout::SeatId(2);

pub(crate) fn centre() -> DropLanding {
    DropLanding::SeatCentre { target: TARGET }
}

// ── the bare strip in the corner (user report 2026-08-13) ───────────────

pub(crate) fn listing(names: &[(&str, bool)]) -> files::DirOutcome {
    files::DirOutcome::Listed(files::DirListing {
        entries: names
            .iter()
            .map(|(name, is_dir)| files::DirEntry {
                name: (*name).to_owned(),
                is_dir: *is_dir,
                is_symlink: false,
            })
            .collect(),
        omitted: 0,
        canonical: None,
    })
}

/// **The engine ledger is a fact about a process, and this binary is one**
/// (§7.42 ⑦; the same gate `bt_platform`'s own engine tests take, for the
/// same reason and in its own process).
///
/// `engines_outstanding` counts every engine this *process* holds. Two tests
/// in here open engines, `cargo` runs them on one thread per core, and a
/// test that reads the counter while another is moving it reads a race — the
/// red that three individually-correct arms added up to the first time the
/// whole workspace ran together. So every test in this binary that concludes
/// anything from the number takes this first.
///
/// It is not a fix to the invariant and must not be read as one: engines are
/// perfectly safe to open concurrently and nothing in the product serialises
/// them. What cannot be done concurrently is reading a global counter and
/// drawing a conclusion from the value.
pub(crate) fn ledger_gate() -> std::sync::MutexGuard<'static, ()> {
    static GATE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    // A poisoned gate means nothing: what it guards is a `()`. Taking the
    // inner value is what stops one red test turning every later one into a
    // second, unrelated failure.
    GATE.lock().unwrap_or_else(|held| held.into_inner())
}

/// **Wait for the ledger to reach `target`**, and answer where it got to.
///
/// `Engine::open` does not wait for the engine to be built (§7.44 ⑫), so "an
/// engine exists" becomes true shortly *after* the open returns rather than
/// before it: the counter is moved on the engine's own thread, where the
/// `IMFMediaEngine` is actually made — and taken off on that thread too,
/// possibly after a `shutdown` that ran out of its budget has returned. A test
/// that reads the counter on the next instruction is reading that race.
///
/// So the wait is on the ledger's own signal: it ends the moment an engine
/// thread moves the count onto `target`, whatever the machine's load, and
/// [`crate::lane::PATIENCE`] only bounds a wait for a movement that is never
/// coming — **which is a red here, by this helper**, naming the patience and
/// the count that stood, so no caller can pass by the wait running out. A
/// caller that wants the count itself asks
/// `bt_platform::video::engine::engines_outstanding_reaching`. Under
/// [`ledger_gate`], so nothing else is moving the number while this watches it.
pub(crate) fn engines_settling_to(target: u64) -> u64 {
    let reached =
        bt_platform::video::engine::engines_outstanding_reaching(target, crate::lane::PATIENCE);
    assert_eq!(
        reached,
        target,
        "the engine ledger did not reach {target} within the lane suite's patience ({:?}); \
         {reached} engines stood",
        crate::lane::PATIENCE
    );
    reached
}

/// One picture's bytes, `width` × `height` of one colour, as a PNG this process wrote.
pub(crate) fn png_bytes(width: u32, height: u32) -> Vec<u8> {
    let picture = image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(
        width,
        height,
        image::Rgba([0x2a, 0x6f, 0xd0, 0xff]),
    ));
    let mut bytes = std::io::Cursor::new(Vec::new());
    picture
        .write_to(&mut bytes, image::ImageFormat::Png)
        .expect("a PNG this process wrote");
    bytes.into_inner()
}

/// A scratch `.png` of this test's own under the build directory, named by `bt_testpath`. The
/// path is spelled with no `..` in it, as a page resolving a picture beside it spells it.
pub(crate) fn scratch_png_named(tag: &str) -> PathBuf {
    let directory = Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .expect("the crate stands two folders below the workspace")
        .join("target")
        .join("peek-tests");
    std::fs::create_dir_all(&directory).expect("a scratch directory under the build directory");
    directory.join(format!("{}.png", bt_testpath::unique_name(tag)))
}

/// **A scratch folder of one test's own, removed with everything in it when the test lets go of
/// it** — on a red as on a green: `Drop` runs while a failing test unwinds (T-TEST-ORDER-STRAYS).
///
/// A folder named by `bt_testpath` is never reused, so nothing but this removes it: without the
/// guard every run leaves its folders behind. A folder the code under test makes elsewhere and
/// names after this one (an attention test's marks folder) goes with it: [`Self::also_removing`].
pub(crate) struct ScratchFolder {
    path: PathBuf,
    also: Vec<PathBuf>,
}

impl ScratchFolder {
    /// The folder at `path`, made empty and created; held by its canonical spelling.
    pub(crate) fn create(path: PathBuf) -> Self {
        // A process killed outright leaves its folders behind; a later process with its id must
        // not start from them.
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("a scratch folder under the build directory");
        Self {
            path: std::fs::canonicalize(&path).expect("the scratch folder just made"),
            also: Vec::new(),
        }
    }

    /// This folder, and `other` removed with it — a folder the code under test may make there.
    pub(crate) fn also_removing(mut self, other: PathBuf) -> Self {
        self.also.push(other);
        self
    }
}

impl std::ops::Deref for ScratchFolder {
    type Target = Path;

    fn deref(&self) -> &Path {
        &self.path
    }
}

impl AsRef<Path> for ScratchFolder {
    fn as_ref(&self) -> &Path {
        &self.path
    }
}

impl Drop for ScratchFolder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
        for other in &self.also {
            let _ = std::fs::remove_dir_all(other);
        }
    }
}

/// An attention test's per-copy marks folder for the configuration file `path`:
/// `target/tb-test-marks/<family>/<root>`, where `<root>` is the test's own scratch folder, the
/// ancestor of `path` that stands directly in `target/tb-tests`. Named after the root, so two
/// tests never share one (a configuration file's own folder can be a fixed name, `hooks`), and
/// the root's [`ScratchFolder`] removes it ([`ScratchFolder::also_removing`]).
pub(crate) fn attention_marks_folder(family: &str, path: &Path) -> PathBuf {
    let root = path
        .ancestors()
        .find(|ancestor| {
            ancestor
                .parent()
                .is_some_and(|parent| parent.ends_with("tb-tests"))
        })
        .unwrap_or_else(|| {
            panic!(
                "{} is not under a scratch folder of target/tb-tests",
                path.display()
            )
        });
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/tb-test-marks")
        .join(family)
        .join(root.file_name().expect("a scratch folder has a name"))
}

/// RED (T-TEST-ORDER-STRAYS review H1) — **a scratch folder, and the folder it was told to take
/// with it, are gone once its test lets go of it, on a green and on a panic**, with a read-only
/// file and a subfolder in each, as the attention fixtures leave.
///
/// MUTATION: delete `impl Drop for ScratchFolder` and both folders are still there.
#[test]
fn a_scratch_folder_is_removed_when_its_test_lets_go_even_on_a_panic() {
    let under = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/tb-tests");
    let fill = |folder: &Path| {
        std::fs::create_dir_all(folder.join("sub")).unwrap();
        let file = folder.join("sub").join("protected.json");
        std::fs::write(&file, b"{}").unwrap();
        let mut permissions = std::fs::metadata(&file).unwrap().permissions();
        permissions.set_readonly(true);
        std::fs::set_permissions(&file, permissions).unwrap();
    };
    let companion = under.join(bt_testpath::unique_name("scratch-companion"));
    let green = ScratchFolder::create(under.join(bt_testpath::unique_name("scratch-green")))
        .also_removing(companion.clone());
    let path = green.to_path_buf();
    fill(&green);
    fill(&companion);
    drop(green);
    assert!(!path.exists(), "{} is left behind", path.display());
    assert!(
        !companion.exists(),
        "{} is left behind",
        companion.display()
    );

    let (sender, receiver) = std::sync::mpsc::channel();
    let red = std::thread::spawn(move || {
        let folder = ScratchFolder::create(under.join(bt_testpath::unique_name("scratch-red")));
        sender.send(folder.to_path_buf()).unwrap();
        fill(&folder);
        panic!("a red test unwinds through its scratch folder");
    })
    .join();
    assert!(red.is_err(), "the thread panicked");
    let path = receiver.recv().unwrap();
    assert!(!path.exists(), "{} is left behind by a red", path.display());
}

/// **A scratch file a test wrote, removed when the test lets go of it** — on a red as on a green.
pub(crate) struct ScratchFile(pub(crate) PathBuf);

impl Drop for ScratchFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// A glance card over `file`, raised from a row of `host`, on `clock`, naming the file by its own
/// name.
pub(crate) fn card_over(host: RowHost, file: &Path, clock: PeekClock) -> FilePeek {
    FilePeek {
        host,
        source: preview::PreviewSource::file(file.display().to_string()),
        key: file.display().to_string(),
        name: file
            .file_name()
            .expect("the card's file has a name")
            .to_string_lossy()
            .into_owned(),
        rect: [10.0, 10.0, 200.0, 30.0],
        clock,
        frame: None,
        body: None,
        head: None,
        foot: None,
        foot_lit: false,
        column: None,
        closing_at: None,
        dwell: None,
    }
}

/// A real folder with a real file in it, for the glance-foot tests: the path
/// the card holds is a path on this disk, not a spelling made up for the test.
pub(crate) fn glance_fixture(name: &str) -> (PathBuf, PathBuf) {
    let folder = bt_testpath::temp_path(&format!("folio-glance-foot-{name}"));
    std::fs::create_dir_all(folder.join("notes")).expect("the fixture folder is made");
    let file = folder.join("notes").join("plan.md");
    std::fs::write(&file, "# plan\n").expect("the fixture file is written");
    (folder, file)
}

// ── ticket 32: the command rail never covers text ─────────────────────────

/// A shell that ran one command which failed and is back at its prompt: `OSC 133`
/// `A`/`B`/`C`/`D;1` and a fresh `A`, the bytes an integrated PowerShell prints
/// around `t15nosuchcommand`. Fed through a real session, so the ledger the rail
/// is laid out from is the one the product would hold.
pub(crate) const RAIL_FAILED_THEN_PROMPT: &str = "\u{1b}]133;A\u{7}PS> \u{1b}]133;B\u{7}t15nosuchcommand\r\n\
     \u{1b}]133;C\u{7}not recognized\r\n\u{1b}]133;D;1\u{7}\u{1b}]133;A\u{7}PS> \u{1b}]133;B\u{7}";

/// A pane body `logical` wide at `scale`, standing somewhere other than the
/// window's origin, because a real pane in a split does.
pub(crate) fn rail_test_body(logical: u32, scale: f64) -> SeatViewport {
    SeatViewport {
        x: (37.0 * scale).round() as u32,
        y: (61.0 * scale).round() as u32,
        width: (f64::from(logical) * scale).round() as u32,
        height: (600.0 * scale).round() as u32,
    }
}

// ── the resize present gate and the rail's arrival (0.4.4 ticket 47) ───────
//
// `Runtime::redraw` cannot be built without a window, so the gate it asks is a method of the tab
// (`TabState::admit_resize_present`), and these tests run it on a real tab holding a real leaf:
// the real `hear_first_mark` the drain asks, the real `ShellSession::grid_for` every solve asks and
// the real `ShellSession::propose_size` every solve goes through, and frames the leaf's own
// session composes.

/// Re-solve the tab's focused pane into `body`, as every road that re-solves the panes does.
pub(crate) fn resolve_focused_pane(
    tab: &mut TabState,
    metrics: &bt_render::CellMetrics,
    body: SeatViewport,
) {
    let leaf = tab.focused_pane_mut().expect("the tab holds a shell");
    // The pane at these metrics (ticket 37: a pane's grid is solved at its own metrics).
    apply_leaf_metrics(leaf, *metrics);
    let next = leaf.session.grid_for(&leaf.view.metrics, body);
    leaf.session
        .propose_size(GridChange {
            next,
            physical: PhysicalSize::new(body.width, body.height),
            observed_at: Instant::now(),
            on_stage: LeafOnStage::Shown,
            context: "ticket 47",
            pane: card_trace::Pane::untraced(),
        })
        .expect("carry the solved grid to the pane");
}

/// The frame the tab's focused pane composes now.
pub(crate) fn focused_frame(tab: &mut TabState) -> ViewportFrame {
    let leaf = tab.focused_pane_mut().expect("the tab holds a shell");
    leaf.session
        .session
        .refresh_projection(&mut leaf.view.projection);
    leaf.session
        .session
        .viewport_frame(&mut leaf.view.projection)
        .expect("compose the pane's frame")
}

// ── the multi-line paste card (0.4.4 ticket 02) ─────────────────────────────
//
// `Runtime` cannot be built without a window, so the decision `Runtime::deliver_paste` makes is a
// free function over a real tab (`stage_paste`), and these tests run it on real leaves: a real
// `DualPlaneSession` whose modes are set by the bytes a program would print, a paste prepared by
// the real `prepare_clipboard_paste` / `prepare_dropped_paste`, and the answer's bytes produced by
// the real `paste_text`. Where the claim is about the window's own wiring — which rung the keys
// reach, which door the answer leaves by — it is pinned on the method bodies through `bt_source`.

/// A shell-less leaf whose paste grammar is `grammar`, after the program printed `printed`.
pub(crate) fn paste_leaf(grammar: shell_literal::ShellGrammar, printed: &[u8]) -> TerminalPane {
    let mut leaf = leaf_saying("");
    leaf.session.launch.paste_recipient.encoder.grammar = grammar;
    leaf.session
        .session
        .feed(printed)
        .expect("feed the program's own bytes");
    leaf
}

/// One tab holding `leaf`, and the address a paste into it is aimed at.
pub(crate) fn paste_tab(leaf: TerminalPane) -> (TabState, PasteTarget) {
    let tab = tab_holding(leaf);
    let (seat, leaf) = tab.sessions.iter().next().expect("a lone terminal");
    let target = PasteTarget {
        tab: tab.id,
        seat: *seat,
        child: leaf.child_key(),
    };
    (tab, target)
}

/// The clipboard holding `text`, pasted into `target` the way `paste_from_clipboard_into` does,
/// by the Windows build.
pub(crate) fn paste_text_into(
    tab: &mut TabState,
    target: PasteTarget,
    text: &str,
    ask: bool,
) -> StagedPaste {
    paste_text_into_on(tab, target, text, ask, bt_platform::HostPlatform::Windows)
}

/// [`paste_text_into`], by the build for `host`.
pub(crate) fn paste_text_into_on(
    tab: &mut TabState,
    target: PasteTarget,
    text: &str,
    ask: bool,
    host: bt_platform::HostPlatform,
) -> StagedPaste {
    let recipient = tab.sessions[&target.seat]
        .session
        .launch
        .paste_recipient
        .clone();
    let prepared = prepare_clipboard_paste(
        bt_platform::ClipboardPayload::Text(text.to_owned()),
        &recipient,
        false,
    );
    stage_paste(
        tab,
        target,
        prepared.text.expect("text arrives as text"),
        prepared.clipboard_text,
        ask,
        host,
        "test paste",
    )
}

pub(crate) const THREE_LINES: &str = "dir\r\necho one\r\nver";

/// The restore card's rung in [`Runtime::keyboard_input`], squeezed, as 0.4.5 ticket 57 built it:
/// `Enter` answers with the focused button, an Esc the card does not consume falls to `_`, and the
/// rung returns for every key.
pub(crate) const RESTORE_CARD_RUNG: &str = "ifself.restore_card_is_up(){if!event.repeat{match&event.logical_key{Key::Named(NamedKey::Enter)=>{self.answer_restore_prompt(restore::FOCUSED_ANSWER)?;}Key::Named(NamedKey::Escape)ifself.window.restore_prompt.consumes_escape()=>{self.window.restore_prompt.close();ifself.refresh_chrome(){self.present_chrome_change()?;}}_=>{}}}returnOk(());}";

// ── the PowerShell input line (0.4.4 ticket 03) ─────────────────────────────

/// What PowerShell's integration prints at an idle prompt: `A`, the prompt, `B`.
pub(crate) const POWERSHELL_PROMPT: &[u8] = b"\x1b]133;A\x07PS C:\\> \x1b]133;B\x07";

/// The bytes the one writer writes for a staged paste, captured — `paste_body`, the tail of
/// `Runtime::send_paste` — or `None` for a held one.
pub(crate) fn staged_bytes_sent(
    tab: &mut TabState,
    seat: SeatId,
    staged: &StagedPaste,
) -> Option<Vec<u8>> {
    let body = match staged {
        StagedPaste::Send(text) => PasteBody::Text(text),
        StagedPaste::InputLine(bytes) => PasteBody::InputLine(bytes),
        StagedPaste::Held => return None,
    };
    let leaf = tab.sessions.get_mut(&seat).expect("the seat has a shell");
    let mut sent = Vec::new();
    paste_body(
        &mut leaf.session.session,
        &mut leaf.view.projection,
        body,
        |bytes| {
            sent.push(bytes.to_vec());
            Ok(())
        },
    )
    .expect("a capture cannot fail");
    assert_eq!(sent.len(), 1, "a paste is one write");
    sent.pop()
}

/// **This test's thread is the window thread, and its loop is running** — what every test that
/// reaches an owner-thread door's minting statement calls first (design note 2026-09-26, revision
/// (e)2's test protocol). The thread is metered as the window thread is, so a door's witness reads
/// its admissions with `hang_watch::admissions_on_this_thread`. Test code: outside the universe in
/// which the phase writers' product call sites are pinned.
pub(crate) fn on_the_window_thread() {
    crate::hang_watch::meter_this_test_thread();
    assert!(
        bt_platform::admission::enter_window_thread(),
        "this test's thread enters as the window thread once"
    );
    assert!(
        bt_platform::admission::loop_running(),
        "and its loop takes its first turn"
    );
}

/// [`on_the_window_thread`], then on the way out: the phase the rows admitted only in `Exiting`
/// (15, 16, 16b, 17) are admitted in.
pub(crate) fn on_the_window_thread_exiting() {
    on_the_window_thread();
    assert!(
        bt_platform::admission::exiting(),
        "and it is on the way out"
    );
}

/// **Run one test again, alone, in a process of its own, and pass only if it passed there.**
///
/// For a claim that holds once per process: `bt_platform::admission::enter_standalone_main` lends
/// one `WorkerCtx` per process, so a second test of this binary that entered would be refused. The
/// parent runs this binary again with `--exact <selector>` and
/// `BT_STANDALONE_ENTRY_TEST_CHILD=<selector>`, writes `stdin` to the child's standard input and
/// closes it, and requires the child's own summary to say that one test ran and passed. A selector
/// that names nothing makes the harness print `running 0 tests` and exit 0, which is not a pass
/// (`docs/plans/bt-app-split-prep.md` §6.3, P9); the summary line is what tells the two apart.
///
/// Answers `true` in the child, where the caller goes on to make its claim, and `false` in the
/// parent once the child has passed.
pub(crate) fn alone_in_a_process(selector: &str, stdin: &[u8]) -> bool {
    alone_in_a_process_with_its_stderr(selector, stdin).is_none()
}

/// [`alone_in_a_process`], answering `None` in the child and, in the parent once the child has
/// passed, what the child wrote to its standard error — for a claim about what a process says
/// there.
pub(crate) fn alone_in_a_process_with_its_stderr(selector: &str, stdin: &[u8]) -> Option<String> {
    let output = a_process_of_its_own(selector, stdin)?;
    let said = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success() && said.contains("test result: ok. 1 passed"),
        "`{selector}` did not pass as the one test of its own process ({}):\n{said}\n{}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    Some(String::from_utf8_lossy(&output.stderr).into_owned())
}

/// **[`alone_in_a_process`]'s run, however the child ended**: `None` in the child, and in the
/// parent the child's status and everything it wrote — for a claim about how a process of this
/// binary leaves (T-PANIC-ANNOUNCED-ONCE-FLAG-REVIEW: one that a panic ends, which no summary
/// line of the harness's says). The parent stops its own child after a minute. The child's
/// output is read while it runs, so a child that writes more than a pipe holds is not stopped
/// for it.
pub(crate) fn a_process_of_its_own(selector: &str, stdin: &[u8]) -> Option<std::process::Output> {
    const CHILD: &str = "BT_STANDALONE_ENTRY_TEST_CHILD";
    if std::env::var_os(CHILD).is_some_and(|named| named == selector) {
        return None;
    }
    let mut child = bt_platform::quiet_command(std::env::current_exe().unwrap())
        .args(["--exact", selector, "--nocapture", "--test-threads=1"])
        .env(CHILD, selector)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("the harness can run one of its own tests");
    {
        use std::io::Write as _;
        let mut input = child.stdin.take().expect("the child's standard input");
        input
            .write_all(stdin)
            .expect("the child's standard input takes its bytes");
    }
    fn read_all(
        mut stream: impl std::io::Read + Send + 'static,
    ) -> std::thread::JoinHandle<Vec<u8>> {
        std::thread::spawn(move || {
            let mut bytes = Vec::new();
            stream
                .read_to_end(&mut bytes)
                .expect("the child's stream reads to its end");
            bytes
        })
    }
    let stdout = read_all(child.stdout.take().expect("the child's standard output"));
    let stderr = read_all(child.stderr.take().expect("the child's standard error"));
    let started = std::time::Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break status;
        }
        if started.elapsed() > std::time::Duration::from_secs(60) {
            child.kill().unwrap();
            let _ = child.wait();
            panic!("`{selector}` ran for a minute in its own process and was stopped");
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    };
    Some(std::process::Output {
        status,
        stdout: stdout.join().expect("the child's standard output was read"),
        stderr: stderr.join().expect("the child's standard error was read"),
    })
}

// ── the applier tests' fixture programs, started a few at a time (0.4.10 plan row 78)

/// **How many applier tests with a fixture installation run at once** - the bound that keeps
/// `update_apply_windows::tests::p_waits_for_o_and_releases_the_claim` inside the lane patience.
///
/// Each fixture is a program written moments before it starts, a signed `folio.exe` or a copy of
/// this test binary, and a scanner may hold each one's first start for about a second (0.86 to
/// 1.37 s each in a Defender recording on the build box, 2026-11-11, in a folder the scanner
/// excludes). The scans of one module run, 76 starts, take about a second each one after the
/// other, so a start made while the module's tests all run at once waits for the queue in front
/// of it: 9 to 24 s at the median, past the patience a road's commit is awaited with (`p_waits`
/// red 30 of 30 runs of its module, 2026-11-11). Bounding only the starts in flight
/// ([`FIXTURE_STARTS_AT_ONCE`]) moves that wait in front of `spawn` and leaves it inside the
/// test: `p_waits`' trial start waited 12 to 27 s for its place (red 30 of 30, 2026-11-12).
///
/// So the turn is the test's: [`a_fixture_turn`], taken by `Install::new` in both applier test
/// modules before anything is written and held until the installation is dropped, so a test
/// waits for its turn before its clock starts. With four turns the module was green 10 of 10 and
/// a single start still reached 11.8 s; three leave that start more headroom.
///
/// This is a bound on a resource, not a retry: no start is tried twice and no patience is
/// raised.
const FIXTURE_TESTS_AT_ONCE: usize = 3;

/// **The turns a fixture installation holds while it lives**, one unit lock each. They hold no
/// value, so no test reads anything another wrote: what is shared is the turn.
static FIXTURE_TEST_PLACES: [std::sync::Mutex<()>; FIXTURE_TESTS_AT_ONCE] =
    [const { std::sync::Mutex::new(()) }; FIXTURE_TESTS_AT_ONCE];

/// **Held while a test looks for a free turn or begins to wait for one**, and while a test that
/// let its turn go tells a waiting one; it holds no value, as [`FIXTURE_START_GATE`] does for
/// the starts.
static FIXTURE_TEST_GATE: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Told each time a fixture installation lets its turn go, so a test waiting for one looks again.
static FIXTURE_TURN_FREED: std::sync::Condvar = std::sync::Condvar::new();

std::thread_local! {
    /// **How many [`FixtureTurn`]s this thread holds.** A test that builds a second installation
    /// while it holds the first takes no second place, so three tests that each want two cannot
    /// wait on each other for ever.
    static FIXTURE_TURNS_HELD_HERE: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// **One fixture test's turn**: held by an `Install` of `update_apply_windows::tests` or
/// `update_apply_macos::tests` from its first statement until it is dropped. The place is
/// `None` for a thread's second installation, which rides on the first's. An `Install` built on
/// a thread the test spawned takes a place of its own, so a test must not join such a thread
/// while it holds a turn: three that did would wait on each other for ever.
pub(crate) struct FixtureTurn {
    place: Option<std::sync::MutexGuard<'static, ()>>,
}

/// **A turn among [`FIXTURE_TESTS_AT_ONCE`]** for the installation this thread is about to
/// build: a free place if there is one, otherwise a wait until one is let go; no place at all
/// when this thread already holds a turn. A place a red test let go while panicking is a free
/// place, so a red does not take a turn from the rest of the module.
///
/// [`the_applier_fixture_tests_take_a_turn_before_they_write_a_fixture`] holds both
/// modules' `Install::new` to take it first.
pub(crate) fn a_fixture_turn() -> FixtureTurn {
    let held_here = FIXTURE_TURNS_HELD_HERE.with(|held| held.replace(held.get() + 1));
    if held_here > 0 {
        return FixtureTurn { place: None };
    }
    let mut gate = FIXTURE_TEST_GATE.lock().unwrap();
    loop {
        if let Some(place) = FIXTURE_TEST_PLACES
            .iter()
            .find_map(|place| match place.try_lock() {
                Ok(place) => Some(place),
                Err(std::sync::TryLockError::Poisoned(place)) => Some(place.into_inner()),
                Err(std::sync::TryLockError::WouldBlock) => None,
            })
        {
            return FixtureTurn { place: Some(place) };
        }
        gate = FIXTURE_TURN_FREED.wait(gate).unwrap();
    }
}

impl Drop for FixtureTurn {
    fn drop(&mut self) {
        FIXTURE_TURNS_HELD_HERE.with(|held| held.set(held.get() - 1));
        if let Some(place) = self.place.take() {
            drop(place);
            drop(FIXTURE_TEST_GATE.lock().unwrap());
            FIXTURE_TURN_FREED.notify_one();
        }
    }
}

/// **How many fixture programs the applier tests start at once**, under the test turn
/// ([`FIXTURE_TESTS_AT_ONCE`]): a test that starts many fixtures still cannot put more than
/// these in front of the scanner at once. A start past the bound waits for one in flight to
/// return, not for any process to end.
const FIXTURE_STARTS_AT_ONCE: usize = 4;

/// **The places a fixture start holds while `spawn` runs**, one unit lock each: holding one is
/// being one of the starts in flight. They hold no value, so no test reads anything another
/// wrote: what is shared is the turn, as with every unit lock of the tests.
static FIXTURE_START_PLACES: [std::sync::Mutex<()>; FIXTURE_STARTS_AT_ONCE] =
    [const { std::sync::Mutex::new(()) }; FIXTURE_STARTS_AT_ONCE];

/// **Held while a start looks for a free place or begins to wait for one**, and while a start
/// that let its place go tells a waiting one; it holds no value. Holding it across the look and
/// the wait is what keeps a place let go in between from going unnoticed.
static FIXTURE_START_GATE: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Told each time a fixture start lets its place go, so a start waiting for one looks again.
static FIXTURE_PLACE_FREED: std::sync::Condvar = std::sync::Condvar::new();

/// **`command` started while this thread holds one of the [`FIXTURE_START_PLACES`]**, so no
/// more than [`FIXTURE_STARTS_AT_ONCE`] fixture starts are in flight. The one door through which
/// the applier tests (`update_apply_windows::tests` and `update_apply_macos::tests`) start a
/// process, whatever the program: a fixture they wrote, a copy of this binary, or a system
/// program they end a fixture with. A free place is taken if there is one; when all are held,
/// the start waits until one is let go, and never while one is free. The place is let go when
/// `spawn` returns, whether it started the program or not, so a long-lived child holds none.
///
/// [`the_applier_tests_start_every_process_through_the_fixture_door`] holds the two modules to
/// it.
pub(crate) fn start_a_fixture(
    command: &mut std::process::Command,
) -> std::io::Result<std::process::Child> {
    let place = {
        let mut gate = FIXTURE_START_GATE.lock().unwrap();
        loop {
            if let Some(place) = FIXTURE_START_PLACES
                .iter()
                .find_map(|place| place.try_lock().ok())
            {
                break place;
            }
            gate = FIXTURE_PLACE_FREED.wait(gate).unwrap();
        }
    };
    let started = command.spawn();
    drop(place);
    drop(FIXTURE_START_GATE.lock().unwrap());
    FIXTURE_PLACE_FREED.notify_one();
    started
}

/// RED (0.4.10 plan row 78) — **the applier tests start every process through
/// [`start_a_fixture`]**, so no fixture start goes past [`FIXTURE_STARTS_AT_ONCE`].
///
/// Read in the code of the two test modules, comments out and literals kept: a `Command` is
/// started by `spawn`, `status` or `output`, each called with no argument, and none of the
/// three is written there. Each module calls the door at least once, so the pin does not hold
/// over a module that moved. A start through a helper written in another module is not seen
/// here, and nothing else in those modules starts one today.
///
/// MUTATION: in `update_apply_windows::tests`' `Children::start`, start the program with
/// `.spawn()` instead of through the door, and this names that module's `.spawn()`.
#[test]
fn the_applier_tests_start_every_process_through_the_fixture_door() {
    let found = |module: &str, spelling: &str| {
        found_in(
            Needle::new(Pattern::text(spelling)),
            View::CodeKeepingLiterals,
            Scope::Module(module.to_owned()),
        )
        .len()
    };
    for module in [
        "crate::update_apply_windows::tests",
        "crate::update_apply_macos::tests",
    ] {
        for start in [".spawn()", ".status()", ".output()"] {
            assert_eq!(
                found(module, start),
                0,
                "{module} starts a process with `{start}`, past the fixture door: start it with \
                 `crate::test_support::start_a_fixture`, which holds the starts in flight to \
                 {FIXTURE_STARTS_AT_ONCE}"
            );
        }
        assert!(
            found(module, "start_a_fixture(") > 0,
            "{module} starts no process through the fixture door: the pin reads nothing there"
        );
    }
}

/// RED (0.4.10 plan row 78) — **every applier test with a fixture installation takes a
/// [`a_fixture_turn`] first**, so no more than [`FIXTURE_TESTS_AT_ONCE`] of them queue their
/// fixtures' starts at once.
///
/// A fixture test is one that builds an `Install`, whose `new` writes the programs that test
/// starts; read in each module's `Install::new` and in the macOS `shape_install`, comments
/// and whitespace out, its first statement takes the turn and the installation keeps it in
/// `_turn`, the struct's last field, so it is let go only when the installation is dropped and
/// after its programs have ended and its folder is gone. A test of those modules that starts a program without an
/// `Install` is not held to the turn here; it is still held to the start bound by
/// [`the_applier_tests_start_every_process_through_the_fixture_door`].
///
/// MUTATION: in `update_apply_windows::tests`, take the `let turn` statement out of
/// `Install::new` and the `_turn` field out of `Install`, and this names that module's
/// `Install::new`.
#[test]
fn the_applier_fixture_tests_take_a_turn_before_they_write_a_fixture() {
    for module in [
        "crate::update_apply_windows::tests",
        "crate::update_apply_macos::tests",
    ] {
        let new = squeezed(item_body(
            &ItemQuery::method("Install", "new").in_module(module),
        ));
        holds_a_turn_first(&format!("{module}'s Install::new"), &new);
        let install = squeezed(item_body(
            &ItemQuery::type_item("Install").in_module(module),
        ));
        assert!(
            install.ends_with("_turn:crate::test_support::FixtureTurn,}"),
            "{module}'s Install does not keep its fixture turn as its last field, so the turn \
             is let go before the installation's programs have ended and its folder is gone"
        );
    }
    let shape = squeezed(item_body(
        &ItemQuery::function("shape_install").in_module("crate::update_apply_macos::tests"),
    ));
    holds_a_turn_first("crate::update_apply_macos::tests's shape_install", &shape);
}

/// The two halves of [`the_applier_fixture_tests_take_a_turn_before_they_write_a_fixture`]
/// for one constructor's squeezed body, `what`: its first statement takes the turn, and the
/// installation it builds keeps it.
fn holds_a_turn_first(what: &str, body: &str) {
    assert!(
        body.starts_with("{letturn=crate::test_support::a_fixture_turn();"),
        "{what} does not take a fixture turn as its first statement, so its test starts its \
         fixtures past the {FIXTURE_TESTS_AT_ONCE} at once: {body:.120}"
    );
    assert!(
        body.contains("_turn:turn,"),
        "{what} does not keep its fixture turn in the installation, so the turn is let go \
         before the test's fixtures start"
    );
}

// ── the storage pass's window, over the four real stores (T-STORE-NOTICE)

/// **A window for the storage pass, with the four real stores on one scripted
/// lane and a toast host of its own.** A real `Runtime` needs a window, which a
/// test may not open, so the pass's seams are driven here with doors that do
/// what the real ones do to the stores: a setting the file gave is stored as it
/// came (the door that took it), the shortcut table's departures are told to
/// the keybindings store, and the profile and pin tables are what their stores'
/// readers read. The batch's notice is held here as the application holds it,
/// and its card is the product's own ([`merge_notice_card`]), raised as
/// `Runtime::toast` raises it.
pub(crate) struct StoragePassRig {
    pub(crate) settings: persist::SettingsStore,
    pub(crate) keybindings: persist::KeybindingsStore,
    pub(crate) profiles: persist::ProfilesStore,
    pub(crate) pins: pins::PinsStore,
    /// The storage worker's queue, which the test serves.
    pub(crate) jobs: persist::ScriptedJobs,
    pub(crate) toasts: toast::ToastHost,
    /// The batch's notice, until its card is raised (`App::merge_notice`).
    pending: document_request::MergeNotice,
    /// Each pass's `diagnostics.log` line, in order.
    pub(crate) said: Vec<String>,
    /// Each notice a card was raised for, in order.
    pub(crate) raised: Vec<document_request::MergeNotice>,
    /// How many presentations the turns made.
    pub(crate) presented: usize,
    /// Whether the one presentation after the passes fails.
    pub(crate) presentation_fails: bool,
}

impl StoragePassRig {
    /// The four stores over the files in `root`, as they stand now.
    pub(crate) fn open(root: PathBuf) -> Self {
        let (lane, jobs) = persist::StorageLane::scripted();
        Self {
            settings: persist::SettingsStore::at_on(
                root.join(persist::SETTINGS_FILE_NAME),
                lane.clone(),
            ),
            keybindings: persist::KeybindingsStore::at_on(
                root.join(persist::KEYBINDINGS_FILE_NAME),
                lane.clone(),
            ),
            profiles: persist::ProfilesStore::at_on(
                root.join(persist::PROFILES_FILE_NAME),
                lane.clone(),
            ),
            pins: pins::PinsStore::at_on(root.join(pins::PINS_FILE_NAME), lane),
            jobs,
            toasts: toast::ToastHost::default(),
            pending: document_request::MergeNotice::default(),
            said: Vec::new(),
            raised: Vec::new(),
            presented: 0,
            presentation_fails: false,
        }
    }

    /// **A private storage folder** for `case`.
    pub(crate) fn scratch(case: &str) -> PathBuf {
        let root = bt_testpath::temp_path(&format!("bt-app-storage-pass-{case}"));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).expect("a private storage folder for this test");
        root
    }

    /// Write `document` to `file` in `root`, as an editor does.
    pub(crate) fn write<T: document_request::StoredDocument>(
        root: &Path,
        file: &str,
        document: &T,
    ) {
        std::fs::write(
            root.join(file),
            document.to_bytes().expect("the document serializes"),
        )
        .expect("the file is written");
    }

    /// **The disk refuses every write queued now**: what Folio set stays owed,
    /// in memory and not in its file.
    pub(crate) fn refuse_writes(&mut self) {
        while let Some(job) = self.jobs.next() {
            if let persist::ScriptedJob::Document(job) = job {
                let _ = job.answer.send(document_request::DocumentAnswer {
                    generation: job.generation,
                    version: job.version,
                    asker: job.asker,
                    outcome: document_request::Outcome::Refused {
                        cause: document_request::Refusal::Disk(
                            "磁盘已满 the disk is full".to_owned(),
                        ),
                    },
                    not_durable: None,
                    retired: Vec::new(),
                    left: None,
                });
            }
        }
    }

    /// **Every read the stores have asked of the worker, in the order asked**;
    /// a write queued among them stays unanswered.
    pub(crate) fn reads(&mut self) -> Vec<document_request::ReadJob> {
        let mut reads = Vec::new();
        while let Some(job) = self.jobs.next() {
            if let persist::ScriptedJob::Read(read) = job {
                reads.push(read);
            }
        }
        reads
    }

    /// **The worker serves one read**: the file's bytes as they stand on disk.
    pub(crate) fn serve(read: document_request::ReadJob) {
        let bytes = std::fs::read(&read.which).expect("the file is there");
        (read.answer)(
            read.generation,
            bt_persist::StableRead::Bytes(std::sync::Arc::from(bytes)),
        );
    }

    /// **One `DocumentsAnswered` turn**, as `Runtime::take_document_answers`
    /// takes it: every store takes its answers, then the storage pass runs.
    pub(crate) fn turn(&mut self) -> anyhow::Result<()> {
        let _ = persist::hear_documents(
            &mut self.settings,
            &mut self.keybindings,
            &mut self.profiles,
            &mut self.pins,
        );
        storage_pass::take_merges(self)
    }

    /// The cards raised, oldest first.
    pub(crate) fn cards(&self) -> &[toast::Toast] {
        self.toasts.toasts()
    }
}

impl settings_merge::MergeWindow for StoragePassRig {
    fn merge_begin(&mut self) -> Option<settings_merge::SettingsPass> {
        self.settings.begin_merge(bt_platform::host_platform())
    }

    fn merge_in_force(&self) -> &bt_persist::SettingsV1 {
        self.settings.loaded()
    }

    fn merge_door(&mut self, change: &settings_bundle::SettingChange) -> anyhow::Result<()> {
        self.merge_store_as_it_came(change);
        Ok(())
    }

    fn merge_store_as_it_came(&mut self, change: &settings_bundle::SettingChange) {
        let mut settings = self.settings.loaded().clone();
        change.write_into(&mut settings);
        self.settings.store(settings);
    }

    fn merge_end(&mut self) {
        self.settings.end_merge();
    }

    fn merge_say(&mut self, line: &str) {
        self.said.push(line.to_owned());
    }

    fn merge_present(&mut self) -> anyhow::Result<()> {
        Ok(())
    }
}

impl keybindings_merge::KeybindingsWindow for StoragePassRig {
    fn keybindings_merge_begin(&mut self) -> Option<keybindings_merge::KeybindingsPass> {
        self.keybindings.begin_merge(bt_platform::host_platform())
    }

    fn keybindings_put_in_force(&mut self, table: shortcuts::Shortcuts) {
        self.keybindings.project(
            table
                .overrides()
                .into_iter()
                .map(|entry| bt_persist::BindingOverrideV1 {
                    action: entry.id,
                    chord: entry.chord,
                })
                .collect(),
        );
    }

    fn keybindings_merge_end(&mut self) {
        self.keybindings.end_merge();
    }

    fn keybindings_say(&mut self, line: &str) {
        self.said.push(line.to_owned());
    }

    fn keybindings_present(&mut self) -> anyhow::Result<()> {
        Ok(())
    }
}

impl table_merge::TableMergeWindow for StoragePassRig {
    fn table_merge_begin(&mut self, table: table_merge::Table) -> Option<table_merge::MergePass> {
        match table {
            table_merge::Table::Profiles => self.profiles.begin_merge(),
            table_merge::Table::Pins => self.pins.begin_merge(),
        }
    }

    fn table_door(&mut self, _: table_merge::Table) -> anyhow::Result<()> {
        Ok(())
    }

    fn table_merge_end(&mut self, table: table_merge::Table) {
        match table {
            table_merge::Table::Profiles => self.profiles.end_merge(),
            table_merge::Table::Pins => self.pins.end_merge(),
        }
    }

    fn table_merge_say(&mut self, line: &str) {
        self.said.push(line.to_owned());
    }
}

impl storage_pass::StoragePassWindow for StoragePassRig {
    fn present_merges(&mut self) -> anyhow::Result<()> {
        self.presented += 1;
        if self.presentation_fails {
            anyhow::bail!("呈现失败 the chrome could not be presented");
        }
        Ok(())
    }

    fn merge_notice_due(
        &mut self,
        turn: document_request::MergeNotice,
    ) -> Option<document_request::MergeNotice> {
        storage_pass::notice_due(
            &mut self.pending,
            turn,
            &self.settings,
            &self.keybindings,
            &self.profiles,
            &self.pins,
        )
    }

    fn raise_merge_notice(&mut self, notice: &document_request::MergeNotice) -> anyhow::Result<()> {
        // `Runtime::raise_merge_notice`'s card, raised as `Runtime::toast` raises
        // one: no title, no verb.
        if let Some((kind, anchor, body)) = merge_notice_card(notice) {
            self.toasts
                .raise(kind, anchor, None, body, None, Motion::Full, Instant::now());
            self.raised.push(notice.clone());
        }
        Ok(())
    }
}

/// **One file shown on a surface of its own and its open answered**, the way the window files an
/// answer: a walk names the file on seat `seat` of [`TAB_ONE`] and asks for it, and the worker's
/// answer comes home ([`AnimationCache::opened`] files nothing for a file no surface names). `key`
/// is already in the form the window keys files by (lower case, back slashes), so the walk names
/// exactly it. For the tests whose subject is a playback rather than the open.
pub(crate) fn shown_and_opened(
    cache: &mut AnimationCache,
    seat: u64,
    key: &str,
    serial: u64,
    frames: Result<animation::Animation, animation::NotOpened>,
) {
    let path = PathBuf::from(key);
    assert_eq!(
        normalized_local_image_path_key(&path),
        key,
        "a key the walk names as it is"
    );
    cache.ask_for_showing(&[(seat_of(TAB_ONE, SeatId(seat)), Some(path))], |_| {
        admitted()
    });
    answer_awaited(cache, key, serial, frames);
}

/// **An animation open admitted under an identity of its own**, as the computation lane admits
/// each request — for a walk a test answers by hand. No two calls in the process share one.
pub(crate) fn admitted() -> OpenAsked {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    OpenAsked::Asked(computation_lane::ComputationId::from(
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
    ))
}

/// **The worker's answer to the open the window awaits for `key`**, filed as the drain files it
/// ([`AnimationCache::opened`]) — for the tests whose subject is not which open an answer is for.
/// Answers whether it was filed.
pub(crate) fn answer_awaited(
    cache: &mut AnimationCache,
    key: &str,
    serial: u64,
    frames: Result<animation::Animation, animation::NotOpened>,
) -> bool {
    let asked = cache
        .awaited(key)
        .expect("the window awaits a decode of the file");
    cache.opened(key.to_owned(), asked, serial, frames)
}

/// **The open the window awaits for `path`, failed on the worker** and settled down the road the
/// window's settlement takes it (`settle_failure` → [`AnimationCache::settle`]).
pub(crate) fn fail_awaited(cache: &mut AnimationCache, path: &Path) {
    let asked = cache
        .awaited(&normalized_local_image_path_key(path))
        .expect("the window awaits a decode of the file");
    cache.settle(crate::settle_failure(
        asked,
        crate::Asked::Animation {
            path: path.to_path_buf(),
        },
    ));
}

/// Makes the folder `link` lead to the folder `target`: a directory junction on Windows (no
/// privilege needed), a symbolic link elsewhere. Shared by the tests that judge a program through a
/// link (the agent hooks' scan, the classic verb's historical shapes).
pub(crate) fn link_folder_to(link: &Path, target: &Path) {
    let hygiene = bt_pty::test_shell::Hygiene::new();
    let mut command = if bt_platform::host_platform() == bt_platform::HostPlatform::Windows {
        let cmd = PathBuf::from(std::env::var_os("SystemRoot").expect("Windows names it"))
            .join("System32")
            .join("cmd.exe");
        let mut command = hygiene.command(cmd, bt_platform::quiet_command);
        command.args(["/C", "mklink", "/J"]).arg(link).arg(target);
        command
    } else {
        let mut command = hygiene.command("/bin/ln", bt_platform::quiet_command);
        command.arg("-s").arg(target).arg(link);
        command
    };
    let made = command.output().expect("the link command runs");
    assert!(
        made.status.success(),
        "the link was not made: {}",
        String::from_utf8_lossy(&made.stderr)
    );
}

// ── the wiping owners' record (Codex second pass of T-05-11b, P1)

// **Every allocation a wiping owner overwrote on this thread**, as its address and its
// capacity, in the order the wipes ran — what a test asks to know that a buffer which held a
// secret was overwritten before it went back. Only the address and the size: never a byte. One
// record per thread, and libtest runs each test on a thread of its own, so a test reads only the
// wipes its own thread ran.
thread_local! {
    /// The record (see above).
    static WIPED: std::cell::RefCell<Vec<(usize, usize)>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

/// Record the wipe of the allocation at `address`, `capacity` bytes (`text_field::wipe_string`,
/// `text_field::wipe_bytes`).
pub(crate) fn note_wiped(address: *const u8, capacity: usize) {
    if capacity > 0 {
        WIPED.with(|wiped| wiped.borrow_mut().push((address as usize, capacity)));
    }
}

/// How many wipes this thread has recorded so far: the mark [`wiped_since`] reads from.
pub(crate) fn wipes_so_far() -> usize {
    WIPED.with(|wiped| wiped.borrow().len())
}

/// **Whether this thread overwrote the allocation at `address` after `mark`.** Sound when
/// `address` was alive at the mark: no other allocation could stand there until it went back,
/// and it was overwritten before it went.
pub(crate) fn wiped_since(mark: usize, address: *const u8) -> bool {
    WIPED.with(|wiped| {
        wiped.borrow()[mark..]
            .iter()
            .any(|(at, _)| *at == address as usize)
    })
}
