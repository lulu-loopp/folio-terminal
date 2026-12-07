//! The window's own words, in the two languages this build speaks.
//!
//! # Why a table in Rust and not a resource file
//!
//! Every string in this product arrived with a *reason* beside it — a mock-up
//! line number, a wording that was tried and rejected, a length budget measured
//! against a pane. Those reasons are the expensive half; the words are the cheap
//! half. A `.ftl` or a `.json` would move the words out of the file and leave the
//! reasons behind, which is the one refactor that makes this codebase worse: the
//! next person to shorten a sentence would no longer be standing next to the
//! paragraph explaining why it is that length. So the table is Rust, the two
//! literals sit on one line of one `match` arm, and the doc comment that argued
//! for the English one now argues for both.
//!
//! It also keeps the signature the rest of the app already has.
//! [`crate::settings::SettingsRow::title`], `seat_title`, `DirFault::notice`,
//! `PreviewRefusal::notice` and a dozen others return `&'static str`, and their
//! callers hand the answer straight to a `ChromeLabel`. Choosing between two
//! literals is still `&'static str`, so this whole pass costs **zero
//! allocations** — where a resource lookup would have turned every one of those
//! into a `String` on a dialog that redraws on hover.
//!
//! # Why the language switches where you are standing
//!
//! It did not, until 2026-08-17, and the reason it did not is worth keeping
//! because it is the reason the fix has the shape it has. Theme could always be
//! switched live because the theme had a *revision*:
//! `bt_render::theme_revision()` feeds `LayoutKey.theme_rev`, so every cached
//! measurement is invalidated the instant the palette changes. Language had no
//! such number, and a language needs one more than a palette does — it changes
//! the **widths**, and this window measures widths in a great many places: the
//! `˅` menu's `min-width: 180`, the root menu's 190, the settings picker's 118,
//! `preview_button_width`, the files foot's `ellipsized_left` result, the
//! restore prompt's wrapped lines.
//!
//! What made the switch safe was reading those places instead of counting them.
//! Every one of them is re-derived by `Runtime::refresh_chrome`, which builds
//! the strip, the tooltip anchors, the feet and the whole overlay stack from
//! scratch on the frame it is called — the settings dialog measures its widest
//! option per call and says so in `settings_layout`'s own comment. So the
//! language's invalidation list is **not** the terminal font's: a face change
//! moves the cell every glyph in the grid is drawn in, and a language change
//! moves nothing in the grid at all. It moves the window's own words, and the
//! window's own words are rebuilt every frame that asks for them.
//!
//! Which leaves exactly three things that outlive a `refresh_chrome`, and they
//! are the three this slice touches:
//!
//! 1. **[`current`] itself** — an atomic now, not a `OnceLock`, so [`install`]
//!    can be called again. It is read from the layout code on the UI thread and
//!    from workers' threads, hence `Relaxed` loads of a plain word rather than a
//!    lock.
//! 2. **[`lang_revision`]** — the number that did not exist. It feeds
//!    `bt_doc::LayoutKey::lang_rev`, which is what makes the language a member
//!    of the layout's identity rather than an ambient fact about it.
//! 3. A process-lifetime string cache built out of this table must be keyed by
//!    [`Lang`] (the retired PSReadLine row's was the first; [`intern`] is the one
//!    left).
//!
//! Everything else was audited and is language-neutral by construction:
//! `profiles::title`'s cache holds names this file deliberately does not carry,
//! `settings::monospace_families` and `settings::scheme_labels` hold names out
//! of the machine and out of a folder, and `cmdrail::RailCache` contains no
//! string from this table at all.
//!
//! **What is not retranslated is what has already been said.** A toast on
//! screen, the files pane's 1300ms answer to a double-click, a preview's failure
//! banner: those are reports of a moment, they were true in the language they
//! were said in, and half of them carry an `io::Error`'s own sentence which has
//! no second column anywhere. They are not state the window is describing; they
//! are things the window told you.
//!
//! # What is deliberately **not** in this table
//!
//! * **The five profile titles** — `PowerShell 7`, `Windows PowerShell 5.1`,
//!   `WSL`, `Git Bash`, `Command Prompt`. They are compared byte for byte against
//!   the OSC 2 title the shell reports (`main.rs`'s `title_layer(...).filter(...)`
//!   guard), so a translated title would stop matching and every tab would
//!   silently start showing the program's name instead of the profile's. If
//!   Chinese profile names are ever wanted, `Profile` grows a `display_title`
//!   beside `title`; the comparison keeps the original.
//! * **`bt_platform::PROGRAM_REFUSED`** — a sentinel matched with `.contains`,
//!   which happens to read like [`Text::FilesProgramRefused`] and is not it.
//! * **Shell text.** OSC 2 titles, OSC 7 folders, `io::Error` strings and every
//!   byte a program writes into the grid are the shell's words, not ours.
//! * **Technical tokens** inside sentences: `git`, `LaTeX`, `$$…$$`, `Folio`,
//!   `64 KB`, key caps. They stay in both languages because they are names.

use std::sync::atomic::{AtomicU8, AtomicU64, Ordering};

use bt_platform::HostPlatform;

/// The language the window is drawn in — the *resolved* answer.
///
/// Two variants and not a locale string, because the table has two columns. A
/// third language is a third variant and a third literal per arm, which is the
/// shape this was chosen for; a `&str` key would be the shape that compiles with
/// a typo in it.
///
/// `repr(u8)` because the live answer is an atomic word — see [`Current`]. The
/// discriminants are also the indices of any per-language cache slots, which is
/// what [`Self::COUNT`] and [`Self::from_index`] are for: a third variant then fails to compile in the
/// one place that would otherwise have silently kept two.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[repr(u8)]
pub enum Lang {
    #[default]
    English = 0,
    Chinese = 1,
}

impl Lang {
    /// How many languages this build speaks.
    pub const COUNT: usize = 2;

    /// Every one of them, for the tests that have to read both columns.
    ///
    /// Test-only, like [`Text::ALL`]: nothing the window does walks the
    /// languages — it draws the one in force — and a constant the product
    /// carried only so that a test could read it would be shipped weight.
    #[cfg(test)]
    pub const ALL: [Self; Self::COUNT] = [Self::English, Self::Chinese];

    /// Which slot of a per-language array this language owns.
    #[must_use]
    pub const fn index(self) -> usize {
        self as usize
    }

    /// The inverse, for reading the answer back out of an atomic word.
    ///
    /// Anything that is not a discriminant is [`Self::English`] rather than a
    /// panic, and the only writer is [`Current::set`], so the arm cannot be
    /// reached — it is the same "English is the source language, not a
    /// fallback" answer [`resolve`] gives, expressed where the compiler asks
    /// for it.
    #[must_use]
    const fn from_index(index: u8) -> Self {
        match index {
            1 => Self::Chinese,
            _ => Self::English,
        }
    }
}

/// What the user asked for — the *stored* preference.
///
/// Distinct from [`Lang`] for exactly the reason `ThemeModeV1` is distinct from
/// the palette in use: `System` is an answer about the question. Someone who
/// picks it is saying "ask Windows", and storing the resolved answer instead
/// would freeze today's Windows setting into the file — so that a user who later
/// switched Windows to Chinese would find Folio still in English with no record
/// of why.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum LanguageMode {
    #[default]
    System,
    English,
    Chinese,
}

/// Which language a mode comes out as on a machine whose Windows reads
/// `os_ui_language`.
///
/// The tag is matched on its **primary subtag only** (`zh`), which is the whole
/// of the rule: `zh-Hans-CN`, `zh-CN`, `zh-TW`, `zh-Hant-HK` and a bare `zh` all
/// want Chinese, and this build has one Chinese to give them. Traditional is a
/// separate column the day somebody asks for it, and it will be a third
/// [`Lang`] variant rather than a regex on this tag.
///
/// Everything else is English, because English is the source language rather
/// than a fallback: a Japanese Windows gets the words the product was written
/// in, which is the same thing every user got before this table existed.
#[must_use]
pub fn resolve(mode: LanguageMode, os_ui_language: &str) -> Lang {
    match mode {
        LanguageMode::English => Lang::English,
        LanguageMode::Chinese => Lang::Chinese,
        LanguageMode::System => {
            let primary = os_ui_language
                .split(['-', '_'])
                .next()
                .unwrap_or_default()
                .to_ascii_lowercase();
            if primary == "zh" {
                Lang::Chinese
            } else {
                Lang::English
            }
        }
    }
}

/// The language in force, and how many times it has moved.
///
/// A type rather than two loose statics, and the reason is testability and not
/// tidiness: the whole of the swap's contract — the answer changes, the revision
/// advances, installing what is already in force advances nothing, and every
/// thread sees it — is a property of *this*, and a test can build one of its own
/// and pin all four without touching the process's. Flipping the real one under
/// a test suite that runs its cases in parallel would leave every other test
/// that reads a word off this table racing a language it did not ask for.
///
/// Two words and not one `RwLock<(Lang, u64)>`, because [`current`] is called
/// from inside layout loops that measure one label at a time: it has to be an
/// unlocked load. The pair is never read atomically together and never needs to
/// be — a reader that saw the new language with the old revision would be a
/// frame that redrew correctly and re-drew again, and there is no reader that
/// takes the revision alone and does something with it.
struct Current {
    lang: AtomicU8,
    revision: AtomicU64,
}

impl Current {
    const fn new() -> Self {
        Self {
            lang: AtomicU8::new(Lang::English as u8),
            revision: AtomicU64::new(0),
        }
    }

    fn get(&self) -> Lang {
        Lang::from_index(self.lang.load(Ordering::Relaxed))
    }

    fn revision(&self) -> u64 {
        self.revision.load(Ordering::Relaxed)
    }

    /// Put a language in force, and say whether that was a change.
    ///
    /// The revision advances only on a real change, which is what lets
    /// `Runtime::adopt_new_language` treat the answer as "is there anything to
    /// repaint": a settings row re-pressed on the value it already wears must
    /// not cost a re-layout of every typeset band in the window.
    fn set(&self, lang: Lang) -> bool {
        if self.get() == lang {
            return false;
        }
        self.lang.store(lang as u8, Ordering::Relaxed);
        self.revision.fetch_add(1, Ordering::Relaxed);
        true
    }
}

/// The one this process draws in.
static CURRENT: Current = Current::new();

/// Name the language this window draws in, and say whether that moved it.
///
/// **Called at startup and again on every press of the Language row.** It used
/// to be a one-shot — see this module's header for what had to exist before it
/// could stop being one — and the caller's obligation is now the obligation the
/// theme's switch already had: a `true` answer means a repaint is owed, and
/// `Runtime::adopt_new_language` is where that obligation is discharged.
pub fn install(lang: Lang) -> bool {
    CURRENT.set(lang)
}

/// The language every [`Text`] is answered in.
///
/// English before [`install`] has run: English is the source language rather
/// than a fallback, so a word read before the settings file was opened is the
/// word this product was written with, not a placeholder.
#[must_use]
pub fn current() -> Lang {
    CURRENT.get()
}

/// How many times the window's language has changed.
///
/// The number `bt_doc::LayoutKey::lang_rev` carries, and the whole reason a hot
/// switch is possible: it is to the language what `bt_render::theme_revision` is
/// to the palette. Starts at zero and advances only on a real change, so a
/// window whose user never opens the Language row pays nothing for it.
#[must_use]
pub fn lang_revision() -> u64 {
    CURRENT.revision()
}

/// One arm of the table: the English the product was written in, and the Chinese
/// it is read as.
const fn pick(lang: Lang, english: &'static str, chinese: &'static str) -> &'static str {
    match lang {
        Lang::English => english,
        Lang::Chinese => chinese,
    }
}

/// **One arm of the table that names something only one platform has** (owner
/// ruling 2026-09-12, §13.32 ②): four strings instead of two, and the
/// platform picks the pair before the language picks the string.
///
/// The strings this exists for are the ones the owner found by opening the
/// window on a Mac: `Reveal in Explorer` over a folder, a line about the
/// taskbar, `folio.exe` in a sentence about starting the program again. Each of
/// them is *correct* on Windows — they name programs and surfaces that machine
/// really has — and each of them sends a Mac reader looking for something that
/// is not there.
///
/// **One mechanism and not an `if` at the call site.** A window whose wording
/// branched wherever somebody noticed would have as many answers to "which
/// platform am I on" as it has sentences, and the ones nobody noticed would keep
/// the Windows word forever. Here the branch is in the table, beside the words,
/// where the completeness tests walk it: [`Text::on`] is asked for both columns
/// and every assertion about the Chinese, the copy guide and the sentence
/// lengths is made about both.
///
/// **`OtherUnix` reads the Mac column**, which is the same choice
/// [`crate::profiles::home_variable`] already makes for the same reason: there
/// is no third build and no third vocabulary, and of the two columns the one
/// written for a machine with `$HOME`, no drive letters and no Explorer is the
/// one that is less wrong there. Pinned by
/// `the_platform_table_has_exactly_two_columns`, over [`Text::PLATFORM_COLUMNS`].
const fn pick_platform(
    lang: Lang,
    platform: HostPlatform,
    english_windows: &'static str,
    chinese_windows: &'static str,
    english_mac: &'static str,
    chinese_mac: &'static str,
) -> &'static str {
    match platform {
        HostPlatform::Windows => pick(lang, english_windows, chinese_windows),
        HostPlatform::MacOs | HostPlatform::OtherUnix => pick(lang, english_mac, chinese_mac),
    }
}

/// Every fixed string this window puts on screen.
///
/// The variant names say **where the string is**, not what it says, because what
/// it says is the thing that changes: `PreviewRefusalBinary` still names the same
/// line after somebody rewrites the sentence, where `NoPreviewBinaryFile` would
/// have to be renamed with it.
macro_rules! text_entries {
    ($( $(#[$attribute:meta])* $variant:ident, )*) => {
        #[derive(Clone, Copy, Debug, Eq, PartialEq)]
        pub enum Text {
            $( $(#[$attribute])* $variant, )*
        }

        #[cfg(test)]
        impl Text {
            /// Every entry, generated from the declaration that defines the enum:
            /// an array of values, so a walk takes each `Text` by value.
            pub const ALL: [Self; [$(stringify!($variant)),*].len()] = [$(Self::$variant),*];
        }
    };
}

text_entries! {
    // Printed by uninstall.cmd, which holds its own copy; the archive source pin
    // compares the two, so these exist for the tests alone (T-UNINSTALL-UX).
    #[cfg(test)]
    UninstallScriptQuestion,
    #[cfg(test)]
    UninstallScriptRunning,
    /// The script's line when the door answers that no remover could outlive it (0.4.11 plan
    /// row 12).
    #[cfg(test)]
    UninstallScriptNoRoom,

    CleanupRecovery,
    CleanupRuntime,

    CleanupRemoved,
    CleanupAbsent,
    CleanupLeft,
    /// Folio's own files went and something it never wrote stood beside them, so
    /// that something is still there (audit 3, E-1).
    CleanupNotOurs,
    /// A recorded macOS update home beside a gone app, left because it holds an update that is
    /// not finished (0.4.10 plan row 68e).
    CleanupUpdateHomeInFlight,
    /// A recorded macOS update home whose app could not be checked — on a volume that is not
    /// there, or a path the system will not say about — left (row 68e, review N8).
    CleanupUpdateHomeUnchecked,
    /// A recorded macOS update home whose `lock` or `admission` another copy holds, left (row
    /// 68e, review N8).
    CleanupUpdateHomeInUse,
    /// The account's sign-in entry naming a Folio whose program could not be checked — on a
    /// volume that is not there, or a path the system will not say about — left (row 22a, review
    /// N3: row 68e's rule, a line says only what is known).
    CleanupSignInUnchecked,
    CleanupRefused,
    CleanupRoot,
    CleanupRunning,
    CleanupBusy,
    CleanupUnexpected,
    CleanupApplication,
    CleanupLink,
    CleanupUsage,
    CleanupSystemUnknown,
    CleanupRecorded,
    CleanupMacHeld,
    // The uninstaller's marks, kinds and own lines, in the settings' language, and the
    // Settings rows and card that start it (T-UNINSTALL-UX).
    CleanupMarkProfiles,
    CleanupMarkPsReadLine,
    CleanupMarkClaude,
    CleanupMarkCodex,
    CleanupMarkCopilot,
    CleanupMarkExplorer,
    CleanupMarkExplorerPackage,
    CleanupMarkExplorerClassic,
    CleanupMarkToast,
    CleanupMarkEntrance,
    CleanupMarkStartMenu,
    CleanupMarkAutostart,
    CleanupMarkHotkeys,
    CleanupMarkRoaming,
    CleanupMarkLegacy,
    CleanupMarkLocal,
    CleanupMarkApplicationSupport,
    CleanupMarkWebKit,
    CleanupMarkCaches,
    CleanupMarkHttpStorages,
    CleanupMarkPreferences,
    CleanupMarkSavedState,
    CleanupMarkUnixData,
    CleanupMarkRecovery,
    CleanupMarkUpdateEntrances,
    CleanupMarkUpdateHome,
    CleanupMarkTrialFolder,
    CleanupMarkRuntimeClaims,
    CleanupMarkClipboard,
    CleanupMarkPanicLog,
    CleanupMarkRemoverHome,
    CleanupMarkRestartRegistration,
    CleanupMarkServicesEntry,
    CleanupMarkNotificationPermission,
    CleanupMarkUpdateJournal,
    CleanupMarkSecrets,
    /// The uninstall's row for Folio's entry in Claude Code's `.claude.json` (0.5.0
    /// T-05-REGISTRATION; approved as a set by the coordinator, 2026-12-05, Q-E).
    CleanupMarkMcpClaude,
    /// The uninstall's row for Folio's table in Codex's `config.toml`.
    CleanupMarkMcpCodex,
    /// The offer strip's heading: `{agent}` is the program's own name (Claude Code, Codex).
    McpOfferHeading,
    /// The offer strip's answer that writes the entry.
    McpOfferAdd,
    /// The offer strip's answer that writes nothing and does not ask again.
    McpOfferNotNow,
    /// The offer strip after an *Add* that did not write the entry (approved by the coordinator,
    /// 2026-12-05); the reason goes to the diagnostics log.
    McpOfferNotAdded,
    /// Codex's `config.toml` holds its MCP servers, or Folio's entry, in a form Folio's edit does
    /// not read (an inline table, dotted keys): the refusal.
    McpEntryFormRefused,
    CleanupKindPerCopy,
    CleanupKindPerAccount,
    CleanupKindData,
    UninstallProgramMark,
    UninstallProgramScheduled,
    UninstallProgramKept,
    UninstallProgramManaged,
    UninstallNotStarted,
    /// `--uninstall` started where no remover could outlive it: a job that lets no child leave
    /// and ends its processes at its close (0.4.11 plan row 12).
    UninstallNoRoomForTheRemover,
    /// The same, in a job that lets no child leave and counts its processes (the row's review,
    /// S1).
    UninstallNoRoomCountedProcesses,
    /// The same, in a job that lets no child leave and is waited for by a process the remover
    /// would wait for (the row's review, M1).
    UninstallNoRoomWaitedFromOutside,
    /// The notice before the refusal when the job holding the door cannot be read (the row's
    /// review, N3): exit 1 here means nothing was changed.
    UninstallRoomUnread,
    UninstallStillRunning,
    UninstallFilesLeft,
    UninstallResultAt,
    RowUninstall,
    UninstallVerb,
    DescUninstall,
    RowUninstallData,
    DescUninstallData,
    DescUninstallBy,
    UninstallCardHeading,
    UninstallCardKeeps,
    UninstallCardRemoves,
    UninstallCardUninstall,
    UninstallCardCancel,

    // ── a newer Folio's documents, said and offered back (0.4.10 plan row 68d) ──
    /// The older build's notice (0.4.10 plan row 68d, R4): `{what}` the document's noun, `{copy}` the
    /// kept copy's name.
    NewerDocumentKept,
    /// The layout, as the notice and the offer name it (row 68d).
    SavedWindowsAndTabs,
    /// `settings.json`, as they name it.
    SavedSettings,
    /// `keybindings.json`, as they name it.
    SavedShortcuts,
    /// `profiles.json`, as they name it.
    SavedProfiles,
    /// `pins.json`, as they name it.
    SavedPins,
    /// The newer build's offer (row 68d, R6): `{what}` the offered documents' nouns, joined.
    CopyBackHeading,
    /// Its sentence when it offers only documents a store writes: what the person has now is
    /// kept as a copy (review N3).
    CopyBackSub,
    /// Its sentence when it offers only the layout: the open windows stay, the newer ones open
    /// beside them (review N3).
    CopyBackSubLayout,
    /// Its sentence when it offers the layout and a store's document: both of the above.
    CopyBackSubBoth,
    /// Its first verb.
    CopyBackBringBack,
    /// Its second verb.
    CopyBackKeepCurrent,
    /// A Bring back over a file changed since the start read it: nothing written; `{what}`, `{copy}`.
    CopyBackChangedSince,
    /// A Bring back refused: `{what}`, `{reason}`, `{copy}`.
    CopyBackNotBrought,
    /// The reason when the file a Bring back would replace could not be kept as a copy.
    CopyBackNotKept,
    /// **The last of the offered documents' nouns after the others**: `{names}`, then `{last}`.
    /// Not [`Self::ListLast`], whose Chinese spaces its 和 for the file names it joins: these
    /// nouns are Chinese words, and one of them (窗口和标签页) holds a 和 of its own, so the
    /// Chinese joins them with `、` throughout.
    CopyBackNounsLast,

    // T-PASTE-1 refusal messages; Chinese is assigned to the copy lane.
    PastePathEncoding,
    PastePathControl,
    PastePathPowerShellQuote,
    PastePathDoubleQuote,
    PastePathCmdPercent,
    PastePathCmdExpansion,
    PastePathNushell,
    PasteClipboardPromise,
    PasteClipboardRead,
    /// Another program held the clipboard past a paste's deadline, or the clipboard lane could
    /// take no more requests (T-CLIPBOARD-LANE).
    PasteClipboardBusy,
    /// The clipboard held a picture and the file Folio writes for it could not
    /// be written (§7.61).
    PasteClipboardPicture,
    /// The clipboard offered a picture that did not render beside a promise that could not be
    /// pasted either (plan row 81).
    PasteClipboardPictureUnread,
    /// The files a clipboard promise offered are past what one paste writes (plan row 81).
    PasteClipboardPromiseTooLarge,
    PasteProfileOverride,

    // ── window chrome ──────────────────────────────────────────────────────
    /// The gear's tip **and** the dialog's own `h1` — one string, because they
    /// are one word for one thing and two literals is how two surfaces come to
    /// disagree.
    Settings,
    ToggleSidebar,
    Minimize,
    Maximize,
    CloseWindow,

    // ── tab strip and vertical rail ────────────────────────────────────────
    /// The rail's heading. **Length-sensitive**: it is drawn only while the rail
    /// is wide enough to hold it, and dropped silently otherwise.
    RailTabs,
    /// The rail's `+` row. Same rule as [`Self::RailTabs`].
    RailNewTab,
    ChooseProfile,
    Pin,
    Unpin,

    // ── a tab's tip ────────────────────────────────────────────────────────
    NameSourceManual,
    NameSourceProgram,
    NameSourceCwd,
    /// The third line, leading newline included — it is a fact about the tab's
    /// future and earns its own line.
    TabTipPinned,

    // ── the mark slot ──────────────────────────────────────────────────────
    /// No ellipsis: this is a state, not a running commentary.
    MarkWorking,
    /// **A different string** from [`Self::MarkWorking`]: the indeterminate arc
    /// has no length to mean anything, so its tip trails off where the state's
    /// does not.
    MarkWorkingIndeterminate,

    // ── pane heads ─────────────────────────────────────────────────────────
    SeatTerminal,
    SeatFiles,
    SeatPreview,
    SeatUnavailable,
    PlaceholderSeatNotice,

    // ── the settings dialog ────────────────────────────────────────────────
    CategoryGeneral,
    CategoryAppearance,
    /// The summoned terminal's own page, which is a page because what it describes is one window
    /// (§7.54e ⑤, user ruling 2026-09-05).
    CategorySummonedTerminal,
    CategoryTerminal,
    CategoryRenderedBlocks,
    CategoryShortcuts,
    /// The rail's word — a second string and not the heading lower-cased,
    /// because Chinese has no case to raise and a `to_uppercase` rule would have
    /// to be unlearned rather than read.
    NavGeneral,
    NavAppearance,
    NavSummonedTerminal,
    NavTerminal,
    NavRenderedBlocks,
    NavShortcuts,
    /// The page that says which Folio this is (GitHub issue #3). An outside
    /// user reported a defect and had nowhere in the window to read a version
    /// off; this is the word in the rail that answers them.
    CategoryAbout,
    NavAbout,
    /// **The verb on the About page's three addresses.** One word and the `↗`
    /// beside it, which is this dialog's standing sign that the answer arrives
    /// outside the window — the same pair the update row's own verb wears.
    AboutOpen,
    /// The banner every diagnostic file opens with, said on a row: which
    /// version, and which build of it.
    RowAboutVersion,
    /// Which machine this copy was made for — the half of a bug report that is
    /// never in the log attached to it.
    RowAboutPlatform,
    DescAboutPlatform,
    /// **The row the About page exists for.** The report that asked for a
    /// version asked for it so that a defect could be filed naming one.
    RowAboutIssues,
    DescAboutIssues,
    RowAboutLicences,
    DescAboutLicences,
    /// **The three configuration doors on the About page** (0.4.4 ticket 05):
    /// one file out, one file in, and the folder they come from. Two verbs end
    /// in `…` because each opens the system's own dialog first.
    RowExportSettings,
    DescExportSettings,
    ExportVerb,
    RowImportSettings,
    DescImportSettings,
    ImportVerb,
    RowSettingsFolder,
    DescSettingsFolder,
    /// The titles of the cards an export and an import raise — a state is one
    /// word (owner, 2026-09-20). The body is the file, or the rows by name.
    SettingsExported,
    SettingsExportFailed,
    SettingsImported,
    SettingsImportFailed,
    /// What an export or an import left out, named one by one in the card's body.
    SettingsSkipped,
    /// Rows the file carries that this platform has no row for: kept in the
    /// file for the machine they belong to, and named rather than dropped.
    SettingsNotOnThisMachine,

    RowTheme,
    RowCursor,
    RowFormulas,
    RowInlineFormulas,
    RowRepairRowBreaks,
    RowGitPanel,
    /// **The Explorer verb's row** (§7.4, §7.4a), on the General page.
    ///
    /// Names the surface it changes — Explorer's menu — rather than the thing it
    /// writes, which is a registry key nobody asked to hear about. It kept that
    /// name when the first-page switch was folded into it (user ruling
    /// 2026-09-07): the row's three answers are three places **in that menu**, so
    /// the surface is still what the title names and the answers name the places.
    RowContextMenu,
    /// **Whether Folio starts when you sign in** (0.4.10 plan row 22a, R13): the switch whose
    /// answer is the account's `Run\Folio` entry. On Windows only until row 22b.
    RowStartAtSignIn,
    /// The daily-check switch directly under About > Version.
    RowAutoCheck,
    RowTabLayout,
    RowSidebar,
    RowSplitDirection,
    RowDefaultProfile,
    RowLanguage,
    /// The grid's face. **Not the window's** — the description says so, because
    /// "font" in a terminal's settings is ambiguous and the ambiguity is the
    /// whole complaint a reader would have.
    RowTerminalFont,
    RowTerminalCjkFont,
    CjkSimplified,
    CjkTraditional,
    CjkJapanese,
    CjkKorean,
    CjkUndeclared,
    RowFontSize,

    DescTheme,
    /// The Theme row's sentence while a Windows contrast theme is on (T-HIGH-CONTRAST,
    /// DESIGN §7.1.6): what is in force, and when the row's own choice takes over again.
    DescThemeHighContrast,
    DescCursor,
    DescFormulas,
    DescInlineFormulas,
    DescRepairRowBreaks,
    DescGitPanel,
    /// **What On does on a machine that can do everything** — the switch's line
    /// where Windows 11 and `folio.msix` are both there (user ruling
    /// 2026-09-07).
    ///
    /// Two facts and no opinion: the two places the verb lands, and the file the
    /// first page has to register. The package is named because it is a file the
    /// reader can see in the folder they extracted, and because "registers a
    /// package" is the part of this row that deleting a registry key does not
    /// undo.
    DescExplorerMenu,
    /// **What On does on a Windows with one menu.**
    ///
    /// It names no page, because that machine has none to name — not `Show more
    /// options`, which is a Windows 11 item, and not the first page. What On
    /// does here is all On can do here, so there is nothing left over to
    /// explain.
    DescExplorerMenuNoFirstPage,
    /// **What On does on a Windows 11 with no `folio.msix` in the folder** —
    /// which is the state of a machine where somebody moved `folio.exe` out of
    /// the folder they extracted.
    ///
    /// The one line of the three that carries a fact about the folder as well as
    /// about the menu, because it is the only one where the reader can see the
    /// difference and do something about it.
    DescExplorerMenuNoPackage,
    /// And when the registration names a folder that is not this one. The launch
    /// repairs this on its own; the sentence exists for the seconds before it
    /// has, and for the machine where the repair could not run.
    DescExplorerFirstPageElsewhere,
    /// **What the sign-in switch does** (row 22a) — its line while the entry is this copy's or
    /// there is none.
    DescStartAtSignIn,
    /// And while the entry starts another copy of Folio, in another folder.
    DescStartAtSignInElsewhere,
    /// And while Windows' own Startup-apps switch has the entry off (R13: the fact, no advice).
    DescStartAtSignInTurnedOff,
    /// And while another program's startup entry has the name.
    DescStartAtSignInNotOurs,
    /// **And when this run of Folio has just registered the package** — the one
    /// line of the five that is advice rather than a fact about the machine.
    ///
    /// Windows is told the moment either store changes
    /// (`SHChangeNotify(SHCNE_ASSOCCHANGED, …)`), and for the classic entry that
    /// is the whole of what is owed. The first page is drawn from the App
    /// Model's list of packaged verbs rather than from the class store, and
    /// nothing documents that broadcast as reloading it — a running
    /// `explorer.exe` is reported to show a freshly registered item late or not
    /// until it is restarted. So the row says what to do about that, and says
    /// it only while this process is the one that made the change.
    DescExplorerFirstPageAwaitingShell,
    /// The deployment database would not answer, so nothing below the two facts
    /// about the machine can be claimed (R2-20).
    DescExplorerFirstPageUnreadable,
    DescAutoCheck,
    DescTabLayout,
    DescSidebar,
    DescSplitDirection,
    DescDefaultProfile,
    DescLanguage,
    DescTerminalFont,
    DescTerminalCjkFont,
    DescFontSize,

    /// Shared by Theme and Language, which is the point: it is one word meaning
    /// one thing — "ask Windows" — in both rows.
    OptionSystem,
    OptionAutomatic,
    OptionLight,
    OptionDark,
    OptionCursorBar,
    OptionCursorBlock,
    OptionCursorUnderline,
    OptionHorizontal,
    OptionVertical,
    OptionOn,
    OptionOff,
    // `Under Show more options` and `On the first page` stood here, between
    // this table's `Off` and `Expanded`, for one afternoon (2026-09-07). They
    // were the Explorer row's second and third answers while that row was a
    // picker of places; the ruling that closed the day made it a switch, and
    // the two words above are the only ones it needs. Where the verb lands is a
    // fact about the machine now, and it is said in the row's own line —
    // [`Self::DescExplorerMenu`] and the two beside it.
    OptionExpanded,
    /// The mode's name, not a sentence about it (user ruling 2026-08-10) — the
    /// translation must not put the explanation back.
    OptionIcons,
    OptionSplitAuto,
    OptionSplitRight,
    OptionSplitDown,

    // A card telling the reader to relaunch stood here until §7.1.6c-3c. It was
    // raised because the Language row was the one row whose tick moved while
    // nothing else in the window did. The window changes language under the
    // press now, so the card has nothing to report — and a card announcing a
    // change the reader is looking at would be the window telling them what they
    // can see. Removed rather than left unused: an unused arm in this table is a
    // sentence somebody will one day find a place for.
    // `no_string_in_this_table_asks_for_a_relaunch` is the pin, and it reads this
    // file, so the words it forbids are not spelled out here.


    // ── Explorer's context menu (§7.4) ─────────────────────────────────────
    /// **The words in Explorer's own menu**, and the one string in this table
    /// that is written into the registry rather than drawn by this window.
    ///
    /// It follows the language like every other string here, and the launch's
    /// re-assertion is what carries a change into the menu — see
    /// `context_menu::desired`. `MUIVerb`, which would let Explorer resolve the
    /// words per user, needs a string resource in the binary and is recorded in
    /// `docs/DESIGN.md` §7.4 as the route the bilingual plan will take.
    ContextMenuVerb,
    /// The card raised when the entry lands.
    ContextMenuAddedToast,
    /// And when it is taken back out.
    ContextMenuRemovedToast,
    /// The refusal when Windows will not say where this process's own binary is.
    ///
    /// There is nothing to write into a `command` value without it, and no guess
    /// worth making: a path invented here would be a menu entry that launches
    /// whatever happens to be at it.
    ContextMenuNoExecutable,
    /// The card raised when the sign-in switch's On has written the entry (row 22a).
    SignInOnToast,
    /// And when its Off has taken the entry away.
    SignInOffToast,
    /// And when its On pointed another copy's entry at this copy (review N9).
    SignInTookOverToast,
    /// Why On wrote nothing: this copy's path is longer than a `Run` value runs.
    SignInPathTooLong,
    /// Why On wrote nothing: another program's startup entry has the name.
    SignInEntryNotOurs,
    /// Why a press changed nothing: this copy's program is not one an entry may start — a path
    /// the system would not name, or one macOS has put in quarantine (review N2: the switch's own
    /// sentence, never the hooks').
    SignInProgramNotStartable,
    /// What a write said when the entry read back is not the one written.
    SignInReadBackDiffers,

    // ── the first page of Windows 11's menu (§7.4a) ────────────────────────
    /// **What Explorer draws on the first page**, asked for per call by
    /// `IExplorerCommand::GetTitle`.
    ///
    /// **Not [`Self::ContextMenuVerb`]'s words in English**, and deliberately:
    /// that entry sits under *Show more options* among third-party verbs that
    /// all end in `here`, and this one sits between `Copy` and `Rename` among
    /// Windows' own, where the house form is `Open in …`. In Chinese both are
    /// 「在 Folio 中打开」, because Chinese has one form and it is already the
    /// one that fits both places.
    ExplorerCommandVerb,
    /// The card raised when the package is registered.
    ///
    /// There is no card for taking it back off: the answer under it — the
    /// classic entry alone — has its own card, and the reader who moved between
    /// the two answers wants to be told where the verb **is** rather than where
    /// it stopped being (user ruling 2026-09-07).
    ExplorerFirstPageAddedToast,
    /// **The same card where the registration was made by this process**, which
    /// since §7.4b is every card that follows a real deployment.
    ///
    /// Two cards and not one sentence with a clause on the end, because the
    /// claim itself is different: the one above says where the verb *is*, and
    /// this one says it is registered and that the shell may not have caught up.
    /// A reader whose first page already carried the item — the press that
    /// registers nothing, because it was registered before this window opened —
    /// is owed the plain one.
    ExplorerFirstPageAddedRestartToast,
    /// The refusal when `folio.msix` is not beside the executable.
    ///
    /// A statement about the folder rather than an instruction: the file ships in
    /// the archive, so its absence means an extraction that left it behind or a
    /// binary that was moved on its own.
    ///
    /// **No longer raised by a press**: the answer that needs the file is greyed
    /// where the file is missing. It is the sentence for the file that goes away
    /// between the frame that offered that answer and the thread that acts on it.
    ExplorerFirstPageNoPackage,
    /// The removal's own refusal when Windows would not say what is registered.
    ExplorerFirstPageUnreadable,

    // ── the `˅` profile menu ───────────────────────────────────────────────
    /// Lower case is deliberate: it is an annotation, not a label.
    ProfileHintDefault,
    /// **Length-sensitive**: the menu is `min-width: 180px` and this grey shares
    /// a line with the profile's title.
    ProfileHintUnavailable,
    ProfileHintCurrent,
    ProfileFilesPane,
    ProfileFilesPaneHint,
    ProfileRecentSection,

    // ── the root menu ──────────────────────────────────────────────────────
    RootSection,
    /// The ellipsis is a real character and it carries meaning ("you will be
    /// asked again"), so it survives translation.
    RootBrowse,
    RootNoteHome,
    /// **Length-sensitive**: `min-width: 190px`, shared with a folder name.
    RootNoteTerminal,
    /// **A folder a files column was pointed at** (user ruling 2026-09-05).
    RootNoteRecent,
    RootNoteParent,

    // ── what the user said to keep (`pins.json`) ───────────────────────────
    /// The heading over the pinned rows, in **both** menus that have them: the
    /// root menu's folders and the preview switcher's files. One string, because
    /// it is one idea and a reader who learns it in one menu has learnt it in
    /// the other.
    PinnedSection,

    // ── a file row's menu ──────────────────────────────────────────────────
    FileMenuOpenPreview,
    /// **Hand it to the machine's own default program** (user ruling
    /// 2026-08-24) — the breadcrumb row's `Open ⌄` names the door rather than
    /// the destination, so this row is the one that says which door.
    FileMenuOpenDefaultApp,
    // `FileMenuShowInFiles` is **retired** (user ruling 2026-08-25) with the row
    // it captioned: every segment of the breadcrumb above the menu now stands
    // the column on that level without leaving the tree, so a row saying the
    // same thing was the surface repeating itself.
    FileMenuCopyPath,
    /// The widest row, and therefore the one that decides the menu's width.
    FileMenuInsertPath,
    /// The `Open ⌄` pill's caption on a preview's breadcrumb row.
    ///
    /// One word, because the pill is a *door* and the menu behind it is where
    /// the destinations are named — a caption that said "Open with…" would be a
    /// button restating the list it opens.
    PreviewRailOpen,
    /// That pill's **tip** (user ruling 2026-08-25 — 「新控件全部挂 tooltip」).
    ///
    /// [`Self::PaneChevronTip`]'s shape and its reason: a chevron says only
    /// "there is a list here" and never what is on it, so the tip names the
    /// first thing on the list and says there is more. The pill's own caption is
    /// one word, so the tip is not a repetition of it.
    PreviewRailOpenTip,
    /// `⧉` on a **page's** address row — the tip on the button that copies the
    /// address (user ruling 2026-08-25).
    ///
    /// Its own entry beside [`Self::FileMenuCopyPath`], which is the tip the
    /// same glyph carries on a breadcrumb: one verb, two kinds of address, and
    /// the tip is where the difference is said. A single string for both would
    /// call a URL a path.
    PreviewCopyAddress,
    /// `</>` while the pane is showing a rendered document — press it for the
    /// source (user ruling 2026-08-25).
    PreviewFlipToSource,
    /// **What a surface says when the decoder on *this machine* refused the
    /// file** (user ruling 2026-08-27; re-sourced 2026-08-28, route B slice ②;
    /// `docs/DESIGN.md` §7.23 ⑩, §7.44 ⑥).
    ///
    /// A statement and not an apology: the file is a video, this window has a
    /// lane for it, and the decoder would not open it.
    ///
    /// **Where it comes from changed and the sentence did not.** It used to be
    /// printed off a *column of a table* — the spellings whose face came from
    /// Media Foundation and whose playback would have come from a browser that
    /// did not know the container. There is no such column any more (one decoder
    /// answers both questions), so a constant compiled on a build server can no
    /// longer know this, and it is now raised by [`bt_platform::video::engine`]'s
    /// own `EngineError::Unsupported` at the moment a file is opened — which is
    /// the honest source, because the answer is per machine: an HEVC `.mp4` or a
    /// VP9 `.webm` plays where the Store codec is installed and does not where
    /// it is not.
    VideoFormatCannotPlay,
    /// **What a surface says when a video never finished loading** — the
    /// platform's own refusal of a source that said neither what it is nor why
    /// it could not be opened within its load budget
    /// (T-VIDEO-ENGINE-NO-DURATION). The surface stops showing a player that
    /// will never start and prints this instead.
    VideoDidNotLoad,
    /// **What a surface says when the video player did not come up on this
    /// machine** (plan row 189): an engine not built within its open budget
    /// even after one more, an engine thread that could not be started, or a
    /// platform, device or engine factory that refused. It says nothing about
    /// the file, because nothing was learned about it; until row 189 these
    /// printed [`Self::VideoFormatCannotPlay`].
    VideoPlayerDidNotStart,
    /// **What a video's bar says in place of its scrubber** when the recording
    /// has loaded and declares no length — a live stream, or a container
    /// written without a duration (T-VIDEO-ENGINE-NO-DURATION). There is
    /// nothing to scrub along, and a `0:00` would read as a load not finished.
    VideoNoLength,
    /// `</>` while the pane is showing the source — press it for the rendering.
    ///
    /// Two entries and not one, on [`Self::PreviewWebReload`]'s precedent: the
    /// button changes, so a single word for both would be the row describing
    /// what it was a press ago.
    PreviewFlipToRendered,
    /// `</>` while a **page** seat is showing that page's source — press it for
    /// the page (user ruling 2026-08-26).
    ///
    /// A third entry rather than a second reading of
    /// [`Self::PreviewFlipToRendered`], because that word is a claim this row
    /// cannot make: what a press goes back to here is a live site drawn by a
    /// browser, and calling it "the rendered" would make the markup underneath
    /// sound like the thing it was rendered from — true of a markdown file, and
    /// exactly the wrong sentence about a page that fetches, scripts and
    /// navigates. The way *to* the source needs no third string: it is the same
    /// file either way, which is the whole of the ruling.
    PreviewFlipToPage,

    // ── the files tree ─────────────────────────────────────────────────────
    FilesLoading,
    FilesEmpty,
    FilesUnrooted,
    FilesPermissionDenied,
    FilesNotFound,
    FilesUnreadable,
    /// The foot's right hand when a files card or column opened on the home folder because the
    /// pane's folder could not be read (T-CWD-FROM-PROCESS). Never cut.
    FilesFolderUnknown,
    /// **Length-sensitive**: the foot clips this from the left with
    /// `ellipsized_left`, so the tail is the half that survives.
    FilesRevealed,

    // ── the preview pane ───────────────────────────────────────────────────
    PreviewEmptyState,
    PreviewRefusalType,
    PreviewRefusalBinary,
    /// The longest of the six, and the one that wraps inside its card.
    PreviewRefusalNetworkPath,
    PreviewRefusalPermissionDenied,
    PreviewRefusalNotFound,
    PreviewRefusalUnreadable,
    /// **Shares a button box with [`Self::PreviewOpened`]** — two translations
    /// of very different widths would make the button jump.
    PreviewOpenExternally,
    PreviewOpened,
    PreviewTruncated,
    /// **Why a file this window could not fully read is not edited** (T2 ②,
    /// 2026-09-10). Shares the right hand of the path foot with
    /// [`Self::PreviewTruncated`] and answers the same reader's question.
    PreviewLossy,
    /// **Why a file past the editing ceiling stays read-only** (T2 ③,
    /// 2026-09-10). The size is generated from `PREVIEW_EDIT_BYTES` the way
    /// `{size}` names the actual file size; the head notice names `PREVIEW_HEAD_BYTES`.
    PreviewTooLargeToEdit,
    /// **Why an animated picture is standing on its first frame** (user report
    /// 2026-09-10): its frames are each too large for this window to keep two of
    /// at once. The right hand of the same foot strip
    /// [`Self::PreviewTruncated`] stands on, and in the same two-fact shape —
    /// what you are looking at, then why.
    PreviewAnimationTooLarge,
    /// **The other size**, and it is a different fact about a different number
    /// (user report 2026-09-12): the file is longer than this window will read
    /// looking for frames. It used to share
    /// [`Self::PreviewAnimationTooLarge`]'s sentence, so a reader whose 11.7 MB
    /// recording was declined for its length was told its picture was too big —
    /// about a file whose frames were well inside the ceiling that sentence is
    /// about.
    PreviewAnimationFileTooLong,
    /// The other reason a `.gif` does not move: the frames behind the first one
    /// would not read. A file that is one still frame says **nothing** — it
    /// looks like a still picture because it is one.
    PreviewAnimationBroken,
    PreviewSaved,
    /// "Saved", for a save written by an ordinary write because the drive cannot
    /// replace the file in one step — said the first time on each such drive
    /// (T-PREVIEW-NO-EXCHANGE-RULING, owner ruling 2026-10-15).
    PreviewSavedOrdinarily,
    PreviewConflict,
    /// The clause that gets filled into [`not_saved`].
    PreviewNothingToSave,
    /// The clause [`not_saved`] is filled with when a save could not reach the
    /// disk at all (S-6a): nothing in this process would write it.
    PreviewSaveNotStarted,
    /// The clause for a body too large to save, `{limit}` filled by
    /// [`preview_save_too_large`] (S-6a).
    PreviewSaveTooLarge,
    /// The clause for a file that is a link or has a second name (S-6a round 2).
    PreviewSaveLink,
    /// The clause for a file on a drive that cannot replace it in one step —
    /// FAT and exFAT removable media (S-6a round 2). Said by
    /// `preview::refusal_said` for `Refusal::ExchangeUnavailable`, which only a
    /// request whose `no_exchange` is `Refuse` is answered; since the owner's
    /// ruling of 2026-10-15 the preview's own is `PlainWriter`, so no product road
    /// says it while that switch stands (T-PREVIEW-NO-EXCHANGE-RULING).
    PreviewSaveNoExchange,
    /// The clause for a name beside the file, needed for its replacement, that
    /// is taken (S-6a round 2).
    PreviewSaveNameTaken,
    /// The clause for a file whose bytes could not be read to check them
    /// against what was read (S-6a round 2).
    PreviewSaveUnread,
    /// What a quit's or a stop's writer says of a buffer whose save is still
    /// on its way: it does not write over it (S-6a round 3).
    PreviewSaveOnItsWay,
    /// The clause for a save whose file changed while it was out, over a body
    /// the person had reloaded meanwhile (S-6a round 6).
    PreviewSaveReloaded,
    /// What a quit's or a stop's road says of a body a save sent that did not
    /// land, no longer the body (S-6a round 6, R1).
    PreviewSaveUnlanded,
    /// The clause for a save handed over while the preview already has
    /// `preview::PREVIEW_SAVES_OWED` saves on their way (T-STORAGE-WORKER-ON-THE-SEAM, R1).
    PreviewSaveTooMany,
    /// The start's toast for one copy a stop kept in the recovered folder, `{folder}` filled
    /// by [`recovered_edits_kept_in`] (T-RECOVERED-FOLDER).
    RecoveredEditKept,
    /// The same, for `{count}` copies.
    RecoveredEditsKept,
    /// A re-read of `settings.json` that would not parse, `{file}` filled by
    /// [`settings_file_kept_in`] (T-STORE-MERGE-SETTINGS).
    SettingsFileKept,
    /// The same, for `keybindings.json` ([`keybindings_file_kept_in`]).
    KeybindingsFileKept,
    /// A value of one profile the file won over Folio's, `{profile}` and
    /// `{field}` filled by [`merged_profile_value_in`] (T-STORE-MERGE-PROFILES-PINS).
    MergedProfileValue,
    /// The order of the profiles, as a value the file won over Folio's
    /// (T-STORE-MERGE-PROFILES-PINS).
    MergedProfilesOrder,
    /// Whether a profile is kept out of the pickers, as a field a profiles
    /// merge names: the editor has a verb for it (Hide / Show), not a row
    /// (T-STORE-MERGE-PROFILES-PINS).
    MergedProfileHidden,
    /// The tail line of a crowded pane strip, for one seat it has no row for
    /// (AUDIT-hardcode SEAT-1; filled by [`seat_overflow_notice_in`]).
    SeatOverflowOne,
    /// The same, for `{count}` seats.
    SeatOverflowMany,
    PreviewFailedImageLoad,
    /// **A picture file longer than the picture lane will read** (owner's ruling
    /// 2026-09-12; `bt_term::MAX_LOCAL_IMAGE_FILE_BYTES`).
    ///
    /// Its own sentence and not [`Self::PreviewFailedImageLoad`], for the reason
    /// [`Self::PreviewAnimationFileTooLong`] is not
    /// [`Self::PreviewAnimationTooLarge`]: "could not be loaded" is what a
    /// broken file gets, and a reader whose perfectly good 80 MB scan was
    /// declined for its length would go looking for the fault in the file.
    PreviewFailedFileTooLarge,
    /// **And the other size**: the picture inside the file has more pixels than
    /// this build will decode at all. Every picture between that line and the
    /// one this program *holds* is reduced and shown, so a reader who sees this
    /// sentence is looking at something genuinely enormous.
    PreviewFailedTooManyPixels,
    /// **The lead of the meta line's second field**, when the pixels on the
    /// glass are a reduction of the file's own (owner's ruling 2026-09-12) —
    /// `6000 × 4000 · shown at 5016 × 3344 · PNG · 92.0 MB`.
    ///
    /// A word and not a sentence, because the two numbers either side of it are
    /// spelled once for the whole window (`preview::format_pixel_size`) and this
    /// is the only part of the field there is anything to translate in. See
    /// [`picture_shown_at`], which is where it is joined to them.
    PictureShownAt,
    /// One string for the three call sites that used to spell it out separately.
    PreviewFailedImageWorker,
    PreviewFailedSeatTooSmall,

    // ── the float and the folder trigger ───────────────────────────────────
    /// Upper case is presentation, not the word — but the constant has always
    /// carried the shouted form, and the Chinese has no case to shout in.
    FloatDock,
    /// One sentence, two surfaces (H108): the tab's trigger and the pane head's.
    FloatTriggerTip,

    // ── the restore prompt ─────────────────────────────────────────────────
    RestoreTitle,
    /// The paragraph that wraps — see `restore::wrap`, which had to learn how
    /// Chinese breaks before this line could be shown in it.
    RestoreSub,
    RestoreDecline,
    RestoreAccept,

    // ── the terminal's own status overlay ──────────────────────────────────
    /// **36 characters, measured**: the overlay is right-aligned into the pane
    /// and keeps the *tail*, so anything longer loses the half that says what
    /// happened.
    FilesProgramRefused,
    /// These three are deliberately one sentence pattern — a worker dying is a
    /// feature going away, and all three have to say which half still works.
    MathWorkerStopped,
    FilesWorkerStopped,
    PreviewWorkerStopped,

    // ── the hyperlink overlay ──────────────────────────────────────────────
    /// The suffix, separator included. Its **length** is arithmetic: it is
    /// subtracted from the column budget before the URI is trimmed.
    HyperlinkBlockedSuffix,
    /// The same word alone, for a pane too narrow for the URI as well. The short
    /// form must stay a substring of the long one.
    HyperlinkBlocked,
    /// The suffix for a target whose text is not an address (owner ruling
    /// 2026-10-06: "blocked" is never said of a malformed address).
    HyperlinkInvalidSuffix,
    /// Its words alone; a substring of the long form, as above.
    HyperlinkInvalid,
    /// The suffix for a target the system took and had nothing to open with.
    HyperlinkNoProgramSuffix,
    /// Its words alone; a substring of the long form, as above.
    HyperlinkNoProgram,
    /// The suffix for a target whose hand-off failed on the OS hand-off lane (S-5): nothing
    /// declined it, the hand-off itself did not run to its end.
    HandoffCouldNotRunSuffix,
    /// Its words alone, a substring of the long form; also the fonts card's refusal text.
    HandoffCouldNotRun,
    /// The suffix for a target whose hand-off the OS hand-off lane's stopped worker took with it.
    HandoffsStoppedSuffix,
    /// Its words alone, a substring of the long form; also the fonts card's refusal text.
    HandoffsStopped,
    /// The suffix for a target pressed while the OS hand-off lane already had as many hand-offs
    /// as it takes (S-5).
    HandoffsTooManySuffix,
    /// Its words alone, a substring of the long form; also the fonts card's refusal text.
    HandoffsTooMany,
    /// The suffix for a target the hand-off door found was not there (T-HANDOFF-DOOR-REASON).
    HandoffNotFoundSuffix,
    /// Its words alone, a substring of the long form; also the fonts card's refusal text.
    HandoffNotFound,
    /// The suffix for a target the system refused access to (T-HANDOFF-DOOR-REASON).
    HandoffAccessDeniedSuffix,
    /// Its words alone, a substring of the long form; also the fonts card's refusal text.
    HandoffAccessDenied,
    /// The suffix for a target the door or the system refused for a reason of no named kind
    /// (T-HANDOFF-DOOR-REASON); the reason itself goes to the stderr line only.
    HandoffNotOpenedSuffix,
    /// Its words alone, a substring of the long form; also the fonts card's refusal text.
    HandoffNotOpened,

    // ── a drag's landing caption ───────────────────────────────────────────
    DragSwapPanes,
    DragReplacePane,

    // ── the two colour-scheme rows (§7.1.6c-4a) ────────────────────────────
    /// Appended here rather than beside the other `Row*` entries: this table is
    /// a list whose order is its own, and a slice that inserted into the middle
    /// of it would show as a diff across every line below the insertion.
    RowLightScheme,
    RowDarkScheme,
    DescLightScheme,
    DescDarkScheme,
    /// The Light scheme and Dark scheme rows' sentence while a Windows contrast theme is on
    /// (T-HIGH-CONTRAST), as [`Self::DescThemeHighContrast`] is the Theme row's.
    DescSchemeHighContrast,
    /// The title of the card raised for a scheme file that would not parse. Its
    /// body names the file and the reason and is therefore a value-carrying
    /// string — see [`scheme_file_skipped`].
    SchemeFileSkipped,

    // ── the window's ground and the window's posture (§7.1.6c-4b) ──────────
    /// Appended at the end for the reason the scheme rows were, which is now a
    /// standing rule for this table: a slice that inserted into the middle
    /// would show as a diff across every line below it.
    RowBackgroundImage,
    RowImageFit,
    RowImageOpacity,
    RowBackgroundOpacity,
    RowAcrylic,
    RowAlwaysOnTop,
    DescBackgroundImage,
    DescImageFit,
    DescImageOpacity,
    DescBackgroundOpacity,
    DescAcrylic,
    DescAlwaysOnTop,
    /// The sentence a greyed Acrylic row carries **instead of** its ordinary
    /// description. The reason lives in the description line rather than in a
    /// slot of its own, which is the ruling the retired PSReadLine row was the first
    /// to follow (§7.47): there
    /// is one muted line under a title, and a row that is off has exactly one
    /// thing worth saying there.
    DescAcrylicUnavailable,
    /// The same for a greyed Background opacity row.
    DescBackgroundOpacityUnavailable,
    OptionImageNone,
    OptionImageChoose,
    OptionFitStretch,
    OptionFitFill,
    OptionFitTile,

    // ── the files column's own switch (§7.1.6c-5) ──────────────────────────
    /// The `Files | Git` segmented control above a files column's body — the
    /// last two bare literals in the chrome, printed straight into
    /// `seats::push_files_seg` since the Git page was born.
    ///
    /// Two entries and not a reuse of [`Self::SeatFiles`], although the English
    /// word is the same one: that string names a *kind of pane* in a head 13.5px
    /// high, this one names a *page* in an 11.5px segmented control whose two
    /// halves are measured against each other every frame. One literal serving
    /// both would make shortening either of them a change to the other.
    FilesViewFiles,
    /// The second half, and the one entry in this table whose two columns are
    /// the same string — see `UNTRANSLATED`.
    FilesViewGit,

    // ── the Advanced disclosure and its Reset (§7.1.6c-5) ──────────────────
    /// The heading of the collapsed group at the foot of a page. Progressive
    /// disclosure **per page** (user ruling 2026-08-17), so the word is a page's
    /// own and not a switch the whole dialog shares.
    ///
    /// **Upper-cased at the source** (user ruling 2026-08-19), for
    /// [`Text::CategoryAppearance`]'s reason and now for its own: the header
    /// wears `.group-label`'s type, the chrome text path has no
    /// `text-transform`, and "大写是内容不是样式" — a `to_uppercase`
    /// here would be a rule somebody has to remember does not apply to 高级.
    AdvancedGroup,
    /// The verb that ends every Advanced group: it puts that page's advanced
    /// rows back, and nothing else on the page.
    ResetAdvanced,

    // ── customising a colour scheme (§7.1.6c-4c) ─────────────────────────
    // Moved onto the picker's own rows by the 2026-08-19 ruling.
    /// **The verb both scheme pickers end with**, behind a hairline: it copies
    /// the scheme in force into the reader's own folder and opens the copy.
    ///
    /// It is `Customise scheme…` in everything but where it is written, and the
    /// words got shorter because the place answered half of them. The scheme in
    /// force is the item ticked two rows above the verb, so the verb no longer
    /// has to say which scheme it will copy — the reader can see it. The
    /// ellipsis stays: pressing it does not finish the job, it hands you a file.
    /// The verb at the foot of the update row's picker. **No ellipsis**: it hands
    /// an address to the browser rather than opening a second asking.
    AddScheme,
    /// **The verb the font picker ends with**, on the same terms and behind the
    /// same hairline: it opens the system's own Fonts page, where a font is
    /// installed by dropping a file on it.
    ///
    /// The list is every monospaced family DirectWrite reports, which makes the
    /// honest answer to "my font isn't here" *install it* — and until this row
    /// existed the picker ended without saying so, leaving a reader who had
    /// downloaded a Nerd Font ten minutes earlier no way to learn that the
    /// machine, not this product, was the thing that had not heard of it yet.
    InstallFonts,
    /// The title of the card raised when the scheme **in force** stops parsing.
    ///
    /// Separate from [`Self::SchemeFileSkipped`], which is the startup card
    /// about a file in the folder: that one says "this scheme is not in your
    /// list", and this one has to say "the file you are editing is broken and
    /// the window kept the colours it had". Two different pieces of news about
    /// one kind of file.
    SchemeInUseBroken,
    /// And the title of the card raised when it stops existing.
    SchemeInUseGone,

    // ── deleting a colour scheme (§7.1.6c-4d, user ruling 2026-08-18) ──────
    //
    // **Three strings left this table on 2026-08-19** — `Delete scheme…` and the
    // two halves of the line above it — and none of them was replaced. The verb
    // is a `×` on the row it acts on now, which needs no word; the line said
    // which scheme the button would act on, and a mark on a row says that by
    // standing on it; and the refusal said a bundled scheme has no file, which a
    // bundled row now says by revealing no marks at all. A sentence deleted
    // because the picture already says it is the best kind of translation work
    // there is.
    /// The title of the card raised when a scheme file has been recycled.
    SchemeDeleted,

    // ── the window's ground picture, refused (§7.1.6c-4d) ──────────────────
    /// The title of the card raised when the chosen picture is not on screen.
    ///
    /// It says the *effect* and leaves the reason to the body, because the two
    /// halves answer different questions: a reader who chose a wallpaper and got
    /// no wallpaper is first asking whether the window heard them.
    BackgroundPictureRefused,

    // ── the Profiles page (§7.1.6c-6) ──────────────────────
    //
    // **The profiles' own names are not here and never will be.** `PowerShell 7`,
    // `WSL`, `Git Bash` and `Command Prompt` are product names, a Chinese window
    // spells them the way an English one does (§G S103), and every one of them is
    // byte-compared against what a shell announces about itself — which is what
    // `no_profile_title_has_been_pulled_into_the_language_table` pins.
    /// The rail's second word and the page's heading, which are two entries for
    /// [`Self::NavGeneral`]'s reason: this file upper-cases at the source.
    NavProfiles,
    CategoryProfiles,
    /// The one verb this slice ships live on a row.
    ///
    /// The arrows carry no words: they are glyphs, and the sentence a *dark*
    /// arrow owes ("already first") needs a tooltip, which is a channel this
    /// dialog has never had. It arrives with the row menu in the next slice,
    /// where the refusals that have reasons have to live anyway.
    ProfilesDuplicate,
    ProfilesEnableViaProfile,
    /// The badges. They report and are not controls, which is why they wear the
    /// group label's type and the ink an unavailable thing wears.
    ProfilesBadgeDefault,
    /// The same badge on a machine that was never asked: this is the row the
    /// `+` opens, and it is that row because it is the first shipped shell this
    /// machine has rather than because anybody picked it.
    ProfilesBadgeDefaultAutomatic,
    ProfilesBadgeHidden,
    /// **The agent group's own line** — what to do about an agent this window
    /// looked for on Windows and did not find (user ruling 2026-08-29).
    ///
    /// It carries no name, and that is the ruling rather than a shortening: the
    /// rows above it each say which agent they are, the way out is the same for
    /// all of them, and the sentence written seven times with one word changed
    /// is what this replaced. `<command>` is a placeholder in both languages —
    /// the reader takes it from the row they are missing.
    ///
    /// Drawn only while a row is missing, and never on a machine that has all
    /// seven ([`crate::profiles::agent_note_after`]).
    ProfilesAgentInsideWsl,

    // ── the honest capability sentences (J85) ──────────────────
    //
    // The authority is `docs/shell-integration.md`'s "What each profile actually
    // gets"; this page does not build a second matrix, it draws one row of that
    // one. Each names the markers it HAS and the ones it has NOT — no row claims
    // a capability by omission — and each is written to about fifty-eight
    // characters, which is what the text column holds once the action run has
    // taken its fixed reserve on the right.
    /// A bash the terminal hands its own init file to: everything, unconditional.
    CapFull,
    /// PowerShell, both editions. **The condition is in the sentence** because
    /// this page cannot probe for it: whether `folio.ps1` is dot-sourced into
    /// the user's profile script is known only to a live session that has
    /// already sent OSC 133, and a settings page has never had that. Said this
    /// way the sentence is true in every state and needs no probe.
    CapPowerShell,
    CapPowerShellNotProvided,
    CapPowerShellViaProfile,
    /// The effective execution policy refuses `$PROFILE` and one command the user may run
    /// (`shell_integration::POLICY_COMMAND`) would allow it.
    CapPowerShellPolicyChangeable,
    /// The row menu's item for the policy command: what `Copy` copies, named.
    ProfilesCopyPolicyCommand,
    /// The effective execution policy refusing `$PROFILE` is set by Group Policy.
    CapPowerShellPolicyManaged,
    /// The execution policy set for the PowerShell process — by the row's own
    /// `-ExecutionPolicy` or by `PSExecutionPolicyPreference` — refuses `$PROFILE`, so no
    /// user-scope command would change it. One sentence true for both sources.
    CapPowerShellPolicyProcess,
    /// `$PROFILE` is stored where `RemoteSigned` refuses it, or where this edition cannot tell.
    CapPowerShellPolicyLocation,
    /// A question the row depends on (the parse answer, the edition's observation) got no
    /// answer; the next visit to the Profiles page asks again (release read m2).
    CapPowerShellUndetermined,
    /// The edition's observation could not run — its worker's start was refused, or it ended
    /// before it answered — so the row claims nothing; the next visit to the Profiles page asks
    /// again (T-OBSERVATION-REFUSAL-ON-THE-PAGE).
    CapPowerShellCheckNotRun,
    /// The edition runs `-Command` text in Constrained Language Mode, where the loader does
    /// nothing: the row claims nothing and offers nothing (T-PROBE-NO-CACHED-FAILURE).
    CapPowerShellConstrained,
    /// WSL. The same everything, and the same honest condition — a `zsh` or
    /// `fish` login never reads the init file the launcher was handed.
    CapWslBash,
    /// `cmd`, whose whole integration is what fits in `PROMPT`: the prompt
    /// boundaries and the directory, and no exit code, because the format
    /// string has no substitution that reads one. It is the only shipped row
    /// that has to say what it has not got.
    CapCmd,
    /// A profile served by no script at all.
    CapNone,

    // ── the Rendered blocks page's third row (2026-08-18) ──────────────────
    //
    // Appended here rather than beside `RowInlineFormulas`, which is where this
    // file's own grouping discipline would put it, and the reason is the day
    // rather than the subject: three lanes were adding rows to this table at
    // once, and a new entry in the middle of the settings family is a conflict
    // in every one of the three. The order of this enum carries no meaning —
    // `visible_rows` decides what the dialog shows and in what order — so the
    // cost of appending is one paragraph of explanation and the cost of slotting
    // was three merges.
    RowTables,
    DescTables,

    // ── the profile editor (§7.1.6c-6b) ────────────────────
    //
    // The row's remaining verbs, the sub-page's fields and the two refusals a
    // menu item can carry. Every sentence states a fact about the profile or the
    // machine and none of them says "we" — `ui-copy-no-editorial`'s ruling, met
    // on the page with the most sentences in the dialog.
    /// The one verb in the open on a row, which is what a person came to this
    /// list to do. The other four are behind the `⋯`.
    ProfilesEdit,
    ProfilesHide,
    ProfilesShow,
    ProfilesDelete,
    /// The menu item ruled onto the row (user ruling 2026-08-17, Q4): the
    /// picker itself stays on the General page, so the default still has one
    /// place it is *chosen*, and this is the same choice made from the table it
    /// is a fact about.
    ProfilesSetDefault,
    /// Why `Set as default` is dark on the row that already is one — named as a
    /// state rather than as a rule, which is the register every refusal in this
    /// menu wears.
    ///
    /// **The two arrows' own sentences are not here** ("already first", "already
    /// last", "move up", "move down"). This dialog has never drawn a tooltip and
    /// still has not got one: the refusals that arrived with this slice are menu
    /// *items*, which have a line to carry theirs. A string with nothing to draw
    /// it would be a translation nobody can ever read, so those four ship with
    /// the channel and not before it.
    ProfilesAlreadyDefault,
    /// The foot of the list.
    ProfilesNew,
    /// The everyday half of the editor, in the order somebody decides a profile:
    /// what it is called, what it runs, where it starts, what colour names it.
    ProfilesRowName,
    ProfilesRowNameDesc,
    ProfilesRowProgram,
    ProfilesRowProgramDesc,
    /// The `Login shell` switch under the program (0.4.6 ticket 74, issue #12).
    ProfilesRowLogin,
    ProfilesRowLoginDesc,
    /// Why the `Program` field is refusing: what was typed is a program and its
    /// arguments, and only the program goes there (0.4.6 ticket 74).
    ProfilesProgramHasArguments,
    ProfilesRowStartingDir,
    ProfilesRowStartingDirDesc,
    ProfilesRowColour,
    ProfilesRowColourDesc,
    /// The three answers the starting-directory picker carries.
    ProfilesInherit,
    ProfilesHome,
    ProfilesChooseFolder,
    /// The eight struck colours, named. A swatch alone cannot be spoken, read
    /// aloud or searched, and these are not product names — unlike a profile's
    /// own title, which is why those stay out of this table and these come in.
    ProfilesColourBlue,
    ProfilesColourTeal,
    ProfilesColourGreen,
    ProfilesColourAmber,
    ProfilesColourRed,
    ProfilesColourMagenta,
    ProfilesColourViolet,
    ProfilesColourSlate,
    /// What the Colour picker's button says on a profile duplicated from a
    /// built-in: it wears that built-in's mark, which is none of the eight and
    /// is telling the truth about what it is a copy of. Nothing in the list is
    /// ticked while this is the value.
    ProfilesColourInherited,
    /// And what it says on one of the five this build ships: the mark came with
    /// the product and is not one of the eight — the row is greyed whole and its
    /// sentence carries the reason.
    ProfilesColourFixed,
    /// The Advanced group's rows.
    ProfilesRowArgs,
    ProfilesRowArgsDesc,
    ProfilesRowEnv,
    /// **The plan's own sentence, earned** (§7.1.6c-6c). It said `Stored for
    /// this profile. Nothing reads it into a session yet` for exactly as long as
    /// that was true, which was one slice; the spawn path reads it now, and the
    /// three words that matter are `over what Folio sets` — the layering rule
    /// (`profiles::Profile::env`) said in the place a reader is standing.
    ProfilesRowEnvDesc,
    ProfilesRowHyperlink,
    ProfilesRowHyperlinkDesc,
    ProfilesRowIntegration,
    ProfilesEnvAdd,
    ProfilesEnvName,
    ProfilesEnvValue,
    /// A ghost row's value when it is each pane's own (the attention wire's
    /// address and capability), which a profile cannot show (H2-NITS).
    ProfilesEnvPerPane,
    /// `Auto`, `On`, `Off` — the hyperlink answer's three, where `Auto` is the
    /// terminal's own declaration and the other two are this profile overruling
    /// it.
    ProfilesAuto,
    ProfilesOn,
    ProfilesOff,
    /// The two verbs a foot can carry, and only ever one of them: a built-in
    /// drops its overrides, a profile of the reader's own is deleted.
    ProfilesRestoreAll,
    ProfilesDeleteBtn,
    ProfilesBrowse,
    /// Why a `Hide` is dark. Both are guards and not politeness: hiding the
    /// default leaves no new tab to open, and hiding the floor puts a hole in the
    /// bottom of every degradation chain in the product.
    ProfilesCannotHideDefault,
    ProfilesCannotHideFallback,
    /// Why the name field is refusing. Two sentences and not one, because they
    /// are two different things to do about it.
    ProfilesNameBlank,
    ProfilesNameTaken,
    /// The verb on the deletion card — the way back this product already struck
    /// once as `Ctrl+Shift+T`, which is what a deletion with no confirmation is
    /// owed.
    ProfilesUndo,

    // ── the environment, the hyperlink answer and the door (§7.1.6c-6c) ────
    //
    // Appended at the end of the table for the reason the `Tables` pair one
    // family up gives: three lanes were adding rows at once and a new entry in
    // the middle of the settings family is a conflict in every one of them. The
    // order of this enum carries no meaning — `visible_rows` and each row's own
    // `option_label` decide what is shown and where.
    /// The five doors, as the `Shell integration` picker names them. `Auto` is
    /// [`Self::ProfilesAuto`] with the derived door in parentheses, composed by
    /// [`profile_integration_auto`], which is the mock-up's own `Auto (None)`.
    ///
    /// Named after the **mechanism** rather than after the shell, because that
    /// is what the row chooses: a bash under WSL and a Git Bash are both served
    /// by the init file, and a picker that said `Git Bash` on a row starting
    /// `bash` in a distribution would be naming the wrong thing. `zsh` gained a
    /// door of its own (review row R3-6) and it is named the same way — the
    /// directory it reads its startup files out of, not the shell.
    ProfilesIntegrationPowerShell,
    ProfilesIntegrationBash,
    ProfilesIntegrationZsh,
    ProfilesIntegrationCmd,
    ProfilesIntegrationNone,
    /// The four capability sentences with their links struck out — a profile
    /// whose own `FORCE_HYPERLINK` row says `0`, or whose `TERM_PROGRAM`
    /// override stops `folio.ps1` recognising the session it is in.
    ///
    /// Twins rather than a clause bolted on, because each sentence already lists
    /// what it has and what it has not, and a sentence that named hyperlinks in
    /// both halves would be reading as a correction of itself.
    CapFullNoLinks,
    CapPowerShellNoLinks,
    CapWslBashNoLinks,
    CapCmdNoLinks,
    /// `No shell integration` said at the length the editor's own row has room
    /// for. The list's third line shares its row with an action run and holds
    /// about fifty-eight characters; the editor's `Shell integration` row has the
    /// page's whole width, and a reader standing in front of that picker is owed
    /// what the answer costs rather than the category it falls in.
    CapNoneLong,
    CapNoneLongNoLinks,

    // ── the Rendered blocks page's fourth row (2026-08-18) ─────────────────
    //
    // Appended for `RowTables`' own reason, which has not changed: the order of
    // this enum carries no meaning — `visible_rows` decides what the dialog
    // shows and in what order — and a new entry in the middle of the settings
    // family is a conflict in every lane that is adding one.
    RowBlockMaxHeight,
    DescBlockMaxHeight,
    /// The uncapped end of the `Maximum height` picker: the one option that is a
    /// word rather than a quantity, which is why it is in this table and the
    /// three numbers beside it are not.
    OptionBlockHeightNone,

    // ── the tail: every surface born after §7.1.6c-3a ──────────────────────
    //
    // One contiguous block at the end, for the reason the four families above
    // it give and which is now this table's standing rule: the order of this
    // enum carries no meaning, and an entry slotted into the middle of a family
    // is a conflict in every lane that is adding one.
    //
    // What arrives here is the sweep the string inventory promised: the
    // shortcut table's own names, the Git panel and the graph, the command
    // rail's glance card, the search capsule, the terminal's right-click menu
    // and the pane's `⌄`, the confirmation gate's four newer questions, and the
    // handful of sentences that escaped the earlier slices. The rules are the
    // ones the header states — `&'static str` throughout, technical tokens
    // (`git`, `HEAD`, `PiP`, key caps, `folio.ps1`) untranslated because they
    // are names, and no sentence in which this window is a party to the
    // conversation.

    // ── the Shortcuts page (`crate::shortcuts::BINDINGS`) ──────────────────
    //
    // **The row's name is a `Text` and not a `&'static str`, and the id beside
    // it is still a `&'static str`.** That split is the whole of what makes the
    // page translatable without making `keybindings.json` a translated file: a
    // user's file names rows by `"new-tab"`, which is a byte string this table
    // must never touch, while the words over them are read by a person.
    //
    // `New tab` and `Settings` are not here. They are [`Self::RailNewTab`] and
    // [`Self::Settings`], because they are the same two verbs the rail's `+` and
    // the gear already name — the second of those is the precedent this file set
    // in its first slice, and one verb with two spellings is how two surfaces
    // come to disagree.
    /// **Nine entries and not one with a number in it**, which is the shape the
    /// signature forces rather than a preference: a title is a `&'static str`,
    /// and `转到标签 5` cannot be built at compile time out of a `5`. They are
    /// nine rows in `keybindings.json`, nine chords in the audit and nine names
    /// here; the editor folds them into [`Self::ShortcutFamilyGotoTab`] and only
    /// a chord conflict ever names one of them alone.
    ShortcutGotoTab1,
    ShortcutGotoTab2,
    ShortcutGotoTab3,
    ShortcutGotoTab4,
    ShortcutGotoTab5,
    ShortcutGotoTab6,
    ShortcutGotoTab7,
    ShortcutGotoTab8,
    ShortcutGotoTab9,
    ShortcutNextTab,
    ShortcutPrevTab,
    ShortcutReopenClosed,
    ShortcutJumpAttention,
    /// **Held for one release while the row it names was out of the table**
    /// (user ruling 2026-08-28; DESIGN.md §7.55).
    ///
    /// `command-palette` left `shortcuts::BINDINGS` for the v0.1 preview
    /// because the verb behind it did not exist yet, and this string stayed
    /// rather than being deleted and re-added: deleting it would have made the
    /// withdrawal invisible in both directions, and the day the row came back
    /// somebody would have translated `Command palette` a second time and got
    /// a second wording for one verb. That day was 2026-09-02, the row is back
    /// in the table, and this entry is read from it like any other.
    ShortcutCommandPalette,
    // ── the command palette (DESIGN.md §7.55) ──────────────────────────
    /// The empty input's own line, and the whole of what the box explains
    /// about itself: a reader who has just pressed the chord needs to be told
    /// what may be typed, not what the box is called.
    PaletteFieldPlaceholder,
    /// The five section headings. They are nouns for the kind of thing under
    /// them rather than instructions, because a heading in a list somebody is
    /// aiming down is a signpost and not a sentence.
    PaletteSectionActions,
    PaletteSectionPlaces,
    PaletteSectionCommands,
    PaletteSectionFiles,
    PaletteSectionSettings,
    /// Under `Files`, while the walk that answers it is still running — a
    /// section that is about to have an answer is not the same as one with
    /// none.
    PaletteIndexing,
    /// Under `Files`, when the query found none **and** the walk stopped on
    /// its own cap. The file may well be there; a reader who is told only
    /// "nothing matches" would conclude it is not.
    PaletteFilesTruncated,
    /// The whole list, when the query matched nothing anywhere.
    PaletteNoMatches,
    ShortcutSplitHorizontal,
    ShortcutSplitVertical,
    ShortcutDuplicatePaneSplit,
    ShortcutFilesPane,
    ShortcutGitPage,
    ShortcutSavePreview,
    /// The preview editor's two history rows (ticket T3).
    ShortcutUndoPreview,
    ShortcutRedoPreview,
    ShortcutPrevCommandMark,
    ShortcutNextCommandMark,
    ShortcutOpenSearch,
    /// The walk's two rows. **Not the search capsule's two tooltips**
    /// ([`Self::SearchTipNext`]): those carry their key caps in parentheses
    /// because a tooltip is the only place that chord is written down, and this
    /// page draws the caps in a column of their own.
    ShortcutNextMatch,
    ShortcutPrevMatch,
    /// `PiP` stays `PiP` — it is the feature's name, and the four slots are
    /// numbered for the same reason the nine tabs are.
    ShortcutSummonPip1,
    ShortcutSummonPip2,
    ShortcutSummonPip3,
    ShortcutSummonPip4,
    /// The folded row's own name. The en dash is a range and survives
    /// translation the way [`Self::RootBrowse`]'s ellipsis does.
    ///
    /// **One entry and not two since 2026-09-07**: the picture-in-picture slots
    /// had a family name too, and it went with the fold — a name for a line the
    /// page no longer draws is a sentence with nowhere to be said.
    ShortcutFamilyGotoTab,
    /// Where a scoped row is in force — the first clause of the muted line under
    /// its name.
    ShortcutScopePreview,
    ShortcutScopeTerminalPrimary,
    ShortcutScopeSearchOpen,
    /// And the second clause: the key is claimed, the verb behind it has not
    /// arrived (§7.1.5e).
    ///
    /// **One clause since 2026-09-07, and the reason is the column it is drawn
    /// in** (§7.1.6c-2″). It said "Bound, but the action behind it is not built
    /// yet" — and the first row ever to actually wear it, a picture-in-picture
    /// slot with a chord just recorded on it, showed "Bound, but the action
    /// behind it is…": the row also carries key caps, a `Record` and a `↺`, and
    /// what the ellipsis ate was the whole of the fact. This is the conflict
    /// sentence's lesson met a second time (§7.1.6c-2′): a sentence with no
    /// second clause has no second clause to lose — and the dropped half was
    /// already said by the caps standing beside it.
    ShortcutNotePending,
    /// What a folded row says about the chords it folded. **Three entries and
    /// not one with a clause bolted on**, because the join is a `; ` in English
    /// and a `；` in Chinese, and a formatter that composed them would have had
    /// to carry a punctuation table nobody asked for.
    ShortcutNoteOnePerMember,
    ShortcutNoteNoneAssigned,
    ShortcutNoteSomeUnassigned,
    /// The word on a row whose chord is a bare `Ctrl` and one letter: the key no
    /// longer reaches the program in the pane (owner rulings 2026-09-22 and
    /// 2026-09-23). It replaced the recorder's refusal of the same chord.
    ShortcutNoteShell,
    /// What stands where the caps would be on a row with no chord.
    ShortcutUnbound,
    /// The two rows the audit listed and declined, and the line under them.
    ShortcutReservedMoveFocus,
    ShortcutReservedResizePane,
    /// A template: `{modifier}` is the word the declined rows' own caps spell
    /// the `Alt` key in on this keyboard (filled by
    /// [`shortcut_reserved_arrow_note_in`]).
    ShortcutReservedAltArrow,
    /// The recorder's standing refusal. The chord in it is key caps and stays as
    /// it is; what is translated is the reason.
    ShortcutHintAltGrZone,
    /// The recorder's second, and the only one that is about which row is asking:
    /// the summon's key is claimed from Windows, so a chord with no modifier on
    /// it would be taken from every program on the machine.
    ShortcutHintGlobalNeedsModifier,

    // ── the Git page (`crate::git_panel`) ──────────────────────────────────
    //
    // `git`, `HEAD`, `git commit` and `git.exe` are the program's own words and
    // are spelled the same in both columns — the header's "technical tokens"
    // rule, applied to the surface that has the most of them.
    GitNotARepository,
    GitReading,
    /// Who is speaking on a card raised by a refused write. **The one entry
    /// here whose two columns are the same string** — see `UNTRANSLATED`.
    GitToastTitle,
    /// Lower case: it is a clause fitted after a branch name, not a sentence.
    GitUnborn,
    GitDetached,
    GitLoadMore,
    GitCommitNoFiles,
    /// The three status groups. **Upper case at the source** (N4): this pipeline
    /// has no `text-transform`, and the Chinese has no case to raise.
    GitGroupStaged,
    GitGroupChanges,
    GitGroupUntracked,
    /// Their teaching sentences. They are the only place this page explains what
    /// the index is, so the Chinese teaches too rather than naming.
    ///
    /// **Read by the rows and no longer by the heading** (user report,
    /// 2026-08-25) — see `crate::git_panel::group_tooltip`. The heading's own
    /// two sentences, `GitBranchesTip` and `GitCommitsTip`, went altogether:
    /// what they promised is on the rows that keep the promise.
    GitGroupStagedTip,
    GitGroupChangesTip,
    GitGroupUntrackedTip,

    // ── what a status is, in words (T-GIT-STATUS-WORDS) ────────────────────
    /// **One word per letter of git's alphabet** (owner's report 2026-09-13: a
    /// row wore `UU` and the owner had to ask what it meant).
    ///
    /// The row draws git's letters, because two letters in a 17-pixel chip is
    /// the whole signal a 240-pixel column has room for. These are what the
    /// tooltip says instead — the same fact as a word a reader can act on. Each
    /// one is the *event*, not the column it happened in: where it happened is
    /// the clause `git_status_staged` fits around it.
    GitStatusModified,
    GitStatusTypeChanged,
    GitStatusAdded,
    GitStatusDeleted,
    GitStatusRenamed,
    GitStatusCopied,
    /// `??` and `!!`. **Their own entries and not the UNTRACKED heading's**:
    /// the heading is upper case at the source (N4) and a sentence is not, and
    /// case is content in this table rather than a style a painter applies.
    GitStatusUntracked,
    GitStatusIgnored,
    /// **The working tree's half, when the index has a half too** — the second
    /// clause of `MM`, `AD`, `RM` and the rest.
    ///
    /// A second vocabulary and not the words above with a lower-case letter:
    /// what the first clause says is what git was told to remember, and what
    /// this one says is what happened to the file *afterwards*, which is a
    /// different sentence in both languages and a word with no case at all in
    /// one of them.
    GitStatusSinceModified,
    GitStatusSinceTypeChanged,
    GitStatusSinceAdded,
    GitStatusSinceDeleted,
    GitStatusSinceRenamed,
    GitStatusSinceCopied,
    /// **The seven unmerged pairs git names, and the word for an eighth nobody
    /// has seen.**
    ///
    /// git's own table (`git status`, the short format's legend) spells a
    /// conflict as a *pair* — `UU`, `AA`, `DD`, `AU`, `UA`, `DU`, `UD` — and
    /// the pair is the meaning: `AA` is two additions that are a disagreement,
    /// and neither letter says so on its own. So these are seven entries rather
    /// than a composition of two halves.
    ///
    /// **`us` is `you`.** git says "added by us" and this window may not: the
    /// window is not a party to the merge, and `no_string_in_the_window_speaks_in_the_first_person`
    /// holds that line for every sentence in this table.
    GitStatusConflict,
    GitStatusConflictBothModified,
    GitStatusConflictBothAdded,
    GitStatusConflictBothDeleted,
    GitStatusConflictAddedByYou,
    GitStatusConflictAddedByThem,
    GitStatusConflictDeletedByYou,
    GitStatusConflictDeletedByThem,

    GitBranchesHeading,
    GitRemotesHeading,
    GitRemotesTipShut,
    GitRemotesTipOpen,
    GitCommitsHeading,
    /// One verb on one repository, seen from the panel's masthead and the
    /// graph's toolbar — one string, for [`Self::Settings`]'s reason.
    GitRefreshTip,
    /// The row verbs' tooltips. `Stage` and `Unstage` are also what the row menu
    /// writes, and they are one entry each: the menu row and the hover button
    /// are the same act on the same file.
    GitActStage,
    GitActUnstage,
    /// The two discards, which are one word to the reader and two commands to
    /// git — the tooltip is where that difference is said.
    GitActDeleteFile,
    GitActDiscardChanges,
    GitActStageAll,
    GitActUnstageAll,
    GitActLoadMore,
    GitActOpenGraph,
    /// A history with nothing in it. A capital where [`Self::GitUnborn`] has
    /// none, because this one stands alone on a row.
    GitNoCommits,
    GitFaultTimedOut,
    /// A write or checkout refused at the press: its repository's mutation
    /// lane already owes as many as it holds (`git::NotRun::Full`).
    GitNotRunFull,
    /// A write or checkout whose repository's worker ended before it ran
    /// (`git::NotRun::WorkerGone`).
    GitNotRunWorkerGone,
    /// A write or checkout whose worker could not be started
    /// (`git::NotRun::NotStarted`).
    GitNotRunNotStarted,
    /// A write or checkout whose work failed inside Folio after git may have
    /// run it (`git::GitFault::Unfinished`); the page is read again.
    GitUnfinished,
    /// The fifth of the worker sentences, in the shape the other four wear: a
    /// worker dying is a feature going away, and the line has to say which half
    /// still works.
    GitWorkerStopped,
    /// It says what to do about it and not only what is wrong (user ruling
    /// 2026-08-16). `Git for Windows` is a product's name and stays.
    GitNotFound,

    // ── the commit graph (`crate::git_graph`) ──────────────────────────────
    /// The meta line's two leads. They are prefixes to a value, so the Chinese
    /// carries the full-width colon the value hangs off.
    GraphMetaParents,
    GraphMetaCommittedBy,
    /// The newer end of a comparison when it is not a commit.
    GraphCompareWorkingTree,
    /// The five column heads, in `.glabel` grammar and upper-cased at the source
    /// for [`Self::GitGroupStaged`]'s reason. **Length-sensitive**: `GRAPH` is
    /// dropped below 44 logical pixels of column, and the four beside it share a
    /// row with the values under them.
    GraphHeadingGraph,
    GraphHeadingDescription,
    GraphHeadingAuthor,
    GraphHeadingDate,
    GraphHeadingCommit,
    /// The working tree's own row, which is not a commit.
    GraphUncommitted,
    /// What stands in its date column.
    GraphUncommittedTime,
    GraphSearchPlaceholder,
    GraphSearchNone,
    /// The filter's resting word, and the menu's first row.
    GraphFilterAll,
    GraphToolFilterTip,
    GraphToolSearchTip,
    GraphToolSearchClearTip,
    /// A file git counted no lines in.
    GraphFileBinary,
    /// **One sentence, two surfaces**: the panel's commit row and the graph's.
    /// They were two literals differing only in a dash until this slice, which
    /// is exactly the drift the table exists to end.
    GraphMergeCommit,
    /// The graph's own last line on a commit row — the panel's rows have no
    /// double-click and do not say this.
    GraphDoubleClickCheckout,
    /// And the uncommitted row's, which unfolds rather than checks out.
    GraphClickToList,

    // ── the command rail's glance card (`crate::cmdrail`) ──────────────────
    /// What the card says about a mark whose text the ledger never got, and
    /// about a hit whose line the transcript has since evicted. Both are
    /// categories rather than quotations, which is why they are lower case and
    /// drawn in the muted ink.
    RailPeekEmptyCommand,
    RailPeekEmptyLine,
    /// What the card says about the tick that belongs to the prompt the shell is
    /// standing at right now — a record opened by `A` that has seen no `C` and
    /// carries no typed line. The third of the same kind: a state rather than a
    /// quotation, lower case, in the muted ink.
    RailPeekAtPrompt,

    // ── the search capsule (`crate::search`) ───────────────────────────────
    //
    // `Aa`, `ab`, `.*`, `3/17`, `0/0` and the em dash the broken pattern shows
    // are not here: they are symbols and quantities, and a translated `Aa` would
    // be a toggle nobody recognises.
    SearchPlaceholder,
    SearchTipCase,
    SearchTipWord,
    SearchTipRegex,
    /// The three that carry a chord. The caps inside the parentheses are keys
    /// and stay in both columns.
    SearchTipPrevious,
    SearchTipNext,
    SearchTipClose,

    // ── the terminal's right-click menu (`crate::profiles`) ────────────────
    //
    // **Length-sensitive as a set**: the menu is measured against its widest row
    // and every row is drawn at that width, so the Chinese column is written to
    // stay inside the English one's box.
    TermMenuCopy,
    TermMenuPaste,
    TermMenuSelectAll,
    /// The ellipsis is this window's promise that a row asks before it acts.
    TermMenuFind,
    TermMenuClearScreen,
    TermMenuClearScrollback,
    /// The seventh row: the shell in this pane is ended and a new one takes its
    /// seat, on the same profile, in the last folder it reported.
    TermMenuShellAgain,

    // ── the system's own menus and dialogs (`bt_platform`) ─────────────────
    //
    // Words `bt-platform` puts on a surface the system draws, passed in with the
    // call that shows it (T-NATIVE-LABELS-FROM-THE-CALLER): that crate has no
    // table of its own. Two columns because each sits beside the system's own
    // words, and a Mac and a Windows machine say Copy differently in Chinese.
    /// The one row of the formula's right-click menu (`MathContextMenu`).
    FormulaMenuCopyLatex,
    /// The name beside the image filter in the Windows file chooser
    /// (`ImagePicker`). The macOS panel filters by type and names no filter.
    ImageFileType,

    // ── the pane's `⌄` menu (`crate::profiles`) ────────────────────────────
    /// The submenu head. The `▸` is drawn rather than written.
    PaneMenuSplitWith,
    PaneMenuNewInFolder,
    PaneMenuDuplicate,
    PaneMenuMoveToNewTab,
    /// Restore the modes a dead program left active in this pane.
    ResetTerminalModes,
    /// The picker's caption, upper-cased at the source with the group labels it
    /// shares its grammar with.
    PaneMenuSplitCaption,
    /// **One verb, three surfaces**: the pane head's `×`, this menu's own row
    /// and the shortcut table's line for `Ctrl+Shift+W`.
    ClosePane,
    /// The tip on the `⌄` itself. It names what the menu is *for* rather than
    /// what it is, and the second clause is there because the sixth entry closes
    /// the pane.
    PaneChevronTip,

    // ── a git row's menu and the branch filter (`crate::profiles`) ─────────
    GitMenuCheckout,
    GitMenuCreateBranch,
    GitMenuCreateTag,
    GitMenuRename,
    GitMenuDeleteTag,
    GitMenuCheckoutTracking,
    GitMenuOpenDiff,
    /// **`Reveal in Explorer` — one verb, and since 2026-08-25 three menus.**
    ///
    /// It was written for the Git row's menu and it sits in that block still,
    /// because moving a string is how a merge loses one. What changed is who
    /// says it: a tree's file row and a tree's folder row offer the same verb,
    /// and a window that spelled it `Show in Explorer` on one menu and
    /// `Reveal in Explorer` on another would be teaching a reader that the two
    /// do different things. `Runtime::reveal_in_explorer` already makes that
    /// argument about the three *feet*; this is the same argument about the
    /// words.
    ///
    /// `Explorer` is the name of a program on this machine and stays.
    MenuRevealInExplorer,
    GitMenuCopyHash,
    GitMenuCopySubject,
    GitMenuCopyName,
    GitMenuCompareSelected,
    GitMenuCompareWorking,
    GitFilterShowRemotes,
    GitFilterShowTags,
    /// What the three named prompts' empty fields say they want.
    GitPromptBranchName,
    GitPromptTagName,
    GitPromptNewName,

    // ── the confirmation gate (`crate::restore`) ───────────────────────────
    //
    // The gate had one question when this table was written and has six now.
    // Its two buttons are shared with the menus whose verbs they carry, which is
    // the gate's own rule stated in `GATE_DELETE_TEXT`: a gate headed
    // `Delete this branch?` whose other button said `Discard` would be two words
    // for one act.
    GateDiscard,
    GateCancel,
    GateDelete,
    GateClear,
    GateTitleUnsaved,
    /// The line a close's question adds when it is put at the end of its wait for
    /// a save that is still on its way to the disk (S-6b).
    GateSaveStillOnItsWay,
    /// The title of a close's question when what it would lose is only saves
    /// that have not reached the disk, over buffers with no unsaved edits (S-6b).
    GateTitleSaveNotLanded,
    /// It says *changes*, not *unsaved changes*: the file on disk is saved, and
    /// what is about to go is the difference between it and what git has.
    GateTitleGitDiscard,
    GateTitleGitDelete,
    GateTitleGitDeleteBranch,
    GateTitleGitDeleteTag,
    GateTitleClearScrollback,

    // ── a ref name the field can already tell is impossible (`crate::git`) ──
    //
    // git's rule in the reader's words rather than git's: `check-ref-format`
    // answers with an exit status and has no sentence to quote. The characters
    // named in them are characters and are not translated.
    RefNameEmpty,
    RefNameSpace,
    RefNameRange,
    RefNameReserved,
    RefNameDash,
    RefNameLock,
    RefNameShape,

    // ── the file peek card and the diff document ───────────────────────────
    /// The card's refusal — the preview pane's own sentence said in one line, and a
    /// different sentence from [`Self::PreviewRefusalBinary`] because this one
    /// covers the unrecognised type as well.
    PeekUnknown,
    /// **What the card says over a reference whose file has been deleted** (user
    /// ruling 2026-08-28, §7.37). A different sentence from [`Self::PeekUnknown`]
    /// because it is a different fact: the refusal is about a file this window
    /// will not read, and this is about a file that is not there to read.
    PeekFileGone,
    /// A diff with nothing in it, which is not a failure: a commit's reading of
    /// a file it did not touch, or two copies that agree.
    GitDocumentEmpty,
    /// A diff or a file at a commit whose question nobody will answer — git
    /// reading stopped, or would not take it — said where "Loading …" would
    /// stand, with the way back: opening it again asks again.
    GitDocumentUnanswered,

    // ── a drag's landing caption, the two that escaped ─────────────────────
    /// The captions a file row and a folder row earn over a preview seat, beside
    /// [`Self::DragSwapPanes`] and [`Self::DragReplacePane`].
    DragOpenInPreview,
    DragRootTreeHere,
    /// **The caption a file row earns over a terminal's middle** (§7.1.1, user
    /// ruling 2026-09-16).
    ///
    /// The third of this family and the one that is not a view verb at all: the
    /// two above change what a pane is *showing*, and this one puts characters
    /// on a command line. Which is exactly why the word has to be on the box —
    /// the ruling that opened this zone rests on the label being there, because
    /// the label is the whole of what tells a reader that this middle means
    /// something the other middles do not.
    DragPastePath,

    // ── the Terminal page's Scrollback row (P2-9 slice 2, 2026-08-19) ──────
    //
    // One contiguous block at the end, per this table's standing rule.
    /// The row that names how much of its own past a pane keeps.
    RowScrollback,
    /// Its sentence. Says **per pane**, because that is the half a reader
    /// cannot infer: the number is spent once for every terminal on screen,
    /// and a window with four of them is holding four of these.
    DescScrollback,
    /// The row directly under it: how a pane sets a line too long to fit it.
    RowLineWrapping,
    /// Its sentence when wrapping is on, and one of the two halves of the only
    /// description on this page that reads its own value.
    DescLineWrappingOn,
    /// And its sentence when wrapping is off, which **names the gesture**.
    ///
    /// The one line in this product that talks about reading sideways. A pane
    /// that has stopped folding is a pane whose right-hand text is off the edge
    /// with nothing on screen saying how to reach it, and there is no other
    /// surface where that would be said: the horizontal bar appears only once
    /// there is something to scroll to, which is exactly when a reader has
    /// already concluded the text is gone. So the row pays the debt in a clause
    /// on a sentence that was going to be written anyway — the same trade
    /// §7.1.6b′ made on [`Self::DescFocusCardHeight`] rather than growing a
    /// second UI surface to explain the first.
    DescLineWrappingOff,
    // ── multiwindow slice C ───────────────────────────────────────────────
    //
    // One contiguous block at the end, per this table's standing rule.
    /// The Shortcuts row that opens a second window.
    ///
    /// **Its own words and not [`Self::RailNewTab`]'s**, which is the opposite
    /// of the ruling one screen up about `New tab` and `Settings`: those two are
    /// the same verb the rail and the gear already name, and this is a different
    /// verb that happens to start with the same word. A row reading `New tab`
    /// for a chord that opens a window would be the page lying about what the
    /// key does.
    ShortcutNewWindow,

    // ── standing somewhere else (user ruling, 2026-08-19) ──────────────────
    //
    // One contiguous block at the end, per this table's standing rule. The
    // three gate entries belong to `crate::restore` and the two graph entries
    // to `crate::git_graph`; they are together here because they are one
    // ruling, and a reader who changes the word for one of them has to see the
    // rest.
    /// The gate over a checkout that leaves `HEAD` on no branch. It names the
    /// **state you come out in**, which is the thing the row you pressed does
    /// not show — nothing is lost, and the title does not pretend otherwise.
    GateTitleGitDetach,
    /// And over any checkout at all while the working tree has changes, which
    /// is the more serious half whenever both are true.
    GateTitleGitDirtyCheckout,
    /// The word on the button that goes through with either — the row's own
    /// verb, on [`Self::GateDelete`]'s rule.
    GateCheckout,
    /// What the door out of a detached `HEAD` says when the pointer rests on
    /// it.
    GraphToolLeaveDetachedTip,
    /// And what the door itself says, before the branch's own name. **A
    /// destination and not a verb**: `Checkout` is the word the row menu uses
    /// for going anywhere, and this button is for the one place a reader in
    /// this state is trying to get to.
    GraphLeaveDetached,

    // ── focus mode (§7.1.6b′, slice F1, 2026-08-19) ────────────────────────
    //
    // One contiguous block at the end, per this table's standing rule. **Three
    // entries, and only three**: the mode's surfaces are the `Appearance` row,
    // the column's own heading and the `Exit` button on it, and the first two
    // share one string because they name one bit — the precedent is `RailNewTab`,
    // which titles both the rail's `+` and the `new-tab` binding. It was five
    // entries for one day; the two that named the pane menu's row left with that
    // door on 2026-08-19, because a string table that still holds the words of a
    // withdrawn surface is how a withdrawn surface comes back by accident.
    /// `Appearance ▸ Focus mode` — the row, and the name of the thing itself.
    RowFocusMode,
    /// Its sentence, **without the chord**. Says what the column *is*; the
    /// chord that is the other way in — and, since 2026-08-20, the only other
    /// way out (the 08-19 ruling withdrew the pane-header double-click and the
    /// pane menu's row; the 08-20 one withdrew the `Exit` button, its heading
    /// row and the `Esc` rung) — is added by [`focus_mode_row_in`] out of the
    /// shortcut table, because a chord spelled here by hand is wrong on macOS
    /// and wrong after a rebind (0.4.4 ticket 06, owner ruling 2026-09-22).
    DescFocusMode,
    // `FocusExit` — the word on a button at the head of the card column — left
    // this table with the button on 2026-08-20, for the same reason the pane
    // menu's two rows left it on 08-19: a string table that still holds the words
    // of a withdrawn surface is how a withdrawn surface comes back by accident.
    // **Two entries for a four-item picker**, and the arithmetic is
    // `BlockMaxHeight`'s: the row's name and its sentence are words, `Off` is a
    // word this table already holds ([`Self::OptionOff`]), and `2:1` / `3:1` /
    // `4.5:1` are quantities, which this table's own header excludes. A ratio
    // written in Chinese would be the same three characters it is in English.
    /// `Appearance ▸ Advanced ▸ Minimum contrast` — the row.
    RowMinimumContrast,
    /// Its sentence. Names what moves (the ink), what does not (the paper), and
    /// the fact a reader has to know before they turn it on — that this is the
    /// one row in the dialog that overrides a colour a program asked for.
    DescMinimumContrast,
    /// `Appearance ▸ Advanced ▸ Web pages`, which colour scheme a web pane asks its page for
    /// (0.4.4 ticket 09).
    RowWebPages,
    /// Its sentence.
    DescWebPages,
    /// The row's first answer, the shipped one (`Theme`): the
    /// page asks Folio's own light or dark. `Light` and `Dark` are the theme row's own two words.
    OptionFollowTheme,

    // ── desktop notifications (§7.6, Windows landing slice 3, 2026-08-20) ──
    //
    // One contiguous block at the end, per this table's standing rule. **Two
    // entries**, the row and its sentence, because the notification's own words
    // are never this table's: a title is the tab's name and a body is what the
    // program printed, and a string table with a spare notification sentence in
    // it is a table waiting for someone to use it as a default.
    /// `Terminal ▸ Notifications` — the row.
    RowNotifications,
    /// Its sentence. Says the two things a reader cannot infer from the word:
    /// **a program has to ask** (this is not a bell, and not every shell speaks
    /// the sequence), and **nothing arrives while you are looking at the pane** —
    /// which is the answer to "will this interrupt me while I work".
    DescNotifications,

    // ── the turn-end lane (`attention` plan §11.7, ruled 2026-08-25) ───────
    //
    // One contiguous block at the end, per this table's standing rule. **Four
    // entries**: the row, its sentence, and the two words a turn-end
    // interruption wears when the program that reported it wrote none of its
    // own. The last two are the exception the block above declared it would not
    // make, and the difference is the one that licenses it: an `OSC 9` toast
    // carries text the *program* wrote, so a default sentence there would be a
    // table waiting to be used as one — whereas a hook `Stop` and a bare bell
    // carry no words at all, and something has to be said. What is said is a
    // statement of the fact and nothing else.
    /// `Terminal ▸ Turn finished` — the row.
    RowTurnEndNotifications,
    /// Its sentence. Says the two things the word does not: **what reaches the
    /// desktop** (a taskbar flash, or a toast when the window is not on any
    /// screen), and **what does not change** — the marks inside the window,
    /// which are not this row's to switch off.
    DescTurnEndNotifications,
    /// `Agents ▸ Resume agents after restart` — the row (0.4.9 plan row 195).
    RowResumeAgents,
    /// Its sentence: what comes back, and when.
    DescResumeAgents,
    /// The body of a turn-end interruption from a source that wrote no sentence
    /// of its own. States the fact; names nothing to act on.
    ToastTurnFinished,
    /// The body of a queued request's one interruption when no program lent it
    /// words. The queue's own claim, said in the voice the dot says it in.
    ToastWaitingForYou,
    /// The heading of the card raised in this window when the desktop refused a
    /// notification (user ruling 2026-08-25). A refusal that only reached
    /// `stderr` is a refusal nobody sees, and the one thing worse than not being
    /// notified is not being notified silently.
    NotifyRefusedTitle,
    /// Its sentence — what was lost and what was not. The platform's own words
    /// are appended after it, because the reason is the platform's to give and
    /// this table must not paraphrase an error it has not seen.
    NotifyRefusedBody,

    // ── the PowerShell integration notice (§7.1.6j, ruled 2026-08-21) ──────
    //
    // One contiguous block at the end, per this table's standing rule. **Four
    // entries and not five**: the strip's second state offers `Restart shell…`,
    // and that verb already has a string — the pane menu's
    // [`Self::TermMenuShellAgain`] — which both surfaces spend on the same
    // function. A second spelling of one verb is two places to translate and one
    // of them eventually different.
    /// The sentence a PowerShell pane wears when its `$PROFILE` does not
    /// dot-source the script: what is missing, and what this terminal uses it
    /// for. `$PROFILE`, `Folio` and `folio.ps1` are names and stay in Latin in
    /// both columns.

    // ── the preview's disk strip (§7.1.3, user ruling 2026-08-29) ──────────
    // The same strip and therefore the same block shape. **Four entries**: two
    // sentences and two verbs, and no fifth for the deleted file's answer —
    // there is nothing to decide about a file somebody else removed, so that
    // state offers the `×` alone.
    /// The sentence a document wears when the file under it was rewritten by
    /// something outside this window **while it held unsaved edits**. States the
    /// fact and nothing else: the two verbs beside it are what says what can be
    /// done about it.
    PreviewDiskChanged,
    /// The verb that throws this window's edits away and takes the file. It says
    /// what arrives rather than what goes, because the file is the thing the
    /// reader is choosing.
    PreviewDiskKeep,
    /// The verb that keeps the edits and takes the strip down. Not "cancel" and
    /// not "ignore": it names what survives.
    PreviewDiskReload,
    /// The sentence for a file that is not there any more. **The second half is
    /// the point**: a reader who is told only that a file was deleted will
    /// assume the window is about to empty itself.
    PreviewDiskDeleted,

    // ── its settings row (Terminal page) ───────────────────────────────────
    /// `Terminal ▸ Shell integration for PowerShell`.
    RowShellIntegration,
    /// What the process-scoped integration supplies to new panes.
    DescShellIntegration,
    RowPowerShellProfileLine,
    DescPowerShellProfileLine,
    RemovePowerShellProfileLine,
    /// The removal row for the PSReadLine copy an earlier Folio wrote into Documents
    /// (T-INTEGRATION-INJECT-2-BUILD, owner ruling Q4), shown only while there is one.
    RowLegacyPsReadLine,
    DescLegacyPsReadLine,
    RemoveLegacyPsReadLine,
    /// What its press says when the copy went.
    LegacyPsReadLineRemovedToast,
    ShellProfileAddedToast,

    // ── Claude Code's hooks (attention plan §3.3, Terminal page) ────────────
    /// `Terminal ▸ Claude Code hooks` — the row that lets an agent say it is waiting.
    RowClaudeHooks,
    /// Its sentence. Says the two things the row's three words cannot: what is written, and into
    /// whose file — a terminal editing another program's configuration is worth saying out loud.
    DescClaudeHooks,
    /// The card raised when the block lands.
    ClaudeHooksAddedToast,
    /// And when it is taken back out.
    ClaudeHooksRemovedToast,
    /// The refusal, with the reason appended by the caller.
    ///
    /// One string and not four, because the four reasons are all "the file could not be written"
    /// wearing different hats and a reader takes the same action for every one of them.
    AgentHooksExeUnknown,
    AgentHooksExeUnstable,
    AgentHooksPathPlaceholder,
    AgentHooksTranslocated,
    AgentHooksOwnerUnknown,
    AgentHooksSchemaUnknown,
    AgentHooksRecordFailed,
    AgentHooksRootUnstable,
    AgentHooksTakeOver,
    AgentHooksLeftOther,
    AgentConfigLink,
    AgentConfigHardLink,
    AgentConfigReadOnly,
    AgentConfigChanged,
    ClaudeHooksFailedToast,
    // ── the focus card's height (§7.1.6b′, user ruling 2026-08-21) ──────────
    //
    // One contiguous block at the end, per this table's standing rule. **Two
    // entries**, the row and its sentence, because the three items are
    // quantities — `160 px` / `240 px` / `320 px` — and this table's own header
    // excludes those: a pixel count written in Chinese is the same three
    // characters it is in English. The same arithmetic `Scrollback` came in on.
    /// `Appearance ▸ Focus card height` — the row.
    RowFocusCardHeight,
    /// Its sentence. Says the one thing a picker of pixels cannot: that what a
    /// reader is choosing is **rows**, and how many each rung buys. It names no
    /// program — the case that produced the ruling was an agent whose status bar
    /// filled the card, and a settings row that named somebody's tool would be a
    /// row that goes stale the day they change tools.
    DescFocusCardHeight,

    // ── the Cards column's first-arrival hint (§7.21, user ruling 2026-08-27) ──
    //
    // One contiguous block at the end, per this table's standing rule. **One
    // entry**, and the count is the ruling: the bubble beside this sentence
    // carries an `Alt` cap and a wheel, so the chord is already on the glass as
    // a picture, and writing "Alt + wheel" into the words as well would be the
    // card saying the same thing twice. `keyhint` has laid a row out this way
    // since it was written — the key on the left, what it does on the right,
    // and the key's name never repeated in the name of the verb.
    /// **What `Alt` and the wheel do, and nothing else** — the whole of the
    /// bubble's words.
    ///
    /// A verb phrase and not a sentence, because it is the right-hand half of a
    /// row whose left-hand half is the chord: read across, the card says
    /// "`Alt` + wheel — scroll a card", and read on its own the phrase would be
    /// missing its subject in exactly the way a `keyhint` line's name is.
    CardGestureHint,

    // ── the page's hand-off arrow (§7.1.5g, user ruling 2026-08-20) ─────────
    //
    // One contiguous block at the end, per this table's standing rule. **One
    // entry**: the tip on the `↗` a preview head wears while it is showing a
    // page. It says what pressing it does and names no program — which browser a
    // machine keeps is the machine's business, and a tip that said `Chrome` would
    // be this window guessing.
    /// `.pv-tool.pv-browser`'s tip.
    PreviewOpenInBrowser,

    // ── the web seat's own chrome (§7.7, W2 slice ④, 2026-08-22) ────────────
    //
    // One contiguous block at the end, per this table's standing rule. Fifteen
    // entries and no more: the three navigation buttons and the stop they turn
    // into, the four rows this slice puts in the shortcut table, and the five
    // failure cards' sentences and their verbs, where a card has one (an
    // address that does not open has none since 2026-10-09). Everything else the seat says is
    // either a value (a host name, a scheme, an error string — see
    // `web_fail_blocked_scheme` below) or a word this table already owns
    // (`HyperlinkBlockedSuffix` is the foot's `· blocked`, and it is the same
    // ruling's same word).
    /// The `Address` row of the shortcut table, and the name of the verb
    /// `Ctrl+L` runs. Not `Address bar`: there is no bar — the page's title *is*
    /// the field, and the row names what the caret lands in.
    ShortcutWebAddress,
    /// The `Developer tools` row, and the tip on the head's `</>`. One entry for
    /// both on `RowFocusMode`'s precedent: the chord and the button turn the
    /// same verb, so they are one name.
    ShortcutWebDevTools,
    /// The `Close search` row — bare `Escape`, in force only while the capsule
    /// is up. See `shortcuts::BINDINGS` for why a page makes this a row of the
    /// table rather than a rung the ladder can keep to itself.
    ShortcutCloseSearch,
    /// The tag the shortcut editor prints under a row that is only in force
    /// while a page holds the keyboard.
    ShortcutScopeWebPage,
    /// The tag for a row in force on either of the search capsule's two hosts.
    ShortcutScopeSearchHost,
    /// `text-larger`'s row (ticket 37): one rung up the pane's text-size ladder.
    ShortcutTextLarger,
    /// `text-smaller`'s row (ticket 37).
    ShortcutTextSmaller,
    /// `text-actual-size`'s row (ticket 37) — and the pane head's indicator's tip, which is the
    /// same verb.
    ShortcutTextActualSize,
    /// The tag for a row in force while a terminal holds the keyboard, on either screen
    /// (ticket 37).
    ShortcutScopeTerminal,
    /// `.pv-nav.pv-back`'s tip.
    PreviewWebBack,
    /// `.pv-nav.pv-fwd`'s tip.
    PreviewWebForward,
    /// `.pv-nav.pv-reload`'s tip while nothing is in flight — and the single
    /// verb on the two failure cards that offer one (§7.7 ④). One entry, because
    /// the button and the card's button are the same word for the same call.
    PreviewWebReload,
    /// The same button's tip while a navigation is in flight, when it is a stop.
    PreviewWebStop,
    /// The `Runtime missing` card's sentence.
    WebFailRuntimeSay,
    /// Its one verb.
    WebFailRuntimeVerb,
    /// **The sixth card's sentence** (user ruling 2026-08-25) — the runtime is
    /// installed and the engine still did not come up. States the failure and
    /// stops: what call failed and with what code is the line underneath, which
    /// is a fact and not a sentence.
    WebFailEngineSay,
    /// Its one verb. `Retry` and not `Reload`: nothing was loaded, so there is
    /// nothing to load again — what is being asked for again is the engine.
    WebFailEngineVerb,
    /// **The card that says a local file was not opened** (R2-16). The engine
    /// on this machine will not take the handlers that decide what a document
    /// may load, so a file off somebody's own disk is not put on a page that
    /// cannot be held to them. The line under it names the handlers; the verb is
    /// the runtime card's, because a newer runtime is the one thing that changes
    /// the answer.
    WebFailGuardsSay,
    /// **The line the foot flashes when a page's dialog was turned away**
    /// (R1-21). One of the three things that share the band's one clock, beside
    /// the zoom's percentage and `Opened`.
    WebDialogDismissed,
    /// The `Process stopped` card's sentence. Names the render process, because
    /// that is the fact a reader can act on: the window did not die, one page's
    /// renderer did.
    WebFailCrashSay,
    /// **The headline of a card for an address that does not open** — one that did not load
    /// and one that was refused alike (owner's ruling 2026-10-09). The address and why are the
    /// two lines under it.
    WebFailCannotOpen,
    /// The refused address's fact line when the scheme is not why it was refused, or there is
    /// no scheme to name. The spelling that *does* name one is `web_fail_blocked_scheme` below.
    WebFailBlockedSay,
    /// What a page's address field says when the path typed into it names no
    /// file on this machine (M-SWEEP-048) — said in the field, at its end, in
    /// the field's refused ink.
    WebAddressNoSuchFile,
    /// The blocked card's fact when the text is not an address at all (F-SWEEP-2-048).
    WebFailAddressInvalidSay,
    /// The `Download refused` card's two sentences. The second is the fact, not
    /// prose: it says which property of the request cannot cross a plain link,
    /// which is the difference between this card and one that could offer a
    /// retry.
    WebFailDownloadSay,
    /// Its one verb when there is nothing to replay. The download is gone; the
    /// page that asked for it is not, and handing *that* over is the one action
    /// that still gets the file.
    WebFailDownloadVerb,
    /// Its verb when the download's own address is a plain link somebody else
    /// could ask for. **This press is what a cancelled download now waits
    /// for** (R1-16): the address used to leave the window on its own, with
    /// nobody having asked, at a moment the page chose.
    WebFailDownloadOpenVerb,
    /// `General ▸ Search engine` — the row.
    RowSearchEngine,
    /// Its sentence. Says the one thing the three names cannot: **when** this
    /// row is consulted at all.
    DescSearchEngine,
    /// `General ▸ Opening Folio again` — the row (§7.59, user ruling 2026-09-11).
    RowLaunchOpens,
    /// Its sentence. Names the launches this row answers for and the two it does
    /// not, because the second half is the part a reader cannot see for
    /// themselves: Explorer's entry and `folio-here.cmd` open a tab whatever
    /// this says.
    DescLaunchOpens,
    /// Its first item — and the shipped answer.
    OptionLaunchNewWindow,
    /// Its second item.
    OptionLaunchTabInLastWindow,
    /// `General ▸ Keep running when closed` — the row (0.4.10 plan row 87, part 87d): the switch
    /// over what closing the run's last ordinary window does (`close_keeps_running`).
    RowCloseKeepsRunning,
    /// Its sentence, one per platform: where the run goes when its last window is closed.
    DescCloseKeepsRunning,
    /// **The one notification the first put-away raises** (ruling R12): its title. Windows 11
    /// parks a new notification-area icon out of sight, so the first close would look like a quit.
    ToastStillRunningTitle,
    /// Its body: where the window comes back from.
    ToastStillRunningBody,
    /// **The glance card over a name that opens as a page** (user ruling
    /// 2026-08-23; `docs/DESIGN.md` §7.10 ⑥). The card cannot draw a page, so it
    /// says what the row does instead of what the card cannot do.
    PeekOpensAsPage,
    /// **`Quit` — the shortcut row's own name** (multiwindow slice E2).
    ///
    /// Not `Close window`: that row already exists three lines up in this table
    /// and means the other thing. This one takes the whole application with it.
    ShortcutQuit,
    /// The summary card's question (§2.9).
    ///
    /// It names the moment — *before quitting* — because that is the whole of
    /// what separates this card from the shut gate a reader has met before: the
    /// gate stands in front of one window and this one stands in front of the
    /// process.
    QuitTitle,
    /// The word on the button that writes everything back before leaving.
    QuitSave,
    /// **The running-work card's question** (0.4.10 plan row 87, part 87e; the coordinator's item
    /// 16 of 2026-11-14): nothing is unsaved, and an agent is working or a command is running.
    QuitRunningTitle,
    /// The same card's question when the quit is an update's Restart (R4 of 2026-11-19).
    QuitRestartTitle,
    /// The running-work card's affirmative: leave, ending what runs.
    QuitRunningQuit,
    /// The same, on an update's Restart (R4).
    QuitRunningRestart,
    /// **The running-work line, by count** ([`quit_running_work_in`]; R6): one agent working.
    QuitRunningAgent,
    /// `{agents}` agents working.
    QuitRunningAgents,
    /// One command running.
    QuitRunningCommand,
    /// `{commands}` commands running.
    QuitRunningCommands,
    /// One agent working and one command running.
    QuitRunningAgentCommand,
    /// One agent working and `{commands}` commands running.
    QuitRunningAgentCommands,
    /// `{agents}` agents working and one command running.
    QuitRunningAgentsCommand,
    /// `{agents}` agents working and `{commands}` commands running.
    QuitRunningAgentsCommands,
    /// **The card a quit that could not write `session.json` raises** (slice E2
    /// phase ③).
    ///
    /// Two facts and no advice: the file did not go down, and nothing was closed.
    /// The second half is the one a reader cannot see — the windows are still
    /// there, so the only way to know the quit did not silently half-happen is to
    /// be told.
    QuitSessionNotWritten,
    /// **The card a quit raises when it could not keep a change to a configuration file**
    /// (T-QUIT-DOCUMENTS; design note 2026-10-11, revision (d)2): `{files}` is the files,
    /// filled by [`quit_documents_not_saved_in`]. A plain statement; its one choice is
    /// [`Self::QuitLeaveWithoutChange`].
    QuitDocumentsNotSaved,
    /// **The card a quit answered `Save` raises when it stopped waiting for saves still on
    /// their way to the disk** (S-6c, T-QUIT-AND-STOP-SAVES): `{names}` is the files, filled
    /// by [`quit_save_on_its_way_in`]. The quit did not leave; the saves may yet land.
    QuitSaveOnItsWay,
    /// The cancelled quit's one choice: leave, without the changes the card names.
    QuitLeaveWithoutChange,
    /// **What the system's own message box says when a stop could keep a change to one
    /// configuration file nowhere** (revision (d)3), `{file}` filled by [`stopped_changes_lost_in`].
    StoppedChangeLost,
    /// The same, for several files, `{files}` filled by [`stopped_changes_lost_in`].
    StoppedChangesLost,
    /// Between two of the names in a list that ends in [`Self::ListLast`] or
    /// [`Self::ListMore`].
    ListSeparator,
    /// A list's last name after the others: `{names}`, then `{last}`.
    ListLast,
    /// A list cut at its bound: `{names}` shown, then how many more, `{count}`.
    ListMore,
    /// **One file's line on the storage pass's card** (T-STORE-NOTICE; design note
    /// 2026-10-11 §3.6, (b)11): `{file}`, then its clauses, filled by
    /// [`merge_notice_in`].
    MergeFileLine,
    /// The clause naming the values a file's merge took from the file over Folio's:
    /// `{names}`, at most [`NAMES_ON_A_CARD`] of them.
    MergeFromDisk,
    /// The clause naming the values the file gave that were not put in force:
    /// `{names}`, at most [`NAMES_ON_A_CARD`] of them.
    MergeNotApplied,
    /// Between a file's two clauses.
    MergeClauseSeparator,
    /// **The line the system's shutdown screen shows for a Folio window while its work is being
    /// written** (B-ENDSESSION; T-ENDSESSION-SAVES: the preview edits and the owed documents go
    /// ahead of the layout): `ShutdownBlockReasonCreate`'s reason, up for at most the session
    /// write's budget and the copies of what did not land. A state, so a few words.
    ShutdownSavingWork,

    // ── the preview pane's lock (§7.7 ⑧, Claude 定 2026-08-23) ─────────────
    //
    // One contiguous block at the end, per this table's standing rule. **Two
    // entries, and the reason there are any is the naming ticket W1 filed**:
    // this control drew a pin and answered to the word `pin`, and so do two
    // other controls in this window that mean the opposite kind of thing —
    // a tab's pin and a switcher row's both say "this one stays in the list".
    // It is a padlock now, and a padlock in a preview head is the one mark
    // there this product has not taught elsewhere, so it says what it does.
    //
    // TWO STRINGS AND NOT ONE, on `PreviewWebReload`/`PreviewWebStop`'s own
    // precedent: the button changes, so the tip changes with it. A single tip
    // reading `Lock` over an engaged lock would be the head describing what it
    // was a press ago.
    //
    // THEY SAY WHAT HAPPENS AND STOP, per the copy ruling of 2026-08-17 — what
    // the press does and what follows from it, no first person and no advice.
    // Neither says "file" or "page": a preview seat holds either, and a tip
    // that named one would be wrong on the other half of the seats.
    /// The tip while the pane is unlocked — the action.
    PreviewLock,
    /// The tip while the pane is locked — the state, and the way out of it.
    PreviewUnlock,
    // ── multiwindow slice F1c ─────────────────────────────────────────────
    //
    // One contiguous block at the end, per this table's standing rule.
    /// **The pane menu's sixth verb**: this pane leaves for a window of its own.
    ///
    /// Its neighbour one row up says `new tab`, and the only word that differs
    /// is the container — which is the whole of the difference between the two
    /// verbs, so it is the only word that may differ.
    PaneMenuMoveToNewWindow,
    /// The card when the tab or the window stopped being open between the press
    /// and the move. A timing the platform is entitled to, said plainly.
    MoveRefusedGone,
    /// The card when the tab is already standing in the window it was asked
    /// into.
    MoveRefusedAlreadyThere,
    /// **The second half of a refusal that came after a pane was promoted**
    /// (§2.10, F1c).
    ///
    /// `Move pane to new window` is two steps — the pane becomes a tab, and the
    /// tab moves — and only the second can be refused. When it is, the first has
    /// already happened, and a card reporting only the refusal would leave the
    /// reader to discover the tab for themselves.
    MoveRefusedPaneIsNowATab,

    // ── the window's own address door (§7.7 ⑨, Claude 定 2026-08-24) ────────
    //
    // One contiguous block at the end, per this table's standing rule. One
    // entry.
    /// **The `Open address` row of the shortcut table** — `Ctrl+Shift+L`.
    ///
    /// Not `Address`, which is the row two lines above it in the editor and
    /// means the other thing: that one puts the caret in a field that is already
    /// on the glass, and this one is answerable for there being a field at all.
    /// The verb is the difference, so the verb is the word that separates them.
    ShortcutWindowAddress,
    // ── single-pane zoom (§7.1.6l, Claude 定 2026-08-24) ────────────────────
    //
    // One contiguous block at the end, per this table's standing rule. Two
    // entries, and two rather than one for `PreviewLock`/`PreviewUnlock`'s
    // reason: the row is a toggle, so it says one thing over a tiled pane and
    // another over the one on the stage, and a single string would be the menu
    // describing what the pane was a press ago.
    /// **The pane menu's zoom row while this tab is tiled** — the action.
    PaneMenuZoom,
    /// **The same row while this pane is the stage** — the state's way out.
    ///
    /// `Restore` and not `Unzoom`: the word names what comes back, which is the
    /// other panes, and it is the word this operating system has used for the
    /// window button that undoes a maximize for thirty years.
    PaneMenuRestore,

    // ── the hint a held modifier raises (§7.1.5e′, Claude 定 2026-08-25) ─────
    //
    // One contiguous block at the end, per this table's standing rule. Two
    // entries: a row and its sentence. The card's own body carries no words of
    // its own at all — every line of it is a verb's name out of the shortcut
    // table, which is the whole of「不新造文案」.
    /// **`General ▸ Shortcut hints`** — the row.
    ///
    /// It names what appears rather than what raises it. `Hold Ctrl to see
    /// shortcuts` would be a title that teaches the gesture and then has nothing
    /// left to say in the line under it, and a title that is an instruction reads
    /// as a step in a wizard rather than as a thing that is either on or off.
    RowKeyHints,
    /// Its sentence — the gesture, because the title deliberately does not carry
    /// it, and the one fact a reader needs before deciding: **it never takes a
    /// key**.
    DescKeyHints,
    /// **`General ▸ Option key sends Alt`** — the row, on macOS only (M1-7,
    /// macOS plan §8 Q9).
    ///
    /// Named for what turning it **on** does, which is this page's rule for a
    /// switch, and named with the platform's own two words: the key is printed
    /// `option` and what a terminal calls the modifier is `Alt`. A title reading
    /// `Option types text` would name the state the row is in when it is off,
    /// which is the one thing a switch's label must never do.
    RowOptionSendsAlt,
    /// Its sentence: what the key does in each of the row's two states.
    ///
    /// **Two states and no example** (owner ruling 2026-09-13). The sentence
    /// this row carried until then spelled a keypress and the character it
    /// produces, on the argument that a reader arrives here from a press that
    /// went wrong; what the owner read instead was a line of glyphs that says
    /// nothing to a reader who has not already worked out which side is which.
    /// So the sentence says what each side *is* — the characters macOS gives
    /// the key, or the modifier a terminal program reads — and leaves the
    /// keycaps to the keyboard.
    DescOptionSendsAlt,
    // ── the tree row's menu, completed (user ruling 2026-08-25) ────────────
    //
    // One contiguous block at the end, per this table's standing rule. Four
    // entries, and **`Reveal in Explorer` is not among them**: that verb already
    // has a string in this table ([`Text::MenuRevealInExplorer`], written for the
    // Git row's menu) and it means exactly the same thing on a tree row. One
    // verb printed on three menus is one verb — the rule
    // `Runtime::reveal_in_explorer` already states about the three feet, said
    // about their words.
    /// **`Open with default app`** — the file menu's second door out.
    ///
    /// Names the *handler* and not the program, because which program that is
    /// belongs to the machine and changes with the file: a row that promised
    /// `Open in Notepad` would be this window guessing at a registry it does not
    /// own. `default app` is Windows' own phrase for the same association.
    FileMenuOpenWith,
    /// **A folded folder row's first verb.**
    ///
    /// Two strings and not one, on `PaneMenuZoom`/`PaneMenuRestore`'s precedent:
    /// the row is a toggle, so it says one thing over a shut folder and another
    /// over an open one, and a single string would be the menu describing what
    /// the row was a press ago.
    FolderMenuExpand,
    /// **An unfolded folder row's first verb** — the state's way out.
    FolderMenuCollapse,
    /// **`New terminal here`** — a folder row's own shell.
    ///
    /// The pane menu's `New terminal in folder…` without its ellipsis, and the
    /// ellipsis is the whole of the difference: that row asks you which folder
    /// before anything happens, and this one already knows — you right-clicked
    /// it. Keeping the three dots here would be a promise of a chooser that
    /// never comes.
    FolderMenuNewTerminal,

    // ── the file menu's rename row (B5, user ruling 2026-08-25) ────────────
    //
    // One contiguous block at the end, per this table's standing rule. **One
    // entry, and only one**: the two faces that offer it — a file row and a
    // folder row — say the same word, because what the row does is the same on
    // both and a menu that said `Rename file` over one and `Rename folder` over
    // the other would be naming the subject the row above it already named. The
    // breadcrumb's tail has no string of its own either: it is a double click on
    // a name, and a gesture is not a word.
    /// **`Rename`** — a tree row's name, changed where it stands.
    FileMenuRename,

    // ── the files column's second batch (0.3) ─────────────────────────────
    //
    // Three rows, and the same rule the block above them keeps: one entry per
    // verb, however many faces offer it. `Delete` is on a file row and a folder
    // row and says one word on both, because moving a row to the Recycle Bin is
    // the same act whichever kind of row it is.
    /// **`New file…`** — an empty file made in the folder that was right-clicked.
    ///
    /// The three dots are the promise of a field: the row asks for a name where
    /// the row will be, which is the same convention `New terminal in folder…`
    /// spends its ellipsis on one menu over. `New terminal here` has none
    /// because it already knows everything it needs.
    FolderMenuNewFile,
    /// **`New folder…`** — the same row with the other kind.
    FolderMenuNewFolder,
    /// **`Delete`** — the row goes to the Recycle Bin.
    ///
    /// The bare verb and not `Move to Recycle Bin`: what the reader is asking
    /// for is that this row stop being there, and the bin is *where it goes*
    /// rather than what they meant. Explorer's own row says the same one word
    /// for the same reason.
    FileMenuDelete,
    /// **`Discard all`** — the exit card's destructive answer (B1, user ruling
    /// 2026-08-25).
    ///
    /// A second entry beside [`Self::GateDiscard`] and not a replacement for it:
    /// the other gates ask about **one** thing — a branch, a tag, a pane's
    /// transcript — and `Discard all` over a single subject would be a plural
    /// with nothing to be plural about.
    GateDiscardAll,
    /// **`Move to window`** — the pane menu's third exit (B9, user ruling
    /// 2026-08-25).
    ///
    /// No ellipsis and no plural: the row opens a list rather than a chooser,
    /// and the list is what says which windows there are.
    PaneMenuMoveToWindow,

    // ── the Agents page (user ruling 2026-08-25) ───────────────────────────
    //
    // One contiguous block at the end, per this table's standing rule. **Fourteen
    // entries**: the page's own two words — the heading and the word in the rail,
    // which are two literals rather than one transformed, per this file's own
    // ruling on case — the codex installer's row, its sentence and its three
    // cards, and the copilot installer's row, its **three** sentences and its
    // three cards. Three, because that row's line is the one on this page that
    // changes with the machine: a copilot too old to mean what the hook would be
    // read as, and a copilot whose owner has switched every hook file off, are
    // two different things to have to fix and neither is what the plain sentence
    // describes.
    /// `AGENTS` — the page's heading.
    CategoryAgents,
    /// `Agents` — the word in the rail.
    NavAgents,
    /// `Agents ▸ Codex hooks` — the row (its entry is a hook from codex 0.148, the
    /// `notify` line below; 0.4.10 plan row 69c).
    RowCodexHooks,
    /// Its sentence. Two facts and a boundary, on `DescClaudeHooks`'s shape: what
    /// is written and where, and then **which** of the two things an agent can
    /// say this one carries. The third clause earns its place — the row beside it
    /// arranges for a pane to say *it is waiting for you*, and a reader who
    /// assumed this did the same would install it, watch an approval box sit
    /// there with nothing on the tab, and conclude the switch was broken.
    DescCodexHooks,
    /// The `notify` line written, on a codex below 0.148.
    CodexNotifyAddedToast,
    /// Folio's entry taken out — the hook, an earlier Folio's `notify` line, or both.
    CodexEntryRemovedToast,
    /// The refusal's own half of the sentence; the reason follows it, in the
    /// installer's words.
    CodexNotifyFailedToast,
    /// `Agents ▸ Copilot CLI hooks` — the row.
    RowCopilotHooks,
    /// Its sentence on a machine that can carry the signal, or on one that has
    /// not been asked yet. `DescClaudeHooks`'s two facts and no third, because
    /// what this row installs reaches the same lane that one does.
    DescCopilotHooks,
    /// Its sentence on a copilot older than `1.0.26`. Says what the machine is
    /// rather than what the switch would do, because on such a machine the
    /// switch does not do it: before that version the permission-prompt
    /// notification fired for tool calls nobody was ever asked about.
    DescCopilotHooksTooOld,
    /// Its sentence on a machine whose own settings switch every hook file off.
    /// The one failure that looks exactly like never having installed, so the
    /// row says it rather than leaving somebody to watch nothing happen.
    DescCopilotHooksDisabled,
    CopilotHooksAddedToast,
    CopilotHooksRemovedToast,
    /// See [`Self::CodexNotifyFailedToast`].
    CopilotHooksFailedToast,

    // ── the shortcut recorder's own words (user ruling 2026-08-26) ─────────
    //
    // One contiguous block at the end, per this table's standing rule. **Three
    // entries**, all of them strings that were already on the glass as English
    // literals in `settings.rs`: the recorder writes sentences a reader has to
    // *act* on, and a sentence that stayed in one language while the row above
    // it turned over was the one place the Shortcuts page said something the
    // rest of the dialog did not. The conflict's own offer is **not** here — it
    // carries the name of a row, so it lives with the value-carrying family
    // below (`shortcut_take_it_from`).
    /// **What the recorder's own line says while it is waiting** — its three
    /// verbs, joined by the product's separator.
    ShortcutRecordPrompt,
    /// **A press this grammar has no name for.** Says the *file* cannot hold it
    /// and not that the key is invalid: the key is real and the user just
    /// pressed it, and a refusal that called it wrong would be arguing with
    /// their keyboard.
    ShortcutRecordUnusable,
    /// **The Shortcuts page's foot note** (user ruling 2026-08-26).
    ///
    /// Written after two measurements on the real machine (2026-08-19 and
    /// 2026-08-25) in which `Ctrl+Shift+Enter` was pressed and **no key event
    /// reached the process at all** — the chord is taken above this window, so
    /// the recorder has nothing to refuse and nothing to show. A recorder that
    /// stayed silent about that teaches a reader that their keyboard is broken
    /// or that this page is; the note says which of the two it is, in the one
    /// place that is on the glass whether a row is listening or not.
    ///
    /// **On the page's foot and not inside the recording box**, because it is
    /// true of the page and not of a row: the box's own line is the recorder's,
    /// it is one line, and it is already spoken for by the refusal a press
    /// earns.
    ShortcutUndelivered,
    // ── where Ctrl would send a printed path (gesture audit 2026-08-26, 丙3) ──
    //
    // One contiguous block at the end, per this table's standing rule. **Two
    // entries**, because `Ctrl` has two answers for a local reference and they
    // are different verbs: a file goes to whatever program the machine opens
    // that kind with, a folder is shown in Explorer. One string for both would
    // have to say the true half and the untrue half at once.
    //
    // Both open with the ` · ` the blocked verdict opens with, because both are
    // a second clause on a line whose first clause is the address itself.
    /// Appended to the hover status line over a printed **file** path.
    HyperlinkControlOpensExternally,
    /// Appended to the hover status line over a printed **folder** path.
    HyperlinkControlReveals,
    // ── copy on select (gesture audit 2026-08-26, 丙4) ──
    //
    // One contiguous block at the end, per this table's standing rule. **Two
    // entries**, the row and its sentence.
    //
    // The sentence carries the one fact a reader cannot infer from the words
    // `Copy on select` — that it is the *letting go* that writes, and that
    // nothing else is shown when it does. That is the whole of what was
    // invisible: the gesture was never hard to perform, only impossible to
    // notice, and a row that only named it would leave the reader to find out
    // by losing something.
    /// `Terminal ▸ Copy on select` — the row.
    RowCopyOnSelect,
    /// Its sentence.
    DescCopyOnSelect,
    /// `Terminal ▸ Ask before pasting several lines`, the one row the owner ruled for the
    /// multi-line paste card (2026-09-22).
    RowMultilinePaste,
    /// Its sentence.
    DescMultilinePaste,

    // ── the multi-line paste card (0.4.4 ticket 02) ──
    //
    // Three strings and no sentence: the owner ruled the card's words (2026-09-22) and 界面字要少
    // (2026-09-20) rules out an explanation.
    /// `N lines → <shell>` — the card's only line. `{lines}` and `{shell}` are filled by
    /// [`paste_card_title`].
    PasteCardTitle,
    /// Today's bytes, one command per line.
    PasteCardRun,
    /// The lines joined, with no Enter.
    PasteCardJoin,

    // ── a tab's own context menu (gesture audit 2026-08-26, 丙２) ──
    //
    // One contiguous block at the end, per this table's standing rule. **Five
    // entries for six rows**, and the two absences are the content:
    //
    // * `Move to window` is the *pane* menu's own string, because the row opens
    //   the same list of the same windows and two literals for one destination
    //   is how two menus come to call a window two things;
    // * the pin row's unpinned face is `Pin`, the word the tab strip's own
    //   control already carries — there is one pin verb in this product
    //   (§7.7 ⑧ gave the preview head's control the word `Lock` precisely so
    //   that there would be), and a second `Pin` here would be that ruling
    //   undone in the table it was won in.
    //
    // Its pinned face is *not* `Unpin`, and that one is not a duplicate but a
    // difference of surface: `Text::Unpin` is a tip and carries its own second
    // clause about where the `×` went (mock-up 4204). A menu is as wide as its
    // widest row, so that sentence in this slot would treble the width of a
    // six-row list on the one row that is a state rather than an errand.
    //
    // The four that name the tab do so because each of their verbs already
    // exists in this window aimed at something else — a file is renamed, a pane
    // is duplicated and moved to a new window, a pane and a window and a search
    // are closed — and a row that said only `Close` in a list reachable from
    // three different surfaces would be the one word in the menu a reader has to
    // guess the object of.
    /// **`Rename tab`** — the same editor a double click on the tab opens.
    TabMenuRename,
    /// **`Unpin`** — the pin row's pinned face.
    TabMenuUnpin,
    /// **`Duplicate tab`** — a tab seeded from this one's own shell.
    TabMenuDuplicate,
    /// **`Move tab to new window`** — the row 丙２ exists for: the menu door
    /// onto the tear-out that had none.
    TabMenuMoveToNewWindow,
    /// **`Close tab`** — the `×`'s verb, spelled.
    TabMenuClose,

    // ── the three the sweep of 2026-08-26 found still in English ───────────
    //
    // The note above says the recorder's three lines "were the last English
    // literals" on the Shortcuts page. They were not: `RECORD_BUTTON_LABEL`,
    // `RECORD_LISTENING_LABEL` and `RESTORE_ALL_LABEL` sat beside them in
    // `settings.rs` and went on drawing English into a Chinese dialog — the
    // page's only three *controls* while every row around them turned over.
    // Found by photographing the page in both languages, which is the one check
    // a `&'static str` constant cannot fail on its own.
    /// **The button that starts listening for a chord.**
    ShortcutRecord,
    /// **What that button says while it is listening** — the verb it is waiting
    /// for, and not a second word for "recording": what the reader has to do
    /// next is press a key.
    ShortcutRecordListening,
    /// **The Shortcuts page's foot verb**, which puts every row back on the
    /// chord it shipped with.
    ///
    /// Its own entry rather than [`Self::ProfilesRestoreAll`]'s, though the two
    /// carry the same English words: one page's defaults are keybindings and the
    /// other's are a profile's fields, and a table that made them one entry
    /// would be a table where translating one page's verb moved the other's.
    ShortcutRestoreAll,

    // ── the two head buttons that had no words (user ruling 2026-08-27) ─────
    //
    // One contiguous block at the end, per this table's standing rule. Two
    // entries, and two rather than three: the head's `Save` is the chord's own
    // verb and takes the chord's own row (`ShortcutSavePreview`), on
    // `ShortcutWebDevTools`' precedent — a button and a key onto one room are
    // one name.
    /// **The `■` a playing video's head wears** (§7.23 ⑩).
    ///
    /// Not `Stop`, bare: the same square is the page's *stop loading* one row
    /// down, and a reader who has met it there is entitled to be told which
    /// stopping this is.
    PreviewStopPlaying,
    /// **The `↗` a head wears** — this pane leaves for a window of its own.
    ///
    /// One entry for both heads that carry one (a preview's `.pv-popout` and a
    /// files column's `.pane-float`), because it is one sentence about one
    /// destination; they already share a drawing for the same reason.
    ///
    /// Its own words rather than the rail's `Open in browser`, which is the
    /// button the report proves needed telling apart: the two arrows stand one
    /// band apart and hand the same document to two different places, and the
    /// user read this one as *「交给系统程序」* — the other one's verb.
    HeadPopOut,

    // ── pictures in a markdown page (§7.1.3k) ──────────────────────────────
    /// Under the alt text where a picture would be, when the file named is not
    /// there or no decoder in this window reads it.
    ///
    /// **Not [`Self::PreviewFailedImageLoad`]**, which is the image *pane*'s
    /// sentence and opens with 「Preview failed」: nothing failed to preview
    /// here — the page around the picture is drawn and readable, and one block
    /// of it is standing on what it says instead of on what it shows.
    MarkdownImageUnreadable,
    /// Under the alt text where a remote picture would be.
    ///
    /// **A statement of what this program is, not an apology** (`README.md`,
    /// `PRIVACY.md`): Folio has no network client of its own, so an `http`
    /// source is not something it declined to fetch — it is something it has no
    /// way to fetch. The address is drawn beside it as a link, because opening
    /// it is a thing the reader may well want and this window knows how.
    MarkdownImageRemote,

    // ── the summoned terminal (§7.54) ────────────────────────────────────
    /// The name of the shortcut row whose chord Windows claims, not this window.
    ShortcutSummonQuake,
    RowQuakeHeight,
    DescQuakeHeight,
    /// The width row (§7.54, user ruling 2026-09-02) and its sentence. It is a
    /// separate pair from the height's rather than one row saying both, because
    /// the dialog's sliders each answer one number and the two axes are two
    /// answers.
    RowQuakeWidth,
    DescQuakeWidth,
    /// The sentence the height row carries **instead of** its description when
    /// the chord could not be claimed — [`Self::DescAcrylicUnavailable`]'s
    /// arrangement, and its reason: there is one muted line under a title, and a
    /// window nobody can call up has exactly one thing worth saying on it.
    ///
    /// It is on the *height* row and not on the switch below it because it is the
    /// first line of the pair a reader's eye lands on, and because what it
    /// reports is true of both.
    DescQuakeHotkeyTaken,
    RowQuakeDismiss,
    DescQuakeDismiss,
    /// The key row and its sentence (§7.54e ⑤). The sentence says where the key is answered from,
    /// because that is the one fact about this row a reader cannot see: the chord is claimed from
    /// Windows, so it works while another program has the keyboard.
    RowQuakeHotkey,
    DescQuakeHotkey,
    /// The profile row and its sentence, and the word its first item wears.
    RowQuakeProfile,
    DescQuakeProfile,
    OptionQuakeProfileDefault,
    /// The startup-command row and its sentence.
    ///
    /// **The sentence is where "this is run" is said**, and it is the only sentence in this dialog
    /// that has to say it. Stated as a fact and not as a warning, on the house rule that a literal
    /// states and does not editorialise.
    RowQuakeCommand,
    DescQuakeCommand,
    /// The gap row and its sentence (§7.54e ⑤) — the constant next29 wired shut, given a number.
    RowQuakeTopGap,
    DescQuakeTopGap,
    /// The restore row, its sentence, and the three rungs (§7.54e ④).
    ///
    /// The third rung's word says **typed**, because that is the whole of what makes it safe to
    /// ship as the default: what comes back is standing at the prompt, unsubmitted.
    RowQuakeRestore,
    DescQuakeRestore,
    OptionQuakeRestoreNothing,
    OptionQuakeRestoreFolders,
    OptionQuakeRestoreFoldersAndCommands,

    // ── the first-run card (§7.56, user ruling 2026-09-06) ─────────────────
    //
    // **Every explanation here is a result, and the address of the reader's own
    // file where there is one.** The card asks the four questions whose answers
    // write something outside `%APPDATA%\Folio`, so what it owes each row is one
    // sentence of what the reader gets and — only where the switch writes a file
    // that belongs to them — one short sentence saying where. Our method, our
    // files, the scope of our registry writes and the environment variables that
    // move these directories are all deliberately absent: see the design's own
    // list of what the rule excludes.
    //
    // **No sentence on this card describes an absence.** A row Folio would have
    // to refuse is not listed at all, because the refusal has an explaining
    // sentence on the Settings page already and that is where a sentence of that
    // shape belongs.
    /// The card's greeting. **The product's own name, not a task name** (v4,
    /// user ruling 2026-09-06): a first impression is met by the thing you
    /// opened, and the Folio mark stands beside this line saying the same.
    FirstRunTitle,
    /// The faintest line on the card, just above the two verbs. It is the
    /// card's only promise and it is a fact: every row here has a row in
    /// Settings. **A statement and not an affordance** — the `Open settings`
    /// link went with v3 (v4 §5), so nothing on this line is pressable.
    ///
    /// **It says what the reader can do, not how the two surfaces line up**
    /// (user ruling 2026-09-07). The English used to read `Every row here is
    /// also a row in Settings.`, which is the same fact told from the card's
    /// side — true, and of no use to somebody deciding whether a switch is
    /// safe to leave off. The Chinese said the useful half from the start and
    /// is untouched.
    FirstRunSettingsLine,
    /// The refusal. **`Not now` / 「暂不」 everywhere in this window** (user
    /// ruling 2026-09-06) — the PSReadLine invitation's own refusal was worded
    /// differently and now is not, because two surfaces that ask a reader to
    /// defer must not spend two words on it.
    FirstRunLater,
    /// The verb that applies every row that is on, and closes.
    FirstRunDone,
    // ── the six row lines ──────────────────────────────────────────────────
    //
    // **One line each, and the line is the result** (v4, user ruling
    // 2026-09-06 —「字太多，不够美观，毕竟这是第一次就会跳出来，是第一印象」).
    // v3 gave every row a bold title and a sentence of explanation under it,
    // which is seven paragraphs of prose in a card the reader meets four
    // seconds into the product. Every one of those explanations is now the
    // row's *tooltip* below: the reader is still owed the address of their own
    // files, and owed is not the same as shown unasked.
    /// The update row.
    FirstRunRowUpdate,
    /// The Explorer row on a Windows that shows a first page of its own, and
    /// has the package beside `folio.exe` to register on it. One switch means
    /// both registrations there, so the line does not say where the entry is.
    FirstRunRowExplorer11,
    /// The same row where the switch can only mean the classic entry — Windows
    /// 10, and a Windows 11 with no `folio.msix` beside `folio.exe`. Here the
    /// line has to say where the entry is. `Show more options` is left in
    /// English because Windows shows it in English on a Chinese machine too.
    FirstRunRowExplorer10,
    /// The Claude Code row, listed only on a machine that has `claude`.
    FirstRunRowClaude,
    /// The Codex row. It says **a turn has ended** and not "is waiting", which
    /// is the distinction its Settings row is already careful about.
    FirstRunRowCodex,
    /// The Copilot CLI row.
    FirstRunRowCopilot,
    // ── the row tooltips that name no file a variable can move ─────────────
    //
    // Where v3's explanations went (v4 §3). Each names the mechanism, and where
    // the switch writes a file the reader owns it names that file and says the
    // copy is dated — v3 §10.1's rule, moved rather than dropped. The Settings
    // page keeps its own long-form descriptions untouched; these were never
    // those strings.
    //
    // **The three agent tooltips are not here** (§7.56 ⓪″): the file each of
    // them discloses is moved by `CLAUDE_CONFIG_DIR`, `CODEX_HOME` or
    // `COPILOT_HOME`, so the path is a parameter and the sentence lives in
    // `first_run_tip_claude` and its two neighbours below.
    /// The update row's tooltip.
    FirstRunTipUpdate,
    /// The Explorer row's tooltip. One sentence for both shapes of that switch:
    /// where the entry lands is the row's own line, and what a press registers
    /// — an entry for this Windows account — is the same either way.
    FirstRunTipExplorer,
    ShellProfileEncoding,
    ShellMarksVersion,
    ShellMarksPath,
    ShellMarksProfileKind,
    ShellProfileUnchanged,
    ShellProfileMigrated,
    ShellProfileRemoved,
    ShellProfileRefused,
    ShellProfileProbeFailed,
    /// A removal's row for a PowerShell that did not say where its `$PROFILE` is and that no
    /// record locates: what stays, after the program's path (release read M1).
    ShellProfileUnlocated,
    ShellProfileLink,
    ShellProfileHardLink,
    ShellProfileReadOnly,
    ShellProfileChanged,
    /// A one-click edit of `$PROFILE` refused because the file is not what the check, or the
    /// write being undone, saw (0.4.8 G7).
    ShellProfileChangedElsewhere,
    /// Enable via `$PROFILE` refused, and the start's carry of an older Folio line left, because
    /// the data folder is not `%APPDATA%\Folio` (or its previous name): no guarded line names the
    /// script there (0.4.10 plan row 68c, R3).
    ShellProfileOutsideAppData,
    ShellProfileNothing,
    /// A change asked of a worker the thread door would not start — `$PROFILE`'s Enable, Undo or
    /// removal, the Explorer first-page switch — so nothing was changed
    /// (T-PROFILE-INSTALL-REFUSED-START).
    ChangeNotStarted,
    /// A change whose worker ended in a panic before it answered: it may have stopped anywhere,
    /// so the sentence claims nothing about what was done (T-PROFILE-INSTALL-REFUSED-START).
    ChangeStopped,

    // ── the application menu bar (M3-2, macOS) ─────────────────────────────
    //
    // **Only what the bar adds.** Every row that is a verb of the shortcut
    // table takes that row's own `title` — one name per verb, which is the rule
    // `Shortcuts::accelerator` was written to serve: the menu and the hint card
    // introduce the reader to the same thing twice, and two names would make
    // them two things. What is here is the five menus' own names, the rows
    // AppKit answers by itself, and the two rows that are Folio's and have no
    // chord.
    //
    // The Chinese column of every one of them is the wording a Chinese macOS
    // already puts in the same place, which is the whole of the rule for a menu
    // bar: the reader's other applications set the words, not this one.
    /// The bar's second menu.
    MenuBarFile,
    /// The bar's third.
    MenuBarEdit,
    /// The bar's fourth.
    MenuBarView,
    /// The bar's fifth — the one AppKit fills the bottom of with the open
    /// windows.
    MenuBarWindow,
    /// The bar's last.
    MenuBarHelp,
    /// The application menu's first row. The panel behind it is AppKit's own,
    /// built out of the bundle's `Info.plist`.
    MenuAboutFolio,
    /// The submenu the system fills; Folio's own entry in it is M4-9's.
    MenuServices,
    MenuHideFolio,
    MenuHideOthers,
    MenuShowAll,
    /// The row that runs **this product's** quit and not `terminate:` — see
    /// `docs/DESIGN.md` §13.13 ⑤.
    MenuQuitFolio,
    /// File's last row. A second entry and not [`Self::CloseWindow`], which is
    /// the word on a title-bar button: the button says what it does to the thing
    /// under the pointer and a menu row has to name its object.
    MenuCloseWindow,
    /// The four rows of Edit that AppKit answers through the responder chain,
    /// and the two above them. They carry no chord — see `docs/DESIGN.md`
    /// §13.26 ④ for why the clipboard pair may not have one yet.
    MenuUndo,
    MenuRedo,
    MenuCut,
    MenuCopy,
    MenuPaste,
    MenuSelectAll,
    /// The green button's verb, on the Window menu. A second entry and not the
    /// pane zoom's: one puts a window on the screen's work area and the other
    /// puts a pane on the tab's stage.
    MenuZoomWindow,
    MenuBringAllToFront,
    /// Help's one row, which opens the page a reader is sent to.
    MenuFolioHelp,

    // ── the update card and About → Version (U-19, T-UPDATE-ON-ABOUT) ──
    /// The update card's first verb on an offer (C9): the press downloads; the restart is asked for again at `Verified`.
    UpdateCardUpdate,
    /// The update card's Later, on an offer and on a verified job. Escape and the close box say the same.
    UpdateCardLater,
    /// The update card's Skip: this version is not offered again.
    UpdateCardSkip,
    /// The download's one verb.
    UpdateCardCancel,
    /// A verified job's verb: the ordinary quit runs, then the new version starts.
    UpdateCardRestart,
    /// A failed card's verb: the releases page.
    UpdateCardReleases,
    /// The card after a rollback that failed: the journal's folder.
    UpdateCardShowFolder,
    /// A failed card's other verb.
    UpdateCardClose,
    /// The verified card's one line (C9).
    UpdateCardReady,
    /// The verified card's sentence before Restart when the staged set is not signed by our
    /// signing service (`update_job::SignatureNote::NotOurService`; 0.4.10 plan row 102 part 3,
    /// R5).
    UpdateCardMayWarn,
    /// The notification-area icon's menu: its first row, the window back on the glass (0.4.10
    /// plan row 87, part 87b).
    TrayMenuShow,
    /// The icon's menu: a new window.
    TrayMenuNewWindow,
    /// The icon's menu: Folio's quit.
    TrayMenuQuit,
    /// Beside the determinate bar: received and total, in megabytes.
    UpdateCardProgress,
    /// After the reason, when the job stopped before anything installed moved.
    UpdateCardNothingChanged,
    /// After the reason, when the flip was rolled back.
    UpdateCardRestored,
    /// After the reason, when the rollback did not finish; the journal's folder follows.
    UpdateCardIncomplete,
    UpdateCardTrial,
    /// The trial over a `Stuck` transaction committed forward after its card said *Update incomplete.* (U-32).
    UpdateCardUpdated,
    /// After the reason, when a later Folio's unfinished update names its version
    /// (`update_card::Outcome::Newer`; 0.4.8 E1); `{version}` is that version.
    UpdateCardNewer,
    /// After the reason, when an unfinished update names no later version (0.4.8 E1).
    UpdateCardNewerUnnamed,
    /// After the detail, when this session's writes are held (0.4.8 E1); `{detail}` is the
    /// detail it follows.
    UpdateCardNotKept,
    /// The Ready card's heading when Restart was pressed for this update and the restart did not
    /// happen — a power cut, a refused admission (0.4.8 E3); the Ready line follows as its detail.
    UpdateCardRestartMissed,
    /// The title of the error toast for a pane whose shell could not be started
    /// (T-BIRTH-OFF-WINDOW); its body is the reason.
    ShellDidNotStart,
    /// The face kept at the bottom of a pane whose shell ended before it became usable.
    ShellBirthDeath,
    /// The face kept at the bottom of a pane whose shell the system ended with the session
    /// (plan row 191).
    ShellEndedBySystem,
    /// About > Version: no newer release is known.
    VersionUpToDate,
    /// About > Version, after the line, when this copy is not signed by our signing service
    /// (`update_job::SignatureNote::NotOurService`; 0.4.10 plan row 102 part 3, R4).
    VersionNotSigned,
    /// About > Version controls and inline links.
    VersionChecking,
    VersionCheck,
    VersionUpdateAndRestart,
    VersionCopyCommand,
    VersionRetry,
    VersionOpenReleases,
    VersionWhatsNew,
    VersionDetails,
    /// Value-carrying templates for About > Version.
    VersionAvailable,
    VersionDownloading,
    /// Both files are on disk and the job is checking them (`update_job::State::Staged`).
    VersionVerifying,
    /// Verified and waiting for the restart (`update_job::State::Verified`).
    VersionReady,
    /// The verb beside [`Self::VersionReady`]: it raises the Ready card, which asks first.
    VersionRestart,
    /// Folio is quitting to put the update in place (`State::Quitting`, `State::Committing`).
    VersionRestarting,
    VersionManaged,
    /// A failed update that stopped before anything installed moved (`update_card::Outcome::NothingChanged`).
    VersionFailed,
    /// A failed update whose replaced files were put back (`update_card::Outcome::Restored`).
    VersionFailedRestored,
    /// A failed update whose rollback did not finish (`update_card::Outcome::Incomplete`).
    VersionFailedIncomplete,
    VersionLastChecked,
    VersionNeverChecked,
    VersionJustNow,
    VersionMinutesAgo,
    /// [`Self::VersionMinutesAgo`] for a count of one.
    VersionOneMinuteAgo,
    VersionHoursAgo,
    /// [`Self::VersionHoursAgo`] for a count of one.
    VersionOneHourAgo,
    VersionDaysAgo,
    /// [`Self::VersionDaysAgo`] for a count of one.
    VersionOneDayAgo,
    VersionSettingsAvailable,
    /// The reason a press fails while no driver exists (`update_job::Failure::Unsupported`).
    UpdateFailedUnsupported,
    /// The reason a driver that stopped gives (`update_job::Failure::Stopped`); U-20 names finer ones.
    UpdateFailedStopped,
    /// Another update holds this installation (`update_job::Stop::Busy`).
    UpdateFailedBusy,
    /// The update's folder or journal could not be written (`update_job::Stop::Journal`).
    UpdateFailedJournal,
    /// The download is not the one the release statement lists (`update_job::Stop::Sums`).
    UpdateFailedSums,
    /// The image could not be attached (`update_job::Stop::Mount`).
    UpdateFailedMount,
    /// The new build is not the offered, signed Folio (`update_job::Stop::Identity`).
    UpdateFailedIdentity,
    /// The release statement does not vouch for the offer (`update_job::Stop::StatementRefused`;
    /// 0.4.10 plan row 102). 担保 is the word PRIVACY gives the statement's vouching.
    UpdateFailedUnvouched,
    /// The new build could not be copied off the image (`update_job::Stop::Copy`).
    UpdateFailedCopy,
    /// The rescue copy of the running build could not be made (`update_job::Stop::Clone`).
    UpdateFailedClone,
    /// The installation's disk is short of space for the update (`update_job::Stop::Space`);
    /// `{size}` is the shortfall in megabytes, rounded up.
    UpdateFailedSpace,
    /// The new build did not prove itself and a rollback followed (`update_job::Failure::RolledBack`, `Incomplete`; U-29).
    UpdateFailedTrial,
    UpdateFailedTrialRunning,
    /// The update stopped before the new build ever ran and the old one is back (`update_job::Failure::Interrupted`; U-42a).
    UpdateFailedInterrupted,
    /// The release needs a newer updater than the running build (`update_job::Stop::TooOld`; U-42c).
    UpdateFailedTooOld,
    /// A later Folio's update is not finished (`update_job::Failure::Newer`, `Stop::Newer`; 0.4.8 E1).
    UpdateFailedNewer,
    /// An update's journal cannot be read and names no later Folio (`update_job::Failure::Newer`
    /// without a version; 0.4.8 E1).
    UpdateFailedUnreadable,
    /// An unfinished update whose journal records no trial ever begun (`update_job::Failure::Incomplete`
    /// with `untried`; 0.4.8 E4).
    UpdateFailedUntried,
    /// Another program held the update's journal open past the applier's window
    /// (`update_job::Failure::JournalHeld`; 0.4.8 E4); `{error}` is the system's refusal.
    UpdateFailedJournalHeld,
    /// Another program held a member of the update open past the applier's window
    /// (`update_job::Failure::JournalHeld` with its `file`; T-UPDATE-MOVE-HELD-RETRY); `{file}` is
    /// the member's name, `{error}` the system's refusal.
    UpdateFailedFileHeld,
    /// After *Updated.*, when the update was committed after its trial ended holding a person's
    /// change (`update_job::TrialChanges::NotKept`; 0.4.8 E4); `{detail}` is the detail it follows.
    UpdateCardTrialNotKept,
    /// The heading after a rollback over a Folio whose changes it did not keep
    /// (`update_job::Failure::Undone`; 0.4.8 E5).
    UpdateFailedUndone,
    /// Its detail; `{version}` is the version whose changes were not kept (0.4.8 E5).
    UpdateCardUndone,
    // ── agent hooks said and repaired at start (0.4.10 plan row 67b) ─────────
    //
    // D3: the refusals of the three agent writers, in the register of a settings row's line,
    // because each is now also what the row says.
    /// A key named twice where Folio's hooks go (`attention_hooks::mapped`).
    AgentHooksDuplicateKey,
    /// The write-time self-check's refusal, every writer's (0.4.10 plan row 67a).
    AgentHooksSpliceRefused,
    /// A file none of the three writers can read; also the row's line over one.
    AgentHooksUnreadable,
    /// The dated copy of the person's own file could not be kept (`Landing::NoBackup`).
    AgentConfigNoBackup,
    /// Codex's one `notify` key runs somebody else's program.
    AgentCodexNotifyTaken,
    /// A hook file of somebody else's stands under Folio's name in Copilot's folder.
    AgentCopilotFileTaken,
    /// The row's line over hooks a living other copy runs (R5); `{path}` is that copy's program.
    AgentHooksOtherCopy,
    /// The row's line over an entry that names a copy of Folio in a shape this build cannot read.
    AgentHooksUnclassified,
    /// The notice after the start-time scan pointed hooks of a gone copy at this one (R8).
    AgentHooksRepairedClaude,
    AgentHooksRepairedCodex,
    AgentHooksRepairedCopilot,
    /// The resume row's line while resume is on and an agent's hooks are not this copy's;
    /// `{agents}` is the list.
    DescResumeAgentsNeedsHooks,

    // ── codex's Stop hook (0.4.10 plan row 69) ─────────────────────────────
    //
    // One contiguous block at the end, per this table's standing rule. **Three
    // refusals**, each the reason half of `CodexNotifyFailedToast`'s sentence,
    // said where `attention_codex::apply_resolved` writes nothing.
    /// `config.toml` already declares hook events, and codex warns on every start
    /// when both it and `hooks.json` do (R15).
    CodexHooksInToml,
    /// `hooks.json`, with Folio's hook in it, is a file codex's own `HooksFile`
    /// type refuses — a byte-order mark, a top-level key other than `description`
    /// and `hooks`, a key named twice, a handler or a value of a type codex does not
    /// take — and codex reads none of such a file, so the hook would never run.
    CodexHooksFileIgnored,
    /// Windows PowerShell 5.1 reads Folio's path as a wildcard pattern and cannot
    /// parse it (a `[` with no `]` after it, among others), so the hook would
    /// fail on every turn (re-review R1).
    CodexHookPathBrackets,

    // ── codex's entry by its version, and its rows (0.4.10 plan row 69c) ──
    //
    // The builder's Chinese (R11), reviewed in Chinese pass 5.
    /// `config.toml` cannot be read — not UTF-8, not TOML, or a `notify` that is
    /// not a list of words. Named, because this row has two files.
    CodexConfigUnreadable,
    /// The hook written: codex asks once to trust it (R13).
    CodexHookAddedToast,
    /// A removal that took Folio's hook out of `hooks.json` and left `config.toml`
    /// as it was — a file it could not read or will not edit (`LeftUnread`,
    /// re-review R4); the reason follows it.
    CodexHookRemovedConfigLeft,
    /// The same, when `hooks.json` held no hook of Folio's.
    CodexNoHookConfigLeft,
    /// The repair notice when the hook was pointed here (R8): codex asks again,
    /// because the command changed.
    AgentHooksRepairedCodexHook,
    /// The row's line over a key named twice where Folio's hooks go: the scan wrote nothing, so it
    /// says what the file is, not what a write did (review N7; the press keeps
    /// `AgentHooksDuplicateKey`).
    AgentHooksDuplicateKeyRow,
    /// The row's line over entries of this copy's that no install put where they stand (ruling
    /// N1); `{events}` is the list of their events.
    AgentHooksPlaced,
    /// The row's line over a due repair held while an update is on trial (review N4).
    AgentHooksRepairHeld,
    /// The row's line over a due repair the writer refused (review N4); `{reason}` is its sentence.
    AgentHooksRepairRefused,
    /// A press's refusal while the start-time repair of the same file is writing (review N2).
    AgentHooksBeingRepaired,
    // ── Settings ▸ Connectors (0.5.0 T-05-CONNECTOR-ACCOUNTS) ─────────────────
    //
    // The owner's packet Q14 drafted the page's words with their Chinese; the Chinese pass
    // wrote the rest.
    /// Settings ▸ Connectors: the page heading.
    CategoryConnectors,
    /// The word in the rail.
    NavConnectors,
    /// The row the accounts stand under.
    RowMailAccounts,
    /// Its sentence: what the accounts are for and where their passwords are kept.
    DescMailAccounts,
    /// The row's door, which opens the form.
    MailAddAccount,
    /// An account's verb that deletes its password and then its record.
    MailRemove,
    /// An account's verb that logs in to its two servers.
    MailTest,
    /// What Test says: both servers took the login.
    MailOutcomeConnected,
    /// What Test says: a server refused.
    MailOutcomeRefused,
    /// What Test says: a server had no TLS, or its TLS failed.
    MailOutcomeNoTls,
    /// What Test says: a server could not be reached.
    MailOutcomeUnreachable,
    /// An account's line while its test is out.
    MailNoteTesting,
    /// An account's line while its removal is out.
    MailNoteRemoving,
    /// An account's line when the store refused to delete its password.
    MailNoteNotRemoved,
    /// The form's name row.
    RowMailName,
    /// Its sentence.
    DescMailName,
    /// The form's address row.
    RowMailAddress,
    /// Its sentence.
    DescMailAddress,
    /// The form's user-name row.
    RowMailLogin,
    /// Its sentence.
    DescMailLogin,
    /// The form's incoming server.
    RowMailIncoming,
    /// Its sentence.
    DescMailIncoming,
    /// The incoming server's TLS.
    RowMailIncomingTls,
    /// The form's outgoing server.
    RowMailOutgoing,
    /// Its sentence.
    DescMailOutgoing,
    /// The outgoing server's TLS.
    RowMailOutgoingTls,
    /// The two TLS rows' sentence.
    DescMailTls,
    /// The form's password row.
    RowMailPassword,
    /// Its sentence.
    DescMailPassword,
    /// The form's foot verb.
    MailAddVerb,
    /// The password row's line while the add is out.
    MailNoteAdding,
    /// The password row's line when the store did not keep the password.
    MailKeepRefused,
    /// A required row's line while it is empty.
    MailRefusalMissing,
    /// A server row's line while it is not host:port.
    MailRefusalHostPort,
    /// The address row's line while it is not a mail address.
    MailRefusalAddress,
    /// The password row's line when settings.json could not take the new account.
    MailAddNotWritten,
    /// The password row's line when every account number has been handed out.
    MailAddNoNumber,
    /// An account's line while the secret store is asked about an add a start found unfinished.
    MailNoteChecking,
    /// An account's line when an unfinished add turned out to have kept no password.
    MailNoteNotKept,
    /// An account's line, or the password row's, when an errand's worker panicked.
    MailNoteUnfinished,
    /// The uninstall line under a mail account: its app password outlives Folio at the provider.
    CleanupMailRevoke,
    /// The TLS picker: TLS from the first byte. A protocol name, the same in both columns.
    MailOptionTls,
    /// The TLS picker: STARTTLS after the greeting. A protocol name, the same in both columns.
    MailOptionStartTls,
    // ── Browser profiles (0.5.0 T-05-BROWSER-PROFILES) ────────────────────────
    //
    // The owner's packet Q6 drafted eight of these with their Chinese (the Chinese pass may refine
    // it); the rest are the builder's English, pending the Chinese pass.
    /// A web page's ⌄ menu: the row that opens the list of browser profiles beside it.
    BrowserOpenInProfile,
    /// The list's item for a Blank profile, deleted when its pane closes.
    BrowserProfileBlank,
    /// The list's last item, and the Browser profiles row's door: the form that names a new one.
    BrowserProfileNew,
    /// The list's item for Folio's own profile. The product's name, the same in both columns.
    BrowserProfileFolio,
    /// Settings ▸ Connectors: the row the named profiles stand under.
    RowBrowserProfiles,
    /// Its sentence.
    DescBrowserProfiles,
    /// A profile's verb that opens the form on its name.
    BrowserProfileRename,
    /// A profile's verb that deletes it, folder and sign-ins.
    BrowserProfileDelete,
    /// A profile's switch: an agent acts on its pages only through a proposal the person answers.
    BrowserProfileAsk,
    /// A profile's switch: the person uses it for social sites.
    BrowserProfileSocial,
    /// A profile's line when its delete was refused: a page of some window or a browser of it is
    /// still open.
    BrowserProfileNotDeleted,
    /// The form's one row.
    RowBrowserProfileName,
    /// Its sentence.
    DescBrowserProfileName,
    /// The form's foot verb when it names a new profile.
    BrowserProfileAddVerb,
    /// The form's foot verb when it renames one.
    BrowserProfileRenameVerb,
    /// The name row's line while it is empty.
    BrowserProfileNameMissing,
    /// The name row's line while the name is too long or has a line break in it.
    BrowserProfileNameMalformed,
    /// The name row's line while another profile has the name.
    BrowserProfileNameTaken,
    /// The name row's line when every profile number has been handed out.
    BrowserProfileNoNumber,
    /// The name row's line when `settings.json` could not take the new profile's record.
    BrowserProfileAddNotWritten,
    /// A profile's line, and the name row's, in a Folio that does not write `settings.json`.
    BrowserProfileNotThisFolio,
    /// A profile's line while its folder is being removed.
    BrowserProfileDeleting,
    /// A profile's line when its folder could not be removed: it stays marked, and Delete tries
    /// again.
    BrowserProfileFolderLeft,
    /// A profile's line when this launch names no folder for it: it stays marked, and Delete
    /// tries again.
    BrowserProfileFolderNotFound,
    /// A profile's line when `settings.json` could not take its deletion.
    BrowserProfileDeleteNotWritten,

    // ── the grant card: Allow · Deny · Always allow (0.5.0 T-05-CARD, V6a and C5) ──
    /// Its first answer: this operation, once.
    GrantCardAllow,
    /// Its second answer.
    GrantCardDeny,
    /// Its third answer, offered only where nothing bars it: recorded until revoked.
    GrantCardAlwaysAllow,
    /// Folio's statement for a read: `{agent}` the program's name, `{resource}` the resource's
    /// label.
    GrantCardAsksRead,
    /// Folio's statement for an operation (open, click, type): `{agent}`, `{resource}`.
    GrantCardAsksOperate,
    /// Folio's statement for a write: `{agent}`, `{resource}`.
    GrantCardAsksWrite,
    /// The agent's reason, marked as the agent's words: `{agent}`, `{reason}`.
    GrantCardReason,
    /// The asker when no program is established.
    GrantCardAnAgent,
    /// The line of a card whose asker withdrew or went.
    GrantCardNoLongerAsked,
    /// The grant strip's count of the same agent's questions waiting behind the one it shows.
    GrantStripMore,
    /// The strip a pane wears while every question its agent asked was put away: `{agent}`.
    GrantStripWaiting,
    /// That strip's one verb, which shows the oldest of the questions put away again.
    GrantStripShow,
    /// **A question strip's verb** (`card_ask`, 0.5.0 T-05-MCP-PANE-TOOLS, the coordinator's ruling
    /// of 2026-12-05): sends the line typed into the strip's field, as `Enter` there does.
    QuestionAnswer,
    // ── Settings ▸ Connectors ▸ Calendars (0.5.0 T-05-ICS-READER) ───────────────────────────
    //
    // The page's own words where a mail account's say "app password" or "account"; its verbs,
    // its notes while an errand is out and its Refused and Unreachable are the mail rows'.
    /// The row the calendars stand under.
    RowCalendars,
    /// Its sentence: what the calendars are for and where their addresses are kept.
    DescCalendars,
    /// The row's door, which opens the calendar form.
    CalendarAddCalendar,
    /// The calendar form's name row's sentence.
    DescCalendarName,
    /// The calendar form's address row.
    RowCalendarAddress,
    /// Its sentence.
    DescCalendarAddress,
    /// What Test says: the feed was fetched and read as a calendar.
    CalendarOutcomeReachable,
    /// What Test says: what came back is not a calendar.
    CalendarOutcomeNotACalendar,
    /// The address row's line while it is not an https or webcal address.
    CalendarRefusalAddress,
    /// The address row's line when the store did not keep the address.
    CalendarKeepRefused,
    /// The address row's line when settings.json could not take the new calendar.
    CalendarAddNotWritten,
    /// The address row's line when every number has been handed out.
    CalendarAddNoNumber,
    /// A calendar's line when the store refused to delete its address.
    CalendarNoteNotRemoved,
    /// A calendar's line when an unfinished add turned out to have kept no address.
    CalendarNoteNotKept,
    /// The uninstall line under a calendar: its private address outlives Folio at the provider.
    CleanupCalendarReset,
    // ── Settings ▸ Agents: Folio's entry, what asks, the grants (0.5.0 T-05-AGENTS-PAGE) ───────
    //
    // The coordinator approved the set on 2026-12-05 (US spelling, the UI-copy rules); the Chinese
    // is the builder's draft for the Chinese pass.
    /// Claude Code's MCP entry switch.
    RowMcpClaude,
    /// Its sentence: what it lets the agent do, and which file it writes.
    DescMcpClaude,
    /// Codex's MCP entry switch.
    RowMcpCodex,
    /// Its sentence.
    DescMcpCodex,
    /// The row's line over an entry named `folio` with another program: `{program}`.
    McpEntryTheirs,
    /// The row's line over another living copy's entry: `{path}`.
    McpEntryOtherCopy,
    /// The row's line over a repair held for an update's trial.
    McpEntryRepairHeld,
    /// What a press that did not take the entry out says.
    McpEntryNotRemoved,
    /// A line under an entry switch: a project's own entry is used instead in `{folder}`.
    McpEntryShadowed,
    /// The row that says what asks before a Folio tool is used.
    RowAgentApproval,
    /// Its sentence.
    DescAgentApproval,
    /// The line under it: Codex's approval mode for Folio's tools, `{mode}` Codex's own word.
    CodexApprovalMode,
    /// The row the *Always allow* answers stand under.
    RowAuthorized,
    /// Its sentence: what they are, and what they are not.
    DescAuthorized,
    /// A grant line's verb.
    GrantRevoke,
    /// A grant line's note while the file does not hold it yet.
    GrantNoteSaving,
    /// A grant line's note while its revoke has not landed.
    GrantNoteRevoking,
    /// A named profile's grant line while the master switch is on.
    GrantStillAllowed,
    /// The operation class a grant covers: a read.
    GrantClassRead,
    /// A use (the card's *use*).
    GrantClassUse,
    /// A write.
    GrantClassWrite,
    /// The resource of a tier grant: the panes of the caller's other tabs.
    GrantResourceOtherTabs,
    /// A grant's resource whose record is gone.
    GrantResourceRemoved,
    /// The master switch.
    RowSignedInProfiles,
    /// Its sentence.
    DescSignedInProfiles,
    /// The row the hosted servers stand under.
    RowHostedServers,
    /// Its sentence.
    DescHostedServers,
    /// A hosted server's line: trusted.
    HostedTrusted,
    /// Not trusted.
    HostedNotTrusted,
    /// The row's sentence while `mcp-servers.json` will not read.
    HostedServersUnreadable,
    /// A list's one line when it holds nothing.
    AgentsListNone,
    /// The door to the Connectors page.
    RowAgentAccounts,
    /// Its sentence.
    DescAgentAccounts,
    // ── The fix round of Codex's review (2026-12-06) ──
    /// A press found another living Folio's entry: whose it is (`{path}`), then what a second press
    /// within 30 seconds does.
    McpEntryTakeOver,
    /// A removal left another living Folio's entry; the copies follow.
    McpEntryLeftOther,
    /// The entry was written or taken out, and Folio's record of the folder could not follow.
    McpEntryNotRecorded,
    /// An entry named `folio` with no command (a URL server): not Folio's, the URL never shown.
    McpEntryNotFolios,
    /// An entry of Folio's whose program the machine would not say about: the writer refuses it.
    McpEntryOwnerUnknown,
    /// A hosted server's grant before the servers' list has been read.
    GrantResourceNotRead,
    /// A hosted server's grant while the servers' list will not read.
    GrantResourceUnreadable,
}

impl Text {
    /// The words, in the language this process was started in.
    #[must_use]
    pub fn text(self) -> &'static str {
        self.in_lang(current())
    }

    /// The words in a named language, **on the machine this process is running
    /// on** — what every surface in the window reads.
    ///
    /// The platform is asked here, once, rather than at any of the call sites:
    /// see [`pick_platform`] for why the handful of strings that differ differ
    /// inside the table.
    #[must_use]
    pub fn in_lang(self, lang: Lang) -> &'static str {
        self.on(lang, bt_platform::host_platform())
    }

    /// The whole table — a language and a platform, and the entry point for
    /// every test that has to read more than one of its columns at once.
    #[must_use]
    pub fn on(self, lang: Lang, platform: HostPlatform) -> &'static str {
        match self {
            Self::PastePathEncoding => pick(
                lang,
                "This path cannot be sent as UTF-8.",
                "路径无法按 UTF-8 发送。",
            ),
            Self::PastePathControl => pick(
                lang,
                "This path contains a control character or line break.",
                "路径包含控制字符或换行。",
            ),
            Self::PastePathPowerShellQuote => pick(
                lang,
                "This quote character has not been verified for path paste in this shell.",
                "路径中的引号在当前 shell 中尚未验证。",
            ),
            Self::PastePathDoubleQuote => pick(
                lang,
                "This path contains a double quote that this grammar cannot quote.",
                "路径包含双引号，当前语法无法转义。",
            ),
            Self::PastePathCmdPercent => pick(
                lang,
                "Command Prompt expands percent signs in paths.",
                "命令提示符会展开路径中的百分号。",
            ),
            Self::PastePathCmdExpansion => pick(
                lang,
                "Command Prompt delayed expansion changes exclamation marks in paths.",
                "命令提示符的延迟展开会改变路径中的感叹号。",
            ),
            Self::PastePathNushell => pick(
                lang,
                "Nushell path paste has not been measured yet.",
                "Nushell 的路径粘贴尚未验证。",
            ),
            Self::PasteClipboardPromise => pick(
                lang,
                "The clipboard offers a file promise. Copy a saved file instead.",
                "剪贴板提供的是文件承诺。改为复制已保存的文件。",
            ),
            Self::PasteClipboardRead => pick(
                lang,
                "The clipboard could not be read. Copy again and retry.",
                "剪贴板无法读取。重新复制后再试。",
            ),
            Self::PasteClipboardBusy => pick(
                lang,
                "The clipboard was busy, so nothing was pasted. Try again.",
                "剪贴板被占用，没有粘贴任何内容。再试一次。",
            ),
            Self::PasteClipboardPicture => pick(
                lang,
                "The clipboard picture could not be saved. Copy again and retry.",
                "剪贴板图片无法保存。重新复制后再试。",
            ),
            Self::PasteClipboardPictureUnread => pick(
                lang,
                "The clipboard picture could not be read. Copy again and retry.",
                "剪贴板图片无法读取。重新复制后再试。",
            ),
            Self::PasteClipboardPromiseTooLarge => pick(
                lang,
                "The copied files are too many or too large to paste. Save them first.",
                "复制的文件太多或太大，无法粘贴。请先保存。",
            ),
            Self::PasteProfileOverride => pick(
                lang,
                "profiles.json: {id}: {key} is unsupported; the default was kept.",
                "profiles.json：{id}：{key} 不受支持，已保留默认值。",
            ),
            // ── window chrome ──────────────────────────────────────────────
            Self::Settings => pick(lang, "Settings", "设置"),
            // Mock-up 2270's own text, which names the verb in both directions.
            Self::ToggleSidebar => pick(lang, "Toggle sidebar", "切换侧栏"),
            // Windows' own words for its own buttons.
            Self::Minimize => pick(lang, "Minimize", "最小化"),
            Self::Maximize => pick(lang, "Maximize", "最大化"),
            Self::CloseWindow => pick(lang, "Close", "关闭"),

            // ── tab strip and rail ─────────────────────────────────────────
            Self::RailTabs => pick(lang, "Tabs", "标签"),
            Self::RailNewTab => pick(lang, "New tab", "新建标签"),
            Self::ChooseProfile => pick(lang, "Choose a profile", "选择配置文件"),
            Self::Pin => pick(lang, "Pin", "固定"),
            // Names the verb *and* the reason, because "Unpin" alone does not
            // explain where the close button went (mock-up 4204).
            Self::Unpin => pick(
                lang,
                "Unpin. A pinned tab closes only after unpinning",
                "取消固定 —— 固定的标签要先取消固定才能关闭",
            ),

            // ── a tab's tip ────────────────────────────────────────────────
            Self::NameSourceManual => pick(lang, "Named by you", "你起的名字"),
            Self::NameSourceProgram => pick(lang, "Set by the program", "程序设置的"),
            Self::NameSourceCwd => pick(lang, "Working folder", "工作目录"),
            Self::TabTipPinned => pick(
                lang,
                "\nPinned. Restored next launch",
                "\n已固定 —— 下次启动会恢复",
            ),

            // ── the mark slot ──────────────────────────────────────────────
            Self::MarkWorking => pick(lang, "Working", "运行中"),
            Self::MarkWorkingIndeterminate => pick(lang, "Working…", "运行中…"),

            // ── pane heads ─────────────────────────────────────────────────
            Self::SeatTerminal => pick(lang, "Terminal", "终端"),
            Self::SeatFiles => pick(lang, "Files", "文件"),
            Self::SeatPreview => pick(lang, "Preview", "预览"),
            Self::SeatUnavailable => pick(lang, "Unavailable", "不可用"),
            Self::PlaceholderSeatNotice => pick(
                lang,
                "This pane was saved by a newer version of Folio",
                "这个窗格由更新版本的 Folio 保存",
            ),

            // ── the settings dialog ────────────────────────────────────────
            Self::CategoryGeneral => pick(lang, "GENERAL", "常规"),
            Self::CategoryAppearance => pick(lang, "APPEARANCE", "外观"),
            Self::CategorySummonedTerminal => pick(lang, "SUMMONED TERMINAL", "快捷终端"),
            Self::CategoryTerminal => pick(lang, "TERMINAL", "终端"),
            Self::CategoryRenderedBlocks => pick(lang, "RENDERED BLOCKS", "渲染块"),
            Self::CategoryShortcuts => pick(lang, "SHORTCUTS", "快捷键"),
            Self::NavGeneral => pick(lang, "General", "常规"),
            Self::NavAppearance => pick(lang, "Appearance", "外观"),
            Self::NavSummonedTerminal => pick(lang, "Summoned terminal", "快捷终端"),
            Self::NavTerminal => pick(lang, "Terminal", "终端"),
            Self::NavRenderedBlocks => pick(lang, "Rendered blocks", "渲染块"),
            Self::NavShortcuts => pick(lang, "Shortcuts", "快捷键"),
            Self::CategoryAbout => pick(lang, "ABOUT", "关于"),
            Self::NavAbout => pick(lang, "About", "关于"),
            Self::AboutOpen => pick(lang, "Open", "打开"),
            Self::RowAboutVersion => pick(lang, "Version", "版本"),
            Self::RowAboutPlatform => pick(lang, "Platform", "平台"),
            Self::DescAboutPlatform => pick(
                lang,
                "The system and the processor this copy was made for.",
                "此版本适用的操作系统与处理器。",
            ),
            Self::RowAboutIssues => pick(lang, "Report a defect", "报告缺陷"),
            Self::DescAboutIssues => pick(
                lang,
                "Where Folio's defects are filed, and where to file another.",
                "查看已知缺陷，或提交新的缺陷报告。",
            ),
            Self::RowAboutLicences => pick(lang, "Licences", "许可证"),
            Self::DescAboutLicences => pick(
                lang,
                "The open-source components Folio is made of, and their licences.",
                "Folio 使用的开源组件及其许可证。",
            ),
            Self::RowExportSettings => pick(lang, "Export settings", "导出设置"),
            Self::DescExportSettings => pick(
                lang,
                "Settings, profiles, shortcuts and colour schemes, in one file.",
                "将设置、配置文件、快捷键与配色导出为一个文件。",
            ),
            Self::ExportVerb => pick(lang, "Export…", "导出…"),
            Self::RowImportSettings => pick(lang, "Import settings", "导入设置"),
            Self::DescImportSettings => pick(
                lang,
                "Applies an exported file at once.",
                "应用导出的设置文件，立即生效。",
            ),
            Self::ImportVerb => pick(lang, "Import…", "导入…"),
            Self::RowSettingsFolder => pick(lang, "Settings folder", "设置文件夹"),
            Self::DescSettingsFolder => {
                pick(lang, "Where these files are kept.", "设置文件的存放位置。")
            }
            Self::SettingsExported => pick(lang, "Exported", "已导出"),
            Self::SettingsExportFailed => pick(lang, "Not exported", "未导出"),
            Self::SettingsImported => pick(lang, "Imported", "已导入"),
            Self::SettingsImportFailed => pick(lang, "Not imported", "未导入"),
            Self::SettingsSkipped => pick(lang, "Skipped", "已跳过"),
            Self::SettingsNotOnThisMachine => pick(lang, "Not on this machine", "本机不适用"),

            Self::RowTheme => pick(lang, "Theme", "主题"),
            Self::RowCursor => pick(lang, "Cursor", "光标"),
            // 「行间」/「行内」is the pair Chinese typesetting already uses for
            // display and inline math, so the two rows read as a pair here for
            // the same reason they do in English.
            Self::RowFormulas => pick(lang, "Display formulas", "行间公式"),
            Self::RowInlineFormulas => pick(lang, "Inline formulas", "行内公式"),
            Self::RowRepairRowBreaks => pick(lang, "Repair row breaks", "修复公式换行"),
            Self::RowGitPanel => pick(lang, "Git panel", "Git 面板"),
            Self::RowContextMenu => pick(lang, "Explorer context menu", "资源管理器菜单"),
            Self::RowStartAtSignIn => pick(lang, "Start at sign-in", "登录时启动"),
            Self::RowTabLayout => pick(lang, "Tab layout", "标签页布局"),
            Self::RowSidebar => pick(lang, "Sidebar", "侧栏"),
            Self::RowSplitDirection => pick(lang, "Split direction", "拆分方向"),
            Self::RowDefaultProfile => pick(lang, "Default profile", "默认配置文件"),
            Self::RowLanguage => pick(lang, "Language", "语言"),
            Self::RowTerminalFont => pick(lang, "Terminal font", "终端字体"),
            Self::CjkSimplified => pick(lang, "Simplified Chinese", "简体中文"),
            Self::CjkTraditional => pick(lang, "Traditional Chinese", "繁体中文"),
            Self::CjkJapanese => pick(lang, "Japanese", "日文"),
            Self::CjkKorean => pick(lang, "Korean", "韩文"),
            Self::CjkUndeclared => pick(lang, "CJK (language undeclared)", "语言未注明"),
            Self::RowTerminalCjkFont => pick(lang, "CJK font", "中文字体"),
            Self::RowFontSize => pick(lang, "Font size", "字号"),

            Self::DescTheme => pick(
                lang,
                "Light, dark, or follow your system setting",
                "浅色、深色，或跟随系统设置",
            ),
            Self::DescThemeHighContrast => pick(
                lang,
                "A Windows contrast theme is in use. Your choice applies once it is off.",
                "正在使用 Windows 对比度主题。关闭后，此处的选择生效。",
            ),
            Self::DescCursor => pick(
                lang,
                "The shape the cursor takes in the pane you are typing in.",
                "当前输入窗格中光标的形状。",
            ),
            Self::DescFormulas => pick(
                lang,
                "Typesets $$…$$ blocks in command output. Off, the LaTeX source is shown as printed.",
                "排版命令输出中的 $$…$$ 公式块。关闭时按原样显示 LaTeX 源码。",
            ),
            Self::DescInlineFormulas => pick(
                lang,
                "Typesets $…$ in command output. Off, the LaTeX source is shown as printed.",
                "排版命令输出中的 $…$ 公式。关闭时按原样显示 LaTeX 源码。",
            ),
            Self::DescRepairRowBreaks => pick(
                lang,
                "Restores a row break an agent's own redraw dropped from a matrix or aligned block.",
                "恢复 agent 重绘时从矩阵或对齐块中丢失的换行。",
            ),
            // **What it does, then the bound on what it can do.** The second
            // sentence is the one a reader of a terminal's settings actually
            // wants: a row about a version check reads as the front half of an
            // updater until something says it is not.
            Self::RowAutoCheck => pick(lang, "Automatic check", "自动检查"),
            Self::DescAutoCheck => pick(
                lang,
                "Checks for a new version once a day. Check still works when this is Off.",
                "每天查一次有没有新版。关闭后仍可手动检查。",
            ),
            Self::DescGitPanel => pick(
                lang,
                "Adds a Git page to the files column. Off, Folio never reads a repository.",
                "在文件列中添加 Git 页。关闭时不读取仓库。",
            ),
            // **Two facts and no opinion about either.** What the entry says,
            // and what the top answer costs — the second because "registers a
            // package" is the part of this row that deleting a registry key does
            // not undo, and because `folio.msix` is a file the reader can see in
            // the folder they extracted.
            //
            // **Where Windows 11 files the classic entry is no longer on this
            // line** and does not need to be: it was here because a row reading
            // `On`/`Off` could not say where the entry went, and the answers now
            // say it themselves — `Under Show more options` is the place.
            //
            // **Length-sensitive, and measured rather than guessed.** A row's
            // sentence is drawn in the text column and wraps to three lines
            // before it ellipsises, which `no_settings_sentence_needs_a_fourth_line`
            // holds in English and `a_chinese_settings_line_is_filled_before_it_breaks`
            // holds again on the Chinese.
            Self::DescExplorerMenu => pick(
                lang,
                "Adds Folio to Explorer's menu, and registers folio.msix for this account.",
                "将 Folio 加入资源管理器菜单，并为当前账户注册 folio.msix。",
            ),
            // **One menu, and the sentence names no page.** Not `Show more
            // options` with a footnote: that item is a Windows 11 item, and a
            // line naming it here would send this reader looking for a door
            // their Windows does not draw. What On does on this machine is the
            // whole of what On can do on it, so nothing is left to explain.
            Self::DescExplorerMenuNoFirstPage => pick(
                lang,
                "Adds Folio to Explorer's menu.",
                "将 Folio 加入资源管理器菜单。",
            ),
            Self::DescExplorerMenuNoPackage => pick(
                lang,
                "Adds Folio under Show more options. folio.msix is missing from this folder.",
                "将 Folio 加入「显示更多选项」。此文件夹中缺少 folio.msix。",
            ),
            Self::DescExplorerFirstPageElsewhere => pick(
                lang,
                "That entry points at another folder. Folio takes the entry back next launch.",
                "该菜单项指向另一个文件夹。Folio 下次启动时将其改回。",
            ),
            Self::DescStartAtSignIn => pick(
                lang,
                "Starts Folio when you sign in to Windows.",
                "登录 Windows 时启动 Folio。",
            ),
            Self::DescStartAtSignInElsewhere => pick(
                lang,
                "Starts the copy of Folio in another folder when you sign in.",
                "登录时启动的是另一个文件夹中的 Folio。",
            ),
            Self::DescStartAtSignInTurnedOff => pick(
                lang,
                "Turned off in Startup apps.",
                "已在「启动应用」中关闭。",
            ),
            Self::DescStartAtSignInNotOurs => pick(
                lang,
                "Another program's startup entry is named Folio, and it is left as it is.",
                "名为 Folio 的启动项属于另一个程序，Folio 不改动它。",
            ),
            // **Advice, and the only line here that is.** Explorer was told the
            // moment the package was registered; what it does with that is not
            // ours to promise, and the reader who is looking at a menu with no
            // Folio in it needs the one thing that always works.
            Self::DescExplorerFirstPageUnreadable => pick(
                lang,
                "Windows did not say what is registered. Folio asks again next launch.",
                "Windows 未返回注册状态。Folio 下次启动时重新查询。",
            ),
            Self::DescExplorerFirstPageAwaitingShell => pick(
                lang,
                "Folio is registered, so sign out and back in if the entry is missing.",
                "Folio 已注册。若菜单项未出现，注销后重新登录即可。",
            ),
            Self::DescTabLayout => pick(
                lang,
                "Tabs run along the top of the window or down one side.",
                "标签页横排于窗口顶部，或竖排于一侧。",
            ),
            Self::DescSidebar => pick(
                lang,
                "Expanded keeps the vertical tab strip beside the terminal. Icons narrows the strip.",
                "「展开」时竖排标签栏常驻终端一侧。「图标」时标签栏收窄。",
            ),
            Self::DescSplitDirection => pick(
                lang,
                "A pane splits this way when the action you used names no direction.",
                "拆分操作未指定方向时，新窗格采用的方向。",
            ),
            Self::DescDefaultProfile => pick(
                lang,
                "The profile a new tab opens, and the one Folio starts with.",
                "新标签页与 Folio 启动时使用的配置文件。",
            ),
            // **It used to say when it took effect** — "Applies the next time
            // Folio starts" — because that was the one surprising thing about
            // the row. It is not true any more (§7.1.6c-3c) and there is nothing
            // surprising left to say, so the line does what every other picker's
            // description in this dialog does: it names what is on offer. Theme's
            // own line is its model, down to the third item, because the third
            // item is the same item.
            Self::DescLanguage => pick(
                lang,
                "English, 中文, or follow your system setting",
                "English、中文，或跟随系统设置",
            ),
            // Names what it does *not* move, because that is the question a
            // reader has when a terminal offers one font row: the chrome keeps
            // its own face, and a line that said only "the font" would promise
            // otherwise.
            Self::DescTerminalFont => pick(
                lang,
                "The font terminal text is drawn in. Tabs, menus and this dialog keep their own.",
                "终端文字使用的字体。标签页、菜单与此对话框使用各自的字体。",
            ),
            Self::DescTerminalCjkFont => pick(
                lang,
                "The font for CJK text. Automatic is the platform's default.",
                "终端中文、日文、韩文使用的字体。设为「自动」时使用系统默认字体。",
            ),
            Self::DescFontSize => pick(
                lang,
                "The size of terminal text, before your display's scaling is applied.",
                "终端文字的大小，不含显示器缩放。",
            ),
            Self::RowLightScheme => pick(lang, "Light scheme", "浅色配色"),
            Self::RowDarkScheme => pick(lang, "Dark scheme", "深色配色"),
            // The pair carries one fact each and the folder is named once, on
            // the second of the two, for the reason the font pair states its
            // left-out once: they are read together and a path repeated twice
            // reads as two paths.
            Self::DescLightScheme => pick(
                lang,
                "The palette a light window uses for terminal text and for the window itself.",
                "浅色窗口使用的配色，终端文字与窗口本身共用。",
            ),
            // **The folder is a platform fact** (0.4.4 ticket 07): the Mac
            // column used to send a Mac reader to `%APPDATA%`, which that
            // machine does not have. `persist::storage_dir` is where the
            // folder really is on each.
            Self::DescDarkScheme => pick_platform(
                lang,
                platform,
                "The same for a dark window. Your own scheme files go in %APPDATA%\\Folio\\schemes.",
                "深色窗口使用的配色。自定义配色文件放在 %APPDATA%\\Folio\\schemes。",
                "The same for a dark window. Your own schemes go in ~/Library/Application Support/Folio/schemes.",
                "深色窗口使用的配色。自定义配色文件放在 ~/Library/Application Support/Folio/schemes。",
            ),
            Self::DescSchemeHighContrast => pick(
                lang,
                "A Windows contrast theme is in use. This scheme applies once it is off.",
                "正在使用 Windows 对比度主题。关闭后，此配色生效。",
            ),
            Self::SchemeFileSkipped => pick(lang, "Colour scheme skipped", "配色文件已跳过"),

            // ── the window's ground (§7.1.6c-4b) ───────────────────────────
            Self::RowBackgroundImage => pick(lang, "Background image", "背景图片"),
            Self::RowImageFit => pick(lang, "Image fit", "图片适配"),
            Self::RowImageOpacity => pick(lang, "Image opacity", "图片不透明度"),
            Self::RowBackgroundOpacity => pick(lang, "Background opacity", "背景不透明度"),
            Self::RowAcrylic => pick(lang, "Acrylic", "亚克力"),
            Self::RowAlwaysOnTop => pick(lang, "Always on top", "窗口置顶"),
            Self::DescBackgroundImage => pick(
                lang,
                "A picture drawn behind the whole window, under every pane.",
                "显示在整个窗口背后、所有窗格之下的图片。",
            ),
            Self::DescImageFit => pick(
                lang,
                "The picture is stretched, filled or tiled to meet a window of another shape.",
                "图片与窗口比例不同时的显示方式：拉伸、填充或平铺。",
            ),
            Self::DescImageOpacity => pick(
                lang,
                "A lower value fades the picture into the window. At 0 the picture is not shown.",
                "数值越低，图片越淡。为 0 时不显示图片。",
            ),
            Self::DescBackgroundOpacity => pick(
                lang,
                "A lower value lets more of the desktop show through the window. Text and menus stay solid.",
                "数值越低，透过窗口可见的桌面越多。文字与菜单保持不透明。",
            ),
            Self::DescAcrylic => pick(
                lang,
                "Blurs whatever sits behind the window. Visible only when Background opacity is below 100%.",
                "模糊窗口背后的内容。仅在背景不透明度低于 100% 时可见。",
            ),
            Self::DescAlwaysOnTop => pick(
                lang,
                "This window stays above every other window.",
                "此窗口始终显示在其他窗口之上。",
            ),
            // **One sentence again, and a Windows one** (owner ruling
            // 2026-09-13, §13.32 ⑥). §13.32 ② gave this a Mac column reading
            // “Folio does not draw this blur on macOS”, on the reading that the
            // two machines were grey for two different reasons and the reason
            // was what the reader came for. The owner read that line on the
            // built Mac and ruled the other way: a row about a thing this
            // platform has not got is not explained, it is absent. The row is
            // off the Mac's page now (`settings::SettingsRow::needs`), so the
            // only reader left for this line is on a Windows too old to have a
            // backdrop — which is what it says, and why this entry is on
            // `WINDOWS_ONLY_SURFACES`.
            Self::DescAcrylicUnavailable => pick(
                lang,
                "This version of Windows does not offer the blur.",
                "此版本的 Windows 不支持该模糊效果。",
            ),
            Self::DescBackgroundOpacityUnavailable => pick(
                lang,
                "This window is opaque, so the desktop cannot show through.",
                "此窗口不透明，无法透出桌面。",
            ),
            Self::OptionImageNone => pick(lang, "None", "无"),
            Self::OptionImageChoose => pick(lang, "Choose…", "选择…"),
            Self::OptionFitStretch => pick(lang, "Stretch", "拉伸"),
            Self::OptionFitFill => pick(lang, "Fill", "填充"),
            Self::OptionFitTile => pick(lang, "Tile", "平铺"),

            Self::OptionSystem => pick(lang, "System", "系统"),
            Self::OptionAutomatic => pick(lang, "Automatic", "自动"),
            Self::OptionLight => pick(lang, "Light", "浅色"),
            Self::OptionDark => pick(lang, "Dark", "深色"),
            Self::OptionCursorBar => pick(lang, "Bar", "竖线"),
            Self::OptionCursorBlock => pick(lang, "Block", "方块"),
            Self::OptionCursorUnderline => pick(lang, "Underline", "下划线"),
            Self::OptionHorizontal => pick(lang, "Horizontal", "横向"),
            Self::OptionVertical => pick(lang, "Vertical", "竖向"),
            Self::OptionOn => pick(lang, "On", "开"),
            Self::OptionOff => pick(lang, "Off", "关"),
            Self::OptionExpanded => pick(lang, "Expanded", "展开"),
            Self::OptionIcons => pick(lang, "Icons", "图标"),
            Self::OptionSplitAuto => pick(lang, "Auto (longer edge)", "自动（沿长边）"),
            Self::OptionSplitRight => pick(lang, "Right", "右侧"),
            Self::OptionSplitDown => pick(lang, "Down", "下方"),

            // ── Explorer's context menu (§7.4) ─────────────────────────────
            //
            // **`ContextMenuVerb` is length-sensitive in a way nothing else in
            // this table is**: it is drawn by Explorer, in Explorer's own menu,
            // beside whatever else that machine has registered. Short enough to
            // sit among them, and it names the product because in that menu
            // there is nothing else to say which program this is.
            Self::ContextMenuVerb => pick(lang, "Open Folio here", "在 Folio 中打开"),
            Self::ContextMenuAddedToast => pick(
                lang,
                "Open Folio here is in Explorer's menu, under Show more options",
                "「在 Folio 中打开」已进入资源管理器菜单，在「显示更多选项」下面",
            ),
            Self::ContextMenuRemovedToast => pick(
                lang,
                "Removed from Explorer's menu",
                "已从资源管理器菜单移除",
            ),
            Self::ContextMenuNoExecutable => pick(
                lang,
                "Folio could not work out where folio.exe is",
                "Windows 没有说出 folio.exe 的位置",
            ),
            Self::SignInOnToast => pick(lang, "Folio starts at sign-in.", "登录时将启动 Folio。"),
            Self::SignInOffToast => pick(
                lang,
                "Folio no longer starts at sign-in.",
                "登录时不再启动 Folio。",
            ),
            Self::SignInTookOverToast => pick(
                lang,
                "Folio now starts this copy at sign-in instead of the copy in another folder.",
                "登录时改为启动这份 Folio，不再启动另一个文件夹中的那份。",
            ),
            Self::SignInPathTooLong => pick(
                lang,
                "the path to folio.exe is longer than a startup entry holds",
                "folio.exe 的路径超出了启动项能容纳的长度",
            ),
            Self::SignInEntryNotOurs => pick(
                lang,
                "another program's startup entry is named Folio",
                "名为 Folio 的启动项属于另一个程序",
            ),
            Self::SignInProgramNotStartable => pick(
                lang,
                "this copy of Folio is not in a place that can be started at sign-in",
                "这份 Folio 所在的位置不支持登录时启动",
            ),
            Self::SignInReadBackDiffers => pick(
                lang,
                "the entry read back is not the one written",
                "读回的内容与写入的不一致",
            ),

            // ── the first page of Windows 11's menu (§7.4a) ────────────────
            //
            // `ExplorerCommandVerb` is length-sensitive for `ContextMenuVerb`'s
            // reason and for one more: the first page is a short menu of short
            // verbs, and an entry longer than `Open with` widens it for
            // everything else standing on it.
            Self::ExplorerCommandVerb => pick(lang, "Open in Folio", "在 Folio 中打开"),
            Self::ExplorerFirstPageAddedToast => pick(
                lang,
                "Open in Folio is on the first page of Explorer's menu",
                "「在 Folio 中打开」已在资源管理器菜单的第一页",
            ),
            Self::ExplorerFirstPageAddedRestartToast => pick(
                lang,
                "Open in Folio is registered. Explorer may need a restart to show it",
                "「在 Folio 中打开」已注册，资源管理器可能需要重启才会显示",
            ),
            Self::ExplorerFirstPageUnreadable => pick(
                lang,
                "Windows would not say whether the package is registered",
                "无法从 Windows 确认注册状态",
            ),
            Self::ExplorerFirstPageNoPackage => pick(
                lang,
                "folio.msix is not beside folio.exe",
                "folio.exe 旁边没有 folio.msix",
            ),

            // ── the `˅` profile menu ───────────────────────────────────────
            Self::ProfileHintDefault => pick(lang, "default", "默认"),
            // 「没找到」and not 「未安装」(user ruling 2026-08-29): all this
            // window did was look for a file and fail to find it. Whether the
            // program is installed somewhere it did not look is a claim it
            // cannot make, and 「未安装」 makes it.
            Self::ProfileHintUnavailable => pick(lang, "not installed", "没找到"),
            Self::ProfileHintCurrent => pick(lang, "current", "当前"),
            Self::ProfileFilesPane => pick(lang, "Files pane", "文件窗格"),
            Self::ProfileFilesPaneHint => pick(lang, "this tab", "本标签"),
            Self::ProfileRecentSection => pick(lang, "RECENTLY OPENED", "最近打开"),

            // ── the root menu ──────────────────────────────────────────────
            Self::RootSection => pick(lang, "OPEN FOLDER", "打开文件夹"),
            Self::RootBrowse => pick(lang, "Browse…", "浏览…"),
            Self::RootNoteHome => pick(lang, "home", "主目录"),
            Self::RootNoteTerminal => pick(lang, "a terminal is here", "终端在这里"),
            Self::RootNoteRecent => pick(lang, "recent", "最近打开"),
            Self::RootNoteParent => pick(lang, "parent", "上一级"),

            // ── what the user said to keep ─────────────────────────────────
            Self::PinnedSection => pick(lang, "PINNED", "已钉住"),

            // ── a file row's menu ──────────────────────────────────────────
            Self::FileMenuOpenPreview => pick(lang, "Open preview", "打开预览"),
            Self::FileMenuOpenDefaultApp => pick(lang, "Open in default app", "用系统默认程序打开"),
            Self::PreviewRailOpen => pick(lang, "Open", "打开"),
            Self::PreviewRailOpenTip => pick(lang, "Open and more", "打开等操作"),
            Self::PreviewCopyAddress => pick(lang, "Copy address", "复制地址"),
            Self::PreviewFlipToSource => pick(lang, "View source", "查看源码"),
            Self::VideoFormatCannotPlay => {
                pick(lang, "This format cannot be played", "此格式无法播放")
            }
            Self::VideoDidNotLoad => pick(
                lang,
                "This video did not finish loading",
                "此视频未能加载完成",
            ),
            Self::VideoPlayerDidNotStart => {
                pick(lang, "The video player did not start", "视频播放器未启动")
            }
            Self::VideoNoLength => pick(lang, "No length", "无时长"),
            Self::PreviewFlipToRendered => pick(lang, "View rendered", "查看渲染结果"),
            Self::PreviewFlipToPage => pick(lang, "View page", "查看页面"),
            Self::FileMenuCopyPath => pick(lang, "Copy path", "复制路径"),
            Self::FileMenuInsertPath => pick(lang, "Insert path into terminal", "把路径插入终端"),

            // ── the files tree ─────────────────────────────────────────────
            Self::FilesLoading => pick(lang, "Loading…", "载入中…"),
            Self::FilesEmpty => pick(lang, "Empty folder", "空文件夹"),
            Self::FilesUnrooted => pick(lang, "No folder opened", "未打开文件夹"),
            Self::FilesPermissionDenied => pick(lang, "Permission denied", "没有权限"),
            Self::FilesNotFound => pick(lang, "Folder not found", "文件夹不存在"),
            Self::FilesUnreadable => pick(lang, "Could not read folder", "无法读取文件夹"),
            Self::FilesFolderUnknown => pick(lang, "Folder unknown", "文件夹未知"),
            // "File Explorer" is a Windows product and has a Chinese name of its
            // own; using the English one here would send the reader looking for
            // something their Start menu does not have.
            Self::FilesRevealed => pick_platform(
                lang,
                platform,
                "Revealed in File Explorer",
                "已在文件资源管理器中显示",
                "Revealed in Finder",
                "已在访达中显示",
            ),

            // ── the preview pane ───────────────────────────────────────────
            // **The mark is a dashed underline, and both columns now say so**
            // (user ruling 2026-08-29). The English called it "dotted" and the
            // Chinese called it 带点线, while `dotted_underline_segments` lays
            // down a run of 2-logical-pixel bars separated by 2-logical-pixel
            // gaps under the text — a dash pattern, and a reader told to look
            // for dots is a reader looking for something that is not on the
            // screen. The Chinese is also the written form the rest of this
            // table is in: 点击 … 即可 …, not the clipped 点一条 … , 在这里 … .
            Self::PreviewEmptyState => pick(
                lang,
                "Click a path with a dashed underline to preview it here",
                "点击带虚线下划线的路径，即可在此预览",
            ),
            Self::PreviewRefusalType => pick(
                lang,
                "No preview for this file type",
                "这种文件类型没有预览",
            ),
            Self::PreviewRefusalBinary => pick(
                lang,
                "No preview: this looks like a binary file",
                "无法预览 —— 这看起来是二进制文件",
            ),
            Self::PreviewRefusalNetworkPath => pick(
                lang,
                "No preview: network paths are not read automatically",
                "无法预览 —— 网络路径不会自动读取",
            ),
            Self::PreviewRefusalPermissionDenied => pick(
                lang,
                "No preview: permission denied",
                "无法预览 —— 没有权限",
            ),
            Self::PreviewRefusalNotFound => {
                pick(lang, "No preview: file not found", "无法预览 —— 文件不存在")
            }
            Self::PreviewRefusalUnreadable => pick(
                lang,
                "No preview: could not read this file",
                "无法预览 —— 无法读取这个文件",
            ),
            Self::PreviewOpenExternally => pick(lang, "Open in default app", "用默认程序打开"),
            Self::PreviewOpened => pick(lang, "Opened \u{2713}", "已打开 \u{2713}"),
            // `64 KB` is a quantity, not a word.
            Self::PreviewTruncated => pick(lang, "Read-only · 64 KB", "只读 · 64 KB"),
            // The other half of the same question: truncation is about the end
            // of the file that is missing, this is about bytes in the middle of
            // it that would not read.
            Self::PreviewLossy => pick(
                lang,
                "Read-only · unreadable bytes",
                "只读 · 部分内容无法读取",
            ),
            // The file's actual size is substituted by the preview loader.
            Self::PreviewTooLargeToEdit => pick(lang, "Read-only · {size}", "只读 · {size}"),
            // The state first and the reason second, which is this strip's own
            // shape. 「画面太大」 and not 「文件太大」 because the fact is about a
            // frame and not about a file: a 2000-square animation is a few
            // megabytes on disk and sixteen decoded.
            Self::PreviewAnimationTooLarge => {
                pick(lang, "First frame · too large", "首帧 · 画面太大")
            }
            Self::PreviewAnimationFileTooLong => {
                pick(lang, "First frame · file too long", "首帧 · 文件太大")
            }
            Self::PreviewAnimationBroken => {
                pick(lang, "First frame · would not play", "首帧 · 无法播放")
            }
            Self::PreviewSaved => pick(lang, "Saved", "已保存"),
            Self::PreviewSavedOrdinarily => pick(
                lang,
                "Saved · this drive cannot replace a file in one step",
                "已保存 · 此磁盘不支持一步替换文件",
            ),
            Self::PreviewConflict => pick(
                lang,
                "Not saved · changed on disk · edits kept",
                "未保存 · 磁盘上已改动 · 编辑仍在",
            ),
            // Lower case and no full stop, because it is a clause fitted into
            // [`not_saved`] rather than a sentence.
            Self::PreviewNothingToSave => {
                pick(lang, "there is nothing to save", "没有要保存的内容")
            }
            Self::PreviewSaveNotStarted => {
                pick(lang, "the file could not be written", "文件无法写入")
            }
            Self::PreviewSaveTooLarge => {
                pick(lang, "it is larger than {limit}", "文件超过 {limit}")
            }
            Self::PreviewSaveLink => pick(
                lang,
                "the file is a link or has a second name",
                "文件是链接，或有第二个名称",
            ),
            Self::PreviewSaveNoExchange => pick(
                lang,
                "this drive cannot replace a file in one step",
                "此磁盘不支持一步替换文件",
            ),
            Self::PreviewSaveNameTaken => pick(
                lang,
                "a file beside it is in the way",
                "旁边有文件占用了所需的名称",
            ),
            Self::PreviewSaveUnread => pick(
                lang,
                "the file could not be read to check it",
                "无法读取文件进行核对",
            ),
            Self::PreviewSaveOnItsWay => pick(
                lang,
                "a save of it was still on its way to the disk",
                "上一次保存仍在写入磁盘",
            ),
            Self::PreviewSaveReloaded => pick(
                lang,
                "the file changed and you reloaded it",
                "文件已改动，你重新加载了它",
            ),
            Self::PreviewSaveUnlanded => pick(
                lang,
                "a version you saved was not written to the disk",
                "你保存的某个版本没有写入磁盘",
            ),
            Self::PreviewSaveTooMany => pick(
                lang,
                "too many saves are already on their way to the disk",
                "已有太多保存在等待写入磁盘",
            ),
            Self::RecoveredEditKept => pick(
                lang,
                "An unsaved edit was kept at {folder}",
                "一处未保存的编辑已保留在 {folder}",
            ),
            Self::RecoveredEditsKept => pick(
                lang,
                "{count} unsaved edits were kept at {folder}",
                "{count} 处未保存的编辑已保留在 {folder}",
            ),
            Self::SettingsFileKept => pick(
                lang,
                "{file} could not be read; the settings already in force were kept",
                "{file} 无法读取；保留了正在生效的设置",
            ),
            Self::KeybindingsFileKept => pick(
                lang,
                "{file} could not be read; the shortcuts already in force were kept",
                "{file} 无法读取；保留了正在生效的快捷键",
            ),
            Self::MergedProfileValue => pick(lang, "{profile}: {field}", "{profile}：{field}"),
            Self::MergedProfilesOrder => pick(lang, "Order of the profiles", "配置文件的顺序"),
            Self::MergedProfileHidden => pick(lang, "Hidden from the pickers", "从选择器中隐藏"),
            Self::SeatOverflowOne => pick(lang, "1 more does not fit", "还有 1 个放不下"),
            Self::SeatOverflowMany => {
                pick(lang, "{count} more do not fit", "还有 {count} 个放不下")
            }
            Self::PreviewFailedImageLoad => pick(
                lang,
                "Preview failed: image could not be loaded",
                "预览失败：图片无法载入",
            ),
            Self::PreviewFailedFileTooLarge => pick(
                lang,
                "Preview failed: this picture file is too large",
                "预览失败：图片文件过大",
            ),
            Self::PreviewFailedTooManyPixels => pick(
                lang,
                "Preview failed: this picture has too many pixels",
                "预览失败：图片像素过多",
            ),
            Self::PictureShownAt => pick(lang, "shown at", "显示为"),
            // **Not "image worker"** (user ruling 2026-08-29): the reader has
            // never met the thing that stopped, and naming it tells them
            // nothing they can act on. What is true and useful is that this
            // picture did not get drawn — which is the same sentence the line
            // above says about a picture that could not be read.
            Self::PreviewFailedImageWorker => pick(
                lang,
                "Preview failed: this image could not be drawn",
                "预览失败：无法绘制这张图片",
            ),
            Self::PreviewFailedSeatTooSmall => pick(
                lang,
                "Preview failed: the preview pane is too small",
                "预览失败：预览窗格太小",
            ),

            // ── the float and the folder trigger ───────────────────────────
            Self::FloatDock => pick(lang, "DOCK", "停靠"),
            Self::FloatTriggerTip => pick(lang, "Peek files here", "在这里速览文件"),

            // ── the restore prompt ─────────────────────────────────────────
            Self::RestoreTitle => pick(lang, "Reopen your other tabs?", "重新打开你的其他标签？"),
            // **Two facts and no aside** (user ruling, 2026-08-17: UI copy does
            // not editorialise). The sentence used to close on "— the output is
            // not ours to keep", which is the product explaining itself in the
            // first person about something it is not doing; what the reader has
            // to know is that the folders come back and the sessions are new,
            // and both of those are said before the clause began. The Chinese
            // loses the same clause and stops in the same place.
            Self::RestoreSub => pick(
                lang,
                "These were open when you last closed Folio. They come back in the \
                 folders you left them, as new shells.",
                "上次关闭 Folio 时它们还开着。它们会回到你离开时所在的目录，但都是新的会话。",
            ),
            Self::RestoreDecline => pick(lang, "No thanks", "不用了"),
            Self::RestoreAccept => pick(lang, "Restore", "恢复"),

            // ── the terminal's own status overlay ──────────────────────────
            Self::FilesProgramRefused => pick(
                lang,
                "The files column does not run programs",
                "文件树不会运行程序",
            ),
            Self::MathWorkerStopped => pick(
                lang,
                "Formula rendering stopped. The terminal is unaffected",
                "公式渲染已停止，终端输入输出不受影响。",
            ),
            Self::FilesWorkerStopped => pick(
                lang,
                "Directory reading stopped. The terminal is unaffected",
                "目录读取已停止，终端输入输出不受影响。",
            ),
            Self::PreviewWorkerStopped => pick(
                lang,
                "File preview reading stopped. The terminal is unaffected",
                "文件预览已停止，终端输入输出不受影响。",
            ),

            // ── the hyperlink overlay ──────────────────────────────────────
            Self::HyperlinkBlockedSuffix => pick(lang, " · blocked", " · 已拦截"),
            Self::HyperlinkBlocked => pick(lang, "blocked", "已拦截"),
            Self::HyperlinkInvalidSuffix => pick(lang, " · address invalid", " · 地址无效"),
            Self::HyperlinkInvalid => pick(lang, "address invalid", "地址无效"),
            Self::HyperlinkNoProgramSuffix => {
                pick(lang, " · no program to open it", " · 无程序可打开")
            }
            Self::HyperlinkNoProgram => pick(lang, "no program to open it", "无程序可打开"),
            Self::HandoffCouldNotRunSuffix => {
                pick(lang, " · the hand-off could not run", " · 未能交给系统打开")
            }
            Self::HandoffCouldNotRun => {
                pick(lang, "the hand-off could not run", "未能交给系统打开")
            }
            Self::HandoffsStoppedSuffix => {
                pick(lang, " · hand-offs have stopped", " · 已停止交给系统打开")
            }
            Self::HandoffsStopped => pick(lang, "hand-offs have stopped", "已停止交给系统打开"),
            Self::HandoffsTooManySuffix => pick(
                lang,
                " · too many hand-offs at once",
                " · 同时交给系统打开的项目太多",
            ),
            Self::HandoffsTooMany => pick(
                lang,
                "too many hand-offs at once",
                "同时交给系统打开的项目太多",
            ),
            Self::HandoffNotFoundSuffix => pick(lang, " · not found", " · 找不到"),
            Self::HandoffNotFound => pick(lang, "not found", "找不到"),
            Self::HandoffAccessDeniedSuffix => pick(lang, " · access denied", " · 拒绝访问"),
            Self::HandoffAccessDenied => pick(lang, "access denied", "拒绝访问"),
            Self::HandoffNotOpenedSuffix => pick(lang, " · not opened", " · 未打开"),
            Self::HandoffNotOpened => pick(lang, "not opened", "未打开"),

            // ── a drag's landing caption ───────────────────────────────────
            Self::DragSwapPanes => pick(lang, "Swap panes", "交换窗格"),
            Self::DragReplacePane => pick(lang, "Replace pane", "替换窗格"),

            // ── the files column's own switch ──────────────────────────────
            Self::FilesViewFiles => pick(lang, "Files", "文件"),
            // A program's name, and the same three letters in a Chinese window
            // as in an English one — `git` is already left untranslated inside
            // every sentence in this table for exactly this reason.
            Self::FilesViewGit => pick(lang, "Git", "Git"),

            // ── the Advanced disclosure and its Reset ──────────────────────
            Self::AdvancedGroup => pick(lang, "ADVANCED", "高级"),
            Self::ResetAdvanced => pick(lang, "Reset to defaults", "恢复默认值"),
            Self::AddScheme => pick(lang, "Add scheme…", "添加配色…"),
            Self::InstallFonts => pick(lang, "Install fonts…", "安装字体…"),
            Self::SchemeInUseBroken => pick(lang, "Colour scheme not reloaded", "配色未重新载入"),
            Self::SchemeInUseGone => pick(lang, "Colour scheme not found", "找不到配色"),
            Self::SchemeDeleted => pick(lang, "Colour scheme deleted", "配色已删除"),
            Self::BackgroundPictureRefused => {
                pick(lang, "Background picture not shown", "背景图未显示")
            }

            // ── the Profiles page (§7.1.6c-6) ──────────────────
            // 「配置文件」and not 「档案」(user ruling 2026-08-29): it is what the
            // Chinese Windows Terminal calls the same object, so a reader who
            // arrives from there reads one word for one thing. 「档案」 is a
            // record in a filing cabinet, which is what the row is not. Inside a
            // sentence the short form is 「这个配置」/「默认配置」 — the long noun
            // is the page's name, not a word to repeat four times a line.
            Self::NavProfiles => pick(lang, "Profiles", "配置文件"),
            Self::CategoryProfiles => pick(lang, "PROFILES", "配置文件"),
            Self::ProfilesDuplicate => pick(lang, "Duplicate", "复制"),
            Self::ProfilesEnableViaProfile => pick(lang, "Enable via $PROFILE", "经 $PROFILE 启用"),
            // Lower case, because it is a badge and not a heading: the type
            // raises it in the English and there is no case to raise in the
            // Chinese, which is the same ruling `CategoryGeneral` carries.
            Self::ProfilesBadgeDefault => pick(lang, "default", "默认"),
            Self::ProfilesBadgeDefaultAutomatic => pick(lang, "automatic default", "自动默认"),
            Self::ProfilesBadgeHidden => pick(lang, "hidden", "已隐藏"),
            // **The Chinese is short between its Latin tokens**, which is a
            // layout fact and not a style preference: a Chinese sentence has
            // spaces only around its Latin words, so a run of Han between two of
            // them is one piece the wrapper cannot break inside
            // (`crate::linebreak`). Both wordings are written to the width of
            // the column the rows' own sentences stand in.
            Self::ProfilesAgentInsideWsl => pick(
                lang,
                "An agent installed inside WSL can be started from the WSL profile, or from a new profile with program wsl.exe and arguments -e <command>",
                "安装在 WSL 中的 agent 可通过 WSL 配置文件启动，也可新建配置文件：程序为 wsl.exe，参数为 -e <命令>",
            ),
            // **The four capability sentences say what the reader gets, in the
            // reader's own words** (user ruling 2026-08-29). 「提示符标记」 was a
            // word-for-word rendering of "prompt marks" and named the wrong
            // thing — what gets marked is the command, not the prompt;
            // 「目录」 alone is any folder, and the one meant is the one the shell
            // is standing in; 「超链接」 is nobody's word for a link any more. The
            // list is commas all the way and 「与」 is gone: it is an inventory,
            // not a sentence with a last item.
            Self::CapFull => pick(
                lang,
                "Prompt marks, directory, exit codes and hyperlinks",
                "命令标记、当前目录、退出码、链接",
            ),
            Self::CapPowerShell => pick(
                lang,
                "Prompt marks, directory, exit codes and hyperlinks",
                "命令标记、当前目录、退出码、链接",
            ),
            Self::CapPowerShellNotProvided => pick(
                lang,
                "PowerShell integration is not provided for these arguments.",
                "自定义启动参数，不提供 PowerShell 整合。",
            ),
            Self::CapPowerShellViaProfile => pick(
                lang,
                "Prompt marks, directory, exit codes and hyperlinks, loaded via $PROFILE",
                "命令标记、当前目录、退出码、链接，经 $PROFILE 加载",
            ),
            Self::CapPowerShellPolicyChangeable => pick(
                lang,
                "PowerShell integration is not provided for these arguments. The execution policy blocks $PROFILE until one command is run.",
                "自定义启动参数，不提供 PowerShell 整合。执行策略阻止 $PROFILE，运行此命令即可。",
            ),
            Self::ProfilesCopyPolicyCommand => pick(
                lang,
                "Copy the execution policy command",
                "复制执行策略命令",
            ),
            Self::CapPowerShellPolicyManaged => pick(
                lang,
                "PowerShell integration is not provided for these arguments. Your organization's execution policy blocks $PROFILE.",
                "自定义启动参数，不提供 PowerShell 整合。组织的执行策略阻止 $PROFILE。",
            ),
            Self::CapPowerShellPolicyProcess => pick(
                lang,
                "PowerShell integration is not provided for these arguments. The execution policy set for this process blocks $PROFILE.",
                "自定义启动参数，不提供 PowerShell 整合。此进程的执行策略阻止 $PROFILE。",
            ),
            Self::CapPowerShellPolicyLocation => pick(
                lang,
                "PowerShell integration is not provided for these arguments. $PROFILE is stored where the execution policy may refuse it.",
                "自定义启动参数，不提供 PowerShell 整合。$PROFILE 所在位置可能被执行策略拒绝。",
            ),
            Self::CapPowerShellUndetermined => pick(
                lang,
                "PowerShell integration could not be determined for these arguments. Folio asks again when this page opens.",
                "自定义启动参数，PowerShell 整合状态未知。再次打开此页时重新检测。",
            ),
            Self::CapPowerShellCheckNotRun => pick(
                lang,
                "PowerShell integration could not be determined for these arguments: the check could not run. Folio asks again when this page opens.",
                "自定义启动参数，PowerShell 整合状态未知：检测未能运行。再次打开此页时重新检测。",
            ),
            Self::CapPowerShellConstrained => pick(
                lang,
                "PowerShell integration is not provided: this PowerShell runs in Constrained Language Mode.",
                "此 PowerShell 运行于 Constrained Language Mode，不提供 PowerShell 整合。",
            ),
            Self::CapWslBash => pick(
                lang,
                "Prompt marks, directory, exit codes and hyperlinks, on a bash or zsh login",
                "命令标记、当前目录、退出码、链接；登录 shell 为 bash 或 zsh 时生效",
            ),
            // Both halves moved on 2026-09-07, when `cmd` gained its prompt
            // marks; the Chinese is the Chinese writer's own.
            Self::CapCmd => pick(
                lang,
                "Prompt marks, directory and hyperlinks; no exit codes",
                "命令标记、当前目录、链接；不含退出码",
            ),
            // 「整合」 and not 「集成」 for `shell integration` throughout (user
            // ruling 2026-08-29): the notice strip above the pane already said
            // 「整合」, and one object may only have one name.
            Self::CapNone => pick(lang, "No shell integration", "无 shell 整合"),
            // 「表格」is what every Chinese markdown editor calls this object, so
            // the row reads as the same noun the reader already knows.
            Self::RowTables => pick(lang, "Tables", "表格"),
            // Says what Off does, which is the rule `DescFormulas` states: a
            // reader who does not see the word "text" will expect the table to
            // disappear rather than to go back to being the pipes it was
            // printed as.
            Self::DescTables => pick(
                lang,
                "Draws markdown tables in command output. Off, the pipe characters are shown as printed.",
                "绘制命令输出中的 Markdown 表格。关闭时按原样显示竖线字符。",
            ),
            // 「最大高度」is the row, and the sentence is the mock-up's own
            // (9941): it says what the cap *does* rather than what it forbids,
            // which is the difference between a cap a reader will reach for and
            // one they will assume truncates their output. It fits the 150px
            // sentence column the dialog gives every row, which the mock-up's
            // longer second version did not.
            Self::RowBlockMaxHeight => pick(lang, "Maximum height", "最大高度"),
            Self::DescBlockMaxHeight => pick(
                lang,
                "A rendered block taller than this scrolls inside itself instead of growing.",
                "高度超过此值的渲染块在块内滚动，不再增高。",
            ),
            Self::OptionBlockHeightNone => pick(lang, "No limit", "不限"),

            // ── the profile editor (§7.1.6c-6b) ────────────────
            Self::ProfilesEdit => pick(lang, "Edit", "编辑"),
            Self::ProfilesHide => pick(lang, "Hide", "隐藏"),
            Self::ProfilesShow => pick(lang, "Show", "显示"),
            Self::ProfilesDelete => pick(lang, "Delete", "删除"),
            Self::ProfilesSetDefault => pick(lang, "Set as default", "设为默认"),
            Self::ProfilesAlreadyDefault => pick(lang, "Already the default", "已是默认"),
            Self::ProfilesNew => pick(lang, "New profile", "新建配置文件"),
            Self::ProfilesRowName => pick(lang, "Name", "名称"),
            Self::ProfilesRowNameDesc => pick(
                lang,
                "The name this profile shows on tabs, in the profile picker and in this list.",
                "此配置文件在标签页、选择器与此列表中显示的名称。",
            ),
            Self::ProfilesRowProgram => pick(lang, "Program", "程序"),
            Self::ProfilesRowProgramDesc => pick(
                lang,
                "The program a new tab of this profile starts.",
                "使用此配置文件的新标签页启动的程序。",
            ),
            Self::ProfilesRowLogin => pick(lang, "Login shell", "登录 shell"),
            Self::ProfilesRowLoginDesc => pick(
                lang,
                "Starts the shell as a login shell. It reads your login files, such as .zprofile, first.",
                "以登录 shell 方式启动。启动时先读取登录文件，如 .zprofile。",
            ),
            Self::ProfilesProgramHasArguments => pick(
                lang,
                "Only the program goes here. Arguments have their own row.",
                "此处仅填写程序。参数请填在单独的一行。",
            ),
            Self::ProfilesRowStartingDir => pick(lang, "Starting directory", "起始目录"),
            Self::ProfilesRowStartingDirDesc => pick(
                lang,
                "The folder a new tab of this profile opens in.",
                "使用此配置文件的新标签页打开时所在的文件夹。",
            ),
            Self::ProfilesRowColour => pick(lang, "Colour", "颜色"),
            Self::ProfilesRowColourDesc => pick(
                lang,
                "The colour that marks this profile on tabs and in menus.",
                "在标签页与菜单中标示此配置文件的颜色。",
            ),
            Self::ProfilesInherit => pick(lang, "The current pane's folder", "当前窗格的文件夹"),
            Self::ProfilesHome => pick(lang, "Home", "主目录"),
            Self::ProfilesChooseFolder => pick(lang, "Choose a folder…", "选择文件夹…"),
            Self::ProfilesColourBlue => pick(lang, "Blue", "蓝"),
            Self::ProfilesColourTeal => pick(lang, "Teal", "青"),
            Self::ProfilesColourGreen => pick(lang, "Green", "绿"),
            Self::ProfilesColourAmber => pick(lang, "Amber", "琥珀"),
            Self::ProfilesColourRed => pick(lang, "Red", "红"),
            Self::ProfilesColourMagenta => pick(lang, "Magenta", "品红"),
            Self::ProfilesColourViolet => pick(lang, "Violet", "紫"),
            Self::ProfilesColourSlate => pick(lang, "Slate", "灰蓝"),
            Self::ProfilesColourInherited => pick(lang, "Inherited", "沿用"),
            Self::ProfilesColourFixed => pick(lang, "Its own", "自带"),
            Self::ProfilesRowArgs => pick(lang, "Arguments", "参数"),
            Self::ProfilesRowArgsDesc => pick(
                lang,
                "Passed to the program when the session starts. Spaces separate arguments; double quotes group them. e.g. -NoExit -File D:\\me\\start.ps1",
                "会话启动时传给程序。参数以空格分隔，双引号内视为一个参数。例：-NoExit -File D:\\me\\start.ps1",
            ),
            Self::ProfilesRowEnv => pick(lang, "Environment", "环境变量"),
            Self::ProfilesRowEnvDesc => pick(
                lang,
                "Set for every session this profile starts, over what Folio sets itself.",
                "应用于此配置文件启动的每个会话，覆盖 Folio 设置的同名变量。",
            ),
            Self::ProfilesRowHyperlink => pick(lang, "Force hyperlinks", "强制链接"),
            Self::ProfilesRowHyperlinkDesc => pick(
                lang,
                "Sets FORCE_HYPERLINK, which programs read before printing a link.",
                "设置 FORCE_HYPERLINK 环境变量，程序输出链接前会读取该变量。",
            ),
            Self::ProfilesRowIntegration => pick(lang, "Shell integration", "Shell 整合"),
            Self::ProfilesEnvAdd => pick(lang, "Add", "添加"),
            Self::ProfilesEnvName => pick(lang, "Name", "名称"),
            Self::ProfilesEnvValue => pick(lang, "Value", "值"),
            Self::ProfilesEnvPerPane => pick(lang, "Set per pane", "每个窗格各自设定"),
            Self::ProfilesAuto => pick(lang, "Auto", "自动"),
            Self::ProfilesOn => pick(lang, "On", "开"),
            Self::ProfilesOff => pick(lang, "Off", "关"),
            Self::ProfilesRestoreAll => pick(lang, "Restore all defaults", "全部恢复默认"),
            Self::ProfilesDeleteBtn => pick(lang, "Delete profile", "删除配置文件"),
            Self::ProfilesBrowse => pick(lang, "Browse…", "浏览…"),
            Self::ProfilesCannotHideDefault => pick(
                lang,
                "The default profile stays in the picker",
                "默认配置文件始终显示在选择器中",
            ),
            Self::ProfilesCannotHideFallback => pick(
                lang,
                "Folio falls back to this profile when another cannot start",
                "其他配置文件无法启动时，Folio 改用此配置文件",
            ),
            Self::ProfilesNameBlank => pick(lang, "A profile needs a name", "配置文件名称不能为空"),
            Self::ProfilesNameTaken => pick(
                lang,
                "Another profile is already called this",
                "该名称已被其他配置文件使用",
            ),
            Self::ProfilesUndo => pick(lang, "Undo", "撤销"),

            // ── §7.1.6c-6c ─────────────────────────────────────────────────
            Self::ProfilesIntegrationPowerShell => {
                pick(lang, "PowerShell script", "PowerShell 脚本")
            }
            Self::ProfilesIntegrationBash => pick(lang, "Bash init file", "Bash 初始文件"),
            // Named after the mechanism and not after the shell, which is the
            // ruling the rest of this list follows: what a reader picks here is
            // the door, and zsh's door is the directory it reads its startup
            // files out of.
            Self::ProfilesIntegrationZsh => pick(lang, "Zsh startup directory", "Zsh 启动目录"),
            Self::ProfilesIntegrationCmd => pick(lang, "Command Prompt", "命令提示符"),
            Self::ProfilesIntegrationNone => pick(lang, "None", "无"),
            Self::CapFullNoLinks => pick(
                lang,
                "Prompt marks, directory and exit codes; no hyperlinks",
                "命令标记、当前目录、退出码；不含链接",
            ),
            Self::CapPowerShellNoLinks => pick(
                lang,
                "Prompt marks, directory and exit codes; no hyperlinks",
                "命令标记、当前目录、退出码；不含链接",
            ),
            Self::CapWslBashNoLinks => pick(
                lang,
                "Prompt marks, directory and exit codes on a bash or zsh login; no hyperlinks",
                "登录 shell 为 bash 或 zsh 时提供命令标记、当前目录、退出码；不含链接",
            ),
            // Same edit, same day.
            Self::CapCmdNoLinks => pick(
                lang,
                "Prompt marks and directory; no exit codes, no hyperlinks",
                "命令标记、当前目录；不含退出码与链接",
            ),
            // The mock-up's own wording for this row (`.pf-view[data-view=edit]`,
            // the `Shell integration` line), which says what is lost and then
            // says the one thing that is not.
            Self::CapNoneLong => pick(
                lang,
                "No prompt marks, no directory, no exit codes. Hyperlinks still work",
                "不含命令标记、当前目录与退出码。链接照常可用",
            ),
            Self::CapNoneLongNoLinks => pick(
                lang,
                "No prompt marks, no directory, no exit codes, no hyperlinks",
                "不含命令标记、当前目录、退出码与链接",
            ),

            // ── the Shortcuts page ─────────────────────────────────────────
            Self::ShortcutGotoTab1 => pick(lang, "Go to tab 1", "转到标签 1"),
            Self::ShortcutGotoTab2 => pick(lang, "Go to tab 2", "转到标签 2"),
            Self::ShortcutGotoTab3 => pick(lang, "Go to tab 3", "转到标签 3"),
            Self::ShortcutGotoTab4 => pick(lang, "Go to tab 4", "转到标签 4"),
            Self::ShortcutGotoTab5 => pick(lang, "Go to tab 5", "转到标签 5"),
            Self::ShortcutGotoTab6 => pick(lang, "Go to tab 6", "转到标签 6"),
            Self::ShortcutGotoTab7 => pick(lang, "Go to tab 7", "转到标签 7"),
            Self::ShortcutGotoTab8 => pick(lang, "Go to tab 8", "转到标签 8"),
            Self::ShortcutGotoTab9 => pick(lang, "Go to tab 9", "转到标签 9"),
            Self::ShortcutNextTab => pick(lang, "Next tab", "下一个标签"),
            Self::ShortcutPrevTab => pick(lang, "Previous tab", "上一个标签"),
            Self::ShortcutReopenClosed => {
                pick(lang, "Reopen the last closed tab", "重新打开最近关闭的标签")
            }
            Self::ShortcutJumpAttention => pick(
                lang,
                "Jump to the longest waiting pane",
                "跳到等待最久的窗格",
            ),
            Self::ShortcutCommandPalette => pick(lang, "Command palette", "搜索面板"),
            Self::PaletteFieldPlaceholder => pick(
                lang,
                "Type a pane, a command, a file or a setting…",
                "输入窗格、命令、文件或设置…",
            ),
            Self::PaletteSectionActions => pick(lang, "Actions", "动作"),
            Self::PaletteSectionPlaces => pick(lang, "Tabs and panes", "标签与窗格"),
            Self::PaletteSectionCommands => pick(lang, "Commands", "命令"),
            Self::PaletteSectionFiles => pick(lang, "Files", "文件"),
            Self::PaletteSectionSettings => pick(lang, "Settings", "设置"),
            Self::PaletteIndexing => pick(lang, "Indexing…", "正在索引…"),
            Self::PaletteFilesTruncated => pick(
                lang,
                "This folder holds more files than are indexed",
                "这个文件夹的文件多过已索引的数量",
            ),
            Self::PaletteNoMatches => pick(lang, "Nothing matches", "没有匹配"),
            Self::ShortcutSplitHorizontal => pick(lang, "Split horizontally", "横向拆分"),
            Self::ShortcutSplitVertical => pick(lang, "Split vertically", "竖向拆分"),
            Self::ShortcutDuplicatePaneSplit => {
                pick(lang, "Duplicate pane into a split", "复制窗格并拆分")
            }
            Self::ShortcutFilesPane => pick(lang, "Files column", "文件列"),
            Self::ShortcutGitPage => pick(lang, "Show Git in the files column", "文件列切到 Git"),
            Self::ShortcutSavePreview => pick(lang, "Save the open document", "保存打开的文档"),
            Self::ShortcutUndoPreview => pick(lang, "Undo the last edit", "撤销上次改动"),
            Self::ShortcutRedoPreview => pick(lang, "Redo the last edit", "重做上次改动"),
            Self::ShortcutPrevCommandMark => pick(lang, "Previous command", "上一条命令"),
            Self::ShortcutNextCommandMark => pick(lang, "Next command", "下一条命令"),
            // **"in this pane" since 2026-08-22**, and the row's scope is why:
            // the capsule has two hosts now (§7.7 ②) and a title naming one of
            // them would be a shortcut page telling a reader the key does not
            // work where it does. It names the surface both hosts are — a pane.
            Self::ShortcutOpenSearch => pick(lang, "Find in this pane", "在本窗格中查找"),
            Self::ShortcutNextMatch => pick(lang, "Next match", "下一处匹配"),
            Self::ShortcutPrevMatch => pick(lang, "Previous match", "上一处匹配"),
            Self::ShortcutSummonPip1 => pick(lang, "Summon picture in picture 1", "唤出画中画 1"),
            Self::ShortcutSummonPip2 => pick(lang, "Summon picture in picture 2", "唤出画中画 2"),
            Self::ShortcutSummonPip3 => pick(lang, "Summon picture in picture 3", "唤出画中画 3"),
            Self::ShortcutSummonPip4 => pick(lang, "Summon picture in picture 4", "唤出画中画 4"),
            Self::ShortcutFamilyGotoTab => pick(lang, "Go to tab 1–9", "转到标签 1–9"),
            Self::ShortcutScopePreview => pick(lang, "In a preview", "在预览中"),
            Self::ShortcutScopeTerminalPrimary => {
                pick(lang, "On a terminal's own scrollback", "在终端回滚区中")
            }
            Self::ShortcutScopeSearchOpen => pick(lang, "While the search is open", "查找打开时"),
            Self::ShortcutNotePending => {
                pick(lang, "This feature is not built yet", "此功能尚未实现")
            }
            Self::ShortcutNoteOnePerMember => {
                pick(lang, "One chord for each", "各项分别设置快捷键")
            }
            Self::ShortcutNoteNoneAssigned => pick(
                lang,
                "One chord for each; none is set yet",
                "各项分别设置快捷键；目前均未设置",
            ),
            Self::ShortcutNoteSomeUnassigned => pick(
                lang,
                "One chord for each; some are not set yet",
                "各项分别设置快捷键；部分尚未设置",
            ),
            Self::ShortcutNoteShell => pick(lang, "shell", "终端键"),
            Self::ShortcutUnbound => pick(lang, "Not set", "未设置"),
            Self::ShortcutReservedMoveFocus => {
                pick(lang, "Move the focus between panes", "在窗格之间移动焦点")
            }
            Self::ShortcutReservedResizePane => pick(lang, "Resize a pane", "调整窗格大小"),
            Self::ShortcutReservedAltArrow => pick(
                lang,
                "Reserved: readline reads {modifier}+arrow as word movement",
                "保留：readline 将 {modifier}+方向键用于按词移动",
            ),
            Self::ShortcutHintAltGrZone => pick(
                lang,
                "Ctrl+Alt is reserved for AltGr keyboards",
                "Ctrl+Alt 保留给 AltGr 键盘",
            ),
            // **The three keys are named, so they have to be the ones on the
            // reader’s own keyboard** (§13.32 ②). `Win` is a keycap that does
            // not exist on a Mac, and the two that do are spelled the way that
            // platform spells them.
            Self::ShortcutHintGlobalNeedsModifier => pick_platform(
                lang,
                platform,
                "A desktop-wide key needs Ctrl, Alt or Win",
                "全局快捷键需要 Ctrl、Alt 或 Win",
                "A desktop-wide key needs Control, Option or Command",
                "全局快捷键需要 Control、Option 或 Command",
            ),

            // ── the Git page ───────────────────────────────────────────────
            Self::GitNotARepository => pick(lang, "Not a git repository", "这里不是 git 仓库"),
            Self::GitReading => pick(lang, "Reading the repository…", "正在读取仓库…"),
            Self::GitToastTitle => pick(lang, "Git", "Git"),
            Self::GitUnborn => pick(lang, "no commits yet", "还没有提交"),
            Self::GitDetached => pick(lang, "detached HEAD", "HEAD 已分离"),
            Self::GitLoadMore => pick(lang, "Load more", "加载更多"),
            Self::GitCommitNoFiles => pick(
                lang,
                "No files against the first parent",
                "对照第一个父提交没有文件",
            ),
            Self::GitGroupStaged => pick(lang, "STAGED", "已暂存"),
            Self::GitGroupChanges => pick(lang, "CHANGES", "已改动"),
            Self::GitGroupUntracked => pick(lang, "UNTRACKED", "未跟踪"),
            Self::GitGroupStagedTip => pick(
                lang,
                "What the next git commit will ship",
                "已为下一次提交打包 —— 'git commit' 提交的正是这些",
            ),
            Self::GitGroupChangesTip => pick(lang, "Edited but not staged yet", "已改，但还没打包"),
            Self::GitGroupUntrackedTip => pick(
                lang,
                "Not in the repository yet. git does not track these",
                "还不在仓库里 —— git 没有盯着这些",
            ),
            // ── what a status is, in words (T-GIT-STATUS-WORDS) ────────────
            Self::GitStatusModified => pick(lang, "Modified", "已修改"),
            Self::GitStatusTypeChanged => pick(lang, "Type changed", "类型已变"),
            Self::GitStatusAdded => pick(lang, "Added", "已添加"),
            Self::GitStatusDeleted => pick(lang, "Deleted", "已删除"),
            Self::GitStatusRenamed => pick(lang, "Renamed", "已重命名"),
            Self::GitStatusCopied => pick(lang, "Copied", "已复制"),
            Self::GitStatusUntracked => pick(lang, "Untracked", "未跟踪"),
            Self::GitStatusIgnored => pick(lang, "Ignored", "已忽略"),
            Self::GitStatusSinceModified => pick(lang, "modified since", "之后又修改了"),
            Self::GitStatusSinceTypeChanged => pick(lang, "type changed since", "之后类型又变了"),
            Self::GitStatusSinceAdded => pick(lang, "added since", "之后又添加了"),
            Self::GitStatusSinceDeleted => pick(lang, "deleted since", "之后删除了"),
            Self::GitStatusSinceRenamed => pick(lang, "renamed since", "之后重命名了"),
            Self::GitStatusSinceCopied => pick(lang, "copied since", "之后又复制了"),
            Self::GitStatusConflict => pick(lang, "Conflict", "冲突"),
            Self::GitStatusConflictBothModified => {
                pick(lang, "Conflict (both modified)", "冲突（双方修改）")
            }
            Self::GitStatusConflictBothAdded => {
                pick(lang, "Conflict (added by both)", "冲突（双方添加）")
            }
            Self::GitStatusConflictBothDeleted => {
                pick(lang, "Conflict (deleted by both)", "冲突（双方删除）")
            }
            Self::GitStatusConflictAddedByYou => {
                pick(lang, "Conflict (added by you)", "冲突（你添加）")
            }
            Self::GitStatusConflictAddedByThem => {
                pick(lang, "Conflict (added by them)", "冲突（对方添加）")
            }
            Self::GitStatusConflictDeletedByYou => {
                pick(lang, "Conflict (deleted by you)", "冲突（你删除）")
            }
            Self::GitStatusConflictDeletedByThem => {
                pick(lang, "Conflict (deleted by them)", "冲突（对方删除）")
            }
            Self::GitBranchesHeading => pick(lang, "BRANCHES", "分支"),
            Self::GitRemotesHeading => pick(lang, "REMOTES", "远程"),
            Self::GitRemotesTipShut => pick(
                lang,
                "Branches on remotes. Click to show them",
                "远程上的分支 —— 点一下展开",
            ),
            Self::GitRemotesTipOpen => pick(
                lang,
                "Branches on remotes. Click to hide them",
                "远程上的分支 —— 点一下收起",
            ),
            Self::GitCommitsHeading => pick(lang, "COMMITS", "提交"),
            Self::GitRefreshTip => pick(lang, "Read the repository again", "再读一次仓库"),
            Self::GitActStage => pick(lang, "Stage", "暂存"),
            Self::GitActUnstage => pick(lang, "Unstage", "取消暂存"),
            Self::GitActDeleteFile => pick(lang, "Delete this file", "删除这个文件"),
            Self::GitActDiscardChanges => pick(lang, "Discard changes", "丢弃改动"),
            Self::GitActStageAll => pick(lang, "Stage all", "全部暂存"),
            Self::GitActUnstageAll => pick(lang, "Unstage all", "全部取消暂存"),
            Self::GitActLoadMore => pick(lang, "Load fifty more commits", "再加载五十条提交"),
            Self::GitActOpenGraph => pick(lang, "Open the full commit graph", "打开完整的提交图"),
            Self::GitNoCommits => pick(lang, "No commits yet", "还没有提交"),
            Self::GitFaultTimedOut => pick(
                lang,
                "git did not answer and was stopped",
                "git 没有回答，已被停止",
            ),
            Self::GitNotRunFull => pick(
                lang,
                "Too many git actions are waiting in this repository; this one was not run",
                "此仓库中等待的 git 操作过多，这一项未执行",
            ),
            Self::GitNotRunWorkerGone => pick(
                lang,
                "Git actions in this repository stopped; this one was not run",
                "此仓库的 git 操作已停止，这一项未执行",
            ),
            Self::GitNotRunNotStarted => pick(
                lang,
                "Folio could not start this git action",
                "Folio 无法启动这项 git 操作",
            ),
            Self::GitUnfinished => pick(
                lang,
                "Folio could not finish this git action; the page was read again",
                "Folio 未能完成这项 git 操作，已重新读取此页",
            ),
            Self::GitWorkerStopped => pick(
                lang,
                "Git reading stopped. The terminal is unaffected",
                "git 读取已停止，终端输入输出不受影响。",
            ),
            // **The file that is missing and the thing that installs it are
            // both platform facts** (§13.32 ②): the program is `git.exe` on one
            // machine and `git` on the other, and what a reader installs to get
            // it is a separate download there and the command line tools here.
            Self::GitNotFound => pick_platform(
                lang,
                platform,
                "git.exe was not found. Install Git for Windows to use this page",
                "这台机器上找不到 git.exe —— 装上 Git for Windows 才能用这个页面",
                "git was not found. Install the Xcode command line tools to use this page",
                "这台机器上找不到 git —— 装上 Xcode 命令行工具才能用这个页面",
            ),

            // ── the commit graph ───────────────────────────────────────────
            Self::GraphMetaParents => pick(lang, "parents: ", "父提交："),
            Self::GraphMetaCommittedBy => pick(lang, "committed by ", "提交者："),
            Self::GraphCompareWorkingTree => pick(lang, "working tree", "工作区"),
            Self::GraphHeadingGraph => pick(lang, "GRAPH", "图"),
            Self::GraphHeadingDescription => pick(lang, "DESCRIPTION", "说明"),
            Self::GraphHeadingAuthor => pick(lang, "AUTHOR", "作者"),
            Self::GraphHeadingDate => pick(lang, "DATE", "日期"),
            Self::GraphHeadingCommit => pick(lang, "COMMIT", "提交"),
            Self::GraphUncommitted => pick(lang, "Uncommitted changes", "未提交的改动"),
            Self::GraphUncommittedTime => pick(lang, "now", "现在"),
            Self::GraphSearchPlaceholder => pick(lang, "Search commits", "搜索提交"),
            Self::GraphSearchNone => pick(lang, "no matches", "没有匹配"),
            Self::GraphFilterAll => pick(lang, "All branches", "全部分支"),
            Self::GraphToolFilterTip => pick(
                lang,
                "Which branches this graph is of",
                "这张图画的是哪些分支",
            ),
            Self::GraphToolSearchTip => pick(
                lang,
                "Search commits by message, author or hash",
                "按信息、作者或哈希搜索提交",
            ),
            Self::GraphToolSearchClearTip => pick(lang, "Clear the search", "清空搜索"),
            Self::GraphFileBinary => pick(
                lang,
                "Binary. git counts no lines here",
                "二进制 —— git 在这里没有行可数",
            ),
            Self::GraphMergeCommit => pick(
                lang,
                "Merge commit. Another branch's history joins here",
                "合并提交 —— 另一个分支的历史在这里并入",
            ),
            Self::GraphDoubleClickCheckout => pick(
                lang,
                "Double-click to check this commit out",
                "双击检出这个提交",
            ),
            Self::GraphClickToList => pick(lang, "Click to list them", "点一下列出它们"),

            // ── the command rail's glance card ─────────────────────────────
            Self::RailPeekEmptyCommand => pick(lang, "command", "命令"),
            Self::RailPeekEmptyLine => pick(lang, "line", "行"),
            Self::RailPeekAtPrompt => pick(lang, "at the prompt", "等待输入"),

            // ── the search capsule ─────────────────────────────────────────
            Self::SearchPlaceholder => pick(lang, "Find", "查找"),
            Self::SearchTipCase => pick(lang, "Match case", "区分大小写"),
            Self::SearchTipWord => pick(lang, "Whole word", "全词匹配"),
            Self::SearchTipRegex => pick(lang, "Regular expression", "正则表达式"),
            Self::SearchTipPrevious => pick(
                lang,
                "Previous match (Shift+Enter)",
                "上一处匹配 (Shift+Enter)",
            ),
            Self::SearchTipNext => pick(lang, "Next match (Enter)", "下一处匹配 (Enter)"),
            Self::SearchTipClose => pick(lang, "Close (Esc)", "关闭 (Esc)"),

            // ── the terminal's right-click menu ────────────────────────────
            Self::TermMenuCopy => pick(lang, "Copy", "复制"),
            Self::TermMenuPaste => pick(lang, "Paste", "粘贴"),
            Self::TermMenuSelectAll => pick(lang, "Select all", "全选"),
            Self::TermMenuFind => pick(lang, "Find…", "查找…"),
            Self::TermMenuClearScreen => pick(lang, "Clear screen", "清屏"),
            Self::TermMenuClearScrollback => pick(lang, "Clear scrollback…", "清除回滚…"),
            Self::TermMenuShellAgain => pick(lang, "Restart shell…", "重启 shell…"),

            // ── the system's own menus and dialogs ─────────────────────────
            Self::FormulaMenuCopyLatex => pick_platform(
                lang,
                platform,
                "Copy LaTeX",
                "复制 LaTeX",
                "Copy LaTeX",
                "复制 LaTeX",
            ),
            Self::ImageFileType => {
                pick_platform(lang, platform, "Images", "图片", "Images", "图片")
            }

            // ── the pane's `⌄` menu ────────────────────────────────────────
            Self::PaneMenuSplitWith => pick(lang, "Split with", "拆分并运行"),
            Self::PaneMenuNewInFolder => {
                pick(lang, "New terminal in folder…", "在文件夹里新建终端…")
            }
            Self::PaneMenuDuplicate => pick(lang, "Duplicate pane", "复制窗格"),
            Self::PaneMenuMoveToNewTab => pick(lang, "Move pane to new tab", "把窗格移到新标签"),
            Self::ResetTerminalModes => pick(lang, "Reset terminal modes", "重置终端模式"),
            Self::PaneMenuSplitCaption => pick(lang, "SPLIT", "拆分"),
            Self::ClosePane => pick(lang, "Close pane", "关闭窗格"),
            Self::PaneChevronTip => pick(lang, "Split and more", "拆分等操作"),

            // ── a git row's menu and the branch filter ─────────────────────
            Self::GitMenuCheckout => pick(lang, "Checkout", "检出"),
            Self::GitMenuCreateBranch => pick(lang, "Create branch here…", "在这里新建分支…"),
            Self::GitMenuCreateTag => pick(lang, "Add tag here…", "在这里加标签…"),
            Self::GitMenuRename => pick(lang, "Rename…", "重命名…"),
            Self::GitMenuDeleteTag => pick(lang, "Delete tag", "删除标签"),
            Self::GitMenuCheckoutTracking => {
                pick(lang, "Checkout as local branch", "检出为本地分支")
            }
            Self::GitMenuOpenDiff => pick(lang, "Open diff", "打开差异"),
            // **Finder off Windows** (§13.32 ②). `Explorer` is the name of a
            // program on this machine and `Finder` is the name of the program on
            // that one; a verb naming the wrong one sends the reader looking for
            // something their machine has not got, which is the reason this
            // entry already gives for keeping the Latin name at all.
            Self::MenuRevealInExplorer => pick_platform(
                lang,
                platform,
                "Reveal in Explorer",
                "在资源管理器中显示",
                "Reveal in Finder",
                "在访达中显示",
            ),
            Self::GitMenuCopyHash => pick(lang, "Copy hash", "复制哈希"),
            Self::GitMenuCopySubject => pick(lang, "Copy subject", "复制标题"),
            Self::GitMenuCopyName => pick(lang, "Copy name", "复制名称"),
            Self::GitMenuCompareSelected => pick(lang, "Compare with selected", "与选中的比较"),
            Self::GitMenuCompareWorking => pick(lang, "Compare with working tree", "与工作区比较"),
            Self::GitFilterShowRemotes => pick(lang, "Show remote branches", "显示远程分支"),
            Self::GitFilterShowTags => pick(lang, "Show tags", "显示标签"),
            Self::GitPromptBranchName => pick(lang, "Branch name", "分支名"),
            Self::GitPromptTagName => pick(lang, "Tag name", "标签名"),
            Self::GitPromptNewName => pick(lang, "New name", "新名称"),

            // ── the confirmation gate ──────────────────────────────────────
            Self::GateDiscard => pick(lang, "Discard", "放弃"),
            Self::GateCancel => pick(lang, "Cancel", "取消"),
            Self::GateDelete => pick(lang, "Delete", "删除"),
            Self::GateClear => pick(lang, "Clear", "清除"),
            Self::GateTitleUnsaved => pick(lang, "Discard unsaved changes?", "放弃未保存的改动？"),
            Self::GateSaveStillOnItsWay => pick(
                lang,
                "A save is still on its way to the disk.",
                "仍有一次保存正在写入磁盘。",
            ),
            Self::GateTitleSaveNotLanded => pick(
                lang,
                "A save has not reached the disk. Close anyway?",
                "有一次保存尚未写入磁盘。仍要关闭？",
            ),
            Self::GateTitleGitDiscard => pick(lang, "Discard changes?", "放弃改动？"),
            Self::GateTitleGitDelete => pick(lang, "Delete this file?", "删除这个文件？"),
            Self::GateTitleGitDeleteBranch => pick(lang, "Delete this branch?", "删除这个分支？"),
            Self::GateTitleGitDeleteTag => pick(lang, "Delete this tag?", "删除这个标签？"),
            Self::GateTitleClearScrollback => pick(lang, "Clear scrollback?", "清除回滚？"),

            // ── a ref name the field refuses ───────────────────────────────
            Self::RefNameEmpty => pick(lang, "A name is needed.", "需要一个名字。"),
            Self::RefNameSpace => pick(lang, "No spaces.", "不能有空格。"),
            Self::RefNameRange => pick(lang, "No `..`.", "不能有 `..`。"),
            Self::RefNameReserved => pick(lang, "None of ~ ^ : ? * [ \\", "不能有 ~ ^ : ? * [ \\"),
            Self::RefNameDash => pick(lang, "Cannot start with `-`.", "不能以 `-` 开头。"),
            Self::RefNameLock => pick(lang, "Cannot end with `.lock`.", "不能以 `.lock` 结尾。"),
            Self::RefNameShape => pick(
                lang,
                "git will not accept this name.",
                "git 不会接受这个名字。",
            ),

            // ── the file peek card and the diff document ───────────────────
            Self::PeekUnknown => pick(
                lang,
                "No preview: binary or unrecognised type.",
                "无法预览 —— 二进制或无法识别的类型。",
            ),
            Self::PeekFileGone => pick(lang, "The file is no longer there.", "文件已不存在。"),
            // A statement of what the row does. The card has no engine, so it
            // cannot show the page; what it can do is stop saying the opposite.
            Self::PeekOpensAsPage => pick(lang, "Opens as a page.", "打开为页面。"),

            // ── quitting (multiwindow slice E2) ────────────────────────────
            Self::ShortcutQuit => pick(lang, "Quit", "退出"),
            Self::QuitTitle => pick(
                lang,
                "Save changes before quitting?",
                "退出前保存这些改动？",
            ),
            // **`all`, on both of the exit card's affirmative buttons** (user
            // ruling 2026-08-25, B1). The card lists files, one per line; a
            // button reading `Save` over four of them leaves a reader to work
            // out whether it means all four or the one they are looking at.
            Self::QuitSave => pick(lang, "Save all", "全部保存"),
            // **The running-work card** (0.4.10 plan row 87, part 87e; the coordinator's items 14
            // and 16 of 2026-11-14, R4 and R6 of 2026-11-19). Whole sentences by shape, so that the
            // Chinese is written sentence by sentence: in its own order, the consequence first and
            // what runs as its object, so that no pronoun stands for "it" / "them"; counts in
            // digits, one included, so that a card naming 1 agent and 3 commands reads alike
            // (Chinese pass 5). The buttons are the short verbs; Cancel is `GateCancel`'s 取消.
            Self::QuitRunningTitle => pick(lang, "Quit Folio?", "退出 Folio？"),
            Self::QuitRestartTitle => pick(lang, "Restart Folio?", "重启 Folio？"),
            Self::QuitRunningQuit => pick(lang, "Quit", "退出"),
            Self::QuitRunningRestart => pick(lang, "Restart", "重启"),
            Self::QuitRunningAgent => pick(
                lang,
                "An agent is working; quitting ends it.",
                "退出会结束正在工作的 1 个 agent。",
            ),
            Self::QuitRunningAgents => pick(
                lang,
                "{agents} agents are working; quitting ends them.",
                "退出会结束正在工作的 {agents} 个 agent。",
            ),
            Self::QuitRunningCommand => pick(
                lang,
                "A command is running; quitting ends it.",
                "退出会结束正在运行的 1 条命令。",
            ),
            Self::QuitRunningCommands => pick(
                lang,
                "{commands} commands are running; quitting ends them.",
                "退出会结束正在运行的 {commands} 条命令。",
            ),
            Self::QuitRunningAgentCommand => pick(
                lang,
                "An agent is working and a command is running; quitting ends them.",
                "退出会结束正在工作的 1 个 agent 和正在运行的 1 条命令。",
            ),
            Self::QuitRunningAgentCommands => pick(
                lang,
                "An agent is working and {commands} commands are running; quitting ends them.",
                "退出会结束正在工作的 1 个 agent 和正在运行的 {commands} 条命令。",
            ),
            Self::QuitRunningAgentsCommand => pick(
                lang,
                "{agents} agents are working and a command is running; quitting ends them.",
                "退出会结束正在工作的 {agents} 个 agent 和正在运行的 1 条命令。",
            ),
            Self::QuitRunningAgentsCommands => pick(
                lang,
                "{agents} agents are working and {commands} commands are running; quitting ends \
                 them.",
                "退出会结束正在工作的 {agents} 个 agent 和正在运行的 {commands} 条命令。",
            ),
            Self::QuitSessionNotWritten => pick(
                lang,
                "session.json could not be written. Nothing was closed.",
                "session.json 写入失败。没有关闭任何窗口。",
            ),
            Self::ShutdownSavingWork => pick(lang, "Saving your work", "正在保存你的工作"),
            Self::QuitDocumentsNotSaved => {
                pick(lang, "{files} could not be saved.", "无法保存 {files}。")
            }
            Self::QuitSaveOnItsWay => pick(
                lang,
                "Still on its way to the disk: {names}",
                "仍在写入磁盘：{names}",
            ),
            Self::QuitLeaveWithoutChange => {
                pick(lang, "Leave without this change", "放弃这项更改并退出")
            }
            Self::StoppedChangeLost => pick(
                lang,
                "Folio stopped. A change to {file} could not be kept.",
                "Folio 已停止。对 {file} 的一项更改未能保留。",
            ),
            Self::StoppedChangesLost => pick(
                lang,
                "Folio stopped. Changes to {files} could not be kept.",
                "Folio 已停止。对 {files} 的更改未能保留。",
            ),
            Self::ListSeparator => pick(lang, ", ", "、"),
            Self::ListLast => pick(lang, "{names} and {last}", "{names} 和 {last}"),
            Self::ListMore => pick(
                lang,
                "{names} and {count} more",
                "{names} 以及另外 {count} 个",
            ),
            Self::MergeFileLine => pick(lang, "{file}: {clauses}.", "{file}：{clauses}。"),
            Self::MergeFromDisk => pick(lang, "{names} came from disk", "{names} 取自磁盘"),
            Self::MergeNotApplied => pick(lang, "{names} not applied", "{names} 未生效"),
            Self::MergeClauseSeparator => pick(lang, "; ", "；"),

            // ── the preview pane's lock (§7.7 ⑧) ───────────────────────────
            Self::PreviewLock => pick(
                lang,
                "Lock this pane — what opens next opens in a new preview",
                "锁定此窗格 —— 接下来打开的内容会开在新的预览里",
            ),
            Self::PreviewUnlock => pick(
                lang,
                "Unlock. This pane becomes the reusable preview again",
                "解锁 —— 此窗格重新成为可复用的预览",
            ),

            // ── the two head buttons that had no words (2026-08-27) ─────────
            Self::PreviewStopPlaying => pick(lang, "Stop playing", "停止播放"),
            Self::HeadPopOut => pick(lang, "Open in a floating window", "在浮动窗口中打开"),
            // ── pictures in a markdown page (§7.1.3k) ──────────────────────
            Self::MarkdownImageUnreadable => {
                pick(lang, "This image did not open", "这张图片没有打开")
            }
            Self::MarkdownImageRemote => pick(
                lang,
                "Images from the web are not fetched in a preview",
                "Folio 不抓取远程图片",
            ),
            // ── moving a pane out of this window (multiwindow slice F1c) ───
            Self::PaneMenuMoveToNewWindow => {
                pick(lang, "Move pane to new window", "把窗格移到新窗口")
            }
            Self::MoveRefusedGone => pick(
                lang,
                "That tab or that window closed before the move. Nothing moved.",
                "目标标签页或窗口已关闭，未移动。",
            ),
            Self::MoveRefusedAlreadyThere => pick(
                lang,
                "The tab is already in that window.",
                "这个标签页已在该窗口中。",
            ),
            Self::MoveRefusedPaneIsNowATab => pick(
                lang,
                "The pane is a tab of this window.",
                "这个窗格已是本窗口中的一个标签页。",
            ),

            // The verb, because the verb is what separates this row from
            // `ShortcutWebAddress` two lines above it on the same page.
            Self::ShortcutWindowAddress => {
                pick(lang, "Open an address in a new preview", "打开地址")
            }

            // ── single-pane zoom (§7.1.6l) ─────────────────────────────────
            //
            // Both say what the press does and stop, per the copy ruling of
            // 2026-08-17: no first person, no advice, no explaining that the
            // other panes are still there — the tree is not a thing this window
            // has to reassure anybody about.
            Self::PaneMenuZoom => pick(lang, "Zoom pane", "放大窗格"),
            Self::PaneMenuRestore => pick(lang, "Restore pane", "还原窗格"),

            // ── the hint a held modifier raises (§7.1.5e′) ─────────────────
            //
            // The copy ruling of 2026-08-17 applies here more than anywhere: the
            // sentence states two facts and stops. No first person, no advice,
            // and in particular no「让你不用记」— what a reader does with the
            // list is not this window's to narrate.
            Self::RowKeyHints => pick(lang, "Shortcut hints", "快捷键提示"),
            Self::DescKeyHints => pick(
                lang,
                "Hold a modifier a moment and this window lists the shortcuts on that key.",
                "按住修饰键片刻，窗口列出以该键开头的快捷键。",
            ),
            // **The two keycaps stand in both columns** (2026-09-07 copy
            // ruling). `Option` and `Alt` are the letters printed on the keys
            // the sentence is about, and Apple's own Chinese leaves them in
            // Latin.
            //
            // **The example is gone** (owner ruling 2026-09-13): the sentence
            // states the two states and what each one means for the shell, and
            // no keypress is spelled out in either column. The title says what
            // the row does to the key rather than what the key sends, because
            // the sentence under it is about the key and not about a press.
            Self::RowOptionSendsAlt => pick(lang, "Option key sends Alt", "Option 键当作 Alt"),
            //
            // **Two lines, like every other sentence on the page** (owner
            // ruling 2026-09-23, which ends the 2026-09-13/14 exemption): the
            // two states and who each one is for — terminal programs, or the
            // accents every other Mac app types — and nothing past the budget.
            Self::DescOptionSendsAlt => pick(
                lang,
                "On, Option is Alt to terminal programs. Off, it types accents as in other apps.",
                "开启时 Option 作为终端程序的 Alt。关闭时按系统方式输入重音字符。",
            ),
            // ── the tree row's menu, completed (user ruling 2026-08-25) ────
            //
            // `default app` is Windows' own phrase for the association it means,
            // and 「默认应用」is the phrase Windows' own Chinese settings use for
            // the same page — so neither column is this window inventing a word
            // for something the machine already names.
            Self::FileMenuOpenWith => pick(lang, "Open with default app", "用默认应用打开"),
            Self::FolderMenuExpand => pick(lang, "Expand", "展开"),
            Self::FolderMenuCollapse => pick(lang, "Collapse", "折叠"),
            Self::FolderMenuNewTerminal => pick(lang, "New terminal here", "在这里新建终端"),

            Self::GitDocumentEmpty => pick(lang, "No changes to show", "没有可显示的改动"),
            Self::GitDocumentUnanswered => pick(
                lang,
                "Not loaded. Open it again to retry",
                "未载入。重新打开即可重试",
            ),

            // ── a drag's landing caption ───────────────────────────────────
            Self::DragOpenInPreview => pick(lang, "Open in this preview", "在这个预览里打开"),
            Self::DragRootTreeHere => {
                pick(lang, "Root the files column here", "把这棵树的根设到这里")
            }
            Self::DragPastePath => pick(lang, "Paste path", "粘贴路径"),

            // ── the Terminal page's Scrollback row ─────────────────────────
            //
            // 「回滚」is the word this product already uses for the same thing
            // in the pane menu (`TermMenuClearScrollback`) and in the gate that
            // asks before emptying it; a second word here would make the row
            // and the verb look like two features.
            Self::RowScrollback => pick(lang, "Scrollback", "回滚行数"),
            // One sentence for the whole picker, the same constraint
            // `DescBlockMaxHeight` is written under: a description is a
            // `&'static str` and does not read the value. It says *per pane*
            // and it says *oldest first*, which are the two things the numerals
            // beside it do not.
            Self::DescScrollback => pick(
                lang,
                "The number of lines each pane keeps. Past that, the oldest lines are dropped.",
                "每个窗格保留的行数。超出后丢弃最早的行。",
            ),
            // 「自动折行」and not 「换行」: 「换行」is what a newline in the
            // output is, and this row is about what the pane does to a line the
            // program never broke. One product does not use one word for both.
            Self::RowLineWrapping => pick(lang, "Line wrapping", "自动折行"),
            // The two ends of this row's picker, said in two sentences rather
            // than one — `DescScrollback`'s constraint lifted, because
            // `SettingsRow::description` takes the values and a boolean row has
            // only two states to write out. The mock-up varied this line first
            // (2561, 7897) and this is that.
            Self::DescLineWrappingOn => pick(
                lang,
                "Lines longer than the pane fold at the pane's edge.",
                "超出窗格宽度的行在窗格边缘折行。",
            ),
            // Two clauses: what happens to the line, and how to follow it. The
            // second is the row's whole reason for varying — see the variant.
            // It states the two ways and stops (copy ruling, 2026-08-17).
            Self::DescLineWrappingOff => pick(
                lang,
                "Lines longer than the pane run on. Scroll sideways with Shift+wheel or the horizontal scrollbar.",
                "超出窗格宽度的行不折行。可用 Shift+滚轮或水平滚动条横向查看。",
            ),
            // 「窗口」and not 「窗」: the settings page already says 「窗口」in
            // `CloseWindow`, and one product does not have two words for the
            // thing every one of its chords is scoped to.
            Self::ShortcutNewWindow => pick(lang, "New window", "新建窗口"),

            // ── standing somewhere else ────────────────────────────────────
            Self::GateTitleGitDetach => pick(lang, "Check out this commit?", "站到这个提交上？"),
            Self::GateTitleGitDirtyCheckout => {
                pick(lang, "Check out with uncommitted changes?", "移动工作区？")
            }
            Self::GateCheckout => pick(lang, "Checkout", "检出"),
            Self::GraphToolLeaveDetachedTip => pick(
                lang,
                "HEAD is on no branch. Check one out again",
                "HEAD 不在任何分支上 —— 重新站到一条分支上",
            ),
            // The trailing space is part of it: the branch's own name is
            // appended, and 「回到」takes no space before a name.
            Self::GraphLeaveDetached => pick(lang, "Back to ", "回到 "),
            // 「聚焦」rather than 「专注」: the word is about where the window's
            // attention is pointed, which is the same sense the pane head's
            // focus already carries in this product, and 「专注」would read as a
            // do-not-disturb mode this is not.
            // **`Cards`, and not `Focus mode`** (user ruling 2026-08-25). The
            // old name described an intention — that the window was for
            // concentrating on one thing — and the surface it turns on describes
            // itself: a column of cards, one per tab. A reader who has seen the
            // column once knows what `Cards` means, and a reader who has not is
            // told by the sentence below. 「卡片」is the word the column's own
            // sentence already uses for the things in it, so the row and what it
            // makes are now one word in both languages.
            //
            // The rename is of the name only. `LayoutMode::Focus`,
            // `solve_focused` and the `focus-mode` binding id are identifiers,
            // and an identifier is not something a reader meets.
            Self::RowFocusMode => pick(lang, "Cards", "卡片"),
            // What replaces the tab strip, in the order a reader meets it. The
            // other door — the chord — is not spelled here: the row's sentence
            // is composed by `focus_mode_row_in` out of the shortcut table, so it
            // names the chord this platform and this reader's rebinds actually
            // hold (0.4.4 ticket 06). The two pane-level doors it used to name
            // were withdrawn on 2026-08-19, and the sentence lost them the same
            // day: a row that advertises a gesture the build does not have is
            // worse than a row that says less.
            Self::DescFocusMode => pick(
                lang,
                "The tab strip becomes a column of cards, one per tab.",
                "标签栏变为一列卡片，每个标签页一张。",
            ),
            // 「最小对比度」is the term of art both WCAG's Chinese translations
            // and VS Code's own Chinese locale use for this quantity, so the row
            // is findable by the name a reader already has for it.
            Self::RowMinimumContrast => pick(lang, "Minimum contrast", "最小对比度"),
            // Three clauses, in the order a reader needs them: what it does,
            // what it will not touch, and the cost. The third clause is the one
            // that earns its place — every rung above `Off` changes a colour the
            // program named, and a reader who turns this on without knowing that
            // will file the result as a bug. It states the fact and stops.
            //
            // **Shortened to three lines** (2026-08-25, the wrap ruling's own
            // consequence — see `DescFocusCardHeight`). All three clauses are
            // still here; what went was the passive voice each of them was
            // wearing.
            Self::DescMinimumContrast => pick(
                lang,
                "Lightens or darkens terminal text to this ratio. Above Off, program colours give way.",
                "将终端文字提亮或调暗至此对比度。高于「关」时会覆盖程序指定的颜色。",
            ),
            // The web pane's colour-scheme row (0.4.4 ticket 09); Chinese by opus46, 2026-09-23.
            Self::RowWebPages => pick(lang, "Web pages", "网页"),
            Self::DescWebPages => pick(
                lang,
                "Asks web pages for light or dark. A site with no dark style stays as it is.",
                "向网页请求浅色或深色样式。未提供深色样式的网站保持原样。",
            ),
            // `Theme` and not the ticket's `Follow theme`: the picker's button is 118px and
            // the longer label is drawn `Follow th…` on every machine, in the shipped state.
            Self::OptionFollowTheme => pick(lang, "Theme", "主题"),
            // 「通知」and not 「桌面通知」: Windows itself calls the surface
            // 「通知」in its own Settings, and the row's sentence says where it
            // lands. English keeps the plural for the same reason — the row is
            // about a kind of thing, not one of them.
            Self::RowNotifications => pick(lang, "Notifications", "通知"),
            // It states facts and names nothing the reader has to act on. The
            // second clause is the one that earns its place: without it the row
            // reads as "may this program interrupt me", and the answer to that
            // question is no while the pane is in front of you.
            Self::DescNotifications => pick(
                lang,
                "Lets a program put a message on your desktop. Nothing appears while that program's pane is on screen in the focused window.",
                "允许程序发送桌面通知。该程序的窗格显示在焦点窗口中时，不发送通知。",
            ),
            // ── the turn-end lane ──────────────────────────────────────────
            // 「回合结束也提醒」and not 「回合结束」(user ruling 2026-08-29): the
            // row is a *second* occasion added to the one that is always
            // reported, and a title naming only the occasion read as the switch
            // that turns turn-end reporting on. 「也」 is the whole difference.
            // The class of program keeps its Latin name — 「智能体」 is a word
            // this readership does not use for these tools.
            Self::RowTurnEndNotifications => pick(lang, "Turn finished", "回合结束提醒"),
            // Two clauses and no third. The first is what happens, ordered by
            // how far away the reader is; the second is the boundary — this row
            // owns the desktop and owns nothing inside the window, which is the
            // question a reader asks before switching it off.
            //
            // **The Chinese names both routes to the desktop** (§7.1.5o ⑩): a
            // taskbar set to hide itself has no button to flash, so that machine
            // gets the notification rather than nothing. The English says
            // 「minimised」 alone and is the shorter half-truth of the pair; the
            // sentence a reader on such a machine reads must not be wrong about
            // the machine they are on.
            //
            // **The condition is「out of sight」and no longer「not in the
            // foreground」** (§7.1.5o ⑪, user ruling 2026-09-01). Both languages
            // said the flash happened whenever the window was not in front, and
            // since the exposure probe that is false: a window standing in plain
            // sight on another monitor gets the marks inside it and nothing
            // else. It is one clause each, and it is the clause that decides
            // whether a reader can predict what this row does. The English pays
            // for it by shortening「this window's」to「its」and「the window is
            // minimised」to「it is minimised」— the row's sentence has three
            // lines and no fourth (`no_settings_sentence_needs_a_fourth_line`).
            //
            // **The Mac column names the Dock** (§13.32 ②). It is the same
            // sentence about the same two routes to the desktop — the platform’s
            // own way of calling a reader back to an application, then a
            // notification when there is nothing to call them back to — and on
            // that platform the first of the two is a Dock icon bouncing rather
            // than a taskbar button flashing. What performs it is
            // `bt_platform::flash_window`, whose macOS arm is M4-6.
            Self::DescTurnEndNotifications => pick_platform(
                lang,
                platform,
                "Flashes the taskbar when an agent finishes a turn in a window out of sight. Minimised windows get a desktop message.",
                "agent 回合结束而窗口不可见时，闪烁任务栏图标。窗口最小化时改为发送桌面通知。",
                "Bounces the Dock icon when an agent finishes a turn in a window out of sight. Minimised windows get a desktop message.",
                "agent 回合结束而窗口不可见时，跳动程序坞图标。窗口最小化时改为发送桌面通知。",
            ),
            Self::RowResumeAgents => pick(lang, "Resume agents after restart", "重启后恢复 agent"),
            Self::DescResumeAgents => pick(
                lang,
                "When Folio reopens, panes running Claude Code or Codex resume their sessions with their launch arguments.",
                "Folio 重新打开时，运行过 Claude Code 或 Codex 的窗格按原启动参数恢复各自的会话。",
            ),
            Self::ToastTurnFinished => pick(lang, "Turn finished", "回合结束"),
            Self::ToastWaitingForYou => pick(lang, "Waiting for you", "正在等你回答"),
            Self::NotifyRefusedTitle => {
                pick(lang, "Desktop notification refused", "桌面通知被拒绝")
            }
            // What was lost, then what was not. No advice: there is nothing here
            // a reader can press, and the platform's own sentence follows.
            Self::NotifyRefusedBody => pick_platform(
                lang,
                platform,
                "Windows would not take it. Tab marks still work.",
                "Windows 没有接收这条通知。窗内的记号不受影响。",
                "macOS would not take it. Tab marks still work.",
                "macOS 没有接收这条通知。窗内的记号不受影响。",
            ),
            // ── the PowerShell integration notice ──────────────────────────
            // Two sentences and no third: what is missing, and what it is used
            // for. Not why it is opt-in, not what the reader is being asked to
            // trust us with — the strip has two verbs and they say the rest.
            //
            // **The second sentence names the three things, and it names
            // inline formulas among them** (user ruling 2026-08-29, reported on
            // a fresh machine). `$$…$$` renders on any machine; `$…$` renders
            // only on a line OSC 133 has marked as command output
            // (`bt_detect::InlineMathSite::Ineligible` — "no shell integration
            // therefore means no inline rendering on the primary screen,
            // ever"). A reader watching one kind of formula typeset and the
            // other stay as source has no way to connect that to a line missing
            // from their `$PROFILE`, and "command marks and status" did not
            // tell them.
            // "Takes effect in a new shell" and not "restart to apply": the
            // second is an instruction, and there is a verb beside this sentence
            // that carries out the instruction. This states when the line starts
            // working, which is also true of the shell the reader opens tomorrow.
            // 「文件在磁盘上已更改」 — the fact, said plainly. It does not say
            // *who* changed it, because this window does not know and a guess
            // ("another program") would be one more thing to disbelieve.
            Self::PreviewDiskChanged => pick(
                lang,
                "This file changed on disk. Your unsaved edits are still here.",
                "文件在磁盘上已更改。你未保存的修改还在。",
            ),
            Self::PreviewDiskReload => pick(lang, "Reload", "重新加载"),
            Self::PreviewDiskKeep => pick(lang, "Keep my edits", "保留我的修改"),
            Self::PreviewDiskDeleted => pick(
                lang,
                "This file was deleted. What you are reading is still here.",
                "文件已被删除。你正在读的这一份还在。",
            ),
            Self::RowShellIntegration => pick(lang, "Shell integration", "Shell 整合"),
            Self::DescShellIntegration => pick(
                lang,
                "Command marks, folder tracking and inline math in new PowerShell sessions.",
                "为新 PowerShell 会话提供命令标记、当前目录与行内公式。",
            ),
            Self::RowPowerShellProfileLine => pick(
                lang,
                "PowerShell $PROFILE line",
                "PowerShell $PROFILE 整合行",
            ),
            Self::DescPowerShellProfileLine => pick(
                lang,
                "Folio added this startup line.",
                "Folio 添加了此启动行。",
            ),
            Self::RemovePowerShellProfileLine => pick(
                lang,
                "Remove the line from $PROFILE",
                "从 $PROFILE 移除此行",
            ),
            Self::RowLegacyPsReadLine => {
                pick(lang, "Earlier PSReadLine copy", "旧的 PSReadLine 副本")
            }
            Self::DescLegacyPsReadLine => pick(
                lang,
                "An earlier Folio put it in Documents. Folio no longer uses it.",
                "旧版 Folio 将它放在「文档」中。Folio 已不再使用它。",
            ),
            Self::RemoveLegacyPsReadLine => {
                pick(lang, "Remove it from Documents", "从「文档」移除")
            }
            Self::LegacyPsReadLineRemovedToast => pick(
                lang,
                "Removed. PowerShell windows opened from now on use their own PSReadLine.",
                "已移除。此后打开的 PowerShell 窗口使用 PowerShell 自带的 PSReadLine。",
            ),
            Self::ShellProfileAddedToast => pick(
                lang,
                "Written to $PROFILE. Takes effect in new panes.",
                "已写入 $PROFILE，新窗格中生效。",
            ),
            // **The three installer rows are 「通知」 rows** (user ruling
            // 2026-08-29). 「钩子」 and 「通知程序」 named the mechanism this window
            // writes into somebody else's configuration file; what the reader is
            // switching on is a notification. The word `hook` stays inside the
            // sentence, in Latin, because it is what the reader will look for in
            // their own settings file — the copy guide's own exemption.
            //
            // The three sentences are one template: 「打开后，Folio 在 <程序>
            // 的用户级<设置|配置|目录>(<路径>)中写入 <什么>。<此后屏幕上出现什么>。
            // <一句边界>。」
            //
            // **What the desktop does is said once, by the row that owns it.**
            // Each of these three could have ended by naming the taskbar button
            // and the desktop message, and the first draft did; three rows
            // repeating the same two clauses put this sentence at 1548px in a
            // 1104px column (three lines of 368px), which the copy guide calls a
            // copy fault. The occasion is this row's — a mark on the tab — and
            // where the window takes it from there belongs to 「回合结束也提醒」
            // and 「通知」, which state it in full and are on the same two pages.
            Self::RowClaudeHooks => pick(lang, "Claude Code hooks", "Claude Code 通知"),
            Self::DescClaudeHooks => pick(
                lang,
                "Marks the tab when Claude Code is waiting for you. Adds a hook to your ~/.claude/settings.json, or CLAUDE_CONFIG_DIR.",
                "Claude Code 等待输入时标记标签页。在 ~/.claude/settings.json 或 CLAUDE_CONFIG_DIR 中添加 hook。",
            ),
            Self::ClaudeHooksAddedToast => pick(
                lang,
                "Hook added. Takes effect in a new Claude Code session.",
                "已写入 ~/.claude/settings.json。新的 Claude Code 会话开始生效。",
            ),
            Self::ClaudeHooksRemovedToast => pick(
                lang,
                "Claude Code hook removed",
                "已从 ~/.claude/settings.json 移除",
            ),
            Self::AgentHooksExeUnknown => pick(
                lang,
                "The running executable’s location is unavailable.",
                "无法获取可执行文件的位置。",
            ),
            Self::AgentHooksPathPlaceholder => pick(
                lang,
                "This executable path contains an agent placeholder. Move Folio before installing hooks.",
                "可执行文件路径含有 agent 占位符。移动 Folio 后再安装 hook。",
            ),
            Self::AgentHooksExeUnstable => pick(
                lang,
                "The hook executable needs a stable absolute Unicode path.",
                "hook 可执行文件需要稳定的绝对路径。",
            ),
            Self::AgentHooksTranslocated => pick(
                lang,
                "Move Folio out of App Translocation before installing hooks.",
                "将 Folio 移出 App Translocation 后再安装 hook。",
            ),
            Self::CleanupRecovery => pick(
                lang,
                "left (dated recovery copies of user configuration are kept)",
                "已保留（带日期的配置备份不删除）",
            ),
            Self::CleanupRuntime => pick(
                lang,
                "left (OS runtime lock files are kept to preserve single-instance exclusion)",
                "已保留（运行时锁文件用于单实例互斥）",
            ),
            #[cfg(test)]
            Self::UninstallScriptQuestion => pick(
                lang,
                "Keep settings and data? [Y/n]",
                "保留设置和数据？[Y/n]",
            ),
            #[cfg(test)]
            Self::UninstallScriptRunning => pick(
                lang,
                "Folio is running. Quit Folio, then run uninstall.cmd again.",
                "Folio 正在运行。退出 Folio 后重新运行 uninstall.cmd。",
            ),
            #[cfg(test)]
            Self::UninstallScriptNoRoom => pick(
                lang,
                "Run uninstall.cmd from File Explorer, or from a console window opened from the \
                 Start menu.",
                "请从文件资源管理器运行 uninstall.cmd，或从开始菜单打开的控制台窗口中运行。",
            ),
            Self::CleanupMarkProfiles => pick(lang, "PowerShell profiles", "PowerShell 配置文件"),
            Self::CleanupMarkPsReadLine => pick(lang, "PSReadLine module", "PSReadLine 模块"),
            Self::CleanupMarkClaude => pick(lang, "Claude Code hooks", "Claude Code 钩子"),
            Self::CleanupMarkCodex => pick(lang, "Codex hooks", "Codex 通知"),
            Self::CleanupMarkCopilot => pick(lang, "Copilot hooks", "Copilot 钩子"),
            Self::CleanupMarkExplorer => pick(lang, "Explorer registrations", "资源管理器注册"),
            Self::CleanupMarkExplorerPackage => {
                pick(lang, "Explorer sparse package", "资源管理器稀疏包")
            }
            Self::CleanupMarkExplorerClassic => {
                pick(lang, "Explorer classic verbs", "资源管理器经典菜单")
            }
            Self::CleanupMarkToast => pick(lang, "Toast identity", "通知标识"),
            Self::CleanupMarkEntrance => pick(lang, "Update entrance", "更新入口"),
            Self::CleanupMarkStartMenu => pick(lang, "Start-menu shortcut", "开始菜单快捷方式"),
            Self::CleanupMarkAutostart => pick(lang, "Autostart / login item", "自动启动项"),
            Self::CleanupMarkHotkeys => pick(lang, "Quake / global hotkeys", "Quake / 全局快捷键"),
            Self::CleanupMarkRoaming => pick(lang, "Roaming data", "漫游数据"),
            Self::CleanupMarkLegacy => pick(lang, "Legacy data", "历史数据"),
            // WebView2 is part of the Windows local-data root. A Mac's web data has its own
            // WebKit and HTTPStorages inventory rows below, so its local-data row names no
            // Windows program.
            Self::CleanupMarkLocal => pick_platform(
                lang,
                platform,
                "Local data (including WebView2)",
                "本地数据（含 WebView2）",
                "Local data",
                "本地数据",
            ),
            Self::CleanupMarkApplicationSupport => {
                pick(lang, "Application Support", "Application Support")
            }
            Self::CleanupMarkWebKit => pick(lang, "WebKit", "WebKit"),
            Self::CleanupMarkCaches => pick(lang, "Caches", "Caches"),
            Self::CleanupMarkHttpStorages => pick(lang, "HTTPStorages", "HTTPStorages"),
            Self::CleanupMarkPreferences => pick(lang, "Preferences", "Preferences"),
            Self::CleanupMarkSavedState => {
                pick(lang, "Saved Application State", "Saved Application State")
            }
            Self::CleanupMarkUnixData => pick(lang, "Unix data", "Unix 数据"),
            Self::CleanupMarkRecovery => {
                pick(lang, "User configuration recovery copies", "用户配置备份")
            }
            Self::CleanupMarkUpdateEntrances => pick(
                lang,
                "Update entrances (LaunchAgents)",
                "更新入口（LaunchAgents）",
            ),
            Self::CleanupMarkUpdateHome => {
                pick(lang, "Update home beside the bundle", "应用旁的更新目录")
            }
            Self::CleanupMarkTrialFolder => pick(lang, "Update trial folder", "更新试运行文件夹"),
            Self::CleanupMarkRuntimeClaims => pick(lang, "Unix runtime claims", "Unix 运行时锁"),
            Self::CleanupMarkClipboard => pick(lang, "Clipboard staging", "剪贴板暂存"),
            Self::CleanupMarkPanicLog => pick(lang, "Panic log", "崩溃日志"),
            Self::CleanupMarkRemoverHome => pick(lang, "Uninstaller staging", "卸载程序暂存"),
            Self::CleanupMarkRestartRegistration => pick(lang, "Restart registration", "重启注册"),
            Self::CleanupMarkServicesEntry => pick(lang, "Services menu entry", "服务菜单项"),
            Self::CleanupMarkNotificationPermission => {
                pick(lang, "Notification permission", "通知权限")
            }
            Self::CleanupMarkUpdateJournal => pick(lang, "Update journal", "更新事务记录"),
            // The uninstall inventory's row for the connectors' secrets (0.5.0 ticket
            // T-05-SECRET-STORE).
            Self::CleanupMarkSecrets => pick(lang, "Connector secrets", "连接器凭据"),
            // The builder's Chinese for T-05-REGISTRATION, for the Chinese pass.
            Self::CleanupMarkMcpClaude => {
                pick(lang, "Claude Code MCP entry", "Claude Code 的 MCP 条目")
            }
            Self::CleanupMarkMcpCodex => pick(lang, "Codex MCP entry", "Codex 的 MCP 条目"),
            Self::McpOfferHeading => pick(
                lang,
                "Add Folio to {agent}'s MCP servers?",
                "把 Folio 加入 {agent} 的 MCP 服务器？",
            ),
            Self::McpOfferAdd => pick(lang, "Add", "添加"),
            Self::McpOfferNotNow => pick(lang, "Not now", "暂不"),
            Self::McpOfferNotAdded => pick(lang, "The entry was not added.", "条目未添加。"),
            Self::McpEntryFormRefused => pick(
                lang,
                "This config.toml lists its MCP servers in a form Folio does not edit.",
                "此 config.toml 列出 MCP 服务器的写法 Folio 不编辑。",
            ),
            Self::CleanupKindPerCopy => pick(lang, "per-copy", "按副本"),
            Self::CleanupKindPerAccount => pick(lang, "per-account", "按账户"),
            Self::CleanupKindData => pick(lang, "data", "数据"),
            Self::UninstallProgramMark => pick(lang, "Program files", "程序文件"),
            Self::UninstallProgramScheduled => {
                pick(lang, "removed when this window closes", "关闭此窗口后移除")
            }
            Self::UninstallProgramKept => pick(
                lang,
                "kept (the cleanup did not complete)",
                "已保留（清理未完成）",
            ),
            Self::UninstallProgramManaged => {
                pick(lang, "left to the package manager:", "由包管理器管理：")
            }
            Self::UninstallNotStarted => pick(
                lang,
                "The uninstaller did not start, and nothing was removed.",
                "卸载程序未启动，未移除任何内容。",
            ),
            Self::UninstallNoRoomForTheRemover => pick(
                lang,
                "The program that started the uninstaller ends everything it started when it \
                 closes, so the program files cannot be removed after it; nothing was changed.",
                "启动卸载程序的程序关闭时会结束它启动的所有进程，程序文件无法在其后移除；未做任何更改。",
            ),
            Self::UninstallNoRoomCountedProcesses => pick(
                lang,
                "The program that started the uninstaller limits how many programs may run under \
                 it, so the program files cannot be removed after it; nothing was changed.",
                "启动卸载程序的程序限制了在其下可运行的程序数量，程序文件无法在其后移除；未做任何更改。",
            ),
            Self::UninstallNoRoomWaitedFromOutside => pick(
                lang,
                "The program that started the uninstaller waits for everything it started, and \
                 the program files could only be removed after it stops waiting; nothing was \
                 changed.",
                "启动卸载程序的程序会等待它启动的所有进程结束，而程序文件只能在它停止等待后移除；未做任何更改。",
            ),
            Self::UninstallRoomUnread => pick(
                lang,
                "The uninstaller could not tell where the program files could be removed from; \
                 nothing was changed.",
                "卸载程序无法确定可以从何处移除程序文件；未做任何更改。",
            ),
            Self::UninstallStillRunning => pick(lang, "Still running:", "仍在运行："),
            Self::UninstallFilesLeft => pick(lang, "Folio could not remove:", "Folio 未能移除："),
            Self::UninstallResultAt => pick(lang, "Details were saved to:", "详情已保存至："),
            Self::RowUninstall => pick(lang, "Uninstall Folio", "卸载 Folio"),
            Self::UninstallVerb => pick(lang, "Uninstall…", "卸载…"),
            Self::DescUninstall => pick(
                lang,
                "Removes Folio and what it added to this computer. Folio quits first.",
                "移除 Folio 及其在本机添加的内容。Folio 先退出。",
            ),
            Self::RowUninstallData => {
                pick(lang, "Also remove settings and data", "同时移除设置和数据")
            }
            Self::DescUninstallData => pick(
                lang,
                "On removes settings, sessions and web data too. Off keeps them.",
                "开：一并移除设置、会话和网页数据。关：保留。",
            ),
            Self::DescUninstallBy => pick(
                lang,
                "Close Folio, then run {command}.",
                "关闭 Folio 后运行 {command}。",
            ),
            Self::UninstallCardHeading => pick(lang, "Uninstall Folio?", "卸载 Folio？"),
            Self::UninstallCardKeeps => pick(lang, "Settings and data stay.", "设置和数据保留。"),
            Self::UninstallCardRemoves => pick(
                lang,
                "Settings and data are removed too.",
                "设置和数据一并移除。",
            ),
            Self::UninstallCardUninstall => pick(lang, "Uninstall", "卸载"),
            Self::UninstallCardCancel => pick(lang, "Cancel", "取消"),
            Self::NewerDocumentKept => pick(
                lang,
                "This Folio is older than the one that last saved your {what}. They are kept in {copy}.",
                "这个 Folio 版本较旧，你的{what}上次由较新版本保存，已保留在 {copy} 中。",
            ),
            Self::SavedWindowsAndTabs => pick(lang, "windows and tabs", "窗口和标签页"),
            Self::SavedSettings => pick(lang, "settings", "设置"),
            Self::SavedShortcuts => pick(lang, "shortcuts", "快捷键"),
            Self::SavedProfiles => pick(lang, "profiles", "配置文件"),
            Self::SavedPins => pick(lang, "pins", "钉住条目"),
            Self::CopyBackHeading => {
                pick(lang, "Bring back your newer {what}?", "找回较新的{what}？")
            }
            Self::CopyBackSub => pick(
                lang,
                "An older Folio replaced them. What you have now is kept as a copy.",
                "已被较旧版本的 Folio 替换。现有内容将保留为副本。",
            ),
            Self::CopyBackSubLayout => pick(
                lang,
                "An older Folio replaced them. Your open windows stay; the newer ones open beside them.",
                "已被较旧版本的 Folio 替换。现有窗口保留，较新的窗口一并打开。",
            ),
            Self::CopyBackSubBoth => pick(
                lang,
                "An older Folio replaced them. What you have now is kept as a copy. Your open \
                 windows stay; the newer ones open beside them.",
                "已被较旧版本的 Folio 替换。现有内容将保留为副本。现有窗口保留，较新的窗口一并打开。",
            ),
            Self::CopyBackBringBack => pick(lang, "Bring back", "找回"),
            Self::CopyBackKeepCurrent => pick(lang, "Keep current", "保留现有"),
            Self::CopyBackChangedSince => pick(
                lang,
                "Your {what} changed after this Folio started, so the newer ones were not brought back. They are still kept in {copy}.",
                "本次启动后，你的{what}已有改动，因此未找回。较新的{what}仍保留在 {copy} 中。",
            ),
            Self::CopyBackNotBrought => pick(
                lang,
                "Your newer {what} could not be brought back: {reason}. They are still kept in {copy}.",
                "未能找回较新的{what}：{reason}。较新的{what}仍保留在 {copy} 中。",
            ),
            Self::CopyBackNotKept => pick(
                lang,
                "the file it would replace could not be kept as a copy",
                "现有文件无法保留为副本",
            ),
            Self::CopyBackNounsLast => pick(lang, "{names} and {last}", "{names}、{last}"),
            Self::CleanupRemoved => pick(lang, "removed", "已移除"),
            Self::CleanupAbsent => pick(lang, "not present", "不存在"),
            Self::CleanupLeft => pick(
                lang,
                "left (belongs to another existing copy):",
                "已保留（属于另一份 Folio）：",
            ),
            Self::CleanupNotOurs => pick(
                lang,
                "left (not Folio's files):",
                "已保留（非 Folio 的文件）：",
            ),
            Self::CleanupUpdateHomeInFlight => pick(
                lang,
                "left (an update is unfinished)",
                "已保留（更新尚未完成）",
            ),
            Self::CleanupUpdateHomeUnchecked => pick(
                lang,
                "left (its app could not be checked)",
                "已保留（无法检查它所属的应用）",
            ),
            Self::CleanupUpdateHomeInUse => pick(
                lang,
                "left (another copy is using it)",
                "已保留（另一份 Folio 正在使用）",
            ),
            Self::CleanupSignInUnchecked => pick(
                lang,
                "left (its program could not be checked)",
                "已保留（无法检查它指向的程序）",
            ),
            Self::CleanupRefused => pick(lang, "refused", "未能移除"),
            Self::CleanupRoot => pick(
                lang,
                "An absolute, verified cleanup root is required.",
                "需要经过验证的绝对路径作为清理根目录。",
            ),
            Self::CleanupRunning => pick(
                lang,
                "A Folio instance is running; nothing was changed.",
                "Folio 正在运行，未做任何更改。",
            ),
            Self::CleanupBusy => pick(
                lang,
                "A process holds Folio data; nothing was changed",
                "有进程持有 Folio 数据，未做任何更改",
            ),
            Self::CleanupUnexpected => pick(
                lang,
                "The remover returned an unexpected outcome.",
                "清理操作返回了意外结果。",
            ),
            Self::CleanupApplication => pick(
                lang,
                "The application folder cannot be purged.",
                "应用程序文件夹不能被清除。",
            ),
            Self::CleanupLink => pick(
                lang,
                "A symlink or junction was found; the root was left unchanged.",
                "发现符号链接或连接点，根目录未更改。",
            ),
            Self::CleanupUsage => pick(
                lang,
                "Use folio --uninstall [--remove-data], or folio --uninstall-cleanup [--purge].",
                "用法：folio --uninstall [--remove-data]，或 folio --uninstall-cleanup [--purge]",
            ),
            Self::CleanupSystemUnknown => pick(
                lang,
                "The registration could not be read.",
                "无法读取注册信息。",
            ),
            Self::CleanupRecorded => pick(
                lang,
                "The record names a path this door will not act on.",
                "记录中的路径不在清理范围内。",
            ),
            Self::CleanupMacHeld => pick(
                lang,
                "On macOS Folio cannot tell whether another program holds this data. \
                 Quit Folio before --purge.",
                "macOS 上 Folio 无法判断是否有其他程序持有此数据。\
                 清除前请先退出 Folio。",
            ),
            Self::AgentHooksOwnerUnknown => pick(
                lang,
                "The hook executable’s owner could not be verified.",
                "无法确认 hook 可执行文件的归属。",
            ),
            Self::AgentHooksSchemaUnknown => pick(
                lang,
                "The hook configuration uses an unrecognized format.",
                "hook 配置的格式无法识别。",
            ),
            Self::AgentHooksRecordFailed => pick(
                lang,
                "The integration locations could not be recorded. Check the Folio data folder.",
                "无法记录整合位置。请检查 Folio 数据文件夹。",
            ),
            Self::AgentHooksRootUnstable => pick(
                lang,
                "The agent configuration needs an absolute path.",
                "agent 配置路径必须是绝对路径。",
            ),
            Self::AgentHooksTakeOver => pick(
                lang,
                "Another Folio owns these hooks. Press this switch again within 30 seconds to use this copy:",
                "这些 hook 属于另一个 Folio 副本。30 秒内再次切换开关，即可改用此副本：",
            ),
            Self::AgentHooksLeftOther => pick(
                lang,
                "Hooks kept for another Folio:",
                "已为另一个 Folio 副本保留 hook：",
            ),
            Self::AgentConfigLink => pick(
                lang,
                "This file is a link Folio will not write through.",
                "此文件是链接，Folio 未写入。",
            ),
            Self::AgentConfigHardLink => pick(
                lang,
                "This file has hard links, possibly from a dotfile manager. Folio left it unchanged.",
                "此文件存在硬链接，Folio 未做修改。",
            ),
            Self::AgentConfigReadOnly => pick(
                lang,
                "This file is read-only, or is not a regular file.",
                "此文件为只读，或不是普通文件。",
            ),
            Self::AgentConfigChanged => pick(
                lang,
                "The file changed while Folio was working on it. Try again.",
                "操作期间此文件被修改，Folio 未写入。请重试。",
            ),
            Self::ClaudeHooksFailedToast => pick(
                lang,
                "Claude Code's settings were not changed",
                "Claude Code 的设置未改动",
            ),
            // 「卡片高度」rather than 「卡片身高」: the column's own word for the
            // thing is 卡片 and 高度 is what a settings row measures, which is the
            // pair every other quantity row here is built out of.
            // Named after the mode, so it moved when the mode's name did (user
            // ruling 2026-08-25): a row still saying `Focus card height`
            // directly under a row saying `Cards` would be this dialog holding
            // two names for one feature.
            Self::RowFocusCardHeight => pick(lang, "Card height", "卡片高度"),
            // Three clauses: what the number is spent on, how many rows each
            // rung buys at the default face, and where in a seat those rows are
            // taken from. The second earns its place because the reader is
            // choosing pixels and counting rows, and no picker of pixels can say
            // the conversion.
            //
            // The third is this row paying a debt that is not its own (user
            // ruling 2026-08-21, the day the aim moved onto `Alt`). A gesture
            // that can only be found by holding down a key nobody was told about
            // does not exist, and every other surface that could have named it
            // was ruled out by something already written: the column refuses
            // tooltips (§7.1.6b′, "the cards write the name out in full"), a
            // card is not a `⌄` menu's subject, and a new affordance on the
            // column is exactly what the 2026-08-20 ruling took off it. What is
            // left is the one row in this file that is already about a card's
            // picture — and "how tall the picture is" and "which rows it shows"
            // are the same reader's question one sentence apart.
            // **Shortened to three lines** (2026-08-25). The wrap ruling caps a
            // row's sentence at three and says in as many words that a fourth is
            // copy to shorten; `no_settings_sentence_needs_a_fourth_line` found
            // this one, which was the longest in the dialog. Every fact it
            // carried is still here — what the number measures, how many rows
            // each rung buys at the default face, and that Alt+wheel scrolls the
            // picture a row at a time — said in fewer words.
            Self::DescFocusCardHeight => pick(
                lang,
                "The height of a tab's picture inside its card. Alt+wheel scrolls that picture.",
                "卡片中标签页缩略图的高度。Alt+滚轮可滚动缩略图。",
            ),
            // The verb alone. The chord is drawn beside it — a cap and a wheel
            // — and a phrase that spelled `Alt` out again would be the one
            // thing a chord notation must never do.
            Self::CardGestureHint => pick(lang, "scroll a card", "滚动卡片内容"),
            // A fact and no more: where the page goes. Not "open this page in
            // your default browser" — "your default" is the machine's setting
            // and not something this button chose — and not a name, because
            // which browser answers is the machine's business.
            Self::PreviewOpenInBrowser => pick(lang, "Open in browser", "在浏览器中打开"),
            Self::ShortcutWebAddress => pick(lang, "Address", "地址"),
            Self::ShortcutWebDevTools => pick(lang, "Developer tools", "开发者工具"),
            Self::ShortcutCloseSearch => pick(lang, "Close search", "关闭搜索"),
            // "On a page" and not "In the web preview": every other tag in this
            // family names where the keyboard is standing, and the reader of
            // this line is looking for the state their hands are in.
            Self::ShortcutScopeWebPage => pick(lang, "On a page", "在网页中"),
            // Names what is true of both hosts rather than listing them: a tag
            // reading "On a terminal's own scrollback or on a page" is a
            // sentence, and every other tag in this family is a place.
            Self::ShortcutScopeSearchHost => {
                pick(lang, "Where there is text to search", "有内容可搜索的地方")
            }
            Self::ShortcutTextLarger => pick(lang, "Larger text", "放大文字"),
            Self::ShortcutTextSmaller => pick(lang, "Smaller text", "缩小文字"),
            Self::ShortcutTextActualSize => pick(lang, "Actual text size", "实际大小"),
            Self::ShortcutScopeTerminal => pick(lang, "In a terminal", "在终端中"),
            Self::PreviewWebBack => pick(lang, "Back", "后退"),
            Self::PreviewWebForward => pick(lang, "Forward", "前进"),
            Self::PreviewWebReload => pick(lang, "Reload", "重新加载"),
            Self::PreviewWebStop => pick(lang, "Stop", "停止"),
            // The product name stays in Latin in both columns because it is the
            // name of the thing to install, and a reader searching for it in a
            // list of installed programs will read it there in Latin.
            Self::WebFailRuntimeSay => pick(
                lang,
                "Microsoft Edge WebView2 Runtime is not installed.",
                "没找到 Microsoft Edge WebView2 Runtime。",
            ),
            Self::WebFailRuntimeVerb => pick(lang, "Download the runtime", "下载运行时"),
            // States what happened and stops. It does not guess why — the code
            // on the line below is the only thing this window actually knows —
            // and it does not apologise.
            Self::WebFailEngineSay => {
                pick(lang, "The web engine did not start.", "网页引擎没有启动。")
            }
            Self::WebFailEngineVerb => pick(lang, "Retry", "重试"),
            // **Two engines, two reasons, one promise** (M4-3, §13.38 ②). The
            // promise is the half that must not move: a local file is not opened
            // on an engine that could not be given this window's rules, and the
            // card says so on both machines. What differs is *why* a gate can be
            // missing. On Windows it is an older build of the Evergreen runtime
            // that does not carry the event, so the version is the fact a reader
            // can act on. On a Mac the engine is the system's and has no version
            // to be behind: the gate that can fail is the compiled rule list,
            // which the machine refused rather than lacked, and a line blaming
            // "this version of the web engine" would send a reader looking for an
            // update that does not exist and is not the problem.
            Self::WebFailGuardsSay => pick_platform(
                lang,
                platform,
                "This version of the web engine cannot enforce this window's rules for a page, so the file was not opened.",
                "当前网页引擎无法执行这个窗口对页面设定的规则，文件没有打开。",
                "The web engine would not take this window's rules for a page, so the file was not opened.",
                "网页引擎拒绝了这个窗口对页面设定的规则，文件没有打开。",
            ),
            Self::WebDialogDismissed => pick(
                lang,
                "This page's message was dismissed.",
                "页面弹窗已关闭。",
            ),
            Self::WebFailCrashSay => {
                pick(lang, "This page stopped running.", "这个页面停止运行了。")
            }
            Self::WebFailCannotOpen => pick(lang, "Cannot open", "无法打开"),
            Self::WebFailBlockedSay => pick(
                lang,
                "This address does not open in a preview.",
                "这个地址不在预览中打开。",
            ),
            Self::WebAddressNoSuchFile => pick(lang, "No such file", "文件不存在"),
            Self::WebFailAddressInvalidSay => {
                pick(lang, "This address is not valid.", "这个地址无效。")
            }
            Self::WebFailDownloadSay => pick(
                lang,
                "Start this download in your browser instead.",
                "在浏览器中打开此页面即可下载。",
            ),
            Self::WebFailDownloadVerb => pick(
                lang,
                "Open this page in your browser",
                "在浏览器中打开这个页面",
            ),
            Self::WebFailDownloadOpenVerb => {
                pick(lang, "Open the download in your browser", "在浏览器中下载")
            }
            // 「重命名」and not 「改名」: it is the word Explorer's own Chinese
            // uses on this exact row, so a reader meets it here already knowing
            // what it does.
            Self::FileMenuRename => pick(lang, "Rename", "重命名"),
            Self::FolderMenuNewFile => pick(lang, "New file…", "新建文件…"),
            Self::FolderMenuNewFolder => pick(lang, "New folder…", "新建文件夹…"),
            Self::FileMenuDelete => pick(lang, "Delete", "删除"),
            Self::GateDiscardAll => pick(lang, "Discard all", "全部放弃"),
            // 「移到窗口」and not 「移动到窗口」: the two rows above it read
            // 「移到新标签」/「移到新窗口」, and a third exit spelling the same
            // verb differently would read as a different verb.
            Self::PaneMenuMoveToWindow => pick(lang, "Move to window", "移到窗口"),
            // ── the Agents page ────────────────────────────────────────────
            // The word stays in Latin in both columns and it is the honest
            // reading rather than a gap in the table: what the page is about is
            // the class of program that calls itself an agent, and every one of
            // them — Claude Code, codex — is written this way in Chinese prose
            // too. 「智能体」 is refused by name (user ruling 2026-08-29): it is a
            // word out of a translated research paper and no reader of this page
            // calls these tools that.
            //
            // **The Chinese column is singular** (same ruling): Chinese does not
            // inflect for number, so the name of a class of thing is the bare
            // noun. Upper-cased at the source for the heading, as every other
            // page is, and lower-cased by hand for the rail.
            Self::CategoryAgents => pick(lang, "AGENTS", "AGENT"),
            Self::NavAgents => pick(lang, "Agents", "Agent"),
            // 「通知」, the same word as its two neighbours: what the reader is
            // switching on is a notification, and `notify` is the name of the
            // key it writes rather than a second kind of thing.
            Self::RowCodexHooks => pick(lang, "Codex hooks", "Codex 通知"),
            Self::DescCodexHooks => pick(
                lang,
                "Marks the tab when Codex finishes a turn. Adds a hook to your ~/.codex/hooks.json, or CODEX_HOME.",
                "Codex 回合结束时标记标签页。在 ~/.codex/hooks.json 或 CODEX_HOME 中添加 hook。",
            ),
            Self::CodexNotifyAddedToast => pick(
                lang,
                "Notify program added. Takes effect in a new Codex session.",
                "已写入 ~/.codex/config.toml。新的 codex 会话开始生效。",
            ),
            Self::CodexEntryRemovedToast => pick(
                lang,
                "Folio removed from Codex's configuration",
                "已从 Codex 的配置中移除 Folio",
            ),
            Self::CodexNotifyFailedToast => pick(
                lang,
                "Codex's configuration was not changed",
                "codex 的配置未改动",
            ),
            // 「Copilot CLI」 stays in Latin on both sides, as 「Claude Code」 does
            // two rows up and for its reason: it is the program's own name, and
            // the row beside it already spells the same kind of thing that way.
            Self::RowCopilotHooks => pick(lang, "Copilot CLI hooks", "Copilot CLI 通知"),
            Self::DescCopilotHooks => pick(
                lang,
                "Marks the tab when Copilot CLI is waiting for you. Adds a hook file to your ~/.copilot/hooks/, or COPILOT_HOME.",
                "Copilot CLI 等待输入时标记标签页。在 ~/.copilot/hooks/ 或 COPILOT_HOME 中添加 hook 文件。",
            ),
            Self::DescCopilotHooksTooOld => pick(
                lang,
                "This machine's Copilot CLI is older than 1.0.26. Earlier versions report permission prompts you were never shown.",
                "本机的 Copilot CLI 低于 1.0.26。旧版本会报告从未显示过的权限请求。",
            ),
            Self::DescCopilotHooksDisabled => pick(
                lang,
                "Hooks are switched off in your ~/.copilot/settings.json, so a file installed here would not run.",
                "~/.copilot/settings.json 中已关闭 hooks，此处安装的文件不会运行。",
            ),
            Self::CopilotHooksAddedToast => pick(
                lang,
                "Hook added. Takes effect in a new Copilot CLI session.",
                "已写入 ~/.copilot/hooks/folio.json。新的 copilot 会话开始生效。",
            ),
            Self::CopilotHooksRemovedToast => pick(
                lang,
                "Copilot CLI hook removed",
                "已删除 ~/.copilot/hooks/folio.json",
            ),
            Self::CopilotHooksFailedToast => pick(
                lang,
                "Copilot CLI's hooks were not changed",
                "copilot 的 hooks 未改动",
            ),

            // ── the shortcut recorder ──────────────────────────────────────
            Self::ShortcutRecordPrompt => pick(
                lang,
                "Enter keeps it · Esc cancels · Del clears",
                "Enter 确认 · Esc 取消 · Del 清除",
            ),
            Self::ShortcutRecordUnusable => {
                pick(lang, "That combination cannot be saved", "该组合键无法保存")
            }
            Self::ShortcutUndelivered => pick_platform(
                lang,
                platform,
                "Windows keeps some combinations for itself. One that never reaches Folio cannot be recorded.",
                "Windows 保留了部分组合键。无法传给 Folio 的组合键不能录制。",
                "macOS keeps some combinations for itself. One that never reaches Folio cannot be recorded.",
                "macOS 保留了部分组合键。无法传给 Folio 的组合键不能录制。",
            ),
            // **The modifier moves too, now that the press moved**
            // (T-MAC-CMDCLICK, §13.45 ②). This clause names the gesture that
            // hands a hovered reference to the system, and the key that gesture
            // reads is `input::pointer_chord_held` — `Ctrl` here, `⌘` on a Mac.
            // So the string takes a platform column it did not need before.
            Self::HyperlinkControlOpensExternally => pick_platform(
                lang,
                platform,
                " · Ctrl+click opens in default app",
                " · Ctrl+点击用默认程序打开",
                " · ⌘+click opens in default app",
                " · ⌘+点击用默认程序打开",
            ),
            // **`Ctrl` on Windows and `⌘` on a Mac** (§13.45 ②), which is the
            // reverse of what §13.32 ② ruled here — and for the reason §13.32 ②
            // gave: the modifier this clause promises must be the one the press
            // actually reads. When it was written the press read
            // `window.modifiers.control_key()` on both machines, so `Ctrl` was
            // the true clause. The press now reads the platform's own hand-over
            // modifier, so `⌘` is.
            Self::HyperlinkControlReveals => pick_platform(
                lang,
                platform,
                " · Ctrl+click shows it in Explorer",
                " · Ctrl+点击在资源管理器中显示",
                " · ⌘+click shows it in Finder",
                " · ⌘+点击在访达中显示",
            ),
            Self::RowCopyOnSelect => pick(lang, "Copy on select", "选中即复制"),

            // ── a tab's own context menu (丙2) ───────────────────────
            Self::TabMenuRename => pick(lang, "Rename tab", "重命名标签"),
            // Bare, and its unpinned twin is `Text::Pin`: a menu row is a verb
            // and this one has room for nothing else. The reason a pinned tab
            // has no `×` is on the strip's own tip, which is where a reader who
            // wants it is already pointing.
            Self::TabMenuUnpin => pick(lang, "Unpin", "取消固定"),
            Self::TabMenuDuplicate => pick(lang, "Duplicate tab", "复制标签"),
            // One word apart from `Move pane to new window`, and the word is the
            // thing being moved.
            Self::TabMenuMoveToNewWindow => {
                pick(lang, "Move tab to new window", "把标签移到新窗口")
            }
            Self::TabMenuClose => pick(lang, "Close tab", "关闭标签"),
            Self::DescCopyOnSelect => pick(
                lang,
                "Copies selected text to the clipboard when you release the mouse button.",
                "松开鼠标按键时，将选中的文字复制到剪贴板。",
            ),
            Self::RowMultilinePaste => {
                pick(lang, "Ask before pasting several lines", "多行粘贴前询问")
            }
            Self::DescMultilinePaste => pick(
                lang,
                "Asks before a paste runs as several commands. Off, it is sent as is.",
                "粘贴内容将作为多条命令执行时，先询问。关闭时原样发送。",
            ),
            Self::PasteCardTitle => pick(lang, "{lines} lines → {shell}", "{lines} 行 → {shell}"),
            Self::PasteCardRun => pick(lang, "Run line by line", "逐行运行"),
            Self::PasteCardJoin => pick(lang, "Join into one line", "合为一行"),
            Self::ShortcutRecord => pick(lang, "Record", "录制"),
            // 「按键…」and not 「录制中…」: the ellipsis already says a clock is
            // running, and what the reader has to supply is the press.
            Self::ShortcutRecordListening => pick(lang, "Press…", "按键…"),
            Self::ShortcutRestoreAll => pick(lang, "Restore all defaults", "全部恢复默认"),
            Self::RowSearchEngine => pick(lang, "Search engine", "搜索引擎"),
            // Names the field rather than the feature, because that is where a
            // reader meets it: they typed a word into the place an address goes
            // and something happened. It says nothing about which engine is
            // better — the three names are on the picker beside this line.
            Self::DescSearchEngine => pick(
                lang,
                "The search engine a web preview uses when what you type is not an address.",
                "输入内容不是网址时，网页预览使用的搜索引擎。",
            ),
            Self::RowLaunchOpens => pick(lang, "Opening Folio again", "再次启动 Folio"),
            // **Two sentences on Windows and one on a Mac** (§13.32 ②). The
            // second sentence names the two launches this setting does *not*
            // govern, and both of them are Windows shell extensions — the
            // folder menu’s verb and the `.cmd` beside the executable. Neither
            // has a counterpart on a Mac, so the sentence is dropped rather than
            // translated into something that would have to be invented; a Mac
            // reader is told the three ways they actually start this program.
            Self::DescLaunchOpens => pick_platform(
                lang,
                platform,
                "What starting Folio again opens, from the taskbar, a shortcut or folio.exe.",
                "从任务栏、快捷方式或 folio.exe 启动时打开的内容。",
                "What starting Folio again opens, from the Dock, Spotlight or Applications.",
                "从程序坞、聚焦或应用程序文件夹启动时打开的内容。",
            ),
            Self::OptionLaunchNewWindow => pick(lang, "A new window", "新窗口"),
            Self::OptionLaunchTabInLastWindow => pick(
                lang,
                "A tab in the window you used last",
                "在上次使用的窗口中新建标签页",
            ),
            // The coordinator's wording (2026-11-19, R2 of T-TRAY-87D): the label as the owner's row
            // was ruled; the Chinese written in Chinese pass 5.
            Self::RowCloseKeepsRunning => pick(lang, "Keep running when closed", "关闭后继续运行"),
            // **One sentence on each platform** (R2 of T-TRAY-87D): what the switch keeps, said
            // as the place the run goes. The Windows column names the notification area, where
            // the icon is; the Mac's has no such place (the Dock icon stays where it is), so it
            // names what keeps running instead. The macOS column is shown since part 87c
            // (2026-11-20, `Capability::KeepRunningWhenClosed`).
            Self::DescCloseKeepsRunning => pick_platform(
                lang,
                platform,
                "Closing the last window leaves Folio running in the notification area.",
                "关闭最后一个窗口后，Folio 在通知区域继续运行。",
                "Closing the last window leaves shells and agents running.",
                "关闭最后一个窗口后，shell 和 agent 继续运行。",
            ),
            // R12's two sentences, split as a Windows notification is: a title under the
            // identity's own header, then the body. Windows only (`WINDOWS_ONLY_SURFACES`). The
            // body names the icon and not a click on it, as the English does: a click, Enter and
            // the menu's Show Folio all bring the window back.
            Self::ToastStillRunningTitle => pick(lang, "Folio is still running", "Folio 仍在运行"),
            Self::ToastStillRunningBody => pick(
                lang,
                "Its icon in the notification area brings the window back.",
                "通知区域的 Folio 图标可重新显示窗口。",
            ),
            // Names what the key does and not what the window is called: a
            // reader scanning the shortcut list is looking for the verb.
            Self::ShortcutSummonQuake => pick(lang, "Summon the terminal", "唤出终端"),
            Self::RowQuakeHeight => pick(lang, "Summoned terminal height", "快捷终端高度"),
            Self::DescQuakeHeight => pick(
                lang,
                "This share of the screen's height, from the top of the pointer's screen.",
                "快捷终端占鼠标所在屏幕高度的比例，自顶部展开。",
            ),
            Self::RowQuakeWidth => pick(lang, "Summoned terminal width", "快捷终端宽度"),
            Self::DescQuakeWidth => pick(
                lang,
                "This share of the screen's width, centred.",
                "快捷终端占屏幕宽度的比例，居中显示。",
            ),
            Self::DescQuakeHotkeyTaken => pick(
                lang,
                "Another program is already using this key.",
                "该按键已被其他程序占用。",
            ),
            Self::RowQuakeHotkey => pick(lang, "Summon key", "唤出快捷键"),
            // **The English is one sentence on both machines and the Chinese
            // is not** (§13.32 ②): the Chinese says which system the key is
            // registered with, which is a fact the English never carried, and
            // that name is wrong off Windows.
            Self::DescQuakeHotkey => pick_platform(
                lang,
                platform,
                "Shows and hides the summoned terminal, from inside any other program.",
                "显示或隐藏快捷终端。在其他程序中同样有效。",
                "Shows and hides the summoned terminal, from inside any other program.",
                "显示或隐藏快捷终端。在其他程序中同样有效。",
            ),
            Self::RowQuakeProfile => pick(lang, "Profile", "配置文件"),
            Self::DescQuakeProfile => pick(
                lang,
                "The shell a new tab in the summoned terminal starts.",
                "快捷终端中新标签页启动的 shell。",
            ),
            Self::OptionQuakeProfileDefault => pick(lang, "Default profile", "默认配置文件"),
            Self::RowQuakeCommand => pick(lang, "Command on first summon", "首次唤出时运行"),
            Self::DescQuakeCommand => pick(
                lang,
                "Runs once, the first time you summon the terminal after starting Folio.",
                "Folio 每次启动后，在首次唤出时运行一次。",
            ),
            Self::RowQuakeTopGap => pick(lang, "Gap above it", "顶部间距"),
            Self::DescQuakeTopGap => pick(
                lang,
                "The gap between the top of the screen and the summoned terminal, in pixels.",
                "快捷终端与屏幕顶端之间的距离，单位为像素。",
            ),
            Self::RowQuakeRestore => pick(lang, "What comes back", "恢复内容"),
            Self::DescQuakeRestore => pick(
                lang,
                "What a new run of Folio puts back. A restored command is typed, not run.",
                "Folio 重新启动时恢复的内容。恢复的命令只填入输入行，不运行。",
            ),
            Self::OptionQuakeRestoreNothing => pick(lang, "Nothing", "不恢复"),
            Self::OptionQuakeRestoreFolders => pick(lang, "Tabs and folders", "标签页与目录"),
            Self::OptionQuakeRestoreFoldersAndCommands => pick(
                lang,
                "Tabs, folders, and a pinned tab's last command typed at its prompt",
                "标签页、目录，以及固定标签页的上一条命令填入输入行",
            ),
            Self::RowQuakeDismiss => pick(lang, "Hide it when it loses focus", "失去焦点时收起"),
            Self::DescQuakeDismiss => pick(
                lang,
                "Hides the summoned terminal when another window takes the focus.",
                "焦点移至其他窗口时收起快捷终端。",
            ),

            // ── the first-run card (§7.56) ─────────────────────────────────
            //
            // **Every Chinese line below was written for this card**, from an
            // English brief with no Chinese copy of any kind in front of the
            // writer — not this table's, not the README's. They are reproduced
            // here exactly as the design's own copy file holds them.
            Self::FirstRunTitle => pick(lang, "Welcome to Folio", "欢迎使用 Folio"),
            Self::FirstRunSettingsLine => pick(
                lang,
                "You can change these options in Settings.",
                "所有选项都可在设置中更改",
            ),
            Self::FirstRunLater => pick(lang, "Not now", "暂不"),
            Self::FirstRunDone => pick(lang, "Done", "完成"),
            Self::FirstRunRowUpdate => {
                pick(lang, "Check for Folio updates", "有 Folio 新版本时提醒")
            }
            Self::FirstRunRowExplorer11 => pick(
                lang,
                "Open any folder in Folio from its right-click menu",
                "在右键菜单中用 Folio 打开文件夹",
            ),
            Self::FirstRunRowExplorer10 => pick(
                lang,
                "Open any folder in Folio under Show more options",
                "在「显示更多选项」中用 Folio 打开文件夹",
            ),
            // 「整合」 and not 「集成」, on `CapNone`'s ruling above and for its
            // reason: one object may only have one name.
            Self::FirstRunRowClaude => pick(
                lang,
                "Mark the tab when Claude Code is waiting",
                "Claude Code 等待时标签页高亮",
            ),
            Self::FirstRunRowCodex => pick(
                lang,
                "Mark the tab when a Codex turn ends",
                "Codex 回合结束时标签页高亮",
            ),
            Self::FirstRunRowCopilot => pick(
                lang,
                "Mark the tab when Copilot CLI is waiting",
                "Copilot CLI 等待时标签页高亮",
            ),
            Self::FirstRunTipUpdate => pick(
                lang,
                "When a new version is out, Settings names it and offers the releases page.",
                "设置显示新版本号并提供发布页",
            ),
            Self::FirstRunTipExplorer => pick(
                lang,
                "Adds the entry for this Windows account only.",
                "为当前 Windows 账户注册此菜单项",
            ),
            Self::ShellProfileEncoding => pick(
                lang,
                "Unsupported profile encoding; expected UTF-8, UTF-8 BOM or UTF-16LE BOM.",
                "$PROFILE 的编码不受支持，需要 UTF-8、UTF-8 BOM 或 UTF-16LE BOM。",
            ),
            Self::ShellMarksVersion => pick(
                lang,
                "Unsupported integration marks version.",
                "整合记录的版本不受支持。",
            ),
            Self::ShellMarksPath => pick(
                lang,
                "Integration mark paths must be absolute.",
                "整合记录中的路径必须是绝对路径。",
            ),
            Self::ShellMarksProfileKind => pick(
                lang,
                "A recorded $PROFILE must be a .ps1 file.",
                "记录的 $PROFILE 必须是 .ps1 文件。",
            ),
            Self::ShellProfileUnchanged => pick(lang, "Folio profile unchanged", "$PROFILE 未改动"),
            Self::ShellProfileMigrated => pick(
                lang,
                "Updated Folio profile line",
                "已更新 $PROFILE 中的 Folio 整合行",
            ),
            Self::ShellProfileRemoved => pick(
                lang,
                "Removed Folio profile line",
                "已移除 $PROFILE 中的 Folio 整合行",
            ),
            Self::ShellProfileRefused => {
                pick(lang, "Could not change profile", "无法修改 $PROFILE")
            }
            Self::ShellProfileProbeFailed => pick(
                lang,
                "Could not query this PowerShell profile within five seconds.",
                "五秒内未能查到此 PowerShell 的 $PROFILE。",
            ),
            Self::ShellProfileUnlocated => pick(
                lang,
                "this PowerShell did not say where its $PROFILE is, so a Folio line there, if any, stays",
                "此 PowerShell 未报告 $PROFILE 位置，Folio 整合行（如有）保留。",
            ),
            Self::ShellProfileLink => pick(
                lang,
                "Symbolic links and reparse points are not edited.",
                "不修改符号链接和重解析点。",
            ),
            Self::ShellProfileHardLink => pick(
                lang,
                "This profile has hard links, possibly from a dotfile manager. Folio left it unchanged.",
                "$PROFILE 存在硬链接，可能来自配置文件管理工具。Folio 未做修改。",
            ),
            Self::ShellProfileReadOnly => pick(
                lang,
                "The profile is read-only or is not a regular file.",
                "$PROFILE 为只读，或不是普通文件。",
            ),
            Self::ShellProfileChangedElsewhere => pick(
                lang,
                "$PROFILE was changed elsewhere. Reload this page and try again.",
                "$PROFILE 已在别处被改动。重新加载此页后重试。",
            ),
            Self::ShellProfileOutsideAppData => pick(
                lang,
                "Folio's data folder is not in %APPDATA%\\Folio, so $PROFILE cannot load its script.",
                "Folio 的数据文件夹不在 %APPDATA%\\Folio 下，$PROFILE 无法加载它的脚本。",
            ),
            Self::ShellProfileChanged => pick(
                lang,
                "The profile changed during the operation; retry when the editor is finished.",
                "$PROFILE 在操作期间被改动，等编辑器关闭后重试。",
            ),
            Self::ShellProfileNothing => pick(
                lang,
                "No Folio profile lines found.",
                "未找到 Folio 整合行。",
            ),
            Self::ChangeNotStarted => pick(
                lang,
                "Folio could not start this change, so nothing was changed.",
                "Folio 无法开始这项更改，未做任何改动。",
            ),
            Self::ChangeStopped => pick(
                lang,
                "Folio stopped before this change finished.",
                "这项更改完成前 Folio 已停止。",
            ),

            // ── the application menu bar (M3-2, macOS) ─────────────────────
            //
            // The English is the platform's own vocabulary, title case, because
            // a menu bar is read beside every other application's and a row
            // spelled Folio's way would be the one row a reader has to stop at.
            //
            // **The Chinese column is macOS's own Chinese, word for word**, for
            // the same reason the English is the platform's: a Chinese Mac
            // draws 文件 编辑 显示 窗口 帮助 across every other bar on the
            // machine, and 拷贝 is what that machine calls Copy even though a
            // Windows reader would have written 复制. The rows AppKit builds
            // itself are the ones this is most load-bearing for — a reader
            // reaches for 隐藏其他 or 前置全部窗口 by habit and not by reading.
            Self::MenuBarFile => pick(lang, "File", "文件"),
            Self::MenuBarEdit => pick(lang, "Edit", "编辑"),
            Self::MenuBarView => pick(lang, "View", "显示"),
            Self::MenuBarWindow => pick(lang, "Window", "窗口"),
            Self::MenuBarHelp => pick(lang, "Help", "帮助"),
            Self::MenuAboutFolio => pick(lang, "About Folio", "关于 Folio"),
            Self::MenuServices => pick(lang, "Services", "服务"),
            Self::MenuHideFolio => pick(lang, "Hide Folio", "隐藏 Folio"),
            Self::MenuHideOthers => pick(lang, "Hide Others", "隐藏其他"),
            Self::MenuShowAll => pick(lang, "Show All", "全部显示"),
            Self::MenuQuitFolio => pick(lang, "Quit Folio", "退出 Folio"),
            Self::MenuCloseWindow => pick(lang, "Close Window", "关闭窗口"),
            Self::MenuUndo => pick(lang, "Undo", "撤销"),
            Self::MenuRedo => pick(lang, "Redo", "重做"),
            Self::MenuCut => pick(lang, "Cut", "剪切"),
            Self::MenuCopy => pick(lang, "Copy", "拷贝"),
            Self::MenuPaste => pick(lang, "Paste", "粘贴"),
            Self::MenuSelectAll => pick(lang, "Select All", "全选"),
            Self::MenuZoomWindow => pick(lang, "Zoom", "缩放"),
            Self::MenuBringAllToFront => pick(lang, "Bring All to Front", "前置全部窗口"),
            Self::MenuFolioHelp => pick(lang, "Folio Help", "Folio 帮助"),
            Self::UpdateCardUpdate => pick(lang, "Update", "更新"),
            Self::UpdateCardLater => pick(lang, "Later", "以后"),
            Self::UpdateCardSkip => pick(lang, "Skip", "跳过此版本"),
            Self::UpdateCardCancel => pick(lang, "Cancel", "取消"),
            Self::UpdateCardRestart => pick(lang, "Restart", "重启以更新"),
            Self::UpdateCardReleases => pick(lang, "Releases", "发布页"),
            Self::UpdateCardShowFolder => pick(lang, "Show folder", "显示文件夹"),
            Self::UpdateCardClose => pick(lang, "Close", "关闭"),
            Self::UpdateCardReady => pick(
                lang,
                "Ready. Running programs will close.",
                "准备就绪。正在运行的程序将被关闭。",
            ),
            Self::UpdateCardMayWarn => pick(
                lang,
                "Windows may warn about this update.",
                "Windows 可能会对此更新发出警告。",
            ),
            // The notification-area icon's menu (0.4.10 plan row 87, part 87b): the words the
            // shortcut list's `New window` and the Mac menu's `Quit Folio` already have.
            Self::TrayMenuShow => pick(lang, "Show Folio", "显示 Folio"),
            Self::TrayMenuNewWindow => pick(lang, "New window", "新建窗口"),
            Self::TrayMenuQuit => pick(lang, "Quit Folio", "退出 Folio"),
            Self::UpdateCardProgress => pick(
                lang,
                "{received} / {total} MB",
                "已下载 {received} / {total} MB",
            ),
            Self::UpdateCardNothingChanged => pick(lang, "Nothing changed.", "什么都没变。"),
            Self::UpdateCardRestored => pick(lang, "Previous version restored.", "已恢复旧版。"),
            Self::UpdateCardIncomplete => pick(lang, "Update incomplete.", "更新未完成。"),
            Self::UpdateCardTrial => pick(
                lang,
                "Changes made now may not be kept until Folio confirms the update. Keep Folio open until then.",
                "更新确认前，所做更改可能不会保留。保持 Folio 打开。",
            ),
            Self::UpdateCardUpdated => pick(lang, "Updated.", "已更新。"),
            Self::VersionUpToDate => pick(lang, "Up to date", "已是最新"),
            Self::VersionNotSigned => pick(
                lang,
                "This copy is not signed by Microsoft's signing service.",
                "这份 Folio 没有 Microsoft 签名服务的签名。",
            ),
            Self::VersionChecking => pick(lang, "Checking…", "检查中…"),
            Self::VersionCheck => pick(lang, "Check", "检查"),
            Self::VersionUpdateAndRestart => pick(lang, "Update and restart", "更新并重启"),
            Self::VersionCopyCommand => pick(lang, "Copy command", "复制命令"),
            Self::VersionRetry => pick(lang, "Retry", "重试"),
            Self::VersionOpenReleases => pick(lang, "Open the release page", "打开发布页"),
            Self::VersionWhatsNew => pick(lang, "What's new", "改了什么 ↗"),
            Self::VersionDetails => pick(lang, "Details", "详情"),
            Self::VersionAvailable => pick(lang, "{version} available", "有新版 {version}"),
            Self::VersionDownloading => pick(lang, "Downloading {version}", "正在下载 {version}"),
            Self::VersionVerifying => pick(lang, "Verifying {version}", "正在校验 {version}"),
            Self::VersionReady => pick(lang, "{version} ready", "{version} 已就绪"),
            Self::VersionRestart => pick(lang, "Restart…", "重启…"),
            Self::VersionRestarting => pick(lang, "Restarting…", "重启中…"),
            Self::VersionManaged => pick(
                lang,
                "{version} available · {command}",
                "有新版 {version} · {command}",
            ),
            Self::VersionFailed => pick(
                lang,
                "{version} was not installed.",
                "{version} 未成功安装。",
            ),
            Self::VersionFailedRestored => pick(
                lang,
                "{version} was not installed. The previous version was restored.",
                "{version} 安装未成功，已恢复旧版。",
            ),
            Self::VersionFailedIncomplete => pick(
                lang,
                "The update to {version} is incomplete.",
                "{version} 的更新未完成。",
            ),
            Self::VersionLastChecked => pick(lang, "Last checked: {when}", "上次检查：{when}"),
            Self::VersionNeverChecked => pick(lang, "Never", "从未"),
            Self::VersionJustNow => pick(lang, "just now", "刚刚"),
            Self::VersionMinutesAgo => pick(lang, "{count} minutes ago", "{count} 分钟前"),
            Self::VersionHoursAgo => pick(lang, "{count} hours ago", "{count} 小时前"),
            Self::VersionDaysAgo => pick(lang, "{count} days ago", "{count} 天前"),
            // The singular of each unit. Chinese does not inflect a counted
            // noun, so its column is the plural entry's own.
            Self::VersionOneMinuteAgo => match lang {
                Lang::English => "{count} minute ago",
                Lang::Chinese => Self::VersionMinutesAgo.on(lang, platform),
            },
            Self::VersionOneHourAgo => match lang {
                Lang::English => "{count} hour ago",
                Lang::Chinese => Self::VersionHoursAgo.on(lang, platform),
            },
            Self::VersionOneDayAgo => match lang {
                Lang::English => "{count} day ago",
                Lang::Chinese => Self::VersionDaysAgo.on(lang, platform),
            },
            Self::VersionSettingsAvailable => pick(
                lang,
                "Settings · {version} available",
                "设置 · 有新版 {version}",
            ),
            Self::UpdateFailedUnsupported => pick(
                lang,
                "Folio cannot update itself here.",
                "Folio 无法在此处自行更新。",
            ),
            Self::UpdateFailedStopped => pick(lang, "Download stopped.", "下载已停止。"),
            Self::UpdateFailedBusy => pick(
                lang,
                "Another update is in progress.",
                "另一项更新正在进行。",
            ),
            Self::UpdateFailedJournal => {
                pick(lang, "The update could not be saved.", "更新无法保存。")
            }
            Self::UpdateFailedSums => pick(lang, "Checksum mismatch.", "校验和不匹配。"),
            Self::UpdateFailedMount => {
                pick(lang, "The image could not be opened.", "镜像无法打开。")
            }
            Self::UpdateFailedIdentity => {
                pick(lang, "The update is not verified.", "更新未通过验证。")
            }
            Self::UpdateFailedUnvouched => pick(
                lang,
                "The update is not vouched for.",
                "更新未获发布声明担保。",
            ),
            Self::UpdateFailedCopy => {
                pick(lang, "The update could not be copied.", "更新无法复制。")
            }
            Self::UpdateFailedClone => pick(
                lang,
                "The current version could not be kept.",
                "当前版本无法保留。",
            ),
            Self::UpdateFailedSpace => pick(
                lang,
                "{size} MB more disk space needed.",
                "还需要 {size} MB 磁盘空间。",
            ),
            Self::UpdateFailedTrial => {
                pick(lang, "The new version did not start.", "新版本未能启动。")
            }
            Self::UpdateFailedTrialRunning => {
                pick(lang, "The update did not finish.", "更新尚未完成。")
            }
            Self::UpdateFailedInterrupted => pick(
                lang,
                "The update was interrupted before the new version started.",
                "新版本启动前更新中断。",
            ),
            Self::UpdateFailedTooOld => pick(
                lang,
                "This version is too old to update itself. Download the new version.",
                "此版本过旧，无法自行更新。下载新版本。",
            ),
            Self::UpdateFailedNewer => pick(
                lang,
                "An update by a newer Folio is not finished.",
                "较新版本的 Folio 发起的更新尚未完成。",
            ),
            Self::UpdateFailedUnreadable => pick(
                lang,
                "The update record cannot be read.",
                "无法读取更新记录。",
            ),
            Self::UpdateCardNewer => pick(
                lang,
                "It finishes when you next sign in, or when you start Folio {version}.",
                "下次登录或启动 Folio {version} 时完成。",
            ),
            Self::UpdateCardNewerUnnamed => pick(
                lang,
                "It finishes when you next sign in.",
                "下次登录时完成。",
            ),
            Self::UpdateCardNotKept => pick(
                lang,
                "{detail} Changes made in this session are not kept.",
                "{detail}本次运行中的更改不会保留。",
            ),
            Self::UpdateFailedUntried => pick(
                lang,
                "The update stopped before the new version started.",
                "更新在新版本启动前停止。",
            ),
            Self::UpdateFailedJournalHeld => pick(
                lang,
                "Another program held the update record open: {error}",
                "另一个程序占用了更新记录：{error}",
            ),
            Self::UpdateFailedFileHeld => pick(
                lang,
                "Another program held {file} open: {error}",
                "另一个程序占用了 {file}：{error}",
            ),
            Self::UpdateCardTrialNotKept => pick(
                lang,
                "{detail} Changes made before Folio confirmed the update were not kept.",
                "{detail}更新确认前所做的更改没有保留。",
            ),
            Self::UpdateFailedUndone => pick(lang, "The update was undone.", "更新已撤销。"),
            Self::UpdateCardUndone => pick(
                lang,
                "Changes made in Folio {version} were not kept.",
                "在 Folio {version} 中所做的更改没有保留。",
            ),
            Self::AgentHooksDuplicateKey => pick(
                lang,
                "This file names one key twice where Folio’s hooks go, so nothing was written.",
                "此文件在 Folio 的 hook 所在位置重复使用了同一个键，因此未写入。",
            ),
            Self::AgentHooksSpliceRefused => pick(
                lang,
                "Folio could not change only its own lines in this file, so nothing was written.",
                "Folio 无法只改动此文件中属于自己的行，因此未写入。",
            ),
            Self::AgentHooksUnreadable => pick(
                lang,
                "This file is in a form Folio cannot read. Folio does not change the file.",
                "Folio 无法识别此文件的格式。Folio 不改动此文件。",
            ),
            Self::AgentConfigNoBackup => pick(
                lang,
                "A copy of your own file could not be kept, so nothing was written.",
                "无法为你的文件保留副本，因此未写入。",
            ),
            Self::AgentCodexNotifyTaken => pick(
                lang,
                "Codex already runs a notify program of your own.",
                "Codex 已在运行你自己的 notify 程序。",
            ),
            Self::AgentCopilotFileTaken => pick(
                lang,
                "A hook file of your own already has this name.",
                "已有一个同名的 hook 文件，属于你自己。",
            ),
            Self::AgentHooksOtherCopy => pick(
                lang,
                "These hooks run another Folio: {path}. On points the hooks at this Folio.",
                "这些 hook 运行的是另一个 Folio：{path}。开启后 hook 改为指向这个 Folio。",
            ),
            Self::AgentHooksUnclassified => pick(
                lang,
                "An entry here looks like Folio’s, in a form Folio never wrote. Folio does not change the entry.",
                "此处有一项看似属于 Folio，但格式不是 Folio 写过的。Folio 不改动这一项。",
            ),
            Self::AgentHooksRepairedClaude => pick(
                lang,
                "Claude Code hooks now point at this Folio.",
                "Claude Code 的 hook 已改为指向这个 Folio。",
            ),
            Self::AgentHooksRepairedCodex => pick(
                lang,
                "Codex now notifies this Folio.",
                "Codex 已改为通知这个 Folio。",
            ),
            Self::AgentHooksRepairedCopilot => pick(
                lang,
                "Copilot hooks now point at this Folio.",
                "Copilot 的 hook 已改为指向这个 Folio。",
            ),
            Self::DescResumeAgentsNeedsHooks => pick(
                lang,
                "Resume needs this Folio’s hooks for: {agents}.",
                "恢复会话需要此 Folio 的 hook：{agents}。",
            ),
            Self::AgentHooksDuplicateKeyRow => pick(
                lang,
                "This file names one key twice where Folio’s hooks go. Folio does not change the file.",
                "此文件在 Folio 的 hook 所在位置重复使用了同一个键。Folio 不改动此文件。",
            ),
            Self::AgentHooksPlaced => pick(
                lang,
                "An entry of Folio’s under {events} is one Folio did not put there. Folio does not change it.",
                "{events} 下有一项 Folio 的条目并非由 Folio 放在此处。Folio 不改动这一项。",
            ),
            Self::AgentHooksRepairHeld => pick(
                lang,
                "Folio repairs these hooks once the update is confirmed.",
                "更新确认后，Folio 会修复这些 hook。",
            ),
            Self::AgentHooksRepairRefused => pick(
                lang,
                "Folio could not repair these hooks: {reason}",
                "Folio 未能修复这些 hook：{reason}",
            ),
            Self::AgentHooksBeingRepaired => pick(
                lang,
                "Folio is updating this file. Try again.",
                "Folio 正在更新此文件，请稍后再试。",
            ),
            Self::CategoryConnectors => pick(lang, "CONNECTORS", "连接器"),
            Self::NavConnectors => pick(lang, "Connectors", "连接器"),
            Self::RowMailAccounts => pick(lang, "Mail accounts", "邮件账户"),
            Self::DescMailAccounts => pick(
                lang,
                "The accounts Folio reads and sends mail with. Their app passwords are kept in the system's secret store.",
                "收发邮件所用的账户。应用密码保存在系统的凭据存储中。",
            ),
            Self::MailAddAccount => pick(lang, "Add account…", "添加账户…"),
            Self::MailRemove => pick(lang, "Remove", "移除"),
            Self::MailTest => pick(lang, "Test", "测试"),
            Self::MailOutcomeConnected => pick(lang, "Connected", "已连接"),
            Self::MailOutcomeRefused => pick(lang, "Refused", "被拒绝"),
            Self::MailOutcomeNoTls => pick(lang, "No TLS", "无 TLS"),
            Self::MailOutcomeUnreachable => pick(lang, "Unreachable", "无法连接"),
            Self::MailNoteTesting => pick(lang, "Testing…", "正在测试…"),
            Self::MailNoteRemoving => pick(lang, "Removing…", "正在移除…"),
            Self::MailNoteNotRemoved => pick(
                lang,
                "The app password could not be removed, so the account stays.",
                "应用密码无法移除，账户保留。",
            ),
            Self::RowMailName => pick(lang, "Name", "名称"),
            Self::DescMailName => pick(
                lang,
                "Shown in the list. The address when empty.",
                "显示在账户列表中。留空时显示邮件地址。",
            ),
            Self::RowMailAddress => pick(lang, "Address", "邮件地址"),
            Self::DescMailAddress => {
                pick(lang, "The account's mail address.", "此账户的邮件地址。")
            }
            Self::RowMailLogin => pick(lang, "User name", "用户名"),
            Self::DescMailLogin => pick(
                lang,
                "The name both servers log in with. The address when empty.",
                "登录收信与发信服务器时使用的名称。留空时使用邮件地址。",
            ),
            Self::RowMailIncoming => pick(lang, "Incoming (IMAP)", "收信 (IMAP)"),
            Self::DescMailIncoming => pick(
                lang,
                "Host and port, such as imap.example.com:993.",
                "主机名和端口，例如 imap.example.com:993。",
            ),
            Self::RowMailIncomingTls => pick(lang, "Incoming TLS", "收信 TLS"),
            Self::RowMailOutgoing => pick(lang, "Outgoing (SMTP)", "发信 (SMTP)"),
            Self::DescMailOutgoing => pick(
                lang,
                "Host and port, such as smtp.example.com:465.",
                "主机名和端口，例如 smtp.example.com:465。",
            ),
            Self::RowMailOutgoingTls => pick(lang, "Outgoing TLS", "发信 TLS"),
            Self::DescMailTls => pick(
                lang,
                "TLS from the first byte, or STARTTLS after the greeting.",
                "选 TLS 时连接一开始就加密；选 STARTTLS 时在服务器问候后加密。",
            ),
            Self::RowMailPassword => pick(lang, "App password", "应用密码"),
            Self::DescMailPassword => pick(
                lang,
                "Issued by the provider; an organization's account may offer none. Changing the account's password may end it.",
                "由邮件服务商生成；组织的账户可能不提供。更改账户密码可能使其失效。",
            ),
            Self::MailAddVerb => pick(lang, "Add", "添加"),
            Self::MailNoteAdding => pick(lang, "Adding…", "正在添加…"),
            Self::MailKeepRefused => pick(
                lang,
                "The app password could not be kept. Nothing was added.",
                "应用密码无法保存，账户未添加。",
            ),
            Self::MailRefusalMissing => pick(lang, "Required.", "此项必填。"),
            Self::MailRefusalHostPort => {
                pick(lang, "Write it as host:port.", "按 host:port 格式填写。")
            }
            Self::MailRefusalAddress => pick(
                lang,
                "Write it as name@domain.",
                "按 name@domain 格式填写。",
            ),
            Self::MailAddNotWritten => pick(
                lang,
                "Settings could not be saved. Nothing was added.",
                "设置无法保存，账户未添加。",
            ),
            Self::MailAddNoNumber => {
                pick(lang, "No more accounts can be added.", "无法再添加账户。")
            }
            Self::MailNoteChecking => pick(lang, "Checking…", "正在检查…"),
            Self::MailNoteNotKept => pick(
                lang,
                "No app password is kept. Remove the account and add it again.",
                "未保存应用密码。移除此账户后重新添加。",
            ),
            Self::MailNoteUnfinished => pick(
                lang,
                "Did not finish. Folio checks again at its next start.",
                "未完成。Folio 下次启动时重新检查。",
            ),
            Self::CleanupMailRevoke => pick(
                lang,
                "Its app password still works at the provider until you revoke it there.",
                "应用密码在邮件服务商处撤销前仍然有效。",
            ),
            Self::MailOptionTls => pick(lang, "TLS", "TLS"),
            Self::MailOptionStartTls => pick(lang, "STARTTLS", "STARTTLS"),
            Self::BrowserOpenInProfile => pick(lang, "Open in profile ▸", "用浏览器档案打开 ▸"),
            Self::BrowserProfileBlank => pick(lang, "Blank", "空白"),
            Self::BrowserProfileNew => pick(lang, "New profile…", "新建档案…"),
            Self::BrowserProfileFolio => pick(lang, "Folio", "Folio"),
            Self::RowBrowserProfiles => pick(lang, "Browser profiles", "浏览器档案"),
            Self::DescBrowserProfiles => pick(
                lang,
                "Each keeps its own sign-ins. A page opens in one from its ⌄ menu.",
                "Each keeps its own sign-ins. A page opens in one from its ⌄ menu.",
            ),
            Self::BrowserProfileRename => pick(lang, "Rename…", "重命名…"),
            Self::BrowserProfileDelete => pick(lang, "Delete", "删除"),
            Self::BrowserProfileAsk => pick(lang, "Ask before acting", "操作前询问"),
            Self::BrowserProfileSocial => pick(lang, "Social sites", "社交网站"),
            Self::BrowserProfileNotDeleted => pick(
                lang,
                "A page or browser of this profile is still open, so it stays.",
                "A page or browser of this profile is still open, so it stays.",
            ),
            Self::RowBrowserProfileName => pick(lang, "Name", "名称"),
            Self::DescBrowserProfileName => pick(
                lang,
                "Shown in a page's ⌄ menu.",
                "Shown in a page's ⌄ menu.",
            ),
            Self::BrowserProfileAddVerb => pick(lang, "Add", "添加"),
            Self::BrowserProfileRenameVerb => pick(lang, "Rename", "重命名"),
            Self::BrowserProfileNameMissing => pick(lang, "Type a name.", "Type a name."),
            Self::BrowserProfileNameMalformed => pick(
                lang,
                "At most 64 characters, on one line.",
                "At most 64 characters, on one line.",
            ),
            Self::BrowserProfileNameTaken => pick(
                lang,
                "Another profile has this name.",
                "Another profile has this name.",
            ),
            Self::BrowserProfileNoNumber => pick(
                lang,
                "No more profiles can be added.",
                "No more profiles can be added.",
            ),
            Self::BrowserProfileAddNotWritten => pick(
                lang,
                "Settings could not be saved. No profile was added.",
                "Settings could not be saved. No profile was added.",
            ),
            Self::BrowserProfileNotThisFolio => pick(
                lang,
                "Another Folio is running. Add and delete profiles there.",
                "Another Folio is running. Add and delete profiles there.",
            ),
            Self::BrowserProfileDeleting => pick(lang, "Deleting…", "Deleting…"),
            Self::BrowserProfileFolderLeft => pick(
                lang,
                "Its folder could not be deleted. Delete tries again.",
                "Its folder could not be deleted. Delete tries again.",
            ),
            Self::BrowserProfileFolderNotFound => pick(
                lang,
                "Its folder could not be found. Delete tries again.",
                "Its folder could not be found. Delete tries again.",
            ),
            Self::BrowserProfileDeleteNotWritten => pick(
                lang,
                "Settings could not be saved, so it stays.",
                "Settings could not be saved, so it stays.",
            ),
            // The three answers' words are the owner's (C5, 2026-11-03: 允许 · 拒绝 · 始终允许);
            // the rest of the card's Chinese, the builder's, reviewed in Chinese pass 6.
            Self::GrantCardAllow => pick(lang, "Allow", "允许"),
            Self::GrantCardDeny => pick(lang, "Deny", "拒绝"),
            Self::GrantCardAlwaysAllow => pick(lang, "Always allow", "始终允许"),
            Self::GrantCardAsksRead => pick(
                lang,
                "{agent} asks to read {resource}",
                "{agent} 请求读取「{resource}」",
            ),
            Self::GrantCardAsksOperate => pick(
                lang,
                "{agent} asks to use {resource}",
                "{agent} 请求使用「{resource}」",
            ),
            Self::GrantCardAsksWrite => pick(
                lang,
                "{agent} asks to write through {resource}",
                "{agent} 请求通过「{resource}」写入",
            ),
            Self::GrantCardReason => pick(lang, "{agent} says: {reason}", "{agent} 说：{reason}"),
            Self::GrantCardAnAgent => pick(lang, "An agent", "某个 agent"),
            Self::GrantCardNoLongerAsked => pick(lang, "No longer asked", "已不再询问"),
            Self::GrantStripMore => pick(lang, "{n} more", "还有 {n} 个"),
            Self::GrantStripWaiting => pick(
                lang,
                "{agent} is waiting for your answer",
                "{agent} 正在等待你的回答",
            ),
            Self::GrantStripShow => pick(lang, "Show", "显示"),
            // The builder's Chinese (T-05-MCP-PANE-TOOLS), for the Chinese pass to review.
            Self::QuestionAnswer => pick(lang, "Answer", "回答"),
            // The builder's Chinese for the calendars (T-05-ICS-READER), reviewed in Chinese pass 6.
            Self::RowCalendars => pick(lang, "Calendars", "日历"),
            Self::DescCalendars => pick(
                lang,
                "The calendars Folio reads. Their private addresses are kept in the system's secret store.",
                "Folio 读取的日历。私密地址保存在系统的凭据存储中。",
            ),
            Self::CalendarAddCalendar => pick(lang, "Add calendar…", "添加日历…"),
            Self::DescCalendarName => pick(
                lang,
                "Shown in the list. The address's host when empty.",
                "显示在日历列表中。留空时显示地址中的主机名。",
            ),
            Self::RowCalendarAddress => pick(lang, "ICS address", "ICS 地址"),
            Self::DescCalendarAddress => pick(
                lang,
                "The calendar's private address in iCal format, https or webcal. Never shown.",
                "日历的 iCal 格式私密地址，以 https 或 webcal 开头。始终不显示。",
            ),
            Self::CalendarOutcomeReachable => pick(lang, "Reachable", "可访问"),
            Self::CalendarOutcomeNotACalendar => pick(lang, "Not a calendar", "不是日历"),
            Self::CalendarRefusalAddress => pick(
                lang,
                "Paste an address that starts with https:// or webcal://.",
                "粘贴以 https:// 或 webcal:// 开头的地址。",
            ),
            Self::CalendarKeepRefused => pick(
                lang,
                "The address could not be kept. Nothing was added.",
                "地址无法保存，日历未添加。",
            ),
            Self::CalendarAddNotWritten => pick(
                lang,
                "Settings could not be saved. Nothing was added.",
                "设置无法保存，日历未添加。",
            ),
            Self::CalendarAddNoNumber => {
                pick(lang, "No more calendars can be added.", "无法再添加日历。")
            }
            Self::CalendarNoteNotRemoved => pick(
                lang,
                "The address could not be removed, so the calendar stays.",
                "地址无法移除，日历保留。",
            ),
            Self::CalendarNoteNotKept => pick(
                lang,
                "No address is kept. Remove the calendar and add it again.",
                "未保存地址。移除此日历后重新添加。",
            ),
            Self::CleanupCalendarReset => pick(
                lang,
                "Its private address still opens the calendar until you reset it at the provider.",
                "私密地址在日历服务商处重置前仍可打开此日历。",
            ),
            Self::RowMcpClaude => pick(lang, "Claude Code MCP entry", "Claude Code 的 MCP 条目"),
            Self::DescMcpClaude => pick(
                lang,
                "Lets Claude Code use Folio's tools. Adds an entry named folio to ~/.claude.json, or $CLAUDE_CONFIG_DIR/.claude.json.",
                "让 Claude Code 使用 Folio 的工具。在 ~/.claude.json 或 $CLAUDE_CONFIG_DIR/.claude.json 中添加名为 folio 的条目。",
            ),
            Self::RowMcpCodex => pick(lang, "Codex MCP entry", "Codex 的 MCP 条目"),
            Self::DescMcpCodex => pick(
                lang,
                "Lets Codex use Folio's tools. Adds an entry named folio to ~/.codex/config.toml, or $CODEX_HOME/config.toml.",
                "让 Codex 使用 Folio 的工具。在 ~/.codex/config.toml 或 $CODEX_HOME/config.toml 中添加名为 folio 的条目。",
            ),
            Self::McpEntryTheirs => pick(
                lang,
                "The entry named folio here runs {program}. Folio does not change it.",
                "此处名为 folio 的条目运行 {program}。Folio 不改动它。",
            ),
            Self::McpEntryOtherCopy => pick(
                lang,
                "This entry runs another Folio: {path}. On points it at this Folio.",
                "此条目运行的是另一个 Folio：{path}。开启后改为指向这个 Folio。",
            ),
            Self::McpEntryRepairHeld => pick(
                lang,
                "Folio repairs this entry once the update is confirmed.",
                "更新确认后，Folio 会修复此条目。",
            ),
            Self::McpEntryNotRemoved => pick(lang, "The entry was not removed.", "条目未移除。"),
            Self::McpEntryShadowed => pick(
                lang,
                "In {folder}, a project's own entry named folio is used instead.",
                "在 {folder} 中，项目自己的 folio 条目优先使用。",
            ),
            Self::RowAgentApproval => pick(lang, "Agent approval", "Agent 的确认"),
            Self::DescAgentApproval => pick(
                lang,
                "Adding Folio asks nothing. The agent's approval setting decides when it asks.",
                "添加 Folio 时 agent 不会询问。何时询问由 agent 自己的确认设置决定。",
            ),
            Self::CodexApprovalMode => pick(lang, "Codex: {mode}", "Codex 确认方式：{mode}"),
            Self::RowAuthorized => pick(lang, "Authorized", "已授权"),
            Self::DescAuthorized => pick(
                lang,
                "Your Always allow answers, kept for each program and its folder. They do not stop a program running as you.",
                "你的「始终允许」，按程序和其配置文件夹记录。它们挡不住以你的身份运行的程序。",
            ),
            Self::GrantRevoke => pick(lang, "Revoke", "撤销"),
            Self::GrantNoteSaving => pick(lang, "Saving…", "正在保存…"),
            Self::GrantNoteRevoking => pick(lang, "Revoking…", "正在撤销…"),
            Self::GrantStillAllowed => pick(
                lang,
                "Still allowed while signed-in profiles are always allowed.",
                "总开关开启时仍然允许。",
            ),
            Self::GrantClassRead => pick(lang, "Read", "读取"),
            Self::GrantClassUse => pick(lang, "Use", "使用"),
            Self::GrantClassWrite => pick(lang, "Write", "写入"),
            Self::GrantResourceOtherTabs => pick(lang, "Other tabs", "其他标签页"),
            Self::GrantResourceRemoved => pick(lang, "Removed", "已删除"),
            Self::RowSignedInProfiles => pick(
                lang,
                "Signed-in profiles are always allowed",
                "已登录的档案一律允许",
            ),
            Self::DescSignedInProfiles => pick(
                lang,
                "Agents use your browser profiles without a card. Social sites' posts, replies and likes are still asked.",
                "agent 使用浏览器档案时不弹出卡片。社交网站上的发帖、回复和点赞仍然每次询问。",
            ),
            Self::RowHostedServers => pick(lang, "Hosted servers", "托管的服务器"),
            Self::DescHostedServers => pick(
                lang,
                "A trusted server's tools marked read-only count as reads.",
                "受信任服务器中标为只读的工具按读取处理。",
            ),
            Self::HostedTrusted => pick(lang, "Trusted", "受信任"),
            Self::HostedNotTrusted => pick(lang, "Not trusted", "不受信任"),
            Self::HostedServersUnreadable => pick(
                lang,
                "mcp-servers.json could not be read.",
                "无法读取 mcp-servers.json。",
            ),
            Self::AgentsListNone => pick(lang, "None.", "无。"),
            Self::McpEntryTakeOver => pick(
                lang,
                "Another Folio owns this entry: {path}. Press again within 30 seconds to use this copy.",
                "此条目属于另一个 Folio 副本：{path}。30 秒内再按一次，即可改用此副本。",
            ),
            Self::McpEntryLeftOther => pick(
                lang,
                "Entry kept for another Folio:",
                "已为另一个 Folio 副本保留条目：",
            ),
            Self::McpEntryNotRecorded => pick(
                lang,
                "The entry changed, but Folio could not record it.",
                "条目已更改，但 Folio 未能记录。",
            ),
            Self::McpEntryNotFolios => pick(
                lang,
                "The entry named folio here is not Folio's. Folio does not change it.",
                "此处名为 folio 的条目不属于 Folio。Folio 不改动它。",
            ),
            Self::McpEntryOwnerUnknown => pick(
                lang,
                "Folio could not verify the program at this path. Folio does not change it.",
                "Folio 无法确认此路径上的程序。Folio 不改动它。",
            ),
            Self::GrantResourceNotRead => pick(lang, "Not read yet", "尚未读取"),
            Self::GrantResourceUnreadable => pick(lang, "Unreadable", "无法读取"),
            Self::RowAgentAccounts => pick(lang, "Accounts", "账户"),
            Self::DescAgentAccounts => pick(
                lang,
                "Mail and calendar accounts are on the Connectors page.",
                "邮件和日历账户在「连接器」页面中。",
            ),
            Self::UpdateCardRestartMissed => {
                pick(lang, "The restart did not happen.", "未能重启。")
            }
            Self::ShellDidNotStart => pick(lang, "Shell not started", "Shell 未启动"),
            Self::ShellBirthDeath => pick(lang, "exited at birth", "启动即退出"),
            Self::ShellEndedBySystem => {
                pick(lang, "Ended by the system at shutdown", "关机时被系统结束")
            }
            Self::CodexHooksInToml => pick(
                lang,
                "Codex's hooks are in its config.toml. Folio adds its own only to hooks.json, so it changed nothing.",
                "Codex 的 hook 写在 config.toml 中。Folio 只在 hooks.json 中添加自己的 hook，因此未做修改。",
            ),
            Self::CodexHooksFileIgnored => pick(
                lang,
                "Codex cannot read this hooks.json as it is, so a hook added to it would never run.",
                "Codex 无法读取当前的 hooks.json，添加的 hook 不会运行。",
            ),
            Self::CodexHookPathBrackets => pick(
                lang,
                "Windows PowerShell cannot run Folio from this path because of the [ or ] in it, so Codex's hook would fail. Move Folio to a folder without [ or ].",
                "路径中的 [ 或 ] 使 Windows PowerShell 无法运行 Folio，Codex 的 hook 会失败。请将 Folio 移到不含 [ 或 ] 的文件夹。",
            ),
            Self::CodexConfigUnreadable => pick(
                lang,
                "Codex's config.toml is in a form Folio cannot read. Folio does not change the file.",
                "Folio 无法识别 Codex 的 config.toml 格式。Folio 不改动此文件。",
            ),
            Self::CodexHookAddedToast => pick(
                lang,
                "Hook added. Codex asks once to trust it, the next time it starts.",
                "已添加 hook。Codex 下次启动时会请你确认一次是否信任。",
            ),
            Self::CodexHookRemovedConfigLeft => pick(
                lang,
                "Folio's hook was removed from hooks.json, and config.toml was left as it was",
                "已从 hooks.json 移除 Folio 的 hook，config.toml 保持原样",
            ),
            Self::CodexNoHookConfigLeft => pick(
                lang,
                "hooks.json held no hook of Folio's, and config.toml was left as it was",
                "hooks.json 中没有 Folio 的 hook，config.toml 保持原样",
            ),
            Self::AgentHooksRepairedCodexHook => pick(
                lang,
                "Codex's hook now points at this Folio. Codex asks once to trust the new path.",
                "Codex 的 hook 已改为指向这个 Folio。Codex 会请你确认一次是否信任新路径。",
            ),
        }
    }

    /// **The two columns of the platform table** — every string
    /// [`pick_platform`] holds has exactly these two readings, and `OtherUnix`
    /// is the second one.
    ///
    /// The tests walk this rather than all three [`HostPlatform`] values, so
    /// that [`Self::CHINESE_PENDING`] can name a column instead of naming a
    /// platform twice.
    ///
    /// **Down here and not beside `pick_platform`**, where it reads better, for
    /// a reason worth knowing before moving it back:
    /// [`no_profile_title_has_been_pulled_into_the_language_table`] reads this
    /// file's own source as far as the *first* `#[cfg(test)]`, so a test-only
    /// item written above the table moves that cut. (The cut is already in the
    /// wrong place — see that test's own note — and this constant is not going
    /// to be what moves it further.)
    #[cfg(test)]
    const PLATFORM_COLUMNS: [HostPlatform; 2] = [HostPlatform::Windows, HostPlatform::MacOs];

    /// The entries whose two columns are allowed to be the same string.
    ///
    /// Listed by hand, one line per reason, which is what the two pins below
    /// promised when they were written: an entry that is *only* a name has
    /// nothing to translate, and translating it would be inventing a word the
    /// program is not called. Every entry not on this list must differ between
    /// the columns and must carry Chinese in the Chinese one.
    #[cfg(test)]
    const UNTRANSLATED: [Self; 13] = [
        // The class of program the page is about, and the word every one of them
        // calls itself — Claude Code, codex — in Chinese prose as much as in
        // English. A page named 「代理」 would be naming a proxy server (user
        // ruling 2026-08-25).
        Self::CategoryAgents,
        // The same word in the rail. A second entry and not a reuse of the
        // heading's, for `FilesViewFiles`'s reason: case is content in this
        // table, and the two columns are two literals.
        Self::NavAgents,
        // The program's name. It appears untranslated inside a dozen sentences
        // in this table already; a tab that named it in Chinese would be naming
        // something else.
        Self::FilesViewGit,
        // The same proper noun again, on the card a refused write raises.
        // A second entry and not a reuse of the tab's, for the reason
        // `FilesViewFiles` is not `SeatFiles`: shortening the segmented
        // control must not be a change to a toast.
        Self::GitToastTitle,
        // The uninstaller's report names six folders of `~/Library` by the names
        // macOS gives them on disk (T-UNINSTALL-UX): a reader looks for exactly
        // that name in Finder, and a translated one names no folder.
        Self::CleanupMarkApplicationSupport,
        Self::CleanupMarkWebKit,
        Self::CleanupMarkCaches,
        Self::CleanupMarkHttpStorages,
        Self::CleanupMarkPreferences,
        Self::CleanupMarkSavedState,
        // The mail form's TLS picker (0.5.0 T-05-CONNECTOR-ACCOUNTS): the two protocols by the
        // names a provider's help page gives them, in a Chinese page as much as an English one.
        Self::MailOptionTls,
        Self::MailOptionStartTls,
        // Folio's own browser profile in a page's ⌄ menu (0.5.0 T-05-BROWSER-PROFILES): the
        // product's name, which a dozen sentences of this table already leave as it is.
        Self::BrowserProfileFolio,
    ];

    /// **The entries whose Chinese column holds no word**: placeholders and
    /// punctuation only — a joiner between names or clauses, or a frame around
    /// two values whose words arrive at run time.
    ///
    /// Not [`Self::UNTRANSLATED`]: these do differ from the English, by the
    /// punctuation Chinese writes (`、`, `；`, `：`, `。`). They are exempt from
    /// the Han-character pin because a correct Chinese column has nothing for
    /// that pin to find, and held to a pin of their own instead: what is left
    /// once the placeholders are taken out is CJK or full-width punctuation
    /// (U+3000–303F, U+FF00–FFEF) and nothing else: no ASCII, so the English
    /// column copied over fails, and no Han, so a row with words listed here fails.
    #[cfg(test)]
    const PUNCTUATION_ONLY: [Self; 5] = [
        Self::ListSeparator,
        Self::CopyBackNounsLast,
        Self::MergeClauseSeparator,
        Self::MergedProfileValue,
        Self::MergeFileLine,
    ];

    /// **The uninstaller's inventory rows that name a Windows thing** — the second
    /// exemption of `no_string_a_mac_reader_meets_names_a_windows_program`
    /// (T-UNINSTALL-UX).
    ///
    /// Not [`Self::WINDOWS_ONLY_SURFACES`], whose claim is that no Mac draws the
    /// entry: the uninstaller's report has one line per row of its inventory on
    /// every platform, and on a Mac these say `not present`. The line names what
    /// was looked for, and on a Mac that is the Windows thing the inventory lists.
    /// Their words were printed in English on every platform before this ticket;
    /// the table only gives them a Chinese column.
    #[cfg(test)]
    const UNINSTALL_REPORT_MARKS: &'static [Self] = &[
        Self::CleanupMarkProfiles,
        Self::CleanupMarkPsReadLine,
        Self::CleanupMarkExplorer,
        Self::CleanupMarkExplorerPackage,
        Self::CleanupMarkExplorerClassic,
    ];

    /// **The entries whose Chinese has not been written yet**, standing with the English in both
    /// columns until it is.
    ///
    /// A second list and emphatically not four more lines in [`Self::UNTRANSLATED`], which is a
    /// list of entries that are *not translated on purpose* — a proper noun, a word that is the
    /// same in both languages. Every entry here is one somebody still owes a sentence for, and the
    /// two lists must not be read as one: this one is meant to be empty, and an entry filed in the
    /// other one would never be looked at again.
    ///
    /// **It has to empty before a release**, and what enforces that is that it is short enough to
    /// read and named for exactly what it is. `docs/DESIGN.md` §7.59 names the ruling that
    /// created it.
    ///
    /// **An entry is a pair, because the debt is owed on one column of one
    /// platform** (§13.32 ②). `Reveal in Explorer` has had its Chinese since the
    /// file tree was written and `Reveal in Finder` has not; a list that named
    /// the *entry* would take the Windows half out of every completeness check
    /// to excuse the Mac half, which is how a translated sentence quietly stops
    /// being checked. The source marker beside each of these is `// zh: pending
    /// <TICKET>` on the literal itself, naming the ticket that left the
    /// Chinese owed (`// zh: pending E1`) — grep is how the copywriter finds them,
    /// and this list is how the build refuses to forget them.
    /// **The entries no Mac ever draws** — the exemption list of
    /// `no_string_a_mac_reader_meets_names_a_windows_program` (§13.32 ②).
    ///
    /// Each of these belongs to a surface that does not exist off Windows, so
    /// its wording is byte for byte what it was and naming Explorer, PSReadLine
    /// or a `.msix` in it is the entry being *correct*. The list is by hand and
    /// grouped by surface, for [`Self::UNTRANSLATED`]'s reason: an entry that
    /// slips onto it silently is an English sentence in a Chinese window, and an
    /// entry that slips onto *this* one is a Windows word on a Mac screen.
    ///
    /// **Coming off it is the event this list exists for.** The day one of these
    /// surfaces grows a macOS arm — a Finder extension, a `zsh` integration
    /// offer, a repair for something else — the entry leaves this list and the
    /// gate starts asking about it, which is how the wording gets looked at
    /// before the feature ships rather than after somebody opens the window.
    #[cfg(test)]
    const WINDOWS_ONLY_SURFACES: &'static [Self] = &[
        // — the first put-away's notification (0.4.10 plan row 87, part 87d): raised only where a
        //   close puts the window in the notification area, which `first_hide_toast_owed` answers
        //   for Windows alone
        Self::ToastStillRunningTitle,
        Self::ToastStillRunningBody,
        // — the Settings row that registers a verb in Explorer's folder menu,
        //   which `settings::visible_rows_for` does not offer off Windows
        Self::RowContextMenu,
        Self::DescExplorerMenu,
        Self::DescExplorerMenuNoFirstPage,
        Self::DescExplorerMenuNoPackage,
        Self::DescExplorerFirstPageUnreadable,
        Self::DescExplorerFirstPageAwaitingShell,
        // — and the toasts that row's press raises
        Self::ContextMenuAddedToast,
        Self::ContextMenuRemovedToast,
        Self::ContextMenuNoExecutable,
        // — the sign-in switch (0.4.10 plan row 22a), which `settings::visible_rows_for` offers on
        //   Windows only until its macOS half (row 22b), and what its press says
        Self::RowStartAtSignIn,
        Self::DescStartAtSignIn,
        Self::DescStartAtSignInElsewhere,
        Self::DescStartAtSignInTurnedOff,
        Self::DescStartAtSignInNotOurs,
        Self::SignInOnToast,
        Self::SignInOffToast,
        Self::SignInTookOverToast,
        Self::SignInPathTooLong,
        Self::SignInEntryNotOurs,
        Self::SignInProgramNotStartable,
        Self::SignInReadBackDiffers,
        Self::ExplorerFirstPageAddedToast,
        Self::ExplorerFirstPageAddedRestartToast,
        Self::ExplorerFirstPageUnreadable,
        Self::ExplorerFirstPageNoPackage,
        // — the copy an earlier Folio wrote into one edition of one shell's `Documents`
        //   (T-INTEGRATION-INJECT-2-BUILD): its removal row and what its press says
        Self::RowLegacyPsReadLine,
        Self::DescLegacyPsReadLine,
        Self::RemoveLegacyPsReadLine,
        Self::LegacyPsReadLineRemovedToast,
        // Only the Windows PowerShell discovery worker can emit this refusal.
        Self::ShellProfileProbeFailed,
        // Enable's refusal of a data root outside `%APPDATA%` (0.4.10 plan row 68c, R3(b)): it is
        // asked only after the `$PROFILE` probe answered, which it does on Windows alone; off
        // Windows the carry may write it only into `diagnostics.log`, which no page shows.
        Self::ShellProfileOutsideAppData,
        // — the Theme and scheme rows' sentences while a Windows contrast theme is on, which
        //   only the Windows reader of `SPI_GETHIGHCONTRAST` can put in force (T-HIGH-CONTRAST)
        Self::DescThemeHighContrast,
        Self::DescSchemeHighContrast,
        // — the Acrylic row's reason, which only a Windows with no backdrop
        //   reads: off Windows this build has no backdrop to ask for and
        //   `settings::visible_rows_for` does not offer the row at all (§13.32
        //   ⑥). The day `NSVisualEffectView` lands the row returns to that page
        //   and this line comes off this list, which is the gate asking what a
        //   Mac reader would be told instead.
        Self::DescAcrylicUnavailable,
        // — the Profiles page's integration value for a PowerShell profile.
        //   M1-5 seeds a Mac `bash` and `zsh` and no edition of PowerShell, so
        //   the value is never read into a row there.
        Self::ProfilesIntegrationPowerShell,
        // — two first-run rows whose capabilities `first_run::rows_for` answers
        //   `false` for off Windows (M3-6): a Mac's card has one row, and it is
        //   the update check.
        Self::FirstRunTipExplorer,
        // — the card that says the web engine is not installed (M4-3). It names
        //   a Microsoft product because on Windows that is the thing to install;
        //   off Windows the engine ships with the operating system and
        //   `bt_platform::webview2_runtime_version` answers `Ok` there always,
        //   so `WebFault::RuntimeMissing` is a card no Mac can raise. Both
        //   halves, because a card is a surface and not a sentence.
        Self::WebFailRuntimeSay,
        Self::WebFailRuntimeVerb,
        // — the Codex hook's refusal of a path Windows PowerShell cannot call, which
        //   `attention_codex::apply_resolved` raises only on Windows (row 69, re-review R1)
        Self::CodexHookPathBrackets,
        // — the Ready card's sentence on a staged set not signed by our signing service, read
        //   by `update_prepare_windows::staged_signature_note`: macOS's Prepare and resume hand
        //   `SignatureNote::Nothing` always, so no Mac card says it (row 102 part 3)
        Self::UpdateCardMayWarn,
        // — the line `uninstall.cmd` says when the door answers that no remover could outlive
        //   it: the script is the Windows archive's alone (a Mac uninstalls through the app or
        //   Homebrew), and the entry is its copy for the archive pin (0.4.11 plan row 12)
        Self::UninstallScriptNoRoom,
    ];

    /// The entries whose Chinese is owed, by column: the English stands in both until the
    /// Chinese pass writes it.
    #[cfg(test)]
    const CHINESE_PENDING: &'static [(Self, HostPlatform)] = &[
        // 0.5.0 T-05-BROWSER-PROFILES: the builder's English, not in the owner's packet.
        (Self::DescBrowserProfiles, HostPlatform::Windows),
        (Self::DescBrowserProfiles, HostPlatform::MacOs),
        (Self::BrowserProfileNotDeleted, HostPlatform::Windows),
        (Self::BrowserProfileNotDeleted, HostPlatform::MacOs),
        (Self::DescBrowserProfileName, HostPlatform::Windows),
        (Self::DescBrowserProfileName, HostPlatform::MacOs),
        (Self::BrowserProfileNameMissing, HostPlatform::Windows),
        (Self::BrowserProfileNameMissing, HostPlatform::MacOs),
        (Self::BrowserProfileNameMalformed, HostPlatform::Windows),
        (Self::BrowserProfileNameMalformed, HostPlatform::MacOs),
        (Self::BrowserProfileNameTaken, HostPlatform::Windows),
        (Self::BrowserProfileNameTaken, HostPlatform::MacOs),
        (Self::BrowserProfileNoNumber, HostPlatform::Windows),
        (Self::BrowserProfileNoNumber, HostPlatform::MacOs),
        // The fix round of the same ticket (Codex review, 2026-12-04): the builder's English.
        (Self::BrowserProfileAddNotWritten, HostPlatform::Windows),
        (Self::BrowserProfileAddNotWritten, HostPlatform::MacOs),
        (Self::BrowserProfileNotThisFolio, HostPlatform::Windows),
        (Self::BrowserProfileNotThisFolio, HostPlatform::MacOs),
        (Self::BrowserProfileDeleting, HostPlatform::Windows),
        (Self::BrowserProfileDeleting, HostPlatform::MacOs),
        (Self::BrowserProfileFolderLeft, HostPlatform::Windows),
        (Self::BrowserProfileFolderLeft, HostPlatform::MacOs),
        (Self::BrowserProfileFolderNotFound, HostPlatform::Windows),
        (Self::BrowserProfileFolderNotFound, HostPlatform::MacOs),
        (Self::BrowserProfileDeleteNotWritten, HostPlatform::Windows),
        (Self::BrowserProfileDeleteNotWritten, HostPlatform::MacOs),
    ];
}

// ── the strings that carry a value ─────────────────────────────────────────
//
// A separate family rather than a `Text` variant with holes in it, because these
// return `String` and every one of the table's entries is `&'static str`. Mixing
// the two would make the whole table allocate to serve fifteen of its members.

/// **The line a pane opens with when its agent's session did not come back** (0.4.9 plan row
/// 195): the vendor's title and the first eight characters of the session id, so two panes that
/// say it can be told apart.
#[must_use]
pub fn could_not_resume_text(title: &str, id: &str) -> String {
    match current() {
        Lang::English => format!("{title} session {id} could not be resumed."),
        Lang::Chinese => format!("{title} 会话 {id} 未能恢复。"),
    }
}

/// **The tip of the run's icon in the notification area** (0.4.10 plan row 87, part 87b; item 9):
/// how many tabs have work running and how many are waiting for the person, a zero count left
/// out, and the program's name alone when both are zero. The Chinese (Chinese pass 5) takes the
/// strip's own 运行中 and puts the name before a full-width colon, `Folio：2 个运行中，1 个在等你`,
/// where the English has a spaced hyphen.
#[must_use]
pub fn tray_tooltip(working: usize, waiting: usize) -> String {
    let lang = current();
    let working = (working > 0).then(|| match lang {
        Lang::English => format!("{working} working"),
        Lang::Chinese => format!("{working} 个运行中"),
    });
    let waiting = (waiting > 0).then(|| match lang {
        Lang::English => format!("{waiting} waiting for you"),
        Lang::Chinese => format!("{waiting} 个在等你"),
    });
    let counts: Vec<String> = [working, waiting].into_iter().flatten().collect();
    if counts.is_empty() {
        return "Folio".to_owned();
    }
    match lang {
        Lang::English => format!("Folio - {}", counts.join(", ")),
        Lang::Chinese => format!("Folio：{}", counts.join("，")),
    }
}

/// **The line a resumed pane opens with when its launch did not all come back** (0.4.10 plan row
/// 74): the vendor's title and the flags it was started with that the resume was not handed, by
/// name and never with a value — or, with none named, that the launch could not be read. The
/// Chinese was reviewed in Chinese pass 5 and stands as the builder wrote it.
#[must_use]
pub fn resumed_without_text(title: &str, flags: &[String]) -> String {
    match (current(), flags.is_empty()) {
        (Lang::English, true) => format!("{title} resumed without its launch arguments."),
        (Lang::English, false) => format!("{title} resumed without {}.", flags.join(", ")),
        (Lang::Chinese, true) => format!("{title} 恢复时未带启动参数。"),
        (Lang::Chinese, false) => format!("{title} 恢复时未带 {}。", flags.join("、")),
    }
}

/// The refused address's fact line when its scheme is why it was refused
/// (§7.7 ④; the card's headline since 2026-10-09 is `Cannot open`). The scheme comes from `webnav::scheme_of` and from nowhere else —
/// a second reading of an address is a second answer about it.
///
/// The colon stays glued to the scheme in both columns because it is part of
/// the thing being named: `mailto` is a word and `mailto:` is an address's
/// first token, and it is the token a reader is looking at in their own field.
#[must_use]
pub fn web_fail_blocked_scheme(scheme: &str) -> String {
    match current() {
        Lang::English => format!("{scheme}: addresses do not open in a preview."),
        Lang::Chinese => format!("{scheme}: 开头的地址不在预览中打开。"),
    }
}

/// `title="New tab (${defaultProfile().title})"` — mock-up 4367 and 4369, worn
/// by the strip's `+` and the rail's alike.
///
/// The Chinese takes full-width brackets, which is the same decision the
/// parentheses were: a half-width `(` after a Chinese character reads as a typo
/// in a way it does not after a Latin one.
/// The multi-line paste card's one line — `12 lines → Command Prompt` (owner's ruling
/// 2026-09-22: "the card says `12 lines → cmd`").
///
/// The shell is the profile's own title, the name the reader already reads on the tab, and the
/// count is [`crate::input::pasted_line_count`]'s. Filled from [`Text::PasteCardTitle`] rather
/// than written as a `format!` here so that the missing Chinese is carried by the table's
/// pending list like every other string this ticket adds.
#[must_use]
pub fn paste_card_title(lines: usize, shell: &str) -> String {
    Text::PasteCardTitle
        .text()
        .replace("{lines}", &lines.to_string())
        .replace("{shell}", shell)
}

#[must_use]
pub fn new_tab_tip(profile_title: &str) -> String {
    match current() {
        Lang::English => format!("New tab ({profile_title})"),
        Lang::Chinese => format!("新建标签（{profile_title}）"),
    }
}

/// The card a scheme file that would not parse raises: which file, and why.
///
/// Both halves are parameters because both come from outside the product — the
/// name is whatever the user called the file, and the reason is
/// `SchemeParseError`'s own sentence, which names the offending key. A card that
/// said only "a scheme could not be read" would leave a folder of eleven files
/// to be opened one at a time.
#[must_use]
pub fn scheme_file_skipped(file: &str, reason: &str) -> String {
    match current() {
        Lang::English => format!("{file} — {reason}"),
        Lang::Chinese => format!("{file} —— {reason}"),
    }
}

/// The card raised when a copy of the scheme in force has been written.
///
/// The file name is the parameter because it is the thing the reader has to be
/// able to find again, and it is not one this product chose: it carries whatever
/// [`crate::schemes::unique_custom`] had to fall back to when a copy of that
/// name already existed. The second clause is a fact about what happens next and
/// not an instruction — the file is already open in front of them.
#[must_use]
pub fn scheme_customised(file: &str) -> String {
    match current() {
        Lang::English => format!("{file} — saving it applies the colours"),
        Lang::Chinese => format!("{file} —— 保存后颜色即生效"),
    }
}

/// The card raised when the scheme in force stops parsing.
///
/// Same two halves as [`scheme_file_skipped`] plus the one thing the reader
/// cannot see for themselves: nothing on screen changed, so without this
/// sentence a broken save and a save with no visible effect read identically.
#[must_use]
pub fn scheme_in_use_broken(file: &str, reason: &str) -> String {
    match current() {
        Lang::English => format!("{file} — {reason}. The colours in force are unchanged."),
        Lang::Chinese => format!("{file} —— {reason}。当前颜色未变。"),
    }
}

/// The card raised when the scheme in force is no longer in the folder.
///
/// Both names are parameters because both are the user's: the one they chose and
/// the one that is now in force in its place.
#[must_use]
pub fn scheme_in_use_gone(name: &str, fallback: &str) -> String {
    match current() {
        Lang::English => {
            format!("{name} is no longer in the schemes folder. {fallback} is in force.")
        }
        Lang::Chinese => format!("配色 {name} 已不在 schemes 文件夹中，当前使用 {fallback}。"),
    }
}

#[must_use]
pub fn version_available_in(lang: Lang, version: &str) -> String {
    Text::VersionAvailable
        .in_lang(lang)
        .replace("{version}", version)
}

#[must_use]
pub fn version_downloading_in(lang: Lang, version: &str) -> String {
    Text::VersionDownloading
        .in_lang(lang)
        .replace("{version}", version)
}

#[must_use]
pub fn version_verifying_in(lang: Lang, version: &str) -> String {
    Text::VersionVerifying
        .in_lang(lang)
        .replace("{version}", version)
}

/// **Two sentences on one line** — `first`, then `second`, spaced as the language spaces them:
/// English separates sentences with one space, and written Chinese does not
/// ([`move_refusal_notice`]'s rule; 0.4.10 plan row 102 part 3).
#[must_use]
pub fn two_sentences(first: &str, second: &str) -> String {
    match current() {
        Lang::English => format!("{first} {second}"),
        Lang::Chinese => format!("{first}{second}"),
    }
}

#[must_use]
pub fn version_ready_in(lang: Lang, version: &str) -> String {
    Text::VersionReady
        .in_lang(lang)
        .replace("{version}", version)
}

#[must_use]
pub fn version_managed_in(lang: Lang, version: &str, command: &str) -> String {
    Text::VersionManaged
        .in_lang(lang)
        .replace("{version}", version)
        .replace("{command}", command)
}

/// **The elapsed-time form About → Version's "Last checked" line names** —
/// the displayed bucket, language-free, so the window loop can compare it
/// (a clock tick inside one bucket draws the same words and repaints nothing).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LastChecked {
    Never,
    JustNow,
    MinutesAgo(u64),
    HoursAgo(u64),
    DaysAgo(u64),
}

impl LastChecked {
    /// The form for a check stamped `checked_at_ms` (0: never), read at `now_ms`.
    #[must_use]
    pub const fn at(checked_at_ms: u64, now_ms: u64) -> Self {
        let elapsed = now_ms.saturating_sub(checked_at_ms);
        if checked_at_ms == 0 {
            Self::Never
        } else if elapsed < 60_000 {
            Self::JustNow
        } else if elapsed < 3_600_000 {
            Self::MinutesAgo(elapsed / 60_000)
        } else if elapsed < 86_400_000 {
            Self::HoursAgo(elapsed / 3_600_000)
        } else {
            Self::DaysAgo(elapsed / 86_400_000)
        }
    }

    /// Milliseconds until [`Self::at`] changes its displayed bucket. `Never`
    /// has no clock; every other form advances at the boundary of the unit it
    /// displays, so an open About page can book one exact wake instead of
    /// polling.
    #[must_use]
    pub const fn next_change_in_ms(checked_at_ms: u64, now_ms: u64) -> Option<u64> {
        if checked_at_ms == 0 {
            return None;
        }
        let elapsed = now_ms.saturating_sub(checked_at_ms);
        let unit = if elapsed < 3_600_000 {
            60_000
        } else if elapsed < 86_400_000 {
            3_600_000
        } else {
            86_400_000
        };
        Some(unit - elapsed % unit)
    }

    /// **The table entry that words this form, and the count it is filled
    /// with.** A count of one takes its unit's singular entry, so the line
    /// reads `1 minute ago` and never `1 minutes ago`; whether the two entries
    /// differ is each language column's own business.
    #[must_use]
    const fn words(self) -> (Text, Option<u64>) {
        match self {
            Self::Never => (Text::VersionNeverChecked, None),
            Self::JustNow => (Text::VersionJustNow, None),
            Self::MinutesAgo(1) => (Text::VersionOneMinuteAgo, Some(1)),
            Self::MinutesAgo(count) => (Text::VersionMinutesAgo, Some(count)),
            Self::HoursAgo(1) => (Text::VersionOneHourAgo, Some(1)),
            Self::HoursAgo(count) => (Text::VersionHoursAgo, Some(count)),
            Self::DaysAgo(1) => (Text::VersionOneDayAgo, Some(1)),
            Self::DaysAgo(count) => (Text::VersionDaysAgo, Some(count)),
        }
    }
}

#[must_use]
pub fn version_last_checked_in(lang: Lang, checked_at_ms: u64, now_ms: u64) -> String {
    let (template, count) = LastChecked::at(checked_at_ms, now_ms).words();
    let when = match count {
        Some(count) => template
            .in_lang(lang)
            .replace("{count}", &count.to_string()),
        None => template.in_lang(lang).to_owned(),
    };
    Text::VersionLastChecked
        .in_lang(lang)
        .replace("{when}", &when)
}

#[must_use]
pub fn version_settings_tip_in(lang: Lang, version: Option<&str>) -> String {
    version.map_or_else(
        || Text::Settings.in_lang(lang).to_owned(),
        |version| {
            Text::VersionSettingsAvailable
                .in_lang(lang)
                .replace("{version}", version)
        },
    )
}

/// **The Settings row's sentence for a copy a package manager installed** —
/// `Run scoop uninstall folio.` (T-UNINSTALL-UX), filled from
/// [`Text::DescUninstallBy`].
#[must_use]
pub fn uninstall_by_in(lang: Lang, command: &str) -> String {
    Text::DescUninstallBy
        .in_lang(lang)
        .replace("{command}", command)
}

/// **The failed card's reason when the installation's disk is short of space**
/// — `120 MB more disk space needed.` (0.4.6 U-20, §C.2 step 3: "refuse with a
/// sentence naming the shortfall"), filled from [`Text::UpdateFailedSpace`] so
/// the missing Chinese stays on the pending list.
#[must_use]
pub fn update_failed_space(megabytes: &str) -> String {
    Text::UpdateFailedSpace.text().replace("{size}", megabytes)
}

/// **The unfinished update card's line when a later Folio wrote it** — `It
/// finishes when you next sign in, or when you start Folio 0.4.9.` (0.4.8 E1),
/// filled from [`Text::UpdateCardNewer`].
#[must_use]
pub fn update_card_newer(version: &str) -> String {
    Text::UpdateCardNewer.text().replace("{version}", version)
}

/// **A card's line with this session's changes said not to be kept** (0.4.8
/// E1, a start that continues with its writes held), filled from
/// [`Text::UpdateCardNotKept`].
#[must_use]
pub fn update_card_not_kept(detail: &str) -> String {
    Text::UpdateCardNotKept.text().replace("{detail}", detail)
}

/// **The failed card's reason when another program held the update's journal
/// open** — `Another program held the update record open: Access is denied.
/// (os error 5)` (0.4.8 E4), filled from [`Text::UpdateFailedJournalHeld`].
#[must_use]
pub fn update_failed_journal_held(error: &str) -> String {
    Text::UpdateFailedJournalHeld
        .text()
        .replace("{error}", error)
}

/// **The failed card's reason when another program held a member of the
/// update open** — `Another program held folio.exe open: The process cannot
/// access the file because it is being used by another process. (os error
/// 32)` (T-UPDATE-MOVE-HELD-RETRY), filled from [`Text::UpdateFailedFileHeld`].
#[must_use]
pub fn update_failed_file_held(file: &str, error: &str) -> String {
    Text::UpdateFailedFileHeld
        .text()
        .replace("{file}", file)
        .replace("{error}", error)
}

/// **The line of a rollback that did not keep what a Folio ran over it
/// changed** — `Changes made in Folio 0.4.9 were not kept.` (0.4.8 E5),
/// filled from [`Text::UpdateCardUndone`].
#[must_use]
pub fn update_card_undone(version: &str) -> String {
    Text::UpdateCardUndone.text().replace("{version}", version)
}

/// **A completed update's line when its trial's changes were not kept**
/// (0.4.8 E4, R3), filled from [`Text::UpdateCardTrialNotKept`].
#[must_use]
pub fn update_card_trial_not_kept(detail: &str) -> String {
    Text::UpdateCardTrialNotKept
        .text()
        .replace("{detail}", detail)
}

/// **The line beside the update card's determinate bar** — `12 / 41 MB`
/// (0.4.6 U-19, C9).
#[must_use]
pub fn update_card_progress(received: &str, total: &str) -> String {
    Text::UpdateCardProgress
        .text()
        .replace("{received}", received)
        .replace("{total}", total)
}

/// **The `Cards` row's sentence**, with the chord the shortcut table holds for
/// `focus-mode` — in the table's own caps spelling, which is the dialect of the
/// machine the table was built for (0.4.4 ticket 06).
///
/// The chord is handed in rather than looked up, so this is a function of its
/// arguments: the caller reads it from the one effective table
/// ([`crate::shortcuts::Shortcuts::accelerator`]) on every draw, and a row the
/// reader rebound shows the new chord the next time the dialog is painted. A
/// row the reader has unbound has no chord, and the sentence then stops after
/// its first clause — naming an absent key would be a door that is not there.
#[must_use]
pub fn focus_mode_row_in(lang: Lang, chord: Option<&str>) -> String {
    let lead = Text::DescFocusMode.in_lang(lang);
    match (chord, lang) {
        (None, _) => lead.to_owned(),
        (Some(chord), Lang::English) => format!("{lead} {chord} does the same."),
        (Some(chord), Lang::Chinese) => format!("{lead}{chord} 同样可切换。"),
    }
}

/// **A composed sentence that has to outlive the frame that composed it.**
///
/// `SettingsRow::description` answers `&'static str` — every row in the dialog
/// hands its answer straight to a `ChromeLabel`, and the whole table costs zero
/// allocations because of it. A `OnceLock` per language meets the same signature,
/// which is sound only for a sentence fixed for the process; it is **not** sound
/// for a sentence whose value can change while the process runs — the version `update::row_description` names, or the
/// chord `focus_mode_row_in` names after a rebind — because a `OnceLock` would
/// go on drawing the first one.
///
/// So the sentences are interned instead, and the pool is bounded by the things
/// that generate them: one entry per language per distinct value this process is
/// told about — at most two versions, and one chord per recording the reader
/// makes on the `focus-mode` row, and at most one refusal of the Explorer
/// registration's renewal per start (`explorer_menu::renewal_line`, U-25).
/// It does not grow with frames, with dialog opens, or with time.
pub(crate) fn intern(text: String) -> &'static str {
    static POOL: std::sync::Mutex<Vec<&'static str>> = std::sync::Mutex::new(Vec::new());
    let mut pool = POOL
        .lock()
        .expect("the sentence pool is not held across a panic");
    if let Some(held) = pool.iter().find(|held| **held == text) {
        return held;
    }
    let held: &'static str = Box::leak(text.into_boxed_str());
    pool.push(held);
    held
}

// ── the sentence a refused removal of the earlier PSReadLine copy speaks (§7.47) ──
//
// **It names the path.** A reader who is told a removal did not happen and not
// told where has been handed a sentence they can do nothing with; a reader who
// has the path can look, can copy it, and can finish the job by hand. Windows'
// own words are carried whole beside it.

#[must_use]
pub fn psreadline_remove_failed(path: &str, message: &str) -> String {
    match current() {
        Lang::English => format!("Could not remove PSReadLine from {path}: {message}"),
        Lang::Chinese => format!("无法从 {path} 移除 PSReadLine：{message}"),
    }
}

/// The card raised when the registry would not take the Explorer verb, carrying
/// what Windows said.
///
/// One sentence for both directions, because what a reader can act on is the
/// operating system's own code and not which way the switch was moving — and
/// the row beside the card already says which state the machine ended up in.
/// The message is passed through whole, as [`psreadline_remove_failed`] passes it.
#[must_use]
pub fn context_menu_failed(message: &str) -> String {
    match current() {
        Lang::English => format!("Could not change Explorer's menu: {message}"),
        Lang::Chinese => format!("修改资源管理器菜单失败：{message}"),
    }
}

/// **The card raised when the sign-in switch's press changed nothing** (0.4.10 plan row 22a),
/// carrying why: Folio's own sentence, or the registry's in its own words.
#[must_use]
pub fn sign_in_not_changed(reason: &str) -> String {
    match current() {
        Lang::English => format!("Not changed: {reason}"),
        Lang::Chinese => format!("未更改：{reason}"),
    }
}

/// **The card raised when the registry refused a step of the sign-in switch's press** (0.4.10
/// plan row 22a, review N2): the step the entry could not take, and the system's words — never
/// the door's module name.
#[must_use]
pub fn sign_in_entry_failed(stage: bt_platform::sign_in_entry::EntryStage, words: &str) -> String {
    use bt_platform::sign_in_entry::EntryStage;
    let (english, chinese) = match stage {
        EntryStage::Read => ("Could not read the startup entry", "读取启动项失败"),
        EntryStage::Write | EntryStage::ReadBack => {
            ("Could not write the startup entry", "写入启动项失败")
        }
        EntryStage::Remove | EntryStage::SwitchRemove => {
            ("Could not remove the startup entry", "移除启动项失败")
        }
    };
    match current() {
        Lang::English => format!("{english}: {words}"),
        Lang::Chinese => format!("{chinese}：{words}"),
    }
}

/// **The card raised when the sign-in switch's On wrote the entry and the Startup-apps value of
/// its name could not be removed** (0.4.10 plan row 22a, review N2): a fact, with the system's
/// words — the entry is there, and Windows' Startup apps still shows it turned off.
#[must_use]
pub fn sign_in_still_turned_off(words: &str) -> String {
    match current() {
        Lang::English => format!(
            "Folio's startup entry is written, but Startup apps still shows it turned off: {words}"
        ),
        Lang::Chinese => format!("已写入 Folio 的启动项，但「启动应用」中仍显示为关闭：{words}"),
    }
}

/// **The sentence a change whose worker did not run to its end is answered with**
/// (T-PROFILE-INSTALL-REFUSED-START), `started` saying whether the worker ran at all
/// (`lane::WorkerEnd::started`): a worker the thread door refused changed nothing, and one that
/// ended in a panic may have stopped anywhere, so the second claims nothing about what was done.
pub(crate) fn unfinished_change(started: bool) -> Text {
    if started {
        Text::ChangeStopped
    } else {
        Text::ChangeNotStarted
    }
}

/// The same, for the package the first page needs (§7.4a).
///
/// A sentence of its own rather than that one with a different word, because the
/// two failures are different things a reader can act on: one is a registry key
/// that would not open, and this is a deployment Windows refused — and what it
/// refused is carried through verbatim, since on the machine where it fires
/// nobody else can see it.
#[must_use]
pub fn explorer_first_page_failed(message: &str) -> String {
    match current() {
        Lang::English => format!("Windows would not register the package: {message}"),
        Lang::Chinese => format!("Windows 拒绝登记这个包：{message}"),
    }
}

/// **The same, for a removal Windows refused** (T-PROFILE-INSTALL-REFUSED-START review): the
/// switch turned off asks Windows to remove the package, not to register it.
#[must_use]
pub fn explorer_first_page_remove_failed(message: &str) -> String {
    match current() {
        Lang::English => format!("Windows would not remove the package: {message}"),
        Lang::Chinese => format!("Windows 拒绝移除这个包：{message}"),
    }
}

// ── the three agent rows, over a file the environment can move ──────────────
//
// **The path is a parameter and not a word in the sentence.** Claude Code reads
// `CLAUDE_CONFIG_DIR`, codex reads `CODEX_HOME` and Copilot CLI reads
// `COPILOT_HOME` before any of them looks beside the user's profile, and the
// installers in this build read them too. A tip that spelled
// `~/.claude/settings.json` on a machine that has moved the directory would be
// naming a file this build is not going to write — and the tip is the card's
// consent disclosure, which is the one sentence on it that has to be true. The
// spelling on a machine that has moved nothing is unchanged, because
// `settings_path_shown` and its two neighbours answer with the default spelling
// there.

/// The Claude Code row's tooltip, naming the file this machine will write.
#[must_use]
pub fn first_run_tip_claude(path: &str) -> String {
    match current() {
        Lang::English => format!("Takes a dated copy of {path}, then writes the hook."),
        Lang::Chinese => format!("先做带日期的副本，再写入 {path}"),
    }
}

/// The Codex row's tooltip, naming the file this machine will write: `hooks.json`, where the hook
/// goes from codex 0.148 (0.4.10 plan row 69c).
#[must_use]
pub fn first_run_tip_codex(path: &str) -> String {
    match current() {
        Lang::English => format!("Takes a dated copy of {path}, then writes the hook."),
        Lang::Chinese => format!("先做带日期的副本，再写入 {path}"),
    }
}

/// The same, on a codex below 0.148, whose file is `config.toml` and whose entry is the `notify`
/// line.
#[must_use]
pub fn first_run_tip_codex_notify(path: &str) -> String {
    match current() {
        Lang::English => format!("Takes a dated copy of {path}, then writes the notify program."),
        Lang::Chinese => format!("先做带日期的副本，再写入 {path}"),
    }
}

/// **The Codex row's sentence on a codex below 0.148** (0.4.10 plan row 69c): it names the version,
/// and the `notify` line written there in place of a hook. Interned ([`intern`]): one per version
/// per language. The builder's Chinese, reviewed in Chinese pass 5.
pub(crate) fn codex_row_old_version(version: &str) -> &'static str {
    intern(match current() {
        Lang::English => format!(
            "Marks the tab when Codex finishes a turn. Codex {version} is older than 0.148, so this adds a notify program to your ~/.codex/config.toml, or CODEX_HOME."
        ),
        Lang::Chinese => format!(
            "Codex 回合结束时标记标签页。Codex {version} 低于 0.148，因此在 ~/.codex/config.toml 或 CODEX_HOME 中添加 notify 程序。"
        ),
    })
}

/// **`[features] hooks = false` (or `codex_hooks`) in codex's `config.toml`** (row 69's review N6):
/// codex runs no hook, so Folio writes none, and says it as the row's line — naming the file that
/// says so, which is under `CODEX_HOME` when that is set (the 69c review's C6). Interned
/// ([`intern`]): one per path per language. The builder's Chinese, reviewed in Chinese pass 5.
pub(crate) fn codex_hooks_off(path: &str) -> &'static str {
    intern(codex_hooks_off_in_lang(current(), path))
}

/// [`codex_hooks_off`] with the language named — [`Text::in_lang`]'s split, so a test reads both
/// columns without switching the process's one language under every other test.
pub(crate) fn codex_hooks_off_in_lang(lang: Lang, path: &str) -> String {
    match lang {
        Lang::English => {
            format!("Hooks are switched off in {path}, so a hook added here would not run.")
        }
        Lang::Chinese => format!("{path} 中已关闭 hook，此处添加的 hook 不会运行。"),
    }
}

/// **Somebody else's program on codex's one `notify` key, on a codex below 0.148** (row 69's
/// report §1b.6, R12): the refusal names the version and their program, and what a newer codex
/// lets Folio do instead. Interned ([`intern`]). The Chinese reviewed in Chinese pass 5.
pub(crate) fn codex_notify_held_old_version(version: &str, program: &str) -> &'static str {
    intern(match current() {
        Lang::English => format!(
            "Codex {version} runs {program} when a turn ends, and its notify line takes one program. Codex 0.148 or later lets Folio add a hook of its own instead."
        ),
        Lang::Chinese => format!(
            "Codex {version} 在回合结束时运行 {program}，而 notify 只能设一个程序。Codex 0.148 或更高版本允许 Folio 另加自己的 hook。"
        ),
    })
}

/// The Copilot CLI row's tooltip, naming the file this machine will write.
#[must_use]
pub fn first_run_tip_copilot(path: &str) -> String {
    match current() {
        Lang::English => format!("Takes a dated copy of {path}, then writes the hook."),
        Lang::Chinese => format!("先做带日期的副本，再写入 {path}"),
    }
}

/// Paths are the evidence named by the adapter, never reconstructed by the UI.
pub(crate) fn agent_owner_notice(install: bool, owners: &[std::path::PathBuf]) -> String {
    let text = if install {
        Text::AgentHooksTakeOver
    } else {
        Text::AgentHooksLeftOther
    };
    format!(
        "{}\n{}",
        text.text(),
        owners
            .iter()
            .map(|p| p.display().to_string())
            .collect::<Vec<_>>()
            .join("\n")
    )
}

/// **The Agents row's line over hooks a living other copy runs** (0.4.10 plan row 67b, R5): that
/// copy's program, named, because "another Folio" without a path is a sentence nobody can act on.
///
/// Interned ([`intern`]): one entry per language per distinct set of other copies this process is
/// told about, which is the number of copies on the machine.
pub(crate) fn agent_hooks_other_copy_line(owners: &[std::path::PathBuf]) -> &'static str {
    let paths = owners
        .iter()
        .map(|path| path.display().to_string())
        .collect::<Vec<_>>()
        .join(", ");
    intern(Text::AgentHooksOtherCopy.text().replace("{path}", &paths))
}

/// **An MCP entry row's line over an entry named `folio` with another program** (0.5.0
/// T-05-AGENTS-PAGE): `program` is what its `command` says. Interned: one per distinct program read.
pub(crate) fn mcp_entry_theirs_line(program: &str) -> &'static str {
    intern(Text::McpEntryTheirs.text().replace("{program}", program))
}

/// **What a press on an MCP entry says of another living copy's entry** (0.5.0 T-05-AGENTS-PAGE,
/// Codex's review P1-1 and second pass): on an install, the copy that owns it — the one this press
/// found — and then that a second press within 30 seconds replaces it; on a removal, that it was
/// kept for those copies, one a line.
pub(crate) fn mcp_entry_owner_notice(install: bool, owners: &[std::path::PathBuf]) -> String {
    let paths = owners
        .iter()
        .map(|path| path.display().to_string())
        .collect::<Vec<_>>();
    if install {
        Text::McpEntryTakeOver
            .text()
            .replace("{path}", &paths.join(", "))
    } else {
        format!("{}\n{}", Text::McpEntryLeftOther.text(), paths.join("\n"))
    }
}

/// **An MCP entry row's line over another living copy's entry** (0.5.0 T-05-AGENTS-PAGE), the
/// copies named. Interned, one per distinct set of copies.
pub(crate) fn mcp_entry_other_copy_line(owners: &[std::path::PathBuf]) -> &'static str {
    let paths = owners
        .iter()
        .map(|path| path.display().to_string())
        .collect::<Vec<_>>()
        .join(", ");
    intern(Text::McpEntryOtherCopy.text().replace("{path}", &paths))
}

/// **A line under an MCP entry switch: a project's own entry is used instead in `folder`** (0.5.0
/// T-05-AGENTS-PAGE). Not interned: the line is an owned string, made as the page is drawn.
pub(crate) fn mcp_entry_shadowed_line(folder: &str) -> String {
    Text::McpEntryShadowed.text().replace("{folder}", folder)
}

/// **The approval row's line: Codex's approval mode for Folio's tools** (0.5.0 T-05-AGENTS-PAGE),
/// `mode` Codex's own word, untranslated.
pub(crate) fn codex_approval_mode_line(mode: &str) -> String {
    Text::CodexApprovalMode.text().replace("{mode}", mode)
}

/// **The row's line over entries of this copy's that no install put where they stand** (0.4.10
/// plan row 67b, ruling N1): `events` are the events they stand under, in the file's order. Read
/// off the person's file, so the pool holds one line per distinct list said.
pub(crate) fn agent_hooks_placed_line(events: &[String]) -> &'static str {
    let separator = match current() {
        Lang::English => ", ",
        Lang::Chinese => "、",
    };
    intern(
        Text::AgentHooksPlaced
            .text()
            .replace("{events}", &events.join(separator)),
    )
}

/// **The row's line over a due repair its writer refused** (0.4.10 plan row 67b, review N4):
/// `reason` is the writer's sentence.
pub(crate) fn agent_hooks_repair_refused_line(reason: &str) -> &'static str {
    intern(
        Text::AgentHooksRepairRefused
            .text()
            .replace("{reason}", reason),
    )
}

/// **The resume row's line while resume is on and some agents' hooks are not this copy's** (0.4.10
/// plan row 67b): `agents` are their product names, in the row order. At most three distinct
/// lists per language, so the pool stays small.
pub(crate) fn resume_needs_hooks_line(agents: &[&str]) -> &'static str {
    let separator = match current() {
        Lang::English => ", ",
        Lang::Chinese => "、",
    };
    intern(
        Text::DescResumeAgentsNeedsHooks
            .text()
            .replace("{agents}", &agents.join(separator)),
    )
}

/// An agent installer's refusal, carrying the reason the installer gave.
///
/// **The reason is the point of the card.** "copilot 1.0.26 or newer is needed
/// for this" and "a hook file of your own already stands under that name" are
/// two different things to do next, and a toast that said only that nothing was
/// changed would leave the reader with neither. The colon is the copy guide's
/// join: one sentence, the head naming what did not happen and the tail naming
/// why. A reason long enough to need a second line gets one — `toast::wrap_body`
/// breaks the body at the card's own measure and only stops at six lines.
#[must_use]
pub fn agent_install_refused(said: &str, reason: &str) -> String {
    match current() {
        Lang::English => format!("{said}: {reason}"),
        Lang::Chinese => format!("{said}：{reason}"),
    }
}

/// What the card says after an Advanced group was reset (§7.1.6c-5).
///
/// **The page is a parameter and not a word in the sentence**, because the verb
/// is a page's own: every category may grow an Advanced group, and a card that
/// named `Appearance` in its literal would be a card that lies on the second
/// page to grow one. The reset touches that page's advanced rows and nothing
/// else, and saying which page is the whole of the report.
#[must_use]
pub fn advanced_reset_toast(page: &str) -> String {
    match current() {
        Lang::English => format!("{page} ▸ Advanced is back to its defaults"),
        Lang::Chinese => format!("{page} ▸ 高级已恢复默认值"),
    }
}

/// A progress reading the mark slot can put a number on.
#[must_use]
pub fn progress_percent(percent: u32) -> String {
    format!("{percent}%")
}

/// **A magnification, as a whole percent** — a picture's and a page's, one
/// spelling (user ruling 2026-08-25).
///
/// Here rather than left as a `format!` beside each of the two things that zoom,
/// for [`image_preview_title`]'s reason and with its ruling: there is nothing in
/// it to translate — a number and a `%` — but the one place it is written should
/// be the place a translator would look, and the day a language wants `120％` or
/// a space before the sign, this is the one arm that grows a second column.
///
/// **Whole percents**, because the ladder's rungs are two decimal places
/// (`0.67`) and a reader asked to tell `67%` from `66.7%` is being handed the
/// engine's arithmetic instead of an answer.
#[must_use]
pub fn zoom_percent(factor: f64) -> String {
    format!("{}%", (factor * 100.0).round())
}

/// **The pane head's text-size mark's tip** (ticket 37): the reset verb's name and, only when
/// the 8–72 px clamp drew the pane at a size its percentage does not say, that size — `8 px`,
/// a number and a unit, with no sentence around it.
#[must_use]
pub fn text_size_tip(verb: &str, base_logical_px: f32, percent: u16, effective_px: f32) -> String {
    let asked = base_logical_px * f32::from(percent) / 100.0;
    if (asked - effective_px).abs() > f32::EPSILON {
        format!("{verb} ({} px)", effective_px.round())
    } else {
        verb.to_owned()
    }
}

/// …and the two that qualify it.
#[must_use]
pub fn progress_error(percent: u32) -> String {
    match current() {
        Lang::English => format!("{percent}% — error"),
        Lang::Chinese => format!("{percent}% —— 出错"),
    }
}

#[must_use]
pub fn progress_paused(percent: u32) -> String {
    match current() {
        Lang::English => format!("{percent}% — paused"),
        Lang::Chinese => format!("{percent}% —— 已暂停"),
    }
}

/// The tip on a profile row this machine cannot start.
#[must_use]
pub fn unavailable_profile_tip(profile_title: &str) -> String {
    match current() {
        Lang::English => format!("{profile_title} — not found on this machine"),
        Lang::Chinese => format!("{profile_title} —— 本机上没有找到"),
    }
}

/// Why a row of the Profiles page is greyed whole.
///
/// **The row's sentence becomes the reason** (mock-up, `.row.unavailable`): a
/// shell that is not on this machine has no capabilities to report, and the one
/// line the row has room for is the reason it cannot run.
///
/// 「没找到」 and not 「未安装」 (user ruling 2026-08-29): what happened is that a
/// list of places was walked and no file was found at any of them. Whether the
/// program is installed somewhere that was not walked is a different question,
/// and the next function is the answer to the case that keeps arising.
#[must_use]
pub fn profile_not_installed(profile_title: &str) -> String {
    profile_not_installed_in(current(), profile_title)
}

fn profile_not_installed_in(lang: Lang, profile_title: &str) -> String {
    match lang {
        Lang::English => format!("{profile_title} is not installed"),
        Lang::Chinese => format!("没找到 {profile_title}"),
    }
}

/// The same row when the program is one of the built-in **agents** (user ruling
/// 2026-08-29, reported from a machine whose codex lives inside WSL).
///
/// A greyed `Codex` on a machine where `codex` runs every day is a row that is
/// **right and useless**: this window looks on Windows, that install is inside a
/// WSL distribution, and no amount of looking harder on Windows would find it.
/// So the sentence says where it looked, and the line under it says the two
/// things a reader can do about it — both of which this build already supports
/// and neither of which is discoverable from a greyed row.
///
/// **Two strings and not one**, because they land in the row's two boxes: the
/// reason takes the line a row's command normally occupies and is cut with an
/// ellipsis, and the way out takes the pair of lines a row's capabilities
/// normally occupy and wraps across them. A single sentence would have to fit
/// the first of those.
#[must_use]
pub fn agent_not_found_on_windows(profile_title: &str) -> String {
    agent_not_found_on_windows_in(current(), profile_title)
}

fn agent_not_found_on_windows_in(lang: Lang, profile_title: &str) -> String {
    match lang {
        Lang::English => format!("{profile_title} was not found on Windows"),
        Lang::Chinese => format!("在 Windows 中未找到 {profile_title}"),
    }
}

// `agent_inside_wsl_hint` is **retired** (user ruling 2026-08-29, the same day
// it arrived): the way out is one fact about the whole agent group, so it is one
// line under the group and it names no command — [`Text::ProfilesAgentInsideWsl`].
// A composed string is what a *row* needs, and no row says this any more.

/// Why a built-in's `Colour` row is dark — **the row's sentence becomes the
/// reason**, which is this dialog's own idiom for a control that is not the
/// reader's to press.
///
/// The mock-up writes it of the profile it pictures (`PowerShell's mark is its
/// own`), so the name is a value rather than a word in the string: the five
/// identity colours are not this product's to repaint (S98/S31), and the row
/// says which of the five it is standing on.
/// `Auto (Bash init file)` — the `Shell integration` picker's button while the
/// row is on the rule rather than on an answer.
///
/// **The derived door is in the caption and not only in the list**, which is the
/// mock-up's own drawing (`Auto (None)`) and this dialog's own rule twice over:
/// a control has to be able to say its own value, and `Auto` alone says which
/// *rule* is in force while saying nothing about what the rule decided. The
/// menu's first item stays the bare word, because an item is a thing to choose
/// and what it will derive is a fact about the row rather than about the choice.
#[must_use]
pub fn profile_integration_auto(door: &str) -> String {
    match current() {
        Lang::English => format!("{} ({door})", Text::ProfilesAuto.text()),
        Lang::Chinese => format!("{}({door})", Text::ProfilesAuto.text()),
    }
}

#[must_use]
pub fn profile_mark_is_its_own(profile_title: &str) -> String {
    match current() {
        Lang::English => format!("{profile_title}'s mark is its own"),
        Lang::Chinese => format!("{profile_title} 使用自带颜色"),
    }
}

/// The deletion card, which names **one fact this window actually holds**: how
/// many panes in it are running the profile, and that they keep running.
///
/// It does not count seeds on disk. A number read out of a session file at
/// delete time can be wrong by the day it matters, and the honest place for that
/// fact is the degrade banner the restarting seat already prints
/// (`M2-restart-shell-contract` §3).
///
/// The zero case is a different sentence rather than `0 panes`: a reader who was
/// running none is not being told about panes at all.
#[must_use]
pub fn profile_deleted(profile_title: &str, panes: usize) -> String {
    match (current(), panes) {
        (Lang::English, 0) => format!("{profile_title} is gone"),
        (Lang::English, 1) => {
            format!("{profile_title} is gone. One pane is running it, and it keeps running")
        }
        (Lang::English, panes) => {
            format!("{profile_title} is gone. {panes} panes are running it, and they keep running")
        }
        (Lang::Chinese, 0) => format!("{profile_title} 已删除"),
        (Lang::Chinese, panes) => {
            format!("{profile_title} 已删除。{panes} 个窗格仍在运行，不受影响")
        }
    }
}

/// What each of the eight struck colours is called.
///
/// A function here rather than a method on the colour, because the colours are a
/// fact about a drawing (`marks.rs` owns the hexes and holds no opinion about
/// language) and their names are a fact about a picker. The mapping is total, so
/// a ninth colour cannot ship without a word in both columns.
#[must_use]
pub fn colour_name(colour: crate::marks::MarkColour) -> Text {
    match colour {
        crate::marks::MarkColour::Blue => Text::ProfilesColourBlue,
        crate::marks::MarkColour::Teal => Text::ProfilesColourTeal,
        crate::marks::MarkColour::Green => Text::ProfilesColourGreen,
        crate::marks::MarkColour::Amber => Text::ProfilesColourAmber,
        crate::marks::MarkColour::Red => Text::ProfilesColourRed,
        crate::marks::MarkColour::Magenta => Text::ProfilesColourMagenta,
        crate::marks::MarkColour::Violet => Text::ProfilesColourViolet,
        crate::marks::MarkColour::Slate => Text::ProfilesColourSlate,
    }
}

/// What `profiles.json` could not be honoured for, named entry by entry.
///
/// `schemes`' register applied to a table: skip the entry, **name it**, say it
/// once, never crash, never go quiet. The id is in the sentence because the id
/// is what the reader has to search their own file for.
#[must_use]
pub fn profile_entry_fault(fault: &crate::profiles::ProfileFault) -> String {
    match (current(), fault) {
        (_, crate::profiles::ProfileFault::PasteOverride { id, key }) => Text::PasteProfileOverride
            .text()
            .replace("{key}", key)
            .replace("{id}", id),
        (Lang::English, crate::profiles::ProfileFault::Unusable { id }) => {
            format!("profiles.json: {id} names no program and was skipped")
        }
        (Lang::Chinese, crate::profiles::ProfileFault::Unusable { id }) => {
            format!("profiles.json：{id} 没有写程序，已跳过")
        }
        (Lang::English, crate::profiles::ProfileFault::Duplicate { id }) => {
            format!("profiles.json: {id} appears twice; the first was kept")
        }
        (Lang::Chinese, crate::profiles::ProfileFault::Duplicate { id }) => {
            format!("profiles.json：{id} 出现了两次，保留了第一条")
        }
    }
}

/// A Recent row's age. **Three rungs and the ladder stops at hours**, which is
/// the English's own rule and not a limitation of the translation.
#[must_use]
pub fn ago_just_now() -> String {
    match current() {
        Lang::English => "just now".to_owned(),
        Lang::Chinese => "刚刚".to_owned(),
    }
}

#[must_use]
pub fn ago_minutes(minutes: u64) -> String {
    match current() {
        Lang::English => format!("{minutes}m ago"),
        Lang::Chinese => format!("{minutes} 分钟前"),
    }
}

#[must_use]
pub fn ago_hours(hours: u64) -> String {
    match current() {
        Lang::English => format!("{hours}h ago"),
        Lang::Chinese => format!("{hours} 小时前"),
    }
}

/// The tree's row for the entries past `DIR_ENTRY_CAP`.
///
/// English has no plural to get wrong here (`more` does not inflect) and Chinese
/// has none at all, which is the one place this pair is simpler in translation
/// than in the original.
/// **The start's one sentence about the edits a stop kept** (T-RECOVERED-FOLDER): the folder
/// they are in, and how many when more than one.
#[must_use]
pub fn recovered_edits_kept(count: usize, folder: &str) -> String {
    recovered_edits_kept_in(current(), count, folder)
}

/// [`recovered_edits_kept`] in a named language.
#[must_use]
pub fn recovered_edits_kept_in(lang: Lang, count: usize, folder: &str) -> String {
    let template = if count == 1 {
        Text::RecoveredEditKept
    } else {
        Text::RecoveredEditsKept
    };
    template
        .in_lang(lang)
        .replace("{count}", &count.to_string())
        .replace("{folder}", folder)
}

/// **The crowded pane strip's tail line**: how many seats it has no row for,
/// with the verb agreeing with the count (AUDIT-hardcode SEAT-1 — it was an
/// English sentence with an English plural rule, outside this table).
#[must_use]
pub fn seat_overflow_notice(count: usize) -> String {
    seat_overflow_notice_in(current(), count)
}

/// [`seat_overflow_notice`] in a named language.
#[must_use]
pub fn seat_overflow_notice_in(lang: Lang, count: usize) -> String {
    let template = if count == 1 {
        Text::SeatOverflowOne
    } else {
        Text::SeatOverflowMany
    };
    template
        .in_lang(lang)
        .replace("{count}", &count.to_string())
}

/// **The line under the shortcut page's declined rows**, with `modifier` — the
/// word the rows' own caps spell that key in on this keyboard — in the sentence.
#[must_use]
pub fn shortcut_reserved_arrow_note_in(lang: Lang, modifier: &str) -> String {
    Text::ShortcutReservedAltArrow
        .in_lang(lang)
        .replace("{modifier}", modifier)
}

#[must_use]
pub fn files_more_not_shown(count: usize) -> String {
    match current() {
        Lang::English => format!("{count} more not shown"),
        Lang::Chinese => format!("还有 {count} 项未显示"),
    }
}

/// What a preview says while it is being read — **one template for the two call
/// sites** (an image's and a document's) that used to spell it out separately.
#[must_use]
pub fn preview_loading(file_name: &str) -> String {
    match current() {
        Lang::English => format!("Loading {file_name}\u{2026}"),
        Lang::Chinese => format!("正在载入 {file_name}\u{2026}"),
    }
}

/// An image preview's head: the file's name and its pixel dimensions.
///
/// **The same string in both languages**, and it is here rather than left as a
/// literal so that the one place it is written is the place a translator would
/// look for it. There is nothing in it to translate — a name, a `×` (U+00D7) and
/// two numbers — and inventing a Chinese variant would be a difference with no
/// reason behind it.
#[must_use]
pub fn image_preview_title(name: &str, width: u32, height: u32) -> String {
    format!("{name} \u{2014} {width}\u{00d7}{height}")
}

/// The preview head's own refusal when the filesystem would not let a file go
/// (user ruling 2026-08-19).
///
/// **The only refusal this rename speaks.** Every other one — an empty name, an
/// unchanged name, a reserved character, a name another file in the folder
/// already has — is a fact about the draft, and the draft is in a box the reader
/// is looking at: the name snaps back and the picture has said it. A handle
/// another program is holding is a fact about the machine, which nothing on
/// screen can say.
///
/// The `{reason}` is an `io::Error` — the OS's own sentence in the OS's own
/// language, a known seam recorded in the inventory's §E and not papered over
/// here, exactly as [`not_saved`] leaves it.
#[must_use]
pub fn not_renamed(reason: &str) -> String {
    match current() {
        Lang::English => format!("Not renamed — {reason}"),
        Lang::Chinese => format!("未重命名 —— {reason}"),
    }
}

/// The clause for a preview body larger than a save may write (S-6a), `limit`
/// already in words.
#[must_use]
pub fn preview_save_too_large(limit: &str) -> String {
    Text::PreviewSaveTooLarge.text().replace("{limit}", limit)
}

/// A save that did not happen, and why. The `{reason}` is a clause of this
/// table — [`Text::PreviewNothingToSave`], and for a preview save on the storage
/// worker [`Text::PreviewSaveNotStarted`], [`Text::PreviewSaveTooLarge`],
/// [`Text::PreviewSaveLink`], [`Text::PreviewSaveNoExchange`],
/// [`Text::PreviewSaveNameTaken`] or [`Text::PreviewSaveUnread`] — or an
/// `io::Error`, and the second of those is
/// the OS's own sentence in the OS's own language — a known seam, recorded in the
/// inventory's §E and not papered over here.
#[must_use]
pub fn not_saved(reason: &str) -> String {
    match current() {
        Lang::English => format!("Not saved — {reason}"),
        Lang::Chinese => format!("未保存 —— {reason}"),
    }
}

// `quit_unsaved_message` — `Unsaved: a.txt, b.md`, the summary card's one
// sentence — **left this file on 2026-08-25** (B1). The card lists the files one
// per line now, and a line that is a file name is not a sentence: what it needed
// from this table was a preposition it no longer has anywhere to put. The lines
// themselves are built by `restore::unsaved_lines` and `unsaved_line`, which are
// a *name* and a *tab's own title* joined by an em dash — two strings this table
// never owned.

/// **How many names a card lists before it says how many more** ((b)11's bound).
pub const NAMES_ON_A_CARD: usize = 3;

/// **`files`, as one list in `lang`**: `a`, `a and b`, `a, b and c` — and past
/// `bound` names, `a, b, c and 2 more`.
#[must_use]
pub fn files_listed_in(lang: Lang, files: &[&str], bound: Option<usize>) -> String {
    let separator = Text::ListSeparator.in_lang(lang);
    let shown = bound.map_or(files.len(), |bound| bound.min(files.len()));
    if shown < files.len() {
        return Text::ListMore
            .in_lang(lang)
            .replace("{names}", &files[..shown].join(separator))
            .replace("{count}", &(files.len() - shown).to_string());
    }
    match files {
        [] => String::new(),
        [one] => (*one).to_owned(),
        [names @ .., last] => Text::ListLast
            .in_lang(lang)
            .replace("{names}", &names.join(separator))
            .replace("{last}", last),
    }
}

/// **The running-work card's line** (0.4.10 plan row 87, part 87e; the coordinator's item 16 of
/// 2026-11-14 and R6 of 2026-11-19): what is running, by count, in digits; a part whose count is
/// zero left out; "it" for one thing and "them" otherwise. `None` when nothing runs.
#[must_use]
pub fn quit_running_work(agents: usize, commands: usize) -> Option<String> {
    quit_running_work_in(current(), agents, commands)
}

/// [`quit_running_work`] in a named language. One whole sentence per shape, so that each language
/// writes its own order and measure words.
#[must_use]
pub fn quit_running_work_in(lang: Lang, agents: usize, commands: usize) -> Option<String> {
    let entry = match (agents, commands) {
        (0, 0) => return None,
        (1, 0) => Text::QuitRunningAgent,
        (_, 0) => Text::QuitRunningAgents,
        (0, 1) => Text::QuitRunningCommand,
        (0, _) => Text::QuitRunningCommands,
        (1, 1) => Text::QuitRunningAgentCommand,
        (1, _) => Text::QuitRunningAgentCommands,
        (_, 1) => Text::QuitRunningAgentsCommand,
        (_, _) => Text::QuitRunningAgentsCommands,
    };
    Some(
        entry
            .in_lang(lang)
            .replace("{agents}", &agents.to_string())
            .replace("{commands}", &commands.to_string()),
    )
}

/// **The cancelled quit's card** (T-QUIT-DOCUMENTS): `settings.json could not be
/// saved.` — at most [`NAMES_ON_A_CARD`] files named, then how many more.
#[must_use]
pub fn quit_documents_not_saved(files: &[&str]) -> String {
    quit_documents_not_saved_in(current(), files)
}

/// [`quit_documents_not_saved`] in a named language.
#[must_use]
pub fn quit_documents_not_saved_in(lang: Lang, files: &[&str]) -> String {
    Text::QuitDocumentsNotSaved.in_lang(lang).replace(
        "{files}",
        &files_listed_in(lang, files, Some(NAMES_ON_A_CARD)),
    )
}

/// **The storage pass's card** (T-STORE-NOTICE; design note 2026-10-11 §3.6,
/// (b)11): one line per file, in the notice's order —
/// `settings.json: Theme and Font size came from disk.` — each clause naming at
/// most [`NAMES_ON_A_CARD`] values, then how many more. A statement, with nothing
/// to choose: the file has already won.
#[must_use]
pub fn merge_notice(notice: &crate::document_request::MergeNotice) -> String {
    merge_notice_in(current(), notice)
}

/// [`merge_notice`] in a named language.
#[must_use]
pub fn merge_notice_in(lang: Lang, notice: &crate::document_request::MergeNotice) -> String {
    let clause = |text: Text, names: &[String]| {
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        text.in_lang(lang).replace(
            "{names}",
            &files_listed_in(lang, &names, Some(NAMES_ON_A_CARD)),
        )
    };
    notice
        .files
        .iter()
        .map(|file| {
            let mut clauses = Vec::new();
            if !file.values.is_empty() {
                clauses.push(clause(Text::MergeFromDisk, &file.values));
            }
            if !file.not_applied.is_empty() {
                clauses.push(clause(Text::MergeNotApplied, &file.not_applied));
            }
            Text::MergeFileLine
                .in_lang(lang)
                .replace("{file}", file.file)
                .replace(
                    "{clauses}",
                    &clauses.join(Text::MergeClauseSeparator.in_lang(lang)),
                )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// **What the system's message box says when a stop kept a change nowhere**
/// (T-QUIT-DOCUMENTS; revision (d)3): every such file, named.
#[must_use]
pub fn stopped_changes_lost(files: &[&str]) -> String {
    stopped_changes_lost_in(current(), files)
}

/// [`stopped_changes_lost`] in a named language.
#[must_use]
pub fn stopped_changes_lost_in(lang: Lang, files: &[&str]) -> String {
    match files {
        [one] => Text::StoppedChangeLost.in_lang(lang).replace("{file}", one),
        _ => Text::StoppedChangesLost
            .in_lang(lang)
            .replace("{files}", &files_listed_in(lang, files, None)),
    }
}

/// **What the save branch could not save** (slice E2 phase ①, v3 复审 ④-a).
///
/// The names and nothing else. A quit that stopped here has left every window
/// exactly where it was, so the card's whole job is to say which of the things
/// it was asked to write are still only in memory — the reader can see the rest
/// of the state for themselves, because it is still on the screen.
#[must_use]
pub fn quit_not_saved(names: &str) -> String {
    quit_not_saved_in(current(), names)
}

fn quit_not_saved_in(lang: Lang, names: &str) -> String {
    match lang {
        Lang::English => format!("Not saved: {names}"),
        Lang::Chinese => format!("未能保存：{names}"),
    }
}

/// **What a quit answered `Save` says when it stopped waiting for saves still on their way**
/// (S-6c): the names, and that they are not yet on the disk — true at the bound, whatever the
/// worker answers later. [`quit_not_saved`]'s card, for the saves that have not answered.
#[must_use]
pub fn quit_save_on_its_way(names: &str) -> String {
    quit_save_on_its_way_in(current(), names)
}

fn quit_save_on_its_way_in(lang: Lang, names: &str) -> String {
    Text::QuitSaveOnItsWay
        .in_lang(lang)
        .replace("{names}", names)
}

/// **One row of `Move to window ▸`** (B9, user ruling 2026-08-25).
///
/// A window in this product has no name of its own — the title bar borrows the
/// active tab's — so the row names it the two ways a reader can actually tell
/// two windows apart from a menu: **where it stands in the run**, which is the
/// order they were opened in and the order this list is drawn in, and **how much
/// is in it**. The ruling wrote the shape out: 「Window 1 · 3 tabs」.
///
/// The active tab's title is deliberately not borrowed here. It is the one
/// string about a window that changes while the menu is open — a shell prints a
/// new title, a tab is renamed — and a row that renamed itself under a hand
/// already moving toward it is the failure `text_when`'s snapshot exists to
/// avoid one surface up.
#[must_use]
pub fn window_row(ordinal: usize, tabs: usize) -> String {
    window_row_in(current(), ordinal, tabs)
}

fn window_row_in(lang: Lang, ordinal: usize, tabs: usize) -> String {
    match lang {
        // English counts its nouns, so the row does too: `1 tab` and `2 tabs`.
        // A row reading `1 tabs` is a sentence written by a program.
        Lang::English if tabs == 1 => format!("Window {ordinal} · 1 tab"),
        Lang::English => format!("Window {ordinal} · {tabs} tabs"),
        Lang::Chinese => format!("窗口 {ordinal} · {tabs} 个标签"),
    }
}

/// **The meta line's second field**, when the pixels under it are a reduction of
/// the file's own (owner's ruling 2026-09-12) — see [`Text::PictureShownAt`].
///
/// The numbers come from `preview::format_pixel_size`, the one spelling of a
/// picture's size in this window, so a reduced picture's two sizes are written
/// the same way as every other size the program prints.
#[must_use]
pub fn picture_shown_at(width: u32, height: u32) -> String {
    format!(
        "{} {}",
        Text::PictureShownAt.text(),
        crate::preview::format_pixel_size(width, height)
    )
}

/// **Why this picture is not on the glass** (owner's ruling 2026-09-12).
///
/// It takes the **error** and not a rendered string, which is
/// [`background_picture_refused`]'s arrangement and for its reason: the refusals
/// a picture raises about its own *size* are facts this table can say in either
/// language, and a `to_string()` at the worker would have arrived here in
/// English with nothing left to translate.
///
/// **One sentence per verdict, wherever the pane hears it.** The two call sites
/// used to disagree: the surface that happened to be watching when the answer
/// landed got the decoder's `Display`, and a surface that opened the same file
/// afterwards got [`Text::PreviewFailedImageLoad`] — two sentences about one
/// file, chosen by timing. They come through here now.
///
/// Three verdicts keep an untranslated clause, and each is a **known seam**
/// recorded in the inventory's §E exactly as [`not_saved`]'s is: an `io::Error`
/// is the operating system's own sentence, a decode failure is the decoder's,
/// and both say something the reader can act on that no table entry could. Every
/// other verdict is a fact about the file with no detail to add, and gets the
/// one sentence this table has always had for it.
#[must_use]
pub fn picture_refused(error: &bt_term::InlineImageDecodeError) -> String {
    use bt_term::InlineImageDecodeError as Refusal;
    match error {
        Refusal::FileTooLarge { .. } => Text::PreviewFailedFileTooLarge.text().to_owned(),
        Refusal::TooManyPixels => Text::PreviewFailedTooManyPixels.text().to_owned(),
        Refusal::Io(reason) | Refusal::HeldElsewhere(reason) | Refusal::Decode(reason) => {
            preview_failed(reason)
        }
        Refusal::InvalidBase64
        | Refusal::TooLarge
        | Refusal::InvalidPath
        | Refusal::UnsupportedFormat
        | Refusal::InvalidDimensions
        // A host's executor answers it (`bt_compose::pump`); this build's lane never does.
        | Refusal::HostDeclined => Text::PreviewFailedImageLoad.text().to_owned(),
    }
}

/// The preview's failure banner when the reason came from the OS.
#[must_use]
pub fn preview_failed(reason: &str) -> String {
    match current() {
        Lang::English => format!("Preview failed: {reason}"),
        Lang::Chinese => format!("预览失败：{reason}"),
    }
}

/// A pane that came up as something other than what was asked for.
#[must_use]
pub fn fallback_banner_text(requested: &str, started: &str) -> String {
    match current() {
        Lang::English => format!("{requested} failed to start; using {started} instead."),
        Lang::Chinese => format!("{requested} 启动失败，改用 {started}。"),
    }
}

/// A pane whose saved profile this build has never heard of.
///
/// The id keeps its `{:?}` quoting in both languages, because the quotes are what
/// make it clear where the id starts and stops — it is a string out of a file,
/// and it may contain anything.
#[must_use]
pub fn unknown_profile_banner_text(unknown: &str, started: &str) -> String {
    match current() {
        Lang::English => {
            format!("There is no profile {unknown:?}; using {started} instead.")
        }
        Lang::Chinese => format!("没有名为 {unknown:?} 的配置，改用 {started}。"),
    }
}

/// The card raised when a scheme file has been sent to the Recycle Bin.
///
/// **Both facts, and no advice.** The file name is what the reader has to be
/// able to find again and the Recycle Bin is where they will find it — a delete
/// that says only "deleted" leaves somebody who pressed the wrong button with
/// nothing to do. The second clause names the scheme now in force, for
/// [`scheme_in_use_gone`]'s reason: the row moved, and a row that moves without
/// saying where is a row the reader has to go and check.
/// **The second clause only when a row actually moved** (user report
/// 2026-08-18). Since the verb became a menu over the whole folder, the ordinary
/// case is deleting a scheme nobody is wearing — and a card announcing which
/// scheme "is in force" after an operation that changed no colours would be
/// reporting a move that did not happen.
#[must_use]
pub fn scheme_deleted(file: &str, fallback: Option<&str>) -> String {
    match (current(), fallback) {
        (Lang::English, Some(fallback)) => {
            format!("{file} — moved to the Recycle Bin. {fallback} is in force.")
        }
        (Lang::Chinese, Some(fallback)) => {
            format!("{file} —— 已移入回收站。当前使用 {fallback}。")
        }
        (Lang::English, None) => format!("{file} — moved to the Recycle Bin."),
        (Lang::Chinese, None) => format!("{file} —— 已移入回收站。"),
    }
}

/// A delete that did not happen, and why. [`not_saved`]'s shape one verb over,
/// and the `{reason}` is the shell's own sentence on the same known seam.
#[must_use]
pub fn not_deleted(reason: &str) -> String {
    match current() {
        Lang::English => format!("Not deleted — {reason}"),
        Lang::Chinese => format!("未删除 —— {reason}"),
    }
}

/// A file or folder the disk would not make, and why (0.3) — [`not_deleted`]'s
/// shape one verb over, carrying the operating system's own sentence for the
/// reason [`not_renamed`] does.
///
/// It is the one refusal `New file…` speaks. Every other one — a name with a
/// separator in it, a name the folder already has, a device name — is a fact
/// about the *draft*, said in the box the draft was typed in by turning it red;
/// a folder this account may not write to is a fact about the machine that no
/// box can show.
#[must_use]
pub fn not_created(reason: &str) -> String {
    match current() {
        Lang::English => format!("Not created — {reason}"),
        Lang::Chinese => format!("未创建 —— {reason}"),
    }
}

/// The card raised when the chosen background picture is not on screen.
///
/// **The file, then what was asked of it.** The sentence the report caught —
/// "Preview failed: inline image exceeds its decode limit" — got both halves
/// wrong: it named no file, and it explained the failure in terms of a
/// mechanism (an inline image) that the reader of the Appearance page has never
/// met and whose limit was not the one applied.
///
/// It takes the **error** and not a rendered string, which is the whole reason
/// `bt_term::BackgroundImageError` carries facts rather than a sentence: a
/// `to_string()` on the far side of a worker would have arrived here in English
/// with nothing left to translate. The two seams that stay in the OS's own
/// language are the `io::Error` and the decoder's, and those are recorded in the
/// inventory's §E exactly as [`not_saved`]'s is.
#[must_use]
pub fn background_picture_refused(file: &str, error: &bt_term::BackgroundImageError) -> String {
    refusal_in_lang(current(), file, error)
}

/// [`background_picture_refused`] with the language named, which is
/// [`Text::in_lang`]'s split for the same reason: `CURRENT` is one global, and a
/// test that switched it to read the other column would be switching it under
/// every other test in the process.
fn refusal_in_lang(lang: Lang, file: &str, error: &bt_term::BackgroundImageError) -> String {
    use bt_term::BackgroundImageError as Refusal;
    match (lang, error) {
        (Lang::English, Refusal::InvalidPath) => {
            format!("{file} is not a picture file this window can open")
        }
        (Lang::Chinese, Refusal::InvalidPath) => format!("{file} 不是这扇窗能打开的图片文件"),
        // A held file says what an unreadable one says, in the operating system's own words: no
        // sentence of its own (T-HELD-FILE-IN-THE-OTHER-PICTURE-LANES).
        (Lang::English, Refusal::Io(reason) | Refusal::HeldElsewhere(reason)) => {
            format!("{file} could not be read: {reason}")
        }
        (Lang::Chinese, Refusal::Io(reason) | Refusal::HeldElsewhere(reason)) => {
            format!("{file} 无法读取：{reason}")
        }
        (Lang::English, Refusal::TooLarge { bytes, limit }) => format!(
            "{file} is {} and a background picture may be up to {}",
            bt_term::mebibytes(*bytes),
            bt_term::mebibytes(*limit)
        ),
        (Lang::Chinese, Refusal::TooLarge { bytes, limit }) => format!(
            "{file} 有 {}，背景图最大 {}",
            bt_term::mebibytes(*bytes),
            bt_term::mebibytes(*limit)
        ),
        (Lang::English, Refusal::UnsupportedFormat) => {
            format!("{file} is not a picture format this build decodes")
        }
        (Lang::Chinese, Refusal::UnsupportedFormat) => format!("{file} 的格式这个版本无法解码"),
        (Lang::English, Refusal::Decode(reason)) => {
            format!("{file} could not be decoded: {reason}")
        }
        (Lang::Chinese, Refusal::Decode(reason)) => format!("{file} 解码失败：{reason}"),
        (Lang::English, Refusal::InvalidDimensions) => {
            format!("{file} has no pixels, or more of them than this build will decode")
        }
        (Lang::Chinese, Refusal::InvalidDimensions) => {
            format!("{file} 没有像素，或像素数超出这个版本的解码上限")
        }
    }
}

// ── the front door's own words (Windows landing block, slice 0) ────────────

/// Everything `folio.exe` says about its own command line.
///
/// **A second small table rather than ten free functions**, and the shape is
/// [`Text`]'s and not the value-carrying family's above: every one of these
/// carries a value, so none of them can be a `&'static str` — but every one of
/// them also has to be readable *in a named language*, which the ambient
/// `current()` the family below reads cannot give a test. `crate::seats`'s own
/// note states the suite's rule in as many words: [`install`] is a process-wide
/// answer and a test that moved it would move it under every other test running
/// beside it. So the column is a parameter, exactly as it is for `Text::in_lang`
/// and for the three PSReadLine row lines, and [`Self::text`] is the ambient
/// reading the product actually uses.
///
/// Five of these are said on a card the moment a window opens; five are said in
/// a console or a message box on a launch that never opens one. The pins for
/// what each of them is *for* are in `crate::cli`, beside the fault and the
/// refusal that raise them.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CliText<'a> {
    /// The whole of what `--help` answers with, and what sits under every
    /// refusal.
    ///
    /// **The profile ids are the payload**, built from `profiles::PROFILES` at
    /// the call site. Written into the literal they would be two lists of five,
    /// in two languages, that nothing would update the day a profile is added —
    /// and a usage block that lies about what `--profile` takes is worse than
    /// one that omits the list.
    ///
    /// The flag names are not translated, for the reason this file's header
    /// gives about `git` and `LaTeX`: they are what a person types, and a
    /// translated `--cwd` would be a switch this program has not got.
    Usage { profile_ids: &'a str },
    /// A flag that takes a value, given without one.
    MissingValue(&'a str),
    /// A flag this build has not got.
    UnknownFlag(&'a str),
    /// A flag given twice — refused rather than resolved, see
    /// `crate::cli::CliFault::Repeated`.
    RepeatedFlag(&'a str),
    /// A second bare path. One command line names one place.
    ExtraPath(&'a str),
    /// A flag that only says something beside another, given without it
    /// (`crate::cli::CliFault::Unpaired`, T-UPDATE-MOVE-HELD-RETRY).
    UnpairedFlag { flag: &'a str, needs: &'a str },
    /// `--cwd` named something that is not a folder.
    ///
    /// The second sentence is the half the reader cannot see for themselves: the
    /// window in front of them looks exactly like a window opened with no
    /// arguments at all, and without it a folder that was deleted and a shortcut
    /// that lost its arguments read identically.
    NoSuchFolder(&'a str),
    /// `--profile` named an id this build has not got. The id keeps its quotes
    /// for [`unknown_profile_banner_text`]'s reason: it came from outside and may
    /// be anything, including nothing but spaces.
    NoSuchProfile(&'a str),
    /// The bare path named nothing at all.
    NoSuchPath(&'a str),
    /// A real folder the chosen profile has no name for — a UNC share handed to
    /// WSL, and nothing else on this machine.
    UnreachableFolder {
        profile_title: &'a str,
        folder: &'a str,
    },
    /// A bare folder given alongside `--cwd`.
    PlaceAlreadyNamed(&'a str),
    /// **The window went away and this is why.**
    ///
    /// Said in a message box, because `folio.exe` is a windows-subsystem binary
    /// whose `stderr` is a log file by the time anything can panic: without this
    /// sentence a crash is a window vanishing, and the report it produces is
    /// "it closed". The path is the payload — a log file whose location is not
    /// on the screen is a log file nobody attaches.
    Crashed { log: &'a str },
}

impl CliText<'_> {
    /// This line in the language the window is drawing in.
    #[must_use]
    pub fn text(&self) -> String {
        self.in_lang(current())
    }

    /// This line in a named language.
    #[must_use]
    pub fn in_lang(&self, lang: Lang) -> String {
        match self {
            Self::Usage { profile_ids } => match lang {
                Lang::English => format!(
                    "folio [--cwd <folder>] [--profile <id>] [--new-window | --tab] \
                     [--with-environment] [<path>]\n\n\
                     \x20 --cwd <folder>    the first pane opens in that folder\n\
                     \x20 --profile <id>    the first pane's shell: {profile_ids}\n\
                     \x20 --new-window      a window of its own, not a tab in the Folio already \
                     running\n\
                     \x20 --tab             a tab in the Folio already running, not a window\n\
                     \x20 --with-environment  the tab keeps the environment of the terminal you \
                     started it from\n\
                     \x20 <path>            a folder opens a pane there; a file opens a preview\n\
                     \x20 -h, --help        this text\n\
                     \x20 --version         which build this is\n\
                     \x20 --remove-explorer-menu  take this copy of Folio out of Explorer's \
                     right-click menu\n\
                     \x20 --remove-shell-integration  remove Folio lines from this account's PowerShell profiles"
                ),
                Lang::Chinese => format!(
                    "folio [--cwd <文件夹>] [--profile <id>] [--new-window | --tab] \
                     [--with-environment] [<路径>]\n\n\
                     \x20 --cwd <文件夹>    第一个窗格在这个文件夹里打开\n\
                     \x20 --profile <id>    第一个窗格用哪种 shell：{profile_ids}\n\
                     \x20 --new-window      另开一扇窗，不在已经开着的 Folio 里加标签\n\
                     \x20 --tab             在已经开着的 Folio 里加标签，不另开窗\n\
                     \x20 --with-environment  这个标签沿用启动它的终端的环境\n\
                     \x20 <路径>            文件夹等同 --cwd，文件则打开预览\n\
                     \x20 -h, --help        显示这段说明\n\
                     \x20 --version         显示这是哪一个构建\n\
                     \x20 --remove-explorer-menu  把这份 Folio 从资源管理器的右键菜单里撤掉\n\
                     \x20 --remove-shell-integration  从当前账户的 PowerShell $PROFILE 移除 Folio 整合行"
                ),
            },
            Self::MissingValue(flag) => match lang {
                Lang::English => format!("{flag} takes a value."),
                Lang::Chinese => format!("{flag} 后面要跟一个值。"),
            },
            Self::UnknownFlag(flag) => match lang {
                Lang::English => format!("There is no {flag} option."),
                Lang::Chinese => format!("没有 {flag} 这个选项。"),
            },
            Self::RepeatedFlag(flag) => match lang {
                Lang::English => format!("{flag} was given twice."),
                Lang::Chinese => format!("{flag} 给了两次。"),
            },
            Self::UnpairedFlag { flag, needs } => match lang {
                Lang::English => format!("{flag} was given without {needs}."),
                Lang::Chinese => format!("{flag} 需要搭配 {needs} 使用。"),
            },
            Self::ExtraPath(path) => match lang {
                Lang::English => format!("One path at a time — {path} is the second."),
                Lang::Chinese => format!("一次只能给一个路径，{path} 是第二个。"),
            },
            Self::NoSuchFolder(folder) => match lang {
                Lang::English => {
                    format!("No folder at {folder}. This pane opened where a new one would.")
                }
                Lang::Chinese => format!("{folder} 不是一个文件夹，这个窗格开在新窗格的默认位置。"),
            },
            Self::NoSuchProfile(id) => match lang {
                Lang::English => {
                    format!("No profile called {id:?}. This pane opened with the default.")
                }
                Lang::Chinese => format!("没有叫 {id:?} 的配置，这个窗格用了默认配置。"),
            },
            Self::NoSuchPath(path) => match lang {
                Lang::English => format!("There is no {path}."),
                Lang::Chinese => format!("{path} 不存在。"),
            },
            Self::UnreachableFolder {
                profile_title,
                folder,
            } => match lang {
                Lang::English => format!(
                    "{profile_title} has no name for {folder}. This pane opened at its own start."
                ),
                Lang::Chinese => {
                    format!("{profile_title} 无法表示 {folder}，这个窗格开在它自己的起始位置。")
                }
            },
            Self::PlaceAlreadyNamed(folder) => match lang {
                Lang::English => {
                    format!("--cwd already said where to open, so {folder} was not used.")
                }
                Lang::Chinese => format!("--cwd 已经说了在哪里打开，{folder} 没有被采用。"),
            },
            Self::Crashed { log } => match lang {
                Lang::English => {
                    format!(
                        "Folio stopped because of a fault inside it.\n\nWhat it recorded is in:\n{log}"
                    )
                }
                Lang::Chinese => {
                    format!("Folio 因为自身的一个故障停了。\n\n它记下的东西在：\n{log}")
                }
            },
        }
    }

    /// One of each, for the tests that have to walk the whole table.
    ///
    /// Written out rather than derived, for [`Text::ALL`]'s reason and with the
    /// one difference this table's payloads force: a variant added without a line
    /// here fails nothing at compile time, so the `match` in
    /// `every_line_of_the_front_door_reads_in_both_languages` is exhaustive over
    /// the enum and this list is checked against its own length.
    ///
    /// The samples deliberately contain no Han characters of their own, so that
    /// the Chinese column's own words are what the Han test finds.
    #[cfg(test)]
    pub const SAMPLES: [Self; 12] = [
        Self::Usage {
            profile_ids: "pwsh, winps",
        },
        Self::MissingValue("--cwd"),
        Self::UnknownFlag("--nope"),
        Self::RepeatedFlag("--profile"),
        Self::ExtraPath(r"D:\b"),
        Self::UnpairedFlag {
            flag: "--update-held-file",
            needs: "--update-journal-held",
        },
        Self::NoSuchFolder(r"D:\gone"),
        Self::NoSuchProfile("fish"),
        Self::NoSuchPath(r"D:\gone"),
        Self::UnreachableFolder {
            profile_title: "WSL",
            folder: r"\\server\share",
        },
        Self::PlaceAlreadyNamed(r"D:\b"),
        Self::Crashed {
            log: r"C:\Temp\folio-panic.log",
        },
    ];
}

// ── the tail's own value-carrying strings (§7.1.6c-7) ──────────────────────
//
// Every one of these is a sentence with a number, a name or a path in it, which
// is why it is here and not in the table: the table is `&'static str` and these
// allocate. They are written as a private `…_in(lang, …)` with a public wrapper
// that reads the language in force, for one reason — a test
// that had to `install` a language in order to read a sentence would be a test
// racing every other test in this file for the process's own answer.

/// The recorder's third refusal: the chord is taken, and by which row.
///
/// **No swap is offered**, so the sentence's whole job is to name the row that
/// has it — which is what a reader needs in order to go and clear it themselves.
#[must_use]
pub fn shortcut_already_used(title: &str) -> String {
    shortcut_already_used_in(current(), title)
}

fn shortcut_already_used_in(lang: Lang, title: &str) -> String {
    match lang {
        Lang::English => format!("Already used by {title}"),
        Lang::Chinese => format!("已被「{title}」占用"),
    }
}

/// **The offer a conflict carries** (user ruling 2026-08-26): the key still
/// under the reader's finger, and the row the chord would come off.
///
/// **One clause and not [`shortcut_already_used`] with an offer joined to it.**
/// The recorder writes into the muted line under a shortcut's name — one line of
/// the narrowest column in the dialog — and the joined form came off the real
/// window as `Already used by Close pane · Enter take…`, cut in exactly the half
/// that says what to press. Naming the holder as the *object of the verb* says
/// both facts in thirty characters, and a sentence with no second clause has no
/// second clause to lose.
///
/// It names the key rather than a button because there is no button: the
/// recorder holds the whole keyboard while it is open, and `Enter` is already
/// the only way an ordinary candidate is committed.
#[must_use]
pub fn shortcut_take_it_from(title: &str) -> String {
    shortcut_take_it_from_in(current(), title)
}

fn shortcut_take_it_from_in(lang: Lang, title: &str) -> String {
    match lang {
        Lang::English => format!("Enter takes it from {title}"),
        Lang::Chinese => format!("按 Enter 从「{title}」拿过来"),
    }
}

/// **What the palette prints to the right of a command it already ran**
/// (DESIGN.md §7.55 ③).
///
/// Three facts in the order a reader wants them: whether it failed, how long it
/// took, and where it ran. A written function rather than a [`Text`] entry
/// because two of the three are numbers and the third is a name, and a format
/// string with three holes in it is a sentence one translator cannot see the
/// shape of — [`key_hint_more`]'s own reason, one hole further along.
///
/// An exit code of zero is **not** printed. "It worked" is the ordinary case
/// and a column that said so on nine rows out of ten would be a column the eye
/// stops reading, which is exactly when it would miss the tenth.
///
/// **A command with no `D` yet says so first** (DESIGN.md §7.55 ⑨), in the
/// rail's own words — [`rail_glance_running`], which is where this product
/// already had a phrase for it. Saying it *first* is the point: a running
/// command is the one row on this list whose two other facts are both missing —
/// no exit code, and no duration, because there is no end to measure to — so a
/// row that only said which pane it was in would look like a row whose command
/// had simply left no trace.
#[must_use]
pub fn palette_command_hint(
    running: bool,
    exit_code: Option<i32>,
    duration: Option<std::time::Duration>,
    pane: &str,
) -> String {
    palette_command_hint_in(current(), running, exit_code, duration, pane)
}

fn palette_command_hint_in(
    lang: Lang,
    running: bool,
    exit_code: Option<i32>,
    duration: Option<std::time::Duration>,
    pane: &str,
) -> String {
    let mut parts: Vec<String> = Vec::new();
    if let Some(code) = exit_code.filter(|code| *code != 0) {
        parts.push(match lang {
            Lang::English => format!("exit {code}"),
            Lang::Chinese => format!("退出码 {code}"),
        });
    }
    if let Some(spent) = duration {
        parts.push(spent_words(spent));
    }
    if !pane.is_empty() {
        parts.push(pane.to_owned());
    }
    let said = parts.join(" · ");
    if running {
        return rail_glance_running_in(lang, &said);
    }
    said
}

/// How long a command took, in the coarsest unit that still says something.
///
/// Milliseconds under a second, one decimal of a second under a minute, and
/// whole minutes and seconds above it. The units are the same in both languages
/// — they are symbols rather than words — so this one is not a `match` on the
/// language, and saying so here is cheaper than the reader wondering.
fn spent_words(spent: std::time::Duration) -> String {
    let millis = spent.as_millis();
    if millis < 1000 {
        return format!("{millis}ms");
    }
    let seconds = spent.as_secs_f64();
    if seconds < 60.0 {
        return format!("{seconds:.1}s");
    }
    let whole = spent.as_secs();
    format!("{}m{:02}s", whole / 60, whole % 60)
}

/// **The hint card's last cell, when the window could not hold every line**
/// (§7.1.5e′).
///
/// [`git_more_changed_files`]'s own rule one surface over, and it is the rule
/// rather than a courtesy: a card that showed fourteen of sixteen without saying
/// so would be this window teaching a reader that two chords do not exist.
#[must_use]
pub fn key_hint_more(count: usize) -> String {
    key_hint_more_in(current(), count)
}

fn key_hint_more_in(lang: Lang, count: usize) -> String {
    match lang {
        Lang::English => format!("{count} more not shown"),
        Lang::Chinese => format!("还有 {count} 个没显示"),
    }
}

/// **How many pages the glance card says a document holds** (user ruling
/// 2026-08-25; `docs/DESIGN.md` §7.10 ⑥).
///
/// The plural is one `if`, on [`git_pill_ahead`]'s own reasoning: a one-page PDF
/// is an everyday thing — a receipt, a boarding pass, a signed form — and "1
/// pages" on a card whose whole job is stating a fact would undo the fact.
#[must_use]
pub fn peek_page_count(count: usize) -> String {
    peek_page_count_in(current(), count)
}

fn peek_page_count_in(lang: Lang, count: usize) -> String {
    match lang {
        Lang::English if count == 1 => "1 page".to_owned(),
        Lang::English => format!("{count} pages"),
        Lang::Chinese => format!("{count} 页"),
    }
}

/// R33's own row: the status read everything and the page shows the first two
/// thousand, and it says so rather than quietly being short.
#[must_use]
pub fn git_more_changed_files(count: usize) -> String {
    git_more_changed_files_in(current(), count)
}

fn git_more_changed_files_in(lang: Lang, count: usize) -> String {
    match lang {
        Lang::English => format!("{count} more changed files not shown"),
        Lang::Chinese => format!("还有 {count} 个改动的文件没有显示"),
    }
}

/// A file git followed to a new name — **one sentence for the panel and the
/// graph**, which spelled it with two different dashes until this slice.
#[must_use]
pub fn git_renamed_from(path: &str, from: &str) -> String {
    git_renamed_from_in(current(), path, from)
}

fn git_renamed_from_in(lang: Lang, path: &str, from: &str) -> String {
    match lang {
        Lang::English => format!("{path} — renamed from {from}"),
        Lang::Chinese => format!("{path} —— 从 {from} 重命名而来"),
    }
}

/// **Where a change stands, fitted around what the change is**
/// (T-GIT-STATUS-WORDS) — `Modified` becomes `Modified, staged`.
///
/// A clause and not two more entries per letter: the index's column says *this
/// is what git was told to remember*, and it says it the same way about every
/// one of the six letters that can stand there.
#[must_use]
pub fn git_status_staged(word: &str) -> String {
    git_status_staged_in(current(), word)
}

fn git_status_staged_in(lang: Lang, word: &str) -> String {
    match lang {
        Lang::English => format!("{word}, staged"),
        Lang::Chinese => format!("{word}，已暂存"),
    }
}

/// **The two halves of a file that is in the index and changed again since**
/// (T-GIT-STATUS-WORDS) — `MM`, `AD`, `RM` and the rest of git's pairs.
///
/// The dash is [`git_renamed_from`]'s, which is the one this window already
/// spends on "and here is the other half of that fact".
#[must_use]
pub fn git_status_since(staged: &str, since: &str) -> String {
    git_status_since_in(current(), staged, since)
}

fn git_status_since_in(lang: Lang, staged: &str, since: &str) -> String {
    match lang {
        Lang::English => format!("{staged} — {since}"),
        Lang::Chinese => format!("{staged} —— {since}"),
    }
}

/// The three sentences a branch row carries (G36).
///
/// A remote row carries no verb (T9), so it says what it *is* instead of
/// promising a checkout it will not do.
#[must_use]
pub fn git_branch_remote_tip(name: &str) -> String {
    git_branch_remote_tip_in(current(), name)
}

fn git_branch_remote_tip_in(lang: Lang, name: &str) -> String {
    match lang {
        Lang::English => format!("{name} - a branch on a remote"),
        Lang::Chinese => format!("{name} —— 远程上的一个分支"),
    }
}

#[must_use]
pub fn git_branch_current_tip(name: &str) -> String {
    git_branch_current_tip_in(current(), name)
}

fn git_branch_current_tip_in(lang: Lang, name: &str) -> String {
    match lang {
        Lang::English => format!("{name} - the branch you are on"),
        Lang::Chinese => format!("{name} —— 你正在的分支"),
    }
}

#[must_use]
pub fn git_branch_checkout_tip(name: &str) -> String {
    git_branch_checkout_tip_in(current(), name)
}

fn git_branch_checkout_tip_in(lang: Lang, name: &str) -> String {
    match lang {
        Lang::English => format!("Check out {name}"),
        Lang::Chinese => format!("检出 {name}"),
    }
}

/// The masthead of a repository whose first commit has not happened (R7): it has
/// a branch name, and saying only the name would claim a branch that has never
/// existed.
#[must_use]
pub fn git_unborn_masthead(name: &str) -> String {
    git_unborn_masthead_in(current(), name)
}

fn git_unborn_masthead_in(lang: Lang, name: &str) -> String {
    format!("{name} — {}", Text::GitUnborn.in_lang(lang))
}

/// What a count pill says (G22). **The plural is one `if`**, and the alternative
/// is a sentence that is wrong every time the count is one — which on a branch
/// you have just committed to is most of the time.
#[must_use]
pub fn git_pill_ahead(count: usize) -> String {
    git_pill_ahead_in(current(), count)
}

fn git_pill_ahead_in(lang: Lang, count: usize) -> String {
    match lang {
        Lang::English if count == 1 => "1 commit ahead".to_owned(),
        Lang::English => format!("{count} commits ahead"),
        Lang::Chinese => format!("领先 {count} 个提交"),
    }
}

#[must_use]
pub fn git_pill_behind(count: usize) -> String {
    git_pill_behind_in(current(), count)
}

fn git_pill_behind_in(lang: Lang, count: usize) -> String {
    match lang {
        Lang::English if count == 1 => "1 commit behind".to_owned(),
        Lang::English => format!("{count} commits behind"),
        Lang::Chinese => format!("落后 {count} 个提交"),
    }
}

/// `Comparing abc1234 → def5678` (D6). The arrow is a picture and is the same
/// in both columns.
#[must_use]
pub fn graph_compare(left: &str, right: &str) -> String {
    graph_compare_in(current(), left, right)
}

fn graph_compare_in(lang: Lang, left: &str, right: &str) -> String {
    match lang {
        Lang::English => format!("Comparing {left} → {right}"),
        Lang::Chinese => format!("正在比较 {left} → {right}"),
    }
}

/// `3 of 17` — where the search is, out of what it found (T4).
///
/// **The Chinese is a fraction and not a sentence**, and that is a length
/// ruling rather than a translation: the count is drawn at the right-hand end of
/// a 180-pixel field, and `第 3 个，共 17 个` would take the field's own width to
/// say what `3/17` says.
#[must_use]
pub fn graph_search_position(at: usize, total: usize) -> String {
    graph_search_position_in(current(), at, total)
}

fn graph_search_position_in(lang: Lang, at: usize, total: usize) -> String {
    match lang {
        Lang::English => format!("{at} of {total}"),
        Lang::Chinese => format!("{at}/{total}"),
    }
}

/// What the filter's button says once branches have been picked by hand.
#[must_use]
pub fn graph_filter_branches(count: usize) -> String {
    graph_filter_branches_in(current(), count)
}

fn graph_filter_branches_in(lang: Lang, count: usize) -> String {
    match lang {
        // `1 branches` is not English, which is the whole reason this is a
        // function and not a suffix.
        Lang::English if count == 1 => "1 branch".to_owned(),
        Lang::English => format!("{count} branches"),
        Lang::Chinese => format!("{count} 个分支"),
    }
}

/// The counts a file row draws as two numbers, said in words — because two
/// numbers side by side do not say which is which.
#[must_use]
pub fn graph_file_stat(added: u32, removed: u32) -> String {
    graph_file_stat_in(current(), added, removed)
}

fn graph_file_stat_in(lang: Lang, added: u32, removed: u32) -> String {
    match lang {
        Lang::English => {
            let added_lines = if added == 1 { "line" } else { "lines" };
            let removed_lines = if removed == 1 { "line" } else { "lines" };
            format!("{added} {added_lines} added, {removed} {removed_lines} removed")
        }
        Lang::Chinese => format!("增加 {added} 行，删除 {removed} 行"),
    }
}

/// What the Uncommitted Changes row says when you rest on it (V5).
#[must_use]
pub fn graph_uncommitted_tip(count: usize) -> String {
    graph_uncommitted_tip_in(current(), count)
}

fn graph_uncommitted_tip_in(lang: Lang, count: usize) -> String {
    let head = Text::GraphUncommitted.in_lang(lang);
    let foot = Text::GraphClickToList.in_lang(lang);
    match lang {
        Lang::English => {
            let files = if count == 1 { "file" } else { "files" };
            format!("{head} - {count} {files} the working tree has something to say about\n{foot}")
        }
        Lang::Chinese => {
            format!("{head} —— 工作区对 {count} 个文件有话要说\n{foot}")
        }
    }
}

/// What the window says when something has gone on the clipboard (D7).
///
/// The caller has already shortened what it is quoting — see
/// `git_graph::GRAPH_COPIED_MAX_CHARS`, which is where the ruling about how much
/// of a subject a card may repeat lives.
#[must_use]
pub fn graph_copied(said: &str) -> String {
    graph_copied_in(current(), said)
}

fn graph_copied_in(lang: Lang, said: &str) -> String {
    match lang {
        Lang::English => format!("Copied {said}"),
        Lang::Chinese => format!("已复制 {said}"),
    }
}

/// What the window says when a seek runs out of history (D2) — a notice and not
/// a refusal: the commit is further back than this window has read, which is a
/// fact about the reading rather than about the repository.
#[must_use]
pub fn graph_seek_gave_up(short: &str) -> String {
    graph_seek_gave_up_in(current(), short)
}

fn graph_seek_gave_up_in(lang: Lang, short: &str) -> String {
    match lang {
        Lang::English => format!("Commit {short} is further back than the loaded history"),
        Lang::Chinese => format!("提交 {short} 比已加载的历史还要早"),
    }
}

/// What a **folded** tick's glance card counts, and the one it then quotes.
///
/// Two functions rather than one that takes three numbers: the count is a
/// sentence about a bucket and the quotation is the newest thing in it, and the
/// caller composes them because it is the caller that decides whether the tick
/// is folded at all.
#[must_use]
pub fn rail_glance_count(matched: usize, commanded: usize) -> String {
    rail_glance_count_in(current(), matched, commanded)
}

fn rail_glance_count_in(lang: Lang, matched: usize, commanded: usize) -> String {
    match (lang, matched, commanded) {
        (Lang::English, 0, commanded) => format!("{commanded} commands"),
        (Lang::English, matched, 0) => format!("{matched} lines"),
        (Lang::English, matched, commanded) => {
            format!("{matched} lines, {commanded} commands")
        }
        (Lang::Chinese, 0, commanded) => format!("{commanded} 条命令"),
        (Lang::Chinese, matched, 0) => format!("{matched} 行"),
        (Lang::Chinese, matched, commanded) => format!("{matched} 行，{commanded} 条命令"),
    }
}

/// `Window · 3 tabs` — what a Recent row that stands for a whole closed window
/// says when the pointer rests on it (multiwindow slice D, ruling ②).
///
/// A function and not a [`Text`] row because it carries a number, on the same
/// footing as every other counted sentence in this file. The word is in the tip
/// rather than in the row's label because the label is one measured line and
/// already says which tab the window opened with — see `seed::Seed::first_tab`.
///
/// Singular is spelled out in English because "1 tabs" is the kind of sentence a
/// product says when nobody was reading it; Chinese needs no such branch.
#[must_use]
pub fn recent_window_tip(tabs: usize) -> String {
    recent_window_tip_in(current(), tabs)
}

fn recent_window_tip_in(lang: Lang, tabs: usize) -> String {
    match (lang, tabs) {
        (Lang::English, 1) => "Window · 1 tab".to_owned(),
        (Lang::English, tabs) => format!("Window · {tabs} tabs"),
        (Lang::Chinese, tabs) => format!("窗口 · {tabs} 个标签页"),
    }
}

/// `12 lines · latest: cargo test` — the count, and the newest member's own
/// line after it.
#[must_use]
pub fn rail_glance_latest(count: &str, body: &str) -> String {
    rail_glance_latest_in(current(), count, body)
}

fn rail_glance_latest_in(lang: Lang, count: &str, body: &str) -> String {
    match lang {
        Lang::English => format!("{count} · latest: {body}"),
        Lang::Chinese => format!("{count} · 最新：{body}"),
    }
}

/// A command with no `D` yet. Only ever a command: a matched line has no
/// lifetime of its own to report.
#[must_use]
pub fn rail_glance_running(body: &str) -> String {
    rail_glance_running_in(current(), body)
}

fn rail_glance_running_in(lang: Lang, body: &str) -> String {
    match lang {
        Lang::English => format!("running · {body}"),
        Lang::Chinese => format!("运行中 · {body}"),
    }
}

/// How a command the shell called failed ended. Zero is not reported — a card
/// that said `exit 0` would spend its width on the ordinary case.
#[must_use]
pub fn rail_exit_code(code: i32) -> String {
    rail_exit_code_in(current(), code)
}

fn rail_exit_code_in(lang: Lang, code: i32) -> String {
    match lang {
        Lang::English => format!("exit {code}"),
        Lang::Chinese => format!("退出 {code}"),
    }
}

/// The gate's own sentence over unsaved buffers — **by name, always**
/// (§7.1.3). A gate that said "some files have unsaved changes" would be asking
/// you to guess what you are about to lose.
#[must_use]
pub fn gate_unsaved_message(names: &str) -> String {
    gate_unsaved_message_in(current(), names)
}

fn gate_unsaved_message_in(lang: Lang, names: &str) -> String {
    match lang {
        Lang::English => format!("Discard unsaved changes to {names}?"),
        Lang::Chinese => format!("放弃对 {names} 未保存的改动？"),
    }
}

/// And over a working-tree discard (R14), which is not about a buffer at all.
#[must_use]
pub fn gate_git_discard_message(names: &str) -> String {
    gate_git_discard_message_in(current(), names)
}

fn gate_git_discard_message_in(lang: Lang, names: &str) -> String {
    match lang {
        Lang::English => format!(
            "{names} goes back to the last staged or committed version. This cannot be undone."
        ),
        Lang::Chinese => format!("{names} 会回到最后一次暂存或提交的样子。这一步无法撤销。"),
    }
}

/// The same act on a file git has never seen, where *discard* means delete.
#[must_use]
pub fn gate_git_delete_message(names: &str) -> String {
    gate_git_delete_message_in(current(), names)
}

fn gate_git_delete_message_in(lang: Lang, names: &str) -> String {
    match lang {
        Lang::English => {
            format!("{names} is deleted. git has no copy of it, so this cannot be undone.")
        }
        Lang::Chinese => format!("{names} 会被删除。git 没有它的副本，所以无法撤销。"),
    }
}

/// **Short and honest** (v2 ④): it says what the command is going to be — `-d`
/// — without saying the word, because "git will refuse if it is not merged" is
/// what `-d` means and is the one thing a reader needs before pressing.
#[must_use]
pub fn gate_delete_branch_message(names: &str) -> String {
    gate_delete_branch_message_in(current(), names)
}

fn gate_delete_branch_message_in(lang: Lang, names: &str) -> String {
    match lang {
        Lang::English => format!("Delete branch {names}? git will refuse if it is not merged."),
        Lang::Chinese => format!("删除分支 {names}？如果它还没有合并，git 会拒绝。"),
    }
}

/// And a tag, which git never refuses.
#[must_use]
pub fn gate_delete_tag_message(names: &str) -> String {
    gate_delete_tag_message_in(current(), names)
}

fn gate_delete_tag_message_in(lang: Lang, names: &str) -> String {
    match lang {
        Lang::English => format!("Delete tag {names}? The commit it names stays where it is."),
        Lang::Chinese => format!("删除标签 {names}？它指向的提交留在原处。"),
    }
}

/// **By count, because there is no name**: what this one deletes is a pane's own
/// past, which is not called anything.
#[must_use]
pub fn gate_clear_scrollback_message(amount: &str) -> String {
    gate_clear_scrollback_message_in(current(), amount)
}

fn gate_clear_scrollback_message_in(lang: Lang, amount: &str) -> String {
    match lang {
        Lang::English => {
            format!("{amount} of past output is deleted. Search over it will find nothing.")
        }
        Lang::Chinese => format!("{amount} 的历史输出会被删除。在其中搜索将一无所获。"),
    }
}

/// **It says what state you come out in**, because that is the whole of what
/// makes this one worth asking. Nothing is lost and the sentence does not
/// pretend otherwise; what it names is the thing a reader cannot see from the
/// row they pressed — that the repository stops being on a branch.
#[must_use]
pub fn gate_detach_message(names: &str) -> String {
    gate_detach_message_in(current(), names)
}

fn gate_detach_message_in(lang: Lang, names: &str) -> String {
    match lang {
        Lang::English => format!(
            "The working tree moves to {names}. HEAD stops being on a branch \
             until you check one out again."
        ),
        Lang::Chinese => {
            format!("工作区会移到 {names}。在你重新检出一条分支之前，HEAD 不再站在任何分支上。")
        }
    }
}

/// And with work in the tree, the other half first: what could be carried into
/// somewhere else is what a reader would want to know before anything about
/// where they are standing.
#[must_use]
pub fn gate_dirty_checkout_message(names: &str, detach: bool) -> String {
    gate_dirty_checkout_message_in(current(), names, detach)
}

fn gate_dirty_checkout_message_in(lang: Lang, names: &str, detach: bool) -> String {
    match lang {
        Lang::English => format!(
            "Uncommitted changes are carried across to {names}{}. git refuses \
             the ones it would have to overwrite.",
            if detach {
                ", and HEAD stops being on a branch"
            } else {
                ""
            }
        ),
        Lang::Chinese => format!(
            "未提交的改动会被带到 {names}{}。git 会拒绝那些必须覆盖才能完成的移动。",
            if detach {
                "，并且 HEAD 不再站在任何分支上"
            } else {
                ""
            }
        ),
    }
}

/// What the card says after a checkout onto a branch.
///
/// **The name and nothing else.** A notice about a move whose whole content is
/// where you moved to has no second clause worth reading, and the card's verb
/// says what the alternative is.
#[must_use]
pub fn checkout_notice(branch: &str) -> String {
    checkout_notice_in(current(), branch)
}

fn checkout_notice_in(lang: Lang, branch: &str) -> String {
    match lang {
        Lang::English => format!("Now on {branch}"),
        Lang::Chinese => format!("现在在 {branch}"),
    }
}

/// And after one onto a commit or a tag, where the state matters more than the
/// place.
#[must_use]
pub fn checkout_detached_notice(short: &str) -> String {
    checkout_detached_notice_in(current(), short)
}

fn checkout_detached_notice_in(lang: Lang, short: &str) -> String {
    match lang {
        Lang::English => format!("Standing on {short} \u{2014} HEAD is on no branch"),
        Lang::Chinese => format!("站在 {short} 上 \u{2014} HEAD 不在任何分支上"),
    }
}

/// The line over a named prompt's field — **what is being named, and where.**
#[must_use]
pub fn git_prompt_new_branch(subject: &str) -> String {
    git_prompt_new_branch_in(current(), subject)
}

fn git_prompt_new_branch_in(lang: Lang, subject: &str) -> String {
    match lang {
        Lang::English => format!("New branch at {subject}"),
        Lang::Chinese => format!("在 {subject} 处新建分支"),
    }
}

#[must_use]
pub fn git_prompt_new_tag(subject: &str) -> String {
    git_prompt_new_tag_in(current(), subject)
}

fn git_prompt_new_tag_in(lang: Lang, subject: &str) -> String {
    match lang {
        Lang::English => format!("New tag at {subject}"),
        Lang::Chinese => format!("在 {subject} 处新建标签"),
    }
}

#[must_use]
pub fn git_prompt_rename(subject: &str) -> String {
    git_prompt_rename_in(current(), subject)
}

fn git_prompt_rename_in(lang: Lang, subject: &str) -> String {
    match lang {
        Lang::English => format!("Rename {subject}"),
        Lang::Chinese => format!("重命名 {subject}"),
    }
}

/// A file on disk that would not read, named (§5.3) — the file's own name and
/// what is in force instead of it.
///
/// Two functions and not one with the noun passed in: what is standing in for a
/// damaged `keybindings.json` is a *table of chords* and what stands in for a
/// damaged `profiles.json` is a *list of profiles*, and a sentence that called
/// both "the defaults" would be the vaguer of the two everywhere.
#[must_use]
pub fn keybindings_file_unreadable(file: &str) -> String {
    keybindings_file_unreadable_in(current(), file)
}

fn keybindings_file_unreadable_in(lang: Lang, file: &str) -> String {
    match lang {
        Lang::English => format!("{file} could not be read; the default shortcuts are in force"),
        Lang::Chinese => format!("{file} 无法读取；现在生效的是默认快捷键"),
    }
}

#[must_use]
pub fn profiles_file_unreadable(file: &str) -> String {
    profiles_file_unreadable_in(current(), file)
}

fn profiles_file_unreadable_in(lang: Lang, file: &str) -> String {
    match lang {
        Lang::English => {
            format!("{file} could not be read; the profiles this build ships are in force")
        }
        Lang::Chinese => format!("{file} 无法读取；现在生效的是随程序自带的配置文件"),
    }
}

/// `grants.json` refusing to parse (0.5.0 T-05-CARD), at startup or while Folio runs: no grant is
/// used from it and nothing is written over it until it reads again, so every request asks the
/// person, and the sentence says so. The builder's Chinese, rewritten in Chinese pass 6.
#[must_use]
pub fn grants_file_unreadable(file: &str) -> String {
    match current() {
        Lang::English => format!(
            "{file} could not be read; Folio will ask your permission again for each request until it is fixed"
        ),
        Lang::Chinese => format!("{file} 无法读取；修复之前，Folio 会对每个请求重新征求你的许可"),
    }
}

/// And the same file refusing to parse **after** a window has been running on it
/// (§7.1.6c-6d), which is a different sentence because a different thing is in
/// force.
///
/// A third function rather than a parameter on the one above, for that pair's
/// own reason: the two differ in what stands in for the damaged file, and that
/// is the only fact either of them exists to say. At startup the answer is the
/// shipped table; mid-session it is the table the reader has been using all
/// along, which is the answer `reread_schemes` gives for a scheme file that
/// stops parsing under the hands of the person editing it.
#[must_use]
pub fn profiles_file_kept(file: &str) -> String {
    profiles_file_kept_in(current(), file)
}

fn profiles_file_kept_in(lang: Lang, file: &str) -> String {
    match lang {
        Lang::English => {
            format!("{file} could not be read; the profiles already in force were kept")
        }
        Lang::Chinese => format!("{file} 无法读取；保留了正在生效的配置文件"),
    }
}

/// `settings.json` refusing to read at startup — the fourth member of the
/// family above, and the one whose stand-in is the product's own defaults.
#[must_use]
pub fn settings_file_unreadable(file: &str) -> String {
    settings_file_unreadable_in(current(), file)
}

fn settings_file_unreadable_in(lang: Lang, file: &str) -> String {
    match lang {
        Lang::English => format!("{file} could not be read; the default preferences are in force"),
        Lang::Chinese => format!("{file} 无法读取；现在生效的是默认设置"),
    }
}

/// `session.json` refusing to read at startup, where the stand-in is not a set
/// of defaults but an absence: nothing was reopened.
#[must_use]
pub fn session_file_unreadable(file: &str) -> String {
    session_file_unreadable_in(current(), file)
}

fn session_file_unreadable_in(lang: Lang, file: &str) -> String {
    match lang {
        Lang::English => format!("{file} could not be read; no windows or tabs were restored"),
        Lang::Chinese => format!("{file} 无法读取；没有恢复任何窗口或标签页"),
    }
}

/// **And where the bytes went** (review row R4-3) — the clause every one of the
/// sentences above takes when the read path kept a copy of what it refused.
///
/// A wrapper rather than a sixth spelling of each sentence, because the two
/// halves answer two questions that do not vary together: what is in force is a
/// fact about the file, and whether there is a copy is a fact about whether the
/// directory could be written. The copy is named by its file name alone — the
/// reader is looking at a card, and the folder it is in is the folder the file
/// they were told about is in.
#[must_use]
pub fn persisted_file_kept_copy(sentence: &str, kept: &str) -> String {
    persisted_file_kept_copy_in(current(), sentence, kept)
}

fn persisted_file_kept_copy_in(lang: Lang, sentence: &str, kept: &str) -> String {
    match lang {
        Lang::English => format!("{sentence}, and the file as it was is kept as {kept}"),
        Lang::Chinese => format!("{sentence}；原文件已保存为 {kept}"),
    }
}

/// **A saved session larger than this build will open** (review row R4-9).
///
/// Said out loud rather than left to the log, because the evidence is invisible:
/// the reader sees a window with fewer tabs in it than they left, and nothing
/// else distinguishes that from a document that was damaged.
#[must_use]
pub fn session_file_trimmed(file: &str) -> String {
    session_file_trimmed_in(current(), file)
}

fn session_file_trimmed_in(lang: Lang, file: &str) -> String {
    match lang {
        Lang::English => format!(
            "{file} described more windows, tabs and panes than Folio opens at once; the rest were \
             left closed"
        ),
        Lang::Chinese => {
            format!("{file} 中的窗口、标签页和窗格超出 Folio 同时打开的上限；多出的部分未打开")
        }
    }
}

/// **A document that keeps failing to reach the disk** (review rows R4-10 and
/// R4-11).
///
/// The one sentence in this family that is about a *write*, and it is owed for
/// the reason the read ones are: the failure is invisible from the window. What
/// the reader chose is on their screen and working, and the only thing that is
/// wrong is that it will not be there next time.
#[must_use]
pub fn persisted_file_unwritable(file: &str) -> String {
    persisted_file_unwritable_in(current(), file)
}

fn persisted_file_unwritable_in(lang: Lang, file: &str) -> String {
    match lang {
        Lang::English => format!("{file} could not be saved; the change is only in this window"),
        Lang::Chinese => format!("{file} 无法保存；改动仅在当前窗口中生效"),
    }
}

/// **A second Folio over one data directory** (review row R4-5).
///
/// No file name in it, because the fact is not about a file: this whole window
/// writes neither document, and naming one of the two would leave the reader
/// believing the other was still being kept.
#[must_use]
pub fn second_instance_notice() -> String {
    second_instance_notice_in(current())
}

fn second_instance_notice_in(lang: Lang) -> String {
    match lang {
        Lang::English => {
            "Another Folio is already running; preferences and tabs are not saved from this window"
                .to_owned()
        }
        Lang::Chinese => "另一个 Folio 正在运行；这个窗口不保存设置和标签页".to_owned(),
    }
}

/// `pins.json` refusing to parse at startup, when there is nothing in force to
/// keep — so what stands in for it is nothing at all, and the sentence says so.
#[must_use]
pub fn pins_file_unreadable(file: &str) -> String {
    pins_file_unreadable_in(current(), file)
}

fn pins_file_unreadable_in(lang: Lang, file: &str) -> String {
    match lang {
        Lang::English => format!("{file} could not be read; nothing is pinned this session"),
        Lang::Chinese => format!("{file} 无法读取；这次启动没有钉住的条目"),
    }
}

/// And the same file refusing to parse **after** a window has been running on
/// it, which is [`profiles_file_kept`]'s distinction one file over: what stands
/// in for the damaged file is the table the reader has been using all along.
#[must_use]
pub fn pins_file_kept(file: &str) -> String {
    pins_file_kept_in(current(), file)
}

fn pins_file_kept_in(lang: Lang, file: &str) -> String {
    match lang {
        Lang::English => format!("{file} could not be read; the pins already in force were kept"),
        Lang::Chinese => format!("{file} 无法读取；保留了正在生效的钉住条目"),
    }
}

/// `settings.json` refusing to parse **after** a window has been running on
/// it (T-STORE-MERGE-SETTINGS, §3.6 of the 2026-10-11 design note) —
/// [`pins_file_kept`]'s family: what stands in for the damaged file is the
/// settings the reader has been using all along.
#[must_use]
pub fn settings_file_kept(file: &str) -> String {
    settings_file_kept_in(current(), file)
}

fn settings_file_kept_in(lang: Lang, file: &str) -> String {
    Text::SettingsFileKept.in_lang(lang).replace("{file}", file)
}

/// The same for `keybindings.json`: the shortcut table in force stays.
#[must_use]
pub fn keybindings_file_kept(file: &str) -> String {
    keybindings_file_kept_in(current(), file)
}

fn keybindings_file_kept_in(lang: Lang, file: &str) -> String {
    Text::KeybindingsFileKept
        .in_lang(lang)
        .replace("{file}", file)
}

/// **One value of one profile, named the way its card says it** — the row's
/// title and the field's label (T-STORE-MERGE-PROFILES-PINS).
#[must_use]
pub fn merged_profile_value(profile: &str, field: &str) -> String {
    merged_profile_value_in(current(), profile, field)
}

fn merged_profile_value_in(lang: Lang, profile: &str, field: &str) -> String {
    Text::MergedProfileValue
        .in_lang(lang)
        .replace("{profile}", profile)
        .replace("{field}", field)
}

/// **A switcher row the pin would not keep** (§7.7 ⑤, 2026-08-24).
///
/// A pin is a press and a press is owed an answer. §7.7 ③'s 「什么都没发生比一个
/// 确认框更诚实」 is about *going* somewhere — a seat that does not move is a
/// seat the reader can see did not move — and it does not carry over to a
/// control whose whole effect is in a file: a pin that refused in silence is
/// indistinguishable from a pin that is broken, which is precisely how this one
/// was reported.
///
/// Two facts and no opinion: what was not kept, and that this window would not
/// open it now. The target is passed through whole because which string was
/// refused is the only thing that separates a page whose file has been moved
/// from a row somebody edited by hand.
#[must_use]
pub fn switcher_pin_refused(target: &str) -> String {
    switcher_pin_refused_in(current(), target)
}

fn switcher_pin_refused_in(lang: Lang, target: &str) -> String {
    match lang {
        Lang::English => format!("Not pinned: this window would not open {target} now"),
        Lang::Chinese => format!("没有钉住：本窗现在不会打开 {target}"),
    }
}

/// **The engine would not hand its page over** (multiwindow slice F1c, §2.10's
/// `PageKept`).
///
/// The platform's own sentence is passed through rather than summarised, on
/// [`psreadline_remove_failed`]'s reason: it is the only text that tells a
/// controller that had already gone from a parent window Windows would not set,
/// and neither of those is a thing this window can word better than the report
/// it was given.
#[must_use]
pub fn move_refused_page_kept(why: &str) -> String {
    move_refused_page_kept_in(current(), why)
}

fn move_refused_page_kept_in(lang: Lang, why: &str) -> String {
    match lang {
        Lang::English => format!("The page stayed in this window: {why}. The tab did not move."),
        Lang::Chinese => format!("这张页留在了本窗：{why}。tab 没有移动。"),
    }
}

/// **Two facts on one card**, when a refusal arrived after the pane had already
/// become a tab (multiwindow slice F1c).
///
/// The join is the language's own and not a space in both: written English
/// separates sentences with one, and written Chinese does not.
#[must_use]
pub fn move_refusal_notice(said: &str, pane_is_now_a_tab: bool) -> String {
    move_refusal_notice_in(current(), said, pane_is_now_a_tab)
}

fn move_refusal_notice_in(lang: Lang, said: &str, pane_is_now_a_tab: bool) -> String {
    if !pane_is_now_a_tab {
        return said.to_owned();
    }
    let also = Text::MoveRefusedPaneIsNowATab.in_lang(lang);
    match lang {
        Lang::English => format!("{said} {also}"),
        Lang::Chinese => format!("{said}{also}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bt_source::{Index, ItemQuery};

    /// RED (0.4.10 plan row 87, part 87e; R6) — **the running-work line says each shape**: what
    /// runs, by count in digits, a part at zero left out, "it" for one thing and "them" otherwise,
    /// and nothing when nothing runs.
    ///
    /// PLANT 87e-P38: send one agent to the plural entry — "1 agents are working" goes red.
    #[test]
    fn the_running_work_line_says_each_shape() {
        let line = |agents, commands| quit_running_work_in(Lang::English, agents, commands);
        assert_eq!(line(0, 0), None);
        for (agents, commands, said) in [
            (1, 0, "An agent is working; quitting ends it."),
            (3, 0, "3 agents are working; quitting ends them."),
            (0, 1, "A command is running; quitting ends it."),
            (0, 2, "2 commands are running; quitting ends them."),
            (
                1,
                1,
                "An agent is working and a command is running; quitting ends them.",
            ),
            (
                1,
                4,
                "An agent is working and 4 commands are running; quitting ends them.",
            ),
            (
                2,
                1,
                "2 agents are working and a command is running; quitting ends them.",
            ),
            (
                12,
                30,
                "12 agents are working and 30 commands are running; quitting ends them.",
            ),
        ] {
            assert_eq!(
                line(agents, commands).as_deref(),
                Some(said),
                "{agents} agents, {commands} commands"
            );
        }
    }

    /// RED (T-ABOUT-NITS) — **"Last checked" counts in the singular at one,
    /// in every unit**, and Chinese reads the same count either way.
    ///
    /// MUTATION: delete `words`'s `MinutesAgo(1)` arm; one minute falls to the
    /// plural entry, reads `1 minutes ago`, and this goes red (likewise the
    /// hour and day arms).
    #[test]
    fn last_checked_is_singular_at_one_in_every_unit() {
        let minute = 60_000;
        let hour = 60 * minute;
        let day = 24 * hour;
        let now = 1_000 * day;
        let table = [
            (0, "Last checked: Never", "上次检查：从未"),
            (now, "Last checked: just now", "上次检查：刚刚"),
            (
                now - minute,
                "Last checked: 1 minute ago",
                "上次检查：1 分钟前",
            ),
            (
                now - 2 * minute,
                "Last checked: 2 minutes ago",
                "上次检查：2 分钟前",
            ),
            (
                now - 59 * minute,
                "Last checked: 59 minutes ago",
                "上次检查：59 分钟前",
            ),
            (now - hour, "Last checked: 1 hour ago", "上次检查：1 小时前"),
            (
                now - 2 * hour - 1,
                "Last checked: 2 hours ago",
                "上次检查：2 小时前",
            ),
            (now - day, "Last checked: 1 day ago", "上次检查：1 天前"),
            (
                now - 2 * day,
                "Last checked: 2 days ago",
                "上次检查：2 天前",
            ),
        ];
        for (checked, english, chinese) in table {
            assert_eq!(
                version_last_checked_in(Lang::English, checked, now),
                english
            );
            assert_eq!(
                version_last_checked_in(Lang::Chinese, checked, now),
                chinese
            );
        }
    }

    /// RED (T-UPDATE-DAILY) — **an open About page books exactly the next
    /// displayed “Last checked” bucket, with no clock for Never.**
    ///
    /// MUTATION: return `None` for `MinutesAgo`; the motionless page's minute
    /// row has no wake and this test goes red.
    #[test]
    fn last_checked_books_the_next_displayed_bucket_without_polling() {
        let checked = 1_000_000;
        assert_eq!(LastChecked::next_change_in_ms(0, checked), None);
        assert_eq!(
            LastChecked::next_change_in_ms(checked, checked),
            Some(60_000)
        );
        assert_eq!(
            LastChecked::next_change_in_ms(checked, checked + 119_999),
            Some(1)
        );
        assert_eq!(
            LastChecked::next_change_in_ms(checked, checked + 2 * 60_000),
            Some(60_000)
        );
        assert_eq!(
            LastChecked::next_change_in_ms(checked, checked + 2 * 3_600_000 + 1),
            Some(3_600_000 - 1)
        );
        assert_eq!(
            LastChecked::next_change_in_ms(checked, checked + 2 * 86_400_000),
            Some(86_400_000)
        );
    }

    /// RED (T-UPDATE-ON-ABOUT) — the gear explains its dot in both language
    /// columns, and the unlit gear keeps the established one-word tip.
    ///
    /// MUTATION: ignore `version` in `version_settings_tip_in`; both lit cases
    /// lose the offered tag and go red.
    #[test]
    fn the_settings_tip_names_the_lit_version_in_both_languages() {
        for lang in Lang::ALL {
            assert_eq!(
                version_settings_tip_in(lang, None),
                Text::Settings.in_lang(lang)
            );
            let lit = version_settings_tip_in(lang, Some("v10.10.10-preview"));
            assert_eq!(
                lit,
                match lang {
                    Lang::English => "Settings · v10.10.10-preview available",
                    Lang::Chinese => "设置 · 有新版 v10.10.10-preview",
                }
            );
            assert!(lit.contains("v10.10.10-preview"), "{lang:?}: {lit}");
            let lines = crate::tooltip::wrap(&lit, 39.0, |run| run.chars().count() as f32);
            assert!(lines.len() <= 2, "{lang:?}: {lines:?}");
        }
    }

    /// PIN — **an agent installer's refusal carries the installer's own reason,
    /// after a colon.**
    ///
    /// The three `*FailedToast` heads say only that nothing was changed, which
    /// is the shape the copy guide's principle 7 rejects on its own: a reader
    /// told an install did not happen and not told why has been handed a
    /// sentence they can do nothing with. The reason exists — it is what every
    /// `Outcome::Refused` arm in the three installers carries — and this is the
    /// join that puts it on the card.
    ///
    /// MUTATIONS: (1) drop the reason, and the first assertion goes red;
    /// (2) join with a dash again, and the second does — the user's rule for UI
    /// strings has no em-dash in it.
    #[test]
    fn an_installer_that_refuses_says_why() {
        let said = Text::CopilotHooksFailedToast.text();
        let reason = "copilot 1.0.26 or newer is needed for this";
        let card = agent_install_refused(said, reason);
        assert!(
            card.ends_with(reason),
            "the reason reaches the card: {card}"
        );
        assert!(card.starts_with(said), "and it follows the head: {card}");
        assert!(!card.contains('—'), "no em-dash in a UI string: {card}");
        assert_eq!(card, format!("{said}: {reason}"));
    }

    /// PIN — **the three agent tips name the file this machine will write.**
    ///
    /// The sentence is here and the path is a parameter, so a machine that has
    /// set `CLAUDE_CONFIG_DIR`, `CODEX_HOME` or `COPILOT_HOME` is told the file
    /// its own installer is about to copy and write. The default spelling is
    /// what a machine that has set none of them still reads, byte for byte —
    /// the three `*_path_shown_from` tests pin that half.
    #[test]
    fn an_agent_tip_names_the_path_it_is_given() {
        for (built, default) in [
            (
                first_run_tip_claude as fn(&str) -> String,
                "~/.claude/settings.json",
            ),
            (first_run_tip_codex, "~/.codex/hooks.json"),
            (first_run_tip_codex_notify, "~/.codex/config.toml"),
            (first_run_tip_copilot, "~/.copilot/hooks/folio.json"),
        ] {
            assert!(built(default).contains(default));
            let moved = r"D:\scratch\agent-home\settings.json";
            assert!(built(moved).contains(moved));
            assert!(!built(moved).contains(default));
        }
    }

    /// PIN — **a command that has not ended says so, in both languages, in the
    /// words the rail already uses** (DESIGN.md §7.55 ⑨).
    ///
    /// A running row is the one row on the `Commands` list whose other two facts
    /// are both absent by construction: no exit code, and no duration, because
    /// `duration()` needs both ends. Without this the row reads as a command
    /// that ran and left nothing behind, and the reader has no way to tell the
    /// live one from the forgotten one.
    ///
    /// MUTATIONS:
    /// (1) drop the wrap — the first two assertions go red;
    /// (2) invent a second phrase here instead of calling the rail's — the
    ///     `rail_glance_running` comparison goes red, and the product would say
    ///     two different things about one state;
    /// (3) wrap the finished row too — the last assertion goes red.
    #[test]
    fn a_running_command_says_so_before_it_says_anything_else() {
        for lang in [Lang::English, Lang::Chinese] {
            // The word this state is called, taken out of the rail's own phrase
            // rather than written a second time here.
            let word = rail_glance_running_in(lang, "x")
                .strip_suffix(" · x")
                .expect("the rail joins its own word to the body with the house separator")
                .to_owned();

            let live = palette_command_hint_in(lang, true, None, None, "build");
            assert_eq!(
                live,
                rail_glance_running_in(lang, "build"),
                "the palette and the rail say one thing about one state"
            );
            assert!(
                live.starts_with(&word) && live.ends_with("build"),
                "and it is said before the pane, not after it: {live}"
            );

            // A finished row keeps the three facts it always had, in their old
            // order, and says nothing about running.
            let spent = std::time::Duration::from_millis(120);
            let done = palette_command_hint_in(lang, false, Some(1), Some(spent), "build");
            assert!(
                !done.contains(&word),
                "a command that ended is not running: {done}"
            );
            assert!(
                done.ends_with("build") && done.contains("120ms"),
                "and it still reports what it always did: {done}"
            );
        }
    }

    /// PIN — `System` resolves against the Windows UI language, and every
    /// spelling of Chinese is Chinese.
    ///
    /// The four tags are the four shapes Windows actually hands back:
    /// `GetUserPreferredUILanguages` gives `zh-Hans-CN` on a modern Simplified
    /// install and `zh-TW` on a Traditional one, the LANGID floor gives a bare
    /// `zh`, and everything else is some flavour of not-Chinese.
    #[test]
    fn system_follows_the_windows_ui_language_and_every_zh_is_chinese() {
        for tag in ["zh-CN", "zh-Hans-CN", "zh-TW", "zh-Hant-HK", "zh", "ZH-cn"] {
            assert_eq!(
                resolve(LanguageMode::System, tag),
                Lang::Chinese,
                "{tag} is a Chinese Windows"
            );
        }
        for tag in ["en-US", "en-GB", "ja-JP", "ko-KR", "de-DE", ""] {
            assert_eq!(
                resolve(LanguageMode::System, tag),
                Lang::English,
                "{tag} gets the source language"
            );
        }
    }

    /// PIN — an explicit choice does not consult Windows at all.
    ///
    /// The failure this guards is the plausible one: a `resolve` written as "look
    /// at the OS, then override" reads the OS on every path and would put a
    /// Chinese Windows into Chinese even for a user who had said `English` out
    /// loud.
    #[test]
    fn a_named_language_ignores_the_machine_it_is_running_on() {
        for tag in ["zh-CN", "en-US", "ja-JP"] {
            assert_eq!(resolve(LanguageMode::English, tag), Lang::English);
            assert_eq!(resolve(LanguageMode::Chinese, tag), Lang::Chinese);
        }
    }

    /// PIN — the enum declaration generates [`Text::ALL`], and every generated
    /// entry reads in both languages. A new variant therefore joins the language
    /// checks without a second list to maintain.
    #[test]
    fn every_entry_of_the_table_is_listed_once_and_reads_in_both_languages() {
        let mut seen: Vec<Text> = Vec::new();
        for entry in Text::ALL {
            assert!(!seen.contains(&entry), "{entry:?} is listed twice");
            seen.push(entry);
            for lang in [Lang::English, Lang::Chinese] {
                let text = entry.in_lang(lang);
                assert!(
                    !text.trim().is_empty(),
                    "{entry:?} has nothing to say in {lang:?}"
                );
            }
        }
    }

    #[test]
    fn shell_integration_followup_settings_copy_budget() {
        let description = Text::DescShellIntegration.in_lang(Lang::English);
        let lines = crate::tooltip::wrap(description, 39.0, |run| run.chars().count() as f32);
        assert!(lines.len() <= 2, "{lines:?}");
        assert_eq!(
            Text::RowShellIntegration.in_lang(Lang::English),
            "Shell integration"
        );
        assert!(description.contains("new PowerShell sessions"));
    }

    #[test]
    fn paste_refusal_copy_fits_two_lines_and_tracks_its_pending_columns() {
        use crate::toast;
        let entries = [
            Text::PastePathEncoding,
            Text::PastePathControl,
            Text::PastePathPowerShellQuote,
            Text::PastePathDoubleQuote,
            Text::PastePathCmdPercent,
            Text::PastePathCmdExpansion,
            Text::PastePathNushell,
            Text::PasteClipboardPromise,
            Text::PasteClipboardRead,
            Text::PasteClipboardBusy,
            Text::PasteClipboardPicture,
            Text::PasteClipboardPictureUnread,
            Text::PasteClipboardPromiseTooLarge,
            Text::PasteProfileOverride,
        ];
        let width = toast::TOAST_WINDOW_WIDTH_LOGICAL_PX
            - 2.0
                * (toast::TOAST_BORDER_LOGICAL_PX
                    + toast::TOAST_PADDING_X_LOGICAL_PX
                    + toast::TOAST_MARK_GAP_LOGICAL_PX)
            - toast::TOAST_MARK_LOGICAL_PX
            - toast::TOAST_CLOSE_LOGICAL_PX;
        for entry in entries {
            assert!(Text::ALL.contains(&entry));
            for platform in Text::PLATFORM_COLUMNS {
                assert_eq!(
                    Text::CHINESE_PENDING.contains(&(entry, platform)),
                    entry.on(Lang::English, platform) == entry.on(Lang::Chinese, platform)
                );
                // The deterministic half-em/CJK-em copy measure used by the settings budget.
                // This budgets the reason, not the unbounded native filename displayed beside it.
                for lang in [Lang::English, Lang::Chinese] {
                    let lines = crate::tooltip::wrap(entry.on(lang, platform), width, |run| {
                        run.chars()
                            .map(|c| if c.is_ascii() { 0.5 } else { 1.0 })
                            .sum::<f32>()
                            * toast::TOAST_BODY_FONT_LOGICAL_PX
                    });
                    assert!(lines.len() <= 2, "{entry:?}/{lang:?}: {lines:?}");
                }
            }
        }
    }

    /// RED (0.4.4 ticket 06; §7.1.6b′, user rulings 2026-08-19, 2026-08-20 and
    /// 2026-09-22) — **the `Cards` row names the chord the shortcut table holds,
    /// on this platform and after any rebind, and no door this build withdrew.**
    ///
    /// The mode shipped with five doors and is down to two. Withdrawn on 08-19:
    /// a double-click on a pane header (it reads as "make this pane bigger",
    /// which is the opposite of what the mode does) and that pane's `⌄` menu (a
    /// list whose every other line acts on the pane under it is no place for a
    /// verb about the window). Withdrawn on 08-20: the column's own `Exit`
    /// button, the heading row it stood on, and the `Esc` rung —
    /// 「它是设置里的一个设置，怎么这么容易就退出」. What is left is the chord
    /// and this row itself — and this sentence is the one place in the product
    /// that *tells* a reader where the doors are, so it is the one place a
    /// withdrawn door can go on being promised after the code that answered it
    /// is gone.
    ///
    /// The old pin asserted `contains("Ctrl+Shift+Z")`, which pinned the defect
    /// in place: the macOS table holds `Shift+Cmd+E` for `focus-mode`, and a
    /// reader who records another chord owns a table that holds neither. The
    /// chord is therefore read from the real table — `Shortcuts::defaults_for`
    /// in each dialect, then `Shortcuts::set` with a chord its own verdict calls
    /// free — through the real `accelerator`, into the real composer.
    ///
    /// MUTATION: spell `Ctrl+Shift+Z` into `DescFocusMode`, or make
    /// `focus_mode_row_in` ignore its chord — the macOS dialect and the rebind
    /// both go red.
    #[test]
    fn the_focus_mode_row_names_the_tables_chord_and_no_gesture_this_build_withdrew() {
        use crate::shortcuts::{Action, ChordVerdict, Shortcuts, parse_chord};
        for (platform, rebind) in [
            (HostPlatform::Windows, "Ctrl+Shift+F9"),
            (HostPlatform::MacOs, "Cmd+Shift+F9"),
        ] {
            let mut table = Shortcuts::defaults_for(platform);
            let shipped = table
                .accelerator(Action::ToggleFocusMode)
                .expect("focus-mode ships bound in every dialect");
            let chord = parse_chord(rebind).expect("the rebind is a chord");
            assert!(
                matches!(table.verdict_for("focus-mode", &chord), ChordVerdict::Free),
                "{platform:?}: the rebind is one the recorder would accept"
            );
            table.set("focus-mode", Some(chord));
            let rebound = table
                .accelerator(Action::ToggleFocusMode)
                .expect("the rebind holds a chord");
            assert_ne!(shipped, rebound);
            for lang in Lang::ALL {
                let sentence = focus_mode_row_in(lang, Some(&shipped));
                assert!(
                    sentence.contains(&shipped),
                    "{platform:?} {lang:?}: the row names the table's chord {shipped:?}: \
                     {sentence:?}"
                );
                assert_eq!(
                    chords_spelled_in(&sentence),
                    std::slice::from_ref(&shipped),
                    "{platform:?} {lang:?}: the table's chord is the only one the row names"
                );
                let after = focus_mode_row_in(lang, Some(&rebound));
                assert!(
                    after.contains(&rebound) && !after.contains(&shipped),
                    "{platform:?} {lang:?}: after a rebind the row names {rebound:?} and \
                     not {shipped:?}: {after:?}"
                );
                for sentence in [sentence, after] {
                    for withdrawn in [
                        "double-click",
                        "双击",
                        "⌄",
                        "pane's header",
                        "窗格标题栏",
                        "Exit",
                        "退出钮",
                        "Esc",
                    ] {
                        assert!(
                            !sentence.contains(withdrawn),
                            "{lang:?}: the sentence still promises `{withdrawn}`, a door \
                             this build does not have"
                        );
                    }
                }
            }
        }
        // The Mac row, in the table's own caps spelling (acceptance A1).
        assert!(
            focus_mode_row_in(
                Lang::English,
                Shortcuts::defaults_for(HostPlatform::MacOs)
                    .accelerator(Action::ToggleFocusMode)
                    .as_deref(),
            )
            .contains("Shift+Cmd+E")
        );
    }

    /// RED (0.4.4 ticket 06) — **a row whose chord the reader gave back to the
    /// shell names no chord at all.**
    ///
    /// The composer's third answer. Naming a key the table no longer holds is
    /// the defect the ticket fixes in a different costume, and naming "no key"
    /// would be the row reporting an absence nobody asked about — so the
    /// sentence stops after what the column is.
    ///
    /// MUTATION: make the `None` arm of `focus_mode_row_in` append a chord.
    #[test]
    fn an_unbound_focus_mode_row_names_no_chord() {
        use crate::shortcuts::{Action, Shortcuts};
        let mut table = Shortcuts::defaults_for(HostPlatform::Windows);
        table.set("focus-mode", None);
        let chord = table.accelerator(Action::ToggleFocusMode);
        assert_eq!(chord, None);
        for lang in Lang::ALL {
            assert_eq!(
                focus_mode_row_in(lang, chord.as_deref()),
                Text::DescFocusMode.in_lang(lang)
            );
        }
    }

    /// Every chord-shaped run in `text`: one or more modifier words, each
    /// followed by `+`, then something a shortcut row could hold as its key — a
    /// single character, an arrow, or a named key. `Ctrl+click`, `Shift+wheel`,
    /// `Alt+arrow`, `Ctrl+letter` and `Ctrl+Alt is …` are gestures and classes,
    /// not chords, and are not returned.
    ///
    /// Both dialects' modifier words, and Apple's symbols, so a sentence cannot
    /// get past the gate by spelling a Mac chord the Mac way.
    fn chords_spelled_in(text: &str) -> Vec<String> {
        const MODIFIERS: [&str; 13] = [
            "Ctrl", "Control", "Alt", "Option", "Shift", "Cmd", "Command", "Win", "Super", "⌘",
            "⌃", "⌥", "⇧",
        ];
        const NAMED: [&str; 26] = [
            "Esc",
            "Escape",
            "Enter",
            "Return",
            "Tab",
            "Space",
            "Backspace",
            "Delete",
            "Del",
            "Insert",
            "Home",
            "End",
            "PageUp",
            "PageDown",
            "F1",
            "F2",
            "F3",
            "F4",
            "F5",
            "F6",
            "F7",
            "F8",
            "F9",
            "F10",
            "F11",
            "F12",
        ];
        let mut found = Vec::new();
        let mut from = 0;
        while from < text.len() {
            let rest = &text[from..];
            let at_a_word_start = text[..from]
                .chars()
                .next_back()
                .is_none_or(|c| !c.is_alphanumeric());
            let mut cursor = 0;
            if at_a_word_start {
                'modifiers: loop {
                    for word in MODIFIERS {
                        let tail = &rest[cursor..];
                        if tail.starts_with(word) && tail[word.len()..].starts_with('+') {
                            cursor += word.len() + 1;
                            continue 'modifiers;
                        }
                    }
                    break;
                }
            }
            if cursor == 0 {
                from += rest.chars().next().map_or(1, char::len_utf8);
                continue;
            }
            let tail = &rest[cursor..];
            let run: String = tail
                .chars()
                .take_while(char::is_ascii_alphanumeric)
                .collect();
            let key = if run.is_empty() {
                tail.chars()
                    .next()
                    .filter(|c| c.is_ascii_punctuation() || ['←', '↑', '→', '↓'].contains(c))
                    .map(String::from)
            } else if run.len() == 1 || NAMED.contains(&run.as_str()) {
                Some(run)
            } else {
                None
            };
            match key {
                Some(key) => {
                    found.push(format!("{}{key}", &rest[..cursor]));
                    from += cursor + key.len();
                }
                None => from += cursor,
            }
        }
        found
    }

    /// **The chords no table row produces, spelled on purpose** — each by the
    /// entry that spells it, with the reason on the line. The gate below
    /// refuses an entry here that *is* a table chord (the ticket's blocking
    /// criterion B2).
    ///
    /// The first-run card's `Esc` / `Ctrl+W` / `Alt+F4` are not here because no
    /// `Text` spells them: they are named in that module's comments only.
    const HAND_SPELLED_KEYS: &[(Text, &str)] = &[
        // The search capsule's tip: `Shift+Enter` is the field's own key while
        // it holds the focus, answered by the field and not by a row of the
        // shortcut table — there is no row to read it from.
        (Text::SearchTipPrevious, "Shift+Enter"),
    ];

    /// RED (0.4.4 ticket 06; owner ruling 2026-09-22 §4, "the T2 gate") — **no
    /// shipped string spells a chord the shortcut table does not produce.**
    ///
    /// `DescFocusMode` spelled `Ctrl+Shift+Z` in both languages with no platform
    /// column, which was true on Windows until somebody rebound the row and was
    /// never true on a Mac. That class of defect is a sentence and a table
    /// disagreeing, and the only way to keep them from disagreeing is for the
    /// sentence not to hold the chord at all. So every `Text` × `Lang` ×
    /// `HostPlatform` is scanned for chord-shaped runs, and each one must be
    /// the caps spelling of a **surfaced** row of that platform's shipped table
    /// — or be on [`HAND_SPELLED_KEYS`], which may not hold a table chord.
    ///
    /// A chord a string needs to name is composed from the table at the draw
    /// (`focus_mode_row_in`), not spelled into this table.
    ///
    /// MUTATION: put `Ctrl+Shift+Z` back into `DescFocusMode` — this names
    /// `(DescFocusMode, MacOs)`.
    #[test]
    fn no_shipped_string_spells_a_chord_the_table_does_not_produce() {
        use crate::shortcuts::{Shortcuts, chord_caps_on};
        let table_chords = |platform: HostPlatform| -> Vec<String> {
            Shortcuts::defaults_for(platform)
                .rows()
                .iter()
                .filter(|row| row.surfaced)
                .filter_map(|row| row.chord.as_ref())
                .map(|chord| chord_caps_on(chord, platform).join("+"))
                .collect()
        };
        let platforms = [
            HostPlatform::Windows,
            HostPlatform::MacOs,
            HostPlatform::OtherUnix,
        ];
        for (entry, chord) in HAND_SPELLED_KEYS {
            for platform in platforms {
                assert!(
                    !table_chords(platform).iter().any(|held| held == chord),
                    "{entry:?}: {chord:?} is a table chord on {platform:?} and must be read \
                     from the table, not allowed by hand"
                );
            }
        }
        let mut offenders: Vec<(Text, HostPlatform, Lang, String)> = Vec::new();
        let mut scanned = 0_usize;
        for platform in platforms {
            let produced = table_chords(platform);
            for entry in Text::ALL {
                for lang in Lang::ALL {
                    for chord in chords_spelled_in(entry.on(lang, platform)) {
                        scanned += 1;
                        let allowed = HAND_SPELLED_KEYS
                            .iter()
                            .any(|(held, spelled)| *held == entry && *spelled == chord);
                        if !allowed && !produced.contains(&chord) {
                            offenders.push((entry, platform, lang, chord));
                        }
                    }
                }
            }
        }
        assert!(
            offenders.is_empty(),
            "these strings spell a chord no surfaced row of that platform's table \
             produces — compose it from the table instead: {offenders:#?}"
        );
        assert!(
            scanned > 0,
            "the scan found the allowlisted chord, so it can see one"
        );
    }

    /// The scanner the gate stands on, read against the shapes it has to tell
    /// apart — so a gate that found nothing is not a scanner that could not.
    #[test]
    fn the_chord_scanner_finds_chords_and_passes_gestures() {
        assert_eq!(
            chords_spelled_in("Ctrl+Shift+Z does the same. Ctrl+Shift+Z 同样可切换。"),
            ["Ctrl+Shift+Z", "Ctrl+Shift+Z"]
        );
        assert_eq!(chords_spelled_in("Previous (Shift+Enter)"), ["Shift+Enter"]);
        assert_eq!(chords_spelled_in("Press Shift+Cmd+E."), ["Shift+Cmd+E"]);
        assert_eq!(chords_spelled_in("Ctrl+, opens it"), ["Ctrl+,"]);
        assert_eq!(chords_spelled_in("Ctrl+Shift+↑ jumps"), ["Ctrl+Shift+↑"]);
        // A Chinese sentence need not leave a space after the key.
        assert_eq!(chords_spelled_in("按 Ctrl+Shift+Z同样"), ["Ctrl+Shift+Z"]);
        for gesture in [
            "Ctrl+click opens",
            "⌘+点击用默认程序打开",
            "Shift+wheel",
            "Alt+滚轮可滚动",
            "Ctrl+Alt is reserved",
            "Ctrl+letter belongs",
            "Ctrl+字母属于 shell",
            "readline 把 Alt+方向键读作",
        ] {
            assert!(chords_spelled_in(gesture).is_empty(), "{gesture:?}");
        }
    }

    /// PIN (user ruling 2026-08-25) — **the mode is called `Cards` everywhere a
    /// reader can read it, and `Focus mode` nowhere.**
    ///
    /// The rename is of the *name*, not of the machine: `LayoutMode::Focus`,
    /// `solve_focused` and the `focus-mode` binding id are identifiers and stay
    /// exactly as they are — an identifier is a thing this table has no opinion
    /// about. What the ruling moved is the word on the `Appearance` row, and
    /// therefore the word on the shortcut card as well, because that card titles
    /// its row out of this table.
    ///
    /// The height row moves with it. `Focus card height` was named after the
    /// mode; a row still calling itself that, sitting directly under a row that
    /// now says `Cards`, would be this dialog holding two names for one feature
    /// — which is the exact failure §7.1.6b′ names when it forbids inventing a
    /// second vocabulary for one object.
    ///
    /// Red gate: leave either row's old words in place and this goes red in
    /// whichever language kept them.
    #[test]
    fn the_card_column_is_called_cards_on_every_surface_that_names_it() {
        assert_eq!(Text::RowFocusMode.in_lang(Lang::English), "Cards");
        assert_eq!(Text::RowFocusMode.in_lang(Lang::Chinese), "卡片");
        assert_eq!(
            Text::RowFocusCardHeight.in_lang(Lang::English),
            "Card height"
        );
        assert_eq!(Text::RowFocusCardHeight.in_lang(Lang::Chinese), "卡片高度");
        for entry in Text::ALL {
            for lang in [Lang::English, Lang::Chinese] {
                let text = entry.in_lang(lang);
                for withdrawn in ["Focus mode", "聚焦模式", "Focus card", "聚焦卡片"] {
                    assert!(
                        !text.contains(withdrawn),
                        "{entry:?} in {lang:?} still calls the mode `{withdrawn}`"
                    );
                }
            }
        }
    }

    /// PIN — **the front door's table has two columns too**, and the same three
    /// properties hold on it as on `Text`.
    ///
    /// Written as one test over one list rather than folded into the three
    /// above, because `CliText` is a different shape: its lines carry values, so
    /// they are `String`s built per call and cannot go in an array of
    /// `&'static str`. What is being pinned is identical — a variant with one
    /// column filled in, a variant whose "translation" is the English, and a
    /// Chinese column with no Chinese in it.
    ///
    /// The exhaustive `match` is the mechanism that makes the list complete: a
    /// variant added without a line in `SAMPLES` fails to compile here.
    #[test]
    fn every_line_of_the_front_door_reads_in_both_languages() {
        for sample in CliText::SAMPLES {
            // Exhaustive on purpose — see this test's own note.
            match sample {
                CliText::Usage { .. }
                | CliText::MissingValue(_)
                | CliText::UnknownFlag(_)
                | CliText::RepeatedFlag(_)
                | CliText::ExtraPath(_)
                | CliText::UnpairedFlag { .. }
                | CliText::NoSuchFolder(_)
                | CliText::NoSuchProfile(_)
                | CliText::NoSuchPath(_)
                | CliText::UnreachableFolder { .. }
                | CliText::PlaceAlreadyNamed(_)
                | CliText::Crashed { .. } => {}
            }
            let english = sample.in_lang(Lang::English);
            let chinese = sample.in_lang(Lang::Chinese);
            assert!(
                !english.trim().is_empty() && !chinese.trim().is_empty(),
                "{sample:?} has nothing to say in one of them"
            );
            assert_ne!(
                english, chinese,
                "{sample:?} was never translated — it says {english:?} in both columns"
            );
            assert!(
                chinese
                    .chars()
                    .any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c)),
                "{sample:?} reads {chinese:?}, which has no Chinese in it"
            );
            for word in english.split(|c: char| !c.is_ascii_alphabetic()) {
                assert!(
                    !["we", "our", "ours", "us", "ourselves"]
                        .contains(&word.to_ascii_lowercase().as_str()),
                    "{sample:?} says {word:?}: {english:?}"
                );
            }
        }
    }

    /// PIN — the usage block is a block: one line per thing it can be told, each
    /// line indented under the summary, in both languages.
    ///
    /// A `\n` lost from the middle of that literal produces a paragraph that
    /// still contains every word and is unreadable in a console, which nothing
    /// else here would catch.
    #[test]
    fn the_usage_block_keeps_its_shape_in_both_languages() {
        for lang in Lang::ALL {
            let usage = CliText::Usage {
                profile_ids: "pwsh, winps",
            }
            .in_lang(lang);
            let lines: Vec<&str> = usage.lines().collect();
            // The summary, one blank line, and ten supported command forms.
            assert_eq!(lines.len(), 12, "{lang:?}: {usage}");
            assert!(lines[0].starts_with("folio [--cwd "), "{lang:?}");
            assert!(lines[1].is_empty(), "{lang:?}");
            for line in &lines[2..] {
                assert!(line.starts_with("  "), "{lang:?}: {line:?} is not indented");
            }
            assert!(usage.contains("pwsh, winps"), "{lang:?}");
        }
    }

    /// PIN — the two columns are actually two, **on both platforms**.
    ///
    /// A `pick(lang, "Saved", "Saved")` compiles, passes the test above and
    /// leaves an English word standing in a Chinese dialog. The exceptions are
    /// listed by hand and each one has a reason: a technical token, a quantity,
    /// or a Windows product name that is the same word in both.
    ///
    /// **Both platform columns since §13.32 ②.** A [`pick_platform`] entry has
    /// four strings, and before this walked the platform axis the Mac half of
    /// every one of them was unchecked — which is the state the eleven entries
    /// this ruling added would have shipped in.
    #[test]
    fn no_entry_ships_the_english_word_as_its_own_translation() {
        for entry in Text::ALL {
            if Text::UNTRANSLATED.contains(&entry) {
                continue;
            }
            for platform in Text::PLATFORM_COLUMNS {
                if Text::CHINESE_PENDING.contains(&(entry, platform)) {
                    continue;
                }
                let english = entry.on(Lang::English, platform);
                let chinese = entry.on(Lang::Chinese, platform);
                assert_ne!(
                    english, chinese,
                    "{entry:?} was never translated on {platform:?} — it says \
                     {english:?} in both columns"
                );
            }
        }
    }

    /// RED GATE (T-MAC-CMDCLICK, §13.45 ②) — **the hovered link's two clauses
    /// name the key the press actually reads, on each platform.**
    ///
    /// §13.32 ② put these clauses on `Ctrl` for both machines and gave the
    /// reason: a clause that said `⌘` would have been this window describing a
    /// press it did not answer. The press moved, so the clause does — and the
    /// reason is the same one, which is why this pin is written as the two
    /// halves of it rather than as two string comparisons.
    ///
    /// MUTATION: leave either macOS column on `Ctrl+click` and this goes red.
    #[test]
    fn the_hovered_links_clauses_name_the_platforms_own_modifier() {
        for entry in [
            Text::HyperlinkControlOpensExternally,
            Text::HyperlinkControlReveals,
        ] {
            let windows = entry.on(Lang::English, HostPlatform::Windows);
            assert!(
                windows.contains("Ctrl+click") && !windows.contains('⌘'),
                "{entry:?} on Windows spends Control, which is what the press \
                 reads there: {windows:?}"
            );
            // **The verb is each column's own since the Chinese was written**
            // (2026-09-13). Both columns were the English sentence while the
            // Chinese was owed, so one spelling covered them; the Chinese says
            // 点击 now, and the half of the clause this pin is about is the
            // keycap in front of it.
            for (lang, press) in [(Lang::English, "⌘+click"), (Lang::Chinese, "⌘+点击")] {
                let mac = entry.on(lang, HostPlatform::MacOs);
                assert!(
                    mac.contains(press),
                    "{entry:?} on macOS must name the key `pointer_chord_held` \
                     answers there: {mac:?}"
                );
                assert!(
                    !mac.contains("Ctrl"),
                    "{entry:?} on macOS still promises Control, which that desk \
                     spends on the secondary click: {mac:?}"
                );
            }
        }
        // And the program each clause names is still the platform's own.
        assert!(
            Text::HyperlinkControlReveals
                .on(Lang::English, HostPlatform::Windows)
                .contains("Explorer")
        );
        assert!(
            Text::HyperlinkControlReveals
                .on(Lang::English, HostPlatform::MacOs)
                .contains("Finder")
        );
    }

    /// PIN (§13.45 ②) — **no shipped string promises `Ctrl`+click or
    /// `Ctrl`+wheel on a Mac.**
    ///
    /// The sweep the two asserts above cannot make: a third clause written
    /// later, in a settings description or a tip, with the Windows spelling
    /// copied into its macOS column.
    #[test]
    fn no_macos_column_promises_a_control_pointer_gesture() {
        for entry in Text::ALL {
            for lang in [Lang::English, Lang::Chinese] {
                let mac = entry.on(lang, HostPlatform::MacOs);
                for gesture in ["Ctrl+click", "Ctrl+点击", "Ctrl+wheel", "Ctrl+滚轮"] {
                    assert!(
                        !mac.contains(gesture),
                        "{entry:?} promises {gesture:?} on a Mac, where the pointer \
                         spends ⌘ and Control is the secondary click: {mac:?}"
                    );
                }
            }
        }
    }

    /// PIN — every Chinese entry actually contains Chinese, on both platforms.
    ///
    /// The failure this catches is the half-translation: a sentence whose
    /// technical tokens were kept and whose words were forgotten still differs
    /// from its English, so the test above would pass it.
    ///
    /// An entry on [`Text::PUNCTUATION_ONLY`] has no word to carry; its Chinese
    /// column, placeholders taken out, is CJK or full-width punctuation
    /// (U+3000–303F, U+FF00–FFEF) and nothing else. MUTATIONS: give
    /// `ListSeparator` its English `", "` in the Chinese column, or add
    /// `QuitSave` (全部保存) to that list, and the punctuation assertion names it.
    #[test]
    fn every_chinese_entry_carries_at_least_one_han_character() {
        for entry in Text::ALL {
            if Text::UNTRANSLATED.contains(&entry) {
                continue;
            }
            for platform in Text::PLATFORM_COLUMNS {
                if Text::CHINESE_PENDING.contains(&(entry, platform)) {
                    continue;
                }
                let chinese = entry.on(Lang::Chinese, platform);
                if Text::PUNCTUATION_ONLY.contains(&entry) {
                    let mut rest = String::new();
                    let mut in_placeholder = false;
                    for c in chinese.chars() {
                        match c {
                            '{' => in_placeholder = true,
                            '}' => in_placeholder = false,
                            _ if !in_placeholder => rest.push(c),
                            _ => {}
                        }
                    }
                    assert!(
                        !rest.is_empty()
                            && rest.chars().all(|c| {
                                ('\u{3000}'..='\u{303f}').contains(&c)
                                    || ('\u{ff00}'..='\u{ffef}').contains(&c)
                            }),
                        "{entry:?} reads {chinese:?} on {platform:?}: outside its \
                         placeholders it should be full-width punctuation alone"
                    );
                    continue;
                }
                assert!(
                    chinese
                        .chars()
                        .any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c)),
                    "{entry:?} reads {chinese:?} on {platform:?}, which has no Chinese in it"
                );
            }
        }
    }

    /// PIN — **the platform table has exactly two columns, and `OtherUnix`
    /// reads the second one** (§13.32 ②).
    ///
    /// Everything else in this module walks [`Text::PLATFORM_COLUMNS`], which is two
    /// values where [`HostPlatform`] has three. That is only sound while the
    /// third answers what the second does, and this is what says so — add a
    /// `HostPlatform::OtherUnix => …` arm to any [`pick_platform`] call and the
    /// rest of the file stops covering it, silently, unless this is here.
    #[test]
    fn the_platform_table_has_exactly_two_columns() {
        for entry in Text::ALL {
            for lang in Lang::ALL {
                assert_eq!(
                    entry.on(lang, HostPlatform::OtherUnix),
                    entry.on(lang, HostPlatform::MacOs),
                    "{entry:?} in {lang:?} has a third reading on a Unix that is not a Mac"
                );
            }
        }
    }

    /// RED — **no string a Mac reader can meet names a Windows program, file
    /// or surface** (owner report and ruling 2026-09-12, §13.32 ②).
    ///
    /// The owner opened the built Mac and read `Explorer context menu`,
    /// `PSReadLine 补丁` and a sentence about the taskbar and `folio.exe`. Two
    /// different repairs came out of that — rows that are not offered at all
    /// ([`crate::settings::visible_rows_for`]) and words that differ by platform
    /// — and this is the half that can be walked: every entry in the table, in
    /// both languages, read on the Mac column, against the vocabulary of the
    /// other machine. `PowerShell` is deliberately not such vocabulary: pwsh
    /// and Folio's PowerShell integration are supported on every platform.
    ///
    /// **The exemption list is the other half of the claim.** An entry on it is
    /// one no Mac ever draws, because the surface it belongs to does not exist
    /// there: Explorer's own menu, the registration toasts behind a row that is
    /// not on the page, the PSReadLine repair, the `$PROFILE` offer whose probe
    /// answers `None` off Windows, the first-run rows that card never lists. Its
    /// Windows wording is therefore byte for byte what it was, which is this
    /// ruling's other half. A string that leaves one of those surfaces and lands
    /// somewhere a Mac reader can see it has to come off this list, and taking
    /// it off is what makes this test ask about it.
    ///
    /// MUTATION: put `Explorer` back into any of the ten entries §13.32 ② moved
    /// that still have a Mac column — §13.32 ⑥ took the eleventh's back, and
    /// that entry is on the exemption list instead — or take one name off the
    /// exemption list, and this names it.
    #[test]
    fn no_string_a_mac_reader_meets_names_a_windows_program() {
        const WINDOWS_WORDS: [&str; 13] = [
            // Where a Windows program keeps its icon (0.4.10 plan row 87, part 87d, R15): a Mac
            // has a menu bar and a Dock, and neither is called this.
            "notification area",
            "通知区域",
            // A folder only one machine has (0.4.4 ticket 07: the dark scheme
            // row sent a Mac reader to `%APPDATA%\Folio\schemes`).
            "APPDATA",
            "Explorer",
            "资源管理器",
            "taskbar",
            "任务栏",
            "folio.exe",
            "folio-here",
            ".msix",
            "PSReadLine",
            "Windows",
            // The web engine one machine has to be given and the other is born
            // with (M4-3). The one card that names it is a card no Mac can
            // raise, and it is on the exemption list above saying so.
            "WebView2",
        ];
        let mut wrong: Vec<String> = Vec::new();
        for entry in Text::ALL {
            if Text::WINDOWS_ONLY_SURFACES.contains(&entry)
                || Text::UNINSTALL_REPORT_MARKS.contains(&entry)
            {
                continue;
            }
            for lang in Lang::ALL {
                let said = entry.on(lang, HostPlatform::MacOs);
                for word in WINDOWS_WORDS {
                    if said.contains(word) {
                        wrong.push(format!("{entry:?} ({lang:?}) says {word:?}: {said:?}"));
                    }
                }
            }
        }
        assert!(
            wrong.is_empty(),
            "these strings reach a Mac reader and name the other machine: {wrong:#?}"
        );
    }

    /// PIN (user report 2026-08-18) — **a refused background picture names the
    /// file and says what was asked of it, in both languages, and never
    /// mentions an inline image.**
    ///
    /// The reported card read `Preview failed: inline image exceeds its decode
    /// limit`. Three things were wrong with it and only one was the limit: it
    /// named no file, it explained the failure through a mechanism the reader of
    /// the Appearance page has never met, and the Chinese window said the same
    /// English clause. All three are asserted here.
    ///
    /// Red gate: pass `error.to_string()` through a one-line formatter again and
    /// the Chinese half goes red, because there is nothing left to translate.
    #[test]
    fn a_refused_background_picture_names_the_file_in_both_languages() {
        use bt_term::BackgroundImageError as Refusal;
        const FILE: &str = "DSCF1264.JPG";
        for error in [
            Refusal::InvalidPath,
            Refusal::Io("access is denied".to_owned()),
            Refusal::HeldElsewhere("being used by another process".to_owned()),
            Refusal::TooLarge {
                bytes: 200 * 1024 * 1024,
                limit: bt_term::MAX_BACKGROUND_IMAGE_BYTES,
            },
            Refusal::UnsupportedFormat,
            Refusal::Decode("truncated stream".to_owned()),
            Refusal::InvalidDimensions,
        ] {
            let english = refusal_in_lang(Lang::English, FILE, &error);
            let chinese = refusal_in_lang(Lang::Chinese, FILE, &error);
            for (lang, said) in [(Lang::English, &english), (Lang::Chinese, &chinese)] {
                assert!(
                    said.starts_with(FILE),
                    "{error:?} in {lang:?} does not name the file: {said}"
                );
                assert!(
                    !said.contains("inline"),
                    "{error:?} in {lang:?} still speaks of inline images: {said}"
                );
            }
            assert_ne!(english, chinese, "{error:?} was never translated");
            assert!(
                chinese
                    .chars()
                    .any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c)),
                "{error:?} reads {chinese:?}, which has no Chinese in it"
            );
        }
        assert!(
            refusal_in_lang(
                Lang::English,
                FILE,
                &Refusal::TooLarge {
                    bytes: 200 * 1024 * 1024,
                    limit: bt_term::MAX_BACKGROUND_IMAGE_BYTES,
                }
            )
            .contains("64 MB"),
            "and the limit it names is the background's own, not the inline one"
        );
    }

    /// PIN (user ruling, 2026-08-17) — **no string in this window speaks in the
    /// first person.**
    ///
    /// The window is not a party to the conversation. "The output is not ours to
    /// keep" was the one line that forgot it: a product explaining itself, in the
    /// first person, about something it had already said it was not doing. What
    /// a reader needs from that sentence — the folders come back, the sessions
    /// are new — was over before the clause began.
    ///
    /// Mechanically this can only catch the pronouns, so it catches the
    /// pronouns. The other half of the ruling — no aside after a dash that
    /// justifies or moralises, no "is not X's to Y" — is a reading, and the
    /// readings are recorded next to the strings they were applied to. What is
    /// *not* forbidden is the second person: "your other tabs" and "follow your
    /// system setting" are addressed to the reader, which is the register this
    /// product has always used.
    #[test]
    fn no_string_in_the_window_speaks_in_the_first_person() {
        const FORBIDDEN_ENGLISH: [&str; 5] = ["we", "our", "ours", "us", "ourselves"];
        for entry in Text::ALL {
            let english = entry.in_lang(Lang::English);
            for word in english.split(|c: char| !c.is_ascii_alphabetic()) {
                assert!(
                    !FORBIDDEN_ENGLISH.contains(&word.to_ascii_lowercase().as_str()),
                    "{entry:?} says {word:?} — the window is not a party to the \
                     conversation: {english:?}"
                );
            }
            let chinese = entry.in_lang(Lang::Chinese);
            for pronoun in ["我们", "咱们", "本程序", "本软件"] {
                assert!(
                    !chinese.contains(pronoun),
                    "{entry:?} says {pronoun} — {chinese:?}"
                );
            }
        }
    }

    /// PIN (user ruling 2026-08-26) — **no line on screen is written in the
    /// vocabulary this window only uses about itself.**
    ///
    /// The ruling that opened this pass was one sentence: *the settings copy is
    /// a comment, not something written for a reader*. The mechanical half of
    /// that — the half a test can hold — is the words. `chrome`, `seat`, `the
    /// grid`, `the face`, `the ground` are five nouns this codebase uses
    /// precisely and a reader has never met; `mock-up`, `slice`, `ruling`,
    /// `schema` and `§` are the process leaking onto the glass. The other half —
    /// whether the sentence says what pressing the control does — is a reading,
    /// and the readings live in `docs/plans/ui-style/copy-guide.md` beside the
    /// checklist they came from.
    ///
    /// Single words are matched on word boundaries and phrases as substrings,
    /// which is why `the ground` is on the list and `ground` is not:
    /// `Background image` is a row title and must stay one.
    ///
    /// **What is deliberately not forbidden** is the reader's own vocabulary:
    /// `Search engine`, `WebView2 Runtime`, `hook`/`hooks`, `profile`, `pane`
    /// and `tab` are words a person reads on the screen of some other product
    /// every day, and a table that banned them would be renaming things for the
    /// sake of the rename.
    ///
    /// Red gate: put `terminal and chrome alike` back on `DescLightScheme`, or
    /// `在格子上` back on `DescFocusCardHeight`, and this goes red naming the
    /// entry and the word.
    #[test]
    fn no_settings_sentence_uses_the_words_this_window_only_says_to_itself() {
        // Matched whole, after the sentence is split on everything that is not a
        // letter — `seats` is listed because a plural is a different word to a
        // split like that, and `grid` is not because the phrase is what is
        // forbidden.
        const FORBIDDEN_ENGLISH_WORDS: [&str; 11] = [
            "chrome", "seat", "seats", "slice", "ruling", "schema", "vendor", "pipeline", "buffer",
            "widget", "mockup",
        ];
        // Matched as substrings, case-insensitively.
        const FORBIDDEN_ENGLISH_PHRASES: [&str; 9] = [
            "the grid",
            "the face",
            "the ground",
            "mock-up",
            "red gate",
            "this build",
            "the product",
            "todo",
            "fixme",
        ];
        const FORBIDDEN_CHINESE: [&str; 15] = [
            "裁决",
            "红线",
            "本产品",
            "座位",
            "格子",
            "字面",
            "小样",
            "钉子",
            "切片",
            "内核",
            "管线",
            "缓冲区",
            "控件",
            "chrome",
            "§",
        ];
        for entry in Text::ALL {
            let english = entry.in_lang(Lang::English);
            let lower = english.to_ascii_lowercase();
            for word in lower.split(|c: char| !c.is_ascii_alphabetic()) {
                assert!(
                    !FORBIDDEN_ENGLISH_WORDS.contains(&word),
                    "{entry:?} says {word:?}, which is a word this window only \
                     uses about itself: {english:?}"
                );
            }
            for phrase in FORBIDDEN_ENGLISH_PHRASES {
                assert!(
                    !lower.contains(phrase),
                    "{entry:?} says {phrase:?}, which belongs in the source and \
                     not on the screen: {english:?}"
                );
            }
            // `§` is a section sign wherever it appears, in either column.
            assert!(
                !english.contains('§'),
                "{entry:?} quotes a section of the design document: {english:?}"
            );
            let chinese = entry.in_lang(Lang::Chinese);
            for needle in FORBIDDEN_CHINESE {
                assert!(
                    !chinese.contains(needle),
                    "{entry:?} says {needle} — {chinese:?}"
                );
            }
        }
    }

    /// PIN (user ruling 2026-08-29) — **the window only says things the reader
    /// can see.**
    ///
    /// The gate above holds a line about *style* — words this codebase uses
    /// about its own insides. This one holds a line about **what a sentence is
    /// allowed to refer to**, and it is a stricter line: a name may be perfectly
    /// ordinary English or Chinese and still name an object that exists only in
    /// this repository. 「按通知规则提醒」 was the sentence that produced the
    /// ruling — every word of it is plain Chinese, and the "rule" it points at
    /// is the three-tier reach ladder of §7.1.5o, which no reader has ever been
    /// shown. So is 「第一档」, so is `episode`, so is `image worker`.
    ///
    /// **What a sentence may refer to** is: something on the screen (a tab, a
    /// mark, the taskbar button, a desktop notification), a settings row by the
    /// name printed on it, a path or a key in the reader's own files, or a
    /// product's name. Where a row needs to say what another row does, it names
    /// that row, and if the behaviour is short it simply states it.
    ///
    /// Matching: latin words on word boundaries in **both** columns, because a
    /// Chinese sentence quoting `lane` has leaked the same word; Chinese terms
    /// as substrings. The three single characters get a rule of their own —
    /// they count only when they stand alone between non-Han neighbours, since
    /// 「档」 is inside 「档位」, 「片」 inside 「卡片」 and 「片刻」, and 「座」 inside
    /// 「插座」: a bare-substring search for a one-character word in Chinese
    /// forbids every compound that contains it. **And that rule has a limit
    /// worth stating**: it cannot reach 「本片」 or 「这一片」 either, because a
    /// Han character stands in front of the 「片」 there exactly as it does in
    /// 「卡片」. So the compounds this repository actually writes are named in
    /// the substring list, and the one-character rule is what catches the rest.
    ///
    /// Red gate: put `「按通知规则提醒」` back into `DescClaudeHooks`, or
    /// `image worker` back into `PreviewFailedImageWorker`, and this goes red
    /// naming the entry and the word.
    #[test]
    fn no_interface_string_speaks_the_repositorys_private_words() {
        // The names of things only this repository has. Matched whole, after a
        // string is split on everything that is not a letter.
        const PRIVATE_LATIN: [&str; 19] = [
            "tier", "tiers", "ledger", "ledgers", "seat", "seats", "episode", "episodes", "lane",
            "lanes", "reach", "delivery", "gate", "gates", "probe", "probes", "worker", "workers",
            "slice",
        ];
        // Matched as substrings, in either column. The last six are the
        // compounds the one-character rule below **cannot** reach: 「本片」 and
        // 「这一片」 both put a Han character in front of 「片」, exactly as
        // 「卡片」 does, so the way to forbid the two this repository writes
        // without forbidding the word a reader knows is to name them.
        const PRIVATE_CHINESE: [&str; 14] = [
            "账本",
            "座位",
            "触达",
            "投递",
            "闸门",
            "红线",
            "切片",
            "探针",
            "通知规则",
            "第一档",
            "第二档",
            "第三档",
            "本片",
            "这一片",
        ];
        // Whole words of one character. See the note above on why these cannot
        // be searched for as substrings, and the note on `PRIVATE_CHINESE` for
        // what that costs: a one-character word standing inside a compound is
        // indistinguishable from the compound, so this half catches only the
        // case where the character stands alone, and the compounds this
        // repository actually writes are listed above by name.
        const PRIVATE_CHINESE_ALONE: [char; 3] = ['档', '座', '片'];
        let is_han = |c: char| ('\u{4e00}'..='\u{9fff}').contains(&c);
        for entry in Text::ALL {
            for (column, sentence) in [
                ("English", entry.in_lang(Lang::English)),
                ("Chinese", entry.in_lang(Lang::Chinese)),
            ] {
                let lower = sentence.to_ascii_lowercase();
                for word in lower.split(|c: char| !c.is_ascii_alphabetic()) {
                    assert!(
                        !PRIVATE_LATIN.contains(&word),
                        "{entry:?} ({column}) says {word:?}, which names something \
                         only this repository has: {sentence:?}"
                    );
                }
                for needle in PRIVATE_CHINESE {
                    assert!(
                        !sentence.contains(needle),
                        "{entry:?} ({column}) says {needle}, which names something \
                         only this repository has: {sentence:?}"
                    );
                }
                let characters: Vec<char> = sentence.chars().collect();
                for (index, character) in characters.iter().enumerate() {
                    if !PRIVATE_CHINESE_ALONE.contains(character) {
                        continue;
                    }
                    let before = index.checked_sub(1).map(|i| characters[i]);
                    let after = characters.get(index + 1).copied();
                    let joined = before.is_some_and(is_han) || after.is_some_and(is_han);
                    assert!(
                        joined,
                        "{entry:?} ({column}) says {character} on its own, which is \
                         a word only this repository uses: {sentence:?}"
                    );
                }
            }
        }
    }

    /// PIN (user ruling 2026-08-26) — **the Chinese column is punctuated the
    /// Chinese way.**
    ///
    /// Half of this table was typed with ASCII commas and the other half with
    /// `，`, which is visible on screen: a half-width comma after a Han
    /// character sets tight against it and then leaves a hole, so one sentence
    /// on a page reads looser than the sentence above it for no reason a reader
    /// can name.
    ///
    /// **The rule is written as "after a Han character" rather than "anywhere",**
    /// and that is what makes it safe: the ASCII punctuation this table
    /// legitimately carries is always inside a Latin token — `https://`,
    /// `folio.ps1`, `Enter keeps it · Esc cancels` — where what stands to the
    /// left of it is a letter and not a Han character.
    ///
    /// Red gate: type `每个窗格保留这么多行,最旧的先走` and this goes red naming
    /// the entry.
    #[test]
    fn chinese_sentences_are_punctuated_the_chinese_way() {
        for entry in Text::ALL {
            let chinese = entry.in_lang(Lang::Chinese);
            let mut previous: Option<char> = None;
            for character in chinese.chars() {
                if matches!(character, ',' | ';' | ':' | '!' | '?')
                    && previous.is_some_and(|before| ('\u{4e00}'..='\u{9fff}').contains(&before))
                {
                    panic!(
                        "{entry:?} punctuates {character:?} the half-width way after a \
                         Han character: {chinese:?}"
                    );
                }
                previous = Some(character);
            }
        }
    }

    /// PIN (§B of the string inventory) — **the five profile titles are not in
    /// this file.**
    ///
    /// They are compared byte for byte against the OSC 2 title the shell reports.
    /// Translating one would not break a test anywhere near it: tab names would
    /// simply start showing the program's name instead of the profile's, on the
    /// machines where the shell speaks up, months later. So the guard is here, at
    /// the door translations come in through, and it reads the source file
    /// itself.
    /// **The cut does not land where that sentence says, and this gate is
    /// therefore reading almost nothing** — found by T-MAC-FIT while moving a
    /// test-only constant around this file, and left for its own ticket
    /// (§13.32 ⑤). The split is on the first `#[cfg(test)]`, which is
    /// `Lang::ALL`'s, inside the first `impl` of the file, so the scanned half
    /// is the module header and none of the table. Widening it to the real half
    /// is a two-line change and it goes **red** on two strings that are
    /// arguably fine: `ProfilesIntegrationCmd` says `"Command Prompt"` as the
    /// name of an *integration* rather than as a profile title, and a `CliText`
    /// fixture spells `"WSL"` as a sample value. Whether the needles or those
    /// two strings are the wrong ones is a ruling about this gate's own
    /// subject, which a port ticket is not entitled to take — so what changed
    /// here is that this comment now says what the code does. P16 preserves that
    /// narrow judgment by naming the `Lang` item directly; it removes the brittle
    /// file cut without silently widening the policy.
    ///
    /// MUTATION: put any title literal in `Lang`'s declaration and this goes red.
    #[test]
    fn no_profile_title_has_been_pulled_into_the_language_table() {
        let source = Index::of_package("bt-app")
            .body_of(&ItemQuery::type_item("Lang"))
            .unwrap_or_else(|failure| panic!("{failure}"));
        for title in [
            "PowerShell 7",
            "Windows PowerShell 5.1",
            "Git Bash",
            "Command Prompt",
        ] {
            assert!(
                !source.contains(&format!("\"{title}\"")),
                "{title:?} is compared against the shell's own OSC 2 title and \
                 must never become a translatable string"
            );
        }
        // `WSL` on its own is a substring of English prose, so it is pinned as
        // the literal a table entry would be written as.
        assert!(!source.contains("\"WSL\""));
    }

    /// PIN — the short form of the blocked suffix is a substring of the long one.
    ///
    /// The narrow pane shows the short one; a translation that used different
    /// words for the two would make a link's state read differently depending on
    /// how wide the pane happened to be.
    #[test]
    fn the_blocked_word_is_the_same_word_with_and_without_its_separator() {
        for lang in [Lang::English, Lang::Chinese] {
            for (long, short) in [
                (Text::HyperlinkBlockedSuffix, Text::HyperlinkBlocked),
                (Text::HyperlinkInvalidSuffix, Text::HyperlinkInvalid),
                (Text::HyperlinkNoProgramSuffix, Text::HyperlinkNoProgram),
                (Text::HandoffCouldNotRunSuffix, Text::HandoffCouldNotRun),
                (Text::HandoffsStoppedSuffix, Text::HandoffsStopped),
                (Text::HandoffsTooManySuffix, Text::HandoffsTooMany),
                (Text::HandoffNotFoundSuffix, Text::HandoffNotFound),
                (Text::HandoffAccessDeniedSuffix, Text::HandoffAccessDenied),
                (Text::HandoffNotOpenedSuffix, Text::HandoffNotOpened),
            ] {
                let long = long.in_lang(lang);
                let short = short.in_lang(lang);
                assert!(
                    long.ends_with(short),
                    "{lang:?}: {long:?} must end with {short:?}"
                );
            }
        }
    }

    /// PIN — `System` is one word shared by Theme and Language.
    ///
    /// Not two entries that happen to agree: the inventory (T046) asks for the
    /// reuse by name, because "跟随系统" in one row and "系统" in the next would
    /// read as two different promises.
    #[test]
    fn the_theme_and_the_language_rows_say_system_with_one_string() {
        assert_eq!(Text::OptionSystem.in_lang(Lang::Chinese), "系统");
        assert_eq!(Text::OptionSystem.in_lang(Lang::English), "System");
    }

    /// PIN — before anyone has said otherwise, the window speaks the language it
    /// was written in.
    #[test]
    fn the_table_answers_english_until_a_language_is_installed() {
        // This test process may or may not have had `install` called by another
        // test; either way the invariant is that `current` is one of the two and
        // `text()` agrees with it.
        assert_eq!(Text::Settings.text(), Text::Settings.in_lang(current()));
        assert_eq!(LanguageMode::default(), LanguageMode::System);
        assert_eq!(Lang::default(), Lang::English);
    }

    // ── the hot switch (§7.1.6c-3c) ────────────────────────────────────────
    //
    // These build their own [`Current`] rather than moving the process's, and
    // that is a decision and not a shortcut. `cargo test` runs this crate's
    // cases in parallel in one process; a case that put the window into Chinese
    // for even a microsecond would race every other case in `seats.rs` that
    // asserts a pane head reads `"Terminal"`. The global is three lines of
    // delegation over this type, and this is the type with the contract in it.

    /// PIN — **a switch changes the answer and advances the revision, and a
    /// re-press of what is already in force does neither.**
    ///
    /// The second half is the one worth a test. `LayoutKey.lang_rev` is what a
    /// re-layout of every typeset band in the window hangs off, so a revision
    /// that ticked on every press would make pressing the ticked item cost a
    /// full re-typeset — which nothing on screen would show, and a profiler
    /// would find months later.
    #[test]
    fn installing_a_language_moves_the_answer_and_the_revision_together() {
        let current = Current::new();
        assert_eq!(current.get(), Lang::English);
        assert_eq!(current.revision(), 0);

        assert!(current.set(Lang::Chinese));
        assert_eq!(current.get(), Lang::Chinese);
        assert_eq!(current.revision(), 1);

        assert!(
            !current.set(Lang::Chinese),
            "the language already in force did not change"
        );
        assert_eq!(current.revision(), 1, "and so nothing was invalidated");

        assert!(current.set(Lang::English));
        assert_eq!(current.get(), Lang::English);
        assert_eq!(
            current.revision(),
            2,
            "switching back is a switch — the caches measured in Chinese are \
             just as stale as the ones measured in English were"
        );
    }

    /// PIN — **every thread this app runs reads the language that is in force**,
    /// including one that was already running when it moved.
    ///
    /// Not a hypothetical: `crate::psreadline`'s probe answers off its own
    /// thread and its row description is built from this table, and the settings
    /// dialog is the surface that both moves the language and draws that row. A
    /// language behind a `thread_local` — or behind a `OnceLock` each thread
    /// initialised for itself — would give that row the language of whichever
    /// thread happened to build it.
    #[test]
    fn a_language_installed_on_one_thread_is_read_on_every_other() {
        use std::sync::Arc;
        use std::sync::atomic::AtomicBool;

        let current = Arc::new(Current::new());
        let switched = Arc::new(AtomicBool::new(false));
        let reader = {
            let current = Arc::clone(&current);
            let switched = Arc::clone(&switched);
            std::thread::spawn(move || {
                while !switched.load(Ordering::Acquire) {
                    std::hint::spin_loop();
                }
                (current.get(), current.revision())
            })
        };
        assert!(current.set(Lang::Chinese));
        switched.store(true, Ordering::Release);
        let (lang, revision) = reader.join().expect("the reading thread");
        assert_eq!(lang, Lang::Chinese);
        assert_eq!(revision, 1);
    }

    /// PIN — the process-wide functions are that type and nothing else.
    ///
    /// Read-only, so it can stand beside a suite that reads this table on other
    /// threads. What it pins is that [`current`] answers off the same word
    /// [`lang_revision`] counts, rather than the two having drifted onto
    /// separate statics that could disagree.
    #[test]
    fn the_processs_language_and_its_revision_are_one_pair() {
        assert_eq!(current(), CURRENT.get());
        assert_eq!(lang_revision(), CURRENT.revision());
    }

    /// PIN — a discriminant survives the round trip through the atomic word.
    #[test]
    fn every_language_is_its_own_slot() {
        for lang in Lang::ALL {
            assert_eq!(Lang::from_index(lang as u8), lang);
        }
        let indices: Vec<usize> = Lang::ALL.iter().map(|lang| lang.index()).collect();
        assert_eq!(indices, (0..Lang::COUNT).collect::<Vec<_>>());
    }

    /// PIN (§7.1.6c-3c) — **no string in this window asks to be relaunched, and
    /// the Language row does not describe a moment.**
    ///
    /// Written against the source rather than against one entry, because the
    /// failure it guards is a re-addition somewhere else in the table: the card
    /// that used to stand here was reasonable while the switch needed a restart,
    /// and the next person to want one will write it as a new variant rather
    /// than by reviving the old name.
    ///
    /// MUTATION: put "restart" back into either `DescLanguage` value and this
    /// goes red.
    #[test]
    fn no_string_in_this_table_asks_for_a_relaunch() {
        for lang in Lang::ALL {
            let description = Text::DescLanguage.in_lang(lang);
            for needle in ["Restart", "restart", "重启", "下次启动"] {
                assert!(
                    !description.contains(needle),
                    "{needle:?} is still in the Language row — the language now switches \
                     where the reader is standing"
                );
            }
            assert!(
                description.contains("中文"),
                "{lang:?}: the row names what is on offer — {description:?}"
            );
        }
        assert_eq!(
            Text::DescLanguage.in_lang(Lang::English),
            "English, 中文, or follow your system setting"
        );
        assert_eq!(
            Text::DescLanguage.in_lang(Lang::Chinese),
            "English、中文，或跟随系统设置"
        );
    }

    /// **THE WORD `pin` BELONGS TO THE TWO VERBS THAT MEAN MEMBERSHIP, AND THE
    /// PREVIEW PANE'S CONTROL IS NOT ONE OF THEM** (§7.7 ⑧, Claude 定
    /// 2026-08-23).
    ///
    /// The naming ticket W1 filed and left open (`docs/plans/web-preview/plan.md`
    /// §5) was that one word and one glyph carried two meanings two hundred
    /// pixels apart: a tab's pin keeps that tab across a launch, a switcher
    /// row's keeps that place in a list, and the preview head's held a *pane*
    /// against reuse. The first two are one idea said twice; the third is a
    /// different idea, and it is a lock now.
    ///
    /// Red gate, both directions, because a rename can fail either way:
    /// ① the lock's two tips carry no `pin`/`钉` — put the word back and this
    ///    goes red, which is the collision itself;
    /// ② the two real pins still say `Pin` and `PINNED` — a rename that swept
    ///    them along would have taken the word away from the verbs it is right
    ///    for, and left the window with no word for membership at all.
    /// ③ neither tip names a *file* or a *page*: a preview seat holds either,
    ///    and a tip that named one would be wrong on half the seats.
    /// The tips are also asserted to name what follows from the press, because
    /// "Lock" alone would be a control explaining its own noun.
    #[test]
    fn the_preview_panes_control_says_lock_and_leaves_pin_to_the_two_it_belongs_to() {
        for entry in [Text::PreviewLock, Text::PreviewUnlock] {
            for lang in Lang::ALL {
                let said = entry.in_lang(lang);
                for needle in ["pin", "Pin", "钉"] {
                    assert!(
                        !said.contains(needle),
                        "{entry:?} in {lang:?} still says {needle:?} — {said:?}"
                    );
                }
                for needle in ["file", "page", "文件", "网页"] {
                    assert!(
                        !said.contains(needle),
                        "{entry:?} in {lang:?} names {needle:?}, and a preview \
                         seat holds either kind — {said:?}"
                    );
                }
                assert!(
                    said.contains("preview") || said.contains("预览"),
                    "{entry:?} in {lang:?} says what follows from the press \
                     rather than naming itself — {said:?}"
                );
            }
        }
        assert!(Text::PreviewLock.in_lang(Lang::English).starts_with("Lock"));
        assert!(
            Text::PreviewUnlock
                .in_lang(Lang::English)
                .starts_with("Unlock")
        );
        // ② The word is not gone from the window; it went home.
        assert_eq!(Text::Pin.in_lang(Lang::English), "Pin");
        assert!(Text::Unpin.in_lang(Lang::English).starts_with("Unpin"));
        assert_eq!(Text::PinnedSection.in_lang(Lang::English), "PINNED");
    }

    /// PIN — **the tail's value-carrying sentences read in both languages too.**
    ///
    /// The three properties the table's own gates hold are held here by hand,
    /// because these are functions rather than arms and no `ALL` can list them:
    /// both columns say something, the two columns differ, and the Chinese one
    /// has Chinese in it. Each line calls the private `…_in`, so nothing here
    /// touches the process's own language and the case can run beside every
    /// other test in this file.
    ///
    /// A sentence added to that family without a line here is not caught by a
    /// compiler — this list is not exhaustive the way `Text::ALL` is made to be
    /// — but a sentence added *with* one is caught the moment its second column
    /// is forgotten, which is the failure this file has actually shipped.
    #[test]
    fn every_sentence_the_tail_composes_reads_in_both_languages() {
        // The one entry whose Chinese carries no Chinese, and the reason:
        // `3 of 17` becomes `3/17`, a fraction rather than a sentence, because
        // the count is drawn at the right-hand end of a 180-pixel search field
        // and `第 3 个，共 17 个` would take the whole of it.
        let numeric = ["graph_search_position"];
        let said = |lang: Lang| {
            vec![
                (
                    "shortcut_already_used",
                    shortcut_already_used_in(lang, "Close pane"),
                ),
                (
                    "shortcut_take_it_from",
                    shortcut_take_it_from_in(lang, "Close pane"),
                ),
                (
                    "git_more_changed_files",
                    git_more_changed_files_in(lang, 12),
                ),
                ("key_hint_more", key_hint_more_in(lang, 4)),
                ("peek_page_count", peek_page_count_in(lang, 1)),
                ("peek_page_count_many", peek_page_count_in(lang, 3)),
                (
                    "git_renamed_from",
                    git_renamed_from_in(lang, "b.rs", "a.rs"),
                ),
                (
                    "git_status_staged",
                    git_status_staged_in(lang, Text::GitStatusModified.in_lang(lang)),
                ),
                (
                    "git_status_since",
                    git_status_since_in(
                        lang,
                        &git_status_staged_in(lang, Text::GitStatusAdded.in_lang(lang)),
                        Text::GitStatusSinceDeleted.in_lang(lang),
                    ),
                ),
                (
                    "git_branch_remote_tip",
                    git_branch_remote_tip_in(lang, "origin/main"),
                ),
                (
                    "git_branch_current_tip",
                    git_branch_current_tip_in(lang, "main"),
                ),
                (
                    "git_branch_checkout_tip",
                    git_branch_checkout_tip_in(lang, "side"),
                ),
                ("git_unborn_masthead", git_unborn_masthead_in(lang, "main")),
                ("git_pill_ahead", git_pill_ahead_in(lang, 1)),
                ("git_pill_ahead_many", git_pill_ahead_in(lang, 4)),
                ("git_pill_behind", git_pill_behind_in(lang, 1)),
                ("git_pill_behind_many", git_pill_behind_in(lang, 4)),
                (
                    "graph_compare",
                    graph_compare_in(lang, "abc1234", "def5678"),
                ),
                (
                    "graph_search_position",
                    graph_search_position_in(lang, 3, 17),
                ),
                ("graph_filter_branches", graph_filter_branches_in(lang, 1)),
                (
                    "graph_filter_branches_many",
                    graph_filter_branches_in(lang, 3),
                ),
                ("graph_file_stat", graph_file_stat_in(lang, 1, 9)),
                ("graph_uncommitted_tip", graph_uncommitted_tip_in(lang, 2)),
                ("graph_copied", graph_copied_in(lang, "36d3949")),
                ("graph_seek_gave_up", graph_seek_gave_up_in(lang, "fffffff")),
                ("rail_glance_count", rail_glance_count_in(lang, 4, 2)),
                (
                    "rail_glance_count_commands",
                    rail_glance_count_in(lang, 0, 2),
                ),
                ("rail_glance_count_lines", rail_glance_count_in(lang, 4, 0)),
                (
                    "rail_glance_latest",
                    rail_glance_latest_in(lang, "4 lines", "cargo test"),
                ),
                (
                    "rail_glance_running",
                    rail_glance_running_in(lang, "cargo test"),
                ),
                ("rail_exit_code", rail_exit_code_in(lang, 130)),
                (
                    "gate_unsaved_message",
                    gate_unsaved_message_in(lang, "a.txt, b.md"),
                ),
                ("quit_not_saved", quit_not_saved_in(lang, "b.md")),
                ("window_row", window_row_in(lang, 2, 3)),
                ("window_row_one", window_row_in(lang, 2, 1)),
                (
                    "gate_git_discard_message",
                    gate_git_discard_message_in(lang, "a.txt"),
                ),
                (
                    "gate_git_delete_message",
                    gate_git_delete_message_in(lang, "a.txt"),
                ),
                (
                    "gate_delete_branch_message",
                    gate_delete_branch_message_in(lang, "side"),
                ),
                (
                    "gate_delete_tag_message",
                    gate_delete_tag_message_in(lang, "v1"),
                ),
                (
                    "gate_clear_scrollback_message",
                    gate_clear_scrollback_message_in(lang, "2,048 lines"),
                ),
                (
                    "gate_detach_message",
                    gate_detach_message_in(lang, "36d3949"),
                ),
                (
                    "gate_dirty_checkout_message",
                    gate_dirty_checkout_message_in(lang, "main", false),
                ),
                (
                    "gate_dirty_checkout_message_detach",
                    gate_dirty_checkout_message_in(lang, "v1", true),
                ),
                ("checkout_notice", checkout_notice_in(lang, "main")),
                (
                    "checkout_detached_notice",
                    checkout_detached_notice_in(lang, "36d3949"),
                ),
                (
                    "git_prompt_new_branch",
                    git_prompt_new_branch_in(lang, "36d3949"),
                ),
                ("git_prompt_new_tag", git_prompt_new_tag_in(lang, "36d3949")),
                ("git_prompt_rename", git_prompt_rename_in(lang, "side")),
                (
                    "keybindings_file_unreadable",
                    keybindings_file_unreadable_in(lang, "keybindings.json"),
                ),
                (
                    "profiles_file_unreadable",
                    profiles_file_unreadable_in(lang, "profiles.json"),
                ),
                (
                    "profile_not_installed",
                    profile_not_installed_in(lang, "Git Bash"),
                ),
                (
                    "agent_not_found_on_windows",
                    agent_not_found_on_windows_in(lang, "Codex"),
                ),
                (
                    "profiles_file_kept",
                    profiles_file_kept_in(lang, "profiles.json"),
                ),
                (
                    "pins_file_unreadable",
                    pins_file_unreadable_in(lang, "pins.json"),
                ),
                ("pins_file_kept", pins_file_kept_in(lang, "pins.json")),
                (
                    "settings_file_unreadable",
                    settings_file_unreadable_in(lang, "settings.json"),
                ),
                (
                    "session_file_unreadable",
                    session_file_unreadable_in(lang, "session.json"),
                ),
                (
                    "persisted_file_kept_copy",
                    persisted_file_kept_copy_in(
                        lang,
                        &settings_file_unreadable_in(lang, "settings.json"),
                        "settings.json.rejected-20260908-010203",
                    ),
                ),
                (
                    "session_file_trimmed",
                    session_file_trimmed_in(lang, "session.json"),
                ),
                (
                    "persisted_file_unwritable",
                    persisted_file_unwritable_in(lang, "session.json"),
                ),
                ("second_instance_notice", second_instance_notice_in(lang)),
                (
                    "switcher_pin_refused",
                    switcher_pin_refused_in(lang, "file:///D:/site/report.html"),
                ),
            ]
        };
        let english = said(Lang::English);
        let chinese = said(Lang::Chinese);
        assert_eq!(english.len(), chinese.len());
        for ((name, english), (_, chinese)) in english.into_iter().zip(chinese) {
            assert!(!english.trim().is_empty(), "{name} says nothing in English");
            assert!(!chinese.trim().is_empty(), "{name} says nothing in Chinese");
            assert_ne!(
                english, chinese,
                "{name} was never translated — it says {english:?} in both columns"
            );
            for word in english.split(|c: char| !c.is_ascii_alphabetic()) {
                assert!(
                    !["we", "our", "ours", "us", "ourselves"]
                        .contains(&word.to_ascii_lowercase().as_str()),
                    "{name} says {word:?}: {english:?}"
                );
            }
            if numeric.contains(&name) {
                continue;
            }
            assert!(
                chinese
                    .chars()
                    .any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c)),
                "{name} reads {chinese:?}, which has no Chinese in it"
            );
        }
    }

    /// PIN — **every row of the shortcut table has a name in both languages.**
    ///
    /// The page's own gate, and it is not the table's: `Text::ALL` proves that
    /// every *entry* reads in both columns, and this proves that every *row*
    /// points at one. A row added to `BINDINGS` with a title borrowed from the
    /// wrong family — the failure this catches — reads perfectly well in both
    /// languages and is still the wrong name.
    #[test]
    fn every_shortcut_row_is_named_in_both_languages() {
        let mut seen: Vec<&'static str> = Vec::new();
        for binding in crate::shortcuts::BINDINGS {
            for lang in Lang::ALL {
                let title = binding.title.in_lang(lang);
                assert!(!title.trim().is_empty(), "{} has no name", binding.id);
            }
            let english = binding.title.in_lang(Lang::English);
            assert!(
                !seen.contains(&english),
                "{} shares the name {english:?} with an earlier row",
                binding.id
            );
            seen.push(english);
        }
    }

    /// RED (M4-3) — **the card over a refused local file keeps its promise on
    /// both engines and drops the reason only one of them can give.**
    ///
    /// [`Text::WebFailGuardsSay`] is the one string in this table that states a
    /// guarantee about the web preview: a local file is not opened on an engine
    /// that could not be given this window's rules. The guarantee is the same on
    /// both machines and both columns say it. What the Windows column adds is a
    /// *version* — the fact a reader of that machine can act on, because an
    /// Evergreen runtime too old to carry an event is a runtime that can be
    /// updated. A Mac's engine is the system's and has no version to be behind,
    /// so the Mac column says what happened and stops.
    ///
    /// **Asked of [`Text::on`] and not of [`Text::text`]**, because the point is
    /// the column this machine does *not* show: a Windows runner has to be able
    /// to read what a Mac reader is told, or the sentence is written once and
    /// never looked at again.
    ///
    /// MUTATION: ① give the Mac column the Windows sentence and the first pair
    /// of assertions collapses; ② let either column drop the second half and the
    /// promise assertion goes red; ③ name a runtime version in the Mac column and
    /// the last one does.
    #[test]
    fn the_web_engine_card_states_one_promise_and_names_one_engine() {
        let windows = Text::WebFailGuardsSay.on(Lang::English, HostPlatform::Windows);
        let mac = Text::WebFailGuardsSay.on(Lang::English, HostPlatform::MacOs);
        assert_ne!(
            windows, mac,
            "a platform entry whose two columns are the same string is a `pick`"
        );
        for column in [windows, mac] {
            assert!(
                column.contains("rules for a page") && column.contains("was not opened"),
                "the promise is the half that does not move: {column}"
            );
        }
        assert!(
            windows.starts_with("This version of"),
            "the Windows column names the thing a reader of that machine can update"
        );
        assert!(
            !mac.contains("version"),
            "a Mac's engine is the system's; there is no version to be behind: {mac}"
        );
        // `OtherUnix` has no third engine and no third vocabulary, which is the
        // same choice `pick_platform` documents for every other entry.
        assert_eq!(
            Text::WebFailGuardsSay.on(Lang::English, HostPlatform::OtherUnix),
            mac
        );
        // Both platform columns now carry their own Chinese.
        let chinese_mac = Text::WebFailGuardsSay.on(Lang::Chinese, HostPlatform::MacOs);
        assert_ne!(
            chinese_mac, mac,
            "the Mac column's Chinese was filled and is no longer the English placeholder"
        );
        assert!(
            !chinese_mac.contains("版本"),
            "a Mac's engine has no version to be behind, in either language: {chinese_mac}"
        );
        assert_ne!(
            Text::WebFailGuardsSay.on(Lang::Chinese, HostPlatform::Windows),
            windows,
            "the Windows column's Chinese was written long ago and stays written"
        );
    }

    /// RED (AUDIT-hardcode SEAT-1) — **the crowded strip's tail line is this
    /// table's, in both languages, with the verb agreeing with the count.**
    ///
    /// It was an English sentence with an English plural rule written in
    /// `seats.rs`, so the Chinese window drew English.
    ///
    /// MUTATION: drop the one-seat template from `seat_overflow_notice_in` —
    /// "1 more do not fit" goes red.
    #[test]
    fn the_strips_overflow_line_is_the_tables_and_agrees_with_its_count() {
        assert_eq!(
            seat_overflow_notice_in(Lang::English, 1),
            "1 more does not fit"
        );
        assert_eq!(
            seat_overflow_notice_in(Lang::English, 3),
            "3 more do not fit"
        );
        for lang in Lang::ALL {
            assert_eq!(
                seat_overflow_notice_in(lang, 1),
                Text::SeatOverflowOne.in_lang(lang).replace("{count}", "1")
            );
            assert_eq!(
                seat_overflow_notice_in(lang, 12),
                Text::SeatOverflowMany
                    .in_lang(lang)
                    .replace("{count}", "12")
            );
        }
    }
}
