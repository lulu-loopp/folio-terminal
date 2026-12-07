//! One non-interactive cleanup door. Ownership stays with each writer.
//! The inventory is executable data; historical locations are discovery, never ownership.
use crate::carry_pass::{CarryCheck, CarryRule};
use crate::install_channel::Manager;
use crate::update_trial::Writer;
use crate::{
    attention_ownership::{Decision, Outcome},
    i18n::{Lang, Text},
    shell_integration::profile_marks::Marks,
    update_apply::{WaitClock, WallClock},
};
use bt_platform::HostPlatform;
use bt_platform::admission::WorkerCtx;
use bt_platform::deferred_removal::{
    FailureWords, FileIdentity, Item, NoRoom, Removal, RemoverStart, Room, WaitFor,
};
use bt_platform::install_flip::Running;
use std::{
    ffi::OsString,
    fs, io,
    path::{Path, PathBuf},
    sync::Mutex,
    time::Duration,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    PerCopy,
    PerAccount,
    Data,
}
/// **Where a data row lives: a directory the operating system names, never Folio.**
///
/// Every variant is a head the system (or the account, through the system's own variable)
/// names, and every row's relative path is wholly Folio's name below it. `Scope::resolve`
/// resolves the head and never the relative part: a link above the head is the machine's
/// own layout (macOS's `/var` → `private/var`), a link in the relative part is somebody's
/// plant under a Folio name, and the door refuses only the second.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Base {
    /// `%APPDATA%`.
    Roaming,
    /// `%LOCALAPPDATA%`.
    Local,
    /// `~/Library/<folder>` on macOS: the home, and a folder of the Library that macOS names.
    Library(&'static str),
    /// The system's temporary directory (`std::env::temp_dir`; the clipboard staging
    /// folder's is `bt_platform::instance::temporary_directory`'s parent).
    Temp,
    /// `$XDG_DATA_HOME`, or `~/.local/share`, which the XDG base-directory rule names.
    Xdg,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Remover {
    Profiles,
    PsReadLine,
    Agent(usize),
    /// Folio's MCP entry in an agent's configuration (0.5.0 T-05-REGISTRATION; MCN §9), by its
    /// index in `mcp_registration::McpAgent::ALL`.
    McpEntry(usize),
    Explorer,
    Toast,
    /// The update's entrance at logon (U-22): `HKCU\...\Run\FolioUpdate-*`.
    Entrance,
    /// The switch's sign-in entry (0.4.10 plan row 22a): `HKCU\...\Run\Folio` and Windows' own
    /// Startup-apps switch of the same name.
    StartAtSignIn,
    /// **The connectors' secrets** (0.5.0 ticket T-05-SECRET-STORE; MCN §9): every value of
    /// `bt_platform::secret_store` — the DPAPI blobs in the data folder's `secrets` on Windows,
    /// the Keychain items of Folio's service on macOS — removed on every run, `--purge` or not.
    Secrets,
    Absent,
    RecoverySnapshots,
    RuntimeClaims,
    /// macOS: every update entrance in `~/Library/LaunchAgents`, by the
    /// entrance door's own name shape (`bt_platform::launch_agent::sweep`).
    UpdateEntrances,
    /// macOS: this bundle's installation home beside it (`update_txn::Home`).
    UpdateHome,
    /// The temporary folder of the update transaction this copy's journal
    /// names (`update_trial::temp_folder`).
    TrialFolder,
    Data(HostPlatform, Base, &'static str),
    /// The native remover's per-user folder, `Scope::remover_home`.
    Staging,
    /// **Removed by something other than this door** (0.4.10 plan row 68a, R-B of 2026-11-07):
    /// with the program's own files the program row hands on (on Windows, the update home in the
    /// install folder — its journal, lock and receipts; the Services entry in the macOS bundle),
    /// with the process that made it (the restart registration), or kept by the system (the
    /// notification permission). The door prints no row of it, so its output is what it was
    /// before these rows were listed.
    OutsideTheDoor,
}
impl Remover {
    /// **A data mark's root on `platform`**: its base and the part Folio names,
    /// or `None` where the mark is no data root — another platform's root (a
    /// temporary-folder root is every platform's) or not a data mark at all.
    /// The door resolves, purges and prints a data row only where this answers.
    fn data_root_on(self, platform: HostPlatform) -> Option<(Base, &'static str)> {
        match self {
            Self::Data(host, base, relative) if host == platform || base == Base::Temp => {
                Some((base, relative))
            }
            _ => None,
        }
    }
}
#[derive(Clone, Copy)]
struct Mark {
    /// The mark's key, in the words `--uninstall-cleanup` has always printed.
    name: &'static str,
    /// The same words as a row of the table, so the door can say them in the
    /// settings' language (T-UNINSTALL-UX); the English column is `name`.
    says: Text,
    kind: Kind,
    remover: Remover,
    writer: &'static str,
    /// **How an update brings it to this build's form** (0.4.10 plan row 68a, R1): never empty,
    /// one rule per thing the row holds. Held to the update trial's writers and the carry pass by
    /// `uninstall_tests::every_owned_thing_says_how_an_update_carries_it`.
    carry: &'static [CarryRule],
}

/// **What brings a data folder's documents forward** (0.4.10 plan row 68a): every document's
/// migration chain, and the two integration records' versioned reads.
const DATA_FOLDER_READERS: &[&str] = &[
    "../bt-persist/src/migrate.rs:parse_document",
    "shell_integration/profile_marks.rs:Marks::read",
    "shell_integration/profile_marks.rs:ProfileFiles::read",
    "mcp_registration.rs:EntryRecord::read",
];

/// **A data folder's refused copies, the newest three of each document kept** (0.4.10 plan row
/// 68f, R1 of 2026-11-14): retired by the carry pass, held during a trial with the copies
/// themselves.
const DATA_FOLDER_REFUSED_COPIES: CarryRule = CarryRule::KeptNewest {
    check: CarryCheck::RejectedCopies,
    writer: Writer::RefusedCopies,
    keep: 3,
};

/// **The update trial's writers that hold a data folder's writes** (0.4.10 plan row 68a).
const DATA_FOLDER_WRITERS: &[Writer] = &[
    Writer::DataFolder,
    Writer::RefusedCopies,
    Writer::Session,
    Writer::Settings,
    Writer::Keybindings,
    Writer::Profiles,
    Writer::Pins,
    Writer::Grants,
    Writer::UpdateCheck,
    Writer::RecoveredAnnouncement,
];

// No sound syntax-only test can infer the destination of arbitrary Path arguments or OS
// framework writes. The source guard pins these named owners and the archive manifest.
const INVENTORY: &[Mark] = &[
    Mark {
        name: "PowerShell profiles",
        says: Text::CleanupMarkProfiles,
        kind: Kind::PerAccount,
        remover: Remover::Profiles,
        // Enable's line, and the carry pass's member that brings an older Folio's line forward to it
        // (row 68c).
        writer: "shell_integration/profile_runtime.rs:install_recorded;shell_integration/profile_runtime.rs:carry_profile_lines",
        // Folio's own old line forms, brought to the guarded one by 68c (R2); the guarded line
        // names the data folder's script, which row "Roaming data" carries.
        carry: &[CarryRule::OwnerChecked {
            check: CarryCheck::ProfileLines,
            writer: Writer::ProfileMigration,
        }],
    },
    Mark {
        name: "PSReadLine module",
        says: Text::CleanupMarkPsReadLine,
        kind: Kind::PerAccount,
        remover: Remover::PsReadLine,
        // The copy Folio 0.1.0–0.4.7 wrote into Documents (`psreadline::install_recorded`,
        // retired by T-INTEGRATION-INJECT-2-BUILD): nothing writes it any more, and the uninstall
        // still removes what an earlier Folio left (owner ruling Q4).
        writer: "none (Folio 0.1.0-0.4.7's psreadline.rs:install_recorded, retired)",
        carry: &[CarryRule::Retired {
            ruling: "owner ruling Q4, 2026-10-15; kept by R3, 2026-11-04",
        }],
    },
    Mark {
        name: "Claude Code hooks",
        says: Text::CleanupMarkClaude,
        kind: Kind::PerCopy,
        remover: Remover::Agent(0),
        writer: "attention_hooks.rs:apply_at",
        carry: &[CarryRule::OwnerChecked {
            check: CarryCheck::AgentHooks(0),
            writer: Writer::AgentHooksRepair,
        }],
    },
    Mark {
        name: "Codex hooks",
        says: Text::CleanupMarkCodex,
        kind: Kind::PerCopy,
        remover: Remover::Agent(1),
        writer: "attention_codex.rs:apply_at",
        carry: &[CarryRule::OwnerChecked {
            check: CarryCheck::AgentHooks(1),
            writer: Writer::AgentHooksRepair,
        }],
    },
    Mark {
        name: "Copilot hooks",
        says: Text::CleanupMarkCopilot,
        kind: Kind::PerCopy,
        remover: Remover::Agent(2),
        writer: "attention_copilot.rs:apply_at",
        carry: &[CarryRule::OwnerChecked {
            check: CarryCheck::AgentHooks(2),
            writer: Writer::AgentHooksRepair,
        }],
    },
    // Folio's MCP entry, one mark per agent (MCN §9): taken out by the same edit that writes it,
    // with the same check — every value of `.claude.json` outside Folio's key kept, every byte of
    // `config.toml` outside Folio's table. The marks live here, never as a comment in the agent's
    // file.
    Mark {
        name: "Claude Code MCP entry",
        says: Text::CleanupMarkMcpClaude,
        kind: Kind::PerCopy,
        remover: Remover::McpEntry(0),
        writer: "mcp_registration.rs:apply_at;mcp_registration.rs:apply_resolved",
        // A moved copy's entry and this copy's drifted one, repaired by the carry pass's member,
        // held during a trial with the hooks' repair.
        carry: &[CarryRule::OwnerChecked {
            check: CarryCheck::McpEntry(0),
            writer: Writer::AgentHooksRepair,
        }],
    },
    Mark {
        name: "Codex MCP entry",
        says: Text::CleanupMarkMcpCodex,
        kind: Kind::PerCopy,
        remover: Remover::McpEntry(1),
        writer: "mcp_registration.rs:apply_at;mcp_registration.rs:apply_resolved",
        carry: &[CarryRule::OwnerChecked {
            check: CarryCheck::McpEntry(1),
            writer: Writer::AgentHooksRepair,
        }],
    },
    Mark {
        name: "Explorer registrations",
        says: Text::CleanupMarkExplorer,
        kind: Kind::PerCopy,
        remover: Remover::Explorer,
        writer: "context_menu.rs:apply;context_menu.rs:reassert_in;explorer_menu.rs:request;explorer_menu.rs:probe_at_start",
        // Both moved into the pass together by 68b (R-C of 2026-11-07), held for the trial's
        // commit by one writer.
        carry: &[
            CarryRule::OwnerChecked {
                check: CarryCheck::ExplorerPackage,
                writer: Writer::ExplorerRepair,
            },
            CarryRule::OwnerChecked {
                check: CarryCheck::ExplorerClassic,
                writer: Writer::ExplorerRepair,
            },
        ],
    },
    Mark {
        name: "Toast identity",
        says: Text::CleanupMarkToast,
        kind: Kind::PerAccount,
        remover: Remover::Toast,
        writer: "../bt-platform/src/lib.rs:Notifier::new;../bt-platform/src/lib.rs:Notifier::register_identity",
        carry: &[CarryRule::Identity {
            held: Some(Writer::ToastIdentity),
        }],
    },
    Mark {
        name: "Update entrance",
        says: Text::CleanupMarkEntrance,
        kind: Kind::PerCopy,
        remover: Remover::Entrance,
        writer: "../bt-platform/src/logon_hook.rs:arm_in",
        // Retired with its transaction; one whose rescue program is gone is swept at start (68b,
        // R5 of 2026-11-04).
        carry: &[
            CarryRule::Transaction,
            CarryRule::OwnerChecked {
                check: CarryCheck::UpdateOrphans,
                writer: Writer::OrphanSweep,
            },
        ],
    },
    Mark {
        name: "Start-menu shortcut",
        says: Text::CleanupMarkStartMenu,
        kind: Kind::PerAccount,
        remover: Remover::Absent,
        writer: "none (no shortcut writer)",
        carry: &[CarryRule::Absent],
    },
    Mark {
        name: "Autostart / login item",
        says: Text::CleanupMarkAutostart,
        // One entry per account, naming a copy: on an account that never pressed the switch the
        // door's line is today's `not present`.
        kind: Kind::PerAccount,
        remover: Remover::StartAtSignIn,
        writer: "start_at_sign_in.rs:press_sign_in_in;start_at_sign_in.rs:carry_sign_in_in;../bt-platform/src/sign_in_entry.rs:write_entry_in",
        // The switch's entry (row 22a, R12); a copy that moved is re-pointed by the carry pass,
        // held for the trial's commit by its own writer (R7).
        carry: &[CarryRule::OwnerChecked {
            check: CarryCheck::StartAtSignIn,
            writer: Writer::StartAtSignIn,
        }],
    },
    Mark {
        name: "Quake / global hotkeys",
        says: Text::CleanupMarkHotkeys,
        kind: Kind::PerAccount,
        remover: Remover::Absent,
        writer: "../bt-platform/src/hotkey.rs:register (process lifetime)",
        carry: &[CarryRule::Process { held: None }],
    },
    // The connectors' secrets (0.5.0 ticket T-05-SECRET-STORE; MCN §9): removed by every run of
    // the door, with or without `--purge` — a token left behind is worse than a sign-in lost.
    // The account's, not a copy's: the data folder every copy shares holds the Windows blobs, and
    // the Keychain matches the signature, not the path.
    Mark {
        name: "Connector secrets",
        says: Text::CleanupMarkSecrets,
        kind: Kind::PerAccount,
        remover: Remover::Secrets,
        writer: "../bt-platform/src/secret_store.rs:SecretStore::store_secret",
        // Found by its key in the store every copy of the account shares, and read by the one
        // reader every build has; no start writes it, so no trial writer holds it.
        carry: &[CarryRule::Document {
            readers: &["../bt-platform/src/secret_store.rs:SecretStore::fetch_secret"],
            writers: &[],
        }],
    },
    Mark {
        name: "Roaming data",
        says: Text::CleanupMarkRoaming,
        kind: Kind::Data,
        remover: Remover::Data(HostPlatform::Windows, Base::Roaming, "Folio"),
        // The agent action log is in the data folder and goes with it, with `--purge` only (L2;
        // RS §4; MCN §9): no ordinary uninstall removes it.
        writer: "persist.rs:storage_location;action_log_file.rs:ActionLogWriter::append_action_record;action_log_file.rs:ActionLogWriter::hold_folder;action_log_file.rs:ActionLogWriter::hold_room",
        carry: &[
            CarryRule::Document {
                readers: DATA_FOLDER_READERS,
                writers: DATA_FOLDER_WRITERS,
            },
            DATA_FOLDER_REFUSED_COPIES,
            CarryRule::BuildBytes(Writer::PowerShellScript),
            CarryRule::BuildBytes(Writer::BashScript),
            CarryRule::BuildBytes(Writer::ZshScripts),
        ],
    },
    Mark {
        name: "Legacy data",
        says: Text::CleanupMarkLegacy,
        kind: Kind::Data,
        remover: Remover::Data(HostPlatform::Windows, Base::Roaming, "BetterTerminal"),
        writer: "persist.rs:storage_location",
        carry: &[CarryRule::Document {
            readers: &["persist.rs:relocate"],
            writers: &[Writer::DataFolderMove],
        }],
    },
    Mark {
        name: "Local data (including WebView2)",
        says: Text::CleanupMarkLocal,
        kind: Kind::Data,
        remover: Remover::Data(HostPlatform::Windows, Base::Local, "Folio"),
        // WebView2's profile, and Folio's PSReadLine module for Windows PowerShell panes
        // (`psmodules\<artefact>`, T-INTEGRATION-INJECT-2-BUILD), which the run takes whole.
        writer: "webhost.rs:user_data_folder_in;shell_integration.rs:install_psreadline_module_at",
        carry: &[
            // WebView2's profile, in the engine's own format, found by name.
            CarryRule::Document {
                readers: &["webhost.rs:user_data_folder_in"],
                writers: &[],
            },
            CarryRule::BuildBytes(Writer::PsReadLineModule),
        ],
    },
    Mark {
        name: "Application Support",
        says: Text::CleanupMarkApplicationSupport,
        kind: Kind::Data,
        remover: Remover::Data(
            HostPlatform::MacOs,
            Base::Library("Application Support"),
            "Folio",
        ),
        writer: "persist.rs:storage_location;webhost.rs:web_engine_folder;update_homes.rs:record_update_home;action_log_file.rs:ActionLogWriter::append_action_record;action_log_file.rs:ActionLogWriter::hold_folder;action_log_file.rs:ActionLogWriter::hold_room",
        carry: &[
            CarryRule::Document {
                readers: DATA_FOLDER_READERS,
                writers: DATA_FOLDER_WRITERS,
            },
            DATA_FOLDER_REFUSED_COPIES,
            // The record of the update homes this account's copies made, read at its version
            // and rewritten by the carry pass's home sweep, held during a trial (row 68e).
            CarryRule::Document {
                readers: &["update_homes.rs:UpdateHomesRecord::read"],
                writers: &[Writer::OrphanSweep],
            },
            CarryRule::BuildBytes(Writer::PowerShellScript),
            CarryRule::BuildBytes(Writer::BashScript),
            CarryRule::BuildBytes(Writer::ZshScripts),
        ],
    },
    Mark {
        name: "WebKit",
        says: Text::CleanupMarkWebKit,
        kind: Kind::Data,
        remover: Remover::Data(
            HostPlatform::MacOs,
            Base::Library("WebKit"),
            "io.github.lulu-loopp.folio",
        ),
        writer: "../bt-platform/src/macos_webview.rs (WebKit, bundle identity)",
        carry: &[CarryRule::Identity { held: None }],
    },
    Mark {
        name: "Caches",
        says: Text::CleanupMarkCaches,
        kind: Kind::Data,
        remover: Remover::Data(
            HostPlatform::MacOs,
            Base::Library("Caches"),
            "io.github.lulu-loopp.folio",
        ),
        writer: "../bt-platform/src/macos_webview.rs (WebKit, bundle identity)",
        carry: &[CarryRule::Identity { held: None }],
    },
    Mark {
        name: "HTTPStorages",
        says: Text::CleanupMarkHttpStorages,
        kind: Kind::Data,
        remover: Remover::Data(
            HostPlatform::MacOs,
            Base::Library("HTTPStorages"),
            "io.github.lulu-loopp.folio",
        ),
        writer: "../bt-platform/src/macos_webview.rs (WebKit, bundle identity)",
        carry: &[CarryRule::Identity { held: None }],
    },
    Mark {
        name: "Preferences",
        says: Text::CleanupMarkPreferences,
        kind: Kind::Data,
        remover: Remover::Data(
            HostPlatform::MacOs,
            Base::Library("Preferences"),
            "io.github.lulu-loopp.folio.plist",
        ),
        writer: "../bt-platform/src/macos_app.rs (AppKit, bundle identity)",
        carry: &[CarryRule::Identity { held: None }],
    },
    Mark {
        name: "Saved Application State",
        says: Text::CleanupMarkSavedState,
        kind: Kind::Data,
        remover: Remover::Data(
            HostPlatform::MacOs,
            Base::Library("Saved Application State"),
            "io.github.lulu-loopp.folio.savedState",
        ),
        writer: "../bt-platform/src/macos_app.rs (AppKit, bundle identity)",
        carry: &[CarryRule::Identity { held: None }],
    },
    Mark {
        name: "Unix data",
        says: Text::CleanupMarkUnixData,
        kind: Kind::Data,
        remover: Remover::Data(HostPlatform::OtherUnix, Base::Xdg, "Folio"),
        writer: "persist.rs:storage_location;action_log_file.rs:ActionLogWriter::append_action_record;action_log_file.rs:ActionLogWriter::hold_folder;action_log_file.rs:ActionLogWriter::hold_room",
        carry: &[
            CarryRule::Document {
                readers: DATA_FOLDER_READERS,
                writers: DATA_FOLDER_WRITERS,
            },
            DATA_FOLDER_REFUSED_COPIES,
            CarryRule::BuildBytes(Writer::PowerShellScript),
            CarryRule::BuildBytes(Writer::BashScript),
            CarryRule::BuildBytes(Writer::ZshScripts),
        ],
    },
    Mark {
        name: "User configuration recovery copies",
        says: Text::CleanupMarkRecovery,
        kind: Kind::Data,
        remover: Remover::RecoverySnapshots,
        writer: "shell_integration.rs:replace_profile;attention_hooks.rs:Config::land",
        // Nothing to carry: the person's own bytes as they stood, which no build reads back.
        carry: &[CarryRule::Document {
            readers: &[],
            writers: &[],
        }],
    },
    // The folder an update's trial stages in the system's temporary directory, named
    // by its transaction (0.4.8 G7). Before the update home's row, which removes the
    // journal on macOS that names the transaction.
    Mark {
        name: "Update trial folder",
        says: Text::CleanupMarkTrialFolder,
        kind: Kind::PerCopy,
        remover: Remover::TrialFolder,
        writer: "shell_integration.rs:trial_script_directory",
        carry: &[CarryRule::Transaction],
    },
    // The updater's two marks outside the bundle on macOS (0.4.6 U-26;
    // self-update design revision (b), §(b).3). The Windows home and entrance
    // are not here: the home is inside the install folder, and the `Run`
    // value's row is U-22's.
    Mark {
        name: "Update entrances (LaunchAgents)",
        says: Text::CleanupMarkUpdateEntrances,
        kind: Kind::PerAccount,
        remover: Remover::UpdateEntrances,
        writer: "../bt-platform/src/launch_agent.rs:arm",
        // Retired with its transaction; one whose rescue program is gone is swept at start (68b,
        // R5 of 2026-11-04).
        carry: &[
            CarryRule::Transaction,
            CarryRule::OwnerChecked {
                check: CarryCheck::UpdateOrphans,
                writer: Writer::OrphanSweep,
            },
        ],
    },
    Mark {
        name: "Update home beside the bundle",
        says: Text::CleanupMarkUpdateHome,
        kind: Kind::PerCopy,
        remover: Remover::UpdateHome,
        writer: "update_txn.rs:Home::for_bundle (made by the macOS Prepare, U-27)",
        // Its transaction's files are retired by the transaction; the home itself, once its
        // bundle is gone, by the carry pass's sweep of the data folder's record of homes (68e,
        // R7 of 2026-11-09), and by both uninstall verbs from the same record.
        carry: &[
            CarryRule::Transaction,
            CarryRule::OwnerChecked {
                check: CarryCheck::UpdateHomes,
                writer: Writer::OrphanSweep,
            },
        ],
    },
    Mark {
        name: "Unix runtime claims",
        says: Text::CleanupMarkRuntimeClaims,
        kind: Kind::Data,
        remover: Remover::RuntimeClaims,
        writer: "../bt-platform/src/instance.rs:try_claim_data_directory",
        carry: &[CarryRule::Process { held: None }],
    },
    // Temp rows apply on every platform (OtherUnix is the all-platform sentinel for Base::Temp).
    Mark {
        name: "Clipboard staging",
        says: Text::CleanupMarkClipboard,
        kind: Kind::Data,
        remover: Remover::Data(HostPlatform::OtherUnix, Base::Temp, "folio/clipboard"),
        writer: "clipboard_picture.rs:directory;clipboard_picture.rs:save",
        // Nothing to carry: pictures staged for one paste, capped, never read by another run.
        carry: &[CarryRule::Document {
            readers: &[],
            writers: &[],
        }],
    },
    Mark {
        name: "Panic log",
        says: Text::CleanupMarkPanicLog,
        kind: Kind::Data,
        remover: Remover::Data(HostPlatform::OtherUnix, Base::Temp, "folio-panic.log"),
        writer: "main.rs:install_panic_log_hook",
        // Nothing to carry: appended to and read by people, never by a build.
        carry: &[CarryRule::Document {
            readers: &[],
            writers: &[],
        }],
    },
    // The native remover's per-user folder (`REMOVER_HOME`), purged like a data
    // root except by the run that has just started a remover there: that
    // remover removes it when it leaves it empty. A remover that was ended
    // before it could (killed, or the power lost), or a remover the door
    // stopped whose copy was still held past the delete backoff, leaves its
    // copy here for the next purge.
    Mark {
        name: "Uninstaller staging",
        says: Text::CleanupMarkRemoverHome,
        kind: Kind::Data,
        remover: Remover::Staging,
        writer: "../bt-platform/src/deferred_removal.rs:schedule_by",
        carry: &[CarryRule::Transaction],
    },
    // Four things nothing listed before (0.4.10 plan row 68a, R10), none of which this door
    // removes itself (R-B): they are listed for how an update carries them.
    Mark {
        name: "Restart registration",
        says: Text::CleanupMarkRestartRegistration,
        kind: Kind::PerCopy,
        remover: Remover::OutsideTheDoor,
        writer: "main.rs:FolioApp::register_for_restart",
        carry: &[CarryRule::Process {
            held: Some(Writer::RestartRegistration),
        }],
    },
    Mark {
        name: "Services menu entry",
        says: Text::CleanupMarkServicesEntry,
        kind: Kind::PerCopy,
        remover: Remover::OutsideTheDoor,
        writer: "../bt-platform/src/macos_services.rs:install",
        carry: &[CarryRule::Identity { held: None }],
    },
    Mark {
        name: "Notification permission",
        says: Text::CleanupMarkNotificationPermission,
        kind: Kind::PerAccount,
        remover: Remover::OutsideTheDoor,
        writer: "none (the system's; asked by ../bt-platform/src/macos_notify.rs:Notifier::new)",
        carry: &[CarryRule::Identity { held: None }],
    },
    // On Windows, the update home inside the install folder (journal, lock, receipts), removed
    // with the program's files. On macOS the journal is in the home beside the bundle, which the
    // "Update home beside the bundle" row above removes (the review's N7).
    Mark {
        name: "Update journal",
        says: Text::CleanupMarkUpdateJournal,
        kind: Kind::PerCopy,
        remover: Remover::OutsideTheDoor,
        writer: "update_apply.rs:write_journal (Windows: the update home in the install folder)",
        carry: &[CarryRule::Transaction],
    },
];

#[derive(Debug, Clone, PartialEq, Eq)]
enum Fate {
    Removed,
    Absent,
    Left(Vec<PathBuf>),
    /// Folio's own files went and these stood beside them, so these stayed
    /// (audit 3, E-1). Not [`Fate::Left`], which is about another *Folio* copy
    /// still installed on the machine.
    LeftNotOurs(Vec<PathBuf>),
    /// Folio's entry went, or was not there, and a second file the removal reads was left as it
    /// was because it could not be read — for the reason carried, in the owner's words. Not a
    /// refusal: the cleanup goes on (0.4.10 plan row 69, review N5).
    LeftUnread {
        removed: bool,
        reason: String,
    },
    Refused(Why),
    Kept(Text),
    /// The program's own files: handed to the remover, which takes them once
    /// the process that asked has gone (T-UNINSTALL-UX).
    Scheduled,
    /// The program's own files, left to the package manager that installed
    /// them; its command (T-UNINSTALL-UX).
    Managed(String),
}

/// **Why a mark was refused**, kept as the table's row where the door itself
/// is the one refusing, so the sentence is said in the language the door
/// speaks (T-UNINSTALL-UX). A reason another owner or the operating system
/// gave is carried in its own words.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Why {
    /// One of the door's own sentences.
    Said(Text),
    /// One of the door's own sentences, and what it is about (a path, a name).
    SaidOf(Text, String),
    /// Somebody else's words.
    Other(String),
}

impl Why {
    fn in_lang(&self, lang: Lang) -> String {
        match self {
            Self::Said(text) => text.in_lang(lang).to_owned(),
            Self::SaidOf(text, about) => format!("{}: {about}", text.in_lang(lang)),
            Self::Other(words) => words.clone(),
        }
    }

    /// The reason an error carries: the door's own sentence when the door made
    /// it ([`Said`], [`HeldFile`]), the error's own words otherwise.
    fn of(error: &io::Error) -> Self {
        let inner = error.get_ref();
        if let Some(said) = inner.and_then(|inner| inner.downcast_ref::<Said>()) {
            return said.why();
        }
        if let Some(held) = inner.and_then(|inner| inner.downcast_ref::<HeldFile>()) {
            return Self::SaidOf(Text::CleanupBusy, held.name().display().to_string());
        }
        Self::Other(error.to_string())
    }
}

/// **One of the door's own refusals, carried on an `io::Error`** so that the
/// row it ends in can say it in the door's language ([`Why::of`]). Its
/// `Display` is the English, for any reader that only has the error.
#[derive(Debug)]
struct Said(Text, Option<String>);

impl Said {
    fn why(&self) -> Why {
        match &self.1 {
            None => Why::Said(self.0),
            Some(about) => Why::SaidOf(self.0, about.clone()),
        }
    }
}

impl std::fmt::Display for Said {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.why().in_lang(Lang::English))
    }
}

impl std::error::Error for Said {}

/// The door's own refusal, as an error.
fn said(text: Text) -> io::Error {
    io::Error::other(Said(text, None))
}

/// The door's own refusal about `about`, as an error.
fn said_of(text: Text, about: impl std::fmt::Display) -> io::Error {
    io::Error::other(Said(text, Some(about.to_string())))
}

struct Entry {
    mark: String,
    fate: Fate,
}
impl Entry {
    fn new(mark: impl Into<String>, fate: Fate) -> Self {
        Self {
            mark: mark.into(),
            fate,
        }
    }
    fn line(&self, lang: Lang) -> String {
        let paths = |paths: &[PathBuf]| {
            paths
                .iter()
                .map(|p| p.display().to_string())
                .collect::<Vec<_>>()
                .join(", ")
        };
        let detail = match &self.fate {
            Fate::Removed => Text::CleanupRemoved.in_lang(lang).to_owned(),
            Fate::Absent => Text::CleanupAbsent.in_lang(lang).to_owned(),
            Fate::Left(left) => format!("{} {}", Text::CleanupLeft.in_lang(lang), paths(left)),
            Fate::LeftNotOurs(left) => {
                format!("{} {}", Text::CleanupNotOurs.in_lang(lang), paths(left))
            }
            Fate::Kept(reason) => reason.in_lang(lang).to_owned(),
            Fate::LeftUnread { removed, reason } => {
                let gone = if *removed {
                    Text::CleanupRemoved
                } else {
                    Text::CleanupAbsent
                };
                format!(
                    "{} ({})",
                    gone.in_lang(lang),
                    reason.replace(['\n', '\r'], " ")
                )
            }
            Fate::Refused(why) => format!(
                "{} ({})",
                Text::CleanupRefused.in_lang(lang),
                why.in_lang(lang).replace(['\n', '\r'], " ")
            ),
            Fate::Scheduled => Text::UninstallProgramScheduled.in_lang(lang).to_owned(),
            Fate::Managed(command) => {
                format!("{} {command}", Text::UninstallProgramManaged.in_lang(lang))
            }
        };
        format!("{}: {detail}\n", self.mark.replace(['\n', '\r'], " "))
    }
}
fn english(text: Text) -> &'static str {
    text.in_lang(Lang::English)
}
/// **A mark's label**: its name and its kind, in `lang` — `PowerShell profiles
/// (per-account)`.
fn label(mark: &Mark, lang: Lang) -> String {
    format!(
        "{} ({})",
        mark.says.in_lang(lang),
        match mark.kind {
            Kind::PerCopy => Text::CleanupKindPerCopy,
            Kind::PerAccount => Text::CleanupKindPerAccount,
            Kind::Data => Text::CleanupKindData,
        }
        .in_lang(lang)
    )
}
/// The inventory's row for `remover`.
fn mark_of(remover: Remover) -> &'static Mark {
    INVENTORY
        .iter()
        .find(|mark| mark.remover == remover)
        .expect("every remover the door runs is a row of the inventory")
}
struct Report {
    code: i32,
    /// What the door could not establish on this platform, said before the rows it
    /// could. A notice is not a fate: it changes no exit code and names no mark.
    notices: Vec<Text>,
    entries: Vec<Entry>,
    /// The language every line is said in (T-UNINSTALL-UX).
    lang: Lang,
}
impl Report {
    fn new(entries: Vec<Entry>) -> Self {
        Self {
            code: i32::from(entries.iter().any(|e| matches!(e.fate, Fate::Refused(_)))),
            notices: Vec::new(),
            entries,
            lang: Lang::English,
        }
    }
    fn noticing(mut self, notices: Vec<Text>) -> Self {
        self.notices = notices;
        self
    }
    fn in_lang(mut self, lang: Lang) -> Self {
        self.lang = lang;
        self
    }
    fn blocked(reason: Why) -> Self {
        Self {
            code: 2,
            notices: Vec::new(),
            entries: vec![Entry::new("Folio", Fate::Refused(reason))],
            lang: Lang::English,
        }
    }
    /// **No remover this door could start would outlive it** ([`uninstall`]): nothing was
    /// changed, and the exit is [`NO_ROOM_FOR_THE_REMOVER`].
    fn outlived(reason: Why) -> Self {
        Self {
            code: NO_ROOM_FOR_THE_REMOVER,
            ..Self::blocked(reason)
        }
    }
    fn stdout(&self) -> String {
        self.notices
            .iter()
            .map(|notice| format!("{}\n", notice.in_lang(self.lang)))
            .chain(self.entries.iter().map(|e| e.line(self.lang)))
            .collect()
    }
    fn stderr(&self) -> String {
        self.entries
            .iter()
            .filter(|e| matches!(e.fate, Fate::Refused(_)))
            .map(|e| e.line(self.lang))
            .collect()
    }
}

struct Scope {
    exe: PathBuf,
    data: Vec<PathBuf>,
    profiles: Option<Vec<PathBuf>>,
    documents: Vec<PathBuf>,
    agents: [Vec<PathBuf>; 3],
    /// The folders Folio's MCP entry may be in, per agent (`mcp_registration::McpAgent::ALL`):
    /// the account's own — `.claude.json`'s folder is the home folder itself unless
    /// `CLAUDE_CONFIG_DIR` names one — then those the data folder's record names.
    mcp_folders: [Vec<PathBuf>; 2],
    purge_roots: Vec<(&'static Mark, PathBuf)>,
    /// macOS: `~/Library/LaunchAgents`, where the update entrances are.
    launch_agents: Option<PathBuf>,
    /// macOS: this bundle's installation home, `<parent>/.<Bundle>.folio-update`.
    update_home: Option<PathBuf>,
    /// macOS: each data root's record of the update homes the account's copies made
    /// (`update_homes::HOMES_RECORD`, 0.4.10 plan row 68e); empty elsewhere, where no copy
    /// writes one.
    update_homes_records: Vec<PathBuf>,
    /// This copy's update journal (`update_txn::Home::journal`), where this build
    /// has an updater home.
    journal: Option<PathBuf>,
    /// The system's temporary directory (`Base::Temp`'s head).
    temp: PathBuf,
    /// The account's home (`USERPROFILE`, `HOME`): on macOS the login keychain the connector
    /// secrets are in is in its `Library/Keychains` (`SecretStore::for_account`).
    home: PathBuf,
    /// A private random child directory is made below this per-user root for
    /// the native remover ([`REMOVER_HOME`]). It is inside no purge root: the
    /// remover is running from it when the purge runs. In a sandbox the
    /// variables it is named from are below `BT_UNINSTALL_ROOT`.
    remover_home: PathBuf,
    sandbox: Option<PathBuf>,
    /// The language the door speaks: English for `--uninstall-cleanup`, the
    /// settings' for `--uninstall` ([`Scope::speaking`]).
    lang: Lang,
}
impl Scope {
    /// The same scope, speaking `lang`.
    fn speaking(mut self, lang: Lang) -> Self {
        self.lang = lang;
        self
    }
    fn sandbox(root: &Path, exe: PathBuf) -> io::Result<Self> {
        if !root.is_absolute() || has_parent_component(root) {
            return Err(said(Text::CleanupRoot));
        }
        let mut scope = Self::resolve(
            exe,
            bt_platform::host_platform(),
            |name| {
                Some(
                    root.join(match name {
                        "APPDATA" => "roaming",
                        "LOCALAPPDATA" => "local",
                        "HOME" | "USERPROFILE" => "home",
                        "XDG_DATA_HOME" => "xdg",
                        "BT_POWERSHELL_PROFILE" => "profiles/profile.ps1",
                        "BT_PSREADLINE_DOCUMENTS" => "documents",
                        "CLAUDE_CONFIG_DIR" => "home/.claude",
                        "CODEX_HOME" => "home/.codex",
                        "COPILOT_HOME" => "home/.copilot",
                        _ => return None,
                    })
                    .into_os_string(),
                )
            },
            root.join("temp"),
            true,
        )?;
        scope.sandbox = Some(root.to_owned());
        Ok(scope)
    }
    fn resolve(
        exe: PathBuf,
        platform: HostPlatform,
        env: impl Fn(&str) -> Option<OsString>,
        temp: PathBuf,
        sandbox: bool,
    ) -> io::Result<Self> {
        let named = |name: &str| -> io::Result<PathBuf> {
            let p = env(name)
                .map(PathBuf::from)
                .ok_or_else(|| said_of(Text::CleanupRoot, name))?;
            if !p.is_absolute() {
                return Err(said_of(Text::CleanupRoot, name));
            }
            Ok(p)
        };
        let mut purge_roots = Vec::new();
        let mut data = Vec::new();
        for mark in INVENTORY {
            debug_assert!(!mark.writer.is_empty() && !mark.carry.is_empty());
            if let Some((base, relative)) = mark.remover.data_root_on(platform) {
                let head = match base {
                    Base::Roaming => named("APPDATA")?,
                    Base::Local => named("LOCALAPPDATA")?,
                    Base::Library(folder) => named("HOME")?.join("Library").join(folder),
                    Base::Temp => temp.clone(),
                    Base::Xdg => {
                        if env("XDG_DATA_HOME").is_some() {
                            named("XDG_DATA_HOME")?
                        } else {
                            named("HOME")?.join(".local/share")
                        }
                    }
                };
                let (head, folio) = if mark.name == "Clipboard staging" && !sandbox {
                    clipboard_staging()
                } else {
                    (head, PathBuf::from(relative))
                };
                // The data roots are claimed under the spelling Folio's own writer claims them
                // (`persist::storage_location` reads the same variables): on Windows a claim's
                // name folds case and nothing else, so a resolved spelling could miss a running
                // Folio's claim.
                if matches!(
                    mark.name,
                    "Roaming data" | "Legacy data" | "Application Support" | "Unix data"
                ) {
                    data.push(head.join(&folio));
                }
                purge_roots.push((mark, purge_root(&head, &folio)));
            }
        }
        let profiles = env("BT_POWERSHELL_PROFILE")
            .map(|_| named("BT_POWERSHELL_PROFILE").map(|p| vec![p]))
            .transpose()?;
        let documents = if env("BT_PSREADLINE_DOCUMENTS").is_some() {
            vec![named("BT_PSREADLINE_DOCUMENTS")?]
        } else {
            crate::psreadline::documents_directory()
                .into_iter()
                .collect()
        };
        let home = named(if platform == HostPlatform::Windows {
            "USERPROFILE"
        } else {
            "HOME"
        })?;
        let updater = crate::update_txn::Home::of(platform, &exe);
        let journal = updater.as_ref().map(crate::update_txn::Home::journal);
        let (launch_agents, update_home) = if platform == HostPlatform::MacOs {
            (
                Some(home.join("Library/LaunchAgents")),
                updater.map(|h| h.root().to_path_buf()),
            )
        } else {
            (None, None)
        };
        let update_homes_records = if platform == HostPlatform::MacOs {
            data.iter()
                .map(|data| data.join(crate::update_homes::HOMES_RECORD))
                .collect()
        } else {
            Vec::new()
        };
        let remover_home = match platform {
            HostPlatform::Windows => named("LOCALAPPDATA")?.join(REMOVER_HOME),
            HostPlatform::MacOs => home.join("Library/Application Support").join(REMOVER_HOME),
            HostPlatform::OtherUnix => temp.join(REMOVER_HOME),
        };
        let mut agents: [Vec<PathBuf>; 3] = Default::default();
        for (index, (variable, default)) in [
            ("CLAUDE_CONFIG_DIR", ".claude"),
            ("CODEX_HOME", ".codex"),
            ("COPILOT_HOME", ".copilot"),
        ]
        .into_iter()
        .enumerate()
        {
            agents[index].push(home.join(default));
            if env(variable).is_some() {
                push_unique(&mut agents[index], named(variable)?);
            }
        }
        let mut mcp_folders: [Vec<PathBuf>; 2] = Default::default();
        mcp_folders[0].push(home.clone());
        if env("CLAUDE_CONFIG_DIR").is_some() {
            push_unique(&mut mcp_folders[0], named("CLAUDE_CONFIG_DIR")?);
        }
        mcp_folders[1] = agents[1].clone();
        Ok(Self {
            exe,
            data,
            profiles,
            documents,
            agents,
            mcp_folders,
            purge_roots,
            launch_agents,
            update_home,
            update_homes_records,
            journal,
            remover_home,
            sandbox: sandbox.then(|| temp.clone()),
            temp,
            home,
            lang: Lang::English,
        })
    }
}
/// **The native remover's per-user folder's name**, beside Folio's data folders
/// and never one of them. `--uninstall --remove-data` purges the data folders
/// after the program's step has started the remover from its private folder
/// here, and a purge root holding that folder would be refused the running
/// remover's image on Windows (the clean-VM row N9: "Local data (including
/// WebView2) … refused (Access is denied)") and would delete it from under the
/// remover elsewhere. The remover removes this folder when it leaves it empty.
const REMOVER_HOME: &str = "Folio-uninstall";

/// **A purge root: the head the operating system names, resolved, and Folio's name below it as
/// written.**
///
/// The door refuses a root with a link anywhere above it or inside it ([`prepare_tree`]), so
/// that a link somebody plants under a Folio-named path never turns a deletion into authority
/// over its target. The head is not such a path: nobody plants a trap for Folio at `/var`,
/// `%APPDATA%` or `~/Library/Caches` — they are the machine's layout, and on macOS the system's
/// own temporary directory is reached through the link `/var` → `private/var`. So the head is
/// resolved here, before the rule applies, and the part Folio names is appended untouched: a
/// link there is still found by the walk and still refused. Resolved in its ordinary spelling
/// (no Windows verbatim prefix), because that is the spelling the rows print. A head that does
/// not exist yet is resolved as far as it exists, the rest appended as written
/// (`bt_platform::instance::canonical_path`).
fn purge_root(head: &Path, folio: &Path) -> PathBuf {
    bt_platform::handoff::strip_verbatim_prefix(&bt_platform::instance::canonical_path(head))
        .join(folio)
}

/// **The clipboard staging folder, split where the system's name ends.**
///
/// `bt_platform::instance::temporary_directory` is "a folder of Folio's own inside the system's
/// temporary directory" — one component Folio names (`folio`, or `folio-<uid>` under the shared
/// `/tmp`) below the directory the system names — and the writer's own folder is below that.
fn clipboard_staging() -> (PathBuf, PathBuf) {
    let staging = crate::clipboard_picture::directory();
    let system = bt_platform::instance::temporary_directory()
        .parent()
        .expect("Folio's temporary folder is one name below the system's")
        .to_path_buf();
    let folio = staging
        .strip_prefix(&system)
        .expect("the clipboard staging folder is inside Folio's temporary folder")
        .to_path_buf();
    (system, folio)
}
fn push_unique(paths: &mut Vec<PathBuf>, path: PathBuf) {
    if !paths
        .iter()
        .any(|p| p == &path || crate::explorer_menu::same_path(p, &path))
    {
        paths.push(path);
    }
}
/// The file each family's removal is pressed on. codex's is `hooks.json`, the file its hook is in;
/// the operation also reads the `config.toml` beside it, and takes out the `notify` line an
/// earlier Folio wrote there (0.4.10 plan row 69a).
fn agent_path(index: usize, root: &Path) -> PathBuf {
    root.join(match index {
        0 => "settings.json",
        1 => "hooks.json",
        _ => "hooks/folio.json",
    })
}
fn agent_apply(index: usize, path: &Path, decision: Decision, exe: &Path, data: &Path) -> Outcome {
    match index {
        0 => crate::attention_hooks::apply_at(path, decision, exe, data),
        1 => crate::attention_codex::apply_at(path, decision, exe, data),
        _ => crate::attention_copilot::apply_at(path, decision, exe, data),
    }
}
/// What a removal of Folio's MCP entry did, as the door says it. A person's own entry named
/// `folio` is not Folio's: nothing of Folio's was there.
fn mcp_fate(outcome: crate::mcp_registration::EntryOutcome) -> Fate {
    use crate::mcp_registration::EntryOutcome;
    match outcome {
        EntryOutcome::Removed => Fate::Removed,
        EntryOutcome::Unchanged | EntryOutcome::LeftTheirs(_) => Fate::Absent,
        EntryOutcome::LeftOther(paths) => Fate::Left(paths),
        EntryOutcome::Refused(reason) => Fate::Refused(Why::Other(reason.to_owned())),
        EntryOutcome::Installed
        | EntryOutcome::InstalledUnrecorded
        | EntryOutcome::TakeOverRequired(_) => Fate::Refused(Why::Said(Text::CleanupUnexpected)),
    }
}
fn agent_fate(outcome: Outcome) -> Fate {
    match outcome {
        Outcome::Removed => Fate::Removed,
        Outcome::Unchanged => Fate::Absent,
        Outcome::LeftOther(paths) => Fate::Left(paths),
        Outcome::LeftUnread { removed, reason } => Fate::LeftUnread {
            removed,
            reason: reason.to_owned(),
        },
        Outcome::Refused(reason) => Fate::Refused(Why::Other(reason.to_owned())),
        Outcome::Installed | Outcome::TakeOverRequired(_) => {
            Fate::Refused(Why::Said(Text::CleanupUnexpected))
        }
    }
}

/// **The program's step inside the cleanup** (`--uninstall`): handed the scope after every
/// removal row has been decided and before any data is purged, and run only when no row refused
/// (release read M1). `--uninstall-cleanup` has none.
type ProgramStep<'a> = &'a mut dyn FnMut(&Scope) -> Vec<Entry>;

/// Acquires and retains the existing instance claims BEFORE reading records or removing anything.
/// A mock system callback is mandatory in unit tests; they never query the real registry.
fn execute(
    scope: &Scope,
    purge: bool,
    system: impl FnMut(Remover) -> Vec<Entry>,
    program: Option<ProgramStep<'_>>,
) -> Report {
    execute_with_claim(
        scope,
        purge,
        system,
        bt_platform::instance::claim_data_directory,
        program,
    )
}

/// **The order of the door's steps, and the rule it keeps** (release read M1): nothing
/// irreversible happens before every step that can refuse has succeeded or been decided. The
/// claims and the purge's preflight refuse before anything is touched; then every removal row;
/// then the program's step (`--uninstall`: the plan and its hand-over to the remover); and the
/// purge of settings and data — the one step that cannot be undone — runs last, and only when
/// nothing before it refused. A run that refused keeps the data, and each data row says so.
fn execute_with_claim<T>(
    scope: &Scope,
    purge: bool,
    system: impl FnMut(Remover) -> Vec<Entry>,
    claim: impl FnMut(&Path) -> Option<T>,
    program: Option<ProgramStep<'_>>,
) -> Report {
    execute_over(INVENTORY, scope, purge, system, claim, program)
}

/// [`execute_with_claim`] over the rows of `inventory` — the product's [`INVENTORY`], or, in a
/// test, the same rows less some, to show what those rows add to the door's output (0.4.10 plan
/// row 68a, R-B).
fn execute_over<T>(
    inventory: &[Mark],
    scope: &Scope,
    purge: bool,
    mut system: impl FnMut(Remover) -> Vec<Entry>,
    mut claim: impl FnMut(&Path) -> Option<T>,
    program: Option<ProgramStep<'_>>,
) -> Report {
    let lang = scope.lang;
    if scope.data.is_empty() {
        return Report::new(vec![Entry::new(
            "Folio",
            Fate::Refused(Why::Said(Text::CleanupRoot)),
        )])
        .in_lang(lang);
    }
    let mut claims = Vec::new();
    for data in &scope.data {
        let Some(claim) = claim(data) else {
            return Report::blocked(Why::Said(Text::CleanupRunning)).in_lang(lang);
        };
        claims.push(claim);
    }
    // The remover's folder is purged with the data roots and is none of them
    // (`REMOVER_HOME`).
    let roots: Vec<(&Mark, PathBuf)> = scope
        .purge_roots
        .iter()
        .map(|(mark, root)| (*mark, root.clone()))
        .chain(std::iter::once((
            mark_of(Remover::Staging),
            scope.remover_home.clone(),
        )))
        .collect();
    let mut prepared = Vec::new();
    if purge {
        for (_, root) in &roots {
            let result = prepare_tree(root, &scope.exe);
            if let Err(error) = &result
                && let Some(held) = held_file(error)
            {
                return Report::blocked(Why::SaidOf(
                    Text::CleanupBusy,
                    format!("{} ({})", root.display(), held.display()),
                ))
                .in_lang(lang);
            }
            prepared.push(result);
        }
    }
    let mut entries = Vec::new();
    let mut agents = scope.agents.clone();
    let mut documents = scope.documents.clone();
    let mut mcp_folders = scope.mcp_folders.clone();
    for data in &scope.data {
        match crate::mcp_registration::recorded_folders(data) {
            Ok(recorded) => {
                for (index, folders) in recorded.into_iter().enumerate() {
                    for folder in folders {
                        if usable_recorded_directory(scope, &folder) {
                            push_unique(&mut mcp_folders[index], folder);
                        } else {
                            entries.push(Entry::new(
                                folder.display().to_string(),
                                Fate::Refused(Why::Said(Text::CleanupRecorded)),
                            ));
                        }
                    }
                }
            }
            Err(e) => entries.push(Entry::new(
                data.join(crate::mcp_registration::RECORD_FILE)
                    .display()
                    .to_string(),
                Fate::Refused(Why::of(&e)),
            )),
        }
        match Marks::read(data) {
            Ok(marks) => {
                for (index, roots) in [
                    marks.agent_config_roots.claude,
                    marks.agent_config_roots.codex,
                    marks.agent_config_roots.copilot,
                ]
                .into_iter()
                .enumerate()
                {
                    for root in roots {
                        if usable_recorded_directory(scope, &root) {
                            push_unique(&mut agents[index], root);
                        } else {
                            entries.push(Entry::new(
                                root.display().to_string(),
                                Fate::Refused(Why::Said(Text::CleanupRecorded)),
                            ));
                        }
                    }
                }
                for root in marks.psreadline_module_roots {
                    // The module directory's own shape answers "is this a module root":
                    // a Documents root exists only if joining the module's fixed relative
                    // path to it spells this recorded path back.
                    match crate::psreadline::documents_for_module_root(&root) {
                        Some(path)
                            if usable_recorded_directory(scope, &root)
                                && usable_recorded_directory(scope, &path) =>
                        {
                            push_unique(&mut documents, path)
                        }
                        _ => entries.push(Entry::new(
                            root.display().to_string(),
                            Fate::Refused(Why::Said(Text::CleanupRecorded)),
                        )),
                    }
                }
            }
            Err(e) => entries.push(Entry::new(
                data.join(crate::shell_integration::profile_marks::RECORD_FILE)
                    .display()
                    .to_string(),
                Fate::Refused(Why::of(&e)),
            )),
        }
    }
    for mark in inventory {
        let label = label(mark, lang);
        match mark.remover {
            Remover::Profiles => {
                let mut found = false;
                for (index, data) in scope.data.iter().enumerate() {
                    if index != 0
                        && !data
                            .join(crate::shell_integration::profile_marks::RECORD_FILE)
                            .exists()
                    {
                        continue;
                    }
                    let report = crate::shell_integration::remove_shell_integration_at(
                        data,
                        scope.profiles.as_deref(),
                    );
                    for file in report.files {
                        use crate::shell_integration::profile_marks::Fate as ShellFate;
                        found = true;
                        entries.push(Entry::new(
                            format!("{label}: {}", file.path.display()),
                            match file.fate {
                                ShellFate::Removed => Fate::Removed,
                                ShellFate::Unchanged => Fate::Absent,
                                ShellFate::Refused(reason) => Fate::Refused(Why::Other(reason)),
                                ShellFate::Migrated => {
                                    Fate::Refused(Why::Said(Text::CleanupUnexpected))
                                }
                                ShellFate::Unlocated => Fate::Kept(Text::ShellProfileUnlocated),
                            },
                        ));
                    }
                }
                if !found {
                    entries.push(Entry::new(label, Fate::Absent));
                }
            }
            Remover::PsReadLine => {
                if documents.is_empty() {
                    entries.push(Entry::new(&label, Fate::Absent));
                }
                for documents in &documents {
                    use crate::psreadline::Removed;
                    let path = crate::psreadline::module_directory(documents);
                    // One remover, and it is the row's — the rule that a removal
                    // takes only what Folio wrote lives inside `remove_from`, so
                    // this door reports what it did rather than repeating it.
                    let fate = match prepare_tree(&path, &scope.exe)
                        .and_then(|_| crate::psreadline::remove_from(documents))
                    {
                        Ok(Removed::Took { left }) if left.is_empty() => Fate::Removed,
                        Ok(Removed::Took { left }) => Fate::LeftNotOurs(left),
                        Ok(Removed::Nothing) => Fate::Absent,
                        Ok(Removed::NotOurs) => Fate::LeftNotOurs(vec![path.clone()]),
                        Err(e) => Fate::Refused(Why::of(&e)),
                    };
                    entries.push(Entry::new(format!("{label}: {}", path.display()), fate));
                }
            }
            Remover::Agent(index) => {
                for root in &agents[index] {
                    let path = agent_path(index, root);
                    entries.push(Entry::new(
                        format!("{label}: {}", path.display()),
                        agent_fate(agent_apply(
                            index,
                            &path,
                            Decision::Remove,
                            &scope.exe,
                            &scope.data[0],
                        )),
                    ));
                }
            }
            Remover::McpEntry(index) => {
                let agent = crate::mcp_registration::McpAgent::ALL[index];
                for folder in &mcp_folders[index] {
                    let path = crate::mcp_registration::entry_file(agent, folder);
                    entries.push(Entry::new(
                        format!("{label}: {}", path.display()),
                        mcp_fate(crate::mcp_registration::apply_at(
                            agent,
                            &path,
                            Decision::Remove,
                            &scope.exe,
                            &scope.data[0],
                        )),
                    ));
                }
            }
            Remover::Explorer
            | Remover::Toast
            | Remover::Entrance
            | Remover::StartAtSignIn
            | Remover::Secrets => entries.extend(system(mark.remover)),
            Remover::UpdateEntrances => {
                entries.extend(update_entrances(&label, scope.launch_agents.as_deref()));
            }
            Remover::UpdateHome => {
                entries.push(update_home(&label, scope.update_home.as_deref()));
                // The recorded homes are read and removed on the door's worker, which the
                // system's removers are handed (row 68e): none off macOS.
                if !scope.update_homes_records.is_empty() {
                    entries.extend(system(Remover::UpdateHome));
                }
            }
            Remover::TrialFolder => entries.push(trial_folder(&label, scope)),
            Remover::Absent => entries.push(Entry::new(label, Fate::Absent)),
            Remover::RecoverySnapshots if purge => {
                entries.push(Entry::new(label, Fate::Kept(Text::CleanupRecovery)));
            }
            Remover::RuntimeClaims
                if purge && bt_platform::host_platform() != HostPlatform::Windows =>
            {
                entries.push(Entry::new(label, Fate::Kept(Text::CleanupRuntime)));
            }
            Remover::Data(..)
            | Remover::RecoverySnapshots
            | Remover::RuntimeClaims
            | Remover::Staging
            | Remover::OutsideTheDoor => {}
        }
    }
    let refused = |entries: &[Entry]| entries.iter().any(|e| matches!(e.fate, Fate::Refused(_)));
    if let Some(program) = program
        && !refused(&entries)
    {
        entries.extend(program(scope));
    }
    if purge {
        let complete = !refused(&entries);
        // A remover this run started is running from its folder now.
        let started_a_remover = entries.iter().any(|e| e.fate == Fate::Scheduled);
        for ((mark, root), prepared) in roots.iter().zip(prepared) {
            if mark.remover == Remover::Staging && started_a_remover {
                continue;
            }
            if !complete {
                entries.push(Entry::new(
                    format!("{}: {}", label(mark, lang), root.display()),
                    Fate::Kept(Text::UninstallProgramKept),
                ));
                continue;
            }
            let result = prepared.and_then(|_preflight| {
                // The preflight decides whether the run may proceed; what the row
                // reports is what was true at the check that decided the deletion.
                // A root created after the preflight is removed, and says `removed`;
                // one that went away in between says `not present`.
                let present = prepare_tree(root, &scope.exe)?;
                if present {
                    remove_tree(root)?;
                }
                Ok(if present { Fate::Removed } else { Fate::Absent })
            });
            entries.push(Entry::new(
                format!("{}: {}", label(mark, lang), root.display()),
                result.unwrap_or_else(|e| Fate::Refused(Why::of(&e))),
            ));
        }
    }
    Report::new(entries)
        .noticing(purge_notices(bt_platform::host_platform(), purge))
        .in_lang(lang)
}

/// **The update entrances row**: every LaunchAgent plist of the entrance
/// door's own name, removed by that door; one line per plist, or one `not
/// present` line. Another program's agents are never looked at twice.
fn update_entrances(label: &str, agents: Option<&Path>) -> Vec<Entry> {
    let Some(agents) = agents else {
        return vec![Entry::new(label, Fate::Absent)];
    };
    match bt_platform::launch_agent::sweep(agents) {
        Ok(swept) if swept.is_empty() => vec![Entry::new(label, Fate::Absent)],
        Ok(swept) => swept
            .into_iter()
            .map(|(path, removed)| {
                Entry::new(
                    format!("{label}: {}", path.display()),
                    removed.map_or_else(
                        |e| Fate::Refused(Why::Other(e.to_string())),
                        |()| Fate::Removed,
                    ),
                )
            })
            .collect(),
        Err(e) => vec![Entry::new(label, Fate::Refused(Why::Other(e.to_string())))],
    }
}

/// **The update home row**: this bundle's installation home, removed whole
/// through the update door's own durable remove (a link at its place is
/// removed, never followed). The home is found from this bundle's path, so
/// it is this copy's by construction.
fn update_home(label: &str, home: Option<&Path>) -> Entry {
    let Some(home) = home else {
        return Entry::new(label, Fate::Absent);
    };
    let label = format!("{label}: {}", home.display());
    if fs::symlink_metadata(home).is_err_and(|e| e.kind() == io::ErrorKind::NotFound) {
        return Entry::new(label, Fate::Absent);
    }
    if let Err(refused) = detach_images_under(home) {
        return Entry::new(label, Fate::Refused(Why::Other(refused)));
    }
    match bt_platform::install_txn::durable_remove(home) {
        Ok(()) => Entry::new(label, Fate::Removed),
        Err(e) => Entry::new(label, Fate::Refused(Why::Other(e.to_string()))),
    }
}

/// **The recorded update homes, on both verbs** (0.4.10 plan row 68e): the carry pass's sweep of
/// the data root's record ([`crate::update_homes::sweep_recorded_homes`]) with no trial's gate, and
/// this copy's own home — just removed whole by [`update_home`] — neither judged nor touched in
/// the record. One line per home the sweep found standing; a home whose entry is dropped because
/// it is not there, or because the entry names no home, has none. A home that is left is never a
/// refusal, so it does not stop the program's step; a home whose removal failed is. Each of
/// `records` in turn, on the door's worker.
fn recorded_update_homes(
    worker: &WorkerCtx,
    label: &str,
    records: &[PathBuf],
    own: Option<&Path>,
) -> Vec<Entry> {
    records
        .iter()
        .flat_map(|record| recorded_update_homes_of(worker, label, record, own))
        .collect()
}

/// [`recorded_update_homes`] of one data root's record.
fn recorded_update_homes_of(
    worker: &WorkerCtx,
    label: &str,
    record: &Path,
    own: Option<&Path>,
) -> Vec<Entry> {
    use crate::update_homes::{HomeFate, RecordState};
    let swept = crate::update_homes::sweep_recorded_homes(
        worker,
        record,
        None,
        own,
        &crate::attention_ownership::what_stands,
        |_| false,
    );
    let mut entries = Vec::new();
    for (home, fate) in swept.fates {
        let fate = match fate {
            HomeFate::Removed => Fate::Removed,
            HomeFate::LeftLive(bundle) => Fate::Left(vec![bundle]),
            HomeFate::LeftNotOnlyOurs(standing) => Fate::LeftNotOurs(standing),
            HomeFate::LeftInFlight => Fate::Kept(Text::CleanupUpdateHomeInFlight),
            HomeFate::LeftOwnerUnknown => Fate::Kept(Text::CleanupUpdateHomeUnchecked),
            HomeFate::LeftInUse => Fate::Kept(Text::CleanupUpdateHomeInUse),
            HomeFate::Refused(reason) => Fate::Refused(Why::Other(reason)),
            // Nothing stands to be said: the entry was dropped. A seed's and a trial's fates are
            // the carry pass's, which this sweep has neither of.
            HomeFate::Gone | HomeFate::RefusedEntry | HomeFate::Recorded | HomeFate::Held => {
                continue;
            }
        };
        entries.push(Entry::new(format!("{label}: {}", home.display()), fate));
    }
    match swept.record {
        // `Held` is a trial's, and this sweep has no trial's gate.
        RecordState::Kept | RecordState::Held => {}
        RecordState::Unread(reason) => entries.push(Entry::new(
            format!("{label}: {}", record.display()),
            Fate::LeftUnread {
                removed: false,
                reason: format!("not read: {reason}"),
            },
        )),
        RecordState::NotWritten(reason) => entries.push(Entry::new(
            format!("{label}: {}", record.display()),
            Fate::Refused(Why::Other(format!("not written: {reason}"))),
        )),
    }
    entries
}

/// **The update trial's folder row** (0.4.8 G7): `<temp>/folio-trial-<txn>`, where a
/// trial of this copy's update — or a start holding its writes — stages what it
/// may not write durably (`update_trial::temp_folder`). The transaction is the one
/// this copy's journal names, read through the journal's one reading as
/// [`Role::Uninstall`](crate::update_txn::Role::Uninstall), whose answer to what it
/// cannot read whole is the header it can: any journal that names a transaction
/// names its folder. A journal of which nothing reads names none, and the row says
/// so with the journal's path. The folder is removed like the door's temporary data
/// roots — its head resolved, a link inside it refused ([`prepare_tree`]) — and on
/// both verbs, since it belongs to this copy's transaction and not to the data. A
/// trial still running when `--uninstall` starts is the asker the door already waits
/// for; `--uninstall-cleanup` refuses while any Folio holds the data.
fn trial_folder(label: &str, scope: &Scope) -> Entry {
    use crate::update_txn::Role;
    use bt_platform::file_reads::{self, Lane};
    let Some(journal) = scope.journal.as_deref() else {
        return Entry::new(label, Fate::Absent);
    };
    let Some(seen) = Role::Uninstall.sight_of_read(file_reads::read(Lane::UpdateJournal, journal))
    else {
        return Entry::new(label, Fate::Absent);
    };
    let Some(header) = seen.acting_header() else {
        return Entry::new(
            format!("{label}: {}", journal.display()),
            Fate::Kept(Text::UpdateFailedUnreadable),
        );
    };
    let folder = purge_root(
        &scope.temp,
        Path::new(&crate::update_trial::temp_folder_name(header.txn)),
    );
    let fate = prepare_tree(&folder, &scope.exe).and_then(|present| {
        if present {
            remove_tree(&folder)?;
        }
        Ok(if present { Fate::Removed } else { Fate::Absent })
    });
    Entry::new(
        format!("{label}: {}", folder.display()),
        fate.unwrap_or_else(|e| Fate::Refused(Why::of(&e))),
    )
}

/// **Every update image still mounted under the home, detached before the home
/// is removed** (U-17's debt 7, the coordinator's ruling in U-27): a read-only
/// volume inside it would stop the removal halfway. The mount table is read
/// first, which waits on nothing; only when it lists a mount is a worker
/// started for the detach (`bt_platform::macos_update::detach_all_under` takes
/// the worker's capability, and waits on `hdiutil`), and this cleanup — a
/// process with no window — waits for it. Only macOS mounts an update's image.
///
/// The worker's body runs inside `contained_panic::contain` (T-JOINED-PANIC-VALUES), so a panic
/// in the detach is this step's refusal whatever panic hook the process has: this cleanup runs
/// before the resident hook is installed, and the boundary makes the answer the same under it.
fn detach_images_under(home: &Path) -> Result<(), String> {
    if bt_platform::host_platform() != HostPlatform::MacOs {
        return Ok(());
    }
    let points =
        bt_platform::macos_update::mounts_under(home).map_err(|refusal| refusal.to_string())?;
    if points.is_empty() {
        return Ok(());
    }
    let home = home.to_path_buf();
    detach_on_a_worker(move |worker| {
        bt_platform::macos_update::detach_all_under(worker, &home)
            .map_err(|refusal| refusal.to_string())
    })
}

/// Run `detach` on the detach's worker and wait for it; a panic in it is the step's refusal.
fn detach_on_a_worker(
    detach: impl FnOnce(&bt_platform::admission::WorkerCtx) -> Result<(), String> + Send + 'static,
) -> Result<(), String> {
    bt_platform::spawn_at_priority(
        "folio-update-home-detach",
        bt_platform::ThreadPriority::BelowNormal,
        move |worker| crate::contained_panic::contain(move || detach(worker)),
    )
    .map_err(|error| error.to_string())?
    .join()
    .and_then(|contained| contained)
    .map_err(|_| "the detach's worker stopped".to_owned())?
}

/// What the door cannot establish on this platform, and therefore does not claim.
///
/// `probe_file` is a no-op off Windows (`bt-platform/src/cleanup.rs`): there is no
/// mandatory sharing mode to ask, so §6.4's "requires that no Folio or WebView2 process
/// holds the data" cannot be checked on macOS. The door says so rather than implying a
/// check it did not make — the flock still covers a second native Folio, and unlinking
/// an open file is safe on Unix, so this is a promise gap and not data loss.
fn purge_notices(platform: HostPlatform, purge: bool) -> Vec<Text> {
    if purge && platform == HostPlatform::MacOs {
        vec![Text::CleanupMacHeld]
    } else {
        Vec::new()
    }
}

/// Whether a directory read out of the account record may be used.
///
/// **A recorded path is data, never authority.** `integration-marks.json` is an
/// ordinary file in the data folder; anything that can write it can name any path on
/// the machine. So the shape is checked on every run and not only under a test sandbox
/// (where the check is additionally containment): absolute, free of `..`, never a
/// filesystem root, and a directory rather than a file — the door only ever joins a
/// fixed relative name onto it, and a mark naming somebody's document names no
/// configuration root.
fn usable_recorded_directory(scope: &Scope, path: &Path) -> bool {
    path.is_absolute()
        && !has_parent_component(path)
        && path.parent().is_some()
        && !fs::metadata(path).is_ok_and(|meta| !meta.is_dir())
        && scope
            .sandbox
            .as_ref()
            .is_none_or(|sandbox| path.starts_with(sandbox))
}

fn has_parent_component(path: &Path) -> bool {
    path.components()
        .any(|component| matches!(component, std::path::Component::ParentDir))
}

/// The file a process is holding, carried ON the error so the refusal can name it.
///
/// ERROR_SHARING_VIOLATION and ERROR_LOCK_VIOLATION say only that something is held;
/// which file it was is known at the probe and nowhere else, and a message a reader
/// cannot act on is half a refusal. The basename alone: the root is already printed
/// beside it, and the leaf is what has to be closed.
#[derive(Debug)]
struct HeldFile(OsString);
impl std::fmt::Display for HeldFile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{}: {}",
            english(Text::CleanupBusy),
            self.name().display()
        )
    }
}
impl std::error::Error for HeldFile {}
impl HeldFile {
    fn name(&self) -> &Path {
        Path::new(&self.0)
    }
}

/// The rule is unchanged — any process holding any file in a data root stops the whole
/// run — and only the sentence gains the name.
fn named_if_busy(error: io::Error, path: &Path) -> io::Error {
    if matches!(error.raw_os_error(), Some(32 | 33)) {
        return io::Error::new(
            error.kind(),
            HeldFile(path.file_name().unwrap_or(path.as_os_str()).to_owned()),
        );
    }
    error
}

fn held_file(error: &io::Error) -> Option<&Path> {
    error
        .get_ref()
        .and_then(|inner| inner.downcast_ref::<HeldFile>())
        .map(HeldFile::name)
}
/// Preflight the WHOLE tree before deleting a leaf. Links in ancestors or descendants refuse.
/// There is no canonicalize-and-delete: that would turn a link into authority over its target.
/// A purge root's operating-system head arrives already resolved ([`purge_root`]), so what this
/// walk can refuse is a link in the part Folio names.
fn prepare_tree(root: &Path, exe: &Path) -> io::Result<bool> {
    if !root.is_absolute() || root.parent().is_none() || has_parent_component(root) {
        return Err(said(Text::CleanupRoot));
    }
    let canonical = bt_platform::instance::canonical_path(root);
    let app =
        bt_platform::instance::canonical_path(exe.parent().ok_or_else(|| said(Text::CleanupRoot))?);
    if app.starts_with(&canonical) || canonical.starts_with(&app) {
        return Err(said(Text::CleanupApplication));
    }
    for parent in root.ancestors().filter(|p| !p.as_os_str().is_empty()) {
        match fs::symlink_metadata(parent) {
            Ok(meta) if bt_platform::cleanup::is_link(&meta) => {
                return Err(said(Text::CleanupLink));
            }
            Ok(_) => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
    }
    match fs::symlink_metadata(root) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
        Ok(meta) => {
            inspect_tree(root, &meta)?;
            Ok(true)
        }
    }
}
fn inspect_tree(path: &Path, meta: &fs::Metadata) -> io::Result<()> {
    if bt_platform::cleanup::is_link(meta) {
        return Err(said_of(Text::CleanupLink, path.display()));
    }
    if meta.is_dir() {
        for item in fs::read_dir(path)? {
            let path = item?.path();
            inspect_tree(&path, &fs::symlink_metadata(&path)?)?;
        }
    } else if meta.is_file() {
        if meta.permissions().readonly() {
            return Err(said(Text::ShellProfileReadOnly));
        }
        bt_platform::cleanup::probe_file(path).map_err(|e| named_if_busy(e, path))?;
    } else {
        return Err(said(Text::CleanupRoot));
    }
    Ok(())
}
fn remove_tree(path: &Path) -> io::Result<()> {
    let meta = fs::symlink_metadata(path)?;
    if bt_platform::cleanup::is_link(&meta) {
        return Err(said(Text::CleanupLink));
    }
    if meta.is_dir() {
        // Use std's native recursive deletion (which does not traverse directory
        // links), after the whole-tree refusal pass. Do not build a path-based
        // recursive deleter that could follow a parent replaced during the walk.
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
    }
}
fn system_remove(worker: &WorkerCtx, remover: Remover, exe: &Path, lang: Lang) -> Vec<Entry> {
    match remover {
        Remover::Explorer => crate::explorer_menu::cleanup_registrations(worker)
            .into_iter()
            .map(|(name, result)| {
                use crate::explorer_menu::CleanupRegistration;
                Entry::new(
                    format!(
                        "{} ({})",
                        name.in_lang(lang),
                        Text::CleanupKindPerCopy.in_lang(lang)
                    ),
                    match result {
                        CleanupRegistration::Removed => Fate::Removed,
                        CleanupRegistration::Absent => Fate::Absent,
                        CleanupRegistration::Other(path) => Fate::Left(vec![path]),
                        CleanupRegistration::Refused(reason) => Fate::Refused(Why::Other(reason)),
                    },
                )
            })
            .collect(),
        Remover::Toast => vec![Entry::new(
            label(mark_of(Remover::Toast), lang),
            match bt_platform::cleanup::remove_toast_identity() {
                Ok(true) => Fate::Removed,
                Ok(false) => Fate::Absent,
                Err(e) => Fate::Refused(Why::Other(e)),
            },
        )],
        Remover::Entrance => entrance_entries(
            bt_platform::host_platform(),
            exe,
            lang,
            bt_platform::logon_hook::clean,
        ),
        Remover::StartAtSignIn => sign_in_entries(bt_platform::host_platform(), lang, || {
            crate::start_at_sign_in::uninstall_sign_in(exe)
        }),
        _ => Vec::new(),
    }
}

/// **The connector secrets' row, run**: the mail accounts and calendars `settings.json` in the
/// data folder `data` names, read before anything of the folder goes; then the store of the account whose
/// data folder is `data` and whose home is `home` cleared on the door's worker
/// (`bt_platform::secret_store::SecretStore::clear_secrets`); said by [`secret_entries`].
fn secret_entries_in(worker: &WorkerCtx, data: &Path, home: &Path, lang: Lang) -> Vec<Entry> {
    let connectors = crate::persist::SettingsStore::peek_connectors(data);
    secret_entries(
        lang,
        &connectors.mail,
        &connectors.calendar,
        bt_platform::secret_store::SecretStore::for_account(data, home).clear_secrets(worker),
    )
}

/// **The connector secrets' row** (0.5.0 ticket T-05-SECRET-STORE): one line per secret the
/// store held, named by its key — never its value — and, for a mail account's, by the account's
/// address and incoming server, with what came of its removal; what stood in the store's folder
/// and is not the store's, left and said; or the row's `not present`. Then **one line per mail
/// account** `accounts` names (0.5.0 T-05-CONNECTOR-ACCOUNTS; MCN revision (l) §9): its address
/// and its provider's server, and that its app password still works there until the person
/// revokes it — whatever the store held, since the provider issued the password either way. And
/// **one line per calendar** `calendars` names (0.5.0 T-05-ICS-READER): its name and host, and that
/// its private address still opens the calendar until the person resets it at the provider.
fn secret_entries(
    lang: Lang,
    accounts: &[bt_persist::MailAccountV1],
    calendars: &[bt_persist::CalendarAccountV1],
    cleared: Result<
        bt_platform::secret_store::SecretsCleared,
        bt_platform::secret_store::SecretError,
    >,
) -> Vec<Entry> {
    let label = label(mark_of(Remover::Secrets), lang);
    let named = |account: &bt_persist::MailAccountV1| {
        format!("{} ({})", account.address, account.imap.host)
    };
    let calendar_named =
        |calendar: &bt_persist::CalendarAccountV1| format!("{} ({})", calendar.name, calendar.host);
    let revoke = accounts
        .iter()
        .map(|account| {
            Entry::new(
                format!("{label}: {}", named(account)),
                Fate::Kept(Text::CleanupMailRevoke),
            )
        })
        .chain(calendars.iter().map(|calendar| {
            Entry::new(
                format!("{label}: {}", calendar_named(calendar)),
                Fate::Kept(Text::CleanupCalendarReset),
            )
        }));
    let cleared = match cleared {
        Ok(cleared) => cleared,
        Err(error) => {
            let mut entries = vec![Entry::new(
                &label,
                Fate::Refused(Why::Other(error.to_string())),
            )];
            entries.extend(revoke);
            return entries;
        }
    };
    let mut entries: Vec<Entry> = cleared
        .items
        .into_iter()
        .map(|(name, removed)| {
            let account = accounts.iter().find(|account| {
                crate::connector_accounts::password_key_of(&account.id)
                    .is_ok_and(|key| key.to_string() == name)
            });
            let calendar = calendars.iter().find(|calendar| {
                crate::connector_accounts::address_key_of(&calendar.id)
                    .is_ok_and(|key| key.to_string() == name)
            });
            Entry::new(
                match (account, calendar) {
                    (Some(account), _) => format!("{label}: {name} {}", named(account)),
                    (None, Some(calendar)) => {
                        format!("{label}: {name} {}", calendar_named(calendar))
                    }
                    (None, None) => format!("{label}: {name}"),
                },
                removed.map_or_else(
                    |error| Fate::Refused(Why::Other(error.to_string())),
                    |()| Fate::Removed,
                ),
            )
        })
        .collect();
    if !cleared.left.is_empty() {
        entries.push(Entry::new(&label, Fate::LeftNotOurs(cleared.left)));
    }
    if entries.is_empty() {
        entries.push(Entry::new(&label, Fate::Absent));
    }
    entries.extend(revoke);
    entries
}

/// **The sign-in entry's row** (0.4.10 plan row 22a): the switch's `Run\Folio` value, removed with
/// Windows' own Startup-apps switch of its name when it names this copy or a program that is gone
/// (`start_at_sign_in::uninstall_sign_in_in`); another copy's is left and said, another program's
/// value under the name is left as it is. No entry is the row's `not present` line, so the door's
/// output on an account that never pressed the switch is what it was before the row had a
/// remover, and off Windows (the macOS half is row 22b) nothing is asked.
fn sign_in_entries(
    platform: HostPlatform,
    lang: Lang,
    remove: impl FnOnce() -> crate::start_at_sign_in::SignInRemoval,
) -> Vec<Entry> {
    use crate::start_at_sign_in::SignInRemoval;
    let label = label(mark_of(Remover::StartAtSignIn), lang);
    if platform != HostPlatform::Windows {
        return vec![Entry::new(label, Fate::Absent)];
    }
    let fate = match remove() {
        SignInRemoval::Absent => Fate::Absent,
        SignInRemoval::Removed => Fate::Removed,
        SignInRemoval::LeftAnotherCopy(program) => Fate::Left(vec![program]),
        SignInRemoval::LeftUnchecked(_) => Fate::Kept(Text::CleanupSignInUnchecked),
        SignInRemoval::LeftNotOurs => Fate::LeftNotOurs(vec![PathBuf::from(format!(
            r"HKCU\{}\{}",
            bt_platform::logon_hook::RUN_KEY,
            bt_platform::sign_in_entry::ENTRY_NAME
        ))]),
        SignInRemoval::Refused(reason) => Fate::Refused(Why::Other(reason)),
    };
    vec![Entry::new(label, fate)]
}

/// **The update entrance's row** (U-22; `docs/plans/design/self-update-2026-09-16.md`
/// §(b).3): this copy's entrances under the `Run` key — values of the door's own
/// shape (`logon_hook::clean_by`: the name `FolioUpdate-<txn8>`, the command
/// `"<rescue>" --update-recover`) naming its installation home `H`, or a program
/// that no longer exists — are removed by `clean`, the entrance door's own
/// remover; another copy's live entrance is left and said; every other value of
/// the key is left, and a value whose name is not the door's is never read
/// (`logon_hook::clean_in`; 0.4.10 plan row 68b, review N1). Only Windows has
/// this entrance (the macOS LaunchAgent is U-26's).
fn entrance_entries(
    platform: HostPlatform,
    exe: &Path,
    lang: Lang,
    clean: impl FnOnce(
        &Path,
    ) -> Result<
        Vec<(String, bt_platform::logon_hook::Cleaned)>,
        bt_platform::logon_hook::Refusal,
    >,
) -> Vec<Entry> {
    use bt_platform::logon_hook::Cleaned;
    let label = label(mark_of(Remover::Entrance), lang);
    let home = match platform {
        HostPlatform::Windows => crate::update_txn::Home::of(platform, exe),
        HostPlatform::MacOs | HostPlatform::OtherUnix => None,
    };
    let Some(home) = home else {
        return vec![Entry::new(label, Fate::Absent)];
    };
    match clean(home.root()) {
        Err(refusal) => vec![Entry::new(
            label,
            Fate::Refused(Why::Other(refusal.to_string())),
        )],
        Ok(cleaned) if cleaned.is_empty() => vec![Entry::new(label, Fate::Absent)],
        Ok(cleaned) => cleaned
            .into_iter()
            .map(|(name, fate)| {
                Entry::new(
                    format!("{label}: {name}"),
                    match fate {
                        Cleaned::Removed => Fate::Removed,
                        Cleaned::Left(program) => Fate::Left(vec![program]),
                        Cleaned::Refused(refusal) => Fate::Refused(Why::Other(refusal.to_string())),
                    },
                )
            })
            .collect(),
    }
}
/// **`BT_UNINSTALL_ROOT` is a test instrument, and a shipped build does not read it.**
///
/// It redirects the whole door — every data root, profile, module, agent root and temp
/// file — into a fixture tree. In a release build that is not a sandbox but a silent
/// failure: a stray or inherited value would make a production cleanup report every
/// real integration "not present" and exit 0 with the machine untouched, and the one
/// thing a person runs an uninstaller to learn is whether their machine is clean. A
/// notice on stdout would leave the same run doing nothing; refusing to read the
/// variable at all leaves no run that can lie. Debug and test builds keep the door (the
/// fixture layout is in docs/BT-ENVIRONMENT.md); nothing in `scripts/` sets it, so no
/// release-binary test relies on it.
const SANDBOX_DOOR: bool = cfg!(any(debug_assertions, test));

fn sandbox_root(honoured: bool, value: Option<OsString>) -> Option<PathBuf> {
    value.filter(|_| honoured).map(PathBuf::from)
}

/// **The standalone entry both verbs' processes take, once** — the process's
/// main thread becomes this worker for good, and every wait the door makes (the
/// Explorer registrations' worker, the asker's end) is a worker's wait
/// (`docs/plans/design/thread-door-2026-09-26.md` revision (c)6).
pub(crate) const DOOR_ENTRY: &str = "folio-uninstall-cleanup";

/// **Enter the door's one standalone main** and run `body` on it.
///
/// Both uninstall verbs are answered first in `fn main`, above the argument
/// parse, on a main thread that has no role yet, and each enters once: the
/// entry cannot be refused there.
pub(crate) fn standalone<R>(body: impl FnOnce(&WorkerCtx) -> R) -> R {
    bt_platform::admission::enter_standalone_main(DOOR_ENTRY, body).expect(
        "the uninstaller's door is answered first in `fn main`, on a main thread with no role, \
         and enters once",
    )
}

/// Enter the copied native remover's own standalone main. Its private argv
/// word is checked before console adoption and before any window path.
pub(crate) fn remover_standalone<R>(body: impl FnOnce(&WorkerCtx) -> R) -> R {
    bt_platform::admission::enter_standalone_main("folio-uninstall-remove", body).expect(
        "the native remover is answered first in `fn main`, on a main thread with no role, and \
         enters once",
    )
}

/// The door, for either verb: `--uninstall-cleanup [--purge]`, or
/// `--uninstall [--remove-data] [--after-pid <pid>]` (T-UNINSTALL-UX).
pub(crate) fn run(door: crate::cli::UninstallDoor) -> i32 {
    standalone(|worker| run_within(worker, door))
}

fn run_within(worker: &WorkerCtx, door: crate::cli::UninstallDoor) -> i32 {
    let (purge, asked) = match door {
        crate::cli::UninstallDoor::Cleanup { purge } => (purge, None),
        crate::cli::UninstallDoor::Uninstall { remove_data, after } => (remove_data, Some(after)),
    };
    let scope = std::env::current_exe().and_then(|exe| {
        if let Some(root) = sandbox_root(SANDBOX_DOOR, std::env::var_os("BT_UNINSTALL_ROOT")) {
            Scope::sandbox(&root, exe)
        } else {
            Scope::resolve(
                exe,
                bt_platform::host_platform(),
                |key| std::env::var_os(key),
                std::env::temp_dir(),
                false,
            )
        }
    });
    let report = match scope {
        Err(e) => Report::new(vec![Entry::new("Folio", Fate::Refused(Why::of(&e)))]),
        Ok(scope) => {
            let system = |scope: &Scope, remover| {
                if remover == Remover::Secrets {
                    // In a sandbox too: the store's places are the sandbox's data folder and
                    // home, so the door the package managers run is the one a test runs.
                    secret_entries_in(worker, &scope.data[0], &scope.home, scope.lang)
                } else if scope.sandbox.is_some() {
                    vec![Entry::new(format!("{remover:?} (sandbox)"), Fate::Absent)]
                } else if remover == Remover::UpdateHome {
                    // The recorded update homes, beside this copy's own (row 68e).
                    recorded_update_homes(
                        worker,
                        &label(mark_of(Remover::UpdateHome), scope.lang),
                        &scope.update_homes_records,
                        scope.update_home.as_deref(),
                    )
                } else {
                    system_remove(worker, remover, &scope.exe, scope.lang)
                }
            };
            match asked {
                None => execute(&scope, purge, |remover| system(&scope, remover), None),
                Some(after) => {
                    let lang = door_language(&scope, &bt_platform::os_ui_language());
                    // Every owner's own words too: the door's process speaks one language.
                    crate::i18n::install(lang);
                    let scope = scope.speaking(lang);
                    let asker = after.and_then(|pid| {
                        Some(Running {
                            pid,
                            started: bt_platform::install_flip::started_of(pid)?,
                        })
                    });
                    uninstall(
                        worker,
                        &scope,
                        asker,
                        AFTER_PID_WITHIN,
                        || {
                            bt_platform::deferred_removal::room_here(&the_processes_to_outlive(
                                asker,
                            ))
                        },
                        |scope, program| {
                            execute(
                                scope,
                                purge,
                                |remover| system(scope, remover),
                                Some(program),
                            )
                        },
                        |scope, start| {
                            remove_the_program(
                                worker,
                                scope,
                                crate::install_channel::channel_of(&scope.exe),
                                bt_platform::host_platform(),
                                installed_members,
                                &the_processes_to_outlive(asker),
                                |worker, removal, home| {
                                    bt_platform::deferred_removal::schedule(
                                        worker,
                                        removal,
                                        home,
                                        REMOVER_READY_WITHIN,
                                        start,
                                    )
                                },
                            )
                        },
                    )
                }
            }
        }
    };
    bt_platform::write_to_console(&report.stdout());
    bt_platform::write_std_error(report.stderr().as_bytes());
    // **The Settings road has nobody reading a console**: the Folio that asked
    // has gone, and this process was started with none. A run that did not
    // complete is said in the box a windowless process can raise; a run that
    // did says nothing, because the program's disappearance is the answer.
    if matches!(asked, Some(Some(_))) && report.code != 0 {
        bt_platform::standalone_alert(crate::APP_NAME, &report.stdout());
    }
    report.code
}

/// **How long the door waits for the Folio that asked for its own uninstall
/// to end** (`--after-pid`) before it answers that a Folio is running: the
/// asker is past its last act when it starts the door, and what is left of it
/// is the process's own exit.
pub(crate) const AFTER_PID_WITHIN: Duration = Duration::from_secs(60);

/// How often the door looks again for the asker's end.
const AFTER_PID_POLL: Duration = Duration::from_millis(100);

/// **How long the door waits for the remover it started to say it is ready**
/// (`bt_platform::deferred_removal::schedule`, 0.4.10 plan row 14): a fresh
/// copy of this executable must start — a new file an antivirus may scan
/// first — parse the plan it inherits and print its ready line. A remover
/// that has not by then is stopped and the program's row says why; its copy
/// is discarded, on the remover's delete backoff while the stopped image still
/// holds it (Windows, plan row 65), and only a copy held past that is left for
/// the next purge's "Uninstaller staging" row; nothing has been removed.
const REMOVER_READY_WITHIN: Duration = Duration::from_secs(10);

/// **The language the `--uninstall` door speaks**: the one `settings.json`
/// names in the data directory Folio would open (`persist::as_it_stands` over
/// the current and the previous name), resolved against `os` — the OS's UI
/// language — when it names `System` or there is no file, and English past
/// that (`i18n::resolve`). Read through `SettingsStore::peek_language`, as
/// every door process reads it: it asks nobody who writes the directory.
fn door_language(scope: &Scope, os: &str) -> Lang {
    let home = match scope.data.as_slice() {
        [current, previous, ..] => Some(crate::persist::as_it_stands(
            current.clone(),
            previous.clone(),
        )),
        [current] => Some(current.clone()),
        [] => None,
    };
    crate::resolved_language_on(
        home.map_or(bt_persist::LanguageV1::System, |home| {
            crate::persist::SettingsStore::peek_language(&home)
        }),
        os,
    )
}

/// **Whether `asker` has ended within `within`**, looked at every
/// [`AFTER_PID_POLL`] on the door's worker: by its pid and start instant, so a
/// pid handed to another process is not waited for. The deadline is set and
/// read on `clock`, and each pause is the clock's
/// (T-UNINSTALL-DOOR-AFTER-PID-WAIT-ON-A-CLOCK): [`WallClock`] in the product
/// ([`uninstall`]); a test hands `update_apply::CountedClock`, so the budget's
/// end is a count of pauses, never a real minute.
fn waited_for(worker: &WorkerCtx, clock: &dyn WaitClock, asker: Running, within: Duration) -> bool {
    let until = clock.now() + within;
    while bt_platform::install_flip::still_running(asker) {
        let left = until.saturating_duration_since(clock.now());
        if left.is_zero() {
            return false;
        }
        clock.pause(worker, AFTER_PID_POLL.min(left));
    }
    true
}

/// **`--uninstall`, after its scope is known** (T-UNINSTALL-UX): the asker's
/// end first, when one was named; then the cleanup (`cleanup`, the door's
/// `execute`), which runs the program's own files (`program`) as its step
/// after its removal rows and before any purge, only when no row refused. A
/// cleanup that did not complete keeps the program — it is the one thing that
/// can run the cleanup again — and says so. The asker's end is waited for on
/// the real clock ([`WallClock`]); [`uninstall_on`] is the same door on the
/// clock it is handed.
///
/// **Where the remover can run is decided before anything is touched**
/// (0.4.11 plan row 12): `room` reads, after the asker's end, the room this
/// process's job leaves a remover that waits for the processes it will wait
/// for (`deferred_removal::room_here` over [`the_processes_to_outlive`]), and
/// the program's step is handed the start it allows. Where no remover can
/// outlive the door — a job that lets no child leave and ends its processes at
/// its close, counts them, or is waited for by a process the remover would
/// wait for — the door answers [`NO_ROOM_FOR_THE_REMOVER`] and touches
/// nothing, rather than removing the cleanup's rows and then keeping the
/// program it cannot remove (the 0.4.10 rehearsal's G4, C7: `uninstall.cmd`
/// under `Start-Process -Wait`, whose start out of the job was refused after
/// the hooks and the sign-in entry had gone). A room that cannot be read is a
/// refusal with Windows' words, and nothing is changed either.
fn uninstall(
    worker: &WorkerCtx,
    scope: &Scope,
    asker: Option<Running>,
    within: Duration,
    room: impl FnOnce() -> io::Result<Room>,
    cleanup: impl FnOnce(&Scope, ProgramStep<'_>) -> Report,
    program: impl FnOnce(&Scope, RemoverStart) -> Vec<Entry>,
) -> Report {
    uninstall_on(
        worker, &WallClock, scope, asker, within, room, cleanup, program,
    )
}

/// **The door's exit when no remover it could start would outlive it**
/// ([`uninstall`]): nothing was changed. 1 is a refused row and 2 a running
/// Folio; `uninstall.cmd` says what to do instead for this one.
pub(crate) const NO_ROOM_FOR_THE_REMOVER: i32 = 3;

/// [`uninstall`], with the wait for the asker's end ([`waited_for`]) set,
/// read and paused on `clock` (T-UNINSTALL-DOOR-AFTER-PID-WAIT-ON-A-CLOCK).
#[expect(
    clippy::too_many_arguments,
    reason = "the door's own ordering seam: each argument is a step or a fact the ordering reads"
)]
fn uninstall_on(
    worker: &WorkerCtx,
    clock: &dyn WaitClock,
    scope: &Scope,
    asker: Option<Running>,
    within: Duration,
    room: impl FnOnce() -> io::Result<Room>,
    cleanup: impl FnOnce(&Scope, ProgramStep<'_>) -> Report,
    program: impl FnOnce(&Scope, RemoverStart) -> Vec<Entry>,
) -> Report {
    uninstall_waiting(
        worker,
        scope,
        asker,
        within,
        |worker, asker, within| waited_for(worker, clock, asker, within),
        room,
        cleanup,
        program,
    )
}

/// The same ordering with the process wait supplied as a behavior seam. Tests
/// use a readiness/release handshake here, so the ordering proof contains no
/// sleep chosen to make a child "probably" still alive.
#[expect(
    clippy::too_many_arguments,
    reason = "the door's own ordering seam: each argument is a step or a fact the ordering reads"
)]
fn uninstall_waiting(
    worker: &WorkerCtx,
    scope: &Scope,
    asker: Option<Running>,
    within: Duration,
    wait: impl FnOnce(&WorkerCtx, Running, Duration) -> bool,
    room: impl FnOnce() -> io::Result<Room>,
    cleanup: impl FnOnce(&Scope, ProgramStep<'_>) -> Report,
    program: impl FnOnce(&Scope, RemoverStart) -> Vec<Entry>,
) -> Report {
    if let Some(asker) = asker
        && !wait(worker, asker, within)
    {
        return Report::blocked(Why::Said(Text::CleanupRunning)).in_lang(scope.lang);
    }
    let start = match room() {
        Ok(Room::OutOfTheJob) => RemoverStart::OutOfTheJob,
        Ok(Room::InsideTheJob) => RemoverStart::InsideTheJob,
        Ok(Room::Nowhere(why)) => {
            return Report::outlived(Why::Said(no_room_said(why))).in_lang(scope.lang);
        }
        Err(error) => {
            return Report::new(vec![Entry::new("Folio", Fate::Refused(Why::of(&error)))])
                .noticing(vec![Text::UninstallRoomUnread])
                .in_lang(scope.lang);
        }
    };
    let mut program = Some(program);
    let mut step = |scope: &Scope| {
        program
            .take()
            .map_or_else(Vec::new, |program| program(scope, start))
    };
    let mut report = cleanup(scope, &mut step);
    if program.is_some() && report.code != 0 {
        report.entries.push(Entry::new(
            program_label(scope.lang),
            Fate::Kept(Text::UninstallProgramKept),
        ));
    }
    report
}

/// **The door's sentence for a job that leaves its remover no room**, one per reason.
const fn no_room_said(why: NoRoom) -> Text {
    match why {
        NoRoom::EndsItsProcessesAtItsClose => Text::UninstallNoRoomForTheRemover,
        NoRoom::CountsItsProcesses => Text::UninstallNoRoomCountedProcesses,
        NoRoom::WaitedForFromOutside => Text::UninstallNoRoomWaitedFromOutside,
    }
}

/// The program row's label: `Program files (per-copy)`.
fn program_label(lang: Lang) -> String {
    format!(
        "{} ({})",
        Text::UninstallProgramMark.in_lang(lang),
        Text::CleanupKindPerCopy.in_lang(lang)
    )
}

/// **Whom the program's removal waits for**: the door's parent — the process
/// showing the door's lines, the script's console on the zip's road — the door
/// itself, and the asker when one was named.
fn the_processes_to_outlive(asker: Option<Running>) -> Vec<Running> {
    let me = std::process::id();
    bt_platform::install_flip::parent_of_this_process()
        .into_iter()
        .chain(
            bt_platform::install_flip::started_of(me).map(|started| Running { pid: me, started }),
        )
        .chain(asker)
        .collect()
}

/// **The command a package manager uninstalls its copy with** (release read M6).
///
/// A manager with an uninstall hook runs the cleanup itself (scoop's
/// `pre_uninstall`), and so does Homebrew's `--zap` (the cask's `zap` stanza runs
/// it; the copy's marker says no hook because Homebrew runs uninstall steps on
/// every upgrade). Otherwise — winget, which runs nothing of Folio's — the
/// cleanup goes first, joined so that the manager runs **only when the cleanup
/// completed**: the cleanup answers 1 when a removal was refused and 2 when a
/// Folio is running (which the Settings row's own Folio is, so the row says to
/// close it first), and a manager that ran after either would take the program
/// and leave its marks — an Explorer verb and agent hooks naming a missing
/// program. `&&` is that join in `cmd`; Windows PowerShell 5.1, the shell
/// Windows Terminal opens by default, has no `&&` and runs everything after `;`
/// whatever the exit code. So the line is handed to `cmd /c`, which reads it the
/// same way pasted into `cmd`, Windows PowerShell 5.1 or PowerShell 7.
pub(crate) fn manager_uninstall(manager: Manager, uninstall_hook: bool) -> String {
    let command = match manager {
        Manager::Scoop => "scoop uninstall folio",
        Manager::Homebrew => "brew uninstall --zap folio",
        Manager::Winget => "winget uninstall --id WeiyiShi.Folio --exact",
    };
    if uninstall_hook || manager == Manager::Homebrew {
        command.to_owned()
    } else {
        format!("cmd /c \"folio --uninstall-cleanup && {command}\"")
    }
}

/// **The package manager that installed this copy, and its uninstall line**, or
/// `None` for a copy that may remove itself — and while the channel is not yet
/// known (`install_channel::channel`), which offers the button: the uninstaller
/// asks the question again for itself, and leaves a managed copy to its manager
/// (T-UNINSTALL-UX). Read by the Settings rows.
pub(crate) fn managed_uninstall() -> Option<(Manager, String)> {
    match crate::install_channel::channel()? {
        crate::install_channel::Channel::Managed {
            manager,
            uninstall_hook,
        } => Some((manager, manager_uninstall(manager, uninstall_hook))),
        _ => None,
    }
}

/// **A package manager's own name**, as it writes it: a proper noun, in no
/// column of the table.
#[must_use]
pub(crate) const fn manager_name(manager: Manager) -> &'static str {
    match manager {
        Manager::Scoop => "Scoop",
        Manager::Homebrew => "Homebrew",
        Manager::Winget => "winget",
    }
}

/// **The program's own files, handed to the remover** (T-UNINSTALL-UX) — or,
/// for a copy a package manager installed, its command and nothing removed.
/// What is removed is derived from the running executable ([`program_plan`]);
/// `schedule` is `bt_platform::deferred_removal::schedule` in the product, and
/// the copied native remover lives in a random private directory below the
/// account's Folio local-data directory (the sandbox's in a test).
fn remove_the_program(
    worker: &WorkerCtx,
    scope: &Scope,
    channel: crate::install_channel::Channel,
    platform: HostPlatform,
    members: impl FnOnce(&Path) -> Result<Vec<bt_winres::release_manifest::Member>, String>,
    after: &[Running],
    schedule: impl FnOnce(&WorkerCtx, &Removal, &Path) -> io::Result<()>,
) -> Vec<Entry> {
    let label = program_label(scope.lang);
    if let crate::install_channel::Channel::Managed {
        manager,
        uninstall_hook,
    } = channel
    {
        return vec![Entry::new(
            label,
            Fate::Managed(manager_uninstall(manager, uninstall_hook)),
        )];
    }
    let plan = match program_plan(worker, &scope.exe, platform, members) {
        Ok(plan) => plan,
        Err(why) => return vec![Entry::new(label, Fate::Refused(why))],
    };
    let row = format!("{label}: {}", plan.root.display());
    let mut waited = after.to_vec();
    let program: &Path = &plan.program;
    match bt_platform::install_flip::running_from(program) {
        Ok(running) => {
            for process in running {
                if !waited.contains(&process) {
                    // **A running copy is asked to quit before it is waited for** (0.4.10 plan row
                    // 87, part 87a; R9): with its last window's close keeping the run, a copy a
                    // person left put away would otherwise be waited for until "Still running".
                    // Folio's quit from outside writes its layout and leaves; this process, the
                    // door, is waited for and not asked.
                    if process.pid != std::process::id() {
                        let _ = bt_platform::install_flip::ask(
                            process,
                            &[program],
                            bt_platform::install_flip::Ask::Quit,
                        );
                    }
                    waited.push(process);
                }
            }
        }
        Err(error) => {
            return vec![Entry::new(label, Fate::Refused(Why::of(&error)))];
        }
    }
    let fallback_name = program
        .file_name()
        .unwrap_or_else(|| std::ffi::OsStr::new("folio"))
        .to_os_string();
    let removal = Removal {
        program: plan.program,
        program_identity: plan.program_identity,
        after: waited
            .into_iter()
            .map(|process| WaitFor {
                process,
                name: bt_platform::install_flip::image_name(process)
                    .unwrap_or_else(|| fallback_name.clone()),
            })
            .collect(),
        items: plan.items,
        folder: plan.folder,
        words: FailureWords {
            title: crate::APP_NAME.to_owned(),
            still_running: Text::UninstallStillRunning.in_lang(scope.lang).to_owned(),
            files_left: Text::UninstallFilesLeft.in_lang(scope.lang).to_owned(),
            result_at: Text::UninstallResultAt.in_lang(scope.lang).to_owned(),
        },
    };
    let mut entries = vec![Entry::new(
        &row,
        match schedule(worker, &removal, &scope.remover_home) {
            Ok(()) => Fate::Scheduled,
            Err(error) => Fate::Refused(Why::of(&error)),
        },
    )];
    if !plan.not_ours.is_empty() {
        entries.push(Entry::new(row, Fate::LeftNotOurs(plan.not_ours)));
    }
    entries
}

/// **What the program is, on this machine**: the folder or bundle it runs
/// from, what in it is removed, the folder to remove afterwards if it is then
/// empty, and what stands in it that the build did not install.
#[derive(Debug, PartialEq, Eq)]
struct ProgramPlan {
    root: PathBuf,
    program: PathBuf,
    program_identity: FileIdentity,
    items: Vec<Item>,
    folder: Option<PathBuf>,
    not_ours: Vec<PathBuf>,
}

/// **The program's files, derived from the running executable and nothing
/// else** (T-UNINSTALL-UX, "the deleter refuses to remove anything but the
/// folder the running executable lives in").
///
/// The executable's path is resolved first, so the folder above what is
/// removed carries no link; then:
/// - **Windows**: the release manifest's members (`members`, the running
///   `folio.exe`'s own manifest in the product), the executable, the Explorer
///   package, the install marker and the update's installation home, each
///   only where it exists — and the folder itself, afterwards, only if empty.
///   Everything else in the folder is named as not Folio's and stays.
/// - **A macOS bundle**: the bundle, whole.
/// - **Anything else**: the executable.
///
/// Every item is looked at without following links, and a directory is walked
/// whole: a link or junction at the bundle/item name or below it refuses the
/// whole plan. Ancestors above that name are canonicalized; macOS itself has
/// linked ancestors in ordinary launch paths.
fn program_plan(
    worker: &WorkerCtx,
    exe: &Path,
    platform: HostPlatform,
    members: impl FnOnce(&Path) -> Result<Vec<bt_winres::release_manifest::Member>, String>,
) -> Result<ProgramPlan, Why> {
    let unresolved_root = crate::install_channel::install_root(exe, platform)
        .filter(|root| root.parent().is_some())
        .ok_or(Why::Said(Text::CleanupRoot))?;
    if platform == HostPlatform::MacOs && exe.parent() != Some(unresolved_root.as_path()) {
        refuse_bundle_chain(worker, &unresolved_root, exe)?;
    }
    let exe =
        bt_platform::handoff::strip_verbatim_prefix(&bt_platform::instance::canonical_path(exe));
    let program_identity = FileIdentity::of(&exe).map_err(|error| Why::of(&error))?;
    let root = crate::install_channel::install_root(&exe, platform)
        .filter(|root| root.parent().is_some())
        .ok_or(Why::Said(Text::CleanupRoot))?;
    if exe.parent() != Some(root.as_path()) {
        let items = tree_items(worker, &root)?;
        return Ok(ProgramPlan {
            items,
            root,
            program: exe,
            program_identity,
            folder: None,
            not_ours: Vec::new(),
        });
    }
    if platform != HostPlatform::Windows {
        return Ok(ProgramPlan {
            items: vec![Item::File {
                path: exe.clone(),
                expected: program_identity.clone(),
            }],
            root,
            program: exe,
            program_identity,
            folder: None,
            not_ours: Vec::new(),
        });
    }
    let members = members(&exe).map_err(Why::Other)?;
    let mut items = Vec::new();
    let mut not_ours = Vec::new();
    for member in members {
        let path = root.join(&member.name);
        match fs::symlink_metadata(&path) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(Why::of(&error)),
            Ok(meta) if bt_platform::cleanup::is_link(&meta) => {
                return Err(Why::SaidOf(Text::CleanupLink, path.display().to_string()));
            }
            Ok(meta) if meta.is_file() => {
                let actual = FileIdentity::of(&path).map_err(|error| Why::of(&error))?;
                let expected = FileIdentity {
                    size: member.size,
                    sha256: member.sha256,
                };
                if actual == expected {
                    items.push(Item::File { path, expected });
                } else {
                    not_ours.push(path);
                }
            }
            Ok(_) => not_ours.push(path),
        }
    }
    items.push(Item::File {
        path: exe.clone(),
        expected: program_identity.clone(),
    });
    for name in [
        bt_platform::msix::PACKAGE_FILE_NAME,
        crate::install_channel::MARKER_FILE_NAME,
    ] {
        let path = root.join(name);
        match fs::symlink_metadata(&path) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(Why::of(&error)),
            Ok(meta) if bt_platform::cleanup::is_link(&meta) => {
                return Err(Why::SaidOf(Text::CleanupLink, path.display().to_string()));
            }
            Ok(meta) if meta.is_file() => {
                let expected = FileIdentity::of(&path).map_err(|error| Why::of(&error))?;
                items.push(Item::File { path, expected });
            }
            Ok(_) => not_ours.push(path),
        }
    }
    let update_home = root.join(crate::update_txn::WINDOWS_HOME);
    match fs::symlink_metadata(&update_home) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(Why::of(&error)),
        Ok(meta) if bt_platform::cleanup::is_link(&meta) => {
            return Err(Why::SaidOf(
                Text::CleanupLink,
                update_home.display().to_string(),
            ));
        }
        Ok(meta) if meta.is_dir() => {
            items.extend(tree_items(worker, &update_home)?);
        }
        Ok(_) => not_ours.push(update_home),
    }
    let scheduled_names: Vec<OsString> = items
        .iter()
        .filter(|item| item.path().parent() == Some(root.as_path()))
        .filter_map(|item| item.path().file_name().map(std::ffi::OsStr::to_os_string))
        .collect();
    not_ours.extend(
        unowned_names(
            names_in(worker, &root).map_err(|error| Why::of(&error))?,
            &scheduled_names,
        )
        .into_iter()
        .map(|name| root.join(name)),
    );
    not_ours.sort();
    not_ours.dedup();
    Ok(ProgramPlan {
        folder: Some(root.clone()),
        root,
        program: exe,
        program_identity,
        items,
        not_ours,
    })
}

/// Names not scheduled, compared exactly as the directory returned them. On a
/// case-sensitive Windows directory `conpty.dll` and `CONPTY.DLL` are two
/// objects; the latter is neither Folio's file nor hidden from the report.
fn unowned_names(names: Vec<OsString>, scheduled: &[OsString]) -> Vec<OsString> {
    names
        .into_iter()
        .filter(|name| !scheduled.contains(name))
        .collect()
}

/// Refuse the unresolved `.app` name and every lexical component below it
/// through the launch executable before canonicalization can erase such a
/// symlink. Ancestors above the bundle name are canonicalized, not refused.
fn refuse_bundle_chain(worker: &WorkerCtx, bundle: &Path, exe: &Path) -> Result<(), Why> {
    let relative = exe
        .strip_prefix(bundle)
        .map_err(|_| Why::Said(Text::CleanupRoot))?;
    let mut path = bundle.to_path_buf();
    refuse_one_link(worker, &path)?;
    for component in relative.components() {
        path.push(component.as_os_str());
        refuse_one_link(worker, &path)?;
    }
    Ok(())
}

fn refuse_one_link(_worker: &WorkerCtx, path: &Path) -> Result<(), Why> {
    let metadata = fs::symlink_metadata(path).map_err(|error| Why::of(&error))?;
    if bt_platform::cleanup::is_link(&metadata) {
        return Err(Why::SaidOf(Text::CleanupLink, path.display().to_string()));
    }
    Ok(())
}

/// **Every name in `folder`**, on the door's worker (a worker's door: a
/// directory read).
fn names_in(_worker: &WorkerCtx, folder: &Path) -> io::Result<Vec<OsString>> {
    fs::read_dir(folder)?
        .map(|entry| entry.map(|entry| entry.file_name()))
        .collect()
}

/// **Identify every file in the tree at `path` and every directory to remove
/// after its files**, looked at without following links, on the door's worker.
/// Directories are deepest first and are removed only when empty, so a file
/// inserted after planning is never swept up by a recursive delete.
fn tree_items(_worker: &WorkerCtx, path: &Path) -> Result<Vec<Item>, Why> {
    let mut pending = vec![path.to_path_buf()];
    let mut files = Vec::new();
    let mut directories = Vec::new();
    while let Some(path) = pending.pop() {
        let meta = fs::symlink_metadata(&path).map_err(|error| Why::of(&error))?;
        if bt_platform::cleanup::is_link(&meta) {
            return Err(Why::SaidOf(Text::CleanupLink, path.display().to_string()));
        }
        if meta.is_file() {
            let expected = FileIdentity::of(&path).map_err(|error| Why::of(&error))?;
            files.push(Item::File { path, expected });
        } else if meta.is_dir() {
            directories.push(path.clone());
            for entry in fs::read_dir(&path).map_err(|error| Why::of(&error))? {
                pending.push(entry.map_err(|error| Why::of(&error))?.path());
            }
        } else {
            return Err(Why::Other(format!(
                "{} is not a regular file or directory",
                path.display()
            )));
        }
    }
    directories.sort_by(|left, right| {
        right
            .components()
            .count()
            .cmp(&left.components().count())
            .then_with(|| left.cmp(right))
    });
    files.extend(directories.into_iter().map(Item::Directory));
    Ok(files)
}

/// **The members of the release manifest the executable at `exe` carries** —
/// the text the updater reads (`update_archive::EmbeddedManifest`), so the
/// program's files are the files this build was installed as.
fn installed_members(exe: &Path) -> Result<Vec<bt_winres::release_manifest::Member>, String> {
    use crate::update_archive::ManifestSource;
    let text = crate::update_archive::EmbeddedManifest.manifest_text(exe)?;
    let manifest =
        bt_winres::release_manifest::Manifest::parse(&text).map_err(|error| error.to_string())?;
    Ok(manifest.members)
}

/// **Whether Folio's way out owes the door a start, and with what** — set when
/// *Uninstall* is pressed on the Settings card ([`arm`]), taken once at the
/// process's end ([`leave_armed`]), put back to nothing when the quit that was
/// asked for is abandoned ([`disarm`]).
static ARMED: Mutex<Option<bool>> = Mutex::new(None);

/// **Arm the way out** with the door's `--remove-data` answer.
pub(crate) fn arm(remove_data: bool) {
    if let Ok(mut armed) = ARMED.lock() {
        *armed = Some(remove_data);
    }
}

/// **Disarm the way out**: the quit asked for was abandoned, and this process
/// stays.
pub(crate) fn disarm() {
    if let Ok(mut armed) = ARMED.lock() {
        *armed = None;
    }
}

/// **Whether the way out is armed**: tests only — nothing in the product reads the flag but
/// [`leave_armed`], at the process's end.
#[cfg(test)]
pub(crate) fn armed_for_a_test() -> bool {
    ARMED.lock().is_ok_and(|armed| armed.is_some())
}

/// **The door's words for this process's way out**: `--uninstall`, then
/// `--remove-data` when asked, then `--after-pid <pid>`.
fn door_words(remove_data: bool, pid: u32) -> Vec<OsString> {
    let mut words = vec![OsString::from(crate::cli::UNINSTALL_FLAG)];
    if remove_data {
        words.push(OsString::from(crate::cli::REMOVE_DATA_FLAG));
    }
    words.push(OsString::from(crate::cli::AFTER_PID_FLAG));
    words.push(OsString::from(pid.to_string()));
    words
}

/// **The door's process as the way out starts it**: through
/// `quiet_breakaway_command`, so it outlives the asker's job and holds none of
/// the asker's standard streams — a resident Folio's are its `diagnostics.log`,
/// inside the data folder `--remove-data` removes.
fn door_command(exe: impl AsRef<std::ffi::OsStr>) -> std::process::Command {
    bt_platform::quiet_breakaway_command(exe)
}

/// **The process's last act after *Uninstall* on the Settings card**: start its
/// own executable as the door with `--after-pid` naming itself, and return —
/// the door waits for this process to end before it touches anything. Nothing
/// when nothing was armed. A start that fails is said in the box a windowless
/// process can raise, by this process, before it leaves: nobody is uninstalled,
/// and the person who pressed the button has to be told.
pub(crate) fn leave_armed() {
    let Some(remove_data) = ARMED.lock().ok().and_then(|mut armed| armed.take()) else {
        return;
    };
    let started = std::env::current_exe().and_then(|exe| {
        door_command(exe)
            .args(door_words(remove_data, std::process::id()))
            .spawn()
    });
    if let Err(error) = started {
        crate::diagnostics::note(&format!("Folio: the uninstaller did not start: {error}"));
        bt_platform::standalone_alert(
            crate::APP_NAME,
            &format!("{}\n{error}", Text::UninstallNotStarted.text()),
        );
    }
}

#[cfg(test)]
#[path = "uninstall_tests.rs"]
pub(crate) mod tests;
