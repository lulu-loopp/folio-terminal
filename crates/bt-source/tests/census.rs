//! **The ownership census is a query with a narrow judgement gate** — ticket census-1,
//! the census note's revision (b)2 "Ticket A, re-specified"
//! (`docs/plans/design/ownership-census-2026-09-25.md`).
//!
//! Two kinds of test live here. The fixtures under `tests/fixtures/census/`
//! prove the rules one at a time: a writer moved, a writer added, a method
//! name shared between a writing and a reading type, `get_mut` alone, each
//! receiver shape, `Runtime`'s own fields before its `Deref`, and the gate's
//! two refusals. The last two tests run the query over `bt-app` itself and hold
//! it over `bt-app` itself:
//!
//! * inventory and sites are query output under `target/ownership-census/`;
//! * `ownership-census-unknowns` is the committed shrink-only unresolved set;
//! * `ownership-census-annotations` is the hand-edited class and proposed
//!   owner of every proven multi-writer fact.
//!
//! Every run leaves all renderings in `target/ownership-census/`. Only the
//! unknown list is copied, and only when it has not grown.
//!
//! The runtime dependency map (J3, the ownership contract's §3.1) is taken
//! from the same census of the same structs, so its guard is here too: the
//! committed files under `docs/plans/design/runtime-dep-map/` are the map of
//! this tree, and `scripts/generate-runtime-dep-map.ps1` copies its renderings
//! from `target/depmap/`.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use bt_source::call_graph::{Arms, Resolver, Target, Unresolved};

use bt_source::{
    Column, Committed, CommittedFile, Compilation, DependencyMap, Difference, DiskScope,
    FieldCensus, Index, ItemKind, MEASURED_AT, SiteRow, TargetId, TargetKind, TargetRoot, Universe,
    Vendor, Workspace, is_vendored, report, universes,
};

/// The census note's four structs, as its §1 names them — the fixtures declare
/// these. `Runtime` is not one of them: its two fields are the way to `App`
/// and `WindowRuntime`, and its `Deref` target is `TabState`.
const FIXTURE_STRUCTS: [&str; 4] = ["App", "WindowRuntime", "TabState", "LeafSession"];

/// The structs whose fields the census holds over `bt-app`: the note's four,
/// and the document and its view (ticket O-7; the ownership contract's §2.2
/// invariant 1), so a write into a document is a row of its own and not only
/// a lend of `TabState.preview_pool` — the view being `PreviewPane` and the two
/// contents that hold its state, a view of a pool buffer and a picture (ticket
/// O-8, invariant 2) — and a terminal pane's view, `TermView`, nested in
/// the session record (ticket O-2, the contract's M0 and M1), and the facts of a
/// pane's launch, `LaunchFacts`, nested beside it (ticket O-4a, M5). The session
/// record is `ShellSession`, the contract's M0 name, since M8's rename (ticket
/// O-5a, 2026-10-27; `LeafSession` before it): the census refuses a struct the
/// package does not declare (`CensusFailure::NoSuchStruct`), so the name came in
/// with the rename and replaced the old one, and the count stays ten. M7's
/// `AttentionAccount` is not declared: its nest, `ShellSession.attention`, is the
/// fact, as the contract's §3.3 counts it; M6's `ShellLife` (ticket O-4b) is not
/// declared either, for the same reason. M8's second half (ticket O-5b,
/// 2026-10-28, ruling E2) adds the pane, `TerminalPane`: `TabState.sessions`
/// holds panes, and the session and the view are two fields of each, so the
/// pane is declared for the map to stay a hub and the two halves to be facts —
/// eleven.
const STRUCTS: [&str; 11] = [
    "App",
    "WindowRuntime",
    "TabState",
    "TerminalPane",
    "ShellSession",
    "TermView",
    "LaunchFacts",
    "PreviewBuffer",
    "PreviewPane",
    "DocumentView",
    "PictureView",
];

/// The module of the session façade (A15, T-05-SESSION-FACADE, 2026-12-04): `ShellSession` is
/// declared there, so its fields are private to it and every write of the session's mechanics is
/// one of its methods.
const FACADE: &str = "crate::session_domain";

/// The fields M1 moved from `ShellSession` into `TermView` (the ownership
/// contract's §3.3).
const TERM_VIEW_M1: [&str; 5] = [
    "thumb_awake",
    "column_awake",
    "card_skip",
    "presented_metrics",
    "frame_image_references",
];

/// The fields M2–M4 moved from `ShellSession` into `TermView` (the ownership
/// contract's §3.3; ticket O-3).
const TERM_VIEW_M2_M4: [&str; 4] = [
    "text_scale",
    "metrics",
    "last_presented_frame",
    "projection",
];

/// The fields M5 moved from `ShellSession` into `LaunchFacts` (the ownership
/// contract's §3.3; ticket O-4a), with their one writer each.
///
/// Since A15 (T-05-SESSION-FACADE, 2026-12-04) the two writers are the session façade's own
/// births, `ShellSession::finish_birth` and `ShellSession::place_born_shell` (they were the free functions
/// `finish_leaf_birth` and `place_leaf`).
const LAUNCH_FACTS: [(&str, &str); 7] = [
    ("profile", "ShellSession::finish_birth"),
    ("paste_recipient", "ShellSession::finish_birth"),
    ("integration", "ShellSession::finish_birth"),
    ("program", "ShellSession::finish_birth"),
    ("program_kind", "ShellSession::finish_birth"),
    ("spawn_place", "ShellSession::place_born_shell"),
    ("born_named", "ShellSession::place_born_shell"),
];

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..")
}

// ── the fixtures ──────────────────────────────────────────────────────────

/// The fixture program `name`, from its crate root, with the shared files
/// beside it in scope.
fn fixture(name: &str) -> Arc<Index> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join("census");
    let universe = Universe::declare(
        format!("the census {name} fixture"),
        vec![TargetRoot {
            id: TargetId {
                package: format!("census-{name}"),
                kind: TargetKind::Library,
                name: format!("census_{name}"),
            },
            file: root.join(name).join("lib.rs"),
        }],
        vec![DiskScope::under(&root)],
        Vendor::Excluded,
    )
    .expect("the fixture is there");
    Index::shared(&universe).unwrap_or_else(|rejections| panic!("{}", report(&rejections)))
}

fn census_of(name: &str) -> FieldCensus {
    let index = fixture(name);
    let census =
        FieldCensus::take(&index, &FIXTURE_STRUCTS, &[&index]).expect("the fixture's four");
    assert!(
        census.unparsed().is_empty(),
        "every declaration of the fixture parses: {:?}",
        census.unparsed()
    );
    census
}

fn rows<'c>(census: &'c FieldCensus, fact: &str, column: Column) -> Vec<&'c SiteRow> {
    census
        .rows()
        .iter()
        .filter(|row| row.fact == fact && row.column == column)
        .collect()
}

fn functions(rows: &[&SiteRow]) -> Vec<String> {
    rows.iter().map(|row| row.function.clone()).collect()
}

/// The committed files as the fixture's own renders say them.
fn committed_as_rendered(census: &FieldCensus) -> Committed {
    Committed {
        inventory: census.render_inventory(),
        sites: census.render_sites(),
        unknowns: census.render_unknowns(),
        annotations: annotations_for(census),
    }
}

/// An annotation file covering exactly the proven multi-writer facts.
fn annotations_for(census: &FieldCensus) -> String {
    let mut text = String::from("fact\tpart\tclass\tproposed_owner\tnote\n");
    for fact in census.multi_writer_facts() {
        text.push_str(&format!("{fact}\t-\tVIEW\tfixture\t-\n"));
    }
    text
}

/// RED (census-1) — **a writer moved into a newly declared module changes the
/// module column of its rows and nothing else.**
///
/// The census note's §1 split `main.rs` by manifest topic, which is a file's
/// identity: a move that left the manifest behind moved the writer without the
/// census noticing, and a move that did not leave it made two rows look like
/// different facts. The module column is now the declaring item's module path,
/// so the gate's diff after a move is exactly the moved rows, and each of them
/// differs in that one column.
///
/// MUTATION: key a row's module on the file its item is written in
/// (`FileRecord::path`) instead of the identity's module path, and the moved
/// rows differ in the module column by a file name instead — or, for two moves
/// into one file, not at all.
#[test]
fn a_writer_moved_into_a_new_module_changes_only_the_module_column() {
    let before = census_of("rules");
    let after = census_of("moved");
    let without_module = |census: &FieldCensus| -> Vec<String> {
        census
            .rows()
            .iter()
            .map(|row| {
                format!(
                    "{}\t{}\t{}\t{}\t{}",
                    row.fact,
                    row.column.name(),
                    row.function,
                    row.kinds.join(","),
                    row.sites
                )
            })
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect()
    };
    assert_eq!(
        without_module(&before),
        without_module(&after),
        "the same rows, whatever module"
    );
    let moved = |census: &FieldCensus| -> Vec<(String, String)> {
        census
            .rows()
            .iter()
            .filter(|row| row.function == "Runtime::raise")
            .map(|row| (row.fact.clone(), row.module.clone()))
            .collect()
    };
    assert_eq!(
        moved(&before),
        [(
            "WindowRuntime.dirty_gate".to_owned(),
            "crate::writers".to_owned()
        )]
    );
    assert_eq!(
        moved(&after),
        [(
            "WindowRuntime.dirty_gate".to_owned(),
            "crate::doors".to_owned()
        )]
    );
    assert_eq!(
        before.render_inventory(),
        after.render_inventory(),
        "the inventory does not move"
    );
}

/// RED (O-2) — **a field moved into a nested struct changes only its fact key.**
///
/// The ownership contract's M1 moves five fields of `ShellSession` under
/// `ShellSession.view: TermView`, and its proof is the census: the moved
/// facts' rows, writes and reads, are the rows they had, with `Leaf.x`
/// spelled `View.x`. The field the nest adds is reached only on the way to
/// the fields under it, so it is read wherever one of them is read and is
/// written nowhere — a write or a lend under it is the inner field's, not
/// the nest's.
///
/// MUTATION: in the walk, visit the base of an attributed field with the
/// pending use instead of `Pending::Attributed`, and `Leaf.view` gains a
/// membership and an access row (it is a hub: its type is one of the facts'
/// structs) — the first assertion names them.
#[test]
fn a_field_moved_into_a_nested_struct_changes_only_its_fact_key() {
    let take = |name: &str, structs: &[&str]| {
        let index = fixture(name);
        let census = FieldCensus::take(&index, structs, &[&index]).expect("the fixture's structs");
        assert!(census.unparsed().is_empty(), "{:?}", census.unparsed());
        census
    };
    let before = take("nested_before", &["Leaf"]);
    let after = take("nested_after", &["Leaf", "View"]);
    let spelled = |rows: &[SiteRow], rename: bool| -> Vec<String> {
        let mut out: Vec<String> = rows
            .iter()
            .filter(|row| row.fact != "Leaf.view")
            .map(|row| {
                let fact = if rename {
                    row.fact
                        .replace("Leaf.clock", "View.clock")
                        .replace("Leaf.skip", "View.skip")
                } else {
                    row.fact.clone()
                };
                format!(
                    "{fact}\t{}\t{}\t{}\t{}\t{}",
                    row.column.name(),
                    row.module,
                    row.function,
                    row.kinds.join(","),
                    row.sites
                )
            })
            .collect();
        out.sort();
        out
    };
    assert!(
        after.rows().iter().all(|row| row.fact != "Leaf.view"),
        "the nest is written nowhere: {:?}",
        after
            .rows()
            .iter()
            .filter(|row| row.fact == "Leaf.view")
            .collect::<Vec<_>>()
    );
    assert_eq!(
        spelled(before.rows(), true),
        spelled(after.rows(), false),
        "the same write, access, membership and inner rows, keyed by the view"
    );
    assert_eq!(
        spelled(before.reads(), true),
        spelled(after.reads(), false),
        "the same reads, keyed by the view"
    );
    let mut nest_reads: Vec<&str> = after
        .reads()
        .iter()
        .filter(|row| row.fact == "Leaf.view")
        .map(|row| row.function.as_str())
        .collect();
    nest_reads.sort_unstable();
    assert_eq!(
        nest_reads,
        ["glance", "note"],
        "the nest is read exactly where a view field is read"
    );
    assert!(
        after
            .facts()
            .iter()
            .any(|fact| fact.fact == "Leaf.view" && fact.hub),
        "the nest is a fact of its own, and a hub"
    );
}

/// RED (census-1) — **a new writer adds one site row, and the gate names it.**
///
/// The gate is the committed file against the code. A function added in a new
/// module that writes `WindowRuntime.title` is one row the committed file does
/// not carry, and the message says which, in the words of the row.
///
/// MUTATION: have `FieldCensus::judge` compare row counts instead of rows, and
/// the added row is not named (and a moved one would pass).
#[test]
fn a_new_writer_adds_a_row_and_the_gate_names_it() {
    let before = census_of("rules");
    let after = census_of("grown");
    let differences = after.judge(&committed_as_rendered(&before));
    let added: Vec<&Difference> = differences
        .iter()
        .filter(|difference| {
            matches!(
                difference,
                Difference::NotCommitted {
                    file: CommittedFile::Sites,
                    ..
                }
            )
        })
        .collect();
    assert_eq!(added.len(), 1, "one new site row: {differences:#?}");
    let message = added[0].to_string();
    assert!(
        message
            .contains("WindowRuntime.title\twrite\tcrate::titles\tname_the_window\tcall:push_str"),
        "the message names the row: {message}"
    );
    // The title now has writers in two modules, so the gate also asks for its
    // annotation — and nothing else differs.
    assert!(
        differences.iter().all(|difference| match difference {
            Difference::NotCommitted { row, .. } | Difference::NoLongerTrue { row, .. } =>
                row.starts_with("WindowRuntime.title\t"),
            Difference::MissingAnnotation { fact } => fact == "WindowRuntime.title",
            _ => false,
        }),
        "nothing but the title's rows differ: {differences:#?}"
    );
    assert!(differences.contains(&Difference::MissingAnnotation {
        fact: "WindowRuntime.title".to_owned()
    }));
}

/// RED (census-1) — **a call is a write when its method resolves, by the
/// field's declared type, to a declaration taking `&mut self` — whatever other
/// type declares a method of that name with `&self`.**
///
/// This is the defect the Codex review found in the note's TSV: `raise_dirty_gate`
/// calls `self.window.dirty_gate.open(request)`, and the census dropped it
/// because `open` is declared with `&self` elsewhere. Here `DirtyGate::open`
/// writes and `Door::open` looks; the first is a proven write, the second is
/// nothing.
///
/// MUTATION: resolve a method by its name across every declaration (require
/// every declaration of `open` to take `&mut self`), and the gate's opener
/// disappears from the write column.
#[test]
fn a_method_shared_by_name_with_a_reading_type_is_proven_by_the_declared_type() {
    let census = census_of("rules");
    let writes = rows(&census, "WindowRuntime.dirty_gate", Column::Write);
    assert_eq!(functions(&writes), ["Runtime::alias", "Runtime::raise"]);
    assert!(
        writes.iter().all(|row| row.kinds == ["call:open"]),
        "{writes:#?}"
    );
    assert!(
        census.rows().iter().all(|row| row.function != "knock"),
        "`Door::open` reads: {:#?}",
        census.rows()
    );
}

/// RED (census-1) — **`get_mut` alone is mutable access, not a write.**
///
/// The note's "148 other than lending" counted `get_mut`, `iter_mut`,
/// `values_mut` and `as_mut` as mutating calls. They grant access and prove
/// nothing; the access column records them and the write column does not.
///
/// MUTATION: class `get_mut` on the fixed list as `Class::Write`, and `peek`
/// becomes a membership change of `WindowRuntime.tabs`.
#[test]
fn get_mut_alone_is_access_and_not_a_write() {
    let census = census_of("rules");
    let peeks: Vec<&SiteRow> = census
        .rows()
        .iter()
        .filter(|row| row.function == "peek")
        .collect();
    assert_eq!(peeks.len(), 1, "{peeks:#?}");
    assert_eq!(peeks[0].fact, "WindowRuntime.tabs");
    assert_eq!(peeks[0].column, Column::Access);
    assert_eq!(peeks[0].kinds, ["call:get_mut"]);
}

/// RED (census-1) — **each receiver shape is resolved or listed unknown, and
/// none is guessed.**
///
/// An explicit receiver (a typed parameter), a local alias, an indexed
/// element, a same-named field on another struct, a `Deref` field — each is
/// resolved by a stated rule. A receiver no rule reaches (a closure parameter
/// behind a `map` the rules cannot type) is an unknown row with its item and
/// reason, and the field it spells is `incomplete`.
///
/// MUTATION: attribute an unresolved `.title` to the one struct that declares
/// a field of that name (the note's §1 fallback), and the unknown row becomes
/// a write of `WindowRuntime.title` by `untyped`.
#[test]
fn each_receiver_shape_is_resolved_or_listed_unknown() {
    let census = census_of("rules");
    // An explicit receiver.
    assert_eq!(
        functions(&rows(&census, "WindowRuntime.title", Column::Write)),
        ["retitle"]
    );
    // A local alias: the lend where it is taken, the write where it is used.
    assert!(
        functions(&rows(&census, "WindowRuntime.dirty_gate", Column::Access))
            .contains(&"Runtime::alias".to_owned())
    );
    // An indexed element: the element's field is written; the list is reached.
    let pinned = functions(&rows(&census, "TabState.pinned", Column::Write));
    assert!(pinned.contains(&"pin_first".to_owned()), "{pinned:?}");
    let reached: Vec<&SiteRow> = rows(&census, "WindowRuntime.tabs", Column::Access)
        .into_iter()
        .filter(|row| row.function == "pin_first")
        .collect();
    assert_eq!(reached.len(), 1);
    assert_eq!(reached[0].kinds, ["index"]);
    // A same-named field on another struct: not a fact, and not unknown.
    assert!(
        census
            .rows()
            .iter()
            .chain(std::iter::empty())
            .all(|row| row.function != "file")
    );
    assert!(census.unknowns().iter().all(|row| row.function != "file"));
    // A `Deref` field.
    assert!(pinned.contains(&"Runtime::pin".to_owned()), "{pinned:?}");
    // A hub's membership and inner mutability, in their own columns.
    assert_eq!(
        functions(&rows(&census, "WindowRuntime.tabs", Column::Membership)),
        ["adopt"]
    );
    assert_eq!(
        functions(&rows(&census, "App.minimized", Column::Inner)),
        ["minimize"]
    );
    // The receiver no rule reaches.
    let unknown: Vec<_> = census
        .unknowns()
        .iter()
        .map(|row| (row.site.as_str(), row.function.as_str()))
        .collect();
    assert_eq!(
        unknown,
        [("?.title", "untyped")],
        "{:#?}",
        census.unknowns()
    );
    assert!(
        census.unknowns()[0].reason.contains("does not resolve"),
        "{:#?}",
        census.unknowns()
    );
    let title = census
        .facts()
        .iter()
        .find(|fact| fact.fact == "WindowRuntime.title")
        .expect("a fact");
    assert!(
        !title.complete(),
        "a field an unknown site spells is incomplete"
    );
}

/// RED (T-CALL-GRAPH-TYPES-QUESTION-MARK-BINDINGS, plan row 101, ruling R3) — **the census reads
/// `?` and `Ok`/`Err` by what a type resolves to, never by the bare name `Result`**: the standard
/// `Result`'s `Ok` and a `?` on `std::io::Result` (an alias on the table) give the window,
/// so their title writes are rows; a workspace enum called `Result` is that enum — its `Ok`
/// holds a number (no write: `title` on a number is an unknown site), its `Err` the window (a
/// write) — and a `?` on it is no standard `?`, so the field it spells is an unknown site, never
/// attributed.
///
/// RED before: the bare name `Result` made the workspace enum's `Ok` the window (a write by
/// `named_ok`) and its `?` the window too (a write by `named_try`).
/// MUTATION: in `Walk::variant_fields`, match the standard enums by `named.name` again —
/// `named_ok` writes the title.
#[test]
fn the_standard_result_is_read_by_what_the_type_resolves_to() {
    let census = census_of("named_result");
    let mut writers = functions(&rows(&census, "WindowRuntime.title", Column::Write));
    writers.sort();
    // `retitle` is the shared fixture's own writer.
    assert_eq!(
        writers,
        ["named_err", "retitle", "spelled_try", "standard_ok"]
    );
    let unknown: Vec<(&str, &str)> = census
        .unknowns()
        .iter()
        .map(|row| (row.site.as_str(), row.function.as_str()))
        .collect();
    assert_eq!(
        unknown,
        // `untyped` is the shared fixture's own; `named_ok` spells `title` on a number.
        [
            ("?.title", "named_ok"),
            ("?.title", "named_try"),
            ("?.title", "untyped")
        ],
        "{:#?}",
        census.unknowns()
    );
}

/// RED (plan row 101, ruling R3; the review's F4) — **a foreign `Result` is a `Result`
/// to the census only on the alias table**: in a package that declares no `Result`, a `?` on
/// `anyhow::Result` gives the window (a write), and a `?` on `syn::Result`, off the table, gives
/// nothing the rules type (an unknown site, never attributed) — nor does a `?` after a standard
/// method's name on it (`result.map_err(|e| e)?`: `syn::Result`'s `map_err` is not on the lists).
///
/// RED on `d6b278013` (the review's re-check, F5): the method dispatch took `syn::Result` for the
/// standard `Result` by its kind, so `map_err` answered the lists' `Result<T, _>` and
/// `off_table_map_err` wrote the title.
/// RED before R3: the bare name `Result` made `syn::Result`'s `?` the window (a write by
/// `off_table_try`); and RED on R3's first commit (`51dedbaeb`), which still took a path with a
/// module the census places in no crate it knows (`syn` is no dependency here) for the standard
/// `Result` by its kind — the kind `Resolver::kind` gives it by its last segment.
/// MUTATIONS: in `Resolver::result_alias`, accept any spelled path whose last segment is a row's —
/// `off_table_try` writes the title; in `Resolver::standard_enum`, read the kind alone — it does;
/// drop the method dispatch's spelling arm — `off_table_map_err` does.
#[test]
fn a_foreign_result_off_the_table_is_not_a_result_to_the_census() {
    let census = census_of("foreign_result");
    let mut writers = functions(&rows(&census, "WindowRuntime.title", Column::Write));
    writers.sort();
    // `retitle` is the shared fixture's own writer.
    assert_eq!(writers, ["on_table_try", "retitle"]);
    let unknown: Vec<(&str, &str)> = census
        .unknowns()
        .iter()
        .map(|row| (row.site.as_str(), row.function.as_str()))
        .collect();
    assert_eq!(
        unknown,
        // `untyped` is the shared fixture's own.
        [
            ("?.title", "off_table_map_err"),
            ("?.title", "off_table_try"),
            ("?.title", "untyped")
        ],
        "{:#?}",
        census.unknowns()
    );
}

/// RED (plan row 115) — **a one-segment call of a name bound in an enclosing scope is a binding
/// called, never the package's function of that name**: a parameter (`impl Fn*`, `dyn Fn*`, a
/// generic bounded `Fn*` inline or by `where`), a `let` of a closure, a closure's parameter, a
/// tuple's and an `if let`'s name, and a name in a pattern a macro writes are each called as
/// `grab(1)`, and each `.title` written through them is an unknown site; with nothing bound
/// (`plain`), after the binding's scope ended (a block's in `scope_ended`, an `if let`'s in its
/// `else` and after it in `if_let_after`, a closure parameter's after the closure in
/// `closure_after`), and in a nested function, which sees none of the outer one's bindings
/// (`outer`'s `inner`), `grab` is the package's function, which returns the window, so the write
/// is the window's title.
///
/// RED on `6d012c2c2` (main `1df251db3` plus row 110): `Walk::callee` sent every one-segment call
/// to the package's functions by name, so all eleven binding calls wrote the window's title.
/// MUTATIONS: drop the `lookup` arm in `Walk::callee` — the eleven write the title; leave
/// `Pat::Macro` unread in `Walk::bind` — `macro_pattern` does; search only the function's
/// parameter scope — the `let`, closure-parameter, pattern and macro-pattern bindings do; keep a
/// block's bindings after it ends (no pop in `Walk::block`) — `scope_ended`'s last write is an
/// unknown site; keep the outer function's scopes in a nested item — `outer`'s `inner` write is.
#[test]
fn a_call_through_a_local_binding_is_not_typed_as_the_package_function() {
    let census = census_of("local_bindings");
    let mut writers = functions(&rows(&census, "WindowRuntime.title", Column::Write));
    writers.sort();
    // `retitle` is the shared fixture's own writer.
    assert_eq!(
        writers,
        [
            "closure_after",
            "if_let_after",
            "outer",
            "plain",
            "retitle",
            "scope_ended"
        ]
    );
    // Each binding call is refused by kind, and the write through it is an unknown site.
    let mut called: Vec<&str> = census
        .unknowns()
        .iter()
        .filter(|row| row.reason.contains("`grab`, a binding called"))
        .map(|row| {
            assert_eq!(row.site, "?.title", "{row:#?}");
            row.function.as_str()
        })
        .collect();
    called.sort();
    assert_eq!(
        called,
        [
            "closure_param",
            "dyn_param",
            "generic_param",
            "if_let_binding",
            "impl_param",
            "let_closure",
            "macro_pattern",
            "outer",
            "scope_ended",
            "tuple_binding",
            "where_param",
        ],
        "{:#?}",
        census.unknowns()
    );
    // Nothing else is unknown but the shared fixture's own `untyped`.
    assert_eq!(
        census.unknowns().len(),
        called.len() + 1,
        "{:#?}",
        census.unknowns()
    );
}

/// The free-function-reach fixture (plan row 126): the subject (`free_function_reach/app/`, with
/// the shared files beside it in scope) and two more workspace crates — `…/other/`
/// (`census_reach_other`) and `…/deep/` (`census_reach_deep`), which `other` re-exports by a glob
/// — each its own universe, the census taken over all three as the real tree's is over the
/// workspace.
fn free_function_reach_census() -> FieldCensus {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join("census");
    let package = |folder: &str, scope: &Path, package: &str, name: &str| {
        let universe = Universe::declare(
            format!("the free-function-reach fixture's {folder}"),
            vec![TargetRoot {
                id: TargetId {
                    package: package.to_owned(),
                    kind: TargetKind::Library,
                    name: name.to_owned(),
                },
                file: root.join("free_function_reach").join(folder).join("lib.rs"),
            }],
            vec![DiskScope::under(scope)],
            Vendor::Excluded,
        )
        .expect("the fixture is there");
        Index::shared(&universe).unwrap_or_else(|rejections| panic!("{}", report(&rejections)))
    };
    let app = package("app", &root, "census-reach", "census_reach");
    let other = package(
        "other",
        &root.join("free_function_reach").join("other"),
        "census-reach-other",
        "census_reach_other",
    );
    let deep = package(
        "deep",
        &root.join("free_function_reach").join("deep"),
        "census-reach-deep",
        "census_reach_deep",
    );
    let census = FieldCensus::take(&app, &FIXTURE_STRUCTS, &[&app, &other, &deep])
        .expect("the fixture's four");
    assert!(
        census.unparsed().is_empty(),
        "every declaration of the fixture parses: {:?}",
        census.unparsed()
    );
    census
}

/// RED (plan row 126) — **a one-segment call `f(..)` is typed only from the declarations its
/// module reaches**: the module's own product items (a test-only one skipped), its product `use`
/// items (a rename, the package's re-export, `self::` and `super::` paths), its globs (one through
/// a module re-exported under another name), and across a
/// `use` or a glob into another workspace crate to that crate's declaration (through its
/// re-exports, two crates deep). Each GREEN call reaches the package's `windows::grab` or
/// `windows::pick` (two `cfg` variants of one item), or `shadowed::config` — a function named like
/// the module its own module imports, beside the root's decoy `fn config` that returns another
/// crate's struct — which return the window, so the write is the window's
/// title. Each RED call is named like a test helper that returns the window, or like the package's
/// `grab`; none of them reaches it:
/// - through another crate's `use` (`fetch`, a re-export there), its re-export of a function
///   named like the module it comes from (`solve`: the module is looked up before the `use`
///   name), a path through a module the crate root brings in from that crate
///   (`crate::attention::kind_mode`), its glob (`spread`) and its glob re-export of a third
///   crate's module (`admitted`), it is that crate's function, which returns that crate's own
///   struct: typed, so neither a write nor an unknown site;
/// - a name only a test helper elsewhere declares (`helper`), one brought in only by a test
///   build's `use` (`probe`), one the module declares only for a test build
///   (`only_in_tests`), a `use` into the standard library (`take`), a `fn` written in the body
///   (`lend`), a `use` written in the body (`grab`), a `pub use` cycle (`spin`), `super` past the
///   crate root (`lost`), a first segment the rules cannot place (`thing`) and a name only a
///   local enum's glob could have brought (`missing`) are refused, and the write through each is
///   an unknown site naming why.
///
/// RED on `9ac40b223` (main): `Walk::free_function` looked the bare name up over every package's
/// declarations, test items included, keeping the subject's own when it had any. The writers were
/// the seven GREEN-or-shared ones less `through_a_reexport` and `through_a_rename` (no function is
/// declared under the name `fetch_window` or `window_of`, so both were unknown), plus nine wrong
/// ones: `a_test_helper_elsewhere`, `a_test_only_declaration_here`, `a_test_only_use`,
/// `a_use_of_the_body`, `through_a_foreign_glob`, `through_a_foreign_use`,
/// `through_a_reexport_named_like_its_module`, `through_an_aliased_module` and
/// `through_the_standard_library`, each typed from the test helper of its name or from the
/// package's `grab`; `lend` was typed from the other crate's function.
///
/// RED on `a7622878a` (the review's HOLD, fold F1–F4):
/// `through_a_function_named_like_an_imported_module` was refused as not reached (the last
/// segment was replaced through `shadowed`'s `use crate::config`),
/// `a_test_only_declaration_beside_a_product_use` was refused as test-only, and every path the
/// rules could not place — the cycle, `super` past the root, the unknown first segment, the
/// enum's glob — was "a path into a crate the census does not read".
///
/// RED on `00acd5535` (the fold; the re-check's R1): `through_a_glob_of_a_renamed_module` was
/// refused as not reached — the glob's last segment, `wins`, a module `hub` re-exports, was left
/// unsettled like a value name.
///
/// MUTATIONS (each observed red on the fold, then reverted): look a `use` name up before a child
/// module in `Follow::placed` — `solve` loops and is refused at the step limit; drop
/// `Follow::settled` — `kind_mode` is refused as not reached; settle a value path's last segment
/// too — `config` is typed from the root's decoy `fn config`, neither a write nor an unknown;
/// settle no glob's last segment — `through_a_glob_of_a_renamed_module` is not reached; type the
/// call by `Uses::Every` — `probe` and `only_in_tests` write the window's title; let a test-only
/// declaration answer under `Uses::Product` — `only_in_tests` writes it; stop at a test-only
/// declaration — `now` is refused; drop the type check in `Follow::placed` — `missing` is refused
/// as a first segment the rules cannot place; drop the `block_item` check in `Walk::callee` —
/// `lend` and the body's `grab` are refused as not reached, never naming the body's `fn` or `use`.
#[test]
fn a_free_function_is_typed_from_what_its_module_reaches() {
    let census = free_function_reach_census();
    let mut writers = functions(&rows(&census, "WindowRuntime.title", Column::Write));
    writers.sort();
    // `retitle` is the shared fixture's own writer.
    assert_eq!(
        writers,
        [
            "a_test_only_declaration_beside_a_product_use",
            "here",
            "retitle",
            "through_a_function_named_like_an_imported_module",
            "through_a_glob",
            "through_a_glob_of_a_renamed_module",
            "through_a_reexport",
            "through_a_rename",
            "through_a_use",
            "through_cfg_variants",
            "through_self",
            "through_super",
        ],
        "{:#?}",
        census.rows()
    );
    let unresolved = "assign through a receiver that does not resolve: ";
    let mut unknown: Vec<(String, String)> = census
        .unknowns()
        .iter()
        .map(|row| {
            let reason = row.reason.strip_prefix(unresolved).unwrap_or(&row.reason);
            (row.function.clone(), reason.to_owned())
        })
        .collect();
    unknown.sort_unstable();
    let expected: Vec<(String, String)> = [
        (
            "a_function_of_the_body",
            "`lend`, a `fn` written in the body: the census reads no declaration of it",
        ),
        (
            "a_test_helper_elsewhere",
            "`helper` is not a function the module's items and `use` items reach",
        ),
        (
            "a_test_only_declaration_here",
            "`only_in_tests` is declared only for a test build where the module reaches it",
        ),
        (
            "a_test_only_use",
            "`probe` is not a function the module's items and `use` items reach",
        ),
        (
            "a_type_glob_brings_no_function",
            "`missing` is not a function the module's items and `use` items reach",
        ),
        (
            "a_use_cycle",
            "`spin` comes through a chain of `use` items longer than the rules follow (8 steps; a \
             cycle never ends)",
        ),
        (
            "a_use_of_the_body",
            "`grab`, brought in by a `use` written in the body: the census reads no `use` of a body",
        ),
        (
            "an_unknown_first_segment",
            "`thing` comes through `outside_the_workspace::thing`, whose first segment \
             `outside_the_workspace` is no module, type or workspace crate the rules place: a \
             crate outside the workspace, or a module a macro writes",
        ),
        (
            "past_the_root",
            "`lost` comes through `super::super::lost`, whose `super` goes past the crate root",
        ),
        (
            "through_the_standard_library",
            "`take` comes through `std::mem::take`, a path into a crate the census does not read",
        ),
        // The shared fixture's own.
        (
            "untyped",
            "call `clear` through a receiver that does not resolve: what `map` returns",
        ),
    ]
    .iter()
    .map(|(function, reason)| ((*function).to_owned(), (*reason).to_owned()))
    .collect();
    assert_eq!(unknown, expected, "{:#?}", census.unknowns());
}

/// RED (census-1) — **`Runtime.{app, window}` are the runtime's own fields,
/// looked up before its `Deref` to `TabState`.**
///
/// `TabState` in the fixture declares a field called `window`, as a tab might.
/// `self.window.hover` inside `impl Runtime` is the window's hover and nothing
/// of the tab's; `self.pinned` is the tab's, because `Runtime` declares no
/// `pinned`.
///
/// MUTATION: in `Resolver::field`, try the `Deref` target before the type's
/// own fields, and `self.window` becomes the tab's `u32`, so `hover` is an
/// unknown site instead of a write of `WindowRuntime.hover`.
#[test]
fn runtime_app_and_window_are_resolved_before_the_deref_to_tab_state() {
    let census = census_of("rules");
    assert_eq!(
        functions(&rows(&census, "WindowRuntime.hover", Column::Write)),
        ["Runtime::hover"]
    );
    assert!(
        census
            .rows()
            .iter()
            .all(|row| row.fact != "TabState.window"),
        "{:#?}",
        census.rows()
    );
    assert!(
        census
            .unknowns()
            .iter()
            .all(|row| row.function != "Runtime::hover")
    );
}

/// RED (census-1) — **the gate refuses an unknown the committed list does not
/// carry, and lets the list shrink.**
///
/// Unknowns are output, not dropped, and like `docs/plans/MIGRATION-DEBT.tsv`
/// the list moves one way: a committed row the code no longer produces is
/// allowed (it is removed by the copier), and a row the code produces that the
/// committed list does not carry is refused, by name.
///
/// MUTATION: have `FieldCensus::judge` skip the unknown list, and the grown
/// set passes.
#[test]
fn the_gate_refuses_a_grown_unknown_set_and_lets_it_shrink() {
    let census = census_of("rules");
    let mut committed = committed_as_rendered(&census);
    assert!(
        census.judge(&committed).is_empty(),
        "{:#?}",
        census.judge(&committed)
    );

    committed.unknowns = "site\tmodule\tfunction\treason\tsites\n".to_owned();
    let differences = census.judge(&committed);
    assert_eq!(differences.len(), 1, "{differences:#?}");
    let message = differences[0].to_string();
    assert!(
        message.contains("the unknown list grew: ?.title in crate::others::untyped"),
        "{message}"
    );
    assert_eq!(
        census.render_unknowns_if_not_grown(&committed.unknowns),
        None,
        "a grown list is not copied"
    );

    committed.unknowns = format!(
        "{}?.gone\tcrate::others\tretired\ta resolved site\t3\n",
        census.render_unknowns()
    );
    assert!(census.judge(&committed).is_empty(), "a shrunk list passes");
    assert!(
        census
            .render_unknowns_if_not_grown(&committed.unknowns)
            .is_some()
    );
}

/// RED (census-1) — **every proven multi-writer fact has an annotation row,
/// and no annotation row is stale.**
///
/// The class and proposed-owner columns are hand-edited judgements the code
/// cannot regenerate (revision (b)2 §7), so the gate asks only two things of
/// them: that the facts the query proves are written from more than one module
/// are all annotated, and that nothing else is.
///
/// MUTATION: drop the coverage loop from `FieldCensus::judge`, and `App.gpu`
/// — written in `crate::gate` and `crate::others` — passes unannotated.
#[test]
fn the_gate_refuses_a_missing_annotation_and_a_stale_one() {
    let census = census_of("rules");
    assert_eq!(
        census.multi_writer_facts().into_iter().collect::<Vec<_>>(),
        ["App.gpu", "WindowRuntime.dirty_gate"]
    );
    let mut committed = committed_as_rendered(&census);
    committed.annotations = "fact\tpart\tclass\tproposed_owner\tnote\nWindowRuntime.dirty_gate\tthe pending request\tDUR\tgate\t-\nApp.notes\t-\tVIEW\tnotes\t-\n".to_owned();
    let messages: Vec<String> = census
        .judge(&committed)
        .iter()
        .map(ToString::to_string)
        .collect();
    assert_eq!(
        messages,
        [
            "the annotation row for App.notes is stale: it is not a proven multi-writer fact",
            "App.gpu has proven writers in more than one module and no annotation row",
        ]
    );
}

// ── bt-app ────────────────────────────────────────────────────────────────

/// The universe the rules stand on: every workspace member but this crate,
/// each package's own sources, vendored ones included as what they are.
fn declarations() -> Vec<Arc<Index>> {
    let workspace = Workspace::read(&workspace_root()).expect("this workspace");
    workspace
        .packages()
        .iter()
        .filter(|package| package.name() != "bt-source")
        .map(|package| {
            let vendor = if is_vendored(package.directory()) {
                Vendor::Included
            } else {
                Vendor::Excluded
            };
            let universe = universes::crate_sources(package, vendor)
                .unwrap_or_else(|rejections| panic!("{}", report(&rejections)));
            Index::shared(&universe).unwrap_or_else(|rejections| panic!("{}", report(&rejections)))
        })
        .collect()
}

fn the_census() -> &'static FieldCensus {
    static CENSUS: OnceLock<FieldCensus> = OnceLock::new();
    CENSUS.get_or_init(|| {
        let held = declarations();
        let indexes: Vec<&Index> = held.iter().map(|index| &**index).collect();
        FieldCensus::take(Index::of_package("bt-app"), &STRUCTS, &indexes)
            .unwrap_or_else(|failure| panic!("{failure}"))
    })
}

/// The two committed judgements, with query-only renderings filled from this
/// run so ordinary writer movement is report data, not a gate.
fn committed_census(census: &FieldCensus) -> Committed {
    let design = workspace_root().join("docs").join("plans").join("design");
    let text = |name: &str| {
        std::fs::read_to_string(design.join(format!("ownership-census-{name}.tsv")))
            .unwrap_or_default()
    };
    Committed {
        inventory: census.render_inventory(),
        sites: census.render_sites(),
        unknowns: text("unknowns"),
        annotations: text("annotations"),
    }
}

/// The annotation file's shape: census-1's header, and five columns a row with
/// something in the owner column. Whether a proposal is confirmed is not this
/// test's to say — the owner rules on it — and a row *added* against the merge
/// base that names no owner or says "proposed" is refused by
/// `scripts/ci/check-census-unknowns.ps1`, which is the half that can see the
/// merge base.
fn annotation_rows_are_well_formed(text: &str) -> Result<(), String> {
    let mut rows = text
        .lines()
        .map(|line| line.trim_end_matches('\r'))
        .filter(|line| !line.is_empty() && !line.starts_with('#'));
    let header = rows.next().unwrap_or_default();
    if header != "fact\tpart\tclass\tproposed_owner\tnote" {
        return Err(format!(
            "the annotation header is not census-1's: {header:?}"
        ));
    }
    for row in rows {
        let columns: Vec<&str> = row.split('\t').collect();
        if columns.len() != 5 || columns[3].trim().is_empty() {
            return Err(format!(
                "an annotation row is not five columns with an owner column: {row}"
            ));
        }
    }
    Ok(())
}

/// Leave the renderings where the copier looks for them.
fn leave_renderings(census: &FieldCensus, committed: &Committed) {
    let out = workspace_root().join("target").join("ownership-census");
    std::fs::create_dir_all(&out).expect("target is writable");
    let unknowns = out.join("ownership-census-unknowns.tsv");
    let _ = std::fs::remove_file(&unknowns);
    std::fs::write(
        out.join("ownership-census-inventory.tsv"),
        census.render_inventory(),
    )
    .expect("written");
    std::fs::write(
        out.join("ownership-census-sites.tsv"),
        census.render_sites(),
    )
    .expect("written");
    let grown_or_first = if committed.unknowns.is_empty() {
        Some(census.render_unknowns())
    } else {
        census.render_unknowns_if_not_grown(&committed.unknowns)
    };
    if let Some(text) = grown_or_first {
        std::fs::write(unknowns, text).expect("written");
    }
}

/// RED (T-GATES-047) — **the census gates judgements, not snapshots**: the
/// unknowns may shrink but not grow, every proven multi-writer fact has an
/// annotation row, and no row names a fact that is not one. Inventory and site
/// rows are query output under `target/ownership-census/`.
///
/// A moved or added resolved writer changes the report and needs no committed
/// edit. A new multi-writer fact or a new unknown still needs a judgement.
///
/// MUTATION: delete the annotation row of one proven multi-writer fact
/// (`App.quit`) and this names it as missing.
#[test]
fn the_committed_census_has_annotations_and_no_new_unknowns() {
    let census = the_census();
    let committed = committed_census(census);
    leave_renderings(census, &committed);
    assert!(
        census.unparsed().is_empty(),
        "every declaration parses: {:#?}",
        census.unparsed()
    );
    annotation_rows_are_well_formed(&committed.annotations)
        .unwrap_or_else(|failure| panic!("{failure}"));
    let differences = census.judge(&committed);
    assert!(
        differences.is_empty(),
        "{} ownership judgement difference(s): resolve a new unknown, or add/remove the \
         annotation row of the multi-writer fact it names (a new row names its owner):\n{}",
        differences.len(),
        differences
            .iter()
            .map(|difference| format!("  {difference}"))
            .collect::<Vec<_>>()
            .join("\n")
    );
}

/// RED (census-1) — **every field of the census's structs has an inventory row**,
/// counted apart from the query by the index's own field identities.
///
/// The census note's figure was 436 at `f7826bd4`. The number is not pinned
/// here, because a field added or removed is a row of the committed inventory
/// already; what is pinned is that the query's facts are exactly the fields
/// the index says the structs declare, so no field is left out of the gate.
///
/// MUTATION: skip a struct's `cfg`-gated fields when the query reads the
/// declarations, and the two lists differ by those fields.
#[test]
fn every_field_of_the_declared_structs_has_an_inventory_row() {
    let census = the_census();
    let index = Index::of_package("bt-app");
    let mut declared: Vec<String> = index
        .items()
        .iter()
        .filter(|item| item.kind() == ItemKind::Field)
        .filter(|item| {
            item.type_owner()
                .is_some_and(|owner| STRUCTS.contains(&owner))
        })
        .map(|item| format!("{}.{}", item.type_owner().unwrap_or_default(), item.name()))
        .collect();
    declared.sort();
    declared.dedup();
    let mut facts: Vec<String> = census
        .facts()
        .iter()
        .map(|fact| fact.fact.clone())
        .collect();
    facts.sort();
    assert_eq!(facts, declared);
}

/// RED (O-2, O-3, O-5b) — **the nine view fields M1–M4 moved are `TermView`'s, nested
/// in the pane beside the session record, and their writers are the ones they had.**
///
/// The ownership contract's M1 (§3.3) moves `thumb_awake`, `column_awake`, `card_skip`,
/// `presented_metrics` and `frame_image_references` under `ShellSession.view: TermView`, and M2–M4
/// move `text_scale`, `metrics`, `last_presented_frame` and `projection` after them; no writer
/// changes module (§3.4: the rows' functions stay equal, only the fact column moves). So each is a
/// fact of `TermView` and none of `ShellSession`; the nest (`ShellSession.view` until O-5b,
/// `TerminalPane.view` since) is the one field whose type is `TermView`, and it is written nowhere after construction (two destructures lend
/// it, to reach the projection); and each moved field's proven writes and lends are exactly the
/// items that wrote and lent it on the leaf, by item and whatever module K2 puts the item in. Its
/// reads are not pinned: they move with K2's batches and are held by the runtime dependency map's
/// guard.
///
/// The writer table below is the writers as of M4 (2026-10-27). One row changed
/// function in O-3, as the contract's M3 asks: the presented pair is written by
/// the view's own `TermView::commit_presented` (in `runtime::frame`, the module
/// `Runtime::redraw` wrote it from), which `redraw` calls.
///
/// Since O-5b (M8's second half, 2026-10-28, rulings E2 and E14) the nest is
/// `TerminalPane.view`, the session record's sibling under `TabState.sessions`,
/// and is lent by the same two destructures. `card_skip` has one door, the
/// pane's `TerminalPane::aim_card_skip`, which lends it to
/// `focus_thumb::aim_card_skip`; `aim_card_window` calls the door and lends
/// nothing (E14).
///
/// MUTATION: leave `card_skip` or `projection` on `ShellSession`, and the first
/// assertion names it; drop `wake_terminal_column`'s write, write `leaf.view`
/// whole, write `leaf.view.last_presented_frame` in `redraw` beside the commit,
/// give `runtime::clipboard` a write of `projection` (pass the view to
/// `paste_spelled`), or lend `&mut leaf.view.card_skip` from `aim_card_window`
/// again (observed red at O-5b), and the writer sets differ.
#[test]
fn the_view_fields_are_term_views() {
    let census = the_census();
    let facts: std::collections::BTreeSet<&str> = census
        .facts()
        .iter()
        .map(|fact| fact.fact.as_str())
        .collect();
    for field in TERM_VIEW_M1.iter().chain(TERM_VIEW_M2_M4.iter()) {
        assert!(
            facts.contains(format!("TermView.{field}").as_str())
                && !facts.contains(format!("ShellSession.{field}").as_str()),
            "`{field}` is `TermView`'s and not `ShellSession`'s"
        );
    }
    let nests: Vec<&str> = census
        .facts()
        .iter()
        .filter(|fact| fact.fact.starts_with("TerminalPane.") && fact.declared.contains("TermView"))
        .map(|fact| fact.fact.as_str())
        .collect();
    assert_eq!(nests, ["TerminalPane.view"], "one nest");
    let writers = |fact: &str| -> Vec<(&'static str, String)> {
        let mut out: Vec<(&'static str, String)> = census
            .rows()
            .iter()
            .filter(|row| row.fact == fact)
            .map(|row| (row.column.name(), row.function.clone()))
            .collect();
        out.sort();
        out
    };
    let expected = |pairs: &[(&'static str, &str)]| -> Vec<(&'static str, String)> {
        pairs
            .iter()
            .map(|(column, function)| (*column, (*function).to_owned()))
            .collect()
    };
    // The nest is written nowhere after construction. It is lent only where a
    // destructure of the leaf takes the projection through it
    // (`view: TermView { projection, .. }`): the census counts every step of a
    // struct pattern, so those two lend the nest as well as `TermView.projection`.
    assert_eq!(
        writers("TerminalPane.view"),
        expected(&[
            ("access", "Runtime::insert_path_into_terminal"),
            ("access", "Runtime::send_paste"),
        ]),
        "the nest"
    );
    assert_eq!(
        writers("TermView.thumb_awake"),
        expected(&[("write", "Runtime::wake_terminal_thumb")])
    );
    assert_eq!(
        writers("TermView.column_awake"),
        expected(&[("write", "Runtime::wake_terminal_column")])
    );
    assert_eq!(
        writers("TermView.card_skip"),
        expected(&[("access", "TerminalPane::aim_card_skip")])
    );
    assert_eq!(
        writers("TermView.presented_metrics"),
        expected(&[("write", "TermView::commit_presented")])
    );
    assert_eq!(
        writers("TermView.last_presented_frame"),
        expected(&[("write", "TermView::commit_presented")])
    );
    assert_eq!(
        writers("TermView.text_scale"),
        expected(&[("write", "step_leaf_text_scale")])
    );
    assert_eq!(
        writers("TermView.metrics"),
        expected(&[("write", "apply_leaf_metrics")])
    );
    assert_eq!(
        writers("TermView.projection"),
        expected(&[
            ("access", "Runtime::apply_clipboard_write_effect"),
            ("access", "Runtime::insert_path_into_terminal"),
            ("access", "Runtime::publish_frame_inner"),
            ("access", "Runtime::redraw"),
            ("access", "Runtime::send_paste"),
            ("access", "apply_leaf_metrics"),
            ("write", "Runtime::clear_search_highlights"),
            ("write", "Runtime::install_search_highlights"),
            ("write", "Runtime::jump_to_command_mark"),
            ("write", "Runtime::keyboard_input"),
            ("write", "Runtime::return_to_live_for_input"),
            ("write", "Runtime::reveal_current_search_hit"),
            ("write", "Runtime::scroll_seat_by_columns"),
            ("write", "Runtime::scroll_seat_to_column"),
            ("write", "Runtime::scroll_seat_to_subpixels"),
            ("write", "Runtime::scroll_view"),
            ("write", "Runtime::scroll_view_exact_in"),
            ("write", "TabState::clear_leaf_selection"),
            ("write", "finish_leaf_birth"),
        ])
    );
    assert_eq!(
        writers("TermView.frame_image_references"),
        expected(&[
            ("write", "Runtime::publish_frame_inner"),
            ("write", "Runtime::rescan_pane_references"),
        ])
    );
}

/// RED (O-4a) — **the seven launch facts M5 moved are `LaunchFacts`', nested in
/// `ShellSession` with its lifetime, and each is written by the one item that
/// wrote it on the leaf.**
///
/// The ownership contract's M5 (§3.3) moves `profile`, `paste_recipient`,
/// `integration`, `program`, `program_kind`, `spawn_place` and `born_named`
/// under `ShellSession.launch: LaunchFacts`. Each is a fact the shell's start
/// alone knew: `finish_leaf_birth` writes the first five where the shell lands
/// and `place_leaf` the place and whether it was named, and nothing writes or
/// lends any of them after. So each is a fact of `LaunchFacts` and none of
/// `ShellSession`; `ShellSession.launch` is the one field of the leaf whose type
/// is `LaunchFacts`, and it is written and lent nowhere after construction.
/// Reads are not pinned (they move with K2's batches and are held by the
/// runtime dependency map's guard).
///
/// MUTATION: leave `born_named` on `ShellSession`, and the first assertion names
/// it; drop `place_leaf`'s write of `spawn_place`, write `leaf.launch` whole, or
/// write `leaf.launch.profile` from `restart_shell`, and the writer sets differ.
#[test]
fn the_launch_facts_are_launch_facts() {
    let census = the_census();
    let facts: BTreeSet<&str> = census
        .facts()
        .iter()
        .map(|fact| fact.fact.as_str())
        .collect();
    for (field, _) in LAUNCH_FACTS {
        assert!(
            facts.contains(format!("LaunchFacts.{field}").as_str())
                && !facts.contains(format!("ShellSession.{field}").as_str()),
            "`{field}` is `LaunchFacts`' and not `ShellSession`'s"
        );
    }
    let nests: Vec<&str> = census
        .facts()
        .iter()
        .filter(|fact| {
            fact.fact.starts_with("ShellSession.") && fact.declared.contains("LaunchFacts")
        })
        .map(|fact| fact.fact.as_str())
        .collect();
    assert_eq!(nests, ["ShellSession.launch"], "one nest");
    let writers = |fact: &str| -> Vec<(&'static str, String)> {
        let mut out: Vec<(&'static str, String)> = census
            .rows()
            .iter()
            .filter(|row| row.fact == fact)
            .map(|row| (row.column.name(), row.function.clone()))
            .collect();
        out.sort();
        out
    };
    assert_eq!(writers("ShellSession.launch"), [], "the nest");
    for (field, writer) in LAUNCH_FACTS {
        assert_eq!(
            writers(&format!("LaunchFacts.{field}")),
            [("write", writer.to_owned())],
            "`{field}`'s one writer"
        );
    }
}

/// RED (O-4a; A4) — **a pane's attention account is one fact, `ShellSession.attention`,
/// and since A4 it holds only the bell's edge, written by the one road that announces it.**
///
/// The ownership contract's M7 (§3.3) nested the ledger, the bell's edge, the
/// credentials' clock and the capability as `ShellSession.attention:
/// AttentionAccount`. The account is not one of the census's structs: the nest
/// is the fact (the contract counts "4 rows → 1"), so a write of any part is a
/// row of `ShellSession.attention`. A3b moved the capability into the session
/// registry, and A4 the ledger and its clock (the child's `ChildAttention`, in the
/// registry's record of the child; the session-identity note's §2.9), so the seven
/// writers it had are one: `settle_attention`, which keeps `bell_reported`. Whether
/// a road that ends the pane has given its place up, `attention_ended`, stays on the
/// leaf; its writer, `end_leaves_of` in `runtime::panes`, is not this one.
///
/// MUTATION: leave `bell_reported` on `ShellSession`, and the first assertion
/// names it; reset `leaf.attention.bell_reported` in `end_leaves_of` (a new
/// writer module), or put the ledger back on the account, and the writer set
/// differs.
#[test]
fn the_attention_account_is_one_fact() {
    let census = the_census();
    let facts: BTreeSet<&str> = census
        .facts()
        .iter()
        .map(|fact| fact.fact.as_str())
        .collect();
    for gone in ["bell_reported", "attention_clock", "attention_capability"] {
        assert!(
            !facts.contains(format!("ShellSession.{gone}").as_str()),
            "`{gone}` is a part of the account, not a field of the leaf"
        );
    }
    let account: Vec<&str> = census
        .facts()
        .iter()
        .filter(|fact| {
            fact.fact.starts_with("ShellSession.") && fact.declared.contains("AttentionAccount")
        })
        .map(|fact| fact.fact.as_str())
        .collect();
    assert_eq!(account, ["ShellSession.attention"], "one account");
    let writers: BTreeSet<(&'static str, &str)> = census
        .rows()
        .iter()
        .filter(|row| row.fact == "ShellSession.attention")
        .map(|row| (row.column.name(), row.function.as_str()))
        .collect();
    assert_eq!(
        writers,
        BTreeSet::from([("write", "ShellSession::set_bell_reported")]),
        "the bell's edge is written by the session façade's one door, which `settle_attention` calls"
    );
}

/// `ShellLife`'s transitions (O-4b): the only calls that may write `ShellSession.life`.
const LIFE_TRANSITIONS: [&str; 13] = [
    "begin_birth",
    "take_birth",
    "record_spawn_fallback",
    "take_spawn_fallback",
    "land",
    "owe_landing_size",
    "exit_draining",
    "exited",
    "release_dead_shell",
    "fall_back",
    "take_fallback",
    "keep_birth_death",
    "retire",
];

/// The methods that move a *Restart shell* successor (O-4b, ruling E5): the session record's
/// until O-5b, the pane's since (`TerminalPane.successor` is a whole pane, E5).
const SUCCESSOR_MOVES: [&str; 3] = ["await_successor", "successor_mut", "take_successor"];

/// RED (O-4b; the ownership contract's M6, rulings D2, D5, D9 and E5) — **the shell's life is
/// one fact, written only by its transitions.**
///
/// The seven fields M6 folded are gone from the census, and `ShellSession.life` is the one fact of
/// type `ShellLife`. Every write row of it calls only a transition — or, in the reaper, a call into
/// the shell through the one lend (`try_wait`, `take_birth_fallback` on what `pty_mut` lent) — and
/// every access row is one of today's lends kept as they stood: `pty_mut` in the reaper and the two
/// resize roads, and the two destructures of the input roads. The functions that touch it other
/// than by reading are these seventeen: §2's 20, less D10's folded owed-resize roads, with E5's
/// three successor moves kept on the record (16), and `take_the_seat`, where a successor taking a
/// pane's seat retires the shell it replaces (0.4.11 plan row 19). And `TerminalPane.successor`'s
/// every non-read site is in the pane's three methods that move it (the record's until O-5b moved
/// the successor to the pane).
///
/// MUTATION: `leaf.life.phase = Phase::Kept` written in `keep_face` (an assign row);
/// `match &mut leaf.life.phase` in the reaper (an unlisted access row); `leaf.successor =
/// Some(..)` written in `restart_shell` — each is named.
#[test]
fn the_shell_life_is_one_fact_written_only_by_its_transitions() {
    const GONE: [&str; 7] = [
        "pty",
        "shell_exit_age",
        "shell_exit_said",
        "birth_death_fallback",
        "birth_death_kept",
        "spawn_fallback",
        "birth",
    ];
    const THROUGH_THE_LEND: [(&str, &str); 1] = [("ShellSession::probe_exit", "call:try_wait")];
    const LENDS: [(&str, &str); 4] = [
        ("ShellSession::apply_owed_resize", "call:pty_mut"),
        ("ShellSession::release_due_size", "call:pty_mut"),
        ("ShellSession::probe_exit", "call:pty_mut"),
        ("ShellSession::take_pty_birth_fallback", "call:pty_mut"),
    ];
    let census = the_census();
    let facts: BTreeSet<&str> = census
        .facts()
        .iter()
        .map(|fact| fact.fact.as_str())
        .collect();
    for gone in GONE {
        assert!(
            !facts.contains(format!("ShellSession.{gone}").as_str()),
            "`{gone}` is a part of the shell's life, not a field of the leaf"
        );
    }
    let life: Vec<&str> = census
        .facts()
        .iter()
        .filter(|fact| {
            fact.fact.starts_with("ShellSession.") && fact.declared.contains("ShellLife")
        })
        .map(|fact| fact.fact.as_str())
        .collect();
    assert_eq!(life, ["ShellSession.life"], "one life");
    let rows: Vec<&SiteRow> = census
        .rows()
        .iter()
        .filter(|row| row.fact == "ShellSession.life")
        .collect();
    let mut stray = Vec::new();
    for row in &rows {
        for kind in &row.kinds {
            let admitted = match row.column.name() {
                "write" => {
                    kind.strip_prefix("call:")
                        .is_some_and(|name| LIFE_TRANSITIONS.contains(&name))
                        || THROUGH_THE_LEND.contains(&(row.function.as_str(), kind.as_str()))
                }
                "access" => LENDS.contains(&(row.function.as_str(), kind.as_str())),
                _ => false,
            };
            if !admitted {
                stray.push(format!(
                    "{} {} {} {kind}",
                    row.column.name(),
                    row.module,
                    row.function
                ));
            }
        }
    }
    assert!(
        stray.is_empty(),
        "the shell's life written other than by a transition: {stray:?}"
    );
    let writers: BTreeSet<(&str, &str)> = rows
        .iter()
        .map(|row| (row.module.as_str(), row.function.as_str()))
        .collect();
    assert_eq!(
        writers,
        [
            "ShellSession::apply_owed_resize",
            "ShellSession::await_shell",
            "ShellSession::begin_shell_birth",
            "ShellSession::shell_exit_draining",
            "ShellSession::shell_exited",
            "ShellSession::shell_falls_back",
            "ShellSession::finish_birth",
            "ShellSession::keep_with_face",
            "ShellSession::probe_exit",
            "ShellSession::retire_dead_shell",
            "ShellSession::release_due_size",
            "ShellSession::retire_shell",
            "ShellSession::take_shell_birth",
            "ShellSession::take_pty_birth_fallback",
            "ShellSession::take_birth_death_fallback",
            "ShellSession::take_shell_spawn_fallback",
        ]
        .into_iter()
        .map(|function| (FACADE, function))
        .collect::<BTreeSet<(&str, &str)>>(),
        "the life's sixteen writers, every one the session façade's"
    );
    let moves: BTreeSet<&str> = census
        .rows()
        .iter()
        .filter(|row| row.fact == "TerminalPane.successor")
        .map(|row| row.function.as_str())
        .collect();
    let expected: BTreeSet<String> = SUCCESSOR_MOVES
        .iter()
        .map(|name| format!("TerminalPane::{name}"))
        .collect();
    assert_eq!(
        moves,
        expected.iter().map(String::as_str).collect(),
        "a successor is moved only by the record's own methods"
    );
}

/// RED (O-2; the ownership contract's (b)1 and (c)1) — **the drain takes the
/// keyboard's focus as a report and touches no field of the view.**
///
/// `drain_leaf_pty` is the session's turn: it hears the shell's bytes and
/// answers for them. Its one view-derived input is its `holds_the_keyboard`
/// parameter, computed by the caller (the future `report_keyboard_focus`
/// door), so the census has no row of any column — read, write, access,
/// membership or inner — of any `TermView` fact whose function is the drain,
/// nor of the nest `TerminalPane.view` itself: a drain that handed the whole
/// view to a helper (`&leaf.view`) would show only as a row of the nest.
/// The assertion grows with `TermView`: every field O-3 moves under it is
/// covered without an edit here. Since O-3 the drain reports through
/// `ShellSession::report_keyboard_focus`, whose body is the drain's too: a view
/// read written there is the drain's read, so the door is held to the same
/// rule. Each one's own rows are asserted present, so a renamed drain or door
/// cannot pass by matching nothing.
///
/// MUTATION: have `drain_leaf_pty` read `leaf.view.card_skip`, or take
/// `&leaf.view`, or have `report_keyboard_focus` read `self.view.projection`,
/// and its row is named.
#[test]
fn the_drain_reads_no_view_field() {
    const DRAIN: [&str; 2] = [
        "ShellSession::drain_shell_output",
        "ShellSession::report_keyboard_focus",
    ];
    let census = the_census();
    let name = |function: &str| function.split(' ').next().unwrap_or_default().to_owned();
    let is_drain = |function: &str| DRAIN.contains(&name(function).as_str());
    let is_view = |fact: &str| fact.starts_with("TermView.") || fact == "TerminalPane.view";
    let all = || census.rows().iter().chain(census.reads());
    for drain in DRAIN {
        assert!(
            all().any(|row| name(&row.function) == drain
                && row.fact.starts_with("ShellSession.")
                && !is_view(&row.fact)),
            "`{drain}` is found by its name"
        );
    }
    let touched: Vec<String> = all()
        .filter(|row| is_drain(&row.function) && is_view(&row.fact))
        .map(|row| format!("{} {}", row.fact, row.column.name()))
        .collect();
    assert!(
        touched.is_empty(),
        "the drain touches the view: {touched:?}"
    );
}

/// RED (O-5b, ruling E10; the census half of the ownership contract's pin 1) — **a session ends
/// without reading its view.**
///
/// The three roads that end a pane's shell — `end_leaves_of` (a close: the attention it held
/// expired, its shell retired), `TabState::retire_all_shells` (a window's teardown) and
/// `take_the_seat` (a successor taking the pane's seat retires the shell it replaces, 0.4.11 plan
/// row 19) — are the session's turn and nobody else's: the first two walk the record through the
/// session accessors (`leaves_mut`, one leaf lent), and `take_the_seat` is handed the sessions'
/// map and takes the replaced leaf out of it, so the census has no row of any column of any
/// `TermView` fact, nor of the nest `TerminalPane.view`, whose function is one of them. The
/// expiry itself, `expire_leaf_attention`, is handed the session registry and no pane since A4
/// (the ledger is the child's), so it can reach neither. A road that took the pane to end it
/// (`panes_mut`) and read what the view holds would show as such a row. Each road's own rows are
/// asserted present, so a renamed road cannot pass by matching nothing. The behaviour half — the
/// view's ending observed from a running pane — is O-6's.
///
/// Since A15 (T-05-SESSION-FACADE, 2026-12-04) the three roads end the shell through the session
/// façade's retirement door, `ShellSession::retire_shell`, and `end_leaves_of` gives the pane's
/// place up through `ShellSession::note_attention_ended`: the roads hold no field of the record,
/// so the doors are found by their rows and the roads by the call graph (each calls the door),
/// and none of the five touches the view.
///
/// MUTATION (observed red): have `end_leaves_of` walk `tab.panes_mut()` and read
/// `pane.view.card_skip` beside the retire, and its row is named.
#[test]
fn a_session_ends_without_reading_its_view() {
    const ROADS: [&str; 3] = [
        "end_leaves_of",
        "TabState::retire_all_shells",
        "take_the_seat",
    ];
    const DOORS: [&str; 2] = [
        "ShellSession::retire_shell",
        "ShellSession::note_attention_ended",
    ];
    let census = the_census();
    let name = |function: &str| function.split(' ').next().unwrap_or_default().to_owned();
    let is_view = |fact: &str| fact.starts_with("TermView.") || fact == "TerminalPane.view";
    let all = || census.rows().iter().chain(census.reads());
    for door in DOORS {
        assert!(
            all().any(|row| name(&row.function) == door && row.fact.starts_with("ShellSession.")),
            "`{door}` is found by its name"
        );
    }
    let mut roads: Vec<String> = [
        "TabState::retire_all_shells",
        "runtime::panes::end_leaves_of",
        "runtime::terminal::take_the_seat",
    ]
    .iter()
    .map(|path| app(path))
    .collect();
    roads.sort();
    assert_eq!(
        bt_app_callers().of(&app("session_domain::ShellSession::retire_shell")),
        roads,
        "the roads that end a shell retire it through the façade's door"
    );
    let endings: Vec<&str> = ROADS.iter().chain(DOORS.iter()).copied().collect();
    let touched: Vec<String> = all()
        .filter(|row| endings.contains(&name(&row.function).as_str()) && is_view(&row.fact))
        .map(|row| format!("{} {} {}", row.function, row.fact, row.column.name()))
        .collect();
    assert!(
        touched.is_empty(),
        "a session's ending touches its view: {touched:?}"
    );
}

// ── the session record's name and its doors (O-5a) ─────────────────────────

/// The fields of the session record: the 22 fields `LeafSession` had at O-4b's head, each
/// `ShellSession`'s by the contract's M8 rename (O-5a, 2026-10-27), less the two O-5b moved to
/// the pane (2026-10-28, rulings E2 and E5): `view` and `successor`, and with `agent`, the account
/// of the agent the pane runs and the session it named (0.4.9 plan row 195), and `turn_account`,
/// the account of that agent's turns its blue dot reads (0.4.10 plan row 75), less `incarnation`,
/// which the session registry holds (T-05-SESSION-REGISTRY, 2026-12-03), and less `agent`, whose
/// runs and record the session registry holds too (T-05-05B, 2026-12-04), with `marks_told`, the
/// shell's mark revision last told to the registry. Twenty-one.
const SHELL_SESSION_FIELDS: [&str; 21] = [
    "attention",
    "attention_ended",
    "conpty_grid",
    "foreground_program_cadence",
    "grid",
    "has_rail",
    "last_finished_command",
    "last_seen_revision",
    "launch",
    "life",
    "marks_told",
    "output_revision",
    "paste_hold",
    "pending_paste",
    "pending_psreadline_resize_reanchor",
    "pending_pty_resize",
    "pending_typing",
    "process_folder",
    "session",
    "turn_account",
    "wake",
];

/// The pane's fields (O-5b, ruling E2): the session record, its view, and a *Restart shell*
/// successor, which is a whole pane (E5); and, from T-05-SESSION-REGISTRY (2026-12-03), the
/// session it is (`identity`) and the child of it the pane waits for or shows (`child`).
const TERMINAL_PANE_FIELDS: [&str; 5] = ["child", "identity", "session", "successor", "view"];

/// The proven writes and lends (every row that is not a read) of one census fact, sorted, as
/// `(column, function)`.
fn non_read_rows(census: &FieldCensus, fact: &str) -> Vec<(&'static str, String)> {
    let mut out: Vec<(&'static str, String)> = census
        .rows()
        .iter()
        .filter(|row| row.fact == fact)
        .map(|row| (row.column.name(), row.function.clone()))
        .collect();
    out.sort();
    out
}

/// RED (O-5a, ruling E1; O-5b, E2) — **the session record is `ShellSession`: the M8 rename moved
/// every fact of `LeafSession` to the same field of `ShellSession` and changed no writer — and
/// the pane, `TerminalPane`, holds the record, its view and its successor.**
///
/// The ownership contract's M8 (§3.3) renames the struct and §3.4 asks that the census differ
/// only in the `fact` column. So no `LeafSession.*` fact is left, the record's facts are exactly
/// the 22 fields it had at O-4b's head, and each fact's writes and lends are the ones it had
/// there, by function (the table below is O-4b's head's `fields.tsv`, re-keyed). The two
/// deliberate changes are O-5a's doors: `last_seen_revision` is written only by
/// `ShellSession::mark_seen` (E8; it was `mark_leaf_painted` and `mark_leaf_seen`, which now
/// call it), and `pending_typing` only by `ShellSession::{queue_typing, take_typing}` (E9; it
/// was `Runtime::queue_typing_in_the_focused_pane` and `drain_leaf_pty`, which now call them).
/// `life`, `attention`, `launch` and `view` are held by their own pins
/// (`the_shell_life_is_one_fact_written_only_by_its_transitions`,
/// `the_attention_account_is_one_fact`, `the_launch_facts_are_launch_facts`,
/// `the_view_fields_are_term_views`), so they are named here but their rows are not repeated;
/// `session`'s 47 writer functions are listed with the rest. The reads are not pinned, as O-2's
/// pin does not pin them: the rename's base-to-head diff of `fields.tsv` shows them equal (the
/// `fact` column only; O-5a's report §2), and the runtime dependency map's guard holds them
/// since.
///
/// O-5b (2026-10-28) took two fields off the record: `view` and `successor` are the pane's
/// (E2, E5), so the record's facts are twenty and the pane's are exactly its three; the
/// successor's three moves are the pane's methods now, and its rows are asserted under
/// `TerminalPane.successor`. `session`'s writer functions are the ones they were but for the
/// re-pathing O-5b did (the list below).
///
/// Row 105 (2026-10-29) made the session's release of a resize its own method: the rows the free
/// function `release_due_leaf_resize` had are `ShellSession::release_due_size`'s, unchanged.
///
/// MUTATION (observed red): keep the old name on the struct, and the first assertion names every
/// field; drop `ShellSession::keep_with_face`'s `self.wake = None`, and `wake`'s rows differ;
/// write `self.has_rail = true` in `ShellSession::drain_shell_output`, and `has_rail`'s rows
/// differ; leave `view` on
/// `ShellSession` beside the pane's (O-5b), and the record's facts differ.
#[test]
fn the_session_record_is_shell_session() {
    let census = the_census();
    let stale: Vec<&str> = census
        .facts()
        .iter()
        .map(|fact| fact.fact.as_str())
        .filter(|fact| fact.starts_with("LeafSession."))
        .collect();
    assert!(
        stale.is_empty(),
        "facts still keyed by the old name: {stale:?}"
    );
    let mut fields: Vec<&str> = census
        .facts()
        .iter()
        .filter_map(|fact| fact.fact.strip_prefix("ShellSession."))
        .collect();
    fields.sort_unstable();
    assert_eq!(fields, SHELL_SESSION_FIELDS, "the record's facts");
    let mut pane_fields: Vec<&str> = census
        .facts()
        .iter()
        .filter_map(|fact| fact.fact.strip_prefix("TerminalPane."))
        .collect();
    pane_fields.sort_unstable();
    assert_eq!(pane_fields, TERMINAL_PANE_FIELDS, "the pane's facts");

    let expected = |pairs: &[(&'static str, &str)]| -> Vec<(&'static str, String)> {
        let mut out: Vec<(&'static str, String)> = pairs
            .iter()
            .map(|(column, function)| (*column, (*function).to_owned()))
            .collect();
        out.sort();
        out
    };
    let facade = |pairs: &[(&'static str, &str)]| -> Vec<(&'static str, String)> {
        let named: Vec<(&'static str, String)> = pairs
            .iter()
            .map(|(column, method)| (*column, format!("ShellSession::{method}")))
            .collect();
        let named: Vec<(&'static str, &str)> = named
            .iter()
            .map(|(column, function)| (*column, function.as_str()))
            .collect();
        expected(&named)
    };
    let table: [(&str, Vec<(&'static str, String)>); 17] = [
        (
            "attention_ended",
            facade(&[("write", "note_attention_ended")]),
        ),
        ("conpty_grid", facade(&[("write", "release_due_size")])),
        (
            "foreground_program_cadence",
            facade(&[
                ("write", "apply_foreground_answer"),
                ("write", "foreground_request_due"),
                ("write", "foreground_request_lost"),
            ]),
        ),
        (
            "grid",
            facade(&[("write", "propose_size"), ("write", "release_due_size")]),
        ),
        ("has_rail", facade(&[("write", "hear_first_mark")])),
        (
            "last_finished_command",
            facade(&[("write", "drain_shell_output")]),
        ),
        ("last_seen_revision", facade(&[("write", "mark_seen")])),
        ("marks_told", facade(&[("write", "marks_moved")])),
        (
            "output_revision",
            facade(&[("write", "drain_shell_output")]),
        ),
        (
            "paste_hold",
            facade(&[
                ("write", "hold_paste"),
                ("write", "restore_paste_hold"),
                ("write", "take_paste_hold"),
            ]),
        ),
        (
            "pending_paste",
            facade(&[
                ("access", "step_pending_paste"),
                ("write", "stage_pending_paste"),
                ("write", "take_staged_paste"),
            ]),
        ),
        (
            "pending_psreadline_resize_reanchor",
            facade(&[
                ("access", "release_due_size"),
                ("access", "take_resize_reanchor_input"),
            ]),
        ),
        (
            "pending_pty_resize",
            facade(&[("access", "propose_size"), ("access", "release_due_size")]),
        ),
        (
            "pending_typing",
            facade(&[("write", "queue_typing"), ("write", "take_typing")]),
        ),
        ("process_folder", expected(&[])),
        (
            "turn_account",
            facade(&[
                ("write", "bear_turns"),
                ("write", "finish_birth"),
                ("write", "hear_agent_turn_step"),
                ("write", "settle_agent_turn_command"),
            ]),
        ),
        (
            "wake",
            facade(&[("write", "finish_birth"), ("write", "keep_with_face")]),
        ),
    ];
    for (field, rows) in table {
        assert_eq!(
            non_read_rows(census, &format!("ShellSession.{field}")),
            rows,
            "`ShellSession.{field}`'s writes and lends"
        );
    }
    // The successor's three moves, the pane's since O-5b (E5).
    assert_eq!(
        non_read_rows(census, "TerminalPane.successor"),
        expected(&[
            ("access", "TerminalPane::successor_mut"),
            ("membership", "TerminalPane::await_successor"),
            ("membership", "TerminalPane::take_successor"),
        ]),
        "`TerminalPane.successor`'s writes and lends"
    );
    // The hub's writes and lends: since A15 every one is a method of the session façade, by name.
    assert_eq!(
        non_read_rows(census, "ShellSession.session"),
        facade(&[
            ("access", "acknowledge"),
            ("access", "model_advance_live_stability"),
            ("access", "drop_copied_selection"),
            ("access", "finish_birth"),
            ("access", "hand_out_decoration_work"),
            ("access", "paste"),
            ("access", "project_frame"),
            ("access", "release_due_size"),
            ("access", "schedule_frame"),
            ("write", "apply_foreground_answer"),
            ("write", "model_ask_about_link_target"),
            ("write", "model_begin_feed_turn"),
            ("write", "model_clear_attention"),
            ("write", "model_clear_screen_keeping_cursor_row"),
            ("write", "model_complete_inline_image_result"),
            ("write", "model_complete_inline_image_scale"),
            ("write", "model_complete_live_worker_result"),
            ("write", "model_complete_path_verification"),
            ("write", "model_complete_worker_result"),
            ("write", "drain_shell_output"),
            ("write", "model_end_feed_turn"),
            ("write", "feed_locally"),
            ("write", "finish_birth"),
            ("write", "model_finish_resize_if_quiescent"),
            ("write", "model_finish_synchronized_update"),
            ("write", "model_forget_work_in_flight"),
            ("write", "model_hold_decoration_task_until_new_input"),
            ("write", "keep_with_face"),
            ("write", "model_note_user_input"),
            ("write", "place_born_shell"),
            ("write", "model_port_clear_selection"),
            ("write", "model_port_math_hover"),
            ("write", "model_port_math_toggle_presentation"),
            ("write", "model_port_release_presentation_hold"),
            ("write", "model_port_scroll_math_block"),
            ("write", "model_port_set_selection"),
            ("write", "model_port_toggle_math_source"),
            ("write", "propose_cell"),
            ("write", "propose_layout"),
            ("write", "propose_size"),
            ("write", "model_re_ask_about_link_target"),
            ("write", "report_keyboard_focus"),
            ("write", "foreground_request_due"),
            ("write", "model_reset_program_modes"),
            ("write", "model_set_display_math_bands"),
            ("write", "model_set_frozen_quota"),
            ("write", "model_set_inline_math_bands"),
            ("write", "model_set_math_layout_options"),
            ("write", "model_set_table_bands"),
            ("write", "model_trace_decorations"),
        ]),
        "`ShellSession.session`'s writes and lends"
    );
}

/// RED (O-5a, ruling E8; the ownership contract's §3.4 M8 pin, its census half) — **what a view
/// has seen reaches the session through one door.** `ShellSession.last_seen_revision` is written
/// by `ShellSession::mark_seen` and by nothing else; the two reporters, `mark_leaf_seen` and
/// `mark_leaf_painted`, call it. Its behaviour half, that the door keeps the larger, is bt-app's
/// `a_view_reports_seen_and_unread_never_goes_back`: a maximum is arithmetic, which the census
/// cannot see.
///
/// MUTATION (observed red): have `mark_leaf_painted` assign `leaf.last_seen_revision` again, and
/// the writer set names it.
#[test]
fn the_seen_revision_has_one_door() {
    let census = the_census();
    assert_eq!(
        non_read_rows(census, "ShellSession.last_seen_revision"),
        [("write", "ShellSession::mark_seen".to_owned())],
        "one door"
    );
    let callers = bt_app_callers();
    let door = app("session_domain::ShellSession::mark_seen");
    let mut reporters: Vec<&str> = callers
        .by_callee
        .get(&door)
        .into_iter()
        .flatten()
        .map(|caller| last_segment(caller))
        .collect();
    reporters.sort_unstable();
    assert_eq!(
        reporters,
        ["mark_leaf_painted", "mark_leaf_seen"],
        "the reporters"
    );
}

// ── the doors between a view and its session (O-3) ─────────────────────────

/// **Who calls what in `bt-app`'s product**, through `bt_source::call_graph`
/// over the workspace's packages: for every call edge out of a product callable
/// of `bt-app` that resolves to an item, the callee's key and the caller's
/// (`Resolver::key`: `package module::Owner::name`). Calls written inside a
/// closure of an item are the item's. An edge the rules cannot follow is kept
/// with its candidates and the names it spells (the site's name, and the macro,
/// path, generator or cut-off item the edge names), so a guard can refuse one
/// that could reach what it pins instead of passing it in silence.
struct Callers {
    by_callee: BTreeMap<String, BTreeSet<String>>,
    unfollowed: Vec<Unfollowed>,
}

/// One call edge the rules cannot follow, out of `caller`.
struct Unfollowed {
    caller: String,
    what: String,
    candidates: Vec<String>,
    spelled: Vec<String>,
    /// The edge's one candidate by the call graph's sole-candidate rule
    /// (`Unresolved::sole_candidate`), keyed.
    sole: Option<String>,
}

/// The last `::` segment of a key or a written path: the name an edge spells.
fn last_segment(path: &str) -> &str {
    path.rsplit("::").next().unwrap_or(path)
}

impl Callers {
    /// The callers of `callee`, sorted; empty when nothing calls it.
    fn of(&self, callee: &str) -> Vec<String> {
        self.by_callee
            .get(callee)
            .map(|callers| callers.iter().cloned().collect())
            .unwrap_or_default()
    }

    /// Every unfollowed edge that could reach one of `callees`: one of its
    /// candidates is one of them, or it spells one of their names.
    fn unfollowed_into(&self, callees: &[&str]) -> Vec<String> {
        self.unfollowed
            .iter()
            .filter(|edge| {
                edge.candidates
                    .iter()
                    .any(|candidate| callees.contains(&candidate.as_str()))
                    || edge.spelled.iter().any(|spelled| {
                        callees
                            .iter()
                            .any(|callee| last_segment(callee) == last_segment(spelled))
                    })
            })
            .map(|edge| format!("{} -> `{}` (unfollowed)", edge.caller, edge.what))
            .collect()
    }
}

/// The callers as the tree holds them now, built by each test that asks: the
/// test's own value, not a process-global its tests share (docs/plans/TEST-GLOBALS.tsv).
fn bt_app_callers() -> Callers {
    let workspace = Workspace::read(&workspace_root()).expect("this workspace");
    let held: Vec<(String, Arc<Index>)> = workspace
        .packages()
        .iter()
        .filter(|package| package.name() != "bt-source")
        .map(|package| {
            let vendor = if is_vendored(package.directory()) {
                Vendor::Included
            } else {
                Vendor::Excluded
            };
            let universe = universes::crate_sources(package, vendor)
                .unwrap_or_else(|rejections| panic!("{}", report(&rejections)));
            let index = Index::shared(&universe)
                .unwrap_or_else(|rejections| panic!("{}", report(&rejections)));
            (package.name().to_owned(), index)
        })
        .collect();
    let packages: Vec<(&str, &Index)> = held
        .iter()
        .map(|(name, index)| (name.as_str(), &**index))
        .collect();
    let resolver =
        Resolver::new(&packages, Arms::product()).unwrap_or_else(|refusals| panic!("{refusals:?}"));
    let mut by_callee: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let mut unfollowed = Vec::new();
    for caller in resolver.callables("bt-app") {
        if !resolver.admitted(caller) {
            continue;
        }
        let from = resolver.key(caller);
        for edge in resolver.resolve_callees(caller) {
            let Target::Unresolved(unresolved) = &edge.to else {
                if let Target::Item(callee) = &edge.to {
                    by_callee
                        .entry(resolver.key(*callee))
                        .or_default()
                        .insert(from.clone());
                }
                continue;
            };
            let (what, candidates) = match unresolved {
                Unresolved::Ambiguous { method, candidates } => {
                    (method.clone(), candidates.clone())
                }
                Unresolved::Dynamic { what, candidates } => (what.clone(), candidates.clone()),
                Unresolved::OtherArm { candidates } => (edge.site.name.clone(), candidates.clone()),
                Unresolved::Macro { name } => (name.clone(), Vec::new()),
                Unresolved::Generated { by } => (by.clone(), Vec::new()),
                Unresolved::Path { written, .. } => (written.clone(), Vec::new()),
                Unresolved::Cutoff { what } => (what.clone(), Vec::new()),
                Unresolved::Unparsed { .. } => (edge.site.name.clone(), Vec::new()),
            };
            unfollowed.push(Unfollowed {
                caller: from.clone(),
                spelled: vec![edge.site.name.clone(), what.clone()],
                what,
                candidates: candidates.iter().map(|id| resolver.key(*id)).collect(),
                sole: unresolved.sole_candidate().map(|id| resolver.key(id)),
            });
        }
    }
    Callers {
        by_callee,
        unfollowed,
    }
}

/// `bt-term`'s session item `name`, keyed as the call graph keys it.
fn term(name: &str) -> String {
    format!("bt-term crate::session::DualPlaneSession::{name}")
}

/// `bt-app`'s item `path` (under `crate::`), keyed as the call graph keys it.
fn app(path: &str) -> String {
    format!("bt-app crate::{path}")
}

/// RED (O-3; the ownership contract's (b)1) — **every sizing write is a size
/// proposal**: the session's size changes after its birth only through the
/// three stages of its one door, `ShellSession::propose_cell` (the cell size),
/// `propose_layout` (the layout key) and `propose_size` (the grid).
///
/// Two halves, because each sees what the other cannot.
/// - **The census**: every proven write of `ShellSession.session` that calls one
///   of the session's sizing setters is in a stage, and `ShellSession.grid`'s
///   writers (and `pending_pty_resize`'s lenders) are the grid stage and the
///   session's own release, `ShellSession::release_due_size` (a method since row 105).
/// - **The call graph**, which also sees a call on a `&mut DualPlaneSession`
///   handed to a helper (no field site at all): in `bt-app`'s product the
///   setters' callers are the stages and the constructor, `bare_leaf`, which
///   sets them on a session before there is a leaf; `resize_at`'s are the grid
///   stage and `commit_leaf_resize`, the release's local reflow; and
///   `DualPlaneSession::resize`, bt-term's own `resize_at` at the present
///   instant, has none (its call into `resize_at` is bt-term's, which this graph
///   does not walk, so it is pinned by its own name). An edge the graph cannot
///   follow is refused when a candidate or a name it spells is one of them,
///   never passed.
///
/// MUTATION: have `apply_line_wrapping` call `leaf.session.set_layout_key`
/// again, or `apply_leaf_metrics` call `set_font_size_subpixels`; have a
/// panes walk write `leaf.grid` or call `leaf.session.resize`; or call
/// `set_layout_key` from a helper that is handed `&mut leaf.session` — each is
/// named.
#[test]
fn every_sizing_write_is_a_size_proposal() {
    const SETTERS: [&str; 7] = [
        "set_cell_height_subpixels",
        "set_cell_width_subpixels",
        "set_ascii_baseline_subpixels",
        "set_font_size_subpixels",
        "set_layout_key",
        "resize_at",
        "resize",
    ];
    const STAGES: [&str; 3] = [
        "ShellSession::propose_cell",
        "ShellSession::propose_layout",
        "ShellSession::propose_size",
    ];
    let census = the_census();
    let bypassing: Vec<String> = census
        .rows()
        .iter()
        .filter(|row| row.fact == "ShellSession.session" && row.column.name() == "write")
        .filter(|row| {
            row.kinds.iter().any(|kind| {
                kind.strip_prefix("call:")
                    .is_some_and(|name| SETTERS.contains(&name))
            })
        })
        .filter(|row| !STAGES.contains(&row.function.as_str()))
        .map(|row| format!("{}::{} {:?}", row.module, row.function, row.kinds))
        .collect();
    assert!(
        bypassing.is_empty(),
        "a sizing write that is not a size proposal: {bypassing:?}"
    );
    let functions = |fact: &str, column: &str| -> Vec<String> {
        let mut out: Vec<String> = census
            .rows()
            .iter()
            .filter(|row| row.fact == fact && row.column.name() == column)
            .map(|row| row.function.clone())
            .collect();
        out.sort();
        out
    };
    assert_eq!(
        functions("ShellSession.grid", "write"),
        [
            "ShellSession::propose_size",
            "ShellSession::release_due_size"
        ],
        "the grid moves by the grid stage and the session's release"
    );
    assert_eq!(
        functions("ShellSession.pending_pty_resize", "access"),
        [
            "ShellSession::propose_size",
            "ShellSession::release_due_size"
        ],
        "and so does the resize it owes the child"
    );

    let callers = bt_app_callers();
    let pinned: Vec<String> = SETTERS.iter().map(|name| term(name)).collect();
    let pinned: Vec<&str> = pinned.iter().map(String::as_str).collect();
    let unfollowed = callers.unfollowed_into(&pinned);
    assert!(
        unfollowed.is_empty(),
        "a call the graph cannot follow may reach a sizing setter: {unfollowed:?}"
    );
    let cell = app("session_domain::ShellSession::propose_cell");
    let birth = app("bare_leaf");
    for (setter, expected) in [
        ("set_cell_height_subpixels", vec![cell.clone()]),
        (
            "set_cell_width_subpixels",
            vec![cell.clone(), birth.clone()],
        ),
        (
            "set_ascii_baseline_subpixels",
            vec![cell.clone(), birth.clone()],
        ),
        ("set_font_size_subpixels", vec![cell.clone(), birth.clone()]),
        (
            "set_layout_key",
            vec![
                app("session_domain::ShellSession::propose_layout"),
                birth.clone(),
            ],
        ),
        (
            "resize_at",
            vec![
                app("session_domain::ShellSession::propose_size"),
                app("commit_leaf_resize"),
            ],
        ),
        ("resize", vec![]),
    ] {
        let mut expected = expected;
        expected.sort();
        assert_eq!(
            callers.of(&term(setter)),
            expected,
            "`{setter}` is reached only by a size proposal"
        );
    }
}

/// RED (row 105, 2026-10-29) — **the resize grids are written by the session alone**:
/// `ShellSession.grid` moves only by the grid stage of the sizing door and by the session's own
/// release, and `conpty_grid` — what the child was told — only by the release, so both are
/// facts of the session's pair of methods, `ShellSession::propose_size` and
/// `ShellSession::release_due_size`, and of nothing at the root or in a runtime topic.
///
/// The lends follow: `pending_pty_resize` is lent by the same pair, and
/// `pending_psreadline_resize_reanchor` by the release and dpi's
/// `Runtime::finish_resize_if_quiescent`, which settles the repair the release owes. Each set is
/// the whole non-read row set of its fact, so a new write or lend anywhere is named; and every
/// non-read row of the two grids is a `ShellSession` method in the crate root, so a third writer
/// is refused by kind even where the sets were edited to admit it.
///
/// MUTATION (observed red): a root `fn plant(leaf: &mut ShellSession, g: GridSize)` that writes
/// `leaf.grid = g`; a dpi helper that writes `leaf.conpty_grid`; the free function
/// `release_due_leaf_resize` this method was before row 105 — each is named.
#[test]
fn the_resize_grids_are_written_by_the_session_alone() {
    let census = the_census();
    let non_read = |fact: &str| -> BTreeSet<(&'static str, String, String)> {
        census
            .rows()
            .iter()
            .filter(|row| row.fact == fact && row.column.name() != "read")
            .map(|row| (row.column.name(), row.module.clone(), row.function.clone()))
            .collect()
    };
    let rows = |pairs: &[(&'static str, &str, &str)]| -> BTreeSet<(&'static str, String, String)> {
        pairs
            .iter()
            .map(|(column, module, function)| {
                (*column, (*module).to_owned(), (*function).to_owned())
            })
            .collect()
    };
    let propose = "ShellSession::propose_size";
    let release = "ShellSession::release_due_size";
    for (fact, expected) in [
        (
            "ShellSession.grid",
            rows(&[("write", FACADE, propose), ("write", FACADE, release)]),
        ),
        (
            "ShellSession.conpty_grid",
            rows(&[("write", FACADE, release)]),
        ),
        (
            "ShellSession.pending_pty_resize",
            rows(&[("access", FACADE, propose), ("access", FACADE, release)]),
        ),
        (
            "ShellSession.pending_psreadline_resize_reanchor",
            rows(&[
                ("access", FACADE, release),
                ("access", FACADE, "ShellSession::take_resize_reanchor_input"),
            ]),
        ),
    ] {
        assert_eq!(non_read(fact), expected, "`{fact}`'s writes and lends");
    }
    let strangers: Vec<String> = ["ShellSession.grid", "ShellSession.conpty_grid"]
        .into_iter()
        .flat_map(|fact| non_read(fact).into_iter().map(move |row| (fact, row)))
        .filter(|(_, (_, module, function))| {
            module != FACADE || !function.starts_with("ShellSession::")
        })
        .map(|(fact, (column, module, function))| format!("{fact} {column} {module}::{function}"))
        .collect();
    assert!(
        strangers.is_empty(),
        "a resize grid written by something other than the session's own methods: {strangers:?}"
    );
}

/// RED (O-3; the ownership contract's (b)1, group 3) — **each `bt-term`
/// view-state setter is reached only through its port**, and each port's
/// callers are these.
///
/// The selection, the math hover, a toggle's presentation and source, a math
/// block's own scroll and the presentation hold are a view's state that lives in
/// `DualPlaneSession` until a `bt-term` note splits it out. `TermViewPorts`
/// names the road, so the road can be counted: in `bt-app`'s product each
/// setter's only caller is its port, and each port's callers are the list
/// below, which a new caller or a lost one changes. An edge the graph cannot
/// follow is refused when a candidate or a name it spells is a setter or a port.
///
/// MUTATION: have `Runtime::set_hovered_math` call `set_math_hover` directly,
/// or call `port_clear_selection` from a new item — each is named.
#[test]
fn each_view_state_port_is_the_only_road_to_its_setter() {
    let port = |name: &str| app(&format!("<DualPlaneSession as TermViewPorts>::{name}"));
    let callers = bt_app_callers();
    let table: [(&str, &[&str]); 6] = [
        (
            "set_view_selection",
            &["port_clear_selection", "port_set_selection"],
        ),
        ("set_math_hover", &["port_math_hover"]),
        (
            "set_math_toggle_presentation",
            &["port_math_toggle_presentation"],
        ),
        ("toggle_math_source", &["port_toggle_math_source"]),
        ("scroll_math_block", &["port_scroll_math_block"]),
        (
            "release_presentation_hold_for_user_input",
            &["port_release_presentation_hold"],
        ),
    ];
    let mut every: Vec<String> = Vec::new();
    for (setter, ports) in table {
        every.push(term(setter));
        let mut expected: Vec<String> = ports.iter().map(|name| port(name)).collect();
        expected.sort();
        assert_eq!(
            callers.of(&term(setter)),
            expected,
            "`{setter}` is reached only through its port"
        );
    }
    // Since A15 each port is the session façade's: its one caller in `bt-app` is the façade's
    // method of the same name under `model_` (and, for the selection's clearing, the two clipboard helpers the
    // façade lends its terminal to), and the façade's method has the callers the port had.
    let facade_port = |name: &str| app(&format!("session_domain::ShellSession::model_{name}"));
    let port_callers: [(&str, &[&str], &[&str]); 7] = [
        ("port_set_selection", &[], &["TabState::set_leaf_selection"]),
        (
            "port_clear_selection",
            &[
                "runtime::clipboard::clear_copied_selection",
                "runtime::clipboard::paste_spelled",
            ],
            &["TabState::clear_leaf_selection"],
        ),
        (
            "port_math_hover",
            &[],
            &["runtime::math::Runtime::set_hovered_math"],
        ),
        (
            "port_math_toggle_presentation",
            &[],
            &[
                "runtime::math::Runtime::present_math_toggle",
                "runtime::math::Runtime::sample_math_toggle",
                "runtime::math::Runtime::settle_math_toggle",
            ],
        ),
        (
            "port_toggle_math_source",
            &[],
            &[
                "runtime::math::Runtime::press_math_toggle",
                "runtime::math::Runtime::settle_math_toggle",
                "runtime::math::Runtime::switch_math_source_now",
            ],
        ),
        (
            "port_scroll_math_block",
            &[],
            &["runtime::mouse::Runtime::mouse_wheel"],
        ),
        (
            "port_release_presentation_hold",
            &[],
            &[
                "runtime::frame::Runtime::publish_frame_inner",
                "runtime::terminal::Runtime::return_to_live_for_input",
            ],
        ),
    ];
    for (name, helpers, roads) in port_callers {
        every.push(port(name));
        every.push(facade_port(name));
        let mut expected: Vec<String> = helpers.iter().map(|path| app(path)).collect();
        expected.push(facade_port(name));
        expected.sort();
        assert_eq!(callers.of(&port(name)), expected, "`{name}`'s callers");
        let mut expected: Vec<String> = roads.iter().map(|path| app(path)).collect();
        expected.sort();
        assert_eq!(
            callers.of(&facade_port(name)),
            expected,
            "the façade's `{name}`'s callers"
        );
    }
    let every: Vec<&str> = every.iter().map(String::as_str).collect();
    let unfollowed = callers.unfollowed_into(&every);
    assert!(
        unfollowed.is_empty(),
        "a call the graph cannot follow may reach a view-state setter or its port: {unfollowed:?}"
    );
}

/// RED (O-3; the ownership contract's (b)1 and (c)1) — **the session hears where
/// the keyboard is through one door, `ShellSession::report_keyboard_focus`, and
/// only the drain reports it.**
///
/// The window and the view compute the truth and the session consumes it
/// (`DualPlaneSession::set_keyboard_focus` keeps the DEC 1004 state and queues
/// the child's reports). So in `bt-app`'s product the setter's one caller is the
/// door, and the door's one caller is `drain_leaf_pty`, which asks it after the
/// child's bytes are fed.
///
/// MUTATION: have the drain call `leaf.session.set_keyboard_focus` directly,
/// or report from a second item — each is named.
#[test]
fn the_keyboard_focus_is_one_report() {
    let callers = bt_app_callers();
    let setter = term("set_keyboard_focus");
    let door = app("session_domain::ShellSession::report_keyboard_focus");
    assert_eq!(callers.of(&setter), std::slice::from_ref(&door), "one door");
    assert_eq!(
        callers.of(&door),
        [app("session_domain::ShellSession::drain_shell_output")],
        "one reporter"
    );
    let unfollowed = callers.unfollowed_into(&[setter.as_str(), door.as_str()]);
    assert!(
        unfollowed.is_empty(),
        "a call the graph cannot follow may reach the focus report: {unfollowed:?}"
    );
}

// ── the shell's life (O-4b) ──────────────────────────────────────────────

/// `bt-app`'s `ShellLife::name`, keyed as the call graph keys it.
fn life(name: &str) -> String {
    app(&format!("ShellLife::{name}"))
}

/// `bt-app`'s `TerminalPane::name`, keyed as the call graph keys it: the successor's methods,
/// which O-5b moved from the session record to the pane (ruling E5).
fn pane(name: &str) -> String {
    app(&format!("TerminalPane::{name}"))
}

impl Callers {
    /// The callers of `callee`, sorted, counting an edge the graph could not follow when its one
    /// candidate is `callee` by the call graph's own rule (`Unresolved::sole_candidate`): a method
    /// call through a receiver the rules do not type (a binding of a `?`'s value, a box bound by a
    /// pattern) whose name only `callee` declares.
    fn of_counting_sole(&self, callee: &str) -> Vec<String> {
        let mut out: BTreeSet<String> = self.of(callee).into_iter().collect();
        out.extend(
            self.unfollowed
                .iter()
                .filter(|edge| edge.sole.as_deref() == Some(callee))
                .map(|edge| edge.caller.clone()),
        );
        out.into_iter().collect()
    }

    /// What `caller` calls, sorted, counting the unfollowed edges [`Self::of_counting_sole`]
    /// counts.
    fn callees_of(&self, caller: &str) -> Vec<String> {
        let mut out: BTreeSet<String> = self
            .by_callee
            .iter()
            .filter(|(_, callers)| callers.contains(caller))
            .map(|(callee, _)| callee.clone())
            .collect();
        out.extend(
            self.unfollowed
                .iter()
                .filter(|edge| edge.caller == caller)
                .filter_map(|edge| edge.sole.clone()),
        );
        out.into_iter().collect()
    }

    /// [`Self::unfollowed_into`], less the edges whose one candidate is one of `callees`: those
    /// [`Self::of_counting_sole`] counts as calls.
    fn unfollowed_into_beyond_sole(&self, callees: &[&str]) -> Vec<String> {
        self.unfollowed
            .iter()
            .filter(|edge| {
                !edge
                    .sole
                    .as_deref()
                    .is_some_and(|sole| callees.contains(&sole))
            })
            .filter(|edge| {
                edge.candidates
                    .iter()
                    .any(|candidate| callees.contains(&candidate.as_str()))
                    || edge.spelled.iter().any(|spelled| {
                        callees
                            .iter()
                            .any(|callee| last_segment(callee) == last_segment(spelled))
                    })
            })
            .map(|edge| format!("{} -> `{}` (unfollowed)", edge.caller, edge.what))
            .collect()
    }
}

/// RED (O-4b; the ownership contract's M6, rulings D8 and E5) — **each life transition has its
/// callers**, and each of the record's successor moves its.
///
/// The census proves which functions write the life; this proves which call each transition, so
/// a road that takes another road's edge — the landing keeping a pane itself, a close road
/// releasing a dead shell — changes a row here. An edge the graph cannot follow is refused when a
/// candidate or a name it spells is one of them.
///
/// MUTATION: have `land_birth_death_fallback` call `leaf.life.keep_birth_death()` itself instead of going
/// through `keep_face`; have `end_leaves_of` call `release_dead_shell`; have
/// `restart_shell` call `take_successor` — each is named.
#[test]
fn each_life_transition_has_its_callers() {
    let callers = bt_app_callers();
    let reaper = "runtime::tabs::Runtime::reap_exited_tabs";
    let door = |name: &str| format!("session_domain::ShellSession::{name}");
    let doors: Vec<(&str, String)> = [
        ("shellless", "born_with"),
        ("take_birth", "take_shell_birth"),
        ("record_spawn_fallback", "finish_birth"),
        ("take_spawn_fallback", "take_shell_spawn_fallback"),
        ("land", "finish_birth"),
        ("owe_landing_size", "release_due_size"),
        ("exit_draining", "shell_exit_draining"),
        ("exited", "shell_exited"),
        ("release_dead_shell", "retire_dead_shell"),
        ("fall_back", "shell_falls_back"),
        ("take_fallback", "take_birth_death_fallback"),
        ("keep_birth_death", "keep_with_face"),
        ("retire", "retire_shell"),
    ]
    .into_iter()
    .map(|(transition, method)| (transition, door(method)))
    .collect();
    // Each transition is taken by the session façade's own door (A15), and `begin_birth` by the
    // two façade births that begin one; each door has the roads that take the edge.
    let mut table: Vec<(String, Vec<String>)> = doors
        .iter()
        .map(|(transition, method)| (life(transition), vec![method.clone()]))
        .collect();
    table.push((
        life("begin_birth"),
        vec![door("await_shell"), door("begin_shell_birth")],
    ));
    let roads: [(&str, &[&str]); 13] = [
        ("born_with", &["bare_leaf"]),
        (
            "begin_shell_birth",
            &["create_leaf_session", "runtime::panes::land_shell_birth"],
        ),
        ("await_shell", &["create_leaf_session"]),
        ("take_shell_birth", &["runtime::panes::land_shell_birth"]),
        ("finish_birth", &["finish_leaf_birth"]),
        (
            "take_shell_spawn_fallback",
            &[
                "runtime::tabs::land_birth_death_fallback_shell",
                "runtime::panes::Runtime::land_own_shell",
                "runtime::panes::Runtime::land_restart",
            ],
        ),
        ("shell_exit_draining", &[reaper]),
        ("shell_exited", &[reaper]),
        ("retire_dead_shell", &[reaper]),
        (
            "shell_falls_back",
            &[reaper, "runtime::tabs::land_birth_death_fallback"],
        ),
        (
            "take_birth_death_fallback",
            &["runtime::tabs::land_birth_death_fallback"],
        ),
        ("keep_with_face", &["runtime::tabs::keep_face"]),
        (
            "retire_shell",
            &[
                "TabState::retire_all_shells",
                "runtime::panes::end_leaves_of",
                "runtime::terminal::take_the_seat",
            ],
        ),
    ];
    for (method, expected) in roads {
        table.push((
            app(&door(method)),
            expected.iter().map(|path| (*path).to_owned()).collect(),
        ));
    }
    for (callee, expected) in [
        (
            pane("await_successor"),
            vec![
                "runtime::panes::Runtime::land_pane_birth",
                "runtime::terminal::Runtime::hand_back_shell",
                "runtime::terminal::Runtime::restart_shell",
            ],
        ),
        (
            pane("successor_mut"),
            vec!["runtime::panes::land_successor"],
        ),
        (
            pane("take_successor"),
            vec!["runtime::panes::land_successor"],
        ),
    ] {
        table.push((callee, expected.into_iter().map(str::to_owned).collect()));
    }
    let mut every: Vec<String> = Vec::new();
    for (callee, expected) in table {
        let mut expected: Vec<String> = expected.iter().map(|path| app(path)).collect();
        expected.sort();
        assert_eq!(
            callers.of_counting_sole(&callee),
            expected,
            "`{callee}`'s callers"
        );
        every.push(callee);
    }
    let every: Vec<&str> = every.iter().map(String::as_str).collect();
    let unfollowed = callers.unfollowed_into_beyond_sole(&every);
    assert!(
        unfollowed.is_empty(),
        "a call the graph cannot follow may reach a life transition: {unfollowed:?}"
    );
}

/// RED (O-4b; the ownership contract's M6, ruling D9) — **a life transition performs no
/// effect**: no method of `ShellLife`, and none of the successor moves (the pane's since O-5b),
/// calls any item of the workspace but `ShellLife`'s own — so none reaches
/// `bt_pty::retire_session`, `pty_door`, `DualPlaneSession::feed` or any effect of
/// `window_waits.tsv`. Those stay on the roads that take the edge, in the order they had. Nor does
/// any of them make a call the graph cannot follow.
///
/// MUTATION: move `bt_pty::retire_session(pty)` into `ShellLife::retire`; move the
/// `pty_door::request` into `fall_back` — each is named.
#[test]
fn a_life_transition_performs_no_effect() {
    let callers = bt_app_callers();
    let pure = |key: &str| {
        key.starts_with(&life(""))
            || SUCCESSOR_MOVES
                .iter()
                .any(|name| key == pane(name).as_str())
    };
    let mut reached: Vec<String> = Vec::new();
    let mut walked = 0;
    for (callee, from) in &callers.by_callee {
        for caller in from.iter().filter(|caller| pure(caller)) {
            walked += 1;
            if !callee.starts_with(&life("")) {
                reached.push(format!("{caller} -> {callee}"));
            }
        }
    }
    assert!(walked > 0, "the transitions' own calls are found");
    assert!(
        reached.is_empty(),
        "a life transition calls out of the life: {reached:?}"
    );
    let unfollowed: Vec<String> = callers
        .unfollowed
        .iter()
        .filter(|edge| pure(&edge.caller))
        // `matches!` is the standard library's, and expands to a `match` with no call in it.
        // `debug_assert!` is the standard library's too: the entry transitions' refusal of a wrong
        // phase (review F2), a panic in a debug build only and compiled out of a release one.
        .filter(|edge| {
            !(edge.candidates.is_empty()
                && matches!(edge.what.as_str(), "matches" | "debug_assert"))
        })
        .map(|edge| format!("{} -> `{}`", edge.caller, edge.what))
        .collect();
    assert!(
        unfollowed.is_empty(),
        "a life transition makes a call the graph cannot follow: {unfollowed:?}"
    );
}

/// RED (O-4b; the ownership contract's (c)3, ruling E5) — **a restart asks only whether one is in
/// flight**: of the successor methods (the pane's since O-5b), `restart_shell` calls only
/// `restart_in_flight` and `await_successor`, and of the life only `in_birth` — the replacement's
/// question, whether it waits — never a phase of the pane it replaces; `land_pane_birth`'s
/// successor road asks the same of the replacement it made. Since the T-05-13 fix round the life
/// is read only through the session façade's observations (`LIFE_OBSERVATIONS`), so a read of
/// the life is a call of one of them or, inside `session_domain`, of `ShellLife` itself.
///
/// The graph cannot tell the replacement's life from the old pane's, so a restart that asked the
/// old pane's phase through `in_birth` would pass; one that asks it through any other read or
/// transition (`leaf.session.has_shell()` → refuse) adds a callee and is named.
///
/// MUTATION: have `restart_shell` refuse unless `leaf.session.has_shell()` — named.
#[test]
fn a_restart_asks_only_whether_one_is_in_flight() {
    /// The session façade's reads of the shell's life (the T-05-13 fix round's observations).
    const LIFE_OBSERVATIONS: [&str; 9] = [
        "in_birth",
        "birth_reading",
        "has_shell",
        "life_holds_its_tab",
        "shell_exit_age",
        "shell_age_at",
        "shell_had_output",
        "shell_output_is_drained",
        "shell_has_birth_fallback",
    ];
    let callers = bt_app_callers();
    let asked = |caller: &str| -> (Vec<String>, Vec<String>) {
        let callees = callers.callees_of(&app(caller));
        let of_life = callees
            .iter()
            .filter(|callee| {
                callee.starts_with(&life(""))
                    || LIFE_OBSERVATIONS.iter().any(|name| {
                        callee.as_str() == app(&format!("session_domain::ShellSession::{name}"))
                    })
            })
            .cloned()
            .collect();
        let of_record = callees
            .iter()
            .filter(|callee| {
                [
                    "restart_in_flight",
                    "await_successor",
                    "successor_mut",
                    "take_successor",
                    "birth_at",
                ]
                .iter()
                .any(|name| callee.as_str() == pane(name))
            })
            .cloned()
            .collect();
        (of_life, of_record)
    };
    assert_eq!(
        asked("runtime::terminal::Runtime::restart_shell"),
        (
            vec![app("session_domain::ShellSession::in_birth")],
            vec![pane("await_successor"), pane("restart_in_flight")]
        ),
        "a restart asks the record whether one is in flight, and the replacement whether it waits"
    );
    let (of_life, _) = asked("runtime::panes::Runtime::land_pane_birth");
    assert_eq!(
        of_life,
        [app("session_domain::ShellSession::in_birth")],
        "a successor made again is asked only whether it waits"
    );
}

// ── the session façade (A15) ─────────────────────────────────────────────

/// RED (A15, T-05-SESSION-FACADE; the plan's §C.13 test and its Codex question "is any
/// `ShellSession` field still written outside the façade?") — **the session façade's API is the
/// only writer of its mechanics.** `ShellSession` is declared in `session_domain`, its fields
/// private there, so every proven write and lend of a `ShellSession` fact — and of the launch
/// facts nested in it, `LaunchFacts` — is a row of one of its methods in that module; the rest of
/// `bt-app` reaches the session only by lending the whole façade (`TerminalPane.session`, every
/// row an access, none a write: no road puts a new record in a pane's place). The compiler holds
/// the privacy; this holds the module, so a field made visible again and written from a road, or
/// a second module declaring a writer, is named here. And the foreground reading the façade lands
/// in its terminal — `DualPlaneSession::apply_foreground_program` and the probe request it spends,
/// `take_foreground_program_probe_request` — is reached in `bt-app` only by the façade's own
/// methods, so a road handed the terminal cannot write the reading past the façade's incarnation
/// check.
///
/// MUTATION: plant P1 of T-05-13 (make `wake` visible and clear it in `runtime::tabs::keep_face`),
/// and its row is named; plant P4 (a façade method that lends the terminal, and
/// `Runtime::apply_foreground_program_results` writing the reading through it), and the reading's
/// caller is named.
#[test]
fn the_session_facade_is_the_only_writer_of_its_mechanics() {
    let census = the_census();
    let strangers: Vec<String> = census
        .rows()
        .iter()
        .filter(|row| row.fact.starts_with("ShellSession.") || row.fact.starts_with("LaunchFacts."))
        .filter(|row| row.module != FACADE || !row.function.starts_with("ShellSession::"))
        .map(|row| {
            format!(
                "{} {} {}::{}",
                row.fact,
                row.column.name(),
                row.module,
                row.function
            )
        })
        .collect();
    assert!(
        strangers.is_empty(),
        "the session's mechanics written or lent outside the façade: {strangers:?}"
    );
    let replaced: Vec<String> = census
        .rows()
        .iter()
        .filter(|row| row.fact == "TerminalPane.session" && row.column.name() != "access")
        .map(|row| format!("{} {}::{}", row.column.name(), row.module, row.function))
        .collect();
    assert!(
        replaced.is_empty(),
        "a pane's session record written whole rather than lent: {replaced:?}"
    );
    assert!(
        census
            .rows()
            .iter()
            .any(|row| row.fact == "ShellSession.session" && row.module == FACADE),
        "the façade's own rows are found"
    );
    let callers = bt_app_callers();
    let pinned = [
        term("apply_foreground_program"),
        term("take_foreground_program_probe_request"),
    ];
    for (reading, door) in pinned.iter().zip([
        "session_domain::ShellSession::apply_foreground_answer",
        "session_domain::ShellSession::foreground_request_due",
    ]) {
        assert_eq!(
            callers.of(reading),
            [app(door)],
            "`{reading}` is written by the façade alone"
        );
    }
    let pinned: Vec<&str> = pinned.iter().map(String::as_str).collect();
    let unfollowed = callers.unfollowed_into(&pinned);
    assert!(
        unfollowed.is_empty(),
        "a call the graph cannot follow may write the foreground reading: {unfollowed:?}"
    );
}

/// RED (A15; Q37 — "a move changes the view binding, not the session") — **the session façade
/// holds no view binding.** The view side binds a seat to a session (the session-identity note's
/// §1, `view`), so no fact of `ShellSession` is a view, a seat, a tab, a window or a projection of
/// one: a pane's view (`TerminalPane.view`), its place in a tab and its window stay outside the
/// façade, and a move rebinds them without touching it.
///
/// MUTATION: plant P3 of T-05-13 (give `ShellSession` a `seat: SeatId`, set where the pane is
/// built), and the fact is named.
#[test]
fn the_session_facade_holds_no_view_binding() {
    const VIEW_TYPES: [&str; 7] = [
        "TermView",
        "SeatId",
        "TabId",
        "WindowId",
        "ViewportProjection",
        "LeafView",
        "TabState",
    ];
    let census = the_census();
    let facade: Vec<(&str, &str)> = census
        .facts()
        .iter()
        .filter(|fact| fact.fact.starts_with("ShellSession."))
        .map(|fact| (fact.fact.as_str(), fact.declared.as_str()))
        .collect();
    assert!(!facade.is_empty(), "the façade's facts are found");
    let bound: Vec<String> = facade
        .iter()
        .filter(|(_, declared)| VIEW_TYPES.iter().any(|view| declared.contains(view)))
        .map(|(fact, declared)| format!("{fact}: {declared}"))
        .collect();
    assert!(
        bound.is_empty(),
        "the session façade holds a view binding: {bound:?}"
    );
}

/// The session's parts that could write through a shared reference (A15 fix rounds): each is one
/// while a write of [`SHARED_PART_WRITES`] it owns takes `&self`, or while it lends such a part
/// ([`PARTS_LENT_INSIDE`]). `PtySession` writes, resizes, clears and drains its pseudoconsole
/// through `&self`; `PaneBirth` and `PasteHold` hold bytes in a `RefCell`; `LeafWake` rebinds
/// under a lock; a `PtyTarget` is a shared reference to the first three; `ShellLife` carries the
/// pseudoconsole and the birth; `DualPlaneSession` lends its `TerminalAdapter` (`terminal()`),
/// whose protocol replies wait in a queue behind a lock. A shared reference to one that writes
/// through it is a write, so the façade lends none — and a part whose writes all take `&mut self`
/// (the terminal model, since its reply drain does) may be lent for reading.
const PARTS_THAT_WRITE_THROUGH_SHARED: [&str; 8] = [
    "DualPlaneSession",
    "LeafWake",
    "PaneBirth",
    "PasteHold",
    "PtySession",
    "PtyTarget",
    "ShellLife",
    "TerminalAdapter",
];

/// The parts above that hold or lend another: a shared reference to the holder reaches the held
/// part's writes.
const PARTS_LENT_INSIDE: [(&str, &[&str]); 3] = [
    ("DualPlaneSession", &["TerminalAdapter"]),
    ("PtyTarget", &["PaneBirth", "PasteHold", "PtySession"]),
    ("ShellLife", &["PaneBirth", "PtySession"]),
];

/// The parts' writes, keyed as the call graph keys them: what they do to the part is a write
/// whatever the receiver, and whether that receiver is `&self` decides which parts may be lent.
const SHARED_PART_WRITES: [&str; 14] = [
    "bt-term crate::session::DualPlaneSession::take_pty_writes",
    "bt-term crate::adapter::TerminalAdapter::take_pty_writes",
    "bt-pty crate::PtySession::clear_host_buffer",
    "bt-pty crate::PtySession::read_output",
    "bt-pty crate::PtySession::read_output_slice",
    "bt-pty crate::PtySession::resize",
    "bt-pty crate::PtySession::write",
    "bt-pty crate::PtySession::write_with_reason",
    "bt-app crate::PaneBirth::hold",
    "bt-app crate::PaneBirth::deliver",
    "bt-app crate::clipboard_lane::PasteHold::hold",
    "bt-app crate::clipboard_lane::PasteHold::queue_paste",
    "bt-app crate::LeafWake::rebind",
    "bt-app crate::LeafWake::output",
];

/// The free functions that spend a part the façade hands them and nothing else: each is reached
/// only from the façade, so a write inside one is the façade's.
const FACADE_HELPERS: [&str; 5] = [
    "bt-app crate::commit_leaf_resize",
    "bt-app crate::pty_door::resize",
    "bt-app crate::runtime::clipboard::offer_pty_input",
    "bt-app crate::runtime::panes::deliver_held_input",
    "bt-app crate::runtime::terminal::write_pty_input",
];

/// Calls counted above that are not a session part's write, each with why. Held exact: a row
/// whose call is gone fails, so the list only shrinks.
const NOT_A_SESSION_PART: [(&str, &str, &str); 7] = [
    (
        "bt-app crate::LeafWake::output",
        "bt-app crate::create_leaf_session",
        "the wake is made before the session is, and handed to it by `born_with`",
    ),
    (
        "bt-pty crate::PtySession::write",
        "bt-app crate::shell_integration::profile_marks::lock",
        "an untyped `write` on a profile's lock file, a candidate by name only",
    ),
    (
        "bt-pty crate::PtySession::write",
        "bt-app crate::shell_integration::profile_runtime::carry_profile_lines",
        "an untyped `write` on a profile's text, a candidate by name only",
    ),
    (
        "bt-pty crate::PtySession::write",
        "bt-app crate::shell_integration::profile_runtime::operate_with",
        "an untyped `write` on a profile's file, a candidate by name only",
    ),
    (
        "bt-pty crate::PtySession::write",
        "bt-app crate::shell_integration::read_profile_for_edit",
        "an untyped `write` on a profile's file, a candidate by name only",
    ),
    (
        "bt-pty crate::PtySession::write",
        "bt-app crate::update_homes::sweep_recorded_homes",
        "an untyped `write` on the recorded homes' file, a candidate by name only",
    ),
    (
        "bt-pty crate::PtySession::write",
        "bt-app crate::action_log_file::<SystemDisk as ActionLogDisk>::open_log_file",
        "`OpenOptions::write` opening the agent action log's files, a candidate by name only",
    ),
];

/// The callers of `callee`, counting every edge the graph could not follow that names it as a
/// candidate: a write through a reference the rules do not type is a write all the same.
fn callers_counting_every_candidate(callers: &Callers, callee: &str) -> BTreeSet<String> {
    let mut out: BTreeSet<String> = callers.of(callee).into_iter().collect();
    out.extend(
        callers
            .unfollowed
            .iter()
            .filter(|edge| edge.candidates.iter().any(|candidate| candidate == callee))
            .map(|edge| edge.caller.clone()),
    );
    out
}

/// RED (A15 fix round; Codex review 2026-12-04 P1/P2) — **the façade lends no part that writes
/// through a shared reference.** Private fields alone do not keep the single writer: an accessor
/// returning `&ShellLife` lends the pseudoconsole, whose `resize` and `read_output_slice` write
/// through `&self`, and one returning `&PasteHold` or a `PtyTarget` lends a queue. So no method of
/// `ShellSession` a product build contains returns one of those parts (a test may read them),
/// whatever its name; the product reads them through observations and acts through named
/// operations. A part moved out of the pane (`take_shell_birth`, `take_paste_hold`) is no longer
/// the session's and is not a lend; a private method is the façade's own.
///
/// MUTATION: plant P6 of T-05-13 (lend `shell_life()` to the product again, and resize the
/// pseudoconsole through it from `Runtime::clear_pane_screen`), and the lend is named here and the
/// write in `every_write_through_a_shared_part_is_the_facades`. Plant P7 (the reply drain takes
/// `&self` again and `Runtime::clear_pane_screen` drains the replies through `terminal_model()`):
/// `terminal_model`'s `DualPlaneSession` is named here, and the drain's caller there.
#[test]
fn the_session_facade_lends_no_part_that_writes_through_a_shared_reference() {
    let writing = parts_writing_through_a_shared_reference();
    let index = Index::of_package("bt-app");
    let mut lends: Vec<String> = Vec::new();
    let mut methods = 0;
    for item in index.items() {
        if item.kind() != ItemKind::AssociatedFunction
            || item.type_owner() != Some("ShellSession")
            || item.variant().compilation() == Compilation::NeverInProduct
        {
            continue;
        }
        methods += 1;
        let declaration = index.text(item.declaration());
        // A private method is the façade's own, and lends nothing.
        if !declaration.contains("pub(crate) fn") && !declaration.contains("pub(crate) const fn") {
            continue;
        }
        let returned = returned_type(declaration, item.name());
        // A part taken off the pane (`take_shell_birth`, `take_paste_hold`) is moved out, not lent:
        // a lend is a borrow, a reference or a target that holds one.
        if !returned.contains('&') && !returned.contains("PtyTarget") {
            continue;
        }
        let named: BTreeSet<&str> = returned
            .split(|c: char| !(c.is_alphanumeric() || c == '_'))
            .collect();
        for part in &writing {
            if named.contains(part) {
                lends.push(format!("ShellSession::{} returns {part}", item.name()));
            }
        }
    }
    assert!(methods > 100, "the façade's methods are read ({methods})");
    assert!(
        lends.is_empty(),
        "a façade method lends a part that writes through a shared reference:\n{}",
        lends.join("\n")
    );
}

/// The parts of [`PARTS_THAT_WRITE_THROUGH_SHARED`] that write through a shared reference today:
/// the owner of a write of [`SHARED_PART_WRITES`] whose declaration takes `&self`, and every part
/// that lends one of those ([`PARTS_LENT_INSIDE`]), to a fixed point. Each write's receiver is
/// read from its package's own declaration, so a drain turned back to `&self` brings its part, and
/// every part that lends it, back into the guard.
fn parts_writing_through_a_shared_reference() -> BTreeSet<&'static str> {
    let mut writing: BTreeSet<&'static str> = BTreeSet::new();
    for write in SHARED_PART_WRITES {
        let (package, path) = write.split_once(' ').expect("a package and a path");
        let mut segments = path.rsplit("::");
        let (name, owner) = (
            segments.next().expect("a name"),
            segments.next().expect("an owner"),
        );
        assert!(
            PARTS_THAT_WRITE_THROUGH_SHARED.contains(&owner),
            "`{write}`'s owner is a listed part"
        );
        let index = Index::of_package(package);
        let receivers: Vec<&str> = index
            .items()
            .iter()
            .filter(|item| item.name() == name && item.type_owner() == Some(owner))
            .map(|item| receiver_of(index.text(item.declaration()), name))
            .collect();
        assert!(
            !receivers.is_empty() && receivers.iter().all(|receiver| !receiver.is_empty()),
            "`{write}` is a method its package declares, and its receiver is read"
        );
        if receivers.contains(&"&self") {
            writing.insert(owner);
        }
    }
    loop {
        let before = writing.len();
        for (holder, held) in PARTS_LENT_INSIDE {
            if held.iter().any(|part| writing.contains(part)) {
                writing.insert(holder);
            }
        }
        if writing.len() == before {
            return writing;
        }
    }
}

/// A method's receiver as written: `&self`, `&mut self`, `self`, or nothing for a function that
/// takes none.
fn receiver_of<'a>(declaration: &'a str, name: &str) -> &'a str {
    let Some(at) = declaration.find(&format!("fn {name}")) else {
        return "";
    };
    let Some(open) = declaration[at..].find('(').map(|offset| at + offset + 1) else {
        return "";
    };
    let parameters = declaration[open..].trim_start();
    ["&mut self", "&self", "mut self", "self"]
        .into_iter()
        .find(|receiver| parameters.starts_with(receiver))
        .map_or("", |receiver| &parameters[..receiver.len()])
}

/// What a function's declaration returns: the text after the parameter list's closing parenthesis,
/// or nothing for a function that returns `()`.
fn returned_type<'a>(declaration: &'a str, name: &str) -> &'a str {
    let Some(at) = declaration.find(&format!("fn {name}")) else {
        return "";
    };
    let Some(open) = declaration[at..].find('(').map(|offset| at + offset) else {
        return "";
    };
    let mut depth = 0usize;
    for (offset, c) in declaration[open..].char_indices() {
        match c {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    let rest = &declaration[open + offset + 1..];
                    return rest.trim_start().strip_prefix("->").unwrap_or("");
                }
            }
            _ => {}
        }
    }
    ""
}

/// RED (A15 fix round; Codex review 2026-12-04 P2) — **every write through a shared part is the
/// façade's.** Each `&self` write of a part ([`SHARED_PART_WRITES`]) is called in `bt-app` only
/// from a method of `ShellSession` in `session_domain`, or from a helper the façade alone calls
/// ([`FACADE_HELPERS`]), counting every edge the graph could not follow that names the write as a
/// candidate. This holds whatever reference the write went through, so it does not lean on the
/// fields' privacy: a part lent out and written is named here.
///
/// Two roads spend a hold the façade has *taken off* the pane ([`ShellSession::take_paste_hold`]):
/// `Runtime::advance_the_hold` and `Runtime::answer_paste_card` pop and push the taken
/// `PasteHold` and give it back; the hold is theirs while it is off, which is what makes a paste's
/// own bytes go straight to the shell, so `pop_front`/`push_front` are not in the list.
///
/// MUTATION: plant P6 of T-05-13 (`Runtime::clear_pane_screen` resizes the pseudoconsole through a
/// lent `shell_life()`), and `PtySession::resize`'s new caller is named; plant P7 (it drains the
/// protocol replies through `terminal_model()`), and `DualPlaneSession::take_pty_writes`'s.
#[test]
fn every_write_through_a_shared_part_is_the_facades() {
    let callers = bt_app_callers();
    let facade = app("session_domain::ShellSession::");
    let mut strays: Vec<String> = Vec::new();
    let mut excepted: BTreeSet<(&str, String)> = BTreeSet::new();
    for write in SHARED_PART_WRITES {
        let (package, path) = write.split_once(' ').expect("a package and a path");
        let mut segments = path.rsplit("::");
        let (name, owner) = (segments.next(), segments.next());
        assert!(
            Index::of_package(package)
                .items()
                .iter()
                .any(|item| Some(item.name()) == name && item.type_owner() == owner),
            "`{write}` is a method its package declares"
        );
        let mut pending: Vec<String> = callers_counting_every_candidate(&callers, write)
            .into_iter()
            .collect();
        let mut met: BTreeSet<String> = BTreeSet::new();
        while let Some(caller) = pending.pop() {
            if !met.insert(caller.clone()) || caller.starts_with(&facade) {
                continue;
            }
            if FACADE_HELPERS.contains(&caller.as_str()) {
                pending.extend(callers_counting_every_candidate(&callers, &caller));
                continue;
            }
            if NOT_A_SESSION_PART
                .iter()
                .any(|(part, road, _)| *part == write && *road == caller)
            {
                excepted.insert((write, caller));
                continue;
            }
            strays.push(format!("{write} <- {caller}"));
        }
    }
    let stale: Vec<&str> = NOT_A_SESSION_PART
        .iter()
        .filter(|(part, road, _)| !excepted.contains(&(*part, (*road).to_owned())))
        .map(|(_, road, _)| *road)
        .collect();
    assert!(
        stale.is_empty(),
        "rows of `NOT_A_SESSION_PART` no call needs: {stale:?}"
    );
    assert!(
        strays.is_empty(),
        "a part's write reached from outside the session façade:\n{}",
        strays.join("\n")
    );
}

// ── the runtime dependency map (J3) ───────────────────────────────────────

/// The lines the map's guard compares: all of them but the commit line the
/// generating script writes.
fn compared(text: &str) -> Vec<&str> {
    text.lines()
        .map(|line| line.trim_end_matches('\r'))
        .filter(|line| !line.starts_with(MEASURED_AT))
        .collect()
}

/// What differs between a committed file of the map and its rendering,
/// named by row.
fn map_differences(name: &str, committed: &str, rendered: &str) -> Vec<String> {
    let committed = compared(committed);
    let rendered = compared(rendered);
    let then: std::collections::BTreeSet<&str> = committed.iter().copied().collect();
    let now: std::collections::BTreeSet<&str> = rendered.iter().copied().collect();
    let mut out: Vec<String> = rendered
        .iter()
        .filter(|line| !then.contains(*line))
        .map(|line| format!("{name}: the code says a row the committed file does not: {line}"))
        .collect();
    out.extend(
        committed
            .iter()
            .filter(|line| !now.contains(*line))
            .map(|line| format!("{name}: the committed file says a row the code does not: {line}")),
    );
    if out.is_empty() && committed != rendered {
        out.push(format!("{name}: the same rows in another order"));
    }
    out
}

/// RED (J3) — **the committed runtime dependency map is the code's map**:
/// each of the four files under `docs/plans/design/runtime-dep-map/` equals
/// the rendering of `bt-app` at this tree, line for line, but for the line
/// naming the commit it was measured at. The renderings are left in
/// `target/depmap/` for `scripts/generate-runtime-dep-map.ps1` to copy.
///
/// MUTATION: change a count in one committed row of `doors.tsv` (or delete a
/// row), and this names the row on both sides.
#[test]
fn the_committed_runtime_dep_map_is_the_code() {
    let census = the_census();
    assert!(
        census.unparsed().is_empty(),
        "every declaration parses: {:#?}",
        census.unparsed()
    );
    let map = DependencyMap::of(census, Index::of_package("bt-app"));
    let out = workspace_root().join("target").join("depmap");
    std::fs::create_dir_all(&out).expect("target is writable");
    let committed_dir = workspace_root()
        .join("docs")
        .join("plans")
        .join("design")
        .join("runtime-dep-map");
    let mut found = Vec::new();
    for (name, rendered) in map.render() {
        std::fs::write(out.join(name), &rendered).expect("written");
        let committed = std::fs::read_to_string(committed_dir.join(name)).unwrap_or_default();
        found.extend(map_differences(name, &committed, &rendered));
    }
    assert!(
        found.is_empty(),
        "{} difference(s) between the committed runtime dependency map and the code; \
         regenerate it with scripts/generate-runtime-dep-map.ps1 (never edit a row by hand):\n{}",
        found.len(),
        found
            .iter()
            .take(40)
            .map(|line| format!("  {line}"))
            .collect::<Vec<_>>()
            .join("\n")
    );
}
