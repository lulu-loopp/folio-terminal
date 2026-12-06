//! **The person's browser profiles** (0.5.0 T-05-BROWSER-PROFILES, plan ticket 10; B1b on Windows,
//! the person's side; `docs/plans/design/browser-multi-instance-2026-11-30.md` §2, §6, §9).
//!
//! A web page in a pane is on one **browser profile** — the unit of its cookies, storage and
//! sign-ins. The word is *browser profile* everywhere, because the shells of `profiles.json` are
//! this product's *profiles*. Three kinds, and this module is where a pane's choice becomes the
//! environment it asks for ([`environment_request`]):
//!
//! - **Folio's own** — today's folder (`webhost::user_data_folder`), the previews and every page
//!   that was opened before 0.5.0. It is the default and nothing about it changes.
//! - **Blank** — a folder of its own, `BrowserProfiles\Blank\<id>`, made fresh for one pane and
//!   deleted when that pane closes, with a cleanup record so that a Folio that died is cleaned up
//!   after at the next start (ticket 6's keeper and sweep). The person's Blank has no debugging
//!   endpoint: only an agent's does (ticket 20).
//! - **Named** — a folder kept until the person deletes the profile,
//!   `BrowserProfiles\Named\<id>`, named after the record's id and never after the name the
//!   person gave it ([`named_folder`]). Two panes on one named profile share its environment.
//!
//! **The records** (`bt_persist::BrowserV1`) live in `settings.json` under `browser`, and the
//! functions here are the one writer of their contents: [`add_profile`], [`rename_profile`],
//! [`set_ask_before_acting`], [`set_social`], [`mark_used`] and [`advance_browser_profiles`]. An
//! add and a delete each wait for `settings.json` to hold one step before taking the next (Codex
//! review of the branch, P1): a profile's number is in the file before its folder is first opened,
//! and its `Removing` mark is in the file before its environment is retired and its folder removed
//! on a worker ([`remove_profile_folder`]); the record goes last. A delete is refused while a page
//! of any window is on the profile or a browser of it still runs
//! (`bt_platform::may_remove_browser_profile`, BMI §4).
//!
//! **Two flags the agents' doors read** ([`profile_flags`]): *Ask before acting* — an agent acts on
//! the profile's pages only through a proposal the person answers — read by the grant door (ticket
//! 22) and the browser tools (ticket 25); and *Social sites* — marking a profile so turns *Ask
//! before acting* on with it (BMI §2).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use bt_persist::{BrowserProfileStateV1, BrowserProfileV1, BrowserV1};
use bt_platform::{BrowserProfile, EnvironmentRequest, RemovalRefusal};

/// **Which browser profile a page's pane is on**, as the pane names it: a Blank's id is minted
/// only when its environment is asked for, so the choice and the request are two things.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) enum PaneProfile {
    /// Folio's own profile: today's folder.
    #[default]
    Own,
    /// A Blank profile of the pane's own, deleted when the pane closes.
    Blank,
    /// A named profile, by its record's id (`p<number>`).
    Named(String),
}

impl PaneProfile {
    /// **The choice a request was made for**: what the pane is on, read back off its environment.
    pub(crate) fn of(request: &EnvironmentRequest) -> Self {
        match request.profile() {
            BrowserProfile::Own => Self::Own,
            BrowserProfile::Blank(_) => Self::Blank,
            BrowserProfile::Named(id) => Self::Named(id.clone()),
        }
    }

    /// **The kind the tools name** (ticket 20; the coordinator's ruling 10): never a named
    /// profile's name or id.
    pub(crate) const fn kind(&self) -> bt_workbench::tool_face::BrowserProfileKind {
        use bt_workbench::tool_face::BrowserProfileKind;
        match self {
            Self::Own => BrowserProfileKind::Folio,
            Self::Blank => BrowserProfileKind::Blank,
            Self::Named(_) => BrowserProfileKind::Named,
        }
    }
}

// ── Where the folders are ─────────────────────────────────────────────────────

/// **Where named profiles keep their folders** (BMI §9): beside the web folder of Folio's own
/// profile, `Folio\BrowserProfiles\Named`, one folder per profile, named after its id. Never
/// inside the web folder or the Blank root, so no profile's folder overlaps another's
/// (`bt_platform::FolderKey::overlaps`).
pub(crate) fn named_profiles_root_beside(web_folder: &Path) -> Option<PathBuf> {
    web_folder
        .parent()
        .map(|folio| folio.join("BrowserProfiles").join("Named"))
}

/// **A named profile's folder**: `<root>\<id>`, and only for an id that is `p<number>` — a plain
/// folder name, so the folder is always directly inside the root, whatever a file said
/// (`bt_persist::browser_profile_number`). `None` for any other id.
pub(crate) fn named_folder(root: &Path, id: &str) -> Option<PathBuf> {
    bt_persist::browser_profile_number(id).map(|_| root.join(id))
}

/// **Whether this machine opens a page on any profile but Folio's own**
/// (`first_run::Capability::BrowserProfiles`, the one rule the Settings row is filtered by too),
/// and whether its engine has what a profile is kept in
/// (`bt_platform::browser_profile_stores_available`: a Mac before macOS 14 has not).
pub(crate) fn profiles_open_here() -> bool {
    profiles_open_on(
        bt_platform::host_platform(),
        bt_platform::browser_profile_stores_available(),
    )
}

/// **The same, asked of a named platform and engine** — so a test on any machine reads what a
/// Mac before macOS 14 offers (0.5.0 T-05-BROWSER-PROFILES-MACOS, ruling Q3): the platform must
/// keep profiles, and its engine must have the stores.
pub(crate) const fn profiles_open_on(platform: bt_platform::HostPlatform, stores: bool) -> bool {
    crate::first_run::Capability::BrowserProfiles.on(platform) && stores
}

/// **What a profile other than Folio's own is kept in on this machine** (0.5.0
/// T-05-BROWSER-PROFILES-MACOS): a folder of its own on Windows (ticket 10), a WebKit data store
/// named by a UUID on macOS. A value and not a `cfg`, so a test on any machine can ask the other
/// platform's road; `mint` is what hands a new store its identifier
/// (`bt_platform::mint_browser_store` in the product).
#[derive(Clone, Copy, Debug)]
pub(crate) enum ProfileKeeping {
    /// A folder per profile, named after its id, under the named root; a Blank's under the Blank
    /// root.
    Folders,
    /// A store per profile, its identifier in the profile's record; a Blank's minted per pane,
    /// with its cleanup record under the Blank root.
    Stores {
        /// A new store identifier, `None` where the engine makes none.
        mint: fn() -> Option<String>,
    },
}

impl ProfileKeeping {
    /// **This machine's**: stores on macOS, folders everywhere else.
    pub(crate) fn kept_here() -> Self {
        match bt_platform::host_platform() {
            bt_platform::HostPlatform::MacOs => Self::Stores {
                mint: bt_platform::mint_browser_store,
            },
            bt_platform::HostPlatform::Windows | bt_platform::HostPlatform::OtherUnix => {
                Self::Folders
            }
        }
    }

    /// **A new store identifier for a profile being added** — none where profiles are folders.
    pub(crate) fn mint_store(self) -> Option<String> {
        match self {
            Self::Folders => None,
            Self::Stores { mint } => mint(),
        }
    }
}

/// The process-wide count a Blank id carries, so two Blanks of one run never share one.
static BLANK_MINTED: AtomicU64 = AtomicU64::new(0);

/// **A Blank id no other Blank has**: this process's number, the time it was minted and a count of
/// this run's — so neither another Folio running beside this one nor a record a Folio that died
/// left behind for the next start's sweep names the same folder. A plain name
/// (`bt_platform::is_blank_id`).
pub(crate) fn mint_blank_id() -> String {
    let count = BLANK_MINTED.fetch_add(1, Ordering::Relaxed) + 1;
    let millis = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_millis());
    format!("person-{}-{millis}-{count}", std::process::id())
}

/// **An agent's Blank id**: [`mint_blank_id`]'s, spelt `agent-…` so a folder and its record say
/// whose pane made them.
fn mint_agent_blank_id() -> String {
    let count = BLANK_MINTED.fetch_add(1, Ordering::Relaxed) + 1;
    let millis = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_millis());
    format!("agent-{}-{millis}-{count}", std::process::id())
}

/// **The one request that carries a debugging endpoint** (0.5.0 ticket 20; Q34): a fresh Blank
/// under the Blank root beside `web_folder`, for a pane an agent opened through the tools — on
/// Windows; where profiles are stores (a Mac) the Blank is a store with none. It
/// takes the opener the tool credential named — the witness that only the agent's open can ask —
/// and nothing a person chooses reaches it: [`environment_request`] asks every person's Blank
/// without one, and Folio's own and a named profile have none to ask.
///
/// # Errors
///
/// A web folder with no folder above it.
pub(crate) fn agent_blank_request(
    web_folder: &Path,
    keeping: ProfileKeeping,
    _opener: &bt_workbench::session::BrowserOpener,
) -> Result<EnvironmentRequest, String> {
    let root = crate::webhost::blank_profiles_root_beside(web_folder)
        .ok_or_else(|| String::from("the web folder has no folder above it"))?;
    match keeping {
        ProfileKeeping::Folders => EnvironmentRequest::blank(&root, &mint_agent_blank_id(), true),
        // **A Mac's agent Blank is a store of its own, with no endpoint** (0.5.0
        // T-05-BROWSER-TOOLS; Q34: WebKit has none): it is driven by Folio's own browser tools.
        ProfileKeeping::Stores { mint } => {
            let store = mint().ok_or_else(|| String::from("no store was minted for a Blank"))?;
            EnvironmentRequest::blank_store(
                &root,
                &mint_agent_blank_id(),
                store,
                web_folder.to_path_buf(),
            )
        }
    }
}

/// **The request an agent's pane on the named profile `id` asks for** (0.5.0
/// T-05-BROWSER-TOOLS): the person's own request for that profile ([`environment_request`]),
/// which has no endpoint and can ask none — a named profile is driven only through Folio's own
/// browser tools (Q34). It takes the opener for [`agent_blank_request`]'s reason: only the
/// agent's open, after the grant door, asks.
///
/// # Errors
///
/// As [`environment_request`]'s.
pub(crate) fn agent_named_request(
    id: &str,
    web_folder: &Path,
    keeping: ProfileKeeping,
    store: Option<&str>,
    _opener: &bt_workbench::session::BrowserOpener,
) -> Result<EnvironmentRequest, String> {
    environment_request(
        &PaneProfile::Named(id.to_owned()),
        web_folder,
        keeping,
        store,
    )
}

/// **The generation a named profile stands at, to the grant door** (0.5.0 T-05-BROWSER-TOOLS):
/// generation 0, and never another. A profile's id is never handed out twice, and nothing behind
/// a profile is ever replaced by another — deleting it takes the id away, which the door reads as
/// a profile gone — so a grant given for it holds as long as the profile does. The door's facts
/// answer it for a profile that stands ([`profile_generation_now`]).
pub(crate) const PROFILE_GENERATION: bt_workbench::grant::Generation =
    bt_workbench::grant::Generation::new(0);

/// **The generation named profile `id` stands at now**, as the grant door's facts answer it
/// (`DoorFacts::generation_now` for a profile): [`PROFILE_GENERATION`] while it stands, `None`
/// once it is gone or going — the same answer [`named_profile_of`] composes a call under.
#[allow(
    dead_code,
    reason = "T-05-BROWSER-TOOLS until 2027-01-31: ticket 24's door facts' `generation_now` for a profile, wired by this ticket once 24's host is merged"
)]
pub(crate) fn profile_generation_now(
    browser: &BrowserV1,
    id: &str,
) -> Option<bt_workbench::grant::Generation> {
    named_profile_of(browser, id).map(|profile| profile.generation)
}

/// **A ready named profile as the grant door asks for it** (0.5.0 T-05-BROWSER-TOOLS): its typed
/// id (`profile:p<n>`), its generation, and the label the card names it by.
fn for_the_door(
    record: &BrowserProfileV1,
) -> Option<bt_workbench::tool_face::browser_tools::NamedProfile> {
    Some(bt_workbench::tool_face::browser_tools::NamedProfile {
        resource: bt_workbench::grant::ResourceId::new(
            bt_workbench::grant::ResourceKind::Profile,
            &record.id,
        )?,
        generation: PROFILE_GENERATION,
        // EN; zh pending for the Chinese pass (the card's statement around it is translated).
        label: format!("browser profile \"{}\"", record.name),
    })
}

/// **The person's ready named profile called `name`** (letter case aside, as names are unique),
/// for an agent's `browser_open` — `None` for no such profile, or one not ready.
pub(crate) fn named_profile_called(
    browser: &BrowserV1,
    name: &str,
) -> Option<bt_workbench::tool_face::browser_tools::NamedProfile> {
    browser
        .profiles
        .iter()
        .find(|record| {
            record.state == BrowserProfileStateV1::Ready
                && record.name.to_lowercase() == name.to_lowercase()
        })
        .and_then(for_the_door)
}

/// **The named profile `id` as the grant door asks for it** — `None` once it is gone or going.
pub(crate) fn named_profile_of(
    browser: &BrowserV1,
    id: &str,
) -> Option<bt_workbench::tool_face::browser_tools::NamedProfile> {
    browser
        .profiles
        .iter()
        .find(|record| record.state == BrowserProfileStateV1::Ready && record.id == id)
        .and_then(for_the_door)
}

/// **Whether the page at `address` is on a site the person listed as social** (0.5.0
/// T-05-BROWSER-TOOLS; BMI §6): its host, or a subdomain of a listed site. An address with no
/// host is on none.
pub(crate) fn on_a_social_site(browser: &BrowserV1, address: &str) -> bool {
    crate::webnav::host_of(address).is_some_and(|host| browser.is_social_host(&host))
}

/// **The environment a pane on `profile` asks for**, beside Folio's own web folder
/// `web_folder`, kept as `keeping` says; `store` is a named profile's record's store
/// (`BrowserProfileV1::store`), read where profiles are stores.
///
/// - Folio's own: that folder, as every page before 0.5.0.
/// - Blank: a fresh id under the Blank root, with its cleanup record and **no endpoint** — a
///   person's pane, not an agent's (Q34). Where profiles are stores, a fresh store too.
/// - Named: its folder under the named root, by its id; where profiles are stores, its record's
///   store, Folio's own web folder keeping its rule lists.
///
/// # Errors
///
/// A folder this machine cannot name, a named id that is not `p<number>`, a store the engine
/// could not mint, or a named profile whose record names no store.
pub(crate) fn environment_request(
    profile: &PaneProfile,
    web_folder: &Path,
    keeping: ProfileKeeping,
    store: Option<&str>,
) -> Result<EnvironmentRequest, String> {
    match (profile, keeping) {
        (PaneProfile::Own, _) => Ok(EnvironmentRequest::own(web_folder.to_path_buf())),
        (PaneProfile::Blank, keeping) => {
            let root = crate::webhost::blank_profiles_root_beside(web_folder)
                .ok_or_else(|| String::from("the web folder has no folder above it"))?;
            match keeping {
                ProfileKeeping::Folders => {
                    EnvironmentRequest::blank(&root, &mint_blank_id(), false)
                }
                ProfileKeeping::Stores { mint } => {
                    let store =
                        mint().ok_or_else(|| String::from("no store was minted for a Blank"))?;
                    EnvironmentRequest::blank_store(
                        &root,
                        &mint_blank_id(),
                        store,
                        web_folder.to_path_buf(),
                    )
                }
            }
        }
        (PaneProfile::Named(id), ProfileKeeping::Folders) => {
            let folder = named_profiles_root_beside(web_folder)
                .and_then(|root| named_folder(&root, id))
                .ok_or_else(|| format!("{id:?} names no browser profile's folder"))?;
            Ok(EnvironmentRequest::named(id.clone(), folder))
        }
        (PaneProfile::Named(id), ProfileKeeping::Stores { .. }) => {
            let store = store
                .filter(|store| bt_persist::is_browser_store(store))
                .ok_or_else(|| format!("{id:?} names no browser profile's store"))?;
            Ok(EnvironmentRequest::named_store(
                id.clone(),
                store.to_owned(),
                web_folder.to_path_buf(),
            ))
        }
    }
}

/// **The store a page on the named profile `id` asks for** (0.5.0 T-05-BROWSER-PROFILES-MACOS):
/// its record's, if it has one — `None` for no record, or one with no store yet (a profile
/// carried from before v46, which opens through the store it is given first,
/// [`ProfileRows::begin_store_allocation`]).
///
/// # Errors
///
/// **A record naming a retired store** (Codex review item 5): a deleted profile's store, which a
/// stale or restored copy of the file can still name. It is never opened — WebKit would make a
/// new, empty store under the identifier it removed — and the record's line says its folder could
/// not be found; `Delete` takes it out.
pub(crate) fn named_store_of<'a>(
    browser: &'a BrowserV1,
    id: &str,
) -> Result<Option<&'a str>, String> {
    let store = browser
        .profiles
        .iter()
        .find(|record| record.id == id)
        .and_then(|record| record.store.as_deref());
    match store {
        Some(store) if browser.is_retired(store) => Err(format!(
            "{id:?} names a deleted profile's store, which is not opened again"
        )),
        other => Ok(other),
    }
}

/// Whether the record names a deleted profile's store ([`named_store_of`]).
fn names_a_retired_store(browser: &BrowserV1, record: &BrowserProfileV1) -> bool {
    record
        .store
        .as_deref()
        .is_some_and(|store| browser.is_retired(store))
}

// ── A page's ⌄ list ───────────────────────────────────────────────────────────

/// **What an item of a page's browser profile list does** (`Open in profile ▸`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ProfileListItem {
    /// Move the page to this profile.
    Open(PaneProfile),
    /// `New profile…`: the Settings form that names one, the page moving to it once it is added.
    New,
}

/// **The list's items, top to bottom, with their words**: Folio's own, Blank, each named profile
/// that is ready in the order the records keep them, then `New profile…` — the last two only from
/// the Folio that writes `settings.json` (`named`). Another Folio over the same data folder opens
/// no named profile: the writer could not ask its browsers before deleting one (the section on
/// what a delete proves, below).
pub(crate) fn profile_list(browser: &BrowserV1, named: bool) -> Vec<(ProfileListItem, String)> {
    use crate::i18n::Text;
    let ready = browser.profiles.iter().filter(move |record| {
        named
            && record.state == BrowserProfileStateV1::Ready
            && !names_a_retired_store(browser, record)
    });
    [
        (
            ProfileListItem::Open(PaneProfile::Own),
            Text::BrowserProfileFolio.text().to_owned(),
        ),
        (
            ProfileListItem::Open(PaneProfile::Blank),
            Text::BrowserProfileBlank.text().to_owned(),
        ),
    ]
    .into_iter()
    .chain(ready.map(|record| {
        (
            ProfileListItem::Open(PaneProfile::Named(record.id.clone())),
            record.name.clone(),
        )
    }))
    .chain(named.then(|| {
        (
            ProfileListItem::New,
            Text::BrowserProfileNew.text().to_owned(),
        )
    }))
    .collect()
}

// ── The records ───────────────────────────────────────────────────────────────

/// **Why a name was not taken**, said on the form's name row.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ProfileNameRefusal {
    /// Nothing was typed.
    Missing,
    /// Too long, or with a line break or other control character in it.
    Malformed,
    /// Another profile is called that, letter case aside.
    Taken,
}

impl ProfileNameRefusal {
    /// The sentence the name row says in place of its own.
    pub(crate) fn text(self) -> &'static str {
        match self {
            Self::Missing => crate::i18n::Text::BrowserProfileNameMissing.text(),
            Self::Malformed => crate::i18n::Text::BrowserProfileNameMalformed.text(),
            Self::Taken => crate::i18n::Text::BrowserProfileNameTaken.text(),
        }
    }
}

/// **The name a typed one becomes**: trimmed, then held to what a record takes
/// (`bt_persist::is_browser_profile_name`) and to no other profile having it — `except` is the
/// profile being renamed, which may keep its own name in other letters.
fn accepted_name(
    browser: &BrowserV1,
    typed: &str,
    except: Option<&str>,
) -> Result<String, ProfileNameRefusal> {
    let name = typed.trim();
    if name.is_empty() {
        return Err(ProfileNameRefusal::Missing);
    }
    if !bt_persist::is_browser_profile_name(name) {
        return Err(ProfileNameRefusal::Malformed);
    }
    let lowered = name.to_lowercase();
    if browser
        .profiles
        .iter()
        .any(|record| Some(record.id.as_str()) != except && record.name.to_lowercase() == lowered)
    {
        return Err(ProfileNameRefusal::Taken);
    }
    Ok(name.to_owned())
}

/// **Why a profile was not added, or not renamed** — the name form's refusal.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum AddProfileRefusal {
    /// The name, with why.
    Name(ProfileNameRefusal),
    /// Every profile number has been handed out.
    NoNumber,
    /// `settings.json` could not take the record, so nothing was added.
    NotWritten,
    /// This Folio does not write `settings.json`, so it adds no profile.
    NotThisFolio,
}

impl AddProfileRefusal {
    /// The sentence the form's name row says in place of its own.
    pub(crate) fn text(self) -> &'static str {
        use crate::i18n::Text;
        match self {
            Self::Name(refusal) => refusal.text(),
            Self::NoNumber => Text::BrowserProfileNoNumber.text(),
            Self::NotWritten => Text::BrowserProfileAddNotWritten.text(),
            Self::NotThisFolio => Text::BrowserProfileNotThisFolio.text(),
        }
    }
}

/// **Add a named profile** called `typed`, made at `now` (seconds since 1970), and answer its id.
/// The record is `Reserving`: its number is taken, and nothing opens on it until the file holds it
/// ([`advance_browser_profiles`]). Its folder is not made here: the engine makes it when a pane
/// first opens on the profile. Where profiles are stores, its store's identifier is minted here
/// (`store`) and kept in the record, never handed out again.
///
/// # Errors
///
/// The name's refusal, or no number left.
pub(crate) fn add_profile(
    browser: &mut BrowserV1,
    typed: &str,
    now: u64,
    store: Option<String>,
) -> Result<String, AddProfileRefusal> {
    let name = accepted_name(browser, typed, None).map_err(AddProfileRefusal::Name)?;
    let number = browser.next_number().ok_or(AddProfileRefusal::NoNumber)?;
    let id = format!("p{number}");
    browser.minted = number;
    browser.profiles.push(BrowserProfileV1 {
        id: id.clone(),
        name,
        made: now,
        used: 0,
        ask_before_acting: false,
        social: false,
        state: BrowserProfileStateV1::Reserving,
        store,
    });
    Ok(id)
}

/// **Rename the profile `id`** to `typed`. Its id, its folder and every grant that names it stay.
///
/// # Errors
///
/// The name's refusal. An id no record has changes nothing and is not an error: the profile was
/// deleted under the form.
pub(crate) fn rename_profile(
    browser: &mut BrowserV1,
    id: &str,
    typed: &str,
) -> Result<(), ProfileNameRefusal> {
    let name = accepted_name(browser, typed, Some(id))?;
    if let Some(record) = browser.profiles.iter_mut().find(|record| record.id == id) {
        record.name = name;
    }
    Ok(())
}

/// **Turn *Ask before acting* on or off** for the profile `id`. Answers whether a record changed.
pub(crate) fn set_ask_before_acting(browser: &mut BrowserV1, id: &str, on: bool) -> bool {
    browser
        .profiles
        .iter_mut()
        .find(|record| record.id == id && record.ask_before_acting != on)
        .map(|record| record.ask_before_acting = on)
        .is_some()
}

/// **Mark the profile `id` as one used for social sites, or not.** Marking it turns *Ask before
/// acting* on with it (BMI §2: on by default for a profile the person marks as a social site);
/// unmarking leaves *Ask before acting* as it is, since the person may have set it for its own
/// sake. Answers whether a record changed.
pub(crate) fn set_social(browser: &mut BrowserV1, id: &str, on: bool) -> bool {
    let Some(record) = browser.profiles.iter_mut().find(|record| record.id == id) else {
        return false;
    };
    let before = (record.social, record.ask_before_acting);
    record.social = on;
    if on {
        record.ask_before_acting = true;
    }
    before != (record.social, record.ask_before_acting)
}

/// **A pane opened on the profile `id` at `now`.** Answers whether the record changed.
pub(crate) fn mark_used(browser: &mut BrowserV1, id: &str, now: u64) -> bool {
    browser
        .profiles
        .iter_mut()
        .find(|record| record.id == id && record.used != now)
        .map(|record| record.used = now)
        .is_some()
}

/// **The two flags of a named profile the agents' doors read** — the grant door (ticket 22) and
/// the browser tools (ticket 25).
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct ProfileFlags {
    /// An agent acts on this profile's pages only through a proposal the person answers.
    pub(crate) ask_before_acting: bool,
    /// The person uses this profile for social sites.
    pub(crate) social: bool,
}

/// **The flags of the profile `id`**, or `None` for an id no record has (Folio's own and a Blank
/// have none: neither is a named profile).
pub(crate) fn profile_flags(browser: &BrowserV1, id: &str) -> Option<ProfileFlags> {
    browser
        .profiles
        .iter()
        .find(|record| record.id == id)
        .map(|record| ProfileFlags {
            ask_before_acting: record.ask_before_acting,
            social: record.social,
        })
}

// ── Between a press and the file (Codex review of T-05-BROWSER-PROFILES, P1) ──────────────────
//
// An add and a delete each take more than one step, and each step waits for `settings.json` to
// hold the step before it — the connectors' rule (`connector_accounts::advance_connectors`), for a
// folder instead of a secret:
//
// - **An add** stores its record `Reserving`, its number taken. Nothing opens on it until the file
//   holds that record: then it is `Ready`, the form closes, and the page that asked moves to it. A
//   write refused takes the record back out, and the form says so. A Folio that does not write
//   `settings.json` adds nothing.
// - **A delete** is decided at the application's turn, where every window's pages can be asked
//   ([`advance_browser_profiles`]): refused while a page of any window is on the profile or the
//   platform says a browser of it runs; otherwise the record is stored `Removing`, and from that
//   moment nothing opens on it. Once the file holds `Removing`, the profile's environment is
//   retired (`bt_platform::retire_browser_profile`, asking again) and its folder removed on a
//   worker; the record goes only when the worker says the folder has. A removal that failed leaves
//   the record `Removing` and its line saying so, and `Delete` begins it again; a start that finds
//   a record `Removing` begins it again too.
//
// **What "no page and no browser" proves, and what it cannot.** The platform's answer is this
// process's map, and this process's windows are every page it has. A second Folio over the same
// data folder (one that does not write `settings.json`) could hold a browser this map does not
// see, and nothing here could ask it — so that Folio never opens a named profile at all
// ([`profile_list`], `Runtime::move_web_page_to_profile`), and the writer's map is the whole of
// who may hold one.

/// **What a profile's line says under its name**, beside its switches.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ProfileNote {
    /// `Delete` was refused: a page of some window is on the profile, or a browser of it runs.
    InUse,
    /// Its folder is being removed.
    Deleting,
    /// Its folder could not be removed: the profile stays marked for deletion, and `Delete` tries
    /// again.
    FolderLeft,
    /// **This launch names no folder for it** (Codex review of T-05-BROWSER-PROFILES, second
    /// pass, item 3): the machine's local application-data folder is not known here, so the
    /// profile's folder — which an earlier launch may have made — can be neither found nor
    /// removed. The profile stays marked for deletion, and `Delete` (or the next start) tries
    /// again.
    FolderNotFound,
    /// `settings.json` could not take the deletion, so the profile stays.
    NotWritten,
    /// This Folio does not write `settings.json`, so it changes no profile.
    NotThisFolio,
}

impl ProfileNote {
    /// The sentence, in the window's language.
    pub(crate) fn text(self) -> &'static str {
        use crate::i18n::Text;
        match self {
            Self::InUse => Text::BrowserProfileNotDeleted.text(),
            Self::Deleting => Text::BrowserProfileDeleting.text(),
            Self::FolderLeft => Text::BrowserProfileFolderLeft.text(),
            Self::FolderNotFound => Text::BrowserProfileFolderNotFound.text(),
            Self::NotWritten => Text::BrowserProfileDeleteNotWritten.text(),
            Self::NotThisFolio => Text::BrowserProfileNotThisFolio.text(),
        }
    }

    /// Whether the note says how one press went, and goes at the next press on the block; the
    /// other two say where the profile stands, and stay while it does.
    fn passes(self) -> bool {
        matches!(self, Self::InUse | Self::NotWritten | Self::NotThisFolio)
    }
}

/// **The add under way**: its profile, the window whose form asked, and the page it is for.
struct AddUnderWay {
    id: String,
    window: winit::window::WindowId,
    for_page: Option<crate::LeafId>,
}

/// **What the application holds between a press and its answer**, for every window (each window's
/// block shows the same profiles). Its fields are this module's alone: the presses and
/// [`advance_browser_profiles`] are the only things that move them.
#[derive(Default)]
pub(crate) struct ProfileRows {
    /// What each profile's line says, by its id.
    notes: BTreeMap<String, ProfileNote>,
    /// The one add whose record is on its way to the file.
    add: Option<AddUnderWay>,
    /// `Delete` pressed, decided at the next turn, in the order pressed.
    deletes: Vec<String>,
    /// The profiles whose folder's removal is out.
    out: BTreeSet<String>,
    /// **The stores on their way to the file** (Codex review of ticket 14, item 6): a profile
    /// carried from before v46 has no store on a Mac; the page that asks for it first gives it
    /// one, and every page that asks for it moves there once the file holds it.
    allocations: Vec<AllocationUnderWay>,
    /// **Each page's latest profile choice**, by the number it was given (Codex's second pass,
    /// item 3): a store's write that lands after the page chose again moves it nowhere.
    choices: Vec<(crate::LeafId, u64)>,
    /// The number the last choice was given.
    chosen: u64,
}

/// **A store given to a profile that had none, on its way to the file**: the profile, the page
/// that asked, by its window, and the number its choice was given.
struct AllocationUnderWay {
    id: String,
    window: winit::window::WindowId,
    page: crate::LeafId,
    choice: u64,
}

impl ProfileRows {
    /// What `id`'s line says, if anything.
    pub(crate) fn line_note(&self, id: &str) -> Option<ProfileNote> {
        self.notes.get(id).copied()
    }

    /// Whether an add's record is on its way to the file — a test's look; the form's foot asks
    /// [`Self::begin_add`], which adds nothing while one is.
    #[cfg(test)]
    pub(crate) fn add_is_out(&self) -> bool {
        self.add.is_some()
    }

    /// **A press on the block**: the notes that say how a press went are taken away.
    pub(crate) fn forget_passing_notes(&mut self) {
        self.notes.retain(|_, note| !note.passes());
    }

    /// **`Add` on the name form**: a record for `typed`, made at `now`, stored `Reserving` in
    /// `browser`, for `window`'s form and the page `for_page` that asked — with a store minted
    /// where `keeping` keeps profiles in stores. Answers whether a record was added, for the
    /// caller to store; nothing while another add is out.
    ///
    /// # Errors
    ///
    /// The name's refusal, no number left, or this Folio not writing `settings.json`.
    pub(crate) fn begin_add(
        &mut self,
        browser: &mut BrowserV1,
        typed: &str,
        now: u64,
        asker: (winit::window::WindowId, Option<crate::LeafId>),
        writes: bool,
        keeping: ProfileKeeping,
    ) -> Result<bool, AddProfileRefusal> {
        if self.add.is_some() {
            return Ok(false);
        }
        let id = add_profile(browser, typed, now, keeping.mint_store())?;
        if !writes {
            return Err(AddProfileRefusal::NotThisFolio);
        }
        let (window, for_page) = asker;
        self.add = Some(AddUnderWay {
            id,
            window,
            for_page,
        });
        Ok(true)
    }

    /// **A page asks for the named profile `id`, which has no store yet** (0.5.0
    /// T-05-BROWSER-PROFILES-MACOS, Codex review item 6): where profiles are stores, the record is
    /// given one — minted here, written through `settings.json` like an add's reservation — and the
    /// page `asker` moves there at the turn the file holds it ([`advance_browser_profiles`]), never
    /// before. Answers whether a record changed, for the caller to store; a page asking while the
    /// store is on its way waits for the same write.
    pub(crate) fn begin_store_allocation(
        &mut self,
        browser: &mut BrowserV1,
        id: &str,
        asker: (winit::window::WindowId, crate::LeafId, u64),
        keeping: ProfileKeeping,
    ) -> bool {
        let Some(record) = browser.profiles.iter_mut().find(|record| record.id == id) else {
            return false;
        };
        let (window, page, choice) = asker;
        let under_way = AllocationUnderWay {
            id: id.to_owned(),
            window,
            page,
            choice,
        };
        // **A store the file does not hold yet is waited for, whoever asks** (Codex's second
        // pass, item 1): the caller asks here for every profile whose store is not on disk, so a
        // second choice — this page again, or another — joins the write already under way and
        // never opens a store a refused write could take back.
        if record.store.is_some() {
            self.allocations.push(under_way);
            return false;
        }
        let Some(store) = keeping.mint_store() else {
            return false;
        };
        record.store = Some(store);
        self.allocations.push(under_way);
        true
    }

    /// **`Delete` on `id`'s line**: decided at the next turn, which can ask every window
    /// ([`advance_browser_profiles`]). Nothing while its folder's removal is out; nothing but the
    /// line saying why from a Folio that does not write `settings.json`.
    pub(crate) fn ask_delete(&mut self, id: &str, writes: bool) {
        if !writes {
            self.notes.insert(id.to_owned(), ProfileNote::NotThisFolio);
            return;
        }
        if self.out.contains(id) {
            return;
        }
        // A left folder is asked for again; a deletion whose mark is on its way still says so.
        if self.notes.get(id) != Some(&ProfileNote::Deleting) {
            self.notes.remove(id);
        }
        self.deletes.push(id.to_owned());
    }

    /// **A page chose a profile**: the choice's number, the page's latest from now on — a store's
    /// write that lands for an earlier choice of the page moves it nowhere.
    pub(crate) fn note_choice(&mut self, page: crate::LeafId) -> u64 {
        self.chosen += 1;
        let chosen = self.chosen;
        match self.choices.iter_mut().find(|(leaf, _)| *leaf == page) {
            Some((_, latest)) => *latest = chosen,
            None => self.choices.push((page, chosen)),
        }
        chosen
    }

    /// Whether `choice` is still `page`'s latest.
    fn is_latest_choice(&self, page: crate::LeafId, choice: u64) -> bool {
        self.choices
            .iter()
            .any(|(leaf, latest)| *leaf == page && *latest == choice)
    }

    /// What every line says and whether an add is out: a turn that changes it redraws.
    fn shown(&self) -> (BTreeMap<String, ProfileNote>, bool) {
        (self.notes.clone(), self.add.is_some())
    }

    /// Whether a store given to `id` is on its way to the file — a test's look.
    #[cfg(test)]
    pub(crate) fn allocation_is_out(&self, id: &str) -> bool {
        self.allocations
            .iter()
            .any(|allocation| allocation.id == id)
    }
}

/// **What a deleted profile leaves to remove** (0.5.0 T-05-BROWSER-PROFILES-MACOS): its folder
/// (Windows), its store (macOS), or nothing — a store-kept profile whose record names no store
/// never had one made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ProfileRemains {
    /// The folder, removed on a worker ([`remove_profile_folder`]).
    Folder(PathBuf),
    /// The store, by its identifier, removed by the engine once no page of this process holds it
    /// (`bt_platform::remove_browser_store`).
    Store(String),
    /// Nothing was ever made: the record goes at once.
    Nothing,
}

/// **A folder removal's answer**: the profile's id, and whether its folder is gone.
pub(crate) struct FolderAnswer {
    id: String,
    outcome: Result<(), String>,
}

/// **The one way a folder removal answers**: handed to the remover with the folder, answered once
/// with the removal's outcome — or, dropped unanswered (a worker that could not start, or one that
/// panicked), with a failure, so no removal is left out for good.
pub(crate) struct FolderAnswerer {
    id: String,
    remains: ProfileRemains,
    answers: std::sync::mpsc::Sender<FolderAnswer>,
    wake: Arc<dyn Fn() + Send + Sync>,
    answered: bool,
}

impl FolderAnswerer {
    /// What to remove.
    pub(crate) fn remains(&self) -> &ProfileRemains {
        &self.remains
    }

    /// **The removal ended**, with its outcome: queued for the window, and the window woken.
    pub(crate) fn answer(mut self, outcome: Result<(), String>) {
        self.hand_over_the_answer(outcome);
    }

    fn hand_over_the_answer(&mut self, outcome: Result<(), String>) {
        if self.answered {
            return;
        }
        self.answered = true;
        // A door that has gone (the application ended) has nobody left to tell.
        let _ = self.answers.send(FolderAnswer {
            id: std::mem::take(&mut self.id),
            outcome,
        });
        (self.wake)();
    }
}

impl Drop for FolderAnswerer {
    fn drop(&mut self) {
        self.hand_over_the_answer(Err(String::from("the removal ended without an answer")));
    }
}

/// **What removes a deleted profile's folder**: the product's worker ([`FolderWorker`]), or a
/// test's hand.
pub(crate) trait FolderRemover {
    /// Begin removing `answerer`'s folder; the answerer is answered once, from whichever thread
    /// removed it.
    fn begin(&self, answerer: FolderAnswerer);
}

/// **The product's remover**: a worker of its own per folder ([`remove_profile_folder`]); a
/// store asked of the engine, on the window thread this is begun on
/// (`bt_platform::remove_browser_store`), its answer handed to the answerer; nothing at all
/// answered at once.
pub(crate) struct FolderWorker;

impl FolderRemover for FolderWorker {
    fn begin(&self, answerer: FolderAnswerer) {
        match answerer.remains.clone() {
            ProfileRemains::Folder(_) => remove_profile_folder(answerer),
            ProfileRemains::Store(store) => {
                let profile = BrowserProfile::Named(answerer.id.clone());
                bt_platform::remove_browser_store(
                    &profile,
                    &store,
                    Box::new(move |outcome| {
                        if let Err(error) = &outcome {
                            crate::diagnostics::note(&format!(
                                "web: a deleted browser profile's store was left: {error}"
                            ));
                        }
                        answerer.answer(outcome);
                    }),
                );
            }
            ProfileRemains::Nothing => answerer.answer(Ok(())),
        }
    }
}

/// **Remove a deleted profile's folder, on a worker** (`folio-profile-folder`): a profile's cache
/// can be large, and the window thread waits on no disk. The answer goes back through
/// `answerer`, and the loop is woken for it (`AppEvent::BrowserProfilesAnswered`); a worker that
/// cannot start drops the answerer, which answers that the folder was not removed.
pub(crate) fn remove_profile_folder(answerer: FolderAnswerer) {
    let started = bt_platform::spawn_at_priority(
        "folio-profile-folder",
        bt_platform::ThreadPriority::BelowNormal,
        move |worker| {
            let outcome = match answerer.remains() {
                ProfileRemains::Folder(folder) => remove_folder(worker, folder),
                ProfileRemains::Store(_) | ProfileRemains::Nothing => Ok(()),
            };
            if let Err(error) = &outcome {
                crate::diagnostics::note(&format!(
                    "web: a deleted browser profile's folder was left: {error}"
                ));
            }
            answerer.answer(outcome.map_err(|error| error.to_string()));
        },
    );
    if let Err(error) = started {
        crate::diagnostics::note(&format!(
            "web: a deleted browser profile's folder could not be removed: {error}"
        ));
    }
}

/// The worker's one step: the folder and everything in it, or nothing when it was never made (a
/// profile no pane ever opened on has no folder).
fn remove_folder(
    _worker: &bt_platform::admission::WorkerCtx,
    folder: &Path,
) -> std::io::Result<()> {
    match std::fs::remove_dir_all(folder) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        other => other,
    }
}

/// **The application's door to the profiles' folders**: where Folio's own web folder is on this
/// machine — the named profiles' folders are beside it ([`named_profiles_root_beside`]) — the
/// remover, and the queue its answers wait in with the wake that tells the loop there is one.
/// Handed to the application at its assembly, so a window built for a test is given a scratch
/// folder and a remover the test answers, and never names this machine's own.
pub(crate) struct ProfileFolders {
    web_folder: Option<PathBuf>,
    keeping: ProfileKeeping,
    remover: Box<dyn FolderRemover>,
    answers: std::sync::mpsc::Sender<FolderAnswer>,
    answered: std::sync::mpsc::Receiver<FolderAnswer>,
    /// The Blank store records the start's worker read, for the window thread's sweep.
    records_read: std::sync::mpsc::Sender<BlankStoreRecords>,
    records: std::sync::mpsc::Receiver<BlankStoreRecords>,
    wake: Arc<dyn Fn() + Send + Sync>,
}

/// **The Blank store records under a data folder's Blank root**, each with what was read of it
/// (`bt_platform::read_blank_store_records`).
type BlankStoreRecords = Vec<(PathBuf, Result<bt_platform::BlankStoreRecord, String>)>;

impl ProfileFolders {
    /// A door over `web_folder` — `None` where this machine names none — keeping profiles as
    /// `keeping` says, removing with `remover` and waking the loop with `wake` when there is an
    /// answer or a turn is asked for.
    pub(crate) fn new(
        web_folder: Option<PathBuf>,
        keeping: ProfileKeeping,
        remover: Box<dyn FolderRemover>,
        wake: impl Fn() + Send + Sync + 'static,
    ) -> Self {
        let (answers, answered) = std::sync::mpsc::channel();
        let (records_read, records) = std::sync::mpsc::channel();
        Self {
            web_folder,
            keeping,
            remover,
            answers,
            answered,
            records_read,
            records,
            wake: Arc::new(wake),
        }
    }

    /// **Read the Blank store records for the start's sweep, on a worker** (0.5.0
    /// T-05-BROWSER-PROFILES-MACOS; `folio-blank-store-records`): where profiles are stores, the
    /// records under the Blank root beside the web folder, handed back with a wake — the window
    /// thread reads no disk — and swept when the loop takes them ([`sweep_stores_read`]). Nothing
    /// where profiles are folders (their own sweep is `webhost::sweep_blank_browsers_at_start`) or
    /// no web folder is named; a worker that cannot start is said, and nothing is swept.
    pub(crate) fn begin_store_sweep(&self) {
        let ProfileKeeping::Stores { .. } = self.keeping else {
            return;
        };
        let Some(root) = self
            .web_folder
            .as_deref()
            .and_then(crate::webhost::blank_profiles_root_beside)
        else {
            return;
        };
        let (read, wake) = (self.records_read.clone(), Arc::clone(&self.wake));
        let started = bt_platform::spawn_at_priority(
            "folio-blank-store-records",
            bt_platform::ThreadPriority::BelowNormal,
            move |worker| {
                // A loop that has gone (the application ended) has nobody left to sweep.
                let _ = read.send(bt_platform::read_blank_store_records(worker, &root));
                wake();
            },
        );
        if let Err(error) = started {
            crate::diagnostics::note(&format!(
                "web: the sweep of Blank browser stores left behind could not start: {error}"
            ));
        }
    }

    /// The records the start's worker read, once it has answered.
    fn take_store_records(&self) -> Option<BlankStoreRecords> {
        self.records.try_recv().ok()
    }

    /// Folio's own web folder on this machine, beside which every other profile's folder is.
    pub(crate) fn web_folder(&self) -> Option<&Path> {
        self.web_folder.as_deref()
    }

    /// What profiles are kept in here.
    pub(crate) const fn profile_keeping(&self) -> ProfileKeeping {
        self.keeping
    }

    /// **The folder of the named profile `id`**: under the named root beside the web folder —
    /// `None` where there is no web folder, or `id` is not `p<number>`.
    pub(crate) fn named_folder(&self, id: &str) -> Option<PathBuf> {
        self.web_folder
            .as_deref()
            .and_then(named_profiles_root_beside)
            .and_then(|root| named_folder(&root, id))
    }

    /// **What the named profile `record` leaves to remove**: its folder where profiles are
    /// folders (`None` where this launch names none), its record's store where they are stores,
    /// or nothing when the record names no store.
    fn remains_of(&self, record: &BrowserProfileV1) -> Option<ProfileRemains> {
        match self.keeping {
            ProfileKeeping::Folders => self.named_folder(&record.id).map(ProfileRemains::Folder),
            ProfileKeeping::Stores { .. } => Some(
                record
                    .store
                    .clone()
                    .map_or(ProfileRemains::Nothing, ProfileRemains::Store),
            ),
        }
    }

    /// **Wake the loop for a turn of the profiles'**, with no answer queued: a `Delete` pressed.
    pub(crate) fn ask_for_a_turn(&self) {
        (self.wake)();
    }

    fn begin_removal(&self, id: &str, remains: ProfileRemains) {
        self.remover.begin(FolderAnswerer {
            id: id.to_owned(),
            remains,
            answers: self.answers.clone(),
            wake: Arc::clone(&self.wake),
            answered: false,
        });
    }

    fn take_answers(&self) -> Vec<FolderAnswer> {
        self.answered.try_iter().collect()
    }
}

/// **The start's sweep of a Mac's Blank stores, once the worker read their records**
/// ([`ProfileFolders::begin_store_sweep`]) — on the window thread, WebKit's: a store whose record
/// names a Folio that has exited is removed, then its record; a store neither a record nor a
/// profile of `browser` names is counted and left, every Folio data folder on the Mac sharing the
/// application's one store area (ruling Q1). Its lines are counts, never identifiers. Nothing
/// until the records are read, and nothing again after.
pub(crate) fn sweep_stores_read(folders: &ProfileFolders, browser: &BrowserV1) {
    let Some(records) = folders.take_store_records() else {
        return;
    };
    let named = browser
        .profiles
        .iter()
        .filter_map(|record| record.store.clone())
        .collect();
    bt_platform::sweep_browser_stores(
        records,
        named,
        Box::new(|line| crate::diagnostics::note(&line)),
    );
}

/// **What the platform is asked about a profile's browsers**: whether it may be removed, and its
/// environment retired for the removal — `bt_platform::may_remove_browser_profile` and
/// `bt_platform::retire_browser_profile` in the product.
pub(crate) struct PlatformAnswers<'a> {
    /// Whether no browser of the profile runs and no pane of this process is on it.
    pub(crate) may_remove: &'a dyn Fn(&BrowserProfile) -> Result<(), RemovalRefusal>,
    /// The same question, and the environment let go of when the answer is yes.
    pub(crate) retire: &'a dyn Fn(&BrowserProfile) -> Result<(), RemovalRefusal>,
}

/// **What one turn moved**: whether a record changed (to be stored), the add the file now holds —
/// its form's window, the page it was for and its id — and an add the file refused, by its form's
/// window.
#[derive(Default)]
pub(crate) struct ProfilesMoved {
    pub(crate) records_changed: bool,
    pub(crate) added: Option<(winit::window::WindowId, Option<crate::LeafId>, String)>,
    pub(crate) add_refused: Option<(winit::window::WindowId, AddProfileRefusal)>,
    /// The pages whose profile's new store the file now holds: each moves there.
    pub(crate) allocated: Vec<(winit::window::WindowId, crate::LeafId, String)>,
}

/// The state `settings.json` is known to hold for `id`, if it holds the record.
fn state_on_file(on_disk: &BrowserV1, id: &str) -> Option<BrowserProfileStateV1> {
    on_disk
        .profiles
        .iter()
        .find(|record| record.id == id)
        .map(|record| record.state)
}

/// **Every profile moved on as far as what the file holds lets it** — the one place an add's or a
/// delete's next step is taken (the rules above this module's section). `browser` is what is in
/// force, `on_disk` what `settings.json` is known to hold, `write_refused` whether the last write
/// was refused; `in_use` answers whether a page of any window of this process is on a profile, by
/// its id, and `platform` what the platform says of its browsers.
pub(crate) fn advance_browser_profiles(
    browser: &mut BrowserV1,
    on_disk: &BrowserV1,
    write_refused: bool,
    rows: &mut ProfileRows,
    folders: &ProfileFolders,
    in_use: &dyn Fn(&str) -> bool,
    platform: &PlatformAnswers<'_>,
) -> ProfilesMoved {
    let mut moved = ProfilesMoved::default();
    // The folders' answers: a folder gone takes its record with it; one left says so and waits.
    for answer in folders.take_answers() {
        rows.out.remove(&answer.id);
        match answer.outcome {
            Ok(()) => {
                let before = browser.profiles.len();
                let gone_store = browser
                    .profiles
                    .iter()
                    .find(|record| {
                        record.id == answer.id && record.state == BrowserProfileStateV1::Removing
                    })
                    .and_then(|record| record.store.clone());
                browser.profiles.retain(|record| {
                    record.id != answer.id || record.state != BrowserProfileStateV1::Removing
                });
                // **Its store retired in the same write** (Codex review of ticket 14, item 5): a
                // stale or restored record naming it is never opened again.
                if let Some(store) = gone_store {
                    browser.retire_store(store);
                }
                moved.records_changed |= browser.profiles.len() != before;
                rows.notes.remove(&answer.id);
            }
            Err(_) => {
                rows.notes.insert(answer.id, ProfileNote::FolderLeft);
            }
        }
    }
    // The add: ready once the file holds its record, taken back out when the write was refused.
    if let Some(add) = rows.add.take() {
        if state_on_file(on_disk, &add.id).is_some() {
            if let Some(record) = browser.profiles.iter_mut().find(|r| r.id == add.id) {
                moved.records_changed |= record.state != BrowserProfileStateV1::Ready;
                record.state = BrowserProfileStateV1::Ready;
                moved.added = Some((add.window, add.for_page, add.id));
            }
        } else if write_refused {
            browser.profiles.retain(|record| record.id != add.id);
            moved.records_changed = true;
            moved.add_refused = Some((add.window, AddProfileRefusal::NotWritten));
        } else {
            rows.add = Some(add);
        }
    }
    // The stores given to profiles that had none: a page moves once the file holds its
    // profile's store; a refused write takes the store back out, and the line says so.
    for allocation in std::mem::take(&mut rows.allocations) {
        let here = browser
            .profiles
            .iter()
            .find(|record| record.id == allocation.id)
            .and_then(|record| record.store.clone());
        let on_file = on_disk
            .profiles
            .iter()
            .find(|record| record.id == allocation.id)
            .and_then(|record| record.store.clone());
        match (here, on_file) {
            (Some(here), Some(on_file)) if here == on_file => {
                // A page that chose again since asks for nothing from this write (item 3).
                if rows.is_latest_choice(allocation.page, allocation.choice) {
                    moved
                        .allocated
                        .push((allocation.window, allocation.page, allocation.id));
                }
            }
            (None, _) => {}
            (Some(_), on_file) if write_refused => {
                if let Some(record) = browser
                    .profiles
                    .iter_mut()
                    .find(|record| record.id == allocation.id)
                {
                    record.store = on_file;
                    moved.records_changed = true;
                }
                rows.notes.insert(allocation.id, ProfileNote::NotWritten);
            }
            (Some(_), _) => rows.allocations.push(allocation),
        }
    }
    // A record naming a retired store is shown as one whose store could not be found, and is
    // never opened ([`named_store_of`]); `Delete` takes it out.
    for record in &browser.profiles {
        if record.state == BrowserProfileStateV1::Ready && names_a_retired_store(browser, record) {
            rows.notes
                .entry(record.id.clone())
                .or_insert(ProfileNote::FolderNotFound);
        }
    }
    // The deletes pressed: refused while a page or a browser of the profile is open, and
    // otherwise marked — from here nothing opens on it. A profile already marked, whose folder
    // was left, is begun again below. A mark made now is on its way to the file, and nothing
    // below reads a refusal of an earlier write as its.
    let mut marked = BTreeSet::new();
    for id in std::mem::take(&mut rows.deletes) {
        let Some(record) = browser.profiles.iter_mut().find(|record| record.id == id) else {
            continue;
        };
        if record.state != BrowserProfileStateV1::Ready {
            continue;
        }
        if in_use(&id) || (platform.may_remove)(&BrowserProfile::Named(id.clone())).is_err() {
            rows.notes.insert(id, ProfileNote::InUse);
            continue;
        }
        record.state = BrowserProfileStateV1::Removing;
        moved.records_changed = true;
        rows.notes.insert(id.clone(), ProfileNote::Deleting);
        marked.insert(id);
    }
    // Every record moved on from what the file holds.
    let add_id = rows.add.as_ref().map(|add| add.id.clone());
    for record in &mut browser.profiles {
        if marked.contains(&record.id) {
            continue;
        }
        let on_file = state_on_file(on_disk, &record.id);
        match record.state {
            // A reservation a start found, the file holding it: the person's add stands.
            BrowserProfileStateV1::Reserving
                if Some(&record.id) != add_id.as_ref() && on_file.is_some() =>
            {
                record.state = BrowserProfileStateV1::Ready;
                moved.records_changed = true;
            }
            BrowserProfileStateV1::Removing
                if on_file == Some(BrowserProfileStateV1::Removing)
                    && !rows.out.contains(&record.id)
                    && !matches!(
                        rows.notes.get(&record.id),
                        Some(ProfileNote::FolderLeft | ProfileNote::FolderNotFound)
                    ) =>
            {
                let profile = BrowserProfile::Named(record.id.clone());
                if in_use(&record.id) || (platform.retire)(&profile).is_err() {
                    record.state = BrowserProfileStateV1::Ready;
                    moved.records_changed = true;
                    rows.notes.insert(record.id.clone(), ProfileNote::InUse);
                    continue;
                }
                match folders.remains_of(record) {
                    Some(remains) => {
                        rows.out.insert(record.id.clone());
                        rows.notes.insert(record.id.clone(), ProfileNote::Deleting);
                        folders.begin_removal(&record.id, remains);
                    }
                    // **This launch names no folder, which is not to say none was made**
                    // (second pass, item 3): the local application-data folder can be missing
                    // from one launch's environment while `settings.json`, under the roaming
                    // one, still loads — and an earlier launch may have made the profile's
                    // folder. The record is all that remembers it: it stays, marked, and says
                    // why.
                    None => {
                        rows.notes
                            .insert(record.id.clone(), ProfileNote::FolderNotFound);
                    }
                }
            }
            BrowserProfileStateV1::Removing
                if on_file != Some(BrowserProfileStateV1::Removing) && write_refused =>
            {
                record.state = on_file.unwrap_or_default();
                moved.records_changed = true;
                rows.notes
                    .insert(record.id.clone(), ProfileNote::NotWritten);
            }
            _ => {}
        }
    }
    moved
}

/// **What one turn of the profiles' did**: whether any window shows something new, the add the
/// file now holds and an add it refused, as [`ProfilesMoved`] says them.
#[derive(Default)]
pub(crate) struct ProfilesTurned {
    pub(crate) redraw: bool,
    pub(crate) added: Option<(winit::window::WindowId, Option<crate::LeafId>, String)>,
    pub(crate) add_refused: Option<(winit::window::WindowId, AddProfileRefusal)>,
    pub(crate) allocated: Vec<(winit::window::WindowId, crate::LeafId, String)>,
}

/// **The profiles' whole turn over the application's settings**: every profile moved on from what
/// the file holds ([`advance_browser_profiles`]), and the records stored when they changed. Only
/// in the Folio that writes `settings.json`: another one changes no profile, and asks nothing of
/// the folders. Run when a folder removal answers, when `Delete` is pressed, when the storage
/// worker answers a write, and once at the start.
pub(crate) fn browser_profiles_turn(
    store: &mut crate::persist::SettingsStore,
    rows: &mut ProfileRows,
    folders: &ProfileFolders,
    in_use: &dyn Fn(&str) -> bool,
    platform: &PlatformAnswers<'_>,
) -> ProfilesTurned {
    if !store.writes_the_file() {
        return ProfilesTurned::default();
    }
    let shown = rows.shown();
    let mut settings = store.loaded().clone();
    let on_disk = store.on_disk().browser.clone();
    let moved = advance_browser_profiles(
        &mut settings.browser,
        &on_disk,
        store.write_refused(),
        rows,
        folders,
        in_use,
        platform,
    );
    if moved.records_changed {
        store.store(settings);
    }
    ProfilesTurned {
        redraw: moved.records_changed
            || moved.added.is_some()
            || moved.add_refused.is_some()
            || !moved.allocated.is_empty()
            || shown != rows.shown(),
        added: moved.added,
        add_refused: moved.add_refused,
        allocated: moved.allocated,
    }
}

/// **A remover a test answers by hand** (Codex review of T-05-BROWSER-PROFILES, P1): it removes
/// nothing itself, keeps every folder it is handed, and answers when the test says how the removal
/// went — so a test names the exact folder a delete asked for, and never this machine's own.
#[cfg(test)]
#[derive(Clone, Default)]
pub(crate) struct HeldRemovals(Arc<std::sync::Mutex<Vec<FolderAnswerer>>>);

#[cfg(test)]
impl FolderRemover for HeldRemovals {
    fn begin(&self, answerer: FolderAnswerer) {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(answerer);
    }
}

#[cfg(test)]
impl HeldRemovals {
    /// The folders asked for and not yet answered, in the order asked.
    pub(crate) fn folders(&self) -> Vec<PathBuf> {
        self.held_remains()
            .into_iter()
            .filter_map(|remains| match remains {
                ProfileRemains::Folder(folder) => Some(folder),
                ProfileRemains::Store(_) | ProfileRemains::Nothing => None,
            })
            .collect()
    }

    /// Everything asked for and not yet answered, in the order asked.
    pub(crate) fn held_remains(&self) -> Vec<ProfileRemains> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .iter()
            .map(|answerer| answerer.remains().clone())
            .collect()
    }

    /// **Every removal held, let go of unanswered** — as a worker that panicked lets go of it.
    pub(crate) fn abandon(&self) {
        drop(std::mem::take(
            &mut *self
                .0
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
        ));
    }

    /// **Every removal held, answered**: each folder removed as the worker removes it — the
    /// test's own scratch folder, which the test asserted first — and answered with that
    /// outcome, or with `refused`'s failure when it names one.
    pub(crate) fn finish(&self, refused: Option<&str>) {
        let held = std::mem::take(
            &mut *self
                .0
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
        );
        for answerer in held {
            let outcome = match (refused, answerer.remains()) {
                (Some(why), _) => Err(why.to_owned()),
                (None, ProfileRemains::Folder(folder)) => match std::fs::remove_dir_all(folder) {
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
                    other => other.map_err(|error| error.to_string()),
                },
                (None, ProfileRemains::Store(_) | ProfileRemains::Nothing) => Ok(()),
            };
            answerer.answer(outcome);
        }
    }
}

/// Seconds since 1970, for a record's times.
pub(crate) fn now_seconds() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

#[cfg(test)]
#[path = "browser_profiles_tests.rs"]
mod tests;
