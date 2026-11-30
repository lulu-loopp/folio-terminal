//! **What is on the application menu bar** — one table, read against the
//! shortcut table and the window that has the keyboard (ticket M3-2,
//! `docs/DESIGN.md` §13.26).
//!
//! # Why the bar is a table here and an `NSMenu` over there
//!
//! Everything a reader reads on that bar is this crate's: the titles are
//! [`crate::i18n`]'s two columns and every key equivalent is a row of
//! [`crate::shortcuts::BINDINGS`] in the macOS dialect. `bt-platform` owns the
//! `NSMenu` and nothing else — see [`bt_platform::menu`], whose header says why
//! it takes a plan rather than a builder. So this file is the bar, and it is
//! **one constant** for the reason `BINDINGS` is: a second place that decides
//! what `Cmd+T` does is a second answer to a question with one.
//!
//! # Three kinds of row, and who answers each
//!
//! * **[`Row::Verb`]** — a row of the shortcut table, named by the stable id
//!   that table calls it by. Its **title and its chord are the row's**, never
//!   written again here: one name per verb is the rule
//!   [`crate::shortcuts::Shortcuts::accelerator`] was written to serve, because
//!   the menu and the hint card introduce a reader to the same verb twice and
//!   two names would make it two verbs. Pressing it parks the row's `Action` and
//!   the loop runs it through `run_shortcut` — the very function the chord
//!   reaches. [`Row::VerbAlways`] is the same row for a verb that belongs to
//!   the **application** rather than to a window — Quit, and nothing else
//!   today (RB-4): it wears the menu's own name, it is enabled with the desk
//!   empty, and it is dispatched before `main.rs`' menu landing looks for a
//!   window, because the state it is reached from is the one where there is
//!   none.
//! * **[`Row::Own`]** — something this product answers that has no row in that
//!   table. Help is the only one.
//! * **[`Row::Standard`]** — one of AppKit's own selectors, sent with no target,
//!   so the responder chain answers. This process never hears about them, which
//!   is the point: a text field in a sheet keeps its own Copy and a window keeps
//!   its own Minimize. [`Row::StandardKeyed`] is the same row wearing the key
//!   every application on this platform gives it (`Cmd+H`, `Option+Cmd+H`).
//!
//! # Which rows print a key, and why it is not all of them
//!
//! **AppKit answers a menu key equivalent before `keyDown:`.** That is what this
//! ticket is *for* — §13.16 ⑤ records that a chord typed into a live composition
//! never reaches this application, because winit hands the key to
//! `interpretKeyEvents:` — and it is also a claim on the key from every other
//! surface on the screen, the terminal's child included.
//!
//! The first draft leaned on the enabled flag to make that claim conditional:
//! grey the row out of scope, and the press falls through. **It does not.**
//! Measured on the Mac, 2026-09-12, in `tests/macos_menu_bar.rs`: a greyed row
//! does not run its verb — and `performKeyEquivalent:` still answers `YES`, so
//! the press is **swallowed**. A scoped row with a key equivalent would
//! therefore take `Cmd+S` away from a shell and give it to nobody.
//!
//! So the rule is the one that does not depend on that: **a row prints its key
//! only when it is in force everywhere** ([`Scope::Window`]). Every other row is
//! on the bar, and clickable, and greyed when it cannot act — but its chord is
//! left to `keyDown:` and `Shortcuts::lookup`, which is where the scope has
//! always been decided and is the one place that can decide it. `Ctrl+S`'s
//! ruling is untouched: with the keyboard anywhere but a preview the key is
//! still the child's, and the bar is not what changed that.
//!
//! The enabled flag stays, and it is still `Scope::holds` asked of the window
//! with the keyboard: a greyed row is one a reader can see cannot act, and —
//! measured above — one that will not act if pressed.

use bt_platform::menu::{
    AppMenuAction, DockRow, MenuAction, MenuChoice, MenuChord, MenuEntry, MenuItem, MenuKey,
    MenuList, MenuNamedKey, MenuPlan, MenuRole, StandardMenuAction,
};
use winit::keyboard::{ModifiersState, NamedKey};

use crate::i18n::Text;
use crate::shortcuts::{Chord, ChordKey, Focus, Scope, Shortcuts};

/// The title a menu on the bar wears.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum BarTitle {
    /// **The product's name, untranslated.** AppKit draws the first menu's title
    /// in bold out of the bundle anyway; this is what it is called before it
    /// gets there, and a name is the same word in both columns.
    AppName,
    Words(Text),
}

/// One row of one menu, before it has been read against the shortcut table.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Row {
    /// A row of [`crate::shortcuts::BINDINGS`], by its stable id.
    Verb(&'static str),
    /// **A verb of the table that belongs to the application and not to a
    /// window**, in force with the desk empty — and the one shape that wears
    /// the **menu's** name instead of the table's.
    ///
    /// The two properties travel together here because the same row has both.
    /// Three rows of the application menu name the application — `About Folio`,
    /// `Hide Folio`, `Quit Folio` — because that is what every application menu
    /// on this platform is, and the one row of the three that is a verb of the
    /// table cannot read `Quit` alone without being the one row a reader stops
    /// at. It is the *name* that differs and nothing else: the verb, the chord
    /// and the scope are still the row's.
    ///
    /// One row is this today and it is Quit (RB-4, ruled 2026-09-15). The
    /// distinction is the row's own nature rather than its id, because it is a
    /// *fact about the verb*: closing the last window is the ordinary resting
    /// state of this application on this platform (M3-1), and a verb that ends
    /// the application is one a reader may reach from it. A second row with the
    /// same property — an About panel of this product's, a Check for updates —
    /// says so here rather than adding a second patch.
    ///
    /// [`Row::Own`] is the neighbouring shape and is not this: those are verbs
    /// with no row in the shortcut table at all, so they carry no chord and no
    /// scope. This one is a row of `BINDINGS` in every other respect — the
    /// verb, the chord and the title all still come from the table.
    ///
    /// **There was a `VerbNamed` beside this** — the naming without the
    /// application-wide part — and it was deleted on 2026-09-15, when Quit,
    /// the only row that had ever been one, moved here. A variant nothing
    /// constructs is dead code whatever shape it reserves for later, and
    /// `clippy -D warnings` says so; the row that wants the naming without the
    /// rest brings it back, with its own name, on the day it exists.
    VerbAlways(&'static str, Text),
    /// A verb of this product's that has no row in that table.
    Own(Text, AppMenuAction),
    /// A row AppKit answers through the responder chain.
    Standard(Text, StandardMenuAction),
    /// **A row AppKit answers, with the key every application on this platform
    /// gives it** (0.4.11 row 14, T-MACOS-HIDE-SHORTCUT).
    ///
    /// AppKit fills in a key for some of its own selectors by itself: the menu
    /// handed over as `windowsMenu` comes back with `Cmd+M` on Minimize
    /// (`docs/DESIGN.md` §13.26 ⑦″). It does nothing of the kind for the
    /// application menu, which this product builds from a plan rather than from
    /// a nib, so `Hide Folio` and `Hide Others` stood on the bar with no key and
    /// `Cmd+H` did nothing. The key is the platform's convention for the
    /// selector rather than a verb of [`crate::shortcuts::BINDINGS`]: it is not on
    /// the shortcuts page, it is not rebindable, and the press never reaches
    /// this process — AppKit answers it before `keyDown:`, which is why
    /// `no_platform_key_is_a_chord_of_the_table` holds the table clear of it.
    StandardKeyed(Text, StandardMenuAction, &'static Chord),
    Rule,
    /// The system's Services submenu; Folio's own entry in it is M4-9's.
    Services,
}

/// One menu on the bar.
struct Bar {
    title: BarTitle,
    role: MenuRole,
    rows: &'static [Row],
}

/// `Hide Folio`'s key, `Cmd+H` — see [`Row::StandardKeyed`].
const HIDE_KEY: Chord = Chord {
    modifiers: ModifiersState::SUPER,
    key: ChordKey::Character(std::borrow::Cow::Borrowed("h")),
};

/// `Hide Others`' key, `Option+Cmd+H` — see [`Row::StandardKeyed`].
const HIDE_OTHERS_KEY: Chord = Chord {
    modifiers: ModifiersState::SUPER.union(ModifiersState::ALT),
    key: ChordKey::Character(std::borrow::Cow::Borrowed("h")),
};

/// **The bar, left to right.**
///
/// The order and the grouping are the platform's rather than this product's: a
/// reader opens Folio's File menu having opened forty others, and a bar that
/// put Quit somewhere new would be the one bar they have to learn.
const BAR: &[Bar] = &[
    Bar {
        title: BarTitle::AppName,
        role: MenuRole::Application,
        rows: &[
            Row::Standard(Text::MenuAboutFolio, StandardMenuAction::AboutPanel),
            Row::Rule,
            // The one row of this menu that is a verb of the table, and it keeps
            // the table's own name — `Settings`, which is what the gear's
            // tooltip and the shortcuts page both say.
            Row::Verb("open-settings"),
            Row::Rule,
            Row::Services,
            Row::Rule,
            Row::StandardKeyed(Text::MenuHideFolio, StandardMenuAction::Hide, &HIDE_KEY),
            Row::StandardKeyed(
                Text::MenuHideOthers,
                StandardMenuAction::HideOthers,
                &HIDE_OTHERS_KEY,
            ),
            // No key: `Show All` has none in any application's menu.
            Row::Standard(Text::MenuShowAll, StandardMenuAction::ShowAll),
            Row::Rule,
            // **This product's quit row and not `terminate:`** (§13.13 ⑤, X-4's
            // rule). What AppKit's own Quit item does is end the process where
            // it stands, past the session document and past every window's place
            // in Recent; X-3 measured exactly that. The title is the menu's
            // because the platform's is `Quit Folio` and the table's row is
            // called `Quit`.
            //
            // **And it is the one row of the bar that needs no window** (RB-4,
            // ruled 2026-09-15). See [`Row::VerbAlways`].
            Row::VerbAlways("quit", Text::MenuQuitFolio),
        ],
    },
    Bar {
        title: BarTitle::Words(Text::MenuBarFile),
        role: MenuRole::Plain,
        rows: &[
            Row::Verb("new-tab"),
            Row::Verb("new-window"),
            Row::Rule,
            Row::Verb("save-preview"),
            Row::Rule,
            // `Cmd+W` is this window's close-pane row, whose own chain ends in
            // the window leaving: the last pane of a tab closes the tab and the
            // last tab hands off to the window's shut flow. So the row below it
            // is the *other* verb — the whole window, now — and it takes no
            // chord, because the platform's `Cmd+W` is already spent one line up.
            Row::Verb("close-pane"),
            Row::Standard(Text::MenuCloseWindow, StandardMenuAction::CloseWindow),
        ],
    },
    Bar {
        title: BarTitle::Words(Text::MenuBarEdit),
        role: MenuRole::Plain,
        rows: &[
            // **The six that AppKit answers, and they carry no chord.** See
            // `NOT_ON_THE_BAR` for the whole of the reason; the short form is
            // that `Cmd+C` and `Cmd+V` are `input.rs` predicates rather than
            // rows of the table, and a key equivalent here would take them off
            // the terminal that M1-7 gave them to.
            //
            // **Two of the six now have a floor under the chain, and they are
            // still these rows** (T-MAC-EDIT-CLIPBOARD): `copy:` and `paste:`
            // reach the application delegate when nothing above it answered,
            // and [`clipboard_seat`] decides what they act on. Nothing here
            // changes, and that is the design rather than an omission — a
            // `Row::Verb` would claim the chord and a target of our own would
            // take the verb off the page in a web pane that ought to win.
            Row::Standard(Text::MenuUndo, StandardMenuAction::Undo),
            Row::Standard(Text::MenuRedo, StandardMenuAction::Redo),
            Row::Rule,
            Row::Standard(Text::MenuCut, StandardMenuAction::Cut),
            Row::Standard(Text::MenuCopy, StandardMenuAction::Copy),
            Row::Standard(Text::MenuPaste, StandardMenuAction::Paste),
            Row::Standard(Text::MenuSelectAll, StandardMenuAction::SelectAll),
            Row::Rule,
            Row::Verb("open-search"),
            Row::Verb("next-match"),
            Row::Verb("prev-match"),
        ],
    },
    Bar {
        title: BarTitle::Words(Text::MenuBarView),
        role: MenuRole::Plain,
        rows: &[
            Row::Verb("focus-mode"),
            Row::Verb("zoom-pane"),
            Row::Rule,
            Row::Verb("files-pane"),
            Row::Verb("git-page"),
            Row::Rule,
            Row::Verb("split-vertical"),
            Row::Verb("split-horizontal"),
            Row::Verb("duplicate-pane-split"),
            Row::Rule,
            Row::Verb("command-palette"),
            Row::Verb("window-address"),
            Row::Verb("web-address"),
            Row::Verb("web-devtools"),
            Row::Rule,
            Row::Verb("prev-command-mark"),
            Row::Verb("next-command-mark"),
        ],
    },
    Bar {
        title: BarTitle::Words(Text::MenuBarWindow),
        role: MenuRole::Windows,
        rows: &[
            Row::Standard(Text::Minimize, StandardMenuAction::Minimize),
            Row::Standard(Text::MenuZoomWindow, StandardMenuAction::ZoomWindow),
            Row::Rule,
            Row::Verb("next-tab"),
            Row::Verb("prev-tab"),
            Row::Verb("reopen-closed"),
            Row::Verb("jump-attention"),
            Row::Rule,
            Row::Standard(
                Text::MenuBringAllToFront,
                StandardMenuAction::BringAllToFront,
            ),
            // AppKit appends the list of open windows below this, which is what
            // `MenuRole::Windows` asks it to do. A list this product kept itself
            // would be a second answer to which windows there are.
        ],
    },
    Bar {
        title: BarTitle::Words(Text::MenuBarHelp),
        role: MenuRole::Plain,
        rows: &[Row::Own(Text::MenuFolioHelp, AppMenuAction::Help)],
    },
];

/// **What the Dock tile's menu carries**, above the rows AppKit puts on every
/// application's (T-MAC-DOCKMENU, `docs/DESIGN.md` §13.50).
///
/// Two verbs, named by the same stable ids the bar names them by, so that the
/// Dock and the File menu cannot come to call one verb two things — a Dock row's
/// title is `BINDINGS`' own, read through the same `Shortcuts::row` the bar
/// reads it through, which is this file's whole rule applied one surface along.
///
/// **Why these two and nothing else.** A Dock menu is opened by a reader who is
/// *not in Folio*: they are in another application, or looking at an empty desk
/// with Folio sitting in the Dock after its last window closed (M3-1). So the
/// only rows that belong on it are the ones that answer "give me somewhere to
/// work" — and both of these do, from either state. Everything else on the bar
/// needs a window to act on, and a Dock row that greys itself is a row that
/// looks like an offer and is not one.
///
/// **What was considered and left off**, because the ticket's own example is
/// Terminal.app and it offers three rows rather than two:
///
/// * `New command…` and `New remote connection…` are Terminal's verbs and Folio
///   has neither. A row that opened something else under one of those names
///   would be a promise this product does not keep;
/// * `Settings` is on the application menu and reachable from any window. It
///   needs Folio to be frontmost to be any use, which is the one thing a reader
///   opening this menu has said they are not;
/// * the window list, *Options*, *Show All Windows*, *Hide* and *Quit* are
///   **AppKit's own** and appear under these two without being asked for. Folio
///   writing its own would be a second answer to a question the system has
///   already answered — the same ruling `MenuRole::Windows` stands on.
const DOCK: &[&str] = &["new-window", "new-tab"];

/// **The rows of the shortcut table that hold a macOS chord and are deliberately
/// not on the bar.**
///
/// Listed by hand, with the reason beside each, which is what
/// `every_mac_chord_is_on_the_bar_or_named_here` promises: a row that grows a
/// chord and reaches neither the bar nor this list is a verb the menu quietly
/// stopped offering.
#[cfg(test)]
const NOT_ON_THE_BAR: &[(&str, &str)] = &[
    // **The nine tab ordinals.** They are one folded family everywhere else a
    // reader meets them — one line on the shortcuts page, one line on the hint
    // card — and a menu has no fold: nine rows reading `Go to tab 1` … `Go to
    // tab 9` would stand directly above the Window menu's real list of open
    // windows, which is AppKit's and is the answer to the question those nine
    // rows look like they are answering.
    (
        "goto-tab-1",
        "one of nine ordinals; the Window menu's real list is AppKit's",
    ),
    ("goto-tab-2", "as goto-tab-1"),
    ("goto-tab-3", "as goto-tab-1"),
    ("goto-tab-4", "as goto-tab-1"),
    ("goto-tab-5", "as goto-tab-1"),
    ("goto-tab-6", "as goto-tab-1"),
    ("goto-tab-7", "as goto-tab-1"),
    ("goto-tab-8", "as goto-tab-1"),
    ("goto-tab-9", "as goto-tab-1"),
    // **Escape, and the row is not on the bar at all rather than on it without
    // a key.** `close-search` is scoped, so the rule in `verb_entry` would
    // already refuse it a key equivalent — and the whole of what the row would
    // then be is a menu line reading `Close search`, which is the one rung of
    // §7.1.5's Escape ladder a reader would meet as a *menu item*. The ladder is
    // this window's own: every rung of it (a menu, a float, a drag, a
    // composition being cancelled) is raised long before the shortcut table is
    // asked, and none of the others is on a menu either. The capsule's own rung
    // already answers this press.
    (
        "close-search",
        "its key is Escape, and §7.1.5's ladder answers that press before the table is asked",
    ),
    // **The preview buffer's undo and redo**, and the Edit menu is the wrong
    // place for them rather than the right place they have not reached yet.
    // The menu's Undo is whatever holds the keyboard — a field in a sheet, a
    // form on a page — and these two are a *document of this window's*, scoped
    // to `PreviewDocument`. A menu row carrying them would answer a field's
    // `Cmd+Z` with the document's undo, because a key equivalent is answered
    // before `keyDown:`. Edit's two rows are AppKit's own selectors instead
    // (`EDIT_ROWS_APPKIT_ANSWERS`), and these two go on answering their own
    // chord through `keyDown:` exactly as they do today.
    (
        "undo-preview",
        "the preview buffer's undo; the Edit menu's Undo is the first responder's",
    ),
    ("redo-preview", "as undo-preview"),
    // **The pane's text size** (ticket 37). No menu row is ruled for them: the owner's ruling
    // names the three keys and the pane head's mark, and nothing else. The question of a View
    // menu row is recorded in ticket 37's report rather than answered here.
    (
        "text-larger",
        "no menu row is ruled; the keys and the pane head's mark are the doors",
    ),
    ("text-smaller", "as text-larger"),
    ("text-actual-size", "as text-larger"),
    // **The summon.** Its chord is registered with the system (M4-8, Carbon
    // `RegisterEventHotKey`) so that it fires while another app is frontmost,
    // which is the whole point of it; the menu bar is only shown while Folio
    // is frontmost, where the chord is already answered by the hotkey itself.
    // A row would advertise a verb that the bar can never be the one to fire.
    (
        "summon-quake",
        "a system-wide hotkey (M4-8); it fires when Folio is not frontmost, where there is no bar",
    ),
];

/// **The chords the Edit menu does not print, and why not yet.**
///
/// Cut, Copy, Paste and Select All are not rows of the shortcut table at all:
/// the clipboard pair lives in `input.rs` as two predicates
/// (`is_copy_shortcut`, `is_paste_shortcut`), which the port's own plan §4.7
/// names as the thing `BINDINGS` does not cover. So there is no mac column to
/// read a key equivalent out of — and writing `Cmd+C` here by hand would be the
/// one thing this ticket's pin forbids, *and* would take the chord off the
/// terminal: AppKit answers a key equivalent before `keyDown:`, so `Cmd+C` on a
/// selection would stop reaching `should_copy_selection` the day this shipped.
///
/// Undo and Redo are the same decision arrived at from the other side. The table
/// *does* have them — `undo-preview` and `redo-preview` — but they are the
/// **preview buffer's** undo, scoped to a document this window is showing, and
/// the Edit menu's Undo is whatever holds the keyboard: a text field in a sheet,
/// a page's own form. Binding the row to the table's verb would answer the
/// field's `Cmd+Z` with the document's undo. So all six are AppKit's, with no
/// chord, and the two table rows keep answering their own chord through
/// `keyDown:` exactly as they do today.
///
/// What that cost, written down rather than hidden, was: **Edit ▸ Copy with the
/// keyboard on a terminal did nothing**, because nothing in the responder chain
/// under winit's view implements `copy:`. That half is delivered
/// (T-MAC-EDIT-CLIPBOARD, `docs/DESIGN.md` §13.26 ⑨) and **none of it is on this
/// constant**: the seat for Folio's answer is a responder at the *end* of that
/// chain — the application delegate's object — so the rows are unchanged, the
/// chord is still unclaimed, and a real text responder still answers first by
/// standing earlier in the walk. What decides what a declined `copy:` acts on is
/// [`clipboard_seat`], below.
///
/// **Cut, Select All, Undo and Redo keep no floor**, and that is a ruling rather
/// than four verbs left for later. Cutting is an edit and a terminal's
/// scrollback is not editable; `Select All` over a grid would have to mean the
/// whole of a scrollback this product has no verb for; and Undo is the paragraph
/// above — the Edit menu's Undo is whatever holds the keyboard, and the two
/// table rows that could answer it are a *document's*, which is why they are in
/// `NOT_ON_THE_BAR`. A floor under a verb this product does not have would be a
/// row that looks like an offer and is not one.
#[cfg(test)]
const EDIT_ROWS_APPKIT_ANSWERS: &[StandardMenuAction] = &[
    StandardMenuAction::Undo,
    StandardMenuAction::Redo,
    StandardMenuAction::Cut,
    StandardMenuAction::Copy,
    StandardMenuAction::Paste,
    StandardMenuAction::SelectAll,
];

/// The named key a menu can print for a chord that names one.
///
/// `None` for a key outside the small set `bt_platform::menu` can spell — see
/// [`MenuNamedKey`], whose own note says what that costs and does not: the chord
/// still reaches `keyDown:` and the table still answers it.
const fn named_key(key: NamedKey) -> Option<MenuNamedKey> {
    Some(match key {
        NamedKey::ArrowUp => MenuNamedKey::ArrowUp,
        NamedKey::ArrowDown => MenuNamedKey::ArrowDown,
        NamedKey::ArrowLeft => MenuNamedKey::ArrowLeft,
        NamedKey::ArrowRight => MenuNamedKey::ArrowRight,
        NamedKey::Enter => MenuNamedKey::Enter,
        NamedKey::Escape => MenuNamedKey::Escape,
        NamedKey::Tab => MenuNamedKey::Tab,
        NamedKey::Space => MenuNamedKey::Space,
        NamedKey::Backspace => MenuNamedKey::Backspace,
        NamedKey::Delete => MenuNamedKey::Delete,
        NamedKey::Home => MenuNamedKey::Home,
        NamedKey::End => MenuNamedKey::End,
        NamedKey::PageUp => MenuNamedKey::PageUp,
        NamedKey::PageDown => MenuNamedKey::PageDown,
        NamedKey::F1 => MenuNamedKey::Function(1),
        NamedKey::F2 => MenuNamedKey::Function(2),
        NamedKey::F3 => MenuNamedKey::Function(3),
        NamedKey::F4 => MenuNamedKey::Function(4),
        NamedKey::F5 => MenuNamedKey::Function(5),
        NamedKey::F6 => MenuNamedKey::Function(6),
        NamedKey::F7 => MenuNamedKey::Function(7),
        NamedKey::F8 => MenuNamedKey::Function(8),
        NamedKey::F9 => MenuNamedKey::Function(9),
        NamedKey::F10 => MenuNamedKey::Function(10),
        NamedKey::F11 => MenuNamedKey::Function(11),
        NamedKey::F12 => MenuNamedKey::Function(12),
        _ => return None,
    })
}

/// **One chord of the table, as the bar prints it.**
///
/// The modifiers cross one for one — winit's fourth modifier is `SUPER` on every
/// platform and the keyboard it is printed on decides what it is called
/// (`shortcuts::CMD`'s own note), and on this platform it is Command. The key is
/// the character the table wrote, unshifted, which is what AppKit wants beside a
/// mask that carries the Shift.
#[must_use]
pub(crate) fn menu_chord(chord: &Chord) -> Option<MenuChord> {
    let key = match &chord.key {
        ChordKey::Character(text) if !text.is_empty() => MenuKey::Character(text.to_string()),
        ChordKey::Character(_) => return None,
        ChordKey::Named(named) => MenuKey::Named(named_key(*named)?),
    };
    Some(MenuChord {
        command: chord.modifiers.contains(ModifiersState::SUPER),
        shift: chord.modifiers.contains(ModifiersState::SHIFT),
        option: chord.modifiers.contains(ModifiersState::ALT),
        control: chord.modifiers.contains(ModifiersState::CONTROL),
        key,
    })
}

/// **The bar as it stands right now**, for this table and this keyboard.
///
/// `focus` is the frontmost window's — `None` when there is no window at all,
/// which is a state this product only reaches on macOS (§8 Q10) and which every
/// verb row answers the same way: disabled, because there is nothing to do a
/// verb *to*, and the door that makes a window again is the application
/// delegate's reopen (M3-1). The rows AppKit answers stay enabled throughout;
/// the responder chain is what decides whether they do anything, and it decides
/// that whether this product has an opinion or not.
#[must_use]
pub(crate) fn plan(shortcuts: &Shortcuts, focus: Option<Focus>) -> MenuPlan {
    MenuPlan {
        menus: BAR
            .iter()
            .map(|bar| MenuList {
                title: match bar.title {
                    BarTitle::AppName => crate::APP_NAME,
                    BarTitle::Words(text) => text.text(),
                },
                role: bar.role,
                entries: bar
                    .rows
                    .iter()
                    .map(|row| entry(*row, shortcuts, focus))
                    .collect(),
            })
            .collect(),
        dock: dock_rows(shortcuts),
    }
}

/// **The Dock tile's rows** (T-MAC-DOCKMENU).
///
/// `focus` is not an argument and that is the ruling rather than an oversight:
/// every row of this menu is in force from every state this application can be
/// in, including the one with no window at all, so there is nothing for the
/// keyboard's whereabouts to decide. See [`DOCK`] for why only rows of that kind
/// are on it.
///
/// The titles are the shortcut table's, exactly as the bar's are, which is what
/// makes the Dock menu and the File menu say the same word for the same verb in
/// whichever language the reader has chosen.
fn dock_rows(shortcuts: &Shortcuts) -> Vec<DockRow> {
    DOCK.iter()
        .copied()
        .map(|id| DockRow {
            // A row this build does not know cannot happen —
            // `every_verb_on_the_bar_names_a_row` holds this list to `BINDINGS`
            // as well as the bar's — and the fallback is the id rather than a
            // panic for `verb_entry`'s reason: a menu is drawn on a frame.
            title: shortcuts.row(id).map_or(id, |row| row.title.text()),
            choice: MenuChoice::Verb(id),
        })
        .collect()
}

/// One row of the constant, read against the table and the keyboard.
fn entry(row: Row, shortcuts: &Shortcuts, focus: Option<Focus>) -> MenuEntry {
    match row {
        Row::Rule => MenuEntry::Separator,
        Row::Services => MenuEntry::Services {
            title: Text::MenuServices.text(),
        },
        Row::Standard(title, what) => MenuEntry::Item(MenuItem {
            title: title.text(),
            action: MenuAction::Standard(what),
            chord: None,
            enabled: true,
        }),
        Row::StandardKeyed(title, what, key) => MenuEntry::Item(MenuItem {
            title: title.text(),
            action: MenuAction::Standard(what),
            chord: menu_chord(key),
            enabled: true,
        }),
        Row::Own(title, what) => MenuEntry::Item(MenuItem {
            title: title.text(),
            action: MenuAction::Application(what),
            chord: None,
            // Help opens a page and needs no window to do it, so it is the one
            // row of this product's that answers with every window closed.
            enabled: true,
        }),
        Row::Verb(id) => verb_entry(id, None, WhatItNeeds::AWindow, shortcuts, focus),
        Row::VerbAlways(id, title) => {
            verb_entry(id, Some(title), WhatItNeeds::Nothing, shortcuts, focus)
        }
    }
}

/// **What has to be standing before a verb row can be chosen**, which is the
/// whole of what decides its enabled flag.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum WhatItNeeds {
    /// A window with the keyboard, holding the row's own scope. Every verb row
    /// of the bar but one.
    AWindow,
    /// **Nothing at all**: the verb is the application's and runs with the desk
    /// empty. See [`Row::VerbAlways`].
    Nothing,
}

/// One row of the shortcut table, as the bar draws it.
fn verb_entry(
    id: &'static str,
    name: Option<Text>,
    needs: WhatItNeeds,
    shortcuts: &Shortcuts,
    focus: Option<Focus>,
) -> MenuEntry {
    let binding = shortcuts.row(id);
    MenuEntry::Item(MenuItem {
        // A row this build does not know is a row with no title, and it cannot
        // happen: `every_verb_on_the_bar_names_a_row` holds the constant to
        // `BINDINGS`. The fallback is the id rather than a panic because a menu
        // is drawn on a frame and a frame may not be the place this product
        // finds out.
        title: name.map_or_else(|| binding.map_or(id, |row| row.title.text()), Text::text),
        action: MenuAction::Verb(id),
        // **Only a row in force everywhere prints its key.** See
        // `a_scoped_row_prints_no_key` for the measurement that decided it: a
        // greyed item does not run its verb, and it still *swallows* the press.
        chord: binding
            .filter(|row| row.scope == Scope::Window)
            .and_then(|row| row.chord.as_ref())
            .and_then(menu_chord),
        // **A row that needs nothing is enabled with nothing standing**, and
        // that is not a special case bolted onto the line below it — it is the
        // question the line below asks, answered for a row whose answer does not
        // depend on a window. With no window there is nothing to do a *window*
        // verb to; Quit is not a window verb (RB-4).
        enabled: match needs {
            WhatItNeeds::Nothing => true,
            WhatItNeeds::AWindow => {
                focus.is_some_and(|focus| binding.is_some_and(|row| row.scope.holds(focus)))
            }
        },
    })
}

/// **Whether a verb is the application's rather than a window's** — asked of
/// [`BAR`] itself, so that the bar's own statement of it is the only one (RB-4).
///
/// `main.rs`'s menu landing asks this before it looks for a window: a row that
/// needs none must not be dropped because there is none. See
/// [`Row::VerbAlways`] for what the property is and why it is the row's rather
/// than an id's.
#[must_use]
pub(crate) fn is_an_application_verb(id: &str) -> bool {
    BAR.iter()
        .flat_map(|bar| bar.rows)
        .any(|row| matches!(row, Row::VerbAlways(named, _) if *named == id))
}

// ── Edit ▸ Copy and Paste, once the responder chain has declined them ───────

/// **What the window looks like to the Edit menu's two clipboard rows**
/// (T-MAC-EDIT-CLIPBOARD, `docs/DESIGN.md` §13.26 ⑨).
///
/// Two facts and no more, because the question is narrow: the press has already
/// been through AppKit's responder chain and nothing there wanted it, so
/// everything that is a real text responder — a page in a web pane, a field in a
/// sheet, an open panel's search box — has already answered and this decision
/// was never reached. What is left to decide is which of **Folio's own**
/// surfaces the verb belongs to, and that is the same question
/// `Runtime::keyboard_input` answers for a `Cmd+C` at the rung where it asks it.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct ClipboardFocus {
    /// **Something is holding the keyboard outright**: a card, the dirty gate,
    /// the settings dialog, the name editor, or one of the five popups that
    /// answer their own keys and let nothing past — the palette among them.
    ///
    /// Every one of those stands **above** the clipboard rung in
    /// `keyboard_input`, so a `Cmd+V` typed now would not reach a shell either.
    pub swallowing: bool,
    /// **The one-line text field that holds the keyboard**, if one does
    /// (B-AUDIT-046 RT-1) — read off the keyboard's own ladder by
    /// `text_field_holding`, never listed here.
    pub field: Option<crate::TextFieldSeat>,
    /// The preview document has the keyboard and is editable, which is the one
    /// condition the clipboard rung itself forks on (`editing`).
    pub preview_edit: bool,
    /// **The shell holds the keyboard** — the ladder's bottom rung
    /// (`ime_owner(keyboard_owner()) == ImeOwner::Shell`), the one owner that
    /// has a PTY. A files column, a read-only preview or a switcher popup
    /// holding the keyboard is not the shell, and a paste typed over one of
    /// them has no business in the terminal behind it (T-HARDCODE-047 slice 2,
    /// census #22).
    pub shell: bool,
}

/// **Who answers Edit ▸ Copy and Edit ▸ Paste.**
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ClipboardSeat {
    /// **Nobody**, and it is an answer rather than a gap. With the palette up,
    /// a menu row that pasted would paste into the shell *behind* the box the
    /// reader is typing in — which is the leak
    /// `nothing_leaks_past_the_palette_to_the_shell` exists to refuse, arriving
    /// by a second door. A verb that has nowhere right to go does nothing.
    Nobody,
    /// **The preview document being edited** — its selection out, the
    /// pasteboard in with the file's own line breaks, through the same two
    /// functions the editor's own `Cmd+C` and `Cmd+V` reach.
    PreviewDocument,
    /// **A one-line text field of this window's** — the find bar, the graph's
    /// search, the tab-name editor, the git prompt, the palette or a settings
    /// field. Only a paste answers this ([`paste_seat`]): the clipboard's text
    /// goes into the field through its own insert, and never into the shell the
    /// field is standing on (B-AUDIT-046 RT-1).
    Field(crate::TextFieldSeat),
    /// **The focused terminal pane** — the view selection onto the pasteboard,
    /// and the pasteboard into the child through `paste_from_clipboard`, which
    /// is the path a `Cmd+V` keystroke takes today: one sanitiser, one
    /// bracketing rule, one writer.
    Terminal,
}

/// **The routing decision, and it is the keyboard's own ladder read for one
/// press** (T-MAC-EDIT-CLIPBOARD).
///
/// Deliberately a function of two booleans rather than of the window: what it
/// has to agree with is `Runtime::keyboard_input`, where the same two questions
/// are asked in the same order — everything that swallows a key swallows this
/// one, then the preview's edit focus forks the rung, and below that is the
/// terminal. A decision written against the window would be a second reading of
/// that ladder; written against its answers, it can be checked here and pinned
/// against the ladder's own source text by
/// `every_surface_the_menu_defers_to_stands_above_the_clipboard_rung`.
#[must_use]
pub(crate) const fn clipboard_seat(focus: ClipboardFocus) -> ClipboardSeat {
    if focus.swallowing {
        ClipboardSeat::Nobody
    } else if focus.preview_edit {
        ClipboardSeat::PreviewDocument
    } else {
        ClipboardSeat::Terminal
    }
}

/// **Who answers a paste** — the keystroke's (`Ctrl+V`, `Shift+Insert`,
/// `Cmd+V`) and Edit ▸ Paste's alike (B-AUDIT-046 RT-1).
///
/// A text field holding the keyboard owns the paste, whatever else is true:
/// the field is what the reader is typing into, and the terminal behind a find
/// bar or a graph search is exactly the shell a paste must not reach. Below
/// that it is [`clipboard_seat`]'s answer, which is the copy's too — **except
/// that the terminal takes a paste only while the shell holds the keyboard**
/// (T-HARDCODE-047 slice 2, census #22). A paste is text written into a child,
/// the same as typing, so it goes where typing goes: a files column, a
/// read-only preview and a switcher popup each take every typed character
/// themselves, and a paste over one of them reaches nobody rather than the
/// shell standing behind it.
///
/// Copy is not changed by this: a field that holds the keyboard has its own
/// copy chord where it has one, and Edit ▸ Copy keeps [`clipboard_seat`].
#[must_use]
pub(crate) const fn paste_seat(focus: ClipboardFocus) -> ClipboardSeat {
    match focus.field {
        Some(field) => ClipboardSeat::Field(field),
        None => match clipboard_seat(focus) {
            ClipboardSeat::Terminal if !focus.shell => ClipboardSeat::Nobody,
            seat => seat,
        },
    }
}

/// **The five doors an Edit-menu clipboard verb ends at** — each one the door the
/// keystroke already uses (`Runtime`'s, in `runtime::floats`), so the menu has no
/// second answer to what a copy or a paste does.
pub(crate) trait ClipboardDoors {
    /// The terminal's selection onto the clipboard (`Runtime::copy_selection`).
    fn copy_terminal_selection(&mut self) -> anyhow::Result<()>;
    /// The clipboard into the focused shell (`Runtime::paste_from_clipboard`).
    fn paste_into_terminal(&mut self) -> anyhow::Result<()>;
    /// The quick edit's selection onto the clipboard.
    fn copy_document_selection(&mut self) -> anyhow::Result<()>;
    /// The clipboard into the quick edit.
    fn paste_into_document(&mut self) -> anyhow::Result<()>;
    /// The clipboard into the one-line field that holds the keyboard.
    fn paste_into_field(&mut self, field: crate::TextFieldSeat) -> anyhow::Result<()>;
}

/// **Edit ▸ Copy (`copying`) or Edit ▸ Paste, decided and done**: the seat
/// [`clipboard_seat`] or [`paste_seat`] names for `focus`, then that seat's door.
/// `Runtime::run_an_application_menu_verb` is this with the window's own focus
/// and doors; it is a function of its arguments so the road can be driven
/// without a window.
pub(crate) fn run_clipboard_verb(
    copying: bool,
    focus: ClipboardFocus,
    doors: &mut impl ClipboardDoors,
) -> anyhow::Result<()> {
    let seat = if copying {
        clipboard_seat(focus)
    } else {
        paste_seat(focus)
    };
    match seat {
        // A surface of this window's is holding the keyboard and answers its
        // own keys; see `ClipboardSeat::Nobody` for why doing nothing is the
        // answer rather than the absence of one.
        ClipboardSeat::Nobody => Ok(()),
        // Only `paste_seat` answers a field, so this is always a paste: the
        // pasteboard's text into the field, through the door the field's own
        // paste chord goes through.
        ClipboardSeat::Field(field) => doors.paste_into_field(field),
        ClipboardSeat::PreviewDocument => {
            if copying {
                doors.copy_document_selection()
            } else {
                doors.paste_into_document()
            }
        }
        ClipboardSeat::Terminal => {
            if copying {
                doors.copy_terminal_selection()
            } else {
                doors.paste_into_terminal()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::Lang;
    use crate::shortcuts::{Action, BINDINGS, Scope};
    use bt_platform::HostPlatform;

    fn mac_table() -> Shortcuts {
        Shortcuts::defaults_for(HostPlatform::MacOs)
    }

    fn every_focus() -> Focus {
        Focus {
            preview: true,
            terminal_primary: true,
            terminal: true,
            search_open: true,
            web_page: false,
        }
    }

    fn verbs_on_the_bar() -> Vec<&'static str> {
        BAR.iter()
            .flat_map(|bar| bar.rows.iter())
            .filter_map(|row| match row {
                Row::Verb(id) | Row::VerbAlways(id, _) => Some(*id),
                _ => None,
            })
            .collect()
    }

    /// PIN — **every verb the bar names is a row of `BINDINGS`.**
    ///
    /// The one thing that would otherwise rot silently: a row renamed in the
    /// table leaves a menu item with the id printed on it and no verb behind it,
    /// and nothing on Windows would ever draw that item.
    ///
    /// MUTATION: change one id in `BAR` or in `DOCK` by a letter.
    #[test]
    fn every_verb_on_the_bar_names_a_row() {
        let table = mac_table();
        for id in verbs_on_the_bar() {
            assert!(
                table.row(id).is_some(),
                "the menu bar names {id}, which is not a row of BINDINGS"
            );
        }
        // The Dock tile's rows are held to the same table by the same sentence
        // (T-MAC-DOCKMENU): a row renamed in `BINDINGS` would otherwise leave
        // the Dock offering `new-window` as its own title, on a surface no
        // Windows workstation ever draws.
        for id in DOCK {
            assert!(
                table.row(id).is_some(),
                "the Dock menu names {id}, which is not a row of BINDINGS"
            );
        }
    }

    /// PIN (T-MAC-DOCKMENU) — **the Dock tile offers the two rows it was ruled
    /// to offer, in that order, and nothing else.**
    ///
    /// The list is short enough to write out, and writing it out is the point:
    /// the ticket refused `New command…`, `New remote connection…` and
    /// `Settings` by name, and a row added here without that ruling being
    /// revisited should have to go through this case.
    #[test]
    fn the_dock_offers_a_new_window_and_a_new_tab() {
        assert_eq!(DOCK.to_vec(), vec!["new-window", "new-tab"]);
        let table = mac_table();
        let rows = dock_rows(&table);
        assert_eq!(
            rows.iter().map(|row| row.choice).collect::<Vec<_>>(),
            vec![MenuChoice::Verb("new-window"), MenuChoice::Verb("new-tab")]
        );
    }

    /// PIN (T-MAC-DOCKMENU) — **the Dock says the same word for a verb as the
    /// bar does, in both languages.**
    ///
    /// Two surfaces naming one verb is exactly the shape this whole file exists
    /// to refuse; the Dock is the second one and it reads the same table row.
    /// Asked through `in_lang` rather than by installing a language, for
    /// `every_word_on_the_bar_is_in_the_string_table_in_both_languages`' reason:
    /// the language is a process-wide switch.
    ///
    /// MUTATION: give `dock_rows` a literal title and this goes red in whichever
    /// language the literal is not.
    #[test]
    fn the_dock_names_a_verb_the_way_the_bar_names_it() {
        let table = mac_table();
        for row in dock_rows(&table) {
            let MenuChoice::Verb(id) = row.choice else {
                unreachable!("every Dock row is a verb of the table")
            };
            let binding = table.row(id).expect("the row is in BINDINGS");
            assert_eq!(row.title, binding.title.text(), "{id} is titled twice");
            let on_the_bar = plan(&table, Some(every_focus()))
                .rows()
                .find(|item| item.action == MenuAction::Verb(id))
                .map(|item| item.title);
            assert_eq!(Some(row.title), on_the_bar, "{id} is named two things");
            for lang in Lang::ALL {
                assert!(
                    !binding.title.in_lang(lang).is_empty(),
                    "{id} reads as nothing in {lang:?}"
                );
            }
        }
    }

    /// PIN (T-MAC-DOCKMENU) — **the Dock's rows do not move with the keyboard.**
    ///
    /// The bar greys a verb row when there is no window, because there is
    /// nothing to do a verb *to*; the Dock menu is read in exactly that state
    /// and its two rows are the answer to it. So the plan carries the same two
    /// rows whatever `focus` says, and `DockRow` has no flag to say otherwise.
    #[test]
    fn the_dock_is_the_same_with_no_window_as_with_one() {
        let table = mac_table();
        let with = plan(&table, Some(every_focus()));
        let without = plan(&table, None);
        assert_eq!(with.dock, without.dock);
        assert_eq!(with.dock.len(), DOCK.len());
        assert_ne!(with, without, "the bar itself does move with the keyboard");
    }

    /// PIN — **no verb is on the bar twice.**
    ///
    /// Two rows for one verb would be two places a reader is told about the same
    /// key, which is the thing `Binding::title` living on the row rather than on
    /// the action already refuses one surface down.
    #[test]
    fn no_verb_is_offered_twice() {
        let mut seen: Vec<&str> = Vec::new();
        for id in verbs_on_the_bar() {
            assert!(!seen.contains(&id), "{id} is on the menu bar twice");
            seen.push(id);
        }
    }

    /// PIN — **every key equivalent on the bar is `BINDINGS`' macOS column,
    /// byte for byte.**
    ///
    /// The whole of the ticket's second requirement: the bar is *generated* from
    /// the table, so a chord printed beside a menu row cannot be a second
    /// opinion about which key that verb has. The one other key the bar prints
    /// is the platform's own on an AppKit selector ([`Row::StandardKeyed`]), and
    /// it is the key that row declares and nothing else.
    ///
    /// MUTATION: give any row in `entry` a chord of its own and this goes red.
    #[test]
    fn every_chord_on_the_bar_is_the_tables_mac_column() {
        let table = mac_table();
        let plan = plan(&table, Some(every_focus()));
        let mut chorded = 0;
        for (item, row) in plan.rows().zip(
            BAR.iter()
                .flat_map(|bar| bar.rows.iter())
                .filter(|row| !matches!(row, Row::Rule | Row::Services)),
        ) {
            match row {
                Row::Verb(id) | Row::VerbAlways(id, _) => {
                    let expected = table
                        .row(id)
                        .filter(|row| row.scope == Scope::Window)
                        .and_then(|row| row.chord.as_ref())
                        .and_then(menu_chord);
                    assert_eq!(
                        item.chord, expected,
                        "{id} prints a chord the table did not"
                    );
                    if item.chord.is_some() {
                        chorded += 1;
                    }
                }
                Row::StandardKeyed(_, _, key) => assert_eq!(
                    item.chord,
                    menu_chord(key),
                    "{:?} prints a key other than the platform's own",
                    item.title
                ),
                _ => assert_eq!(
                    item.chord, None,
                    "{:?} prints a chord, and only a row of the table may",
                    item.title
                ),
            }
        }
        assert!(chorded > 10, "the bar printed almost no chords: {chorded}");
    }

    /// RED (0.4.11 row 14, T-MACOS-HIDE-SHORTCUT) — **`Hide Folio` is `Cmd+H`,
    /// `Hide Others` is `Option+Cmd+H`, `Show All` has no key**, with a window
    /// and without one.
    ///
    /// The 87c hand run on the Mac mini (2026-11-28): the application menu had
    /// both Hide rows and neither key, so `Cmd+H` did nothing in 0.4.10. AppKit
    /// keys Minimize by itself because that menu is handed over as
    /// `windowsMenu`; it keys nothing on an application menu built from a plan.
    /// The rows are AppKit's selectors and in force from every state, so they
    /// are enabled with the desk empty too.
    ///
    /// MUTATION: make `Hide Folio` a plain `Row::Standard` again (the plant
    /// `plant-k14-P1.py`) and the first assertion goes red.
    #[test]
    fn the_hide_rows_wear_the_platforms_keys() {
        let table = mac_table();
        for focus in [Some(every_focus()), None] {
            let plan = plan(&table, focus);
            let row = |what: StandardMenuAction| {
                plan.rows()
                    .find(|item| item.action == MenuAction::Standard(what))
                    .unwrap_or_else(|| panic!("{what:?} is on the bar"))
                    .clone()
            };
            let command_h = |option: bool| MenuChord {
                command: true,
                shift: false,
                option,
                control: false,
                key: MenuKey::Character("h".to_owned()),
            };
            let hide = row(StandardMenuAction::Hide);
            assert_eq!(
                hide.chord,
                Some(command_h(false)),
                "Hide Folio is Cmd+H ({focus:?})"
            );
            assert!(hide.enabled, "Hide Folio is in force ({focus:?})");
            let others = row(StandardMenuAction::HideOthers);
            assert_eq!(
                others.chord,
                Some(command_h(true)),
                "Hide Others is Option+Cmd+H ({focus:?})"
            );
            assert!(others.enabled, "Hide Others is in force ({focus:?})");
            let show_all = row(StandardMenuAction::ShowAll);
            assert_eq!(show_all.chord, None, "Show All has no key ({focus:?})");
            assert!(show_all.enabled, "Show All is in force ({focus:?})");
        }
    }

    /// PIN (0.4.11 row 14) — **no row of the table holds a platform key as its
    /// macOS chord.**
    ///
    /// A menu key equivalent is answered before `keyDown:`, so a verb of
    /// `BINDINGS` given `Cmd+H` on the Mac would never fire: the bar would hide
    /// the application instead. The platform's keys are therefore spent, and a
    /// row that grows one goes red here rather than going quietly dead.
    ///
    /// MUTATION: give any surfaced row the chord `mac(CMD, character("h"))`.
    #[test]
    fn no_platform_key_is_a_chord_of_the_table() {
        let keys: Vec<&Chord> = BAR
            .iter()
            .flat_map(|bar| bar.rows.iter())
            .filter_map(|row| match row {
                Row::StandardKeyed(_, _, key) => Some(*key),
                _ => None,
            })
            .collect();
        assert_eq!(keys.len(), 2, "the two Hide rows wear the platform's keys");
        for binding in BINDINGS {
            if let Some(chord) = binding.chord_on(HostPlatform::MacOs) {
                assert!(
                    !keys.contains(&chord),
                    "{} holds {chord:?}, which the menu bar answers first",
                    binding.id
                );
            }
        }
    }

    /// PIN — **a scoped row prints no key, because a key equivalent cannot be
    /// scoped.**
    ///
    /// Measured on the Mac (`tests/macos_menu_bar.rs`, 2026-09-12): a **greyed**
    /// item does not run its verb, and `performKeyEquivalent:` still answers
    /// `YES` — so the press is swallowed rather than handed on to `keyDown:`.
    /// A `Cmd+S` printed beside a greyed `Save` would therefore be `Cmd+S`
    /// reaching neither the preview nor the shell.
    ///
    /// MUTATION: drop the `Scope::Window` filter in `verb_entry` and this goes
    /// red on the first scoped row of the bar.
    #[test]
    fn a_scoped_row_prints_no_key() {
        let table = mac_table();
        let plan = plan(&table, Some(every_focus()));
        let mut scoped = 0;
        for item in plan.rows() {
            let MenuAction::Verb(id) = item.action else {
                continue;
            };
            let row = table.row(id).expect("checked above");
            if row.scope == Scope::Window {
                assert_eq!(
                    item.chord,
                    row.chord.as_ref().and_then(menu_chord),
                    "{id} is in force everywhere and does not print its key"
                );
            } else {
                assert_eq!(
                    item.chord, None,
                    "{id} is scoped and prints a key AppKit would answer out of scope"
                );
                assert!(
                    row.chord.is_some(),
                    "{id} would be a pointless case if it had no chord at all"
                );
                scoped += 1;
            }
        }
        assert!(scoped >= 5, "the bar has almost no scoped rows: {scoped}");
    }

    /// PIN — **every macOS chord a reader can be shown is on the bar or named in
    /// the exclusion list.**
    ///
    /// The other half of the same requirement, read from the table's end: a verb
    /// that grows a chord and reaches neither the bar nor `NOT_ON_THE_BAR` is a
    /// verb the menu quietly stopped offering, which is exactly the drift
    /// `docs/shortcuts.md`'s own gate exists to stop one document over.
    ///
    /// MUTATION: delete a row from `BAR` without listing it.
    #[test]
    fn every_mac_chord_is_on_the_bar_or_named_here() {
        let table = mac_table();
        let on_the_bar = verbs_on_the_bar();
        for binding in BINDINGS {
            if !binding.surfaced || binding.chord_on(HostPlatform::MacOs).is_none() {
                continue;
            }
            let excluded = NOT_ON_THE_BAR.iter().any(|(id, _)| *id == binding.id);
            assert!(
                on_the_bar.contains(&binding.id) || excluded,
                "{} holds a macOS chord and is neither on the menu bar nor named in \
                 NOT_ON_THE_BAR",
                binding.id
            );
            assert!(
                !(on_the_bar.contains(&binding.id) && excluded),
                "{} is both on the bar and excluded from it",
                binding.id
            );
            assert!(
                table.row(binding.id).is_some(),
                "{} is in BINDINGS and not in the macOS table",
                binding.id
            );
        }
    }

    /// PIN — every exclusion names a real row, and one that still has a chord.
    ///
    /// A list that outlives the rows it names is a list nobody notices is wrong.
    #[test]
    fn every_exclusion_names_a_row_that_still_has_a_chord() {
        let table = mac_table();
        for (id, reason) in NOT_ON_THE_BAR {
            let row = table
                .row(id)
                .unwrap_or_else(|| panic!("NOT_ON_THE_BAR names {id}, which is not a row"));
            assert!(
                row.chord.is_some(),
                "{id} is excluded from the bar for having a chord, and it has none"
            );
            assert!(!reason.is_empty(), "{id} is excluded with no reason");
        }
    }

    /// PIN — **a menu row fires the verb the chord fires.**
    ///
    /// The mapping table the ticket asks for, and it is short because there is
    /// nothing to map: the bar carries the row's **id**, `Shortcuts::row` reads
    /// the row, and the row's `action` is the same `Action` `lookup` answers a
    /// press with. A second table from ids to actions is what this test refuses.
    ///
    /// The press is made in a focus the row's own scope holds, and that is the
    /// claim rather than a convenience: out of scope the row is not in the table
    /// for that press *and* the menu item is disabled, which are the same
    /// sentence said to the two doors.
    #[test]
    fn a_menu_row_and_its_chord_reach_the_same_action() {
        let table = mac_table();
        for id in verbs_on_the_bar() {
            let row = table.row(id).expect("checked by the test above");
            let chord = row.chord.clone().expect("every bar verb has a macOS chord");
            let focus = focus_holding(row.scope);
            let key = chord_logical_key(&chord);
            let reached = table.lookup(&key, &key, chord.modifiers, focus);
            assert_eq!(
                reached,
                Some(row.action),
                "{id}: the chord and the menu row answer differently"
            );
            let enabled = plan(&table, Some(focus))
                .rows()
                .find(|item| item.action == MenuAction::Verb(id))
                .map(|item| item.enabled);
            assert_eq!(
                enabled,
                Some(true),
                "{id} is greyed where its chord answers"
            );
        }
    }

    /// A keyboard focus the named scope is in force in.
    fn focus_holding(scope: Scope) -> Focus {
        let mut focus = Focus::default();
        match scope {
            Scope::Window => focus.terminal_primary = true,
            Scope::Preview | Scope::PreviewDocument => focus.preview = true,
            Scope::TerminalPrimary | Scope::SearchHost => {
                focus.terminal_primary = true;
                focus.terminal = true;
            }
            Scope::Terminal => focus.terminal = true,
            Scope::SearchOpen => {
                focus.terminal_primary = true;
                focus.search_open = true;
            }
            Scope::WebPage => focus.web_page = true,
        }
        assert!(scope.holds(focus), "{scope:?} is not held by its own focus");
        focus
    }

    /// The key a chord's press would arrive as — the character or the name.
    fn chord_logical_key(chord: &Chord) -> winit::keyboard::Key {
        match &chord.key {
            ChordKey::Character(text) => winit::keyboard::Key::Character(text.as_ref().into()),
            ChordKey::Named(named) => winit::keyboard::Key::Named(*named),
        }
    }

    /// PIN — **the Quit row is this product's verb and nothing else.**
    ///
    /// §13.13 ⑤: winit's own menu answered `Cmd+Q` with `terminate:` and quit
    /// past the session document. The menu coming back must not bring that with
    /// it, and this is where that is stated in the crate that builds the menu.
    ///
    /// MUTATION: make Quit a `Row::Standard` and this goes red.
    #[test]
    fn quit_is_the_products_own_verb() {
        let table = mac_table();
        assert!(
            verbs_on_the_bar().contains(&"quit"),
            "the bar has no quit row at all"
        );
        assert_eq!(
            table.row("quit").map(|row| row.action),
            Some(Action::Quit),
            "the bar's Quit is not the table's Quit"
        );
    }

    /// RED — **Quit answers with no window open, and it is the only verb row
    /// that does** (RB-4, ruled 2026-09-15).
    ///
    /// The state is macOS's ordinary one and this port built it on purpose
    /// (M3-1): the last window closes, Folio stays in the Dock, and the desk is
    /// empty. Every *window* verb is rightly greyed there — there is nothing to
    /// do one to — and until this ruling Quit was greyed with them, which meant
    /// a reader in that state could not quit Folio from its own menu, and could
    /// not type `Cmd+Q` either, because a greyed row still swallows its key
    /// equivalent.
    ///
    /// The list is asserted **whole** rather than row by row: the claim is not
    /// only that Quit is in force but that nothing else quietly became so, since
    /// every other row would then be offering to act on a window that is not
    /// there.
    ///
    /// MUTATIONS: make Quit an ordinary `Row::Verb` — which is what it was
    /// before this ruling, less the menu's own name — and the first assertion
    /// goes red; enable every verb row with no window and it goes red naming
    /// the rest; make `Row::VerbAlways` drop the row's chord and the second
    /// does.
    #[test]
    fn quit_is_in_force_with_no_window_and_nothing_else_is() {
        let table = mac_table();
        let empty_desk = plan(&table, None);
        let in_force: Vec<&'static str> = empty_desk
            .rows()
            .filter(|item| item.enabled)
            .filter_map(|item| match item.action {
                MenuAction::Verb(id) => Some(id),
                _ => None,
            })
            .collect();
        assert_eq!(
            in_force,
            ["quit"],
            "with no window open, exactly one verb row answers"
        );

        // **And it is still the same row it is with a window**: the name, the
        // verb and the chord all come from the table, and only the enabled flag
        // was ever the question here.
        let quit_of = |focus: Option<Focus>| {
            plan(&table, focus)
                .rows()
                .find(|item| item.action == MenuAction::Verb("quit"))
                .cloned()
                .expect("the bar has a Quit row")
        };
        let on_an_empty_desk = quit_of(None);
        let with_a_window = quit_of(Some(every_focus()));
        assert!(
            on_an_empty_desk.chord.is_some(),
            "Quit prints `Cmd+Q`, which is what makes the chord answer"
        );
        assert_eq!(on_an_empty_desk.chord, with_a_window.chord);
        assert_eq!(on_an_empty_desk.title, with_a_window.title);
        assert!(with_a_window.enabled);

        // The other end of the same ruling: the predicate `main.rs`' menu
        // landing asks before it looks for a window is read off this bar, so the
        // two cannot come to disagree about which verbs need one.
        assert!(is_an_application_verb("quit"));
        for window_verb in ["new-tab", "new-window", "close-pane", "open-settings"] {
            assert!(
                !is_an_application_verb(window_verb),
                "{window_verb} would be run with no window to run it on"
            );
        }
    }

    /// PIN — **a row out of scope is disabled, and that is how the key gets back
    /// to the child.**
    ///
    /// `save-preview` is `Ctrl+S`'s ruling on this platform: claimed where there
    /// is something to save and the child's everywhere else. On the bar the same
    /// sentence is an enabled flag, because AppKit fires a key equivalent only
    /// for an enabled item.
    ///
    /// MUTATION: enable every verb row unconditionally and `Cmd+S` stops
    /// reaching a shell.
    #[test]
    fn a_row_out_of_scope_is_a_row_that_hands_its_key_back() {
        let table = mac_table();
        let on_a_shell = Focus {
            preview: false,
            terminal_primary: true,
            terminal: true,
            search_open: false,
            web_page: false,
        };
        let on_a_preview = Focus {
            preview: true,
            terminal_primary: false,
            terminal: false,
            search_open: false,
            web_page: false,
        };
        let enabled_of = |focus: Option<Focus>, wanted: &'static str| {
            plan(&table, focus)
                .rows()
                .find(|item| item.action == MenuAction::Verb(wanted))
                .map(|item| item.enabled)
        };
        assert_eq!(enabled_of(Some(on_a_shell), "save-preview"), Some(false));
        assert_eq!(enabled_of(Some(on_a_preview), "save-preview"), Some(true));
        // A window row is in force from every focus state, which is what
        // `Scope::Window` means.
        assert_eq!(enabled_of(Some(on_a_shell), "new-tab"), Some(true));
        // And with no window at all there is nothing to do a *window* verb to.
        assert_eq!(enabled_of(None, "new-tab"), Some(false));
        // **The ruling on Quit changed on 2026-09-15** (RB-4), and this is the
        // line that used to read `Some(false)`. The sentence above it is why:
        // there is nothing to do a *window* verb to, and Quit is not a window
        // verb — there being no window is the state a reader quits *from*.
        // Closing the last one is the ordinary resting state of this
        // application on a Mac (M3-1), and the line this test pins two
        // paragraphs up cuts the other way here: a greyed row does not run its
        // verb **and still swallows the press**, so the old reading left a
        // reader with an empty desk unable to quit Folio from its own menu or
        // by `Cmd+Q` at all — only through AppKit's Dock row, which is a
        // different quit. See `quit_is_in_force_with_no_window_and_nothing_else_is`.
        assert_eq!(enabled_of(None, "quit"), Some(true));
    }

    /// PIN — **the six rows AppKit answers carry no chord, and they are the six
    /// named.**
    ///
    /// The clipboard pair is `input.rs`' predicates and not a row of the table,
    /// so a chord here would be a chord typed twice — *and* would take `Cmd+C`
    /// off the terminal, because a key equivalent is answered before `keyDown:`.
    /// See `EDIT_ROWS_APPKIT_ANSWERS`.
    #[test]
    fn the_edit_rows_appkit_answers_take_no_key() {
        let table = mac_table();
        let plan = plan(&table, Some(every_focus()));
        let mut found: Vec<StandardMenuAction> = Vec::new();
        for item in plan.rows() {
            if let MenuAction::Standard(what) = item.action
                && EDIT_ROWS_APPKIT_ANSWERS.contains(&what)
            {
                assert_eq!(item.chord, None, "{:?} prints a chord", item.title);
                assert!(item.enabled, "{:?} is disabled", item.title);
                found.push(what);
            }
        }
        assert_eq!(found.len(), EDIT_ROWS_APPKIT_ANSWERS.len());
    }

    /// PIN (T-MAC-EDIT-CLIPBOARD) — **the routing decision, all four states of
    /// it.**
    ///
    /// The whole table, because it is four lines long and because each line is
    /// a separate ruling: a swallowed keyboard answers nobody *even when the
    /// preview is the thing being edited underneath the palette*, the preview
    /// wins over the terminal, and the terminal is what is left.
    ///
    /// MUTATIONS:
    /// (1) drop the `swallowing` arm — the first two lines go red, and a Paste
    ///     chosen with the command palette up lands in the shell behind it;
    /// (2) swap the last two arms — the third goes red, and a Copy in a file
    ///     being edited takes the terminal's selection instead of the
    ///     paragraph the caret is on.
    #[test]
    fn the_clipboard_seat_is_the_keyboards_own_ladder() {
        let seat = |swallowing, preview_edit| {
            clipboard_seat(ClipboardFocus {
                swallowing,
                field: None,
                preview_edit,
                shell: !preview_edit,
            })
        };
        assert_eq!(seat(true, false), ClipboardSeat::Nobody);
        assert_eq!(seat(true, true), ClipboardSeat::Nobody);
        assert_eq!(seat(false, true), ClipboardSeat::PreviewDocument);
        assert_eq!(seat(false, false), ClipboardSeat::Terminal);
        // And the default focus — no card, no popup, nothing being edited — is
        // the pane a reader is looking at, which is the state this ticket was
        // reported from.
        assert_eq!(
            clipboard_seat(ClipboardFocus::default()),
            ClipboardSeat::Terminal
        );
    }

    /// PIN (T-MAC-EDIT-CLIPBOARD) — **the two verbs that come up the responder
    /// chain are not rows of this bar, and their rows are still AppKit's.**
    ///
    /// The verb table read from both ends. A `Row::Own` for either of them
    /// would put a second Copy on the Edit menu; a `Row::Verb` would need a row
    /// in `BINDINGS` and would claim `Cmd+C` off the terminal the day it landed.
    /// What must be on the menu is exactly what is on it today — `copy:` and
    /// `paste:` with no target — because that is what lets a page in a web pane
    /// answer first.
    ///
    /// MUTATION: give either verb a row of its own on the bar and this goes red.
    #[test]
    fn the_clipboard_verbs_come_up_the_chain_and_are_not_rows_of_the_bar() {
        assert_eq!(
            AppMenuAction::THROUGH_THE_RESPONDER_CHAIN.to_vec(),
            vec![AppMenuAction::CopySelection, AppMenuAction::PasteIntoFocus],
            "the two verbs the platform adds a delegate method for"
        );
        for bar in BAR {
            for row in bar.rows {
                if let Row::Own(_, what) = row {
                    assert!(
                        !AppMenuAction::THROUGH_THE_RESPONDER_CHAIN.contains(what),
                        "{what:?} is on the bar as a row of its own, and it is answered by the \
                         responder chain instead"
                    );
                }
            }
        }
        let table = mac_table();
        let plan = plan(&table, Some(every_focus()));
        for (what, action) in [
            (StandardMenuAction::Copy, AppMenuAction::CopySelection),
            (StandardMenuAction::Paste, AppMenuAction::PasteIntoFocus),
        ] {
            let row = plan
                .rows()
                .find(|item| item.action == MenuAction::Standard(what))
                .unwrap_or_else(|| panic!("{what:?} is a row of the Edit menu"));
            assert_eq!(
                row.chord, None,
                "{what:?} prints a key, and a key equivalent is answered before keyDown:"
            );
            assert!(
                row.enabled,
                "{what:?} is greyed, and a greyed row swallows its press"
            );
            assert!(
                !plan
                    .rows()
                    .any(|item| item.action == MenuAction::Application(action)),
                "{action:?} is on the bar twice — once as AppKit's row and once as its own"
            );
        }
    }

    /// Every `Text` entry the bar reads: the five menu names and every row the
    /// shortcut table does not title.
    fn words_of_the_bar() -> Vec<Text> {
        let mut out = vec![Text::MenuServices];
        for bar in BAR {
            if let BarTitle::Words(text) = bar.title {
                out.push(text);
            }
            for row in bar.rows {
                match row {
                    Row::Own(text, _)
                    | Row::Standard(text, _)
                    | Row::StandardKeyed(text, _, _)
                    | Row::VerbAlways(_, text) => out.push(*text),
                    Row::Verb(_) | Row::Rule | Row::Services => {}
                }
            }
        }
        out
    }

    /// PIN — **the whole bar is titled out of the string table, in both
    /// languages, with nothing left as a literal.**
    ///
    /// The i18n suite already refuses an entry with one column filled in; this
    /// is the other end of the same promise — that the menu reads its titles out
    /// of that table at all. Asked through `in_lang` rather than by installing a
    /// language, because the language is a process-wide switch and a test that
    /// threw it would be throwing it under every other test in this binary.
    #[test]
    fn every_word_on_the_bar_is_in_the_string_table_in_both_languages() {
        for text in words_of_the_bar() {
            for lang in Lang::ALL {
                assert!(
                    !text.in_lang(lang).is_empty(),
                    "{text:?} reads as nothing in {lang:?}"
                );
            }
        }
        // And every verb row's title is the *row's*, which is the rule this
        // whole file is written to: one name per verb, never a second literal.
        let table = mac_table();
        for item in plan(&table, Some(every_focus())).rows() {
            assert!(!item.title.is_empty(), "a menu row has no title");
            if let MenuAction::Verb(id) = item.action
                && !BAR.iter().flat_map(|bar| bar.rows.iter()).any(|row| {
                    // The one shape that wears the *menu's* name rather than
                    // the table's; see [`Row::VerbAlways`].
                    matches!(row, Row::VerbAlways(named, _) if *named == id)
                })
            {
                assert_eq!(
                    Some(item.title),
                    table.row(id).map(|row| row.title.text()),
                    "{id} drew a title that is not its row's"
                );
            }
        }
    }

    /// PIN — the first menu is the application's, the Window menu is the one
    /// AppKit fills, and there is exactly one of each.
    ///
    /// `MenuRole` is what `bt-platform` reads to decide which menu to hand
    /// `NSApp.setWindowsMenu:`, and two of them would leave the window list on
    /// whichever came last.
    #[test]
    fn the_bar_has_one_application_menu_and_one_window_menu() {
        assert_eq!(BAR[0].role, MenuRole::Application);
        assert_eq!(
            BAR.iter()
                .filter(|bar| bar.role == MenuRole::Application)
                .count(),
            1
        );
        assert_eq!(
            BAR.iter()
                .filter(|bar| bar.role == MenuRole::Windows)
                .count(),
            1
        );
        assert_eq!(
            BAR.iter()
                .flat_map(|bar| bar.rows.iter())
                .filter(|row| matches!(row, Row::Services))
                .count(),
            1,
            "there is one Services submenu, and AppKit is handed exactly one"
        );
    }

    /// PIN — a chord whose key this bar cannot print leaves the row bare rather
    /// than printing the wrong key.
    #[test]
    fn a_key_with_no_menu_glyph_leaves_the_row_bare() {
        let printable = Chord {
            modifiers: ModifiersState::SUPER,
            key: ChordKey::Named(NamedKey::ArrowUp),
        };
        assert_eq!(
            menu_chord(&printable).map(|chord| chord.key),
            Some(MenuKey::Named(MenuNamedKey::ArrowUp))
        );
        let unprintable = Chord {
            modifiers: ModifiersState::SUPER,
            key: ChordKey::Named(NamedKey::BrowserBack),
        };
        assert_eq!(menu_chord(&unprintable), None);
    }

    /// PIN — the modifiers cross one for one, and Command is winit's fourth.
    #[test]
    fn the_modifiers_cross_one_for_one() {
        let chord = Chord {
            modifiers: ModifiersState::SUPER | ModifiersState::SHIFT,
            key: ChordKey::Character("t".into()),
        };
        let printed = menu_chord(&chord).expect("a letter is printable");
        assert!(printed.command);
        assert!(printed.shift);
        assert!(!printed.option);
        assert!(!printed.control);
    }
}
