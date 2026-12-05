//! `folio.exe`'s front door — what the outside world can say to this program
//! before there is a window to say it to.
//!
//! # Why this exists, and why it is first
//!
//! `docs/spikes/spike-win-landing.md` §8 calls this slice 0 and says why: three
//! of the block's five items are dishonest without it. The Explorer verb the
//! spike measured registers the literal command
//! `"…\folio.exe" --cwd "%V"`, and the spike's own probe log records the fact
//! that makes the flag load-bearing rather than decorative:
//!
//! ```text
//! ARGV argv=["…\shell-probe.exe", "argv", "--cwd", "D:\\Developer\\lunar-workshop\\crates"]
//!      cwd="…\probes\target\debug"   elevated=false
//! ```
//!
//! `%V` arrives as an *argument* and the launched process's working directory
//! is the exe's own folder. So Folio must take the place from `--cwd` and must
//! never read `current_dir()` — a build that inherited the process directory
//! would open every right-click in whatever folder `folio.exe` happens to live
//! in, and would look right on a developer's machine, where that is the repo.
//!
//! # Why it is hand-rolled
//!
//! `Cargo.toml`'s dependency policy is `docs/DESIGN.md` §8, and the workspace
//! has no argument parser today. The grammar here is two flags that take a
//! value, one that does not, a help spelling and one positional; a parser crate
//! would be a dependency, a build-time cost and a second set of conventions for
//! the sake of about a hundred lines. What it would buy — `--flag=value`, `--`,
//! a usage block — is written out below, tested, and small enough to read in one
//! sitting.
//!
//! # The two halves
//!
//! [`parse`] is **pure and total over `OsString`**: it turns a command line into
//! a [`CliRequest`] or into the one [`CliFault`] that ends the launch at the
//! door. It asks the machine nothing — not whether a folder exists, not what
//! profiles this build has — because a syntax error and a folder that was
//! deleted yesterday are not the same kind of event and must not be reported
//! the same way. A syntax error stops the program before a window exists; a
//! folder that is gone opens the window anyway and says so on it.
//!
//! [`resolve`] is the second half: the same request, put to this machine and to
//! this build's profile table, coming back as the [`CliPlan`] the launch acts
//! on plus the list of things it could not honour. Its one impure input — what
//! the filesystem says about a path — is handed in, so the whole of the "what
//! happens when the folder is gone" rule can be pinned by a test that touches
//! no disk.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::i18n;
use crate::profiles;

/// What a command line asked for, in the caller's own words.
///
/// Nothing here has been checked against anything. `profile` is the string the
/// caller typed and not an index, `cwd` is a path that may not exist, and the
/// two are still separate from the positional even though a positional folder
/// ends up meaning the same thing as `--cwd` — because the *reports* differ, and
/// a request that had already collapsed them could not say which of the two
/// forms the user actually used.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CliRequest {
    /// `--cwd <folder>` — where the first pane opens.
    pub cwd: Option<PathBuf>,
    /// `--profile <id>` — the [`profiles::Profile::id`] the first pane starts as.
    pub profile: Option<String>,
    /// The bare positional: a folder is a place, a file is a document.
    pub path: Option<PathBuf>,
    /// `--new-window` — **open a window, not a tab in the one you were last
    /// using** (`docs/DESIGN.md` §7.59).
    ///
    /// The opt-out of single instance, and it opts out of the *behaviour* and
    /// not of the *channel*: a second launch carrying this still hands its
    /// request to the Folio that is already running, which opens a second window
    /// of its own. A second `folio.exe` process is started only when nobody
    /// holds the data directory's claim, because that is the condition R4-5's
    /// lock exists to answer and a flag on a command line cannot change it.
    ///
    /// Beside `embedding` and not among the three above it for that field's
    /// reason: it says *how* this launch should land, not what to open. So it
    /// is deliberately not one of [`Self::names_a_place`]'s three — `folio
    /// --new-window` with nothing else asked for a window, not for a pane in a
    /// particular place, and a launch that read it as a place would give the
    /// reader a fresh tab instead of the session they left.
    pub new_window: bool,
    /// `--tab` — **a tab in the window you were last in, not a window of its
    /// own** (`docs/DESIGN.md` §7.59, user ruling 2026-09-11).
    ///
    /// [`Self::new_window`]'s opposite and its twin in every other respect: it
    /// says *how* this launch should land and not what to open, it is answered
    /// by the Folio that is already running, and on a machine with no Folio
    /// running it does nothing at all — a cold launch has no window to put a tab
    /// in, and one process is what it gets either way.
    ///
    /// **Both flags are opt-outs of the same row**, which since the ruling is
    /// `Settings ▸ General ▸ Opening Folio again`. Neither reads the row: the
    /// running Folio does, and only where neither flag was given.
    pub tab: bool,
    /// `--with-environment` — **carry the environment this command line was started in into the
    /// tab it opens** (owner ruling 2026-10-05, choice A: a pane takes the account's current
    /// environment and never the launcher's; this flag is the one explicit way to carry it).
    ///
    /// A word about *what* the pane is born with, so it asks for a pane as a place does
    /// ([`resolve`]'s `wants_pane`), and it crosses the launch wire to a Folio that is already
    /// running (`crate::launch_wire`). The environment itself is not here: parsing is pure, and
    /// what the process was started with is read by the caller ([`CarriedEnvironment::of_this_process`]).
    pub with_environment: bool,
    /// **Why this launch happened**, as the thing that started it said so.
    ///
    /// Not a decision and deliberately not one — see [`LaunchOrigin`]. The
    /// command line says who is asking; what that means for where the launch
    /// lands is the running Folio's to decide, out of the row and this.
    pub origin: LaunchOrigin,
    /// `-Embedding`, accepted and inert.
    ///
    /// Reserved by `spike-win-landing.md` §8 as part of this slice, and reserved
    /// rather than implemented because the thing that sends it does not exist
    /// yet: COM hands this flag to an out-of-process server it is cold-starting,
    /// which is how slice 3's notification activator will be launched when Folio
    /// is not already running. The reservation is the whole of its value today —
    /// an unrecognised flag ends the launch with a usage block, and the first
    /// notification ever clicked on a cold machine would have been answered with
    /// one.
    pub embedding: bool,
    /// `--update-trial <txn> <nonce>` — **this start is the trial an update
    /// started** (`docs/plans/design/self-update-2026-09-16.md` (b).2; frozen
    /// at v1 from 0.4.6, F-8).
    ///
    /// Words one program says to another, never typed by a person: the applier
    /// starts the new build with them. The two values are kept as given; what
    /// they are worth is `crate::update_startup`'s question, because only the
    /// journal can say whether this start is the trial of anything.
    pub update_trial: Option<UpdateTrialArg>,
    /// `--update-failed <journal>` — **this start was sent by the lock holder
    /// that rolled an update back, or could not** (U-29; §C.5's "relaunches
    /// the restored old build with `--update-failed <journal>`"; frozen at v1
    /// with the other update words).
    ///
    /// Kept as given. `crate::update_startup` compares it with the journal of
    /// this copy's installation home and reads that journal's frozen header:
    /// the card rises at `Failed` (*Previous version restored.*, or *Update
    /// incomplete.* and the folder), and past a rollback that did not finish
    /// the start continues instead of handing itself back to the rescue build.
    pub update_failed: Option<PathBuf>,
    /// `--update-journal-held <error>` — **beside `--update-failed`: a journal
    /// write of the lock holder that sent this start was refused because
    /// another program held the journal open, past the holder's window**
    /// (0.4.8 E4). The value is the operating system's last refusal, kept as
    /// given; `crate::update_startup` puts it on the card.
    pub update_journal_held: Option<String>,
    /// `--update-held-file <name>` — **beside `--update-journal-held`: the
    /// refusal was a move of the member `name`, not a journal write**
    /// (T-UPDATE-MOVE-HELD-RETRY): another program held that file of the
    /// update open past the holder's window. Kept as given;
    /// `crate::update_startup` names the file on the card instead of the
    /// update record.
    pub update_held_file: Option<String>,
    /// `--update-feed <file-URL>` — **this process's update check and
    /// download read a local release feed instead of github.com** (0.4.6
    /// U-30b; `crate::update::Feed`).
    ///
    /// Kept as given; `crate::update::use_feed` takes it at start and the
    /// diagnostics log says `update feed: <url>`. It holds for this process
    /// only: nothing writes it, a start without it asks github.com, and a
    /// launch handed over to a running Folio does not carry it. What a feed
    /// delivers must still be vouched for by a release statement that verifies
    /// with a release key the running build embeds (0.4.10 plan row 102).
    pub update_feed: Option<String>,
}

/// The two values of `--update-trial`, as the command line gave them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpdateTrialArg {
    /// The transaction's id, 32 lowercase hex digits when well formed.
    pub txn: String,
    /// The trial's nonce, 64 lowercase hex digits when well formed.
    pub nonce: String,
}

/// **Who started this launch** — `docs/DESIGN.md` §7.59.
///
/// **The wire carries this and never the decision it implies.** A launch from Explorer's menu means
/// "a shell in this folder" and a launch from the taskbar means "Folio"; those are different
/// sentences, and which window each of them lands in is one rule, held in one place, in the process
/// that has the settings open. A launcher that spelled the *landing* would be a second copy of that
/// rule, out in the registry and in a `.cmd` file, going stale the day the rule changes — which is
/// exactly what happened to the registered command line the first time round.
///
/// [`Self::Plain`] is what a command line says by saying nothing, so a shortcut, a pinned icon, a
/// double-click and `folio.exe` typed into another shell all arrive as themselves without anybody
/// having to remember to mark them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LaunchOrigin {
    /// A person started Folio: the taskbar, the Start menu, a shortcut, a double-click, or
    /// `folio.exe` with or without `--cwd`.
    #[default]
    Plain,
    /// Explorer's `Open in Folio` / `Open Folio here` — [`EXPLORER_ORIGIN_FLAG`].
    Explorer,
    /// `folio-here.cmd`, which is also what VS Code's external-terminal setting runs —
    /// [`HERE_ORIGIN_FLAG`].
    Here,
}

impl CliRequest {
    /// Whether this command line asked for a place of its own.
    ///
    /// The question the launch actually needs answered — see
    /// `docs/DESIGN.md` §7.2. `-Embedding` is deliberately not one of the three:
    /// it says how this process was started, not what to open.
    #[must_use]
    pub fn names_a_place(&self) -> bool {
        self.cwd.is_some() || self.profile.is_some() || self.path.is_some()
    }
}

/// Why a launch stops at the front door.
///
/// `--help` is one of these, and it is not an error. It is here because the two
/// share their entire tail: a block of text on a console that may not exist, and
/// an exit code. Splitting them would duplicate that tail so that one variant
/// could be spelled `Ok`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CliFault {
    /// `--help`, `-h` or `/?`.
    HelpAsked,
    /// `--version`.
    ///
    /// Beside `--help` and not beside the errors, for the reason the enum's own
    /// note gives: what these two share is their whole tail — a block of text on
    /// a console that may not exist, and an exit code that says nothing went
    /// wrong. What they do not share is the text, which is why
    /// [`refusal_text`] answers this one before it builds a usage block.
    ///
    /// It exists because a preview release is a thing people file bugs against.
    /// Every other way of asking a Windows binary which build it is — the
    /// Properties page, the file's own date — is a way of asking about the
    /// *file*; this is the only one that asks the program, and it is the one a
    /// person pastes into an issue.
    VersionAsked,
    /// A flag that takes a value, given without one.
    MissingValue(&'static str),
    /// A flag this build does not know.
    UnknownFlag(String),
    /// A flag that takes a value, given twice.
    ///
    /// Refused rather than resolved by a last-one-wins rule, which is
    /// `docs/CONVENTIONS.md` §一 applied to a command line: a caller who wrote
    /// `--cwd A --cwd B` has said two things, and a program that silently picks
    /// one of them is guessing on the user's behalf about the one input they
    /// were most explicit about.
    Repeated(&'static str),
    /// A second bare path. One command line names one place.
    ExtraPath(String),
    /// **A flag that only says something beside another, given without it**
    /// (T-UPDATE-MOVE-HELD-RETRY: [`UPDATE_HELD_FILE_FLAG`] names the member
    /// whose refusal [`UPDATE_JOURNAL_HELD_FLAG`] carries). Refused by name
    /// rather than dropped, for [`CliFault::Repeated`]'s reason: a line that
    /// says half of a thing was not written by the build that writes it.
    Unpaired {
        flag: &'static str,
        needs: &'static str,
    },
}

impl CliFault {
    /// What the process exits with. `0` for the text somebody asked to read.
    #[must_use]
    pub fn exit_code(&self) -> i32 {
        match self {
            Self::HelpAsked | Self::VersionAsked => 0,
            _ => 2,
        }
    }

    /// The line above the usage block, in the language the window would use.
    ///
    /// `None` for `--help`: the usage block *is* the answer, and a sentence
    /// introducing it would be the program explaining what the user just asked
    /// for.
    #[must_use]
    pub fn notice(&self) -> Option<String> {
        match self {
            // Neither of these is a mistake being reported. `--help` is answered
            // by the usage block alone; `--version` is answered without one.
            Self::HelpAsked | Self::VersionAsked => None,
            Self::MissingValue(flag) => Some(i18n::CliText::MissingValue(flag).text()),
            Self::UnknownFlag(flag) => Some(i18n::CliText::UnknownFlag(flag).text()),
            Self::Repeated(flag) => Some(i18n::CliText::RepeatedFlag(flag).text()),
            Self::ExtraPath(path) => Some(i18n::CliText::ExtraPath(path).text()),
            Self::Unpaired { flag, needs } => {
                Some(i18n::CliText::UnpairedFlag { flag, needs }.text())
            }
        }
    }
}

/// The whole of what this program answers `--help` with, plus whatever refused
/// the launch.
///
/// Assembled here rather than at the two places that can display it (a console
/// and a message box), because the *text* is one thing and where it comes out is
/// a property of how the process was started.
#[must_use]
pub fn refusal_text(fault: &CliFault) -> String {
    // **Before the usage block is built**, because `--version` does not want
    // one: a person asking which build this is has asked a one-line question,
    // and answering it with a screen of grammar would bury the answer. It is
    // also the one line here that is not translated — see `crate::version`.
    if matches!(fault, CliFault::VersionAsked) {
        return crate::version::banner();
    }
    // The table and not the shipped five: `--profile` resolves through
    // `profiles::index_of_id`, so the ids `--help` prints have to be the ids
    // that door will answer to. Before the table is installed it *is* the
    // shipped five, which is the only state `--help` is ever printed in.
    let ids = (0..profiles::count())
        .map(profiles::id)
        .collect::<Vec<_>>()
        .join(", ");
    let usage = i18n::CliText::Usage { profile_ids: &ids }.text();
    match fault.notice() {
        Some(notice) => format!("{notice}\n\n{usage}"),
        None => usage,
    }
}

/// `--cwd`, spelled once. Every mention of the flag below reads it from here,
/// including the ones inside faults, so a rename cannot leave a message naming
/// the old spelling.
const CWD_FLAG: &str = "--cwd";
/// `--profile`, spelled once — see [`CWD_FLAG`].
const PROFILE_FLAG: &str = "--profile";
/// `--new-window`, spelled once — see [`CWD_FLAG`]. Public because
/// `crate::launch_wire` names it in the one sentence it prints about a launch
/// that could not be handed over, and two spellings of a flag is how a message
/// comes to name one that does not exist.
pub const NEW_WINDOW_FLAG: &str = "--new-window";
/// `--tab`, spelled once — see [`CWD_FLAG`]. Public for [`NEW_WINDOW_FLAG`]'s
/// reason: it is named in the usage block and in `crate::launch_wire`.
pub const TAB_FLAG: &str = "--tab";
/// `--with-environment`, spelled once — see [`CWD_FLAG`]. Public for [`NEW_WINDOW_FLAG`]'s reason:
/// `crate::launch_wire` names it in the line it writes when an environment is too large to hand
/// over.
pub const WITH_ENVIRONMENT_FLAG: &str = "--with-environment";

/// **The environment a launch carries into its tab** (`--with-environment`, owner ruling
/// 2026-10-05): every variable of the process that read the command line, names and values as
/// that process holds them.
///
/// Laid over the account's current environment as the pane's `launch_overrides` layer
/// (`bt_pty::spawn_environment`), under Folio's own pane variables and the profile's — so the
/// launcher's value wins wherever it has one, and a variable the launcher does not have keeps the
/// account's. Held in memory only: it is never written to `session.json` or any other file, and
/// its [`Debug`] names the variables and never prints a value.
#[derive(Clone, PartialEq, Eq)]
pub struct CarriedEnvironment(Arc<[(OsString, OsString)]>);

impl CarriedEnvironment {
    /// The environment of this process — at the front door, the one its launcher gave it.
    #[must_use]
    pub fn of_this_process() -> Self {
        Self::from_pairs(std::env::vars_os().collect())
    }

    /// The environment given as a list, in its order.
    #[must_use]
    pub fn from_pairs(pairs: Vec<(OsString, OsString)>) -> Self {
        Self(pairs.into())
    }

    /// Every variable, in order.
    #[must_use]
    pub fn pairs(&self) -> &[(OsString, OsString)] {
        &self.0
    }

    /// **The one line that says this environment could not be carried** — on the wire
    /// (`crate::launch_wire`) or into a shell (`crate::pty_door`): what it could not be given to,
    /// why, and what happened instead. It names the variable count and, in `why`, at most a
    /// variable's name and sizes; never a value.
    #[must_use]
    pub fn refusal_line(&self, given_to: &str, why: &str, instead: &str) -> String {
        format!(
            "Folio: {WITH_ENVIRONMENT_FLAG} — the environment of this launch ({} variables) cannot \
             be {given_to}: {why}; {instead}",
            self.0.len()
        )
    }
}

impl std::fmt::Debug for CarriedEnvironment {
    /// The names, never the values: an environment holds tokens and passwords, and a `Debug`
    /// reaches panic messages and test output.
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_tuple("CarriedEnvironment")
            .field(&self.0.iter().map(|(name, _)| name).collect::<Vec<_>>())
            .finish()
    }
}

/// **The marker Explorer's two entries pass**, spelled once.
///
/// Written by [`bt_platform::context_menu_shape`] into the classic verb's
/// `command` value and by `crate::explorer_menu::serve` onto the child the
/// first-page verb spawns. Deliberately **not** in the usage block: that block
/// lists what a person types, and this is a word one program says to another —
/// `-Embedding` and [`EXPLORER_COMMAND_FLAG`] are already there on that footing.
/// Typing it is harmless and honest; it says of a launch exactly what it says.
pub const EXPLORER_ORIGIN_FLAG: &str = "--from-explorer";

/// **The marker `packaging/folio-here.cmd` passes** — [`EXPLORER_ORIGIN_FLAG`]'s
/// twin, on the one line of that file and therefore on whatever runs it, which
/// today is a shell and VS Code's `terminal.external.windowsExec`.
pub const HERE_ORIGIN_FLAG: &str = "--from-here";

/// **The argv words of an update that cross versions**, frozen at v1 from
/// 0.4.6 (`docs/plans/design/self-update-2026-09-16.md` (b).1 F-8): a build
/// that is updated away from, or rolled back to, must still read the words
/// another build writes. None of them is in the usage block — like
/// [`EXPLORER_ORIGIN_FLAG`], they are said by one program to another.
///
/// `--update-trial <txn> <nonce>`: the applier starts the new build as the
/// trial with these ([`CliRequest::update_trial`]).
pub const UPDATE_TRIAL_FLAG: &str = "--update-trial";
/// `--update-recover`: the rescue build, as recovery ([`update_door`]). Spelled
/// once, by the door whose entrance at logon writes it
/// (`bt_platform::logon_hook`, U-22).
pub const UPDATE_RECOVER_FLAG: &str = bt_platform::logon_hook::RECOVER_FLAG;
/// `--then-launch <argument>...`: after [`UPDATE_RECOVER_FLAG`] only, and
/// last: every argument after it is the command line of the start that handed
/// itself to the rescue build, verbatim, which the rescue build starts the
/// installed Folio with once the transaction is finished.
pub const THEN_LAUNCH_FLAG: &str = "--then-launch";
/// `--update-apply <home> <txn> <nonce>`: the rescue build, as the applier
/// ([`update_door`]). O writes it at the hand-over (`update_handoff`, U-21);
/// its door is macOS's (`update_apply_macos`, U-28), and Windows answers it
/// with one line until its own (U-23).
pub const UPDATE_APPLY_FLAG: &str = "--update-apply";
/// `--update-failed <journal>`: an ordinary launch that the applier or the
/// rescue build started after a rollback — finished or not — so the card
/// rises at `Failed` ([`CliRequest::update_failed`], U-29). Written first on
/// the line, before whatever the start that handed itself over was given.
pub const UPDATE_FAILED_FLAG: &str = "--update-failed";
/// `--update-journal-held <error>`: written after [`UPDATE_FAILED_FLAG`] by a
/// lock holder whose journal write another program's hold refused past its
/// window ([`CliRequest::update_journal_held`], 0.4.8 E4). One value; like the
/// other update words, never typed by a person and not in the usage block.
pub const UPDATE_JOURNAL_HELD_FLAG: &str = "--update-journal-held";
/// `--update-held-file <name>`: written after [`UPDATE_JOURNAL_HELD_FLAG`]
/// when the held file was a member the flip or its rollback moves, not the
/// journal ([`CliRequest::update_held_file`], T-UPDATE-MOVE-HELD-RETRY). One
/// value; never typed by a person and not in the usage block. The build that
/// writes it and the build it starts are the same (the applier's own, or the
/// rescue copy, which is O's image); a build that predates the word refuses
/// it by name (`CliFault::UnknownFlag`), so it is never sent to one.
pub const UPDATE_HELD_FILE_FLAG: &str = "--update-held-file";
/// `--update-feed <file-URL>`: an ordinary start whose update check and
/// download read a local release feed (U-30b, [`CliRequest::update_feed`]) —
/// typed by the person rehearsing an update on a clean machine
/// (`docs/plans/release/clean-vm.md` §4.4), never written by another build.
/// Beside the update's words for its grammar (exact, one value); like them,
/// not in the usage block. The rescue build's doors refuse it: their grammar
/// has no room for it.
pub const UPDATE_FEED_FLAG: &str = "--update-feed";

/// Turn a command line into a request, or into the fault that ends the launch.
///
/// The argument is everything **after** the program's own name;
/// `std::env::args_os().skip(1)` at the one real call site, and a literal list
/// in every test.
///
/// # The grammar
///
/// ```text
/// folio [--cwd <folder>] [--profile <id>] [--new-window | --tab] [--with-environment] [--] [<path>]
/// folio --help | --version
/// ```
///
/// Plus the two words one program says to another rather than a person typing:
/// `--from-explorer` and `--from-here`, which say where a launch came from (see
/// [`LaunchOrigin`]), and `-Embedding`, which COM appends.
///
/// * `--flag value` and `--flag=value` both work. The second form is not
///   decoration: it is the only way to give a value that begins with `-`, which
///   the first form refuses on purpose (see below).
/// * `--` ends flag parsing. Everything after it is the positional, `-`-leading
///   or not.
/// * A value that begins with `-` is **not** taken from the next argument.
///   `folio --cwd --profile pwsh` is a caller who forgot the folder, not a
///   caller who wants a folder called `--profile`; taking it literally would
///   open a window in a place that cannot exist and report nothing at all.
/// * An argument that is not valid UTF-16-to-UTF-8 is a positional. Flags are
///   ASCII by construction, so a name this build cannot read as text is a path
///   and never a mistyped switch.
pub fn parse<I>(args: I) -> Result<CliRequest, CliFault>
where
    I: IntoIterator<Item = OsString>,
{
    let mut request = CliRequest::default();
    let mut args = args.into_iter();
    let mut positional_only = false;
    while let Some(arg) = args.next() {
        // `to_str` is the flag test and the flag test is `to_str`: every
        // spelling below is ASCII, so an argument this build cannot read as text
        // cannot be one of them, and calling it a path is the only reading that
        // does not lose it.
        let text = arg.to_str().filter(|_| !positional_only);
        match text {
            Some("--") => positional_only = true,
            Some("--help" | "-h" | "/?") => return Err(CliFault::HelpAsked),
            // `-v` is deliberately **not** a spelling of this. It is the one
            // short flag people expect to mean "verbose", and a build that
            // silently printed a version instead of turning on a trace would be
            // answering a different question than the one asked.
            Some("--version") => return Err(CliFault::VersionAsked),
            // Case-insensitive, and both sigils, because this one is not typed
            // by a person: it is whatever the COM activation path on the machine
            // in front of us hands over, and `-Embedding` / `/Embedding` are
            // both in the wild.
            Some(flag)
                if flag.eq_ignore_ascii_case("-Embedding")
                    || flag.eq_ignore_ascii_case("/Embedding") =>
            {
                request.embedding = true;
            }
            // **Exact, and not through [`is_flag`]**: this one takes no value,
            // so `--new-window=1` is a caller who believes it does and is
            // answered as the unknown flag it is rather than silently accepted
            // with its value dropped on the floor.
            Some(flag) if flag == NEW_WINDOW_FLAG => {
                if request.new_window {
                    return Err(CliFault::Repeated(NEW_WINDOW_FLAG));
                }
                request.new_window = true;
            }
            // [`NEW_WINDOW_FLAG`]'s arm word for word, including the reason it
            // is exact rather than through [`is_flag`]: `--tab=1` is a caller
            // who believes this takes a value.
            Some(flag) if flag == TAB_FLAG => {
                if request.tab {
                    return Err(CliFault::Repeated(TAB_FLAG));
                }
                request.tab = true;
            }
            // The same exact arm: the environment is the process's, not a value on the line.
            Some(flag) if flag == WITH_ENVIRONMENT_FLAG => {
                if request.with_environment {
                    return Err(CliFault::Repeated(WITH_ENVIRONMENT_FLAG));
                }
                request.with_environment = true;
            }
            // **The two origin markers, and one rule for a line that carries
            // both.** They are written by two different programs and a launch
            // has one origin, so `--from-explorer --from-here` is a line no
            // launcher this build ships can produce. It is still answered rather
            // than refused, and answered the way the landing rule answers its
            // own overlap: the first word wins, because both of these say the
            // same thing about where the launch lands and the difference between
            // them is only *who* is asking.
            Some(flag) if flag == EXPLORER_ORIGIN_FLAG => {
                if request.origin == LaunchOrigin::Explorer {
                    return Err(CliFault::Repeated(EXPLORER_ORIGIN_FLAG));
                }
                if request.origin == LaunchOrigin::Plain {
                    request.origin = LaunchOrigin::Explorer;
                }
            }
            Some(flag) if flag == HERE_ORIGIN_FLAG => {
                if request.origin == LaunchOrigin::Here {
                    return Err(CliFault::Repeated(HERE_ORIGIN_FLAG));
                }
                if request.origin == LaunchOrigin::Plain {
                    request.origin = LaunchOrigin::Here;
                }
            }
            // **Exact, two values, and no `=` form**: the applier writes this
            // word and its two values as three arguments, and a line that is
            // shaped otherwise was not written by it.
            Some(flag) if flag == UPDATE_TRIAL_FLAG => {
                if request.update_trial.is_some() {
                    return Err(CliFault::Repeated(UPDATE_TRIAL_FLAG));
                }
                let txn = value_for(UPDATE_TRIAL_FLAG, flag, &arg, &mut args)?;
                let nonce = value_for(UPDATE_TRIAL_FLAG, flag, &arg, &mut args)?;
                request.update_trial = Some(UpdateTrialArg {
                    txn: txn.to_string_lossy().into_owned(),
                    nonce: nonce.to_string_lossy().into_owned(),
                });
            }
            // [`UPDATE_TRIAL_FLAG`]'s rule, with one value: the word and the
            // journal's path are two arguments, as the rollback writes them.
            Some(flag) if flag == UPDATE_FAILED_FLAG => {
                if request.update_failed.is_some() {
                    return Err(CliFault::Repeated(UPDATE_FAILED_FLAG));
                }
                let journal = value_for(UPDATE_FAILED_FLAG, flag, &arg, &mut args)?;
                request.update_failed = Some(PathBuf::from(journal));
            }
            // The same rule: the word and the refusal are two arguments.
            Some(flag) if flag == UPDATE_JOURNAL_HELD_FLAG => {
                if request.update_journal_held.is_some() {
                    return Err(CliFault::Repeated(UPDATE_JOURNAL_HELD_FLAG));
                }
                let error = value_for(UPDATE_JOURNAL_HELD_FLAG, flag, &arg, &mut args)?;
                request.update_journal_held = Some(error.to_string_lossy().into_owned());
            }
            // The same rule: the word and the member's name are two arguments.
            Some(flag) if flag == UPDATE_HELD_FILE_FLAG => {
                if request.update_held_file.is_some() {
                    return Err(CliFault::Repeated(UPDATE_HELD_FILE_FLAG));
                }
                let name = value_for(UPDATE_HELD_FILE_FLAG, flag, &arg, &mut args)?;
                request.update_held_file = Some(name.to_string_lossy().into_owned());
            }
            // The same rule once more: the word and the feed's URL are two
            // arguments.
            Some(flag) if flag == UPDATE_FEED_FLAG => {
                if request.update_feed.is_some() {
                    return Err(CliFault::Repeated(UPDATE_FEED_FLAG));
                }
                let url = value_for(UPDATE_FEED_FLAG, flag, &arg, &mut args)?;
                request.update_feed = Some(url.to_string_lossy().into_owned());
            }
            Some(flag) if is_flag(flag, CWD_FLAG) => {
                if request.cwd.is_some() {
                    return Err(CliFault::Repeated(CWD_FLAG));
                }
                request.cwd = Some(PathBuf::from(value_for(CWD_FLAG, flag, &arg, &mut args)?));
            }
            Some(flag) if is_flag(flag, PROFILE_FLAG) => {
                if request.profile.is_some() {
                    return Err(CliFault::Repeated(PROFILE_FLAG));
                }
                let value = value_for(PROFILE_FLAG, flag, &arg, &mut args)?;
                // A profile id is an ASCII slug in this build's own table, so a
                // value that is not text cannot name one — and the report has to
                // name what was given, which is what `to_string_lossy` is for.
                request.profile = Some(value.to_string_lossy().into_owned());
            }
            Some(flag) if flag.starts_with('-') => {
                return Err(CliFault::UnknownFlag(flag.to_owned()));
            }
            _ => {
                if request.path.is_some() {
                    return Err(CliFault::ExtraPath(arg.to_string_lossy().into_owned()));
                }
                request.path = Some(PathBuf::from(arg));
            }
        }
    }
    // The member's name says something only beside the refusal it was the
    // move of: alone it is half a line no build writes.
    if request.update_held_file.is_some() && request.update_journal_held.is_none() {
        return Err(CliFault::Unpaired {
            flag: UPDATE_HELD_FILE_FLAG,
            needs: UPDATE_JOURNAL_HELD_FLAG,
        });
    }
    Ok(request)
}

/// Whether `text` is `name`, in either of the two spellings a value can take.
///
/// One predicate for the match guard and the splitter both, so that the arm that
/// *accepts* `--cwd=x` and the code that *reads* the `x` out of it cannot come
/// to disagree about where the sign is.
fn is_flag(text: &str, name: &str) -> bool {
    text == name || (text.starts_with(name) && text.as_bytes().get(name.len()) == Some(&b'='))
}

/// The value of a flag written either way, or the fault of one written with none.
///
/// `text` is the argument decoded and `arg` is the argument itself: the `=` form
/// is split off the **encoded** argument rather than off the decoded copy,
/// because the half after the sign is a path and a path is not required to be
/// text. `--cwd=` is ASCII, so the sign sits at the same offset in both, and
/// what comes back is exactly what the operating system said.
///
/// Called only where [`is_flag`] has already said yes, which is what makes
/// "longer than the name" the test for the joined form.
///
/// # The split is portable, and it was not (M1-1, for M1-10)
///
/// This function used to reach for `std::os::windows::ffi` — one of two ungated
/// Windows uses in this file, which `scripts/check-portable-core.ps1` never sees
/// because it scans the thirteen portable crates and `bt-app` is not one of
/// them (`docs/plans/port/macos-plan-2026-09-12.md` §4.3). The plan's
/// recommendation was the second of its two options: give this function a
/// portable implementation rather than admit `cli.rs` to the eleven-file gate
/// list, **because what it actually does is split at a known ASCII offset** and
/// both platforms can express that.
///
/// The split itself is `bt_platform::argument_after_ascii`, and it is there
/// rather than here for the reason the workspace's `unsafe_code = "deny"`
/// states: taking an `OsStr` apart in the operating system's own encoding and
/// putting one back is one `unsafe` call in the standard library, and this
/// workspace keeps every one of those behind that one door.
///
/// The *test* beside this function has no portable twin at all and is M1-10's
/// second decision: a lone surrogate is not a thing a Unix `OsString` can hold.
fn value_for(
    name: &'static str,
    text: &str,
    arg: &OsString,
    args: &mut impl Iterator<Item = OsString>,
) -> Result<OsString, CliFault> {
    if text.len() > name.len() {
        // `is_flag` has already found the `=` at `name.len()`, so the value is
        // everything after it.
        let value = bt_platform::argument_after_ascii(arg, name.len() + 1);
        if value.is_empty() {
            return Err(CliFault::MissingValue(name));
        }
        return Ok(value);
    }
    let next = args.next().ok_or(CliFault::MissingValue(name))?;
    if next
        .to_str()
        .is_some_and(|text| text.starts_with('-') && text.len() > 1)
    {
        return Err(CliFault::MissingValue(name));
    }
    if next.is_empty() {
        return Err(CliFault::MissingValue(name));
    }
    Ok(next)
}

/// What the machine says about a path a caller named.
///
/// Three answers and not `Option<bool>`, because "there is nothing there" and
/// "there is something there and it is not a folder" are reported to the user in
/// different words, and a boolean would have to be read alongside a second call
/// to tell them apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PathKind {
    Directory,
    File,
    /// Nothing at that name, or something that is neither — a device, a broken
    /// link, a name this process may not look at.
    Absent,
}

/// **A folder somebody named, written the way a command line writes places** — absolute, and with
/// `.` and `..` spent rather than carried.
///
/// The one place in this program that turns a relative path a person typed into an absolute one,
/// and it is a pure function of two paths so that the rule can be read and tested without a disk.
/// `here` is the working directory of the process that was *started*, handed in rather than read,
/// because [`parse`] and everything reachable from it is pure over its inputs — and because a
/// caller that had nothing to resolve against must be able to say so.
///
/// **Lexical and never `canonicalize`.** `std::fs::canonicalize` answers a `\\?\` verbatim path,
/// which is exactly the spelling `bt_transcript::paths::is_local_absolute_path` refuses and which
/// no shell would ever print; what a person means by `..\sibling` is what `cmd` and PowerShell
/// would show them, which is the lexical answer. A path with nothing to resolve — already
/// absolute, or a `here` this process could not read — comes back unchanged, which leaves it to be
/// judged by the same door it would have met anyway.
#[must_use]
pub fn absolute_from(here: Option<&Path>, folder: &Path) -> PathBuf {
    use std::path::Component;

    if folder.is_absolute() {
        return folder.to_path_buf();
    }
    let Some(here) = here else {
        return folder.to_path_buf();
    };
    let mut out = PathBuf::new();
    for component in here.join(folder).components() {
        match component {
            // A prefix or a root restarts the answer: `C:\a` joined onto `D:\b` is `C:\a`, which is
            // what `join` already decided and what this loop must not undo.
            Component::Prefix(_) | Component::RootDir => {
                if matches!(component, Component::Prefix(_)) {
                    out = PathBuf::new();
                }
                out.push(component.as_os_str());
            }
            Component::CurDir => {}
            // **Only a real name is walked back over.** `..` above a root is nothing — every shell
            // agrees — and popping a prefix or a root would turn an absolute path into a relative
            // one halfway through.
            Component::ParentDir => {
                if out
                    .components()
                    .next_back()
                    .is_some_and(|last| matches!(last, Component::Normal(_)))
                {
                    out.pop();
                }
            }
            Component::Normal(name) => out.push(name),
        }
    }
    out
}

/// [`PathKind`] as this machine answers it. The one impure input [`resolve`]
/// takes, named here so that every test can hand in a table instead.
#[must_use]
pub fn machine_path_kind(path: &Path) -> PathKind {
    if path.is_dir() {
        PathKind::Directory
    } else if path.is_file() {
        PathKind::File
    } else {
        PathKind::Absent
    }
}

/// What a launch does with a command line, once the machine has been asked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CliPlan {
    /// Whether the caller asked for a place of its own — the switch
    /// `docs/DESIGN.md` §7.2's composition rule turns on.
    ///
    /// True even when everything in the request was refused: a caller who named
    /// a folder that has been deleted still asked for a fresh pane, and giving
    /// them the last session's tabs and nothing else would answer a question
    /// they did not ask.
    pub wants_pane: bool,
    /// Which profile that pane starts as — the caller's, or this machine's
    /// default when they named none or named one this build has not got; `None`
    /// while that default is undecided (T-PROGRAMS-REFRESH), when the pane is the
    /// unresolved default and its birth decides.
    pub profile: Option<usize>,
    /// Where it opens, **already in that profile's namespace** — or, for the
    /// unresolved default, in the host's own, crossed at the pane's birth — or
    /// `None` for "wherever a fresh shell of it would".
    pub cwd: Option<PathBuf>,
    /// A document to open a preview on, once there is a window.
    pub preview: Option<PathBuf>,
    /// What `--with-environment` carries into the pane — `None` here, always: [`resolve`] reads
    /// no process environment, and the launch that holds the request fills it in
    /// ([`CarriedEnvironment::of_this_process`]).
    pub carried_environment: Option<CarriedEnvironment>,
    /// Everything the caller asked for that this launch could not do. One card
    /// each, on the window, after it opens.
    pub refusals: Vec<CliRefusal>,
}

/// The verb that makes this program something a hook can call.
///
/// `folio attention <family>:<event> [--json <payload>]` — see [`attention`] for the grammar and
/// `crate::attention_wire` for what it does with it.
pub const ATTENTION_VERB: &str = "attention";

/// One call of `folio attention`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AttentionCall {
    /// `<family>:<event>`, exactly as the hook's own configuration spelled it.
    pub event: String,
    /// The hook's payload, if the caller passed one. **It does not leave this process** — see
    /// `crate::attention_wire`'s header — and the only things ever taken out of it are the two
    /// fields a row of the mapping table declared.
    pub payload: Option<AttentionPayload>,
}

/// **Where one call's payload is**, which is a question two upstreams answer differently.
///
/// codex appends its payload to the `notify` array it spawns, so it arrives as an argument. Claude
/// Code writes its own onto the hook process's standard input and closes the handle. Neither is
/// wrong and neither can be talked out of it, so the command line says which, and the grammar stays
/// a grammar: nothing is read off a handle while a command line is being parsed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AttentionPayload {
    /// `--json <text>`: the payload itself, on the command line.
    Inline(String),
    /// `--json -`: the payload is on this process's standard input.
    Stdin,
}

/// What `--json` is given when the payload is on standard input.
///
/// The oldest spelling there is for it, and the reason to use it rather than a flag of our own: a
/// person reading a hook entry in their own settings file has seen this one before.
pub const STDIN_PAYLOAD: &str = "-";

/// Why a call of the verb stops before it says anything.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AttentionFault {
    /// `folio attention` with no event, or with `--help`.
    NothingAsked,
    /// `--json` with nothing after it.
    MissingValue(&'static str),
    /// A flag the verb does not know.
    UnknownFlag(String),
    /// A second event. One call says one thing.
    ExtraEvent(String),
}

/// **The one subcommand, recognised before the flag grammar is entered at all.**
///
/// `None` when the first argument is not the verb, which is every ordinary launch — so a window
/// opening pays one string comparison for the existence of this door.
///
/// Separate from [`parse`] rather than folded into it, and the reason is what the two are for. The
/// flag grammar answers *what should this window open*; a hook is not opening a window, it is
/// ringing a doorbell and leaving. Folding the two would mean every future flag had to be thought
/// about twice — once for a window and once for a doorbell — and the second thought is the one that
/// would be forgotten.
///
/// The event is one positional and is **not** validated here: whether a name is one this build has
/// a mapping for is a question for the tables, and a syntax that had to be kept in step with a data
/// file would be a syntax that goes stale the day a family is added.
pub fn attention<I>(args: I) -> Option<Result<AttentionCall, AttentionFault>>
where
    I: IntoIterator<Item = OsString>,
{
    let mut args = args.into_iter();
    if args.next()?.to_str()? != ATTENTION_VERB {
        return None;
    }
    Some(attention_arguments(args))
}

/// The verb an agent's MCP configuration starts: `folio mcp`, Folio's MCP server over standard
/// input and output (`crate::mcp_server`).
pub const MCP_VERB: &str = "mcp";

/// Why `folio mcp` stops before it serves.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum McpFault {
    /// Anything after the verb: it takes no argument, and everything it needs comes from its
    /// environment. What was given is not kept — a wrapper that passed the credential or the
    /// endpoint as an argument would otherwise have it said back.
    ExtraArgument,
}

/// **`folio mcp`, recognised before the flag grammar**, as [`attention`] is and for the same
/// reason: the server opens no window and claims no instance, so no flag of a window's ever
/// reaches it. `None` when the first argument is not the verb.
pub fn mcp<I>(args: I) -> Option<Result<(), McpFault>>
where
    I: IntoIterator<Item = OsString>,
{
    let mut args = args.into_iter();
    if args.next()?.to_str()? != MCP_VERB {
        return None;
    }
    Some(match args.next() {
        None => Ok(()),
        Some(_) => Err(McpFault::ExtraArgument),
    })
}

/// The verb an agent runs to open, list and close its own browser panes: `folio browser`
/// (0.5.0 ticket 20; `crate::browser_verb`).
pub const BROWSER_VERB: &str = "browser";

/// **What `folio browser` asks Folio** — one of the three browser verbs of the tool face.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BrowserAsk {
    /// `open`: a Blank browser pane of the caller's own, in its tab.
    Open,
    /// `list`: the browser panes of the caller's tab.
    List,
    /// `close <pane>`: one of the caller's own panes, by its id.
    Close(String),
}

/// One call of `folio browser`: what it asks, and whether the answer is printed as Folio's JSON
/// object (`--json`) rather than as lines for a person.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BrowserCall {
    /// What is asked.
    pub ask: BrowserAsk,
    /// `--json`.
    pub json: bool,
}

/// **A `folio browser` line outside its grammar.** What was given is not kept: the line it is
/// refused with is constant.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BrowserUsage;

/// **`folio browser`, recognised before the flag grammar**, as [`attention`] and [`mcp`] are: it
/// opens no window and claims no instance. `open [--json]`, `list [--json]`,
/// `close <pane> [--json]`; anything else is [`BrowserUsage`]. `None` when the first argument is
/// not the verb.
pub fn browser<I>(args: I) -> Option<Result<BrowserCall, BrowserUsage>>
where
    I: IntoIterator<Item = OsString>,
{
    let mut args = args.into_iter();
    if args.next()?.to_str()? != BROWSER_VERB {
        return None;
    }
    Some(browser_arguments(args))
}

/// The verb's words after `browser`.
fn browser_arguments(args: impl Iterator<Item = OsString>) -> Result<BrowserCall, BrowserUsage> {
    let words = args
        .map(OsString::into_string)
        .collect::<Result<Vec<String>, OsString>>()
        .map_err(|_| BrowserUsage)?;
    let json = words.iter().filter(|word| *word == "--json").count();
    if json > 1 {
        return Err(BrowserUsage);
    }
    let rest: Vec<&str> = words
        .iter()
        .map(String::as_str)
        .filter(|word| *word != "--json")
        .collect();
    let ask = match rest.as_slice() {
        ["open"] => BrowserAsk::Open,
        ["list"] => BrowserAsk::List,
        ["close", pane] if !pane.starts_with('-') => BrowserAsk::Close((*pane).to_owned()),
        _ => return Err(BrowserUsage),
    };
    Ok(BrowserCall {
        ask,
        json: json == 1,
    })
}

/// The switch `packaging/msix/AppxManifest.xml` puts on the `ExeServer`'s
/// command line, spelled once.
pub const EXPLORER_COMMAND_FLAG: &str = "--explorer-command";

/// Whether this launch is Explorer asking for a COM class rather than a person
/// asking for a window (§7.4a).
///
/// **The first argument and only the first.** The manifest writes this switch
/// and COM appends its own `-Embedding` after it, so first is where it always
/// is; anything after it belongs to COM and is deliberately not parsed —
/// refusing a word COM invented would be this process refusing its own caller.
/// Reading it anywhere on the line would let `folio --cwd D:\x
/// --explorer-command` become a server, which is a window somebody asked for
/// that never appears.
///
/// A third door beside [`attention`] and [`parse`], for [`attention`]'s reason
/// taken one step further: this launch is not opening a window and is not
/// ringing a doorbell either — it is answering questions until another program
/// stops asking, and it must reach that loop before anything in this process
/// builds a swap chain.
pub fn explorer_command<I>(args: I) -> bool
where
    I: IntoIterator<Item = OsString>,
{
    args.into_iter()
        .next()
        .is_some_and(|first| first.to_str() == Some(EXPLORER_COMMAND_FLAG))
}

/// **`--remove-explorer-menu`**, spelled once.
///
/// The one way to undo, without a window, everything Folio writes outside its
/// own folder and `%APPDATA%`: the sparse package's registration and the classic
/// registry verb. It exists because nothing else can undo them — Folio ships as
/// files in a folder, a package manager's uninstall deletes those files, and the
/// two registrations are left behind pointing at a `folio.exe` that is no longer
/// there. The switch that could have taken them off goes away with the folder.
pub const REMOVE_EXPLORER_MENU_FLAG: &str = "--remove-explorer-menu";

/// Whether this launch is Folio being told to take itself out of Explorer's
/// menu rather than to open a window.
///
/// A fourth door beside [`attention`], [`explorer_command`] and [`parse`], and
/// it is [`attention`]'s reason word for word: the flag grammar answers *what
/// should this window open*, and this launch is not opening a window — it is
/// taking a mark off the machine and leaving. A caller that reaches this one has
/// asked for no window, no hand-over to a running Folio and no settings of its
/// own, and `crate::main` answers it above every line that would build one.
///
/// **The first argument and only the first**, which is [`explorer_command`]'s
/// rule and here it is also the whole grammar: this verb takes nothing, so a
/// line that carries anything after it is a caller saying two things at once and
/// what they wrote is deliberately not read. Reading the flag anywhere on the
/// line would be worse than pedantic — `folio --cwd D:\x --remove-explorer-menu`
/// would silently change the reader's right-click menu instead of opening the
/// window they asked for.
///
/// An ordinary launch pays one string comparison for the existence of this door.
pub fn remove_explorer_menu<I>(args: I) -> bool
where
    I: IntoIterator<Item = OsString>,
{
    args.into_iter()
        .next()
        .is_some_and(|first| first.to_str() == Some(REMOVE_EXPLORER_MENU_FLAG))
}

/// Account-wide profile removal, answered before the ordinary window grammar.
pub const REMOVE_SHELL_INTEGRATION_FLAG: &str = "--remove-shell-integration";

/// The private Windows console-membership helper. This word is owned by the platform door so the
/// parent and helper cannot acquire two spellings.
pub const CONSOLE_MEMBERS_FLAG: &str = bt_platform::foreground_program::CONSOLE_MEMBERS_FLAG;
pub const CONSOLE_MEMBERS_USAGE: &str = "usage: folio --console-members <shell-pid>";

/// Strict early grammar for the console-membership helper: the exact private word followed by one
/// non-zero decimal process id and nothing else.
pub fn console_members(
    args: impl IntoIterator<Item = OsString>,
) -> Option<Result<u32, &'static str>> {
    let mut args = args.into_iter();
    let first = args.next()?;
    if first.to_str()? != CONSOLE_MEMBERS_FLAG {
        return None;
    }
    let pid = args
        .next()
        .and_then(|word| word.to_str().and_then(|word| word.parse::<u32>().ok()))
        .filter(|pid| *pid != 0);
    Some(match (pid, args.next()) {
        (Some(pid), None) => Ok(pid),
        _ => Err(CONSOLE_MEMBERS_USAGE),
    })
}

pub fn remove_shell_integration<I>(args: I) -> bool
where
    I: IntoIterator<Item = OsString>,
{
    args.into_iter()
        .next()
        .is_some_and(|first| first.to_str() == Some(REMOVE_SHELL_INTEGRATION_FLAG))
}

/// **`--uninstall`**, the uninstaller's verb for a person (T-UNINSTALL-UX), spelled once.
pub const UNINSTALL_FLAG: &str = "--uninstall";
/// **`--remove-data`**: `--uninstall`'s word for removing settings and data too.
pub const REMOVE_DATA_FLAG: &str = "--remove-data";
/// **`--after-pid <pid>`**: `--uninstall`'s word for "the Folio that asked, whose end
/// the door waits for before it touches anything".
pub const AFTER_PID_FLAG: &str = "--after-pid";

/// The copied native remover's internal, undocumented door. It accepts no
/// other word and is absent from the public usage line; exact grammar routes
/// the remover but does not authenticate its caller or inherited plan.
pub fn uninstall_remove(args: impl IntoIterator<Item = OsString>) -> bool {
    let mut args = args.into_iter();
    args.next().as_deref() == Some(OsStr::new(bt_platform::deferred_removal::REMOVE_FLAG))
        && args.next().is_none()
}

/// **What a line that opens with one of the uninstaller's words asks for.**
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UninstallDoor {
    /// `--uninstall-cleanup [--purge]` — the package managers' hook: the
    /// cleanup, in English, and nothing else.
    Cleanup { purge: bool },
    /// `--uninstall [--remove-data] [--after-pid <pid>]` — a person's
    /// uninstall (T-UNINSTALL-UX): the cleanup in the settings' language, then
    /// the program's own files once the process that asked has gone. `after`
    /// is the Folio that asked for its own uninstall, waited for first.
    Uninstall {
        remove_data: bool,
        after: Option<u32>,
    },
}

/// **The uninstaller's early grammar**: these words never reach the window or
/// the hand-over paths.
///
/// Answered only when the first word is one of the two verbs' words, and then
/// strictly: each word at most once (`--uninstall-cleanup` and `--uninstall`
/// exactly once), `--after-pid` followed by a pid in decimal, and the two
/// verbs' words never on one line — anything else is the usage line, which
/// names both.
pub fn uninstall_cleanup(
    args: impl IntoIterator<Item = OsString>,
) -> Option<Result<UninstallDoor, &'static str>> {
    let mut args = args.into_iter().peekable();
    let first = args.peek()?.to_str()?;
    if !matches!(first, "--uninstall-cleanup" | "--purge")
        && ![UNINSTALL_FLAG, REMOVE_DATA_FLAG, AFTER_PID_FLAG].contains(&first)
    {
        return None;
    }
    let usage = || crate::i18n::Text::CleanupUsage.in_lang(crate::i18n::Lang::English);
    let (mut cleanup, mut purge, mut uninstall, mut remove_data) =
        (0_usize, 0_usize, 0_usize, 0_usize);
    let mut after: Option<Option<u32>> = None;
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--uninstall-cleanup") => cleanup += 1,
            Some("--purge") => purge += 1,
            Some(UNINSTALL_FLAG) => uninstall += 1,
            Some(REMOVE_DATA_FLAG) => remove_data += 1,
            Some(AFTER_PID_FLAG) if after.is_none() => {
                after = Some(
                    args.next()
                        .and_then(|pid| pid.to_str().map(str::to_owned))
                        .filter(|pid| !pid.is_empty() && pid.bytes().all(|b| b.is_ascii_digit()))
                        .and_then(|pid| pid.parse().ok()),
                );
                if after == Some(None) {
                    return Some(Err(usage()));
                }
            }
            _ => return Some(Err(usage())),
        }
    }
    let cleanup_words = cleanup + purge;
    let uninstall_words = uninstall + remove_data + usize::from(after.is_some());
    Some(match (cleanup_words, uninstall_words) {
        (_, 0) if cleanup == 1 && purge <= 1 => Ok(UninstallDoor::Cleanup { purge: purge == 1 }),
        (0, _) if uninstall == 1 && remove_data <= 1 => Ok(UninstallDoor::Uninstall {
            remove_data: remove_data == 1,
            after: after.flatten(),
        }),
        _ => Err(usage()),
    })
}

/// **What a line that opens with an update's own door asks for.**
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UpdateDoor {
    /// `--update-recover [<home>] [--from-trial <pid>:<started>:<ready|unready>]
    /// [--then-launch <argument>...]`.
    Recover {
        /// The installation home, when the entrance names it: the macOS
        /// LaunchAgent does (`<parent>/.<Bundle>.folio-update`, F-3); the
        /// Windows `Run` value does not, and the rescue build derives the home
        /// from its own path (F-2).
        home: Option<PathBuf>,
        /// The command line to start the installed Folio with afterwards, when
        /// an ordinary start handed itself over; `None` when the entrance at
        /// logon started the rescue build.
        then_launch: Option<Vec<OsString>>,
        /// **The trial that handed its transaction back** (`--from-trial`,
        /// U-37 H.4), when its watchdog started this run.
        handed_back: Option<HandedBack>,
    },
    /// `--update-apply <home> <txn> <nonce>`: the installation home, named
    /// as `--update-recover <home>` names it, and the transaction and the
    /// applier's nonce O handed over, as the journal writes them (lowercase
    /// hex; judged by the door, not here).
    Apply {
        home: PathBuf,
        txn: String,
        nonce: String,
    },
}

/// **A trial that handed its transaction back** (0.4.7 ticket U-37, design revision (h) H.4): the exact instance, and
/// whether it became ready — the recovery ends an unready one after it holds
/// the transaction (H.3 step 2), and leaves a ready one as a candidate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HandedBack {
    pub process: bt_platform::install_flip::Running,
    pub ready: bool,
}

impl HandedBack {
    /// `<pid>:<started>:<ready|unready>`, as `--from-trial` carries it.
    pub fn word(&self) -> String {
        format!(
            "{}:{}:{}",
            self.process.pid,
            self.process.started,
            if self.ready { "ready" } else { "unready" }
        )
    }

    /// The instance `word` names, or `None` for any other shape.
    pub fn parse(word: &str) -> Option<Self> {
        let mut parts = word.split(':');
        let (Some(pid), Some(started), Some(state), None) =
            (parts.next(), parts.next(), parts.next(), parts.next())
        else {
            return None;
        };
        let ready = match state {
            "ready" => true,
            "unready" => false,
            _ => return None,
        };
        Some(Self {
            process: bt_platform::install_flip::Running {
                pid: pid.parse().ok()?,
                started: started.parse().ok()?,
            },
            ready,
        })
    }
}

/// `--from-trial`, spelled once (U-37, H.4): a frozen word of the recovery
/// door's grammar from 0.4.7 — sent only to a rescue build of 0.4.7 or later.
pub const FROM_TRIAL_FLAG: &str = "--from-trial";

/// The one line `--update-apply` answers a malformed line with.
pub const UPDATE_APPLY_USAGE: &str = "folio --update-apply <home> <txn> <nonce>";

/// The one line `--update-recover` answers a malformed line with.
pub const UPDATE_RECOVER_USAGE: &str = "folio --update-recover [<home>] [--from-trial <pid>:<started>:<ready|unready> | --then-launch <argument>...]";

/// **The rescue build's two doors, recognised by the first word and only the
/// first** — [`explorer_command`]'s rule, for its reason: these processes
/// never open a window, and a person's `folio --cwd X --update-recover` is
/// not one of them.
///
/// `None` is every other launch. `--then-launch` takes the rest of the line
/// whatever it says, `--`, flags and all: it is somebody else's command line.
///
/// The one word `--update-recover` may take before `--then-launch` is the
/// installation home: any argument that does not begin with `-`.
///
/// `--update-apply` takes exactly three words after it, none beginning with
/// `-`: the home, the transaction and the nonce.
///
/// # Errors
/// [`UPDATE_RECOVER_USAGE`] when `--update-recover` (and its home) is
/// followed by anything but `--then-launch`; [`UPDATE_APPLY_USAGE`] when
/// `--update-apply` is not followed by exactly its three words.
pub fn update_door(
    args: impl IntoIterator<Item = OsString>,
) -> Option<Result<UpdateDoor, &'static str>> {
    let mut args = args.into_iter();
    let first = args.next()?;
    match first.to_str()? {
        UPDATE_APPLY_FLAG => Some({
            let words: Vec<OsString> = args.collect();
            match words.as_slice() {
                [home, txn, nonce]
                    if words
                        .iter()
                        .all(|word| !word.to_string_lossy().starts_with('-')) =>
                {
                    Ok(UpdateDoor::Apply {
                        home: PathBuf::from(home),
                        txn: txn.to_string_lossy().into_owned(),
                        nonce: nonce.to_string_lossy().into_owned(),
                    })
                }
                _ => Err(UPDATE_APPLY_USAGE),
            }
        }),
        UPDATE_RECOVER_FLAG => Some({
            let mut next = args.next();
            let home = next
                .take_if(|word| !word.to_string_lossy().starts_with('-'))
                .map(PathBuf::from);
            if home.is_some() {
                next = args.next();
            }
            let mut handed_back = None;
            if next.as_ref().and_then(|word| word.to_str()) == Some(FROM_TRIAL_FLAG) {
                match args
                    .next()
                    .and_then(|word| word.to_str().and_then(HandedBack::parse))
                {
                    Some(handed) => handed_back = Some(handed),
                    None => return Some(Err(UPDATE_RECOVER_USAGE)),
                }
                next = args.next();
            }
            match next {
                None => Ok(UpdateDoor::Recover {
                    home,
                    then_launch: None,
                    handed_back,
                }),
                // A hand-back is logon-shaped: nobody's start rides on it,
                // so the two words never meet (design revision (h) H.4 A1).
                Some(word) if word.to_str() == Some(THEN_LAUNCH_FLAG) && handed_back.is_none() => {
                    Ok(UpdateDoor::Recover {
                        home,
                        then_launch: Some(args.collect()),
                        handed_back,
                    })
                }
                Some(_) => Err(UPDATE_RECOVER_USAGE),
            }
        }),
        _ => None,
    }
}

/// **The line the rescue build runs with when nobody's start is handed to it**
/// — as the entrance at logon starts it: `--update-recover`, and the
/// installation home where the rescue build cannot find it from its own path
/// (a macOS rescue clone, F-3). A trial's watchdog hands its transaction back
/// with it (0.4.7 ticket U-37): the trial is the window, so no start rides on
/// the recovery.
#[must_use]
pub fn recover_line_at_logon(home: Option<&Path>) -> Vec<OsString> {
    let mut line = vec![OsString::from(UPDATE_RECOVER_FLAG)];
    line.extend(home.map(|home| home.as_os_str().to_owned()));
    line
}

/// **The line an ordinary start hands itself to the rescue build with**:
/// `--update-recover`, the installation home when the rescue build cannot find
/// it from its own path (a macOS rescue clone, F-3; U-29), `--then-launch` and
/// the start's own command line, verbatim — the line [`update_door`] reads
/// back.
#[must_use]
pub fn recover_command_line(home: Option<&Path>, then_launch: &[OsString]) -> Vec<OsString> {
    let mut line = vec![OsString::from(UPDATE_RECOVER_FLAG)];
    line.extend(home.map(|home| home.as_os_str().to_owned()));
    line.push(OsString::from(THEN_LAUNCH_FLAG));
    line.extend_from_slice(then_launch);
    line
}

/// What this build answers `--update-apply` with **where its door does not
/// exist** (a platform with no applier: neither macOS, U-28, nor Windows,
/// U-23), and a malformed `--update-recover` or `--update-apply` line with:
/// one line, never a window.
#[must_use]
pub fn update_door_refusal(usage: Option<&'static str>) -> String {
    match usage {
        None => format!("{UPDATE_APPLY_FLAG} is not in this build yet."),
        Some(usage) => usage.to_owned(),
    }
}

/// `--json`, spelled once.
const JSON_FLAG: &str = "--json";

fn attention_arguments(
    mut args: impl Iterator<Item = OsString>,
) -> Result<AttentionCall, AttentionFault> {
    let mut event = None;
    let mut payload = None;
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--help" | "-h" | "/?") => return Err(AttentionFault::NothingAsked),
            Some(flag) if is_flag(flag, JSON_FLAG) => {
                if payload.is_some() {
                    return Err(AttentionFault::UnknownFlag(JSON_FLAG.to_owned()));
                }
                let value = value_for(JSON_FLAG, flag, &arg, &mut args)
                    .map_err(|_| AttentionFault::MissingValue(JSON_FLAG))?;
                let value = value.to_string_lossy().into_owned();
                payload = Some(if value == STDIN_PAYLOAD {
                    AttentionPayload::Stdin
                } else {
                    AttentionPayload::Inline(value)
                });
            }
            Some(flag) if flag.starts_with("--") => {
                return Err(AttentionFault::UnknownFlag(flag.to_owned()));
            }
            _ => {
                let named = arg.to_string_lossy().into_owned();
                if event.is_some() {
                    return Err(AttentionFault::ExtraEvent(named));
                }
                event = Some(named);
            }
        }
    }
    match event {
        Some(event) => Ok(AttentionCall { event, payload }),
        None => Err(AttentionFault::NothingAsked),
    }
}

/// One thing a command line asked for and did not get.
///
/// **Said out loud, never silently substituted** — the rule `LeafSeed`'s
/// `unknown_profile_id` field exists for, applied at the other door. A launch
/// that fell back to the default profile and the default folder without a word
/// looks exactly like a launch nobody passed any arguments to, and the caller
/// most likely to hit it is a shortcut or a registry verb whose text they cannot
/// see.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CliRefusal {
    /// `--cwd` named something that is not a folder — gone, or a file.
    NoSuchFolder(PathBuf),
    /// `--profile` named an id this build has not got.
    NoSuchProfile(String),
    /// The bare positional named nothing at all.
    NoSuchPath(PathBuf),
    /// A real folder that the chosen profile cannot name.
    ///
    /// `--cwd \\server\share --profile wsl`: the folder exists, and there is no
    /// path in the Linux namespace that means it. The alternative was to open at
    /// the WSL home without comment, which is the silent substitution above.
    UnreachableFolder { folder: PathBuf, profile: usize },
    /// A positional folder given alongside `--cwd`. The flag wins, and the one
    /// that lost is named.
    ///
    /// **It wins whether or not it named a folder that exists.** The tempting
    /// second rule — fall to the positional when `--cwd` turned out to be gone —
    /// would make what a command line opens depend on the state of a folder
    /// somewhere else, so the same two arguments would land in two different
    /// places on two machines. One rule: the flag is the place, and both of the
    /// caller's own words are read back to them.
    PlaceAlreadyNamed(PathBuf),
}

impl CliRefusal {
    /// The card's body, in the language the window is drawing in.
    #[must_use]
    pub fn notice(&self) -> String {
        match self {
            Self::NoSuchFolder(folder) => {
                i18n::CliText::NoSuchFolder(&folder.to_string_lossy()).text()
            }
            Self::NoSuchProfile(id) => i18n::CliText::NoSuchProfile(id).text(),
            Self::NoSuchPath(path) => i18n::CliText::NoSuchPath(&path.to_string_lossy()).text(),
            Self::UnreachableFolder { folder, profile } => i18n::CliText::UnreachableFolder {
                profile_title: profiles::title(*profile),
                folder: &folder.to_string_lossy(),
            }
            .text(),
            Self::PlaceAlreadyNamed(folder) => {
                i18n::CliText::PlaceAlreadyNamed(&folder.to_string_lossy()).text()
            }
        }
    }
}

/// Put a request to this build and this machine.
///
/// `default_profile` is the resolved `settings.json` default — the same number
/// `create_tab_state` starts a seatless terminal as, handed in for the same
/// reason it is handed in there: a `usize`'s own `Default` is `0`, which is the
/// right profile only for as long as the default is a constant.
///
/// The order matters and is the order a reader would guess: the profile is
/// settled first because the folder's namespace depends on it, and the
/// positional is settled last because whether it is a place at all depends on
/// what `--cwd` already said.
pub fn resolve(
    request: &CliRequest,
    default_profile: Option<usize>,
    kind: impl Fn(&Path) -> PathKind,
) -> CliPlan {
    let mut refusals = Vec::new();
    let profile = match request.profile.as_deref() {
        Some(id) if profiles::has_id(id) => Some(profiles::index_of_id(id)),
        Some(id) => {
            refusals.push(CliRefusal::NoSuchProfile(id.to_owned()));
            default_profile
        }
        None => default_profile,
    };
    let mut preview = None;
    // The two forms of "here", in the order that decides which one is heard.
    let mut folder = match request.cwd.as_deref() {
        Some(cwd) if kind(cwd) == PathKind::Directory => Some(cwd.to_path_buf()),
        Some(cwd) => {
            refusals.push(CliRefusal::NoSuchFolder(cwd.to_path_buf()));
            None
        }
        None => None,
    };
    if let Some(path) = request.path.as_deref() {
        match kind(path) {
            PathKind::Directory => {
                if request.cwd.is_some() {
                    refusals.push(CliRefusal::PlaceAlreadyNamed(path.to_path_buf()));
                } else {
                    folder = Some(path.to_path_buf());
                }
            }
            PathKind::File => preview = Some(path.to_path_buf()),
            PathKind::Absent => refusals.push(CliRefusal::NoSuchPath(path.to_path_buf())),
        }
    }
    // **A command line is written in Windows paths**, whichever shell it names.
    // `%V` is a Windows path, a `cmd` line is a Windows path, and the profile
    // that pane starts as may not speak them — so the crossing is asked here,
    // through the same function a split's folder chooser goes through, and the
    // pairs that cannot cross are reported rather than dropped.
    //
    // The unresolved default has no namespace yet: its folder stays as it was
    // written, and the pane's birth crosses it (and says the same refusal there
    // when it cannot).
    let cwd = folder.and_then(|folder| {
        let Some(profile) = profile else {
            return Some(folder);
        };
        let crossed = profiles::translate_cwd(
            profiles::PathNamespace::Windows,
            profiles::paths(profile),
            &folder,
        );
        if crossed.is_none() {
            refusals.push(CliRefusal::UnreachableFolder { folder, profile });
        }
        crossed
    });
    CliPlan {
        // A launch that carries its environment asks for the pane to carry it into, wherever.
        wants_pane: request.names_a_place() || request.with_environment,
        profile,
        cwd,
        preview,
        carried_environment: None,
        refusals,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::host_path;

    fn args(list: &[&str]) -> Vec<OsString> {
        list.iter().map(OsString::from).collect()
    }

    fn parsed(list: &[&str]) -> CliRequest {
        parse(args(list)).expect("this command line was meant to parse")
    }

    fn refused(list: &[&str]) -> CliFault {
        parse(args(list)).expect_err("this command line was meant to be refused")
    }

    /// RED (F-SWEEP-2-048) — **`--with-environment` is one exact word that asks for a pane**,
    /// and what it carries never prints a value.
    ///
    /// MUTATIONS: leave the flag out of `wants_pane` and `folio --with-environment` opens no tab to
    /// carry it into; derive `Debug` on `CarriedEnvironment` and the value is printed.
    #[test]
    fn with_environment_is_an_exact_word_that_asks_for_a_pane() {
        let request = parsed(&[WITH_ENVIRONMENT_FLAG, "."]);
        assert!(request.with_environment);
        assert!(!parsed(&["."]).with_environment);
        assert_eq!(
            refused(&[WITH_ENVIRONMENT_FLAG, WITH_ENVIRONMENT_FLAG]),
            CliFault::Repeated(WITH_ENVIRONMENT_FLAG)
        );
        assert_eq!(
            refused(&["--with-environment=1"]),
            CliFault::UnknownFlag("--with-environment=1".to_owned())
        );
        let alone = resolve(&parsed(&[WITH_ENVIRONMENT_FLAG]), Some(0), |_| {
            PathKind::Absent
        });
        assert!(
            alone.wants_pane,
            "the flag alone asks for the pane it carries into"
        );
        assert_eq!(
            alone.carried_environment, None,
            "resolve reads no process environment"
        );
        assert!(!resolve(&parsed(&[]), Some(0), |_| PathKind::Absent).wants_pane);
        let carried =
            CarriedEnvironment::from_pairs(vec![("FSWEEP2_NAME".into(), "secret-值".into())]);
        let printed = format!("{carried:?}");
        assert!(printed.contains("FSWEEP2_NAME"), "{printed}");
        assert!(!printed.contains("secret"), "the value is never printed");
    }

    #[test]
    fn cli_shell_integration_removal_is_only_a_leading_door() {
        assert!(remove_shell_integration(args(&[
            "--remove-shell-integration"
        ])));
        assert!(!remove_shell_integration(args(&[])));
        assert!(!remove_shell_integration(args(&[
            "--cwd",
            "D:\\x",
            "--remove-shell-integration"
        ])));
        assert!(refusal_text(&CliFault::HelpAsked).contains("--remove-shell-integration"));
    }

    /// RED (69a round 3, E8 helper grammar) — the private helper door opens only on its exact first
    /// word and accepts exactly one shell pid.
    ///
    /// MUTATION: treat any leading `--console-*` word as the helper verb.
    #[test]
    fn cli_console_members_is_only_its_exact_private_verb() {
        assert_eq!(
            console_members(args(&["--console-members", "42"])),
            Some(Ok(42))
        );
        assert_eq!(console_members(args(&["--console-member", "42"])), None);
        assert_eq!(
            console_members(args(&["prefix", "--console-members", "42"])),
            None
        );
        assert_eq!(
            console_members(args(&["--console-members", "42", "extra"])),
            Some(Err(CONSOLE_MEMBERS_USAGE))
        );
        assert_eq!(
            console_members(args(&["--console-members", "not-a-pid"])),
            Some(Err(CONSOLE_MEMBERS_USAGE))
        );
    }

    /// PIN (§7.4a) — **the COM server's door opens on the first word and on
    /// nothing else, and COM's own words do not close it.**
    ///
    /// Three things at once, and each is a different failure. COM appends
    /// `-Embedding` to what the manifest wrote, so a door that wanted the switch
    /// alone would never open and the first-page menu item would silently never
    /// appear. An ordinary launch must pay one comparison and go on, so an empty
    /// command line and `--cwd` are both `false`. And the switch must **not** be
    /// read anywhere on the line: `folio --cwd D:\x --explorer-command` is a
    /// person asking for a window, and answering it with a server is a window
    /// that never opens.
    ///
    /// MUTATION: search the whole line instead of the first word and the last
    /// assertion goes red.
    #[test]
    fn explorer_starts_this_process_by_its_first_word() {
        assert!(explorer_command(args(&["--explorer-command"])));
        assert!(explorer_command(args(&[
            "--explorer-command",
            "-Embedding"
        ])));
        assert!(explorer_command(args(&[
            "--explorer-command",
            "-Embedding",
            "/whatever"
        ])));
        assert!(!explorer_command(args(&[])));
        assert!(!explorer_command(args(&["--cwd", r"D:\x"])));
        assert!(!explorer_command(args(&["-Embedding"])));
        assert!(!explorer_command(args(&[
            "--cwd",
            r"D:\x",
            "--explorer-command"
        ])));
        // And it is not a flag `parse` knows: a command line that reached the
        // window's grammar carrying it is one this process should refuse rather
        // than open a window for.
        assert_eq!(
            refused(&["--explorer-command"]),
            CliFault::UnknownFlag(EXPLORER_COMMAND_FLAG.to_owned())
        );
    }

    /// **RED (A5) — the flag that takes Folio out of Explorer's menu opens its
    /// own door, on the first word, and an ordinary launch never opens it.**
    ///
    /// Four things at once and each is a different failure. It is recognised at
    /// all — before this door existed, `folio --remove-explorer-menu` was a usage
    /// block and exit `2`, which is what a package manager's uninstall hook would
    /// have recorded as a failure. An empty command line and every ordinary
    /// launch answer `false`, so a window pays one string comparison for the
    /// existence of this door and nothing else. It is read on the **first** word
    /// only: `folio --cwd D:\x --remove-explorer-menu` is somebody asking for a
    /// window, and answering it by changing their right-click menu is the one
    /// mistake this flag could make that nobody would see until later. And it is
    /// not confusable with the other door on the first word.
    ///
    /// MUTATION: search the whole line instead of the first word and the last two
    /// assertions go red.
    #[test]
    fn taking_the_menu_entry_back_off_is_asked_for_by_its_own_first_word() {
        assert!(remove_explorer_menu(args(&[REMOVE_EXPLORER_MENU_FLAG])));
        assert!(!remove_explorer_menu(args(&[])));
        assert!(!remove_explorer_menu(args(&["--cwd", r"D:\x"])));
        assert!(!remove_explorer_menu(args(&["--explorer-command"])));
        assert!(!remove_explorer_menu(args(&[
            "--cwd",
            r"D:\x",
            REMOVE_EXPLORER_MENU_FLAG
        ])));
        // And the two doors on the first word do not answer each other's word.
        assert!(!explorer_command(args(&[REMOVE_EXPLORER_MENU_FLAG])));
    }

    /// **RED (A5) — `--help` offers the flag, because a person who has just
    /// uninstalled Folio and found the menu entry still there has no other way to
    /// learn it exists.**
    ///
    /// MUTATION: leave the line out of `i18n::CliText::Usage` and this goes red,
    /// which is a flag that only somebody who read the source would ever type.
    #[test]
    fn the_usage_block_offers_the_way_to_take_the_menu_entry_off() {
        assert!(
            refusal_text(&CliFault::HelpAsked).contains(REMOVE_EXPLORER_MENU_FLAG),
            "{}",
            refusal_text(&CliFault::HelpAsked)
        );
    }

    /// PIN — **the empty command line asks for nothing**, which is the launch
    /// every user who double-clicks the exe performs.
    ///
    /// MUTATION: make `names_a_place` answer `true` for a default request and
    /// `docs/DESIGN.md` §7.2's composition inverts — every launch would open a
    /// fresh tab in front of the restored ones, and the one-tab shortcut in
    /// `plan_launch` would stop firing for anybody.
    #[test]
    fn no_arguments_at_all_is_a_request_that_names_no_place() {
        let request = parsed(&[]);
        assert_eq!(request, CliRequest::default());
        assert!(!request.names_a_place());
    }

    /// PIN — the three forms of "open here", each read on its own.
    #[test]
    fn each_of_the_three_place_forms_is_read_and_each_one_names_a_place() {
        assert_eq!(
            parsed(&["--cwd", r"D:\Developer"]).cwd,
            Some(PathBuf::from(r"D:\Developer"))
        );
        assert_eq!(
            parsed(&["--profile", "winps"]).profile.as_deref(),
            Some("winps")
        );
        assert_eq!(
            parsed(&[r"D:\Developer"]).path,
            Some(PathBuf::from(r"D:\Developer"))
        );
        for line in [
            vec!["--cwd", r"D:\Developer"],
            vec!["--profile", "winps"],
            vec![r"D:\Developer"],
        ] {
            assert!(parsed(&line).names_a_place(), "{line:?} names a place");
        }
    }

    /// **RED (§7.59) — `--new-window` is read, and it is not a place.**
    ///
    /// Four things at once and each is a different failure. It parses at all,
    /// which before this slice was `CliFault::UnknownFlag` and a usage block. It
    /// does **not** name a place: `folio --new-window` asked for a window, not
    /// for a fresh pane, and a launch that read it as a place would hand the
    /// reader an empty tab instead of the session they left — which is §7.2's
    /// composition rule turned on by the wrong switch. It rides beside the three
    /// that *are* places, because `folio --new-window --cwd D:\x` is the ordinary
    /// way to ask for a second window on a folder. And it is refused twice, on
    /// the grammar's own rule for a flag given twice.
    ///
    /// MUTATION: fold it into `names_a_place` and the second assertion goes red;
    /// accept it through `is_flag` and `--new-window=1` stops being refused.
    #[test]
    fn a_window_of_its_own_is_asked_for_by_a_flag_that_names_no_place() {
        assert!(parsed(&[NEW_WINDOW_FLAG]).new_window);
        assert!(
            !parsed(&[NEW_WINDOW_FLAG]).names_a_place(),
            "asking for a window is not asking for a pane somewhere"
        );
        let both = parsed(&[NEW_WINDOW_FLAG, "--cwd", r"D:\Developer"]);
        assert!(both.new_window);
        assert_eq!(both.cwd, Some(PathBuf::from(r"D:\Developer")));
        assert!(!parsed(&["--cwd", r"D:\Developer"]).new_window);
        assert_eq!(
            refused(&[NEW_WINDOW_FLAG, NEW_WINDOW_FLAG]),
            CliFault::Repeated(NEW_WINDOW_FLAG)
        );
        assert_eq!(
            refused(&["--new-window=1"]),
            CliFault::UnknownFlag("--new-window=1".to_owned()),
            "it takes no value, so a caller who gave it one is told the flag \
             they wrote does not exist rather than having their value dropped"
        );
    }

    /// PIN — `--flag=value` is the same value as `--flag value`.
    ///
    /// Both spellings, on both flags, because the `=` half is parsed by hand out
    /// of the `OsString` and a copy-paste that stripped the wrong prefix would
    /// leave one flag reading `=D:\Developer`.
    #[test]
    fn the_joined_spelling_carries_the_same_value_as_the_separated_one() {
        assert_eq!(
            parsed(&[r"--cwd=D:\Developer"]),
            parsed(&["--cwd", r"D:\Developer"])
        );
        assert_eq!(parsed(&["--profile=wsl"]), parsed(&["--profile", "wsl"]));
    }

    /// PIN — everything the grammar accepts at once, in one line.
    #[test]
    fn one_command_line_can_carry_a_folder_a_profile_and_a_document() {
        let request = parsed(&[
            "--cwd",
            r"D:\Developer",
            "--profile",
            "gitbash",
            r"D:\a\b.rs",
        ]);
        assert_eq!(
            request,
            CliRequest {
                cwd: Some(PathBuf::from(r"D:\Developer")),
                profile: Some("gitbash".to_owned()),
                path: Some(PathBuf::from(r"D:\a\b.rs")),
                embedding: false,
                new_window: false,
                tab: false,
                with_environment: false,
                origin: LaunchOrigin::Plain,
                update_trial: None,
                update_failed: None,
                update_journal_held: None,
                update_held_file: None,
                update_feed: None,
            }
        );
    }

    /// **RED (review C-6, 2026-09-11) — a folder somebody named is made absolute the way a shell
    /// would print it, and nothing else is touched.**
    ///
    /// The pure half of the fix for `folio .`: it opened a shell in the right folder on a cold
    /// machine and was refused on a warm one, because the wire's gate wants a drive-rooted path and
    /// nothing had ever turned the one the person typed into one.
    ///
    /// MUTATIONS: keep the `.` components and the answer stops being a path any gate recognises;
    /// let `..` walk over a root and an absolute path comes back relative; drop the prefix arm and
    /// a drive-qualified path joined onto another drive keeps the wrong drive.
    #[test]
    fn a_named_folder_is_made_absolute_lexically_and_nothing_else_is() {
        let here = &host_path(r"D:\Developer\Ledger");
        // A relative folder, joined with this host's separator.
        let relative = |names: &[&str]| names.iter().collect::<PathBuf>();
        let asked = |folder: &Path| absolute_from(Some(here), folder);
        assert_eq!(asked(Path::new(".")), host_path(r"D:\Developer\Ledger"));
        assert_eq!(
            asked(Path::new("crates")),
            host_path(r"D:\Developer\Ledger\crates")
        );
        assert_eq!(
            asked(&relative(&["crates", "bt-app"])),
            host_path(r"D:\Developer\Ledger\crates\bt-app")
        );
        assert_eq!(asked(Path::new("..")), host_path(r"D:\Developer"));
        assert_eq!(
            asked(&relative(&["..", "notes", "launch-window"])),
            host_path(r"D:\Developer\notes\launch-window")
        );
        assert_eq!(
            asked(&relative(&[".."; 6])),
            host_path(r"D:\"),
            "a walk above the root stops at the root, which is what every shell does"
        );
        assert_eq!(
            asked(host_path(r"D:\Other").as_path()),
            host_path(r"D:\Other"),
            "a folder that was already absolute is left exactly as it was written"
        );
        assert_eq!(
            absolute_from(None, Path::new(".")),
            PathBuf::from("."),
            "a caller with no working directory to resolve against resolves nothing"
        );
    }

    /// PIN — **a UNC path is a path**, in both the flag and the positional.
    ///
    /// It is written out because `\\server\share` is the one Windows path shape
    /// whose first character is also a path separator: a parser that trimmed
    /// leading separators, or that treated the argument as a `&str` and split on
    /// them, would hand back `server\share` and open a window in a folder that
    /// does not exist. `%V` produces this shape for every right-click on a
    /// mapped network location.
    #[test]
    fn a_unc_path_survives_both_doors_intact() {
        assert_eq!(
            parsed(&["--cwd", r"\\server\share\team"]).cwd,
            Some(PathBuf::from(r"\\server\share\team"))
        );
        assert_eq!(
            parsed(&[r"\\server\share\team"]).path,
            Some(PathBuf::from(r"\\server\share\team"))
        );
    }

    /// PIN — **a folder whose name has spaces in it arrives as one argument.**
    ///
    /// The quoting is Windows' own job and is over before `args_os` yields
    /// anything, so what this pins is the half that is ours: nothing here splits
    /// an argument on whitespace, and a value with a space in it is not a value
    /// followed by a stray positional.
    #[test]
    fn a_quoted_folder_with_spaces_is_one_value_and_not_two_arguments() {
        let request = parsed(&["--cwd", r"C:\Program Files\Some App"]);
        assert_eq!(
            request.cwd,
            Some(PathBuf::from(r"C:\Program Files\Some App"))
        );
        assert_eq!(request.path, None);
    }

    /// PIN — `--` hands the rest to the positional, `-`-leading or not.
    #[test]
    fn a_double_dash_ends_the_flags_and_what_follows_is_the_path() {
        let request = parsed(&["--", "-h"]);
        assert_eq!(request.path, Some(PathBuf::from("-h")));
        let request = parsed(&["--cwd", r"D:\x", "--", "--profile"]);
        assert_eq!(request.cwd, Some(PathBuf::from(r"D:\x")));
        assert_eq!(request.path, Some(PathBuf::from("--profile")));
    }

    /// PIN — the three spellings of "tell me what this takes", and the exit code
    /// that says it was not an error.
    #[test]
    fn every_spelling_of_help_asks_for_the_usage_and_exits_clean() {
        for spelling in ["--help", "-h", "/?"] {
            let fault = refused(&[spelling]);
            assert_eq!(fault, CliFault::HelpAsked);
            assert_eq!(fault.exit_code(), 0);
            assert_eq!(fault.notice(), None, "the usage block is the whole answer");
        }
        // It is answered wherever it appears, because a caller who typed it has
        // stopped caring about the rest of the line.
        assert_eq!(refused(&["--cwd", r"D:\x", "--help"]), CliFault::HelpAsked);
    }

    /// PIN — **`--version` is one line, is not an error, and is not `-v`.**
    ///
    /// Red gate: leave it out and the flag falls into `UnknownFlag`, which
    /// prints a usage block and exits `2` — a preview release whose users cannot
    /// say which build they have, and a `--version` that a packaging script
    /// reads as a failure.
    #[test]
    fn asking_which_build_this_is_is_answered_in_one_line_and_exits_clean() {
        let fault = refused(&["--version"]);
        assert_eq!(fault, CliFault::VersionAsked);
        assert_eq!(fault.exit_code(), 0);
        assert_eq!(fault.notice(), None, "nothing went wrong");

        let text = refusal_text(&fault);
        assert_eq!(text, crate::version::banner());
        assert_eq!(text.lines().count(), 1, "one line: {text}");
        assert!(text.contains(crate::version::VERSION), "{text}");
        assert!(
            !text.contains("--cwd"),
            "a version is not answered with a usage block: {text}"
        );
        assert!(
            text.contains(crate::APP_NAME),
            "and it says what it is the version of: {text}"
        );

        assert_eq!(
            refused(&["-v"]),
            CliFault::UnknownFlag("-v".to_owned()),
            "the short flag everyone means `verbose` by is not taken"
        );
        // The usage block offers it, because a person who runs `--help` to find
        // out what this takes is exactly the person who needs it.
        assert!(refusal_text(&CliFault::HelpAsked).contains("--version"));
    }

    /// PIN — every refusal that is an actual mistake exits `2`, and every one of
    /// them says which argument it is about.
    ///
    /// MUTATION: return `Ok(CliRequest::default())` for an unknown flag and this
    /// fails on the first case — a typo would otherwise open an ordinary window
    /// and lose the argument in silence.
    #[test]
    fn every_malformed_command_line_is_named_refused_and_exits_two() {
        let cases = [
            (vec!["--cwd"], CliFault::MissingValue("--cwd")),
            (vec!["--profile"], CliFault::MissingValue("--profile")),
            (vec!["--cwd="], CliFault::MissingValue("--cwd")),
            (vec!["--cwd", ""], CliFault::MissingValue("--cwd")),
            // The forgotten value, which is the whole reason a `-`-leading token
            // is not taken as one.
            (
                vec!["--cwd", "--profile", "pwsh"],
                CliFault::MissingValue("--cwd"),
            ),
            (vec!["--nope"], CliFault::UnknownFlag("--nope".to_owned())),
            (vec!["-x"], CliFault::UnknownFlag("-x".to_owned())),
            (
                vec!["--cwd", r"D:\a", "--cwd", r"D:\b"],
                CliFault::Repeated("--cwd"),
            ),
            (
                vec!["--profile", "pwsh", "--profile=cmd"],
                CliFault::Repeated("--profile"),
            ),
            (
                vec![r"D:\a", r"D:\b"],
                CliFault::ExtraPath(r"D:\b".to_owned()),
            ),
        ];
        for (line, expected) in cases {
            let fault = refused(&line);
            assert_eq!(fault, expected, "{line:?}");
            assert_eq!(fault.exit_code(), 2, "{line:?}");
            let notice = fault
                .notice()
                .expect("a mistake owes the caller a sentence");
            assert!(!notice.trim().is_empty(), "{line:?}");
        }
    }

    /// PIN — **a value that begins with `-` can still be given**, through the
    /// one spelling that cannot be confused with a missing one.
    ///
    /// Without this the refusal above would be a hole rather than a rule: there
    /// would be no way at all to name a folder called `-tmp`.
    #[test]
    fn the_joined_spelling_is_the_way_to_give_a_value_that_looks_like_a_flag() {
        assert_eq!(
            parsed(&[r"--cwd=-tmp"]).cwd,
            Some(PathBuf::from("-tmp")),
            "the escape hatch the separated form refuses"
        );
    }

    /// PIN (`spike-win-landing.md` §8) — **`-Embedding` is reserved, accepted
    /// and inert**, in both sigils and any case.
    ///
    /// MUTATION: delete the arm and this fails as `UnknownFlag`, which is
    /// exactly what a cold COM activation would have been answered with.
    #[test]
    fn the_reserved_com_flag_is_accepted_and_asks_for_no_place() {
        for spelling in ["-Embedding", "/Embedding", "-embedding"] {
            let request = parsed(&[spelling]);
            assert!(request.embedding, "{spelling}");
            assert!(!request.names_a_place(), "{spelling} is not a place");
        }
    }

    /// PIN — an argument this build cannot read as text is a path, not a flag.
    ///
    /// **Gated on its fixture and not on its claim** (`docs/DESIGN.md` §13.6,
    /// ticket M1-10): a lone high surrogate is a value only a Windows
    /// `OsString` can hold, so the *fixture* is Windows' even though the rule —
    /// a name this process cannot decode is still a name — is every platform's.
    /// The POSIX mirror below makes the same claim with the value its own
    /// operating system can produce.
    #[cfg(windows)]
    #[test]
    fn an_argument_that_is_not_text_is_taken_as_the_path() {
        use std::os::windows::ffi::OsStringExt;
        // A lone high surrogate: a name Windows will hand over and `to_str`
        // will refuse.
        let unreadable = OsString::from_wide(&[0x0044, 0xD800, 0x005C]);
        let request = parse(vec![unreadable.clone()]).expect("a name is not a syntax error");
        assert_eq!(request.path, Some(PathBuf::from(unreadable)));
    }

    /// PIN — the POSIX mirror of the rule above: the same claim, over the
    /// non-text value *this* family of operating systems can hand a process.
    ///
    /// A Unix argument is bytes, and bytes are not required to be UTF-8.
    /// `0xFF` is not a lead byte in any UTF-8 sequence, so `D\xFF/` is a name
    /// the kernel will hand over and `to_str` will refuse — the exact shape the
    /// surrogate has on the other side.
    ///
    /// MUTATION: read arguments through `to_string_lossy` anywhere on the path
    /// and both halves go red, because the replacement character is a different
    /// file.
    ///
    /// The second half is the joined spelling, and it is here because it is the
    /// one place `cli.rs` used to name `std::os::windows` in *production*:
    /// `value_for` splits `--cwd=<path>` off the **encoded** argument through
    /// [`bt_platform::argument_after_ascii`], so the tail arrives as the
    /// operating system spelled it. `parse` reaches that split only for an
    /// argument whose whole text decodes — a flag is ASCII and an argument this
    /// build cannot read is a positional, which is the assertion above — so the
    /// non-text tail is asked of the door directly.
    #[cfg(unix)]
    #[test]
    fn an_argument_that_is_not_text_is_taken_as_the_path_on_posix() {
        use std::os::unix::ffi::OsStringExt;
        let unreadable = OsString::from_vec(b"D\xFF/".to_vec());
        assert!(unreadable.to_str().is_none(), "the fixture is not text");
        let request = parse(vec![unreadable.clone()]).expect("a name is not a syntax error");
        assert_eq!(request.path, Some(PathBuf::from(unreadable.clone())));

        let joined = OsString::from_vec(b"--cwd=D\xFF/".to_vec());
        assert_eq!(
            bt_platform::argument_after_ascii(&joined, CWD_FLAG.len() + 1),
            unreadable,
            "the value after the sign is the bytes the kernel handed over"
        );
    }

    /// A filesystem written out as a list, so the rules below touch no disk.
    fn table(entries: &[(&str, PathKind)]) -> impl Fn(&Path) -> PathKind + use<> {
        let entries: Vec<(PathBuf, PathKind)> = entries
            .iter()
            .map(|(path, kind)| (PathBuf::from(path), *kind))
            .collect();
        move |path: &Path| {
            entries
                .iter()
                .find(|(known, _)| known == path)
                .map_or(PathKind::Absent, |(_, kind)| *kind)
        }
    }

    const PWSH: Option<usize> = Some(0);

    /// PIN — a folder that is there is where the pane opens, and nothing is
    /// refused.
    #[test]
    fn a_folder_that_exists_is_the_first_panes_place() {
        let plan = resolve(
            &parsed(&["--cwd", r"D:\Developer"]),
            PWSH,
            table(&[(r"D:\Developer", PathKind::Directory)]),
        );
        assert_eq!(plan.cwd, Some(PathBuf::from(r"D:\Developer")));
        assert_eq!(plan.profile, PWSH);
        assert_eq!(plan.preview, None);
        assert!(plan.refusals.is_empty());
        assert!(plan.wants_pane);
    }

    /// PIN (the slice's own ruling) — **a folder that is not there opens the
    /// window anyway**, at the default place, and is named exactly once.
    ///
    /// The three ways to fail it are all worse and all plausible: refuse the
    /// launch (a registry verb the user cannot edit would stop opening
    /// terminals), open silently at the default (indistinguishable from a verb
    /// that was never registered), or a message box (a modal in front of no
    /// window, for a folder that was deleted).
    ///
    /// MUTATION: drop the `refusals.push` and the assertion on the count fails;
    /// return `None` for the whole plan and `wants_pane` fails, which is the
    /// half that keeps the window opening.
    #[test]
    fn a_folder_that_is_gone_costs_the_place_and_never_the_window() {
        for line in [vec!["--cwd", r"D:\gone"], vec!["--cwd", r"D:\a\file.txt"]] {
            let plan = resolve(
                &parsed(&line),
                PWSH,
                table(&[(r"D:\a\file.txt", PathKind::File)]),
            );
            assert_eq!(plan.cwd, None, "{line:?}");
            assert!(plan.wants_pane, "{line:?} still asked for a pane");
            assert_eq!(plan.refusals.len(), 1, "{line:?}");
            assert!(
                matches!(plan.refusals[0], CliRefusal::NoSuchFolder(_)),
                "{line:?} -> {:?}",
                plan.refusals[0]
            );
            assert!(!plan.refusals[0].notice().trim().is_empty());
        }
    }

    /// PIN — **the profile slug is resolved against this build's own table**,
    /// and an id it has not got costs the shell choice and nothing else.
    ///
    /// Every id is read out of the profile table rather than written here, so
    /// a profile added, removed or renamed is covered by this test on the day it
    /// moves instead of on the day somebody remembers.
    #[test]
    fn every_profile_id_this_build_has_resolves_and_an_unknown_one_falls_to_the_default() {
        for index in 0..profiles::count() {
            let id = profiles::id(index);
            let plan = resolve(&parsed(&["--profile", &id]), PWSH, table(&[]));
            assert_eq!(plan.profile, Some(index), "{id}");
            assert!(plan.refusals.is_empty(), "{id}");
        }
        let plan = resolve(
            &parsed(&["--profile", "fish"]),
            Some(profiles::fallback_profile()),
            table(&[]),
        );
        assert_eq!(plan.profile, Some(profiles::fallback_profile()));
        assert!(plan.wants_pane);
        assert_eq!(
            plan.refusals,
            vec![CliRefusal::NoSuchProfile("fish".to_owned())]
        );
    }

    /// PIN — a bare folder is `--cwd` and a bare file is a document.
    #[test]
    fn the_positional_is_a_place_when_it_is_a_folder_and_a_document_when_it_is_a_file() {
        let machine = table(&[
            (r"D:\Developer", PathKind::Directory),
            (r"D:\Developer\notes.md", PathKind::File),
        ]);
        let plan = resolve(&parsed(&[r"D:\Developer"]), PWSH, &machine);
        assert_eq!(plan.cwd, Some(PathBuf::from(r"D:\Developer")));
        assert_eq!(plan.preview, None);
        let plan = resolve(&parsed(&[r"D:\Developer\notes.md"]), PWSH, &machine);
        assert_eq!(plan.cwd, None, "a file names a document, not a place");
        assert_eq!(plan.preview, Some(PathBuf::from(r"D:\Developer\notes.md")));
        assert!(plan.refusals.is_empty());
        let plan = resolve(&parsed(&[r"D:\nothing"]), PWSH, &machine);
        assert_eq!(plan.preview, None);
        assert_eq!(
            plan.refusals,
            vec![CliRefusal::NoSuchPath(PathBuf::from(r"D:\nothing"))]
        );
    }

    /// PIN — `--cwd` names the place; a positional folder beside it is named and
    /// dropped, and a positional *file* beside it is not.
    #[test]
    fn a_flag_and_a_positional_folder_is_a_contradiction_and_the_flag_wins() {
        let machine = table(&[
            (r"D:\a", PathKind::Directory),
            (r"D:\b", PathKind::Directory),
            (r"D:\b\x.rs", PathKind::File),
        ]);
        let plan = resolve(&parsed(&["--cwd", r"D:\a", r"D:\b"]), PWSH, &machine);
        assert_eq!(plan.cwd, Some(PathBuf::from(r"D:\a")));
        assert_eq!(
            plan.refusals,
            vec![CliRefusal::PlaceAlreadyNamed(PathBuf::from(r"D:\b"))]
        );
        let plan = resolve(&parsed(&["--cwd", r"D:\a", r"D:\b\x.rs"]), PWSH, &machine);
        assert_eq!(plan.cwd, Some(PathBuf::from(r"D:\a")));
        assert_eq!(plan.preview, Some(PathBuf::from(r"D:\b\x.rs")));
        assert!(plan.refusals.is_empty(), "a document is not a second place");

        // And the flag still wins when the flag is the broken one — see
        // `CliRefusal::PlaceAlreadyNamed`. Both are read back; neither opens.
        let plan = resolve(&parsed(&["--cwd", r"D:\gone", r"D:\b"]), PWSH, &machine);
        assert_eq!(plan.cwd, None);
        assert_eq!(
            plan.refusals,
            vec![
                CliRefusal::NoSuchFolder(PathBuf::from(r"D:\gone")),
                CliRefusal::PlaceAlreadyNamed(PathBuf::from(r"D:\b")),
            ]
        );
    }

    /// PIN — **the folder crosses into the profile's own namespace**, and a
    /// folder that cannot cross is said out loud.
    ///
    /// This is the rule a split's folder chooser already obeys
    /// (`SplitSeed::Folder`), asked at the other door: a Windows path handed to
    /// a WSL shell unconverted names nothing at all.
    ///
    /// Windows only: the WSL profile and the drive-letter crossing into `/mnt/<drive>` exist only
    /// on Windows.
    #[cfg(windows)]
    #[test]
    fn a_windows_folder_crosses_into_the_profiles_namespace_or_is_refused() {
        let wsl = profiles::index_of_id("wsl");
        let plan = resolve(
            &parsed(&["--cwd", r"D:\Developer", "--profile", "wsl"]),
            PWSH,
            table(&[(r"D:\Developer", PathKind::Directory)]),
        );
        assert_eq!(plan.profile, Some(wsl));
        assert_eq!(plan.cwd, Some(PathBuf::from("/mnt/d/Developer")));
        assert!(plan.refusals.is_empty());
        let plan = resolve(
            &parsed(&["--cwd", r"\\server\share", "--profile", "wsl"]),
            PWSH,
            table(&[(r"\\server\share", PathKind::Directory)]),
        );
        assert_eq!(plan.cwd, None);
        assert_eq!(
            plan.refusals,
            vec![CliRefusal::UnreachableFolder {
                folder: PathBuf::from(r"\\server\share"),
                profile: wsl,
            }]
        );
        assert!(!plan.refusals[0].notice().trim().is_empty());
    }

    /// RED (T-PROGRAMS-REFRESH) — **while the default is undecided, a command line's folder is
    /// kept as it was written**: the pane is the unresolved default, and its birth crosses the
    /// folder into the profile the default resolves to (and refuses it there if it must). Nothing
    /// is crossed for, or refused on behalf of, a profile nobody has decided.
    ///
    /// MUTATION (observed red): `let profile = profile?;` in the crossing — a folder named while
    /// the default is undecided is dropped instead of kept for the birth to cross.
    #[test]
    fn an_undecided_default_keeps_the_folder_as_written_for_its_birth_to_cross() {
        let plan = resolve(
            &parsed(&["--cwd", r"\\服务器\共享"]),
            None,
            table(&[(r"\\服务器\共享", PathKind::Directory)]),
        );
        assert_eq!(plan.profile, None);
        assert_eq!(plan.cwd, Some(PathBuf::from(r"\\服务器\共享")));
        assert!(plan.refusals.is_empty());
        assert!(plan.wants_pane);
    }

    /// PIN — a launch nobody passed anything to asks for nothing and refuses
    /// nothing, whatever the machine looks like.
    #[test]
    fn an_empty_request_resolves_to_a_plan_that_wants_nothing() {
        let plan = resolve(
            &CliRequest::default(),
            Some(profiles::fallback_profile()),
            table(&[]),
        );
        assert!(!plan.wants_pane);
        assert_eq!(plan.cwd, None);
        assert_eq!(plan.preview, None);
        assert_eq!(plan.profile, Some(profiles::fallback_profile()));
        assert!(plan.refusals.is_empty());
    }

    /// PIN — the usage block names every profile this build actually has.
    ///
    /// Derived from the table rather than written into the string, which is the
    /// same reason the test above walks it: a profile added with a literal list
    /// in `i18n` would ship a usage block that lies about what `--profile`
    /// takes.
    #[test]
    fn the_usage_block_lists_the_profile_ids_off_the_real_table() {
        let text = refusal_text(&CliFault::HelpAsked);
        for index in 0..profiles::count() {
            let id = profiles::id(index);
            assert!(text.contains(&id), "{} is not in the usage", id);
        }
        assert!(text.contains("--cwd"));
        assert!(text.contains("--profile"));
    }

    /// PIN — a mistake is reported *above* the usage rather than instead of it.
    #[test]
    fn a_refusal_carries_its_sentence_and_the_usage_under_it() {
        let text = refusal_text(&CliFault::UnknownFlag("--nope".to_owned()));
        assert!(text.contains("--nope"), "{text}");
        assert!(text.contains("--cwd"), "the usage is still there: {text}");
    }

    /// PIN — **`--json -` says where the payload is; every other value *is* the payload.**
    ///
    /// The two upstreams hand their payload over differently and neither can be talked out of it,
    /// so the difference lives in one word on a command line and is decided here, in a grammar,
    /// rather than by a reader guessing from a handle.
    ///
    /// MUTATION: read `-` as an inline payload and Claude Code's hook parses one byte of JSON,
    /// finds no `transcript_path` and quietly goes back to saying "Turn finished" — with nothing
    /// anywhere reporting that it failed, because a payload that does not parse is an ordinary
    /// state on this path.
    #[test]
    fn a_payload_is_either_on_the_command_line_or_on_the_handle_it_names() {
        let call = |list: &[&str]| {
            attention(args(list))
                .expect("the verb")
                .expect("a call and not a fault")
        };
        assert_eq!(
            call(&["attention", "claude-code:Stop", "--json", "-"]).payload,
            Some(AttentionPayload::Stdin)
        );
        let inline = r#"{"transcript_path":"D:\\x.jsonl"}"#;
        assert_eq!(
            call(&["attention", "codex:agent-turn-complete", "--json", inline]).payload,
            Some(AttentionPayload::Inline(inline.to_owned()))
        );
        // A call that asks for nothing gets nothing, which is every other hook this build installs.
        assert_eq!(
            call(&["attention", "claude-code:PostToolUse"]).payload,
            None
        );
        // `--json` with nothing after it is still a mistake, and `-` is still not a second event.
        assert_eq!(
            attention(args(&["attention", "claude-code:Stop", "--json"])).expect("the verb"),
            Err(AttentionFault::MissingValue(JSON_FLAG))
        );
        assert_eq!(
            call(&["attention", "claude-code:Stop", "--json", "-"]).event,
            "claude-code:Stop"
        );
    }

    fn update_trial(txn: &str, nonce: &str) -> Option<UpdateTrialArg> {
        Some(UpdateTrialArg {
            txn: txn.to_owned(),
            nonce: nonce.to_owned(),
        })
    }

    /// RED (U-12) — **`--update-trial <txn> <nonce>` is two values on an
    /// ordinary launch, kept as given, and is refused like any other flag when
    /// either is missing or it is given twice.**
    ///
    /// The frozen v1 spelling (F-8): the applier starts the trial with exactly
    /// these three arguments. The trial is an ordinary start in every other
    /// respect, so the rest of the line keeps its meaning.
    ///
    /// MUTATION: take only one value in the `UPDATE_TRIAL_FLAG` arm (the nonce
    /// becomes the positional path).
    #[test]
    fn the_trial_word_takes_two_values_on_an_ordinary_launch() {
        let txn = "7a".repeat(16);
        let nonce = "5c".repeat(32);
        let request = parsed(&["--update-trial", &txn, &nonce, "--cwd", "D:\\x"]);
        assert_eq!(request.update_trial, update_trial(&txn, &nonce));
        assert_eq!(request.cwd, Some(PathBuf::from("D:\\x")));
        assert_eq!(request.path, None);
        assert_eq!(parsed(&[]).update_trial, None);
        assert_eq!(
            refused(&["--update-trial", &txn]),
            CliFault::MissingValue(UPDATE_TRIAL_FLAG)
        );
        assert_eq!(
            refused(&["--update-trial", &txn, "--tab"]),
            CliFault::MissingValue(UPDATE_TRIAL_FLAG)
        );
        assert_eq!(
            refused(&[
                "--update-trial",
                &txn,
                &nonce,
                "--update-trial",
                &txn,
                &nonce
            ]),
            CliFault::Repeated(UPDATE_TRIAL_FLAG)
        );
        assert_eq!(
            refused(&[&format!("--update-trial={txn}"), &nonce]),
            CliFault::UnknownFlag(format!("--update-trial={txn}"))
        );
    }

    /// RED (U-29) — **`--update-failed <journal>` is one value on an ordinary
    /// launch, first on the line or anywhere before `--`, kept as given, and
    /// refused like any other flag when the value is missing or the word is
    /// given twice.**
    ///
    /// The rollback writes `--update-failed <journal>` and then the command
    /// line of the start that handed itself over, verbatim: the rest of the
    /// line keeps its meaning.
    ///
    /// MUTATION: drop the `UPDATE_FAILED_FLAG` arm of `parse` (the word is an
    /// unknown flag).
    #[test]
    fn the_failed_word_takes_the_journal_on_an_ordinary_launch() {
        let journal = "/Applications/.Folio.app.folio-update/journal.json";
        let request = parsed(&["--update-failed", journal, "--cwd", "/x", "--", "-a"]);
        assert_eq!(request.update_failed, Some(PathBuf::from(journal)));
        assert_eq!(request.cwd, Some(PathBuf::from("/x")));
        assert_eq!(request.path, Some(PathBuf::from("-a")));
        assert_eq!(parsed(&[]).update_failed, None);
        assert_eq!(
            refused(&["--update-failed"]),
            CliFault::MissingValue(UPDATE_FAILED_FLAG)
        );
        assert_eq!(
            refused(&["--update-failed", "--tab"]),
            CliFault::MissingValue(UPDATE_FAILED_FLAG)
        );
        assert_eq!(
            refused(&["--update-failed", journal, "--update-failed", journal]),
            CliFault::Repeated(UPDATE_FAILED_FLAG)
        );
        assert_eq!(update_door(args(&["--update-failed", journal])), None);
    }

    /// RED (0.4.8 E4) — **`--update-journal-held <error>` is one value, kept
    /// as given (a refusal in the system's own language), and refused like
    /// any other flag when the value is missing or the word is given twice.**
    ///
    /// MUTATION: drop the `UPDATE_JOURNAL_HELD_FLAG` arm of `parse` (the word
    /// is an unknown flag).
    #[test]
    fn the_journal_held_word_takes_the_refusal_as_given() {
        let journal = r"C:\Folio 终端\.folio-update\journal.json";
        let refusal = "拒绝访问。 (os error 5)";
        let request = parsed(&[
            "--update-failed",
            journal,
            "--update-journal-held",
            refusal,
            "--tab",
        ]);
        assert_eq!(request.update_journal_held.as_deref(), Some(refusal));
        assert_eq!(request.update_failed, Some(PathBuf::from(journal)));
        assert!(request.tab);
        assert_eq!(parsed(&[]).update_journal_held, None);
        assert_eq!(
            refused(&["--update-journal-held"]),
            CliFault::MissingValue(UPDATE_JOURNAL_HELD_FLAG)
        );
        assert_eq!(
            refused(&[
                "--update-journal-held",
                refusal,
                "--update-journal-held",
                refusal
            ]),
            CliFault::Repeated(UPDATE_JOURNAL_HELD_FLAG)
        );
    }

    /// RED (T-UPDATE-MOVE-HELD-RETRY) — **`--update-held-file <name>` is one
    /// value, kept as given, beside `--update-journal-held`, and refused like
    /// any other flag when the value is missing or the word is given twice.**
    ///
    /// MUTATIONS: drop the `UPDATE_HELD_FILE_FLAG` arm of `parse` (the word
    /// is an unknown flag); drop the unpaired check at the end of `parse` (the
    /// name alone is taken and silently dropped by the start).
    #[test]
    fn the_held_file_word_takes_the_member_s_name_as_given() {
        let journal = r"C:\Folio 终端\.folio-update\journal.json";
        let refusal = "另一个程序正在使用此文件，进程无法访问。 (os error 32)";
        let request = parsed(&[
            "--update-failed",
            journal,
            "--update-journal-held",
            refusal,
            "--update-held-file",
            "folio.exe",
            "--tab",
        ]);
        assert_eq!(request.update_journal_held.as_deref(), Some(refusal));
        assert_eq!(request.update_held_file.as_deref(), Some("folio.exe"));
        assert!(request.tab);
        assert_eq!(parsed(&[]).update_held_file, None);
        assert_eq!(
            refused(&["--update-held-file"]),
            CliFault::MissingValue(UPDATE_HELD_FILE_FLAG)
        );
        assert_eq!(
            refused(&[
                "--update-held-file",
                "folio.exe",
                "--update-held-file",
                "folio.exe"
            ]),
            CliFault::Repeated(UPDATE_HELD_FILE_FLAG)
        );
        // Alone, it is refused by name — never dropped.
        assert_eq!(
            refused(&[
                "--update-failed",
                journal,
                "--update-held-file",
                "folio.exe"
            ]),
            CliFault::Unpaired {
                flag: UPDATE_HELD_FILE_FLAG,
                needs: UPDATE_JOURNAL_HELD_FLAG,
            }
        );
    }

    /// RED (U-28) — **`--update-apply` takes exactly the home, the
    /// transaction and the nonce, and the hand-over writes exactly that
    /// line.**
    ///
    /// The applier is the rescue clone, which cannot find its installation
    /// home from its own path alone on macOS (`Home::of_rescue_named` needs
    /// it named, as `--update-recover <home>` does); O knows all three when it
    /// hands over. A missing, extra or flag-shaped word is the usage line.
    ///
    /// MUTATION: in `update_door`, accept the `Apply` arm with any number of
    /// words (take the first three).
    #[test]
    fn the_apply_door_takes_the_home_the_transaction_and_the_nonce() {
        let (home, txn, nonce) = (
            "/Applications/.Folio.app.folio-update",
            "7a".repeat(16),
            "44".repeat(32),
        );
        let expected = UpdateDoor::Apply {
            home: PathBuf::from(home),
            txn: txn.clone(),
            nonce: nonce.clone(),
        };
        assert_eq!(
            update_door(args(&["--update-apply", home, &txn, &nonce])),
            Some(Ok(expected.clone()))
        );
        let written = crate::update_handoff::apply_command_line(
            Path::new(home),
            crate::update_txn::TxnId::parse(&txn).unwrap(),
            &crate::update_txn::Nonce::parse(&nonce).unwrap(),
        );
        assert_eq!(update_door(written), Some(Ok(expected)));
        for line in [
            vec!["--update-apply"],
            vec!["--update-apply", home, &txn],
            vec!["--update-apply", home, &txn, &nonce, "extra"],
            vec!["--update-apply", "--cwd", &txn, &nonce],
        ] {
            assert_eq!(
                update_door(args(&line)),
                Some(Err(UPDATE_APPLY_USAGE)),
                "{line:?}"
            );
        }
    }

    /// RED (U-26) — **`--update-recover` takes the installation home as an
    /// optional first word: the macOS LaunchAgent names it, the Windows `Run`
    /// value does not.**
    ///
    /// F-3: the plist runs the rescue executable with `--update-recover
    /// <home>`; F-2: the `Run` value's command is `"<rescue>" --update-recover`
    /// and the rescue build finds the journal from its own path. Both lines
    /// open the same door, and a home may be followed by `--then-launch`.
    ///
    /// MUTATION: in `update_door`, take no home (drop the `take_if`).
    #[test]
    fn the_recovery_door_takes_a_home_or_derives_one() {
        let home = "/Applications/.Folio.app.folio-update";
        assert_eq!(
            update_door(args(&["--update-recover", home])),
            Some(Ok(UpdateDoor::Recover {
                home: Some(PathBuf::from(home)),
                then_launch: None,
                handed_back: None,
            }))
        );
        assert_eq!(
            update_door(args(&[
                "--update-recover",
                home,
                "--then-launch",
                "--cwd",
                "/x"
            ])),
            Some(Ok(UpdateDoor::Recover {
                home: Some(PathBuf::from(home)),
                then_launch: Some(args(&["--cwd", "/x"])),
                handed_back: None,
            }))
        );
        assert_eq!(
            update_door(args(&["--update-recover"])),
            Some(Ok(UpdateDoor::Recover {
                home: None,
                then_launch: None,
                handed_back: None,
            }))
        );
        assert_eq!(
            update_door(args(&[
                "--update-recover",
                home,
                "--from-trial",
                "940:133:unready"
            ])),
            Some(Ok(UpdateDoor::Recover {
                home: Some(PathBuf::from(home)),
                then_launch: None,
                handed_back: Some(HandedBack {
                    process: bt_platform::install_flip::Running {
                        pid: 940,
                        started: 133,
                    },
                    ready: false,
                }),
            }))
        );
        assert_eq!(
            update_door(args(&["--update-recover", home, "extra"])),
            Some(Err(UPDATE_RECOVER_USAGE))
        );
    }

    /// RED (U-37, design revision (h) H.4 A1) — **`--from-trial` is the
    /// recovery door's third kind of line: after the home, one exact word
    /// `<pid>:<started>:<ready|unready>`, and nothing after it — never beside
    /// `--then-launch` (a hand-back is logon-shaped: nobody's start rides on
    /// it), never twice, never out of its place, never a malformed identity.**
    ///
    /// Codex's review of `153f7cb2`, finding 2: the mixed line was accepted and
    /// gave one input two meanings — an exact trial to stop and a person's start
    /// to deliver.
    ///
    /// MUTATION: in `update_door`, accept `--then-launch` after `--from-trial`.
    #[test]
    fn the_from_trial_word_stands_alone_and_exact() {
        let home = "/Applications/.Folio.app.folio-update";
        let handed = |pid: u32, started: u64, ready: bool| {
            Some(HandedBack {
                process: bt_platform::install_flip::Running { pid, started },
                ready,
            })
        };
        for (line, expected) in [
            (
                args(&["--update-recover", "--from-trial", "940:133:ready"]),
                Some(Ok(UpdateDoor::Recover {
                    home: None,
                    then_launch: None,
                    handed_back: handed(940, 133, true),
                })),
            ),
            (
                args(&[
                    "--update-recover",
                    home,
                    "--from-trial",
                    "7:18446744073709551615:unready",
                ]),
                Some(Ok(UpdateDoor::Recover {
                    home: Some(PathBuf::from(home)),
                    then_launch: None,
                    handed_back: handed(7, u64::MAX, false),
                })),
            ),
        ] {
            assert_eq!(update_door(line.clone()), expected, "{line:?}");
        }
        for refused in [
            // The mixed line.
            &[
                "--update-recover",
                "--from-trial",
                "940:133:ready",
                "--then-launch",
                "--cwd",
                "x",
            ][..],
            &[
                "--update-recover",
                home,
                "--from-trial",
                "940:133:unready",
                "--then-launch",
            ][..],
            // Malformed identities.
            &["--update-recover", "--from-trial"][..],
            &["--update-recover", "--from-trial", "940:133"][..],
            &["--update-recover", "--from-trial", "940"][..],
            &["--update-recover", "--from-trial", "x:133:ready"][..],
            &["--update-recover", "--from-trial", "940:y:ready"][..],
            &["--update-recover", "--from-trial", "940:133:maybe"][..],
            &["--update-recover", "--from-trial", "940:133:ready:extra"][..],
            &["--update-recover", "--from-trial", "-1:133:ready"][..],
            &["--update-recover", "--from-trial", ""][..],
            // Repeated, or out of its place.
            &[
                "--update-recover",
                "--from-trial",
                "940:133:ready",
                "--from-trial",
                "941:1:ready",
            ][..],
            &["--update-recover", "--from-trial", "940:133:ready", home][..],
            &[
                "--update-recover",
                "--then-launch",
                "--from-trial",
                "940:133:ready",
            ][..],
        ] {
            let line = args(refused);
            let answer = update_door(line.clone());
            if refused.get(1) == Some(&"--then-launch") {
                // After `--then-launch` everything is another start's line,
                // verbatim: the word is not the door's there.
                assert!(
                    matches!(
                        &answer,
                        Some(Ok(UpdateDoor::Recover {
                            handed_back: None,
                            then_launch: Some(_),
                            ..
                        }))
                    ),
                    "{line:?}: {answer:?}"
                );
                continue;
            }
            assert_eq!(answer, Some(Err(UPDATE_RECOVER_USAGE)), "{line:?}");
        }
        assert!(
            UPDATE_RECOVER_USAGE
                .contains("--from-trial <pid>:<started>:<ready|unready> | --then-launch")
        );
    }

    /// RED (U-12) — **the line an ordinary start hands itself to the rescue
    /// build with is the line the rescue door reads back, the handed command
    /// line verbatim; and the two rescue doors open on the first word only.**
    ///
    /// `--then-launch` is the rescue build's to read (the recovery door, U-22):
    /// it starts the installed Folio with those arguments once the transaction
    /// is finished, so that Folio receives the original line and never this
    /// word. What the ordinary start owns is writing it, and the two halves are
    /// pinned together here. An ordinary launch that carries the word is a
    /// line nothing writes, and is refused as an unknown flag.
    ///
    /// MUTATION: in `update_door`, stop the `--then-launch` arm at the first
    /// argument that begins with `--` (the handed `--cwd` is lost).
    #[test]
    fn the_rescue_line_carries_the_handed_command_line_verbatim() {
        let handed = args(&["--cwd", "D:\\x", "--", "--not-a-flag", "--then-launch"]);
        let line = recover_command_line(None, &handed);
        assert_eq!(
            &line[..2],
            &args(&["--update-recover", "--then-launch"])[..]
        );
        assert_eq!(
            update_door(line),
            Some(Ok(UpdateDoor::Recover {
                home: None,
                then_launch: Some(handed.clone()),
                handed_back: None,
            }))
        );
        assert_eq!(
            update_door(recover_command_line(None, &[])),
            Some(Ok(UpdateDoor::Recover {
                home: None,
                then_launch: Some(Vec::new()),
                handed_back: None,
            }))
        );
        let home = Path::new("/Applications/.Folio.app.folio-update");
        assert_eq!(
            update_door(recover_command_line(Some(home), &handed)),
            Some(Ok(UpdateDoor::Recover {
                home: Some(home.to_path_buf()),
                then_launch: Some(handed.clone()),
                handed_back: None,
            }))
        );
        assert_eq!(
            update_door(args(&["--update-recover"])),
            Some(Ok(UpdateDoor::Recover {
                home: None,
                then_launch: None,
                handed_back: None,
            }))
        );
        assert_eq!(
            update_door(args(&["--update-recover", "--cwd", "D:\\x"])),
            Some(Err(UPDATE_RECOVER_USAGE))
        );
        assert_eq!(
            update_door(args(&["--update-apply", "anything"])),
            Some(Err(UPDATE_APPLY_USAGE))
        );
        assert_eq!(update_door(args(&[])), None);
        assert_eq!(
            update_door(args(&["--cwd", "D:\\x", "--update-recover"])),
            None
        );
        assert_eq!(
            refused(&["--then-launch", "--cwd", "D:\\x"]),
            CliFault::UnknownFlag("--then-launch".to_owned())
        );
        assert_eq!(
            update_door_refusal(None),
            "--update-apply is not in this build yet."
        );
        assert_eq!(
            update_door_refusal(Some(UPDATE_RECOVER_USAGE)),
            UPDATE_RECOVER_USAGE
        );
    }

    /// RED (U-30b) — **`--update-feed <file-URL>` is one value on an ordinary
    /// start, and the verbs that never open a window refuse it.**
    ///
    /// The flag says where this process's update check and download read
    /// from; a process with no window has neither. The rescue build's two
    /// doors (the trial, the applier and recovery need no feed — the download
    /// happened at Prepare), the agents' doorbell and the uninstall hook each
    /// have a grammar with no room for it, and each answers the line with its
    /// own refusal rather than running with the word dropped. A line handed
    /// over after `--then-launch` is another start's and carries it verbatim.
    ///
    /// MUTATION: drop the `UPDATE_FEED_FLAG` arm of `parse` (the word is an
    /// unknown flag); or let `update_door` skip a word it does not know.
    #[test]
    fn the_flag_is_refused_on_the_no_window_verbs() {
        let url = "file:///C:/feed/";
        let request = parsed(&["--update-feed", url, "--cwd", "/x"]);
        assert_eq!(request.update_feed.as_deref(), Some(url));
        assert_eq!(request.cwd, Some(PathBuf::from("/x")));
        assert_eq!(parsed(&[]).update_feed, None);
        assert_eq!(
            refused(&["--update-feed"]),
            CliFault::MissingValue(UPDATE_FEED_FLAG)
        );
        assert_eq!(
            refused(&["--update-feed", "--tab"]),
            CliFault::MissingValue(UPDATE_FEED_FLAG)
        );
        assert_eq!(
            refused(&["--update-feed", url, "--update-feed", url]),
            CliFault::Repeated(UPDATE_FEED_FLAG)
        );

        let (txn, nonce) = ("a".repeat(32), "b".repeat(64));
        assert_eq!(
            update_door(args(&[
                "--update-apply",
                "H",
                &txn,
                &nonce,
                "--update-feed",
                url
            ])),
            Some(Err(UPDATE_APPLY_USAGE))
        );
        assert_eq!(
            update_door(args(&["--update-recover", "--update-feed", url])),
            Some(Err(UPDATE_RECOVER_USAGE))
        );
        assert_eq!(
            update_door(args(&["--update-recover", "H", "--update-feed", url])),
            Some(Err(UPDATE_RECOVER_USAGE))
        );
        assert_eq!(
            update_door(args(&[
                "--update-recover",
                "--then-launch",
                "--update-feed",
                url
            ])),
            Some(Ok(UpdateDoor::Recover {
                home: None,
                then_launch: Some(args(&["--update-feed", url])),
                handed_back: None,
            })),
            "a handed-over line is another start's, verbatim"
        );
        assert!(matches!(
            attention(args(&[
                "attention",
                "claude-code:Stop",
                "--update-feed",
                url
            ])),
            Some(Err(_))
        ));
        assert!(matches!(
            uninstall_cleanup(args(&["--uninstall-cleanup", "--update-feed", url])),
            Some(Err(_))
        ));
    }

    /// RED (T-UNINSTALL-UX round 2, mutation `accept_private_door_tail`) — the
    /// native remover door is internal and undocumented, with exact routing:
    /// one word only, with neither a value nor another public verb. Exactness
    /// is not caller or plan authentication.
    #[test]
    fn the_native_remover_door_accepts_only_its_exact_word() {
        assert!(uninstall_remove(args(&["--uninstall-remove"])));
        for refused in [
            &[][..],
            &["--uninstall-remove=1"],
            &["--uninstall-remove", "--remove-data"],
            &["--uninstall"],
        ] {
            assert!(!uninstall_remove(args(refused)), "{refused:?}");
        }
    }
}
