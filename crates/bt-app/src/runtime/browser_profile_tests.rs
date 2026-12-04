//! **The person's browser profiles through the real frame** (0.5.0 T-05-BROWSER-PROFILES): a
//! page's ⌄ menu with its `Open in profile ▸` row and list, and the Settings block — each pressed
//! through the runtime's own doors and drawn into the window's overlay.

use crate::browser_profiles;
use crate::browser_profiles::PaneProfile;
use crate::headless::HeadlessFolio;
use crate::i18n::Text;
use crate::settings::SettingsRow;
use crate::settings::{SettingsCategory, SettingsTarget};
use crate::test_support::{buffer_saying, tab_with_a_preview};
use crate::test_support::{leaf_saying, tab_holding};
use crate::{LeafId, TabId};
use std::time::Instant;
use winit::event::Ime;

/// One expose frame composed and drawn, then one turn of the window.
fn paint(folio: &mut HeadlessFolio) {
    let mut runtime = folio.runtime();
    // What a press or a key ends in on the real roads: the chrome read again from the state the
    // step left, then the frame.
    runtime.refresh_chrome();
    runtime
        .publish_frame(bt_render::FrameTrigger {
            occurred_at: Instant::now(),
            source: bt_render::FrameSource::Expose,
        })
        .expect("a headless frame composes");
    runtime.redraw().expect("and reaches the glass");
    runtime
        .turn(Instant::now(), true)
        .expect("the turn is answered");
}

/// Every word the window's overlay drew on the last frame.
fn drawn_words(folio: &mut HeadlessFolio) -> Vec<String> {
    folio
        .runtime()
        .window
        .renderer
        .overlay
        .0
        .iter()
        .flat_map(|layer| layer.labels.iter())
        .map(|label| label.text.clone())
        .collect()
}

fn centre(rect: [f32; 4]) -> (f64, f64) {
    (
        f64::from((rect[0] + rect[2]) / 2.0),
        f64::from((rect[1] + rect[3]) / 2.0),
    )
}

/// A page (a Markdown file's preview) holding a web seat with no engine, a named profile on
/// record, and the page's ⌄ menu up.
fn a_page_with_its_menu_up() -> (HeadlessFolio, bt_layout::SeatId) {
    let (tab, seat) = tab_with_a_preview(1, vec![buffer_saying("notes.md", "notes.md", "x")]);
    let mut folio = HeadlessFolio::with_tabs("browser-profiles-menu", vec![tab], 0);
    folio.runtime().store_browser_profiles(|browser| {
        browser_profiles::add_profile(browser, "school Canvas", 1).is_ok()
    });
    let leaf = LeafId {
        tab: TabId(1),
        seat,
    };
    folio.window.web.insert(
        leaf,
        crate::webhost::WebSeat::shown_without_an_engine(crate::webhost::WebBounds {
            x: 0,
            y: 0,
            width: 200,
            height: 200,
        }),
    );
    folio
        .runtime()
        .toggle_preview_menu(seat)
        .expect("the menu opens");
    (folio, seat)
}

/// **Where no profile opens, a page's menu offers none** (0.5.0 T-05-BROWSER-PROFILES; macOS
/// until ticket 14): no section is laid out and no row is drawn.
fn the_menu_offers_no_profile() {
    let (mut folio, _) = a_page_with_its_menu_up();
    let layout = folio
        .runtime()
        .preview_menu_layout()
        .expect("the menu is up");
    paint(&mut folio);
    let words = drawn_words(&mut folio);
    assert!(!browser_profiles::profiles_open_here());
    assert_eq!(layout.profile_boxes(), None, "no profile section here");
    assert!(
        !words
            .iter()
            .any(|word| word == Text::BrowserOpenInProfile.text()),
        "no row offers a profile here: {words:?}"
    );
}

/// RED — **a page's ⌄ menu offers its browser profiles, through the frame**: under the buffer
/// rows, `Open in profile ▸` with the profile the page is on as its hint; pressed, the list beside
/// it — Folio's own, Blank, each named profile, `New profile…` — drawn and hit where it is drawn.
/// The profile the page is on, chosen, changes nothing and shuts the menu; `New profile…` opens
/// Settings on the name form, holding the page that asked.
///
/// MUTATION: `preview_profile_section` answers `None` — no row is drawn and nothing is hit.
///
/// Where this machine opens no profile but Folio's own (macOS until ticket 14), the menu has no
/// such row and nothing is drawn for it.
///
/// Run on macOS too: `cargo test -p bt-app --bin folio -- browser_profile_tests::a_pages_menu_offers_its_browser_profiles_through_the_frame`.
#[test]
fn a_pages_menu_offers_its_browser_profiles_through_the_frame() {
    if browser_profiles::profiles_open_here() {
        the_menu_offers_the_profiles();
    } else {
        the_menu_offers_no_profile();
    }
}

/// Where a profile opens (Windows): the row, its list, and its two answers.
fn the_menu_offers_the_profiles() {
    let (mut folio, seat) = a_page_with_its_menu_up();
    let leaf = LeafId {
        tab: TabId(1),
        seat,
    };
    let layout = folio
        .runtime()
        .preview_menu_layout()
        .expect("the menu is up");
    paint(&mut folio);
    let words = drawn_words(&mut folio);
    assert!(
        words
            .iter()
            .any(|word| word == Text::BrowserOpenInProfile.text()),
        "the row is drawn: {words:?}"
    );
    assert!(
        words
            .iter()
            .any(|word| word == Text::BrowserProfileFolio.text()),
        "its hint names the profile the page is on: {words:?}"
    );
    let (row, items) = layout.profile_boxes().expect("the section is laid out");
    assert!(items.is_empty(), "the list is not out yet");
    let (x, y) = centre(row);
    assert_eq!(
        crate::profiles::preview_menu_hit(&layout, &[], x, y),
        Some(Some(crate::profiles::PreviewMenuHit::Profiles)),
        "the row is hit where it is drawn"
    );

    folio
        .runtime()
        .toggle_preview_profiles()
        .expect("the list comes out");
    let layout = folio
        .runtime()
        .preview_menu_layout()
        .expect("the menu is up");
    paint(&mut folio);
    let words = drawn_words(&mut folio);
    for word in [
        Text::BrowserProfileBlank.text(),
        "school Canvas",
        Text::BrowserProfileNew.text(),
    ] {
        assert!(
            words.iter().any(|drawn| drawn == word),
            "{word:?} is drawn: {words:?}"
        );
    }
    let (_, items) = layout.profile_boxes().expect("the section is laid out");
    assert_eq!(items.len(), 4, "Folio, Blank, school Canvas, New profile…");
    for (index, item) in items.iter().enumerate() {
        let (x, y) = centre(*item);
        assert_eq!(
            crate::profiles::preview_menu_hit(&layout, &[], x, y),
            Some(Some(crate::profiles::PreviewMenuHit::Profile(index))),
            "item {index} is hit where it is drawn"
        );
    }

    // The profile the page is on: nothing moves, and the menu shuts.
    folio
        .runtime()
        .choose_preview_profile(seat, 0)
        .expect("the choice is answered");
    assert_eq!(folio.window.preview_menu.leaf(), None, "the menu shut");
    assert_eq!(
        folio
            .window
            .web
            .get(&leaf)
            .map(crate::webhost::WebSeat::pane_profile),
        Some(PaneProfile::Own)
    );

    // `New profile…`: Settings, on the name form, for this page.
    folio
        .runtime()
        .toggle_preview_menu(seat)
        .expect("the menu opens");
    folio
        .runtime()
        .choose_preview_profile(seat, 3)
        .expect("the choice is answered");
    assert!(folio.window.settings.is_open(), "Settings is up");
    assert_eq!(
        folio.window.settings.category(),
        SettingsCategory::Connectors
    );
    assert_eq!(
        folio
            .window
            .settings
            .browser_form()
            .and_then(crate::settings::BrowserProfileForm::for_page),
        Some(leaf),
        "the form holds the page that asked"
    );
}

/// **Where no profile opens, Settings has no block** (0.5.0 T-05-BROWSER-PROFILES; macOS until
/// ticket 14).
fn settings_has_no_profile_block() {
    assert!(!browser_profiles::profiles_open_here());
    assert!(
        !crate::settings::visible_rows_for(
            bt_platform::host_platform(),
            crate::seats::TabLayoutMode::Vertical
        )
        .contains(&SettingsRow::BrowserProfiles),
        "no block where no profile opens"
    );
}

/// RED — **the Settings block names, switches and deletes a browser profile, through the frame**:
/// `New profile…` opens the name form, a typed name and `Add` write one record and bring the list
/// back with its line drawn — the name, the two switches with their words, `Rename…` and
/// `Delete`; *Social sites* turns *Ask before acting* on with it; a refused delete's sentence is
/// drawn on its line, which grows by a line to hold it; `Rename…` renames; `Delete` with no page
/// on the profile takes the record. A name another profile has is refused on the form's row.
///
/// MUTATION: `browser_lines_showing` answers no lines — the record is written and nothing draws it.
///
/// Where no profile opens (macOS until ticket 14), the page has no such block.
///
/// Run on macOS too: `cargo test -p bt-app --bin folio -- browser_profile_tests::the_settings_block_names_switches_and_deletes_a_profile_through_the_frame`.
#[test]
fn the_settings_block_names_switches_and_deletes_a_profile_through_the_frame() {
    if browser_profiles::profiles_open_here() {
        the_block_names_switches_and_deletes_a_profile();
    } else {
        settings_has_no_profile_block();
    }
}

/// Where a profile opens (Windows): the form, the lines, the switches and the verbs.
fn the_block_names_switches_and_deletes_a_profile() {
    assert!(browser_profiles::profiles_open_here());
    let mut folio = HeadlessFolio::with_tabs(
        "browser-profiles-block",
        vec![tab_holding(leaf_saying("PS> "))],
        0,
    );
    folio
        .runtime()
        .open_settings_on_row(SettingsRow::BrowserProfiles)
        .expect("the dialog opens on the row");
    let type_a_name = |folio: &mut HeadlessFolio, name: &str| {
        let field = SettingsTarget::Field(SettingsRow::BrowserProfileName);
        folio.runtime().window.settings.press(field);
        let mut runtime = folio.runtime();
        runtime
            .ime_input(Ime::Enabled)
            .expect("a start is answered");
        runtime
            .ime_input(Ime::Commit(name.to_owned()))
            .expect("a commit is answered");
        runtime
            .ime_input(Ime::Disabled)
            .expect("an end is answered");
    };
    folio
        .runtime()
        .apply_settings_choice(SettingsTarget::Link(SettingsRow::BrowserProfiles))
        .expect("the door opens the form");
    type_a_name(&mut folio, "school Canvas");
    folio
        .runtime()
        .apply_settings_choice(SettingsTarget::BrowserSave)
        .expect("the press is answered");
    let stored = folio.runtime().app.settings_store.loaded().browser.clone();
    assert_eq!(stored.profiles.len(), 1);
    assert_eq!(
        (
            stored.profiles[0].id.as_str(),
            stored.profiles[0].name.as_str()
        ),
        ("p1", "school Canvas")
    );
    assert!(
        folio.window.settings.browser_form().is_none(),
        "the list is back"
    );
    paint(&mut folio);
    let words = drawn_words(&mut folio);
    for word in [
        "school Canvas",
        Text::BrowserProfileAsk.text(),
        Text::BrowserProfileSocial.text(),
        Text::BrowserProfileRename.text(),
        Text::BrowserProfileDelete.text(),
    ] {
        assert!(
            words.iter().any(|drawn| drawn == word),
            "{word:?} is drawn: {words:?}"
        );
    }
    let layout = folio.runtime().settings_layout().expect("the dialog is up");
    assert_eq!(layout.browser_lines.len(), 1, "one line, placed");
    let plain = layout.browser_lines[0].band;

    // A second profile by the same name, in other letters: refused on the form's row.
    folio
        .runtime()
        .apply_settings_choice(SettingsTarget::Link(SettingsRow::BrowserProfiles))
        .expect("the door opens the form");
    type_a_name(&mut folio, "SCHOOL canvas");
    folio
        .runtime()
        .apply_settings_choice(SettingsTarget::BrowserSave)
        .expect("the press is answered");
    let values = folio.runtime().settings_values();
    assert_eq!(
        SettingsRow::BrowserProfileName.description(&values),
        Text::BrowserProfileNameTaken.text()
    );
    assert_eq!(
        folio
            .runtime()
            .app
            .settings_store
            .loaded()
            .browser
            .profiles
            .len(),
        1,
        "nothing is written"
    );
    folio
        .runtime()
        .apply_settings_choice(SettingsTarget::BrowserBack)
        .expect("the way back is answered");

    // *Social sites* brings *Ask before acting* with it.
    folio
        .runtime()
        .apply_settings_choice(SettingsTarget::BrowserSocial(0))
        .expect("the switch is answered");
    let record = folio.runtime().app.settings_store.loaded().browser.profiles[0].clone();
    assert!(record.social && record.ask_before_acting);
    let values = folio.runtime().settings_values();
    assert!(values.browser.lines[0].social && values.browser.lines[0].ask_before_acting);

    // A refused delete says so on its line, a line taller.
    folio
        .runtime()
        .window
        .settings
        .set_browser_refused(Some("p1".to_owned()));
    paint(&mut folio);
    assert!(
        drawn_words(&mut folio)
            .iter()
            .any(|drawn| drawn == Text::BrowserProfileNotDeleted.text()),
        "the line says why"
    );
    let layout = folio.runtime().settings_layout().expect("the dialog is up");
    assert!(
        layout.browser_lines[0].band[3] - layout.browser_lines[0].band[1] > plain[3] - plain[1],
        "the line grew to hold it"
    );

    // `Rename…` holds the name, and `Rename` keeps the id.
    folio
        .runtime()
        .apply_settings_choice(SettingsTarget::BrowserRename(0))
        .expect("the verb is answered");
    assert!(
        folio.window.settings.browser_refused().is_none(),
        "a press on the block takes the refused line away"
    );
    assert_eq!(
        folio
            .window
            .settings
            .browser_form()
            .map(|form| form.typed().to_owned()),
        Some("school Canvas".to_owned())
    );
    type_a_name(&mut folio, "Canvas");
    folio
        .runtime()
        .apply_settings_choice(SettingsTarget::BrowserSave)
        .expect("the press is answered");
    let record = folio.runtime().app.settings_store.loaded().browser.profiles[0].clone();
    assert_eq!((record.id.as_str(), record.name.as_str()), ("p1", "Canvas"));

    // `Delete`, with no page on the profile: the record goes.
    folio
        .runtime()
        .apply_settings_choice(SettingsTarget::BrowserDelete(0))
        .expect("the verb is answered");
    assert!(
        folio
            .runtime()
            .app
            .settings_store
            .loaded()
            .browser
            .profiles
            .is_empty(),
        "the record is gone"
    );
    paint(&mut folio);
    assert!(
        !drawn_words(&mut folio)
            .iter()
            .any(|drawn| drawn == "Canvas"),
        "and its line"
    );
}
