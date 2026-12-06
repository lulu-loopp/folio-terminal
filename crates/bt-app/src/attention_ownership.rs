//! Shared policy for per-copy agent marks. Adapters alone decode their schemas.
use crate::i18n::Text;
use crate::shell_integration::profile_marks::{self, Marks};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Decision {
    Install,
    Remove,
    /// Consent applies only to the owners shown by the preceding refusal.
    TakeOver(Vec<PathBuf>),
}

impl Decision {
    pub fn installs(&self) -> bool {
        !matches!(self, Self::Remove)
    }
}

impl From<bool> for Decision {
    fn from(install: bool) -> Self {
        if install { Self::Install } else { Self::Remove }
    }
}

/// **How long a refusal's take-over consent stands**: the next install of the same configuration
/// takes over only if it comes before this lifetime has passed since the refusal was shown.
pub(crate) const CONSENT_LIFETIME: std::time::Duration = std::time::Duration::from_secs(30);

pub(crate) struct Pending {
    config: PathBuf,
    owners: Vec<PathBuf>,
    shown: std::time::Instant,
}

impl Pending {
    /// **Whether this consent stands for a press on `config` at `now`** — the file it was given
    /// for, within [`CONSENT_LIFETIME`] (0.5.0 T-05-AGENTS-PAGE: the Agents page keeps the verb that
    /// confirms it on that folder's line).
    pub(crate) fn covers(&self, config: &Path, now: std::time::Instant) -> bool {
        self.config == config && now.saturating_duration_since(self.shown) < CONSENT_LIFETIME
    }

    /// `now` is the instant the refusal is shown; the product passes `Instant::now()`.
    pub fn new(
        config: Option<PathBuf>,
        owners: Vec<PathBuf>,
        now: std::time::Instant,
    ) -> Option<Self> {
        Some(Self {
            config: config?,
            owners,
            shown: now,
        })
    }
}

/// `now` is the instant of the decision, read against [`CONSENT_LIFETIME`]; the product passes
/// `Instant::now()`.
pub(crate) fn next_decision(
    pending: &mut Option<Pending>,
    install: bool,
    config: Option<&Path>,
    now: std::time::Instant,
) -> Decision {
    let consent = pending.take();
    if install
        && let Some(consent) = consent
        && config == Some(consent.config.as_path())
        && now.saturating_duration_since(consent.shown) < CONSENT_LIFETIME
    {
        return Decision::TakeOver(consent.owners);
    }
    install.into()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Outcome {
    Installed,
    Removed,
    Unchanged,
    TakeOverRequired(Vec<PathBuf>),
    LeftOther(Vec<PathBuf>),
    /// **A removal that went on without a second file it reads**, which it left as it was for
    /// `reason`: Folio's entry is out of the file the press was on (`removed`), or was not in it.
    /// codex's alone: a `config.toml` that could not be read does not hold a hook in `hooks.json`
    /// (0.4.10 plan row 69, review N5).
    LeftUnread {
        removed: bool,
        reason: &'static str,
    },
    Refused(&'static str),
}

/// **This copy, as every writer of an agent's file names it**: `bt_platform::running_image`'s file
/// (0.4.10 plan row 68, R7, ruled with row 67b) — on Windows the program's real file, every link on
/// the way followed, so a copy started through winget's link is named by the file the link leads
/// to; elsewhere the path it was started by (a macOS bundle is found from its own executable's
/// path). The press, the start-time repair and the rows all mean one program, and `None` only when
/// the system would not say which file this process runs.
///
/// **Where the copy stands now** (0.4.10 plan row 87, part 87c, R9 of 2026-11-20;
/// `bt_platform::running_image_now`): a macOS bundle moved while it runs is named where it was
/// moved to, so the carry pass's round at the way back from a put-away run writes the agents'
/// hooks, and the sign-in entry, for the copy that is there.
#[must_use]
pub(crate) fn this_copy() -> Option<PathBuf> {
    bt_platform::running_image_now().ok()
}

/// The single gate for writing per-copy marks; no PATH-relative fallback.
pub(crate) fn stable_executable(exe: Option<&Path>) -> Result<&Path, &'static str> {
    let exe = exe.ok_or(crate::i18n::Text::AgentHooksExeUnknown.text())?;
    // **Before the absolute-path gate**, so that the quarantine is named on every platform rather
    // than only where macOS's spelling of a path happens to satisfy `is_absolute`.
    if translocated(exe) {
        return Err(crate::i18n::Text::AgentHooksTranslocated.text());
    }
    literal_absolute_path(exe)?;
    Ok(exe)
}

/// **Whether a path stands in macOS's App Translocation quarantine.**
///
/// The `AppTranslocation` component is the fact and the leading directory was a spelling:
/// `current_exe()` on macOS hands back `_NSGetExecutablePath`'s string uncanonicalised, and `/var`
/// is a symbolic link to `/private/var`, so the same executable is reported as
/// `/private/var/folders/…/AppTranslocation/…` or `/var/folders/…/AppTranslocation/…`. A prefix
/// test passes the second one through and installs hooks naming a copy macOS deletes when the
/// quarantine is released (closure review R7).
///
/// A pure predicate over a path, so the rule is testable on machines that have no such directory.
#[must_use]
pub(crate) fn translocated(path: &Path) -> bool {
    path.components()
        .any(|component| component.as_os_str() == "AppTranslocation")
}

/// **The file names Folio has ever installed itself under**, and there are two.
///
/// `folio.exe` is the Windows executable — `bt_platform::msix::PACKAGE_EXECUTABLE`, the name the
/// package manifest and the archive both carry — and `folio` is the binary inside the macOS bundle
/// (`Contents/MacOS/folio`) and on Linux. There is no third and no legacy: the product took its
/// name on 2026-08-14 (`1a747bd7`) and the three hook installers were written on 2026-08-25, so no
/// Folio has ever written `bt-app` or `BetterTerminal` into an agent's configuration.
const OUR_FILE_NAMES: [&str; 2] = ["folio.exe", "folio"];

/// **Whether a decoded operand names a copy of Folio at all** — the first half of ownership.
///
/// The verb and the family say *a* Folio wrote this. They do not say *which program runs*, and on
/// their own they say it about anybody's hook that happens to speak the same verb: a user's own
/// `"mytool" attention claude-code:Stop` decodes as an operand naming no file, and "an operand
/// that names no file is nobody's, and nobody's is removable" then deletes it (re-review B2). So
/// the program's own file name votes, and it must be one Folio installs itself as.
///
/// A copy somebody renamed is therefore not recognised. That is the safe direction: its marks are
/// left alone rather than somebody else's being taken out.
#[must_use]
pub(crate) fn folio_operand(program: &str) -> Option<PathBuf> {
    // The operand is a literal written on this machine, so it is spelled the way this machine
    // spells a path — but `Path::file_name` reads only the host's separator, and a test fixture
    // (or a file copied between machines) may carry the other one. Both are separators here.
    let name = program.rsplit(['/', '\\']).next().unwrap_or(program);
    let ours = OUR_FILE_NAMES.iter().any(|ours| {
        if bt_platform::host_platform() == bt_platform::HostPlatform::OtherUnix {
            name == *ours
        } else {
            name.eq_ignore_ascii_case(ours)
        }
    });
    ours.then(|| PathBuf::from(program))
}

fn literal_absolute_path(path: &Path) -> Result<&str, &'static str> {
    let text = path
        .to_str()
        .ok_or(crate::i18n::Text::AgentHooksExeUnstable.text())?;
    // Claude exec form still substitutes its reserved ${...} placeholders.
    if text.contains("${") {
        return Err(crate::i18n::Text::AgentHooksPathPlaceholder.text());
    }
    if !path.is_absolute() || text.contains(['\0', '\n', '\r']) {
        return Err(crate::i18n::Text::AgentHooksExeUnstable.text());
    }
    Ok(text)
}

/// Errors are not evidence of death. Path comparison has the Explorer owner's semantics.
///
/// **An operand that does not literally name a file names no copy**, and no copy is nobody: it is
/// not another live Folio, so the mark is removable as one "naming a file that does not exist"
/// (design §6.2). 0.4.2 wrote a bare `folio.exe` whenever `current_exe()` failed, and a machine
/// carrying one could neither install nor uninstall for ever — the operand was an error rather
/// than an answer (closure review R3). The gate that keeps such an operand from being *written*
/// is [`stable_executable`], and it stays exactly where it is.
///
/// The press's and uninstall's rule ([`DeadWhen::Missing`]): a person's press and the uninstall
/// decide on this machine as it stands, and R4 is the start-time scan's.
pub(crate) fn other_live(owner: &Path, exe: &Path) -> Result<bool, &'static str> {
    other_live_by(owner, exe, &what_stands, DeadWhen::Missing)
}

/// **When an owner that is not there is gone**, by who is asking.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum DeadWhen {
    /// A press or the uninstall (design §6.2): a program that is not there is gone, and so is an
    /// operand that literally names no file — no copy is nobody.
    Missing,
    /// **The start-time scan** (0.4.10 plan row 67, R4), which writes with nobody asking: gone only
    /// when the program's volume is there. A program missing because the drive or share it lives
    /// on is not plugged in, or not reachable, has not gone: it comes back with the drive, and a
    /// repair that took its hooks would take them from a copy that is only away. So a missing
    /// owner is dead only when the volume its path leads to answers as a folder — the volume of
    /// where the path goes once every link and junction on it is followed (review N5), not of how
    /// it is spelled; a path whose way cannot be followed, any other answer about the volume, and
    /// an operand that names no file to ask about, is "unknown", which writes nothing and is said.
    MissingOnAVolumeThatIsThere,
}

/// [`other_live`] with the machine ([`Look`]) and the rule for a missing owner handed in — the
/// seam the tests press, so a dead owner, an unplugged drive and a path that cannot be asked about
/// are each a fixture rather than a state of the machine running them.
///
/// The volume a missing owner's path leads to is asked for only under the scan's rule: a press and
/// the uninstall, which decide on the machine as it stands, never walk it (re-review R2).
pub(crate) fn other_live_by(
    owner: &Path,
    exe: &Path,
    look: &(impl Look + ?Sized),
    dead_when: DeadWhen,
) -> Result<bool, &'static str> {
    let unknown = || Err(crate::i18n::Text::AgentHooksOwnerUnknown.text());
    // An old translocated operand may be dead and cleanable. Translocation
    // prohibits creating a new mark from there, not removing an obsolete mark.
    if literal_absolute_path(owner).is_err() {
        return match dead_when {
            DeadWhen::Missing => Ok(false),
            DeadWhen::MissingOnAVolumeThatIsThere => unknown(),
        };
    }
    if crate::explorer_menu::same_path(owner, exe) {
        return Ok(false);
    }
    match look.stands(owner) {
        PathStands::File => Ok(true),
        PathStands::Missing => match dead_when {
            DeadWhen::Missing => Ok(false),
            DeadWhen::MissingOnAVolumeThatIsThere => match after_its_volume(owner, look) {
                Some(PathStands::Missing) => Ok(false),
                Some(PathStands::File) => Ok(true),
                _ => unknown(),
            },
        },
        _ => unknown(),
    }
}

/// **Whether a program a mark names is gone, under the start-time scan's rule** (0.4.10 plan row
/// 67, R4; row 68b, R5): `Ok(true)` when nothing stands at it, by the system's own `NotFound`, on a
/// volume that is there; `Ok(false)` when a file stands there; "unknown" for an operand that names
/// no file to ask about, something there that is not a file, a system that will not say, and a
/// volume that is away or whose way cannot be followed — which writes nothing and is said, as
/// [`other_live_by`] answers each of them.
///
/// [`other_live_by`] asks it of an owner that is not this copy; this asks it of a program with no
/// copy to compare against — an update's rescue entrance names a program the update itself wrote,
/// and an Explorer registration's owner is compared with this copy by its caller.
pub(crate) fn gone_by(program: &Path, look: &(impl Look + ?Sized)) -> Result<bool, &'static str> {
    let unknown = Err(crate::i18n::Text::AgentHooksOwnerUnknown.text());
    if literal_absolute_path(program).is_err() {
        return unknown;
    }
    match look.stands(program) {
        PathStands::File => Ok(false),
        PathStands::Missing => match after_its_volume(program, look) {
            Some(PathStands::Missing) => Ok(true),
            Some(PathStands::File) => Ok(false),
            _ => unknown,
        },
        PathStands::Folder | PathStands::Other | PathStands::Unknown => unknown,
    }
}

/// **What stands at a missing `path` once its volume has answered** (0.4.10 plan row 68b, review
/// N2): `None` when the volume it leads to is not a folder, or its way cannot be followed; else
/// the path asked again. A drive that arrives between the first question and the volume's answer
/// makes a program that was missing a file by then, so "gone" is said only of a path that is still
/// missing after its volume was found there.
fn after_its_volume(path: &Path, look: &(impl Look + ?Sized)) -> Option<PathStands> {
    match look.volume_of(path) {
        Some(volume) if look.stands(&volume) == PathStands::Folder => Some(look.stands(path)),
        _ => None,
    }
}

/// **The machine, as the liveness rule asks it** ([`other_live_by`]): what stands at a path, and
/// the root of the volume a path that is not there leads to — the second asked only under the
/// start-time scan's rule (re-review R2, 2026-11-05).
///
/// Every `Fn(&Path) -> PathStands` is one, with this machine's own volume walk
/// ([`volume_of_a_missing_path`]): [`what_stands`] is the product's, and a test's closure decides
/// what stands while the walk stays the machine's. A test that decides the volume as well writes a
/// type of its own.
pub(crate) trait Look {
    /// What stands at `path`.
    fn stands(&self, path: &Path) -> PathStands;

    /// The root of the volume `missing`, a path that is not there, leads to; `None` when its way
    /// cannot be followed.
    fn volume_of(&self, missing: &Path) -> Option<PathBuf> {
        volume_of_a_missing_path(missing)
    }
}

impl<F: Fn(&Path) -> PathStands + ?Sized> Look for F {
    fn stands(&self, path: &Path) -> PathStands {
        self(path)
    }
}

/// **What stands at a path**, as the liveness rule asks it ([`other_live_by`]).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum PathStands {
    /// A file: for an owner, a living copy.
    File,
    /// A folder: for a volume's root, a volume that is there.
    Folder,
    /// Something that is neither.
    Other,
    /// Nothing, by the system's own `NotFound`. Where the path leads is [`Look::volume_of`]'s, and
    /// asked only by the scan's rule.
    Missing,
    /// The system would not say: a permission, a device that is not ready, a share that does not
    /// answer. **Not evidence of anything.**
    Unknown,
}

/// [`PathStands`] on this machine.
#[must_use]
pub(crate) fn what_stands(path: &Path) -> PathStands {
    match std::fs::metadata(path) {
        Ok(meta) if meta.is_file() => PathStands::File,
        Ok(meta) if meta.is_dir() => PathStands::Folder,
        Ok(_) => PathStands::Other,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => PathStands::Missing,
        Err(_) => PathStands::Unknown,
    }
}

/// **The root of the volume a path that is not there leads to** (0.4.10 plan row 67b, review N5),
/// every link and junction on its way followed — `None` when the way cannot be followed.
///
/// A path's spelling does not say which volume it is on: `C:\Tools\Folio\folio.exe`, where
/// `C:\Tools` is a junction to `E:\Tools`, lives on `E:`, and with `E:` unplugged the program is
/// away, not gone. So the deepest part of the path that is there — the link itself, where the link
/// is what stands — is resolved to its final target, the parts that are not there are put back
/// after it, and the volume is read off that ([`volume_root_of`]). A part the system will not say
/// about, a link whose target is not there, and a path with no part that is there are all a way
/// that cannot be followed.
///
/// The resolving is the hand-off doors' own ([`bt_platform::handoff::resolved_for_a_door`]:
/// `fs::canonicalize`, `None` where it fails, without the verbatim prefix it writes on Windows),
/// so a drive's or a share's root is read as the path names it.
#[must_use]
pub(crate) fn volume_of_a_missing_path(path: &Path) -> Option<PathBuf> {
    let mut missing = Vec::new();
    let mut there = path;
    loop {
        match std::fs::symlink_metadata(there) {
            Ok(_) => break,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                missing.push(there.file_name()?);
                there = there.parent()?;
            }
            Err(_) => return None,
        }
    }
    let mut leads_to = bt_platform::handoff::resolved_for_a_door(there)?;
    leads_to.extend(missing.iter().rev());
    volume_root_of(&leads_to)
}

/// **The root of the volume a path lives on**: the drive's root or the UNC share's on Windows
/// (`D:\`, `\\server\share\`), `/Volumes/<name>` for a volume macOS mounts there, and `/`
/// for anything else under the root. `None` for a path that names no root at all.
///
/// Read off the path's own components and never off the machine, so the rule is the same whether
/// the volume is there or not — which is the question [`other_live_by`] then asks of it.
#[must_use]
pub(crate) fn volume_root_of(path: &Path) -> Option<PathBuf> {
    use std::path::Component;
    let mut parts = path.components();
    match parts.next()? {
        Component::Prefix(prefix) => {
            let mut root = PathBuf::from(prefix.as_os_str());
            if parts.next() != Some(Component::RootDir) {
                return None;
            }
            root.push(Component::RootDir);
            Some(root)
        }
        Component::RootDir => match (parts.next(), parts.next()) {
            // macOS's volumes are case-insensitive by default: `/volumes/Stick` is the same mount.
            (Some(Component::Normal(volumes)), Some(Component::Normal(name)))
                if volumes.eq_ignore_ascii_case("Volumes") =>
            {
                Some(Path::new("/").join(volumes).join(name))
            }
            _ => Some(PathBuf::from("/")),
        },
        _ => None,
    }
}

/// **Whether an entry this build could not decode names a copy of Folio** — the line between "an
/// entry that looks like Folio's" (said, and left exactly where it is) and somebody else's.
///
/// `command` is the entry's program, or for the old string form the whole line, whose program is
/// what stands before ` attention <family>:`. Only the program's own file name votes, as it does
/// for an entry that decodes ([`folio_operand`]): a person's `mytool attention claude-code:Stop`
/// is theirs, not an unreadable one of ours.
#[must_use]
pub(crate) fn folio_like_command(command: &str, family: &str) -> bool {
    let program = command
        .rsplit_once(&format!(" attention {family}:"))
        .map_or(command, |(program, _)| program);
    folio_operand(program.trim_matches(|c| matches!(c, '"' | '\'' | '&' | ' '))).is_some()
}

/// **What one family's configuration holds, as the start-time scan classifies it** (0.4.10 plan
/// row 67b). Read without writing; the step repairs exactly two of these ([`Self::wants_repair`]).
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum HooksFound {
    /// No Folio entry at all, or no file.
    Nothing,
    /// This copy's, in today's form.
    Current,
    /// This copy's, in today's form, with entries of this copy's that no install put where they
    /// stand — under the events carried (ruling N1, 2026-11-05): a copy of one of Folio's entries
    /// the person put under another event, or a second one. Ownership is by content and never by
    /// position, so they are left where they are, and said.
    Placed(Vec<String>),
    /// This copy's, in an older form — or missing the event resume is carried on (R3).
    Drifted,
    /// Folio's entries whose programs are gone, on volumes that are there (R4); this copy's own
    /// may stand beside them. The gone programs.
    Dead(Vec<PathBuf>),
    /// A living other copy's (R5): its programs.
    OtherCopy(Vec<PathBuf>),
    /// An owner this machine would not say about, or one on a volume that is not there.
    OwnerUnknown,
    /// A file this build cannot read as the agent's own format. **Never written.**
    Unreadable,
    /// An entry that names a copy of Folio in a shape this build cannot classify. Left exactly
    /// where it is, and no repair writes beside it.
    Unclassified,
    /// A file this build will not edit at all — a link out of the agent's folder, one with hard
    /// links, a read-only one: the switch beside it is inert, and the row says this sentence.
    Refused(&'static str),
    /// A file whose Folio part this build will not write, for the sentence carried — somebody
    /// else's program on Codex's one `notify` key, a hook file of somebody else's under Folio's
    /// name, a key named twice. The switch stays pressable, and its press says why. Carried as what
    /// the sentence is made of, so the row says it in the language in force (review N7).
    Declined(RowSentence),
}

/// **The sentence a declined row says** ([`HooksFound::Declined`]), kept as what it is made of and
/// put into words when the row is drawn, in the language in force (review N7) — codex's two that
/// name a version, a program or a file among them (0.4.10 plan row 69c).
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum RowSentence {
    /// A sentence of the table.
    Fixed(Text),
    /// The writer's refusal of a file it will not edit (a link out of the agent's folder, one with
    /// hard links, a read-only one) — already a sentence, as [`HooksFound::Refused`] carries one.
    Said(&'static str),
    /// Somebody else's program on codex's one `notify` key, on a codex below 0.148 (R12): the
    /// version, and the program's own file name.
    CodexNotifyHeld { version: String, program: String },
    /// Codex's hooks switched off in the `config.toml` at this path (the 69c review's C6).
    CodexHooksOff(PathBuf),
}

impl RowSentence {
    /// The sentence, in the language in force.
    #[must_use]
    pub(crate) fn text(&self) -> &'static str {
        match self {
            Self::Fixed(text) => text.text(),
            Self::Said(sentence) => sentence,
            Self::CodexNotifyHeld { version, program } => {
                crate::i18n::codex_notify_held_old_version(version, program)
            }
            Self::CodexHooksOff(path) => crate::i18n::codex_hooks_off(&path.display().to_string()),
        }
    }
}

impl From<Text> for RowSentence {
    fn from(text: Text) -> Self {
        Self::Fixed(text)
    }
}

impl HooksFound {
    /// The two states an unattended repair writes (R1): a dead owner, and this copy's own old shape.
    #[must_use]
    pub(crate) fn wants_repair(&self) -> bool {
        matches!(self, Self::Dead(_) | Self::Drifted)
    }

    /// Whether the hooks there are this copy's in today's form — what the switch shows, and what
    /// the resume row counts. **An old shape is not** (review N4): `Drifted` is published only
    /// when its repair did not happen, and hooks in an old shape are hooks resume cannot count on
    /// (C1's `Stop` carries no payload), so the switch reads Off, the row says why the repair did
    /// not happen, and a press writes today's.
    #[must_use]
    pub(crate) fn is_this_copys(&self) -> bool {
        matches!(self, Self::Current | Self::Placed(_))
    }

    /// The word the diagnostics line names the state by.
    #[must_use]
    pub(crate) fn diagnostic_word(&self) -> &'static str {
        match self {
            Self::Nothing => "none",
            Self::Current => "current",
            Self::Placed(_) => "current-placed",
            Self::Drifted => "drift",
            Self::Dead(_) => "dead",
            Self::OtherCopy(_) => "other-copy",
            Self::OwnerUnknown => "owner-unknown",
            Self::Unreadable => "unreadable",
            Self::Unclassified => "unclassified",
            Self::Refused(_) => "refused",
            Self::Declined(_) => "declined",
        }
    }
}

/// **The ownership half of a scan**, shared by the three families: the owners one file's Folio
/// entries name, read against this copy and the machine.
///
/// No owner is [`HooksFound::Nothing`]; any owner the machine will not say about is unknown, and
/// any living other copy is that copy's, before anything is called dead; owners that are all gone
/// (this copy's own beside them or not) are dead; this copy's alone are in the family's `form` —
/// its own answer to "is every entry in today's form", asked only then.
pub(crate) fn classify_owners(
    owners: &[PathBuf],
    exe: &Path,
    look: &dyn Look,
    form: impl FnOnce() -> Form,
) -> HooksFound {
    if owners.is_empty() {
        return HooksFound::Nothing;
    }
    let mut living = Vec::new();
    let mut dead = Vec::new();
    for owner in owners {
        match other_live_by(owner, exe, look, DeadWhen::MissingOnAVolumeThatIsThere) {
            Err(_) => return HooksFound::OwnerUnknown,
            Ok(true) if !living.contains(owner) => living.push(owner.clone()),
            Ok(false) if !crate::explorer_menu::same_path(owner, exe) && !dead.contains(owner) => {
                dead.push(owner.clone());
            }
            Ok(_) => {}
        }
    }
    if !living.is_empty() {
        HooksFound::OtherCopy(living)
    } else if !dead.is_empty() {
        HooksFound::Dead(dead)
    } else {
        match form() {
            Form::Today => HooksFound::Current,
            Form::Placed(events) => HooksFound::Placed(events),
            Form::Old => HooksFound::Drifted,
        }
    }
}

/// **This copy's entries, as the family reads their form** (R3 and ruling N1, 2026-11-05).
///
/// Drift is only the ruled shapes — an old string or shell form, wrong arguments, a spelling of
/// the program that is not this copy's, a missing `Stop` — because a repair rewrites what drift
/// names, and a person's edit of Folio's own entry is theirs: an `async` they set, a `timeoutSec`
/// or `matcher` on Copilot's entry, an entry they moved into a group of their own (ownership is by
/// content, never by position), a copy of one under another event.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Form {
    /// Every entry an install claims is in today's form, and none is left over.
    Today,
    /// As `Today`, with entries of this copy's no install claims: the events they stand under.
    Placed(Vec<String>),
    /// An entry an install claims is in a ruled old shape, or resume's event has no entry.
    Old,
}

pub(crate) fn check(
    owners: &[PathBuf],
    exe: &Path,
    decision: &Decision,
) -> Result<Vec<PathBuf>, Outcome> {
    stable_executable(Some(exe)).map_err(Outcome::Refused)?;
    let mut others = Vec::new();
    for owner in owners {
        if other_live(owner, exe).map_err(Outcome::Refused)? && !others.contains(owner) {
            others.push(owner.clone());
        }
    }
    if decision.installs() && !others.is_empty() {
        let granted = matches!(decision, Decision::TakeOver(consent) if consent == &others);
        if !granted {
            return Err(Outcome::TakeOverRequired(others));
        }
    }
    Ok(others)
}

/// **The characters PowerShell reads as a single quote**: the ASCII one and the four typographic
/// ones its tokenizer takes in its place (U+2018 to U+201B). Any of them ends a single-quoted
/// literal, so a path holding one has to double it, whichever it is.
const POWERSHELL_QUOTES: [char; 5] = ['\'', '\u{2018}', '\u{2019}', '\u{201a}', '\u{201b}'];

/// **`text` as one PowerShell single-quoted literal**: inside one nothing is special — not `$`,
/// not a backtick, not `%` or `&` — but a quote, and each quote of the text's own, any of the five
/// ([`POWERSHELL_QUOTES`]), is written twice.
#[must_use]
pub(crate) fn powershell_quoted(text: &str) -> String {
    let mut quoted = String::with_capacity(text.len() + 2);
    quoted.push('\'');
    for c in text.chars() {
        if POWERSHELL_QUOTES.contains(&c) {
            quoted.push(c);
        }
        quoted.push(c);
    }
    quoted.push('\'');
    quoted
}

/// **What PowerShell reads a single-quoted literal as**, or `None` when `literal` is not one whole
/// literal: it opens on a quote, a quote followed by a quote is the second one, and the first
/// quote with none after it closes the literal and has to be its last character.
fn powershell_literal(literal: &str) -> Option<String> {
    let mut chars = literal.chars();
    if !POWERSHELL_QUOTES.contains(&chars.next()?) {
        return None;
    }
    let mut decoded = String::new();
    while let Some(c) = chars.next() {
        if !POWERSHELL_QUOTES.contains(&c) {
            decoded.push(c);
            continue;
        }
        match chars.clone().next() {
            Some(next) if POWERSHELL_QUOTES.contains(&next) => {
                decoded.push(next);
                chars.next();
            }
            _ => return chars.next().is_none().then_some(decoded),
        }
    }
    None
}

/// Strictly decode the literal operand of Folio's old templates, never a shell program.
pub(crate) fn legacy_path(line: &str, family: &str) -> Result<Option<PathBuf>, &'static str> {
    let marker = format!(" attention {family}:");
    let Some((quoted, tail)) = line.rsplit_once(&marker) else {
        return Ok(None);
    };
    let event = tail.strip_suffix(" --json -").unwrap_or(tail);
    if event.is_empty()
        || !event
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
    {
        return Err(crate::i18n::Text::AgentHooksSchemaUnknown.text());
    }
    let path = if let Some(literal) = quoted.strip_prefix("& ") {
        // Read as PowerShell reads it, and only in the one spelling Folio writes.
        match powershell_literal(literal) {
            Some(decoded) if powershell_quoted(&decoded) == literal => decoded,
            _ => return Err(crate::i18n::Text::AgentHooksSchemaUnknown.text()),
        }
    } else if let Some(inner) = quoted.strip_prefix('\'').and_then(|s| s.strip_suffix('\'')) {
        let decoded = inner.replace("'\\''", "'");
        if format!("'{}'", decoded.replace('\'', "'\\''")) != quoted {
            return Err(crate::i18n::Text::AgentHooksSchemaUnknown.text());
        }
        decoded
    } else if let Some(inner) = quoted.strip_prefix('"').and_then(|s| s.strip_suffix('"')) {
        if inner.contains('"') {
            return Err(crate::i18n::Text::AgentHooksSchemaUnknown.text());
        }
        inner.to_owned()
    } else {
        return Err(crate::i18n::Text::AgentHooksSchemaUnknown.text());
    };
    // The verb identified the family; the name identifies the program. See [`folio_operand`].
    Ok(folio_operand(&path))
}

pub(crate) fn direct_path(
    program: &str,
    args: &serde_json::Value,
    family: &str,
) -> Result<Option<PathBuf>, &'static str> {
    let Some(args) = args.as_array() else {
        return Err(crate::i18n::Text::AgentHooksSchemaUnknown.text());
    };
    let words: Option<Vec<_>> = args.iter().map(serde_json::Value::as_str).collect();
    let words = words.ok_or(crate::i18n::Text::AgentHooksSchemaUnknown.text())?;
    if words.first() != Some(&"attention")
        || !words
            .get(1)
            .is_some_and(|s| s.starts_with(&format!("{family}:")))
    {
        return Ok(None);
    }
    // **Before the shape is judged**, because an unrecognised shape is a complaint about one of
    // Folio's own entries: somebody else's program running this verb is simply not ours, and a
    // refusal about their argument list would be this build reviewing their hook.
    let Some(owner) = folio_operand(program) else {
        return Ok(None);
    };
    if !matches!(words.len(), 2 | 4) || (words.len() == 4 && words[2..] != ["--json", "-"]) {
        return Err(crate::i18n::Text::AgentHooksSchemaUnknown.text());
    }
    Ok(Some(owner))
}

/// Intent precedes the foreign-file write. The lock is held through that write.
pub(crate) fn record(
    data: &Path,
    root: &Path,
    family: &str,
) -> Result<profile_marks::MarksLock, &'static str> {
    if !root.is_absolute() {
        return Err(crate::i18n::Text::AgentHooksRootUnstable.text());
    }
    // A Settings row or a first-run row, both of them Folio's own: it waits its
    // turn behind another of our writers and reports only a wait that ran out.
    let lock = profile_marks::lock(data, profile_marks::Asker::InApp)
        .map_err(|_| crate::i18n::Text::AgentHooksRecordFailed.text())?;
    let mut marks =
        Marks::read(data).map_err(|_| crate::i18n::Text::AgentHooksRecordFailed.text())?;
    let roots = match family {
        "claude" => &mut marks.agent_config_roots.claude,
        "codex" => &mut marks.agent_config_roots.codex,
        "copilot" => &mut marks.agent_config_roots.copilot,
        _ => unreachable!("adapter family"),
    };
    if !roots
        .iter()
        .any(|p| crate::explorer_menu::same_path(p, root))
    {
        roots.push(root.to_path_buf());
        marks
            .write(data)
            .map_err(|_| crate::i18n::Text::AgentHooksRecordFailed.text())?;
    }
    Ok(lock)
}

#[cfg(test)]
mod tests {
    use super::*;
    use bt_source::{Index, ItemQuery, Needle, Pattern, Search, View};
    use std::fs;

    /// RED (0.4.10 plan row 87, part 87c; the judgement's point 2, R9 of 2026-11-20) — **the
    /// carry pass names the copy where it stands now**: every writer of an agent's file asks
    /// `this_copy` at its round, and `this_copy` asks `bt_platform::running_image_now`, never the
    /// start's kept answer, so a macOS bundle moved while it runs is written where it went (the
    /// move itself is `bt-platform`'s macOS test `the_image_path_follows_a_rename`). On this host
    /// it names this test executable.
    ///
    /// PLANT 87c-P60: answer `bt_platform::running_image()`'s path from `this_copy` — the hooks
    /// round names the path the bundle had at the start.
    #[test]
    fn the_hooks_round_names_the_copy_where_it_stands_now() {
        let body = crate::test_support::squeezed(crate::test_support::item_body(
            &ItemQuery::function("this_copy").in_module("crate::attention_ownership"),
        ));
        assert!(
            body.contains("bt_platform::running_image_now()") && !body.contains("running_image()"),
            "{body}"
        );
        let exe = std::env::current_exe().expect("this test executable");
        assert_eq!(
            this_copy().as_deref().and_then(Path::file_name),
            exe.file_name(),
            "the copy named is this executable"
        );
    }

    /// A drive that arrives while it is being asked about: its program reads missing until the
    /// volume has been asked for, and a file after (review N2).
    struct ArrivingDrive {
        volume_asked: std::cell::Cell<bool>,
    }

    impl Look for ArrivingDrive {
        fn stands(&self, path: &Path) -> PathStands {
            if path == Path::new(ARRIVING_ROOT) {
                PathStands::Folder
            } else if self.volume_asked.get() {
                PathStands::File
            } else {
                PathStands::Missing
            }
        }

        fn volume_of(&self, _: &Path) -> Option<PathBuf> {
            self.volume_asked.set(true);
            Some(PathBuf::from(ARRIVING_ROOT))
        }
    }

    /// The arriving drive's root, as its volume walk answers it.
    const ARRIVING_ROOT: &str = if cfg!(windows) {
        r"E:\"
    } else {
        "/Volumes/Arriving"
    };

    /// RED (0.4.10 plan row 68b, review N2) — **a program that arrives with its volume is not
    /// gone**: a path that read missing and is a file once its volume has answered is live under
    /// both rules that walk the volume — the start's scan and the carry pass's members.
    ///
    /// MUTATION: answer "gone" from the volume alone, without asking the path again
    /// (`plant-68b-gone-before-the-drive-arrived.py`), and both are dead.
    #[test]
    fn a_program_that_arrives_with_its_volume_is_not_gone() {
        let program = Path::new(ARRIVING_ROOT).join("Folio").join("folio.exe");
        let drive = ArrivingDrive {
            volume_asked: std::cell::Cell::new(false),
        };
        assert_eq!(
            gone_by(&program, &drive),
            Ok(false),
            "the carry pass's rule"
        );
        let drive = ArrivingDrive {
            volume_asked: std::cell::Cell::new(false),
        };
        let this = Path::new(ARRIVING_ROOT).join("Other").join("folio.exe");
        assert_eq!(
            other_live_by(
                &program,
                &this,
                &drive,
                DeadWhen::MissingOnAVolumeThatIsThere
            ),
            Ok(true),
            "the scan's rule: another copy that is there is live"
        );
    }

    type Apply = fn(&Path, Decision, &Path, &Path) -> Outcome;
    fn adapters() -> [(&'static str, &'static str, Apply); 3] {
        [
            ("claude", "settings.json", crate::attention_hooks::apply_at),
            ("codex", "hooks.json", crate::attention_codex::apply_at),
            (
                "copilot",
                "hooks/folio.json",
                crate::attention_copilot::apply_at,
            ),
        ]
    }

    /// A fresh folder of this test's own under the build directory, named by `bt_testpath` and
    /// removed when the test lets go of it: two tests that pass one name (`stranger-claude` was
    /// two) get two folders, nothing an earlier run left there is an input to this one, and no
    /// run leaves its folders behind.
    fn root(name: &str) -> crate::test_support::ScratchFolder {
        crate::test_support::ScratchFolder::create(
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../target/tb-tests")
                .join(bt_testpath::unique_name(name)),
        )
    }

    /// A copy of Folio at `<root>/<folder>/folio.exe`.
    ///
    /// **The file name is not decoration.** An operand is Folio's only if its own name is one
    /// Folio installs itself under (re-review B2), which is exactly how two real copies differ:
    /// the same program, in two folders. Every odd character these fixtures exist for therefore
    /// lives in the folder, where a real installation's would.
    fn copy_at(root: &Path, folder: &str) -> PathBuf {
        let exe = root.join(folder).join("folio.exe");
        fs::create_dir_all(exe.parent().unwrap()).unwrap();
        fs::write(&exe, folder.as_bytes()).unwrap();
        exe
    }

    #[test]
    fn attention_takeover_cleanup_dead_moved_owner_and_recorded_roots() {
        for (family, file, apply) in adapters() {
            let root = root(&format!("lifecycle-{family}"));
            let a = copy_at(&root, "A space $ ` ' 中文");
            let b = copy_at(&root, "B");
            let config = root.join("config");
            let path = config.join(file);
            let data = root.join("data");
            let _ = fs::remove_file(&path);
            assert_eq!(
                apply(&path, Decision::Install, &a, &data),
                Outcome::Installed
            );
            let before = fs::read(&path).unwrap();
            assert_eq!(
                apply(&path, Decision::Install, &a, &data),
                Outcome::Unchanged
            );
            assert_eq!(fs::read(&path).unwrap(), before);
            assert_eq!(
                apply(&path, Decision::Install, &b, &data),
                Outcome::TakeOverRequired(vec![a.clone()])
            );
            assert_eq!(fs::read(&path).unwrap(), before);
            assert_eq!(
                apply(&path, Decision::TakeOver(vec![a.clone()]), &b, &data),
                Outcome::Installed
            );
            let from_b = fs::read(&path).unwrap();
            assert_eq!(
                apply(&path, Decision::Remove, &a, &data),
                Outcome::LeftOther(vec![b.clone()])
            );
            assert_eq!(fs::read(&path).unwrap(), from_b);
            // A moved executable leaves a dead old operand. The new copy can replace it.
            let moved = root.join("B moved").join("folio.exe");
            fs::create_dir_all(moved.parent().unwrap()).unwrap();
            let _ = fs::remove_file(&moved);
            fs::rename(&b, &moved).unwrap();
            assert_eq!(
                apply(&path, Decision::Install, &moved, &data),
                Outcome::Installed
            );
            fs::remove_file(&moved).unwrap();
            assert_eq!(apply(&path, Decision::Remove, &a, &data), Outcome::Removed);
            assert_eq!(
                apply(&path, Decision::Remove, &a, &data),
                Outcome::Unchanged
            );
            let second = root.join("different-config").join(file);
            let _ = fs::remove_file(&second);
            assert_eq!(
                apply(&second, Decision::Install, &a, &data),
                Outcome::Installed
            );
            let marks = Marks::read(&data).unwrap();
            let roots = match family {
                "claude" => marks.agent_config_roots.claude,
                "codex" => marks.agent_config_roots.codex,
                _ => marks.agent_config_roots.copilot,
            };
            assert!(roots.contains(&config));
            assert!(roots.contains(&root.join("different-config")));
        }
    }

    #[test]
    fn attention_untrusted_executable_and_bad_record_refuse_without_config_changes() {
        assert!(stable_executable(None).is_err());
        for (family, file, apply) in adapters() {
            let root = root(&format!("refusal-{family}"));
            let exe = root.join("folio.exe");
            let path = root.join("config").join(file);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            let data = root.join("data");
            fs::create_dir_all(&data).unwrap();
            let original = if family == "copilot" { "" } else { "{}\n" };
            fs::write(&path, original).unwrap();
            let placeholder = root.join("${CLAUDE_PROJECT_DIR}/folio.exe");
            for bad in [
                Path::new("folio.exe"),
                placeholder.as_path(),
                Path::new(
                    "/private/var/folders/a/b/AppTranslocation/c/Folio.app/Contents/MacOS/folio",
                ),
            ] {
                assert!(matches!(
                    apply(&path, Decision::Install, bad, &data),
                    Outcome::Refused(_)
                ));
                assert_eq!(fs::read_to_string(&path).unwrap(), original);
            }
            fs::write(data.join(profile_marks::RECORD_FILE), b"{\"version\":999}").unwrap();
            assert!(matches!(
                apply(&path, Decision::Install, &exe, &data),
                Outcome::Refused(_)
            ));
            assert_eq!(fs::read_to_string(&path).unwrap(), original);
        }
    }

    #[test]
    fn attention_malformed_future_schema_and_readonly_are_byte_identical() {
        for (family, file, apply) in adapters() {
            let root = root(&format!("bad-config-{family}"));
            let exe = root.join("folio.exe");
            let path = root.join("config").join(file);
            let data = root.join("data");
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            let future = match family {
                "claude" | "codex" => "{\"hooks\":{\"Stop\":{\"future\":true}}}",
                _ => "{\"version\":999,\"hooks\":{}}",
            };
            for text in ["{broken", future] {
                fs::write(&path, text).unwrap();
                for decision in [Decision::Install, Decision::Remove] {
                    assert!(
                        matches!(apply(&path, decision, &exe, &data), Outcome::Refused(_)),
                        "{family}: {text}"
                    );
                    assert_eq!(fs::read_to_string(&path).unwrap(), text);
                }
            }
            fs::remove_file(&path).unwrap();
            assert_eq!(
                apply(&path, Decision::Install, &exe, &data),
                Outcome::Installed
            );
            let bytes = fs::read(&path).unwrap();
            let original_permissions = fs::metadata(&path).unwrap().permissions();
            let mut readonly = original_permissions.clone();
            readonly.set_readonly(true);
            fs::set_permissions(&path, readonly).unwrap();
            for decision in [Decision::Install, Decision::Remove] {
                assert!(matches!(
                    apply(&path, decision, &exe, &data),
                    Outcome::Refused(_)
                ));
                assert_eq!(fs::read(&path).unwrap(), bytes);
            }
            fs::set_permissions(&path, original_permissions).unwrap();
        }
    }

    #[test]
    fn attention_takeover_consent_is_specific_and_expires() {
        let root = root("consent");
        let owner = copy_at(&root, "a");
        let here = root.join("b").join("folio.exe");
        let owners = vec![owner.clone()];
        assert_eq!(
            check(&owners, &here, &Decision::TakeOver(vec![])),
            Err(Outcome::TakeOverRequired(owners.clone()))
        );
        // The refusal is shown at `shown` and every decision is counted from it, so the
        // consent's age is the test's own count and never the real time between two steps.
        let shown = std::time::Instant::now();
        let consent = || Pending::new(Some(root.to_path_buf()), owners.clone(), shown);
        let mut pending = consent();
        assert_eq!(
            next_decision(&mut pending, true, Some(&root), shown),
            Decision::TakeOver(owners.clone())
        );
        assert_eq!(
            next_decision(&mut pending, true, Some(&root), shown),
            Decision::Install,
            "a consent is spent by the decision it grants"
        );
        pending = consent();
        assert_eq!(
            next_decision(&mut pending, true, Some(&owner), shown),
            Decision::Install,
            "a consent applies only to the configuration it was shown for"
        );
        let just_inside = CONSENT_LIFETIME - std::time::Duration::from_millis(1);
        pending = consent();
        assert_eq!(
            next_decision(&mut pending, true, Some(&root), shown + just_inside),
            Decision::TakeOver(owners.clone()),
            "a consent stands until its lifetime ends"
        );
        for late in [
            CONSENT_LIFETIME,
            CONSENT_LIFETIME + std::time::Duration::from_secs(1),
        ] {
            pending = consent();
            assert_eq!(
                next_decision(&mut pending, true, Some(&root), shown + late),
                Decision::Install,
                "a consent {late:?} old has expired"
            );
        }
    }

    #[test]
    fn attention_legacy_migration_keeps_user_rows_and_literal_paths() {
        for family in ["claude", "copilot"] {
            let root = root(&format!("legacy-{family}"));
            let exe = copy_at(&root, "space $ ` ' 中文");
            let other = copy_at(&root, "other");
            let path = root.join(if family == "claude" {
                "settings.json"
            } else {
                "hooks/folio.json"
            });
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            let data = root.join("data");
            let apply = if family == "claude" {
                crate::attention_hooks::apply_at
            } else {
                crate::attention_copilot::apply_at
            };
            for shell in ["windows", "unix"] {
                let literal = exe.to_str().unwrap();
                let command = match (family, shell) {
                    ("claude", "windows") => {
                        format!("\"{literal}\" attention claude-code:Stop --json -")
                    }
                    ("claude", _) => format!(
                        "'{}' attention claude-code:Stop --json -",
                        literal.replace('\'', "'\\''")
                    ),
                    (_, "windows") => format!(
                        "& '{}' attention copilot:agentStop",
                        literal.replace('\'', "''")
                    ),
                    _ => format!(
                        "'{}' attention copilot:agentStop",
                        literal.replace('\'', "'\\''")
                    ),
                };
                let value = if family == "claude" {
                    serde_json::json!({"hooks":{"Stop":[{"hooks":[
                        {"type":"command","command":command,"async":true},
                        {"type":"command","command":"echo user-hook"}
                    ]}]},"model":"user-choice"})
                } else {
                    let column = if shell == "windows" {
                        "powershell"
                    } else {
                        "bash"
                    };
                    serde_json::json!({"version":1,"hooks":{"agentStop":[{"type":"command",column:command,"timeoutSec":5}]}})
                };
                let bytes = serde_json::to_vec(&value).unwrap();
                fs::write(&path, &bytes).unwrap();
                assert_eq!(
                    apply(&path, Decision::Install, &other, &data),
                    Outcome::TakeOverRequired(vec![exe.clone()])
                );
                assert_eq!(fs::read(&path).unwrap(), bytes);
                assert_eq!(
                    apply(&path, Decision::Install, &exe, &data),
                    Outcome::Installed
                );
                let written: serde_json::Value =
                    serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
                let entry = if family == "claude" {
                    assert_eq!(written["model"], "user-choice");
                    // **The old entry is replaced where it stood** (0.4.10 plan row 67a): still
                    // first in its group, the person's own hook still beside it, and no second
                    // group appended for it.
                    assert_eq!(written["hooks"]["Stop"].as_array().map(Vec::len), Some(1));
                    assert_eq!(
                        written["hooks"]["Stop"][0]["hooks"][1]["command"],
                        "echo user-hook"
                    );
                    assert_eq!(written["hooks"]["Stop"][0]["hooks"][0]["async"], true);
                    &written["hooks"]["Stop"][0]["hooks"][0]
                } else {
                    &written["hooks"]["agentStop"][0]
                };
                assert_eq!(
                    entry[if family == "claude" {
                        "command"
                    } else {
                        "exec"
                    }],
                    literal
                );
                assert!(entry["args"].is_array());
                assert!(entry.get("powershell").is_none());
                assert!(entry.get("bash").is_none());
            }
        }
    }

    /// **A `notify` program of the person's own is never Folio's to take over**, and since 0.4.10
    /// (plan row 69) it no longer keeps Folio out either: the hook goes into `hooks.json` beside it,
    /// and the line is the bytes it was, under a take-over press as under any other.
    #[test]
    fn attention_codex_takeover_never_replaces_a_user_notifier() {
        let root = root("user-notifier");
        let exe = root.join("folio.exe");
        let config = root.join("config.toml");
        let original = "# keep this\nnotify = ['my-notifier', '--user-option']\n";
        fs::write(&config, original).unwrap();
        assert_eq!(
            crate::attention_codex::apply_at(
                &root.join("hooks.json"),
                Decision::TakeOver(vec![]),
                &exe,
                &root.join("data")
            ),
            Outcome::Installed
        );
        assert_eq!(fs::read_to_string(config).unwrap(), original);
        assert!(
            fs::read_to_string(root.join("hooks.json"))
                .unwrap()
                .contains("attention codex:stop")
        );
    }

    #[test]
    fn attention_cleanup_preserves_live_other_entries_in_a_mixed_file() {
        for family in ["claude", "copilot"] {
            let root = root(&format!("mixed-{family}"));
            let a = copy_at(&root, "a");
            let b = copy_at(&root, "b");
            let path = root.join("mixed.json");
            let entry = |exe: &Path| {
                if family == "claude" {
                    serde_json::json!({"type":"command","command":exe,"args":["attention","claude-code:Stop"],"async":true})
                } else {
                    serde_json::json!({"type":"command","exec":exe,"args":["attention","copilot:agentStop"]})
                }
            };
            let original = if family == "claude" {
                serde_json::json!({"hooks":{"Stop":[{"hooks":[entry(&a),entry(&b)]}]}})
            } else {
                serde_json::json!({"version":1,"hooks":{"agentStop":[entry(&a),entry(&b)]}})
            };
            fs::write(&path, serde_json::to_vec(&original).unwrap()).unwrap();
            let apply = if family == "claude" {
                crate::attention_hooks::apply_at
            } else {
                crate::attention_copilot::apply_at
            };
            assert_eq!(
                apply(&path, Decision::Remove, &a, &root.join("data")),
                Outcome::LeftOther(vec![b.clone()])
            );
            let bytes = fs::read(&path).unwrap();
            let written: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
            let retained = if family == "claude" {
                &written["hooks"]["Stop"][0]["hooks"]
            } else {
                &written["hooks"]["agentStop"]
            };
            assert_eq!(retained, &serde_json::json!([entry(&b)]));
            assert_eq!(
                apply(&path, Decision::Remove, &a, &root.join("data")),
                Outcome::LeftOther(vec![b])
            );
            assert_eq!(fs::read(path).unwrap(), bytes);
        }
    }

    /// One family's file holding a single entry that runs `program` on Folio's verb.
    ///
    /// With `program` = `folio.exe` this is the exact entry 0.4.2 wrote whenever `current_exe()`
    /// failed; with a program of somebody's own it is a user's own hook that happens to speak the
    /// same verb, which is a different thing and has to survive.
    fn one_entry_fixture(family: &str, program: &str) -> String {
        match family {
            "claude" => serde_json::to_string(&serde_json::json!({"hooks":{"Stop":[{"hooks":[
                {"type":"command","command":format!("\"{program}\" attention claude-code:Stop --json -"),"async":true}
            ]}]}}))
            .unwrap(),
            "codex" => serde_json::to_string(&serde_json::json!({"hooks":{"Stop":[{"hooks":[
                {"type":"command","command":format!("\"{program}\" attention codex:stop --json -"),"async":true,"timeout":10}
            ]}]}}))
            .unwrap(),
            _ => serde_json::to_string(&serde_json::json!({"version":1,"hooks":{"agentStop":[
                {"type":"command","exec":program,"args":["attention","copilot:agentStop"],"timeoutSec":5}
            ]}}))
            .unwrap(),
        }
    }

    /// RED (re-review B1) — **one resolution per operation, and it is the one that writes.**
    ///
    /// The read resolved the configuration path and the write resolved it again. Between the two,
    /// the junction a dotfiles manager owns can be repointed, and the second answer was the one
    /// that landed: a document derived from one file written onto another, with a dated copy of
    /// the *other* file's bytes beside it.
    ///
    /// The resolution is injected here, which is the only way to hold two answers still on a
    /// machine that may not create a link at all: the resolver hands back the target the first
    /// time and a different file every time after. One operation, one call — and the read, the
    /// copy and the replace all name the first answer.
    ///
    /// RED GATE: resolve `self.named` again inside `Config::land` and the install lands on
    /// `named`, the copy lands beside it, and `resolutions` reads 2.
    #[test]
    fn attention_an_operation_resolves_its_configuration_once() {
        type Resolved = fn(&crate::attention_hooks::Config, Decision, &Path, &Path) -> Outcome;
        let resolved: [Resolved; 3] = [
            crate::attention_hooks::apply_resolved,
            crate::attention_codex::apply_resolved,
            crate::attention_copilot::apply_resolved,
        ];
        for ((family, file, _), apply) in adapters().into_iter().zip(resolved) {
            let root = root(&format!("one-resolution-{family}"));
            let exe = copy_at(&root, "copy");
            let data = root.join("data");
            let (extension, theirs) = match family {
                "claude" => ("json", "{\"model\":\"theirs\"}\n"),
                "codex" => ("json", "{\"description\":\"theirs\"}\n"),
                _ => ("json", "{\"version\":1,\"hooks\":{}}\n"),
            };
            let named = root.join("named").join(file);
            let target = root.join("target").join(file);
            let elsewhere = root.join("elsewhere").join(file);
            for path in [&named, &target, &elsewhere] {
                // From nothing each time: this fixture asserts that files were *not* written, and
                // a dated copy left by an earlier run would answer for this one.
                let _ = fs::remove_dir_all(path.parent().unwrap());
                fs::create_dir_all(path.parent().unwrap()).unwrap();
                fs::write(path, theirs).unwrap();
            }
            let resolutions = std::cell::Cell::new(0_usize);
            let config = crate::attention_hooks::Config::resolve_with(&named, |_| {
                resolutions.set(resolutions.get() + 1);
                Ok(if resolutions.get() == 1 {
                    target.clone()
                } else {
                    elsewhere.clone()
                })
            })
            .unwrap_or_else(|_| panic!("{family}: the injected resolution"));
            assert_eq!(
                apply(&config, Decision::Install, &exe, &data),
                Outcome::Installed,
                "{family}"
            );
            assert_eq!(resolutions.get(), 1, "{family}: resolved more than once");
            // The bytes went to the one answer this operation was given.
            assert!(
                fs::read_to_string(&target).unwrap().contains("attention"),
                "{family}: the resolved target is what was written"
            );
            // And the copy went beside that same file, holding what *it* held.
            let backup = target.with_extension(format!(
                "{extension}.bak-{}",
                crate::attention_hooks::today()
            ));
            assert_eq!(fs::read_to_string(&backup).unwrap(), theirs, "{family}");
            // Nothing at all happened to the name, or to the answer a second resolution
            // would have given.
            for untouched in [&named, &elsewhere] {
                assert_eq!(
                    fs::read_to_string(untouched).unwrap(),
                    theirs,
                    "{family}: {}",
                    untouched.display()
                );
                assert!(
                    !untouched
                        .with_extension(format!(
                            "{extension}.bak-{}",
                            crate::attention_hooks::today()
                        ))
                        .exists(),
                    "{family}: a copy was kept beside a file this operation never read"
                );
            }
        }
    }

    /// **Nothing below an operation's entry can resolve a configuration path a second time.**
    ///
    /// Said over the source because that is the form the rule has: `editable_target` is private to
    /// its module and `Config::resolve` is its only caller, so a second resolution is not
    /// something a later edit would have to remember not to write — it is something that does not
    /// compile outside one function (re-review B1).
    ///
    /// MUTATION: name `editable_target` from any third product item and the
    /// product-scoped occurrence count goes red.
    #[test]
    fn attention_only_one_function_resolves_a_configuration_path() {
        let index = Index::of_package("bt-app");
        let hits = index
            .search(&Search::new(
                Needle::new(Pattern::identifier("editable_target")),
                View::Identifiers,
            ))
            .unwrap_or_else(|failure| panic!("{failure}"))
            .in_the_product(index);
        assert_eq!(
            hits.len(),
            2,
            "the definition, and the one call in `Config::resolve`"
        );
        let declaration = index
            .declaration_of(
                &ItemQuery::function("editable_target").in_module("crate::attention_hooks"),
            )
            .unwrap_or_else(|failure| panic!("{failure}"));
        assert!(declaration.contains("fn editable_target(path: &Path)"));
        assert!(!declaration.contains("pub(crate) fn editable_target"));
    }

    /// RED (re-review B2) — **the verb says a Folio wrote this; only the name says which program.**
    ///
    /// `{"command":"mytool","args":["attention","claude-code:Stop"]}` is a hook somebody wrote for
    /// a program of their own that speaks Folio's verb. Under "an operand that names no file is
    /// nobody's, and nobody's is removable" alone it was deleted out of the user's own settings.
    /// The program's own file name votes, so a stranger stays a stranger under install, remove and
    /// a granted take-over alike.
    ///
    /// RED GATE: stop asking [`folio_operand`] in the two decoders and in Codex's, and this file
    /// is emptied of somebody else's hook.
    #[test]
    fn attention_a_strangers_program_is_never_folios() {
        assert!(folio_operand("mytool").is_none());
        assert!(folio_operand("/usr/bin/logger").is_none());
        assert!(folio_operand("/opt/folio/folio").is_some());
        assert!(folio_operand(r"C:\Program Files\Folio\folio.exe").is_some());
        assert!(folio_operand("./folio.exe").is_some());
        // The name folds exactly where the filesystem folds it.
        assert_eq!(
            folio_operand("FOLIO.EXE").is_some(),
            bt_platform::host_platform() != bt_platform::HostPlatform::OtherUnix
        );
        for (family, file, apply) in adapters() {
            let root = root(&format!("stranger-{family}"));
            let exe = root.join("folio.exe");
            fs::write(&exe, b"exe").unwrap();
            let data = root.join("data");
            let theirs = one_entry_fixture(family, "mytool");
            for decision in [
                Decision::Remove,
                Decision::TakeOver(Vec::new()),
                Decision::Install,
            ] {
                let path = root.join(format!("{decision:?}")).join(file);
                fs::create_dir_all(path.parent().unwrap()).unwrap();
                fs::write(&path, &theirs).unwrap();
                let outcome = apply(&path, decision.clone(), &exe, &data);
                let after = fs::read_to_string(&path).unwrap();
                assert!(
                    after.contains("mytool"),
                    "{family} {decision:?}: {outcome:?} took somebody else's program out"
                );
                // Claude Code's and codex's hook files have room for both. Copilot's is one program
                // and one document, so a stranger there refuses the press outright and the bytes
                // are the ones that were written by hand.
                if family != "copilot" {
                    continue;
                }
                assert!(
                    matches!(outcome, Outcome::Refused(_) | Outcome::Unchanged),
                    "{family} {decision:?}: {outcome:?}"
                );
                assert_eq!(after, theirs, "{family} {decision:?}");
            }
        }
    }

    /// RED (closure review R3) — **a relative operand names no copy, so it is nobody's.**
    ///
    /// `"folio.exe" attention claude-code:Stop --json -` is what 0.4.2 wrote when `current_exe()`
    /// failed. It cannot be resolved to a file on this machine, so it is not another live Folio;
    /// a mark that names no file is removable (design §6.2), and a machine carrying one must not
    /// be frozen out of installing or uninstalling for ever.
    ///
    /// RED GATE: put `literal_absolute_path(owner)?` back at the top of [`other_live`] and every
    /// assertion here becomes `Refused`.
    #[test]
    fn attention_relative_operand_names_nobody_and_is_removable() {
        assert_eq!(
            other_live(Path::new("folio.exe"), Path::new("/opt/folio/folio")),
            Ok(false)
        );
        for (family, file, apply) in adapters() {
            let root = root(&format!("relative-{family}"));
            // In a folder of its own, so that the assertion below — the operand naming nobody is
            // gone — cannot be satisfied by this copy's own absolute path.
            let exe = copy_at(&root, "this-copy");
            let data = root.join("data");
            let fixture = one_entry_fixture(family, "folio.exe");
            for (name, decision, expected) in [
                ("remove", Decision::Remove, Outcome::Removed),
                ("install", Decision::Install, Outcome::Installed),
            ] {
                let path = root.join(name).join(file);
                fs::create_dir_all(path.parent().unwrap()).unwrap();
                fs::write(&path, &fixture).unwrap();
                assert_eq!(apply(&path, decision, &exe, &data), expected, "{family}");
            }
            // And the entry that named nobody is gone rather than kept beside ours.
            let after = fs::read_to_string(root.join("install").join(file)).unwrap();
            // The bare operand is gone; what stands there now is an absolute path that happens to
            // end in the same name, which no quote can precede. codex's operand is inside a JSON
            // string, where the quote around it is escaped.
            let bare = if family == "codex" {
                "\\\"folio.exe\\\""
            } else {
                "\"folio.exe\""
            };
            assert!(!after.contains(bare), "{family}: {after}");
        }
    }

    /// RED (closure review R4) — **one entry Folio cannot read does not speak for the others.**
    ///
    /// A hand-written `"mytool attention claude-code:Stop"` wears Folio's verb without Folio's
    /// quoting, so no copy can be decoded from it. It is therefore not Folio's, it is left exactly
    /// where it is, and it has no say over the well-formed entry beside it.
    ///
    /// RED GATE: make `owners()` propagate a per-entry decode error again and removal of the
    /// neighbour becomes `Refused`.
    #[test]
    fn attention_an_unparseable_entry_does_not_veto_its_neighbours() {
        let root = root("stranger-claude");
        let exe = root.join("folio.exe");
        fs::write(&exe, b"exe").unwrap();
        let path = root.join("settings.json");
        let stranger = serde_json::json!({
            "type": "command",
            "command": "mytool attention claude-code:Stop"
        });
        let ours = serde_json::json!({
            "type": "command",
            "command": exe,
            "args": ["attention", "claude-code:Stop"],
            "async": true
        });
        let original = serde_json::json!({"hooks":{"Stop":[{"hooks":[stranger, ours]}]}});
        fs::write(&path, serde_json::to_vec(&original).unwrap()).unwrap();
        assert_eq!(
            crate::attention_hooks::apply_at(&path, Decision::Remove, &exe, &root.join("data")),
            Outcome::Removed
        );
        let written: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(
            written["hooks"]["Stop"][0]["hooks"],
            serde_json::json!([stranger])
        );
    }

    /// RED (closure review R7) — **App Translocation is a path component, not a prefix.**
    ///
    /// `current_exe()` on macOS hands back `_NSGetExecutablePath`'s string uncanonicalised, so the
    /// same file is reported as `/var/folders/…` or `/private/var/folders/…` — `/var` is a link to
    /// `/private/var`. The component is the fact; the prefix was a spelling.
    ///
    /// RED GATE: require the `/private/var/folders/` prefix again and the second spelling installs
    /// hooks from a copy macOS will delete.
    #[test]
    fn attention_translocation_is_a_path_component_on_every_platform() {
        for spelling in [
            "/private/var/folders/qx/T/AppTranslocation/00-UUID/d/Folio.app/Contents/MacOS/folio",
            "/var/folders/qx/T/AppTranslocation/00-UUID/d/Folio.app/Contents/MacOS/folio",
        ] {
            assert_eq!(
                stable_executable(Some(Path::new(spelling))),
                Err(crate::i18n::Text::AgentHooksTranslocated.text()),
                "{spelling}"
            );
            assert!(translocated(Path::new(spelling)));
        }
        // A folder whose name merely begins with the word is not the quarantine, and a copy that
        // is nowhere near one installs.
        assert!(!translocated(Path::new(
            "/Users/alice/AppTranslocationNotes/Folio.app/Contents/MacOS/folio"
        )));
        assert!(!translocated(Path::new(
            "/Applications/Folio.app/Contents/MacOS/folio"
        )));
    }

    /// RED (closure review R1) — **a file Folio will not edit is named, not flattened.**
    ///
    /// "this build cannot read it" is not true of a file that is perfectly readable and merely
    /// protected, and a row that says it sends the reader looking for a corrupt document. The
    /// refusal the filesystem predicate gave is the one the reader is shown.
    ///
    /// RED GATE: send the predicate's answer back through `Standing::Unreadable` and every
    /// sentence here becomes "not one this build can read".
    #[test]
    fn attention_a_protected_config_names_its_own_reason() {
        // One sentence for all three writers since 0.4.10 (plan row 67b, D3).
        let unreadable = [crate::i18n::Text::AgentHooksUnreadable.text()];
        for (family, file, apply) in adapters() {
            let root = root(&format!("protected-{family}"));
            let exe = root.join("folio.exe");
            fs::write(&exe, b"exe").unwrap();
            let data = root.join("data");
            let path = root.join("config").join(file);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            let _ = fs::remove_file(&path);
            assert_eq!(
                apply(&path, Decision::Install, &exe, &data),
                Outcome::Installed
            );
            let bytes = fs::read(&path).unwrap();
            let writable = fs::metadata(&path).unwrap().permissions();
            let mut readonly = writable.clone();
            readonly.set_readonly(true);
            fs::set_permissions(&path, readonly).unwrap();
            let refused = apply(&path, Decision::Remove, &exe, &data);
            let after = fs::read(&path).unwrap();
            // Restored before the assertions, not after them: a panic in between would leave the
            // fixture read-only and every later run of this test dead on its `write` (review R14).
            fs::set_permissions(&path, writable).unwrap();
            assert_eq!(after, bytes, "{family}");
            let Outcome::Refused(reason) = refused else {
                panic!("{family}: a read-only file is refused, not {refused:?}");
            };
            assert!(!unreadable.contains(&reason), "{family}: {reason}");
            assert_eq!(
                reason,
                crate::i18n::Text::AgentConfigReadOnly.text(),
                "{family}"
            );
            // **And a machine put right is acted on again.** The switch beside the row takes no
            // press while the refusal stands (`SettingsRow::option_enabled`), so nothing Folio
            // does can notice the read-only bit being cleared; what notices is the next opening of
            // the page, which re-reads exactly this (re-review, round 3). What it must find is a
            // file that removes.
            assert_eq!(
                apply(&path, Decision::Remove, &exe, &data),
                Outcome::Removed,
                "{family}"
            );
        }
    }

    /// **Which file a linked configuration path names** — the decision, over the filesystem's
    /// answers rather than over a filesystem, so that the rule this machine cannot demonstrate
    /// (creating a link needs a privilege this account may not have) is still pinned here.
    ///
    /// The one question: is the thing at the end of the link a regular file inside the directory
    /// the configuration path names? A dotfiles machine whose whole `~/.claude` is junctioned onto
    /// a managed folder answers yes and is editable, which is the state 0.4.2 installed into and
    /// 0.4.3 must be able to leave (closure review R1).
    #[test]
    fn attention_a_link_is_followed_only_inside_the_agents_own_folder() {
        use crate::attention_hooks::{Resolution, linked_target};
        let refused = Err(crate::i18n::Text::AgentConfigLink.text());
        let inside = PathBuf::from("/dotfiles/.claude/settings.json");
        assert_eq!(
            linked_target(&Resolution {
                root: Some(Path::new("/dotfiles/.claude")),
                resolved: Some(&inside),
                regular: true,
            }),
            Ok(inside.clone())
        );
        // Out of the folder: a link Folio will not write through, whatever stands at the far end.
        assert_eq!(
            linked_target(&Resolution {
                root: Some(Path::new("/home/alice/.claude")),
                resolved: Some(Path::new("/etc/passwd")),
                regular: true,
            }),
            refused
        );
        // Inside it, but not a file: a directory, a device, a pipe.
        assert_eq!(
            linked_target(&Resolution {
                root: Some(Path::new("/dotfiles/.claude")),
                resolved: Some(&inside),
                regular: false,
            }),
            refused
        );
        // A link to nothing, and a directory that does not resolve at all.
        assert_eq!(
            linked_target(&Resolution {
                root: Some(Path::new("/dotfiles/.claude")),
                resolved: None,
                regular: false,
            }),
            refused
        );
        assert_eq!(
            linked_target(&Resolution {
                root: None,
                resolved: Some(&inside),
                regular: true,
            }),
            refused
        );
    }

    /// **The same decision against a real link**, for the machine that has the privilege to make
    /// one (closure review R1).
    ///
    /// Two links per family and one rule between them: the one whose target stands in the
    /// directory the configuration path names is resolved once and *edited at its target*, so the
    /// dotfiles machine can install and — the reason this ticket exists — uninstall; the one
    /// pointing out of that directory is refused, and both the link and its target come through
    /// byte-identical.
    #[test]
    #[ignore = "requires Windows symlink privilege; the injected-facts decision test runs everywhere"]
    fn attention_a_linked_config_is_edited_at_its_target_inside_the_agents_folder() {
        for (family, file, apply) in adapters() {
            let root = root(&format!("symlink-{family}"));
            let exe = root.join("folio.exe");
            fs::write(&exe, b"exe").unwrap();
            let data = root.join("data");
            let path = root.join(file);
            let folder = path.parent().unwrap().to_path_buf();
            fs::create_dir_all(&folder).unwrap();
            let link = |target: &Path, at: &Path| {
                let _ = fs::remove_file(at);
                #[cfg(windows)]
                let made = std::os::windows::fs::symlink_file(target, at);
                #[cfg(unix)]
                let made = std::os::unix::fs::symlink(target, at);
                made.expect("symlink tests require developer mode on Windows");
            };
            let is_link = |at: &Path| fs::symlink_metadata(at).unwrap().file_type().is_symlink();

            // ① A dotfile manager's own copy, beside the file it stands in for.
            let managed = folder.join("managed-config");
            fs::write(&managed, b"").unwrap();
            link(&managed, &path);
            assert_eq!(
                apply(&path, Decision::Install, &exe, &data),
                Outcome::Installed,
                "{family}"
            );
            assert!(
                fs::read_to_string(&managed).unwrap().contains("attention"),
                "{family}: the target is what was written"
            );
            assert!(is_link(&path), "{family}: the link itself is untouched");
            assert_eq!(
                apply(&path, Decision::Remove, &exe, &data),
                Outcome::Removed
            );
            // Copilot's whole file goes, under both of its names; the other two hand the document
            // back. Either way nothing of Folio's is left behind to fire.
            assert!(
                fs::read_to_string(&managed)
                    .map(|text| !text.contains("attention"))
                    .unwrap_or(true),
                "{family}: the hooks left with the removal"
            );

            // ② A target outside the folder the configuration path names. Never written through.
            let outside = root.join("elsewhere");
            fs::create_dir_all(&outside).unwrap();
            let theirs = outside.join("somebody-elses-config");
            fs::write(&theirs, b"user content").unwrap();
            link(&theirs, &path);
            for decision in [Decision::Install, Decision::Remove] {
                assert_eq!(
                    apply(&path, decision, &exe, &data),
                    Outcome::Refused(crate::i18n::Text::AgentConfigLink.text()),
                    "{family}"
                );
                assert_eq!(fs::read(&theirs).unwrap(), b"user content");
                assert!(is_link(&path));
            }

            // And a link is still compared as the file it names when it is an *executable*
            // operand: an alias of this copy is this copy.
            link(&exe, &path);
            assert_eq!(other_live(&path, &exe), Ok(false));
            fs::remove_file(&path).unwrap();
        }
    }

    #[cfg(windows)]
    #[test]
    fn attention_locked_configs_are_refused_without_changes() {
        use std::os::windows::fs::OpenOptionsExt;
        for (family, file, apply) in adapters() {
            let root = root(&format!("locked-{family}"));
            let exe = root.join("folio.exe");
            let path = root.join(file);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            let data = root.join("data");
            let _ = fs::remove_file(&path);
            assert_eq!(
                apply(&path, Decision::Install, &exe, &data),
                Outcome::Installed
            );
            let bytes = fs::read(&path).unwrap();
            let lock = fs::OpenOptions::new()
                .read(true)
                .write(true)
                .share_mode(0)
                .open(&path)
                .unwrap();
            for decision in [Decision::Install, Decision::Remove] {
                assert!(matches!(
                    apply(&path, decision, &exe, &data),
                    Outcome::Refused(_)
                ));
            }
            drop(lock);
            assert_eq!(fs::read(&path).unwrap(), bytes);
        }
    }
}
