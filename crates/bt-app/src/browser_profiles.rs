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
//! [`set_ask_before_acting`], [`set_social`], [`mark_used`] and [`delete_browser_profile`]. The
//! last is refused while a pane uses the profile or a browser of it still runs
//! (`bt_platform::may_remove_browser_profile`, BMI §4), and the profile's folder goes on a worker
//! only once its record is gone ([`remove_profile_folder`]).
//!
//! **Two flags the agents' doors read** ([`profile_flags`]): *Ask before acting* — an agent acts on
//! the profile's pages only through a proposal the person answers — read by the grant door (ticket
//! 22) and the browser tools (ticket 25); and *Social sites* — marking a profile so turns *Ask
//! before acting* on with it (BMI §2).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use bt_persist::{BrowserProfileV1, BrowserV1};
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

/// **The folder of the named profile `id` on this machine**: under the named root beside Folio's
/// own web folder — `None` where this machine names no web folder, or `id` is not `p<number>`.
pub(crate) fn named_folder_here(id: &str) -> Option<PathBuf> {
    crate::webhost::user_data_folder()
        .and_then(|web_folder| named_profiles_root_beside(&web_folder))
        .and_then(|root| named_folder(&root, id))
}

/// **Whether this machine opens a page on any profile but Folio's own**
/// (`first_run::Capability::BrowserProfiles`, the one rule the Settings row is filtered by too).
pub(crate) fn profiles_open_here() -> bool {
    crate::first_run::Capability::BrowserProfiles.on(bt_platform::host_platform())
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

/// **The environment a pane on `profile` asks for**, beside Folio's own web folder
/// `web_folder`.
///
/// - Folio's own: that folder, as every page before 0.5.0.
/// - Blank: a fresh id under the Blank root, with its cleanup record and **no endpoint** — a
///   person's pane, not an agent's (Q34).
/// - Named: its folder under the named root, by its id.
///
/// # Errors
///
/// A folder this machine cannot name, or a named id that is not `p<number>`.
pub(crate) fn environment_request(
    profile: &PaneProfile,
    web_folder: &Path,
) -> Result<EnvironmentRequest, String> {
    match profile {
        PaneProfile::Own => Ok(EnvironmentRequest::own(web_folder.to_path_buf())),
        PaneProfile::Blank => {
            let root = crate::webhost::blank_profiles_root_beside(web_folder)
                .ok_or_else(|| String::from("the web folder has no folder above it"))?;
            EnvironmentRequest::blank(&root, &mint_blank_id(), false)
        }
        PaneProfile::Named(id) => {
            let folder = named_profiles_root_beside(web_folder)
                .and_then(|root| named_folder(&root, id))
                .ok_or_else(|| format!("{id:?} names no browser profile's folder"))?;
            Ok(EnvironmentRequest::named(id.clone(), folder))
        }
    }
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
/// in the order the records keep them, then `New profile…`.
pub(crate) fn profile_list(browser: &BrowserV1) -> Vec<(ProfileListItem, String)> {
    use crate::i18n::Text;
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
    .chain(browser.profiles.iter().map(|record| {
        (
            ProfileListItem::Open(PaneProfile::Named(record.id.clone())),
            record.name.clone(),
        )
    }))
    .chain(std::iter::once((
        ProfileListItem::New,
        Text::BrowserProfileNew.text().to_owned(),
    )))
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
}

impl AddProfileRefusal {
    /// The sentence the form's name row says in place of its own.
    pub(crate) fn text(self) -> &'static str {
        match self {
            Self::Name(refusal) => refusal.text(),
            Self::NoNumber => crate::i18n::Text::BrowserProfileNoNumber.text(),
        }
    }
}

/// **Add a named profile** called `typed`, made at `now` (seconds since 1970), and answer its id.
/// Its folder is not made here: the engine makes it when a pane first opens on the profile.
///
/// # Errors
///
/// The name's refusal, or no number left.
pub(crate) fn add_profile(
    browser: &mut BrowserV1,
    typed: &str,
    now: u64,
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
#[allow(
    dead_code,
    reason = "T-05-GRANT-DOOR until 2027-01-31: the grant door (0.5.0 plan ticket 22) and the browser tools (ticket 25) are the readers of a profile's two flags"
)]
pub(crate) struct ProfileFlags {
    /// An agent acts on this profile's pages only through a proposal the person answers.
    pub(crate) ask_before_acting: bool,
    /// The person uses this profile for social sites.
    pub(crate) social: bool,
}

/// **The flags of the profile `id`**, or `None` for an id no record has (Folio's own and a Blank
/// have none: neither is a named profile).
#[allow(
    dead_code,
    reason = "T-05-GRANT-DOOR until 2027-01-31: the grant door (0.5.0 plan ticket 22) and the browser tools (ticket 25) are the readers of a profile's two flags"
)]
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

/// **Why a profile was not deleted.**
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum BrowserDeleteRefusal {
    /// A pane uses it, or a browser of it has not exited yet (BMI §4).
    InUse(RemovalRefusal),
    /// No record has that id.
    Unknown,
}

/// **Delete the named profile `id`**: refused while `may_remove` says a pane uses it or a browser
/// of it still runs — the platform's answer (`bt_platform::may_remove_browser_profile`) — and
/// otherwise its record is taken out and answered, for the caller to store and then to remove its
/// folder ([`remove_profile_folder`]): the record goes first, so a profile is never offered whose
/// folder is half deleted.
///
/// # Errors
///
/// The refusal, with its reason; nothing is changed.
pub(crate) fn delete_browser_profile(
    browser: &mut BrowserV1,
    id: &str,
    may_remove: impl Fn(&BrowserProfile) -> Result<(), RemovalRefusal>,
) -> Result<BrowserProfileV1, BrowserDeleteRefusal> {
    let index = browser
        .profiles
        .iter()
        .position(|record| record.id == id)
        .ok_or(BrowserDeleteRefusal::Unknown)?;
    may_remove(&BrowserProfile::Named(id.to_owned())).map_err(BrowserDeleteRefusal::InUse)?;
    Ok(browser.profiles.remove(index))
}

/// **Remove a deleted profile's folder, on a worker** (`folio-profile-folder`): a profile's cache
/// can be large, and the window thread waits on no disk. Its record is already gone; a folder that
/// cannot be removed is said once in `diagnostics.log` and left, and nothing reads it again.
pub(crate) fn remove_profile_folder(folder: PathBuf) {
    let started = bt_platform::spawn_at_priority(
        "folio-profile-folder",
        bt_platform::ThreadPriority::BelowNormal,
        move |worker| {
            if let Err(error) = remove_folder(worker, &folder) {
                crate::diagnostics::note(&format!(
                    "web: a deleted browser profile's folder was left ({}): {error}",
                    folder.display()
                ));
            }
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

/// Seconds since 1970, for a record's times.
pub(crate) fn now_seconds() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

#[cfg(test)]
#[path = "browser_profiles_tests.rs"]
mod tests;
