//! **The person's browser profiles through the real frame** (0.5.0 T-05-BROWSER-PROFILES): a
//! page's ⌄ menu with its `Open in profile ▸` row and list, and the Settings block — each pressed
//! through the runtime's own doors and drawn into the window's overlay. Every test's folders are
//! the headless application's scratch folder (`HeadlessFolio`): the web folder is
//! `<scratch>\web`, the named profiles' folders `<scratch>\BrowserProfiles\Named\<id>`, and a
//! removal is held for the test to answer (`browser_profiles::HeldRemovals`) — no test names this
//! machine's own folders or changes the process's environment.

use crate::browser_profiles;
use crate::browser_profiles::PaneProfile;
use crate::headless::{Headless, HeadlessApplication, HeadlessFolio, HeadlessParts, key_down};
use crate::i18n::Text;
use crate::settings::SettingsRow;
use crate::settings::{SettingsCategory, SettingsTarget};
use crate::test_support::tab_with_a_preview;
use crate::test_support::{leaf_saying, tab_holding};
use crate::webhost::{WebBounds, WebSeat};
use crate::{LeafId, Runtime, TabId};
use bt_persist::BrowserProfileStateV1;
use std::path::{Path, PathBuf};
use std::time::Instant;
use winit::event::Ime;
use winit::keyboard::{Key, KeyCode, NamedKey};
use winit::window::WindowId;

/// One expose frame composed and drawn, then one turn of the window.
fn paint(runtime: &mut Runtime<'_, Headless>) {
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
fn drawn_words(runtime: &Runtime<'_, Headless>) -> Vec<String> {
    runtime
        .window
        .renderer
        .overlay
        .0
        .iter()
        .flat_map(|layer| layer.labels.iter())
        .map(|label| label.text.clone())
        .collect()
}

/// The window drawn, and every word its overlay drew.
fn painted_words(mut runtime: Runtime<'_, Headless>) -> Vec<String> {
    paint(&mut runtime);
    drawn_words(&runtime)
}

fn centre(rect: [f32; 4]) -> (f64, f64) {
    (
        f64::from((rect[0] + rect[2]) / 2.0),
        f64::from((rect[1] + rect[3]) / 2.0),
    )
}

/// The buffer of a page — what a preview pane holding a browser shows, so the window's turn keeps
/// the page's seat (`Runtime::advance_web_page` closes the seat of a pane showing a file).
fn a_page_buffer() -> crate::preview::PreviewBuffer {
    crate::preview::PreviewBuffer::new(
        crate::preview::PreviewSource::Web("https://example.com/".into()),
        "example.com".to_owned(),
    )
}

const BOUNDS: WebBounds = WebBounds {
    x: 0,
    y: 0,
    width: 200,
    height: 200,
};

/// Named profiles `names` added and made ready in `runtime`'s records, as a write the file
/// already holds leaves them.
fn ready_profiles(runtime: &mut Runtime<'_, Headless>, names: &[&str]) {
    runtime.store_browser_profiles(|browser| {
        for name in names {
            browser_profiles::add_profile(browser, name, 1, None).expect("a new name is added");
        }
        for record in &mut browser.profiles {
            record.state = BrowserProfileStateV1::Ready;
        }
        true
    });
}

/// What the records `runtime` holds say of profile `id`: its state, or `None` when it has none.
fn record_state_of(runtime: &Runtime<'_, Headless>, id: &str) -> Option<BrowserProfileStateV1> {
    runtime
        .app
        .settings_store
        .loaded()
        .browser
        .profiles
        .iter()
        .find(|record| record.id == id)
        .map(|record| record.state)
}

/// What `settings.json` is known to hold of profile `id`.
fn file_state_of(runtime: &Runtime<'_, Headless>, id: &str) -> Option<BrowserProfileStateV1> {
    runtime
        .app
        .settings_store
        .on_disk()
        .browser
        .profiles
        .iter()
        .find(|record| record.id == id)
        .map(|record| record.state)
}

/// **The application's own drain, turned until `done`** — the turns the storage lane's wake
/// brings (`AppEvent::DocumentsAnswered`: the documents' answers, then the browser profiles'
/// turn), within the lane suite's patience.
fn drain_profiles_until(
    application: &mut HeadlessApplication,
    what: &str,
    mut done: impl FnMut(&mut HeadlessApplication) -> bool,
) {
    crate::lane::wait_until(what, || {
        application
            .folio
            .take_document_answers()
            .expect("the answers are heard");
        done(application)
    });
}

/// **The turn a removal's answer, or a `Delete`, wakes** (`AppEvent::BrowserProfilesAnswered`).
fn profiles_turn(application: &mut HeadlessApplication) {
    application
        .folio
        .answer_browser_profiles()
        .expect("the browser profiles' turn is answered");
}

/// A name typed into the Settings name form, as an IME commits it.
fn type_a_name(mut runtime: Runtime<'_, Headless>, name: &str) {
    let field = SettingsTarget::Field(SettingsRow::BrowserProfileName);
    runtime.window.settings.press(field);
    runtime
        .ime_input(Ime::Enabled)
        .expect("a start is answered");
    runtime
        .ime_input(Ime::Commit(name.to_owned()))
        .expect("a commit is answered");
    runtime
        .ime_input(Ime::Disabled)
        .expect("an end is answered");
}

/// A Settings verb pressed.
fn choose(runtime: &mut Runtime<'_, Headless>, target: SettingsTarget) {
    runtime
        .apply_settings_choice(target)
        .expect("the press is answered");
}

/// Where a named profile's folder is under a headless application's scratch folder `root`.
fn named_folder_under(root: &Path, id: &str) -> PathBuf {
    root.join("BrowserProfiles").join("Named").join(id)
}

/// Whether the seat wears the card of an engine that did not come up.
fn wears_the_engine_card(web: &WebSeat) -> bool {
    matches!(
        web.fault(),
        Some(
            crate::webhost::WebFault::EngineDidNotStart { .. }
                | crate::webhost::WebFault::RuntimeMissing { .. }
        )
    )
}

/// A page holding a web seat with no engine on `environment`'s
/// profile, or on Folio's own, with `names` on record and ready.
fn a_web_page_on(
    tag: &str,
    names: &[&str],
    environment: Option<bt_platform::EnvironmentRequest>,
) -> (HeadlessFolio, LeafId) {
    let (tab, seat) = tab_with_a_preview(1, vec![a_page_buffer()]);
    let mut folio = HeadlessFolio::with_tabs(tag, vec![tab], 0);
    ready_profiles(&mut folio.runtime(), names);
    let leaf = LeafId {
        tab: TabId(1),
        seat,
    };
    let web = match environment {
        Some(environment) => WebSeat::shown_on_profile(BOUNDS, environment),
        None => WebSeat::shown_without_an_engine(BOUNDS),
    };
    folio.window.web.insert(leaf, web);
    (folio, leaf)
}

/// [`a_web_page_on`] Folio's own profile with one named profile, and the page's ⌄ menu up.
fn a_page_with_its_menu_up(tag: &str) -> (HeadlessFolio, LeafId) {
    let (mut folio, leaf) = a_web_page_on(tag, &["school Canvas"], None);
    folio
        .runtime()
        .toggle_preview_menu(leaf.seat)
        .expect("the menu opens");
    (folio, leaf)
}

/// The environment request of named profile `id` under `folio`'s scratch folder.
fn named_request(root: &Path, id: &str) -> bt_platform::EnvironmentRequest {
    bt_platform::EnvironmentRequest::named(id.to_owned(), named_folder_under(root, id))
}

/// **Where no profile opens, a page's menu offers none** (0.5.0 T-05-BROWSER-PROFILES; a Mac
/// before macOS 14): no section is laid out and no row is drawn.
fn the_menu_offers_no_profile() {
    let (mut folio, _) = a_page_with_its_menu_up("browser-profiles-menu");
    let layout = folio
        .runtime()
        .preview_menu_layout()
        .expect("the menu is up");
    let words = painted_words(folio.runtime());
    assert!(!browser_profiles::profiles_open_here());
    assert_eq!(layout.profile_boxes(), None, "no profile section here");
    assert!(
        !words
            .iter()
            .any(|word| word == Text::BrowserOpenInProfile.text()),
        "no row offers a profile here: {words:?}"
    );
}

/// RED — **a page's ⌄ menu offers its browser profiles, and moves the page, through the frame**:
/// under the buffer rows, `Open in profile ▸` with the profile the page is on as its hint;
/// pressed, the list beside it — Folio's own, Blank, each named profile, `New profile…` — drawn
/// and hit where it is drawn. The profile the page is on, chosen, changes nothing and shuts the
/// menu; a named profile chosen moves the page there at once — in a test process the replacement
/// browser is refused where it stands, so the page wears the card of an engine that did not come
/// up, with its `Restart` (Codex review of the branch, P2: a refused replacement); `New profile…`
/// opens Settings on the name form, holding the page that asked.
///
/// MUTATION: `preview_profile_section` answers `None` — no row is drawn and nothing is hit.
///
/// Where this machine opens no profile but Folio's own (a Mac before macOS 14), the menu has no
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

/// Where a profile opens (Windows): the row, its list, and its three answers.
fn the_menu_offers_the_profiles() {
    let (mut folio, leaf) = a_page_with_its_menu_up("browser-profiles-menu");
    let layout = folio
        .runtime()
        .preview_menu_layout()
        .expect("the menu is up");
    let words = painted_words(folio.runtime());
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
    let words = painted_words(folio.runtime());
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
        .choose_preview_profile(leaf.seat, 0)
        .expect("the choice is answered");
    assert_eq!(folio.window.preview_menu.leaf(), None, "the menu shut");
    assert_eq!(
        folio.window.web.get(&leaf).map(WebSeat::pane_profile),
        Some(PaneProfile::Own)
    );

    // A named profile: the page is on it at once, and its refused browser wears the card.
    folio
        .runtime()
        .toggle_preview_menu(leaf.seat)
        .expect("the menu opens");
    folio
        .runtime()
        .choose_preview_profile(leaf.seat, 2)
        .expect("the choice is answered");
    let web = folio.window.web.get(&leaf).expect("the page");
    assert_eq!(web.pane_profile(), PaneProfile::Named("p1".to_owned()));
    assert!(
        wears_the_engine_card(web),
        "a replacement refused where it stands is the engine card: {:?}",
        web.fault()
    );
    assert_ne!(
        folio.runtime().app.settings_store.loaded().browser.profiles[0].used,
        0,
        "the profile is marked used"
    );

    // `New profile…`: Settings, on the name form, for this page.
    folio
        .runtime()
        .toggle_preview_menu(leaf.seat)
        .expect("the menu opens");
    folio
        .runtime()
        .choose_preview_profile(leaf.seat, 3)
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

/// **Where no profile opens, Settings has no block** (0.5.0 T-05-BROWSER-PROFILES; a Mac
/// before macOS 14).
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

/// RED (Codex review of the branch, P1 ids and deletion; P2 acceptance) — **the Settings block
/// names, switches and deletes a browser profile, through the frame and the file**: `New
/// profile…` opens the name form; a typed name and `Add` reserve a number in `settings.json` and
/// the form waits for it — nothing is ready, and no line is shown, until the file holds the
/// reservation; then the list comes back with its line drawn — the name, the two switches with
/// their words, `Rename…` and `Delete`. A name another profile has is refused on the form's row.
/// *Social sites* turns *Ask before acting* on with it; `Rename…` renames. `Delete` marks the
/// record, which the line says; once the file holds the mark the exact folder under the
/// application's own profile root is asked for, the record staying; when the removal answers, the
/// record goes, last.
///
/// MUTATION: answer the add at the press (plant P5) — the form shuts before the file holds the
/// number. MUTATION: take the record at the mark (plant P6) — the record is gone while its folder
/// is still being removed.
///
/// Where no profile opens (a Mac before macOS 14), the page has no such block.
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
    let folio = HeadlessFolio::with_tabs(
        "browser-profiles-block",
        vec![tab_holding(leaf_saying("PS> "))],
        0,
    );
    let root = folio.scratch.0.clone();
    let mut application = HeadlessApplication::of(folio);
    application
        .runtime()
        .open_settings_on_row(SettingsRow::BrowserProfiles)
        .expect("the dialog opens on the row");

    // `Add`: the number is reserved in the file before anything is ready.
    choose(
        &mut application.runtime(),
        SettingsTarget::Link(SettingsRow::BrowserProfiles),
    );
    type_a_name(application.runtime(), "school Canvas");
    choose(&mut application.runtime(), SettingsTarget::BrowserSave);
    {
        let runtime = application.runtime();
        let stored = &runtime.app.settings_store.loaded().browser;
        assert_eq!(stored.profiles.len(), 1);
        assert_eq!(
            (
                stored.profiles[0].id.as_str(),
                stored.profiles[0].name.as_str(),
                stored.profiles[0].state,
            ),
            ("p1", "school Canvas", BrowserProfileStateV1::Reserving)
        );
        assert!(
            runtime.window.settings.browser_form().is_some(),
            "the form waits for the file"
        );
    }
    drain_profiles_until(&mut application, "the reservation in the file", |app| {
        app.runtime().window.settings.browser_form().is_none()
    });
    assert_eq!(
        record_state_of(&application.runtime(), "p1"),
        Some(BrowserProfileStateV1::Ready),
        "ready once the file holds its number"
    );
    let words = painted_words(application.runtime());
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
    let layout = application
        .runtime()
        .settings_layout()
        .expect("the dialog is up");
    assert_eq!(layout.browser_lines.len(), 1, "one line, placed");
    let plain = layout.browser_lines[0].band;
    drain_profiles_until(&mut application, "the ready record in the file", |app| {
        file_state_of(&app.runtime(), "p1") == Some(BrowserProfileStateV1::Ready)
    });

    // A second profile by the same name, in other letters: refused on the form's row.
    choose(
        &mut application.runtime(),
        SettingsTarget::Link(SettingsRow::BrowserProfiles),
    );
    type_a_name(application.runtime(), "SCHOOL canvas");
    choose(&mut application.runtime(), SettingsTarget::BrowserSave);
    let values = application.runtime().settings_values();
    assert_eq!(
        SettingsRow::BrowserProfileName.description(&values),
        Text::BrowserProfileNameTaken.text()
    );
    assert_eq!(
        application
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
    choose(&mut application.runtime(), SettingsTarget::BrowserBack);

    // *Social sites* brings *Ask before acting* with it.
    choose(&mut application.runtime(), SettingsTarget::BrowserSocial(0));
    let record = application
        .runtime()
        .app
        .settings_store
        .loaded()
        .browser
        .profiles[0]
        .clone();
    assert!(record.social && record.ask_before_acting);
    let values = application.runtime().settings_values();
    assert!(values.browser.lines[0].social && values.browser.lines[0].ask_before_acting);

    // `Rename…` holds the name, and `Rename` keeps the id.
    choose(&mut application.runtime(), SettingsTarget::BrowserRename(0));
    assert_eq!(
        application
            .runtime()
            .window
            .settings
            .browser_form()
            .map(|form| form.typed().to_owned()),
        Some("school Canvas".to_owned())
    );
    type_a_name(application.runtime(), "Canvas");
    choose(&mut application.runtime(), SettingsTarget::BrowserSave);
    let record = application
        .runtime()
        .app
        .settings_store
        .loaded()
        .browser
        .profiles[0]
        .clone();
    assert_eq!((record.id.as_str(), record.name.as_str()), ("p1", "Canvas"));

    // `Delete`: marked, and the line says so, a line taller; nothing is removed yet.
    let folder = named_folder_under(&root, "p1");
    std::fs::create_dir_all(folder.join("EBWebView")).expect("the profile's folder");
    choose(&mut application.runtime(), SettingsTarget::BrowserDelete(0));
    profiles_turn(&mut application);
    assert_eq!(
        record_state_of(&application.runtime(), "p1"),
        Some(BrowserProfileStateV1::Removing),
        "the record is marked"
    );
    assert!(
        application.removals.folders().is_empty(),
        "nothing is removed before the file holds the mark"
    );
    assert!(
        painted_words(application.runtime())
            .iter()
            .any(|drawn| drawn == Text::BrowserProfileDeleting.text()),
        "the line says it is being deleted"
    );
    let layout = application
        .runtime()
        .settings_layout()
        .expect("the dialog is up");
    assert!(
        layout.browser_lines[0].band[3] - layout.browser_lines[0].band[1] > plain[3] - plain[1],
        "the line grew to hold it"
    );

    // The file holds the mark: the exact folder is asked for, and the record stays.
    drain_profiles_until(&mut application, "the removal asked for", |app| {
        !app.removals.folders().is_empty()
    });
    assert_eq!(
        application.removals.folders(),
        vec![folder.clone()],
        "the profile's own folder under the application's root, once"
    );
    assert_eq!(
        record_state_of(&application.runtime(), "p1"),
        Some(BrowserProfileStateV1::Removing),
        "the record stays while its folder is removed"
    );

    // The removal answers: the folder is gone, then the record.
    application.removals.finish(None);
    profiles_turn(&mut application);
    assert!(!folder.exists(), "the folder is gone");
    assert_eq!(
        record_state_of(&application.runtime(), "p1"),
        None,
        "the record goes last"
    );
    drain_profiles_until(&mut application, "the record gone from the file", |app| {
        file_state_of(&app.runtime(), "p1").is_none()
    });
    assert!(
        !painted_words(application.runtime())
            .iter()
            .any(|drawn| drawn == "Canvas"),
        "and its line"
    );
}

/// RED (Codex review of the branch, P1 deletion; P2 acceptance) — **a delete is refused while
/// another window's page is on the profile, a removal that fails keeps the record, and `Delete`
/// begins it again**: a page of the second window is on the profile, so `Delete` in the first
/// marks nothing and both windows' lines say why; with that page gone the delete is marked and
/// the folder asked for; the worker ends without an answer (as one that panicked does) and the
/// line says the folder stayed, the record kept and marked; `Delete` again asks for the folder
/// again, and its removal takes the record.
///
/// MUTATION: ask only the window that pressed `Delete` which pages are on the profile
/// (`FolioApp::answer_browser_profiles`) — the second window's page is deleted from under it.
///
/// Run on macOS too: `cargo test -p bt-app --bin folio -- browser_profile_tests::a_delete_waits_for_every_window_and_a_failed_removal_is_tried_again`.
#[test]
fn a_delete_waits_for_every_window_and_a_failed_removal_is_tried_again() {
    if browser_profiles::profiles_open_here() {
        a_delete_waits_for_every_window_and_a_failed_removal_is_tried_again_where_profiles_open();
    } else {
        settings_has_no_profile_block();
    }
}

/// Where a profile opens (Windows).
fn a_delete_waits_for_every_window_and_a_failed_removal_is_tried_again_where_profiles_open() {
    let mut folio = HeadlessFolio::with_tabs(
        "browser-profiles-two-windows",
        vec![tab_holding(leaf_saying("PS> "))],
        0,
    );
    let root = folio.scratch.0.clone();
    ready_profiles(&mut folio.runtime(), &["school Canvas"]);
    let (tab, seat) = tab_with_a_preview(2, vec![a_page_buffer()]);
    let mut second = crate::headless::headless_window(
        &folio.app,
        HeadlessParts::new(&folio.app.gpu, 2, (1200, 800), 1.0, &folio.ledger),
        vec![tab],
        0,
    );
    let theirs = LeafId {
        tab: TabId(2),
        seat,
    };
    second.web.insert(
        theirs,
        WebSeat::shown_on_profile(BOUNDS, named_request(&root, "p1")),
    );
    let mut application = HeadlessApplication::of(folio);
    let other = WindowId::from(2);
    application.folio.windows.insert(other, second);
    // As a window the product opens does once it holds its tabs: the seat set's layout, carried
    // to the panes.
    application
        .folio
        .runtime(other)
        .expect("the window")
        .settle_seat_set_change()
        .expect("the window's tabs take their layout");
    drain_profiles_until(&mut application, "the profile in the file", |app| {
        file_state_of(&app.runtime(), "p1") == Some(BrowserProfileStateV1::Ready)
    });
    for window in [application.id, other] {
        application
            .folio
            .runtime(window)
            .expect("the window")
            .open_settings_on_row(SettingsRow::BrowserProfiles)
            .expect("the dialog opens on the row");
    }

    // A page of the other window is on it: nothing is marked, and both windows say why.
    choose(&mut application.runtime(), SettingsTarget::BrowserDelete(0));
    profiles_turn(&mut application);
    assert_eq!(
        record_state_of(&application.runtime(), "p1"),
        Some(BrowserProfileStateV1::Ready)
    );
    for window in [application.id, other] {
        let words = painted_words(application.folio.runtime(window).expect("the window"));
        assert!(
            words
                .iter()
                .any(|drawn| drawn == Text::BrowserProfileNotDeleted.text()),
            "window {window:?} says why: {words:?}"
        );
    }

    // The page is gone: the delete is marked and the folder asked for.
    application
        .folio
        .windows
        .get_mut(other)
        .expect("the window")
        .web
        .remove(&theirs);
    let folder = named_folder_under(&root, "p1");
    std::fs::create_dir_all(&folder).expect("the profile's folder");
    choose(&mut application.runtime(), SettingsTarget::BrowserDelete(0));
    profiles_turn(&mut application);
    drain_profiles_until(&mut application, "the removal asked for", |app| {
        !app.removals.folders().is_empty()
    });
    assert_eq!(application.removals.folders(), vec![folder.clone()]);

    // The worker ends without an answer: the record stays, marked, and the line says so.
    application.removals.abandon();
    profiles_turn(&mut application);
    assert_eq!(
        record_state_of(&application.runtime(), "p1"),
        Some(BrowserProfileStateV1::Removing),
        "a failed removal keeps the record"
    );
    assert!(folder.exists(), "and its folder");
    for window in [application.id, other] {
        let words = painted_words(application.folio.runtime(window).expect("the window"));
        assert!(
            words
                .iter()
                .any(|drawn| drawn == Text::BrowserProfileFolderLeft.text()),
            "window {window:?} says the folder stayed: {words:?}"
        );
    }
    assert!(
        application.removals.folders().is_empty(),
        "nothing is asked again unasked"
    );

    // `Delete` again: the folder is asked for again, and its removal takes the record.
    choose(&mut application.runtime(), SettingsTarget::BrowserDelete(0));
    profiles_turn(&mut application);
    assert_eq!(application.removals.folders(), vec![folder.clone()]);
    application.removals.finish(None);
    profiles_turn(&mut application);
    assert!(!folder.exists(), "the folder is gone");
    assert_eq!(record_state_of(&application.runtime(), "p1"), None);
    drain_profiles_until(&mut application, "the record gone from the file", |app| {
        file_state_of(&app.runtime(), "p1").is_none()
    });
}

/// RED (Codex review of the branch, P1 ids; P2 acceptance) — **`New profile…` from a page adds
/// the profile, and the page moves only once the file holds it**: the page's ⌄ list, `New
/// profile…`, a typed name and `Add` — the page stays where it is and the form stays up while the
/// number is only reserved; once `settings.json` holds the reservation the form shuts and the
/// page is on the new profile, its replacement browser refused where it stands in a test process
/// and wearing the engine card.
///
/// MUTATION: move the page at the press (`save_browser_profile_form`) — it opens a folder whose
/// number no file holds.
///
/// Run on macOS too: `cargo test -p bt-app --bin folio -- browser_profile_tests::a_profile_made_from_a_page_takes_the_page_once_the_file_holds_it`.
#[test]
fn a_profile_made_from_a_page_takes_the_page_once_the_file_holds_it() {
    if browser_profiles::profiles_open_here() {
        a_profile_made_from_a_page_takes_the_page_once_the_file_holds_it_where_profiles_open();
    } else {
        settings_has_no_profile_block();
    }
}

/// Where a profile opens (Windows).
fn a_profile_made_from_a_page_takes_the_page_once_the_file_holds_it_where_profiles_open() {
    let (mut folio, leaf) = a_page_with_its_menu_up("browser-profiles-from-a-page");
    folio
        .runtime()
        .choose_preview_profile(leaf.seat, 3)
        .expect("`New profile…` is answered");
    let mut application = HeadlessApplication::of(folio);
    drain_profiles_until(&mut application, "the first profile in the file", |app| {
        file_state_of(&app.runtime(), "p1") == Some(BrowserProfileStateV1::Ready)
    });
    type_a_name(application.runtime(), "work");
    choose(&mut application.runtime(), SettingsTarget::BrowserSave);
    {
        let runtime = application.runtime();
        assert_eq!(
            record_state_of(&runtime, "p2"),
            Some(BrowserProfileStateV1::Reserving)
        );
        assert!(runtime.window.settings.browser_form().is_some());
        assert_eq!(
            runtime.window.web.get(&leaf).map(WebSeat::pane_profile),
            Some(PaneProfile::Own),
            "the page waits for the file"
        );
    }
    drain_profiles_until(&mut application, "the reservation in the file", |app| {
        app.runtime().window.settings.browser_form().is_none()
    });
    let runtime = application.runtime();
    assert_eq!(
        record_state_of(&runtime, "p2"),
        Some(BrowserProfileStateV1::Ready)
    );
    let web = runtime.window.web.get(&leaf).expect("the page");
    assert_eq!(web.pane_profile(), PaneProfile::Named("p2".to_owned()));
    assert!(
        wears_the_engine_card(web),
        "the refused replacement wears the card: {:?}",
        web.fault()
    );
}

/// RED (Codex review of the branch, P1 ids) — **a Folio that does not write `settings.json`
/// offers, adds and deletes no named profile**: another Folio holds the data folder, so the
/// page's list has Folio's own and Blank only, a `Delete` says where to do it, and an `Add` is
/// refused on the form's row with nothing written.
///
/// MUTATION: offer the named profiles in every Folio (`profile_list`'s `named`) — the list holds
/// one a second Folio would open over a folder the first may remove.
///
/// Run on macOS too: `cargo test -p bt-app --bin folio -- browser_profile_tests::a_folio_beside_the_writer_offers_adds_and_deletes_no_named_profile`.
#[test]
fn a_folio_beside_the_writer_offers_adds_and_deletes_no_named_profile() {
    if browser_profiles::profiles_open_here() {
        a_folio_beside_the_writer_offers_adds_and_deletes_no_named_profile_where_profiles_open();
    } else {
        settings_has_no_profile_block();
    }
}

/// Where a profile opens (Windows).
fn a_folio_beside_the_writer_offers_adds_and_deletes_no_named_profile_where_profiles_open() {
    let (mut folio, leaf) = a_web_page_on("browser-profiles-beside", &[], None);
    let held = bt_testpath::temp_path("browser-profiles-held-folder");
    std::fs::create_dir_all(&held).expect("the other Folio's data folder");
    let claim = bt_platform::instance::try_claim_data_directory(&held)
        .expect("the other Folio holds its data folder");
    folio.app.settings_store = crate::persist::SettingsStore::at_on(
        held.join(crate::persist::SETTINGS_FILE_NAME),
        folio.app.session_store.lane().clone(),
    );
    assert!(!folio.app.settings_store.writes_the_file());
    // **The other Folio's file has its first-run card answered** (T-05-BROWSER-PROFILES-MACOS):
    // a fresh file puts the card up wherever this machine offers it rows — a Mac with an agent on
    // its `PATH` does — and the card holds the keyboard over the name form typed into below.
    let mut answered = folio.app.settings_store.loaded().clone();
    answered.first_run_card = bt_persist::FirstRunCardV1::Shown;
    folio.app.settings_store.store(answered);
    ready_profiles(&mut folio.runtime(), &["school Canvas"]);

    folio
        .runtime()
        .toggle_preview_menu(leaf.seat)
        .expect("the menu opens");
    folio
        .runtime()
        .toggle_preview_profiles()
        .expect("the list comes out");
    let layout = folio
        .runtime()
        .preview_menu_layout()
        .expect("the menu is up");
    let (_, items) = layout.profile_boxes().expect("the section is laid out");
    assert_eq!(items.len(), 2, "Folio's own and Blank only");
    let words = painted_words(folio.runtime());
    assert!(
        !words
            .iter()
            .any(|drawn| drawn == "school Canvas" || drawn == Text::BrowserProfileNew.text()),
        "no named profile and no `New profile…`: {words:?}"
    );

    let mut runtime = folio.runtime();
    runtime
        .open_settings_on_row(SettingsRow::BrowserProfiles)
        .expect("the dialog opens on the row");
    choose(&mut runtime, SettingsTarget::BrowserDelete(0));
    assert_eq!(
        record_state_of(&runtime, "p1"),
        Some(BrowserProfileStateV1::Ready),
        "nothing is marked"
    );
    assert!(
        painted_words(folio.runtime())
            .iter()
            .any(|drawn| drawn == Text::BrowserProfileNotThisFolio.text()),
        "the line says where to delete it"
    );
    let mut runtime = folio.runtime();
    choose(
        &mut runtime,
        SettingsTarget::Link(SettingsRow::BrowserProfiles),
    );
    type_a_name(folio.runtime(), "work");
    let mut runtime = folio.runtime();
    choose(&mut runtime, SettingsTarget::BrowserSave);
    let values = runtime.settings_values();
    assert_eq!(
        SettingsRow::BrowserProfileName.description(&values),
        Text::BrowserProfileNotThisFolio.text()
    );
    assert_eq!(
        runtime.app.settings_store.loaded().browser.profiles.len(),
        1,
        "nothing is added"
    );
    drop(claim);
    let _ = std::fs::remove_dir_all(&held);
}

/// The names of `count` named profiles, `site 1` up.
fn many_names(count: usize) -> Vec<String> {
    (1..=count).map(|number| format!("site {number}")).collect()
}

/// RED (Codex review of the branch, P2; DESIGN.md §7.1.6c-5 裁决二) — **a long profile list
/// shows eight items with the profile the page is on in view, and scrolls under a notch**: a
/// page on the tenth of ten named profiles opens its list with that profile shown and a bar
/// beside the eight items; the boxes are the shown ones, hit by their place in the whole list; a
/// notch up over the list brings earlier items in, and notches down stop at the last eight.
///
/// MUTATION: lay every item out (`PROFILE_LIST_SHOWN` unused) — thirteen items, no bar, the
/// list past the window's foot.
///
/// Run on macOS too: `cargo test -p bt-app --bin folio -- browser_profile_tests::a_long_profile_list_shows_eight_with_the_current_one_and_scrolls`.
#[test]
fn a_long_profile_list_shows_eight_with_the_current_one_and_scrolls() {
    if browser_profiles::profiles_open_here() {
        a_long_profile_list_shows_eight_with_the_current_one_and_scrolls_where_profiles_open();
    } else {
        settings_has_no_profile_block();
    }
}

/// Where a profile opens (Windows).
fn a_long_profile_list_shows_eight_with_the_current_one_and_scrolls_where_profiles_open() {
    let names = many_names(10);
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let (tab, seat) = tab_with_a_preview(1, vec![a_page_buffer()]);
    let mut folio = HeadlessFolio::with_tabs("browser-profiles-long-list", vec![tab], 0);
    let root = folio.scratch.0.clone();
    ready_profiles(&mut folio.runtime(), &names);
    let leaf = LeafId {
        tab: TabId(1),
        seat,
    };
    folio.window.web.insert(
        leaf,
        WebSeat::shown_on_profile(BOUNDS, named_request(&root, "p10")),
    );
    folio
        .runtime()
        .toggle_preview_menu(seat)
        .expect("the menu opens");
    folio
        .runtime()
        .toggle_preview_profiles()
        .expect("the list comes out");
    let layout = folio
        .runtime()
        .preview_menu_layout()
        .expect("the menu is up");
    let (frame, first, bar) = layout.profile_list_view().expect("the list is out");
    let (_, items) = layout.profile_boxes().expect("the section is laid out");
    assert_eq!(
        items.len(),
        crate::profiles::PROFILE_LIST_SHOWN,
        "eight shown"
    );
    assert!(bar, "a bar says there is more");
    assert!(
        (first..first + items.len()).contains(&11),
        "the profile the page is on (item 11 of 13) is shown, from {first}"
    );
    let words = painted_words(folio.runtime());
    assert!(words.iter().any(|drawn| drawn == "site 10"), "{words:?}");
    let (x, y) = centre(items[0]);
    assert_eq!(
        crate::profiles::preview_menu_hit(&layout, &[], x, y),
        Some(Some(crate::profiles::PreviewMenuHit::Profile(first))),
        "the first box shown is the list's item {first}"
    );

    let notch = |folio: &mut HeadlessFolio, lines: f32| {
        let (x, y) = centre(frame);
        folio.move_to(winit::dpi::PhysicalPosition::new(x, y));
        let mut runtime = folio.runtime();
        runtime
            .queue_wheel(
                winit::event::MouseScrollDelta::LineDelta(0.0, lines),
                crate::WheelHand::Device,
            )
            .expect("a notch is taken");
        runtime.flush_wheel().expect("and spent");
        runtime
            .preview_menu_layout()
            .and_then(|layout| layout.profile_list_view())
            .map(|(_, first, _)| first)
            .expect("the list is still out")
    };
    let up = notch(&mut folio, 1.0);
    assert!(
        up < first,
        "a notch up brings earlier items in: {up} < {first}"
    );
    let mut down = up;
    for _ in 0..13 {
        down = notch(&mut folio, -1.0);
    }
    assert_eq!(
        down,
        13 - crate::profiles::PROFILE_LIST_SHOWN,
        "notches down stop at the last eight"
    );
    assert_eq!(
        folio.window.preview_menu.leaf(),
        Some(leaf),
        "the menu stays up"
    );
}

/// A key pressed in the window, as winit reports it.
fn press_a_menu_key(folio: &mut HeadlessFolio, key: NamedKey, code: KeyCode) {
    folio
        .runtime()
        .keyboard_input(&key_down(Key::Named(key), code, None), false)
        .expect("the key is answered");
}

/// RED (Codex review of the branch, P2) — **the profile list is the keyboard's**: with a page's
/// ⌄ menu up, `→` puts the list out with the keyboard on the profile the page is on; `↓` walks
/// down it, the list following past its eighth item; `Enter` chooses, moving the page; and on a
/// list put out again, `←` takes it in with the menu still up and `Esc` then shuts the menu.
///
/// MUTATION: leave `preview_profiles_key` out of the keyboard's ladder — `→` puts nothing out.
///
/// Run on macOS too: `cargo test -p bt-app --bin folio -- browser_profile_tests::a_profile_is_chosen_from_the_keyboard_alone`.
#[test]
fn a_profile_is_chosen_from_the_keyboard_alone() {
    if browser_profiles::profiles_open_here() {
        a_profile_is_chosen_from_the_keyboard_alone_where_profiles_open();
    } else {
        settings_has_no_profile_block();
    }
}

/// Where a profile opens (Windows).
fn a_profile_is_chosen_from_the_keyboard_alone_where_profiles_open() {
    let names = many_names(10);
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let (mut folio, leaf) = a_web_page_on("browser-profiles-keyboard", &names, None);
    folio
        .runtime()
        .toggle_preview_menu(leaf.seat)
        .expect("the menu opens");
    let view = |folio: &mut HeadlessFolio| {
        folio
            .runtime()
            .preview_menu_layout()
            .and_then(|layout| layout.profile_list_view())
    };

    press_a_menu_key(&mut folio, NamedKey::ArrowRight, KeyCode::ArrowRight);
    assert_eq!(
        folio.window.preview_menu.profiles_key(),
        Some(0),
        "the keyboard is on the profile the page is on"
    );
    assert_eq!(view(&mut folio).map(|(_, first, _)| first), Some(0));
    for _ in 0..9 {
        press_a_menu_key(&mut folio, NamedKey::ArrowDown, KeyCode::ArrowDown);
    }
    assert_eq!(folio.window.preview_menu.profiles_key(), Some(9));
    assert_eq!(
        view(&mut folio).map(|(_, first, _)| first),
        Some(9 + 1 - crate::profiles::PROFILE_LIST_SHOWN),
        "the list followed the keyboard no further than it had to"
    );
    press_a_menu_key(&mut folio, NamedKey::Enter, KeyCode::Enter);
    assert_eq!(folio.window.preview_menu.leaf(), None, "the menu shut");
    let web = folio.window.web.get(&leaf).expect("the page");
    assert_eq!(
        web.pane_profile(),
        PaneProfile::Named("p8".to_owned()),
        "item 9: Folio, Blank, then site 1 to site 8"
    );

    folio
        .runtime()
        .toggle_preview_menu(leaf.seat)
        .expect("the menu opens");
    press_a_menu_key(&mut folio, NamedKey::ArrowRight, KeyCode::ArrowRight);
    assert!(view(&mut folio).is_some(), "the list is out");
    press_a_menu_key(&mut folio, NamedKey::ArrowLeft, KeyCode::ArrowLeft);
    assert!(view(&mut folio).is_none(), "`←` took the list in");
    assert_eq!(
        folio.window.preview_menu.leaf(),
        Some(leaf),
        "the menu is still up"
    );
    press_a_menu_key(&mut folio, NamedKey::Escape, KeyCode::Escape);
    assert_eq!(folio.window.preview_menu.leaf(), None, "`Esc` shut it");
}

/// Whether `inner` lies inside `outer`, edges included.
fn lies_inside(inner: [f32; 4], outer: [f32; 4]) -> bool {
    inner[0] >= outer[0] && inner[1] >= outer[1] && inner[2] <= outer[2] && inner[3] <= outer[3]
}

/// The window taken down to the smallest the seats allow, as a person drags it there.
fn at_the_smallest_window(folio: &mut HeadlessFolio) -> [f32; 4] {
    folio
        .runtime()
        .apply_window_min_inner_size()
        .expect("the window's floor is worked out");
    let (width, height) = folio
        .window
        .window_min_inner_size
        .expect("the seats set a floor");
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let small = winit::dpi::PhysicalSize::new(width as u32, height as u32);
    folio.window.window.size = small;
    folio
        .runtime()
        .resized(small)
        .expect("the window takes its smallest rectangle");
    #[allow(clippy::cast_precision_loss)]
    let surface = [0.0, 0.0, width as f32, height as f32];
    surface
}

/// RED (Codex review of the branch, second pass, item 4) — **at the smallest window the list
/// stays inside it, and the pointer and the keyboard each reach the profile they ask for**: the
/// list shows as many items as the window's height holds (eight at most), its frame and every
/// item box inside the window; a press on the last item shown moves the page to it; and the
/// keyboard walked to the last profile keeps that item among the ones drawn, and `Enter` moves
/// the page there.
///
/// MUTATION: lay out eight items whatever the window's height (`profile_list_rows_that_fit`
/// unused in `preview_profile_list_layout`) — the list's foot leaves the window.
///
/// Run on macOS too: `cargo test -p bt-app --bin folio -- browser_profile_tests::at_the_smallest_window_the_profile_list_fits_and_is_reached`.
#[test]
fn at_the_smallest_window_the_profile_list_fits_and_is_reached() {
    if browser_profiles::profiles_open_here() {
        at_the_smallest_window_the_profile_list_fits_and_is_reached_where_profiles_open();
    } else {
        settings_has_no_profile_block();
    }
}

/// Where a profile opens (Windows).
fn at_the_smallest_window_the_profile_list_fits_and_is_reached_where_profiles_open() {
    let names = many_names(10);
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let (mut folio, leaf) = a_web_page_on("browser-profiles-smallest", &names, None);
    let surface = at_the_smallest_window(&mut folio);
    let list_up = |folio: &mut HeadlessFolio| {
        let layout = folio
            .runtime()
            .preview_menu_layout()
            .expect("the menu is up");
        let (frame, first, _) = layout.profile_list_view().expect("the list is out");
        let (_, items) = layout.profile_boxes().expect("the section is laid out");
        (frame, first, items)
    };
    let fits = |frame: [f32; 4], items: &[[f32; 4]]| {
        assert!(
            lies_inside(frame, surface),
            "the list {frame:?} lies inside the window {surface:?}"
        );
        for item in items {
            assert!(lies_inside(*item, frame), "item {item:?} inside {frame:?}");
        }
        assert!(
            (1..=crate::profiles::PROFILE_LIST_SHOWN).contains(&items.len()),
            "{} items shown",
            items.len()
        );
    };

    // The pointer: the row pressed puts the list out; the last item shown, pressed, is chosen.
    folio
        .runtime()
        .toggle_preview_menu(leaf.seat)
        .expect("the menu opens");
    let (row, _) = folio
        .runtime()
        .preview_menu_layout()
        .and_then(|layout| layout.profile_boxes())
        .expect("the section is laid out");
    let (x, y) = centre(row);
    let at = winit::dpi::PhysicalPosition::new(x, y);
    folio.press(at);
    folio.release(at);
    let (frame, first, items) = list_up(&mut folio);
    fits(frame, &items);
    let last_shown = first + items.len() - 1;
    let (x, y) = centre(items[items.len() - 1]);
    let at = winit::dpi::PhysicalPosition::new(x, y);
    folio.press(at);
    folio.release(at);
    assert_eq!(folio.window.preview_menu.leaf(), None, "the menu shut");
    assert_eq!(
        folio.window.web.get(&leaf).map(WebSeat::pane_profile),
        Some(match last_shown {
            0 => PaneProfile::Own,
            1 => PaneProfile::Blank,
            named => PaneProfile::Named(format!("p{}", named - 1)),
        }),
        "the item pressed is item {last_shown}"
    );

    // The keyboard: walked to the last profile, the item it is on is one of those drawn.
    folio
        .runtime()
        .toggle_preview_menu(leaf.seat)
        .expect("the menu opens");
    press_a_menu_key(&mut folio, NamedKey::ArrowRight, KeyCode::ArrowRight);
    for _ in 0..12 {
        press_a_menu_key(&mut folio, NamedKey::ArrowDown, KeyCode::ArrowDown);
    }
    press_a_menu_key(&mut folio, NamedKey::ArrowUp, KeyCode::ArrowUp);
    assert_eq!(
        folio.window.preview_menu.profiles_key(),
        Some(11),
        "on site 10, the last profile"
    );
    let (frame, first, items) = list_up(&mut folio);
    fits(frame, &items);
    assert!(
        (first..first + items.len()).contains(&11),
        "the keyboard's item is drawn: {first}..{}",
        first + items.len()
    );
    press_a_menu_key(&mut folio, NamedKey::Enter, KeyCode::Enter);
    assert_eq!(
        folio.window.web.get(&leaf).map(WebSeat::pane_profile),
        Some(PaneProfile::Named("p10".to_owned()))
    );
}

/// The stores a test's Mac profiles are given: a fresh UUID each, from a hasher's own random keys
/// (no process global of the test's), so two profiles never share one.
fn a_test_store() -> Option<String> {
    use std::hash::BuildHasher as _;
    let random = std::collections::hash_map::RandomState::new().hash_one(0_u8);
    Some(format!(
        "6f1c2a3b-4d5e-4f60-8a7b-{:012x}",
        random & 0xffff_ffff_ffff
    ))
}

/// What `settings.json` is known to hold as profile `id`'s store.
fn file_store_of(runtime: &Runtime<'_, Headless>, id: &str) -> Option<String> {
    runtime
        .app
        .settings_store
        .on_disk()
        .browser
        .profiles
        .iter()
        .find(|record| record.id == id)
        .and_then(|record| record.store.clone())
}

/// RED (Codex's second pass on ticket 14, items 1 and 3) — **a profile carried without a store
/// opens, from any pane, only once the file holds the store it is given, and only for each page's
/// latest choice**, through the runtime's own door with profiles kept as stores (a Mac's road, on
/// any machine): with the write held, the page chooses the profile twice and a second pane once —
/// nothing opens, and the store is in the records but not yet in the file; the turn the file
/// holds it moves both pages. Then a page chooses another store-less profile and, while that
/// write is held, Folio's own: the write lands and the page stays on Folio's own.
///
/// MUTATION: open a profile whose store the loaded records hold without asking the file (the
/// `store != on_file` test in `move_web_page_to_profile`) — the second choice opens at once.
/// MUTATION: drop the latest-choice check in `advance_browser_profiles` — the landed write pulls
/// the page back to the profile it left.
#[test]
fn a_store_given_to_a_profile_opens_only_from_the_file_and_only_for_the_latest_choice() {
    let (tab_one, seat_one) = tab_with_a_preview(1, vec![a_page_buffer()]);
    let (tab_two, seat_two) = tab_with_a_preview(2, vec![a_page_buffer()]);
    let mut folio =
        HeadlessFolio::with_tabs("browser-profiles-allocation", vec![tab_one, tab_two], 0);
    let one = LeafId {
        tab: TabId(1),
        seat: seat_one,
    };
    let two = LeafId {
        tab: TabId(2),
        seat: seat_two,
    };
    folio
        .window
        .web
        .insert(one, WebSeat::shown_without_an_engine(BOUNDS));
    folio
        .window
        .web
        .insert(two, WebSeat::shown_without_an_engine(BOUNDS));
    let web_folder = folio
        .app
        .profile_folders
        .web_folder()
        .expect("the scratch web folder")
        .to_path_buf();
    folio.app.profile_folders = browser_profiles::ProfileFolders::new(
        Some(web_folder),
        browser_profiles::ProfileKeeping::Stores { mint: a_test_store },
        Box::new(browser_profiles::HeldRemovals::default()),
        || {},
    );
    ready_profiles(&mut folio.runtime(), &["school Canvas", "home"]);
    let mut application = HeadlessApplication::of(folio);
    drain_profiles_until(
        &mut application,
        "the carried profiles in the file",
        |app| file_state_of(&app.runtime(), "p2") == Some(BrowserProfileStateV1::Ready),
    );
    let p1 = PaneProfile::Named(String::from("p1"));
    for leaf in [one, one, two] {
        application
            .runtime()
            .move_web_page_to_profile(leaf, &p1)
            .expect("the choice is answered");
    }
    {
        let runtime = application.runtime();
        assert_eq!(file_store_of(&runtime, "p1"), None, "the write is held");
        for leaf in [one, two] {
            assert_eq!(
                runtime.window.web.get(&leaf).map(WebSeat::pane_profile),
                Some(PaneProfile::Own),
                "nothing opens before the file holds the store"
            );
        }
    }
    drain_profiles_until(
        &mut application,
        "the store in the file and both pages on it",
        |app| {
            let runtime = app.runtime();
            [one, two].iter().all(|leaf| {
                runtime.window.web.get(leaf).map(WebSeat::pane_profile) == Some(p1.clone())
            })
        },
    );
    let given = file_store_of(&application.runtime(), "p1");
    assert!(
        given.as_deref().is_some_and(bt_persist::is_browser_store),
        "the file holds the store given: {given:?}"
    );

    let p2 = PaneProfile::Named(String::from("p2"));
    application
        .runtime()
        .move_web_page_to_profile(one, &p2)
        .expect("the choice is answered");
    application
        .runtime()
        .move_web_page_to_profile(one, &PaneProfile::Own)
        .expect("the newer choice is answered");
    drain_profiles_until(&mut application, "p2's store in the file", |app| {
        file_store_of(&app.runtime(), "p2").is_some()
    });
    profiles_turn(&mut application);
    assert_eq!(
        application
            .runtime()
            .window
            .web
            .get(&one)
            .map(WebSeat::pane_profile),
        Some(PaneProfile::Own),
        "the landed write does not pull the page back"
    );
}
