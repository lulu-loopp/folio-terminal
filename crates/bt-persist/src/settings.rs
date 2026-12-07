//! `settings.json` v1 — docs/M2-persistence-schema-v1.md §2.
//!
//! Deliberately one field. §2's own words: "只收录已经在 DESIGN/M2 文档里落定的
//! 用户可见项,不为『将来大概率要做』的功能预留占位字段" — `BT_BG`, zoom, wheel
//! overrides, `detect_image_paths`, and `FORCE_HYPERLINK` were each considered
//! and explicitly rejected for v1 (§2's table, ratified in §7). Adding them
//! back here would be exactly the "只写字段 = 死规格" mistake that ruling
//! guards against.

use serde::{Deserialize, Serialize};

/// Current `schema_version` for `settings.json`.
///
/// v2 adds `display_formulas`, v3 adds `inline_formulas`, v4 adds
/// `default_profile`, v5 adds `git_panel`, v6 adds `split_direction`, v7 adds
/// `language`, v8 adds `terminal_font_family`, `terminal_font_size` and
/// `psreadline_invite` (retired 2026-10-17: the key is ignored on read and no
/// longer written; T-INTEGRATION-INJECT-2-BUILD), v9 adds `light_scheme` and `dark_scheme`, v10 adds
/// `background_image`, `background_fit`, `background_image_opacity`,
/// `background_opacity`, `acrylic` and `always_on_top`. §2's
/// "只收录已经在 DESIGN/M2 文档里落定的用户可见项" is satisfied the way §1.3
/// intends it to be: each field arrives in the same change that gives it a
/// reader, not ahead of one.
///
/// **v8 carries three fields and it is one bump**, because all three arrive with
/// their readers in the same change: the Appearance block's two font rows and
/// the Terminal page's PSReadLine row. What v8 deliberately does *not* carry is
/// `interface_font_family` — the chrome's own face stays fixed in this version,
/// so a field for it would be §2's "只写字段 = 死规格" exactly.
///
/// **v9 carries two fields and it is also one bump**, for v8's reason and one of
/// its own. The reason of its own is that the two are not two decisions: a
/// person choosing colour schemes chooses the pair, because `theme_mode` still
/// decides which of the two is in force and neither half answers the question
/// alone. A file naming only a dark scheme would leave the Light side to be
/// guessed at, and a build that guessed would be picking on the user's behalf on
/// every machine whose Windows is set to light. Both arrive with their reader in
/// the same change — the Appearance block's scheme row, which offers the pair
/// and writes the pair.
///
/// **v10 carries six fields and it is one bump**, v8's reason again and at its
/// widest: the six are the whole of one page's new block and they all arrive
/// with their readers in the same change. Four of them are one subject read
/// downwards — whether there is a picture, how it meets the window, how much of
/// it comes through, and how much of the desktop comes through behind it — and
/// a file that recorded three of the four would leave the fourth to be guessed
/// at on the first launch that read it. The other two (`acrylic`,
/// `always_on_top`) are window postures rather than ground, and they are here
/// rather than in a v11 because a schema version is a **file format** and not a
/// changelog: bumping twice for one afternoon's rows would cost every reader a
/// second migration step to express the same one-day difference.
///
/// **v11 carries one field**, `advanced_open`, and it is a bump of its own for
/// the reason v10 gives for *not* being two: it arrived on a different day with
/// a different reader. It is also the first list-valued field in this document,
/// which is a shape change and not only a new key — see [`SettingsV1::advanced_open`].
///
/// **v12 carries one field**, `tables`, and it is v11's reason again: a different day, a
/// different reader. It carries a behaviour forward rather than choosing a new default — see
/// `migrate_settings_v11_to_v12`.
///
/// **v13 carries `block_max_height`**, the Rendered blocks page's own `Maximum height` row, and
/// it is the same shape once more: one key, its own day, and a migration that writes the answer
/// every build before it gave — no cap at all.
///
/// **v14 carries `scrollback_lines`**, the Terminal page's own `Scrollback` row, and it is
/// the same shape a fourth time: one key, its own day, and a migration that writes the
/// answer every build before it gave. The difference from v13 is only that the answer is a
/// number somebody once wrote in Rust rather than an absence — `M0_FROZEN_LINE_QUOTA`, one
/// hundred thousand lines a pane, in force since M0-alpha — and this step moves it into the
/// file without moving it.
///
/// **v15 carries `focus_mode`**, the Appearance page's own `Focus mode` row (DESIGN §7.1.6b′),
/// and it is the same shape a fifth time: one key, its own day, and a migration that writes the
/// answer every build before it gave. Here that answer is genuinely an absence — no build before
/// this one had a focus mode to be in — so the step writes `false`, and a reader who has never
/// met the row opens exactly the window they opened yesterday. The key is what makes the mode a
/// place somebody can *live* rather than a verb they re-press every morning: a window closed
/// with the card column up reopens with it up.
///
/// **v16 carries `minimum_contrast`**, the Appearance page's own `Minimum contrast` row
/// (DESIGN §2.6), and it is the same shape a sixth time: one key, its own day, and a migration
/// that writes the answer every build before it gave. That answer is `Off`, and here the word
/// is load-bearing rather than merely conservative: every value above it *changes colours a
/// program asked for*, so a file that had never been asked this question must not come back
/// from a migration having been answered `4.5:1` on the reader's behalf. A terminal that
/// silently re-inked yesterday's output on the day it learned how would be the one thing this
/// feature exists to prevent, pointed the other way.
///
/// **v17 carries `terminal_notifications`**, the Terminal page's own `Notifications` row
/// (DESIGN §7.6), and it is the same shape a seventh time: one key, its own day. It differs from
/// the six before it in what the migration writes — `true`, the product's default for a feature
/// shipping new, rather than the answer earlier builds gave. Those builds gave no answer at all:
/// no build before this one could raise a desktop notification, so there is no behaviour to carry
/// forward and `false` would freeze an absence rather than preserve a status quo. That is
/// `migrate_settings_v2_to_v3`'s distinction, drawn a second time.
///
/// **v18 carries `powershell_integration_offer`**, the Terminal page's `Offer PowerShell
/// integration` row and the switch the notice strip's `Don't show again` writes (DESIGN
/// §7.1.6j). One key, its own day, an eighth time. The migration writes `true` for
/// `migrate_settings_v16_to_v17`'s reason and not `migrate_settings_v14_to_v15`'s: no build that
/// could write a v17 file ever offered anything, so there is no answer to carry forward and
/// `false` would freeze an absence. What is being defaulted on here is an *offer* and not a
/// change — a pane that already loads the script is never asked, and a reader who is asked has
/// one press that ends the asking for good.
///
/// **v19 carries `focus_card_height`**, the Appearance page's own `Focus card height` row
/// (`docs/DESIGN.md` §7.1.6b′), and it is the shape v13–v16 share: one key, its own day, and a
/// migration that writes the answer every build before it gave — 160, the body a focus card has
/// stood on since F2. The row exists because 2026-08-20 turned that number once for everybody and
/// could not have known whose pane spends its bottom thirteen rows on an agent's status bar.
///
/// **The number it stamps is the one it was handed second.** A line adding
/// `powershell_integration_offer` reached `main` first and took v18, and this table is
/// walked one step at a time (`crate::migrate::migrate_value`), so a branch cannot reserve
/// a number whose step it does not also build. The standing rule
/// (`docs/handoff/HANDOFF-2026-08-21.md` §2) settles it the way it was written for:
/// whichever merges second yields, and yielding is renaming the step rather than
/// renumbering a file anybody already has.
///
/// **v21 carries `line_wrapping`**, whether a logical line too long for the pane wraps onto the
/// next row or is flattened onto one row and read through a horizontal window
/// (`docs/plans/horizontal-scroll/plan.md` §5.7, ladder one level two). It lands the way v13–v16
/// and v19 did rather than the way v17–v20 did: this is not a feature arriving with its row, it is
/// the only thing every terminal ever written here has done, so `true` is a behaviour being
/// carried forward and not a product default being chosen.
/// **v22 carries `key_hints`**, whether holding a modifier still raises the card that lists the
/// shortcuts it starts (`docs/DESIGN.md` §7.1.5e′). It lands the way v17–v20 did rather than the
/// way v13–v16, v19 and v21 did, and the distinction is the one those steps are written under:
/// there is no habit here to carry forward, because no build before this one drew the card at all.
/// What is being defaulted on is an **offer** — a surface that appears only when a hand has
/// deliberately stopped, and that goes away the instant it is touched — and the row that ends the
/// offering is one press away on the General page.
///
/// **v23 carries `turn_end_notification`**, whether the end of an agent's turn is allowed to reach
/// the desktop at all — a taskbar flash on a window that has not got the keyboard, a toast on one
/// that is minimised (`docs/plans/attention/plan.md` §11.7, user ruling 2026-08-25). It lands the
/// way v17–v20 and v22 did rather than the way v13–v16, v19 and v21 did: no build before this one
/// had a turn-end lane at all, so `true` is the product's default for a feature shipping new and
/// not a habit being carried forward.
/// **v24 carries `cards_gesture_hint_offer`**, whether entering Cards still owes the reader the
/// one-time bubble that says `Alt`+wheel scrolls a card (`docs/DESIGN.md` §7.21, user ruling
/// 2026-08-27). It lands the way v22 did, and for v22's own reason read across two surfaces:
/// what is being defaulted on is an **offer**, and no build before this one made it.
///
/// It is the second bit in this file of `powershell_integration_offer`'s kind and it is written
/// deliberately in that bit's shape — `true` means *still owed*, `false` means *spent* — because
/// the two are one sentence about one file: a thing this window has to say once, and a record of
/// whether it has said it. The difference between them is only how the debt is discharged: the
/// PowerShell strip is dismissed by a reader who says "stop asking", and this one is spent by
/// being read. It is cleared back to `true` by `Reset to defaults` on the Appearance page, which
/// is the page Cards lives on — the one verb in this product that says "put this page back the
/// way it shipped", and the reason this bit is in this file rather than in a record of its own.
///
/// **v25 carries `copy_on_select`**, whether dragging a selection in the terminal writes it to the
/// clipboard the moment the drag lets go. The 2026-08-26 gesture audit
/// (`docs/plans/ui-style/invisible-gestures-2026-08-26.md`, 丙4) judged the write invisible: nothing
/// on screen says the clipboard was just overwritten, and Windows Terminal's own `copyOnSelect`
/// ships `false`, so a reader arriving from that product carries no muscle memory for it either.
/// The row exists so the behaviour has a name and a door to be shown out of — it does not exist to
/// choose the behaviour, which was chosen long before this row was. It lands the way v13–v16, v19
/// and v21 did rather than the way v17–v20 and v22–v24 did: every build before this one already
/// copied a drag's selection the instant it was let go, so `true` is a habit being carried forward,
/// unlike the two notes above it, which each chose a default for something that had never existed.
///
/// **It was written as v24 and became v25 on 2026-08-27**, when the Cards bubble's key reached
/// `main` first. Two keys cannot share a rung — `SETTINGS_MIGRATIONS` is the only map of the road
/// from an old file to this one — so the later slice takes the later number, which is a rule and
/// not a judgement about which key mattered more.
///
/// **v26 carries `update_check`**, whether this build asks the releases page once a day whether a
/// newer one exists. It is the first key in this file that governs a network request, and it is
/// the only one, which is why it defaults **on** rather than off: a reader who has installed a
/// preview has no other way to learn that the bug they hit was fixed a month ago, and the whole
/// of what the switch permits is one `GET` of one address that carries nothing about them
/// (`docs/PRIVACY.md`). It lands the way v13-v16, v19 and v21 did — a default chosen for a thing
/// that did not exist before, stated here so that the choice is a decision somebody reads rather
/// than `bool::default()` answering by accident.
///
/// **v27 carries the two keys the quake terminal has** (0.2 shortcut terminal, `docs/DESIGN.md`
/// §7.54): `quake_height`, how much of the monitor's work area the summoned window covers, and
/// `quake_dismiss_on_blur`, whether it goes away when the keyboard leaves it. One bump for two
/// keys, because they arrive together and a rung is a rung — `SETTINGS_MIGRATIONS` is the only map
/// of the road from an old file to this one, and two steps for one release would put a version
/// number on a document nobody ever wrote.
///
/// Both land the v13-v16 way: a default chosen for a thing that did not exist before. `quake_height`
/// is 40 percent, which is what the window opens as until somebody moves it; `quake_dismiss_on_blur`
/// is **on**, because a terminal that hangs across the top of the screen after you have clicked back
/// into your editor is a terminal covering the thing you clicked into. (That second half was
/// overturned by v30 below; the paragraph stays as written because v30 is an argument with it.)
///
/// **v28 carries `quake_width`**, the summoned window's third key, added when the shape v27
/// shipped met a 4K ultrawide (user ruling, 2026-09-02, `docs/DESIGN.md` §7.54). It lands the v25
/// way and not the v13–v16 way, and it is the first step on this ladder that does (v30 below is the
/// second, on this paragraph's own argument): the key does not name a default for something that
/// never existed, it **replaces a fact that used to be wired shut**. A migrated file could honestly have been given `100`, which is what every build before
/// this one did; it is given `60`, because the old width was not a preference anybody expressed —
/// there was no row to express it on — so carrying it forward would be preserving an accident
/// rather than a choice.
///
/// **v29 carries `tray_icon`** (user ruling, next29, `docs/DESIGN.md` §7.54): whether this program
/// puts an icon in the notification area. It lands the v13–v16 way — a default chosen for a thing
/// that did not exist before — and the default is **on**, which is the one place this key is not
/// like its neighbours and is worth saying why. A row that shipped off would be a row nobody found:
/// the icon is the only door to a program that has no window on the screen, and a reader cannot go
/// looking in the settings of a program they cannot see. It is a switch to turn *off*, not one to
/// discover.
///
/// **v30 turns `quake_dismiss_on_blur` off** (user ruling, 2026-09-03, `docs/DESIGN.md` §7.54c):
/// 「点到其他程序不是关闭临时终端的途径」. It lands the **v28 way** and not the v13–v16 way, which
/// makes it the second step on this ladder to overwrite a value a file already carries, and the
/// reason is v28's reason word for word. A migrated file could honestly have been left holding
/// `true`, which is what every build since v27 did; it is written `false`, because dismissal on blur
/// was never a preference anybody expressed — **the row was born with the feature**, already set,
/// and a reader who has never touched it has said nothing about it. Carrying `true` forward would
/// preserve the shape v27 guessed at rather than a choice its owner made, and it would leave the
/// one group who *did* express something — the readers who turned it off by hand — indistinguishable
/// from the ones who never saw it. Their `false` is what this step writes anyway, so the only files
/// this step changes are the ones nobody had an opinion about.
/// **v31 takes `tray_icon` away and gives the summoned terminal the four keys its own settings
/// section is made of** (user ruling, 2026-09-05, `docs/DESIGN.md` §7.54e).
///
/// **The removal comes first because it is the ruling.** The summoned terminal lives and dies with
/// Folio, so there is no icon, no residency and no row — see §7.54e, and [`crate::migrate`]'s
/// `migrate_settings_v30_to_v31`, which *deletes* the key rather than leaving it to be ignored. A
/// key left in a document is a key a later build can read back and act on, and this one governed
/// whether the program went on running with nothing on the screen.
///
/// **The four that arrive land the v13-v16 way** — defaults chosen for things that did not exist
/// before, so nothing anybody ever expressed is overwritten:
///
/// * `quake_profile_id`, which profile the summoned terminal opens on. The empty string is
///   [`DEFAULT_PROFILE_UNSET`]'s own sentence, "whatever the default profile is", so a reader who
///   changes their default profile takes this window with them without having answered twice.
/// * `quake_startup_command`, a command run **once per run**, on the first summon. Empty, because a
///   command nobody wrote is a command nobody wants run; it is the one string in this file this
///   product ever executes, and it is executed because the reader typed it into a row that says so.
/// * `quake_top_gap`, how far below the top of the work area the window hangs, in logical pixels.
///   Twelve, which is the constant next29 wired shut given the row it never had.
/// * `quake_restore`, what comes back when a run that had a summoned terminal starts again — see
///   [`QuakeRestoreV1`], whose default is the whole of the third rung.
///
/// One bump for five changes, on v27's own argument: they arrive together as one ruling, and
/// `SETTINGS_MIGRATIONS` is the map of the road from an old file to this one — five version numbers
/// for one release would name four documents nobody ever wrote.
///
/// **v32 carried the first-run card's two keys** (user ruling, 2026-09-06,
/// `docs/DESIGN.md` §7.56): [`SettingsV1::first_run_card`] and the now-retired
/// `powershell_install_pending`.
///
/// **The step lands neither the v13-v16 way nor the v28 way, and it is the first on this ladder
/// that carries a *rule* rather than a value.** `first_run_card` is written `Shown` into every file
/// this step walks, and that single line **is** the "an upgrading reader never sees the card"
/// rule — there is no second "did this file exist before" probe to keep in step with it, and no way
/// for the two to disagree. A reader who has been running this program for months is a reader who
/// has already answered these four questions, one row at a time, in the places the card is a
/// shortcut to; putting the card in front of them would be asking again about switches they can
/// see the state of.
///
/// `powershell_install_pending` lands the v13-v16 way: `false`, because an intent is something a
/// reader records by leaving a row on, and nobody who never saw the card ever recorded one.
///
/// One bump for two keys, on v27's own argument: they arrive together as one ruling, and one of
/// them exists only because the other does.
///
/// **v33 carries `launch_opens`** (user ruling, 2026-09-11, `docs/DESIGN.md` §7.59): what a second
/// start of Folio opens when one is already running — see [`LaunchOpensV1`].
///
/// **It lands the v13-v16 way and not the v28 way, and that is the whole of the step.** The value
/// written into every document this rung walks is [`LaunchOpensV1::NewWindow`], which is the
/// shipped default and **not** the behaviour those documents were written under: every build
/// between 0.2.4 and this one opened a tab, unconditionally, with no row to say otherwise. Carrying
/// that forward would look like the kind thing to do and would be the v28 mistake in reverse — it
/// would preserve a behaviour **nobody chose**, on a question nobody was ever asked, and it would
/// leave the one group who did have an opinion (there were none; there was no row) indistinguishable
/// from everybody else. The ruling is that the tab was the wrong default, so the migration writes
/// the right one and the reader who wants the old behaviour has a row that says so in its own words.
/// **v34 carries `option_sends_alt`**, the General page's own `Option key sends Alt` row
/// (`docs/plans/port/macos-plan-2026-09-12.md` §8 Q9, ruled 2026-09-12; M1-7).
///
/// **It lands the v13-v16 way, and the value it writes is the behaviour every document this rung
/// walks was written under** — `false`, Option composes text. That is not a compromise between two
/// answers: no build that could have written one of these documents ran on a Mac at all, so there
/// is no habit to carry and no Option key to have had an opinion about. What the step writes is the
/// shipped answer, which is Terminal.app's and iTerm2's, and the ruling's reason is the reader
/// rather than the terminal: Option-as-Alt takes away every accented character a person types, and
/// the terminal users who want `Alt+f` are exactly the ones who know to turn a row on.
///
/// **The key is written into every document and not only into a Mac's**, which is the same rule
/// every row of this file already follows: `settings.json` describes a *reader's* answers and not a
/// machine's capabilities, so a file carried from a Mac to a Windows box arrives whole and means
/// the same thing on the day it is carried back. What decides whether the row is *shown* is
/// `bt_app::settings::visible_rows`, where every other platform-shaped row is decided.
///
/// **v35 carries `terminal_cjk_font_family`**, the terminal grid's CJK face. It is the v8 font
/// family's shape one more time: an empty string means automatic, because a file that has never
/// been asked must follow this build's platform chain rather than pinning today's first family.
/// The migration writes that absence of a choice, so upgrading changes only who owns the fallback
/// decision, not what the reader said.
///
/// **v36 carries `repair_row_breaks`**, the Rendered blocks page's switch over the detector's
/// repair of the row separators a coding agent's own redraw of its finished answer eats.
///
/// **It lands on**, and that is carrying a behaviour forward rather than imposing a new one: every
/// build that could have written a v35 document made this repair unconditionally, with no way to
/// ask for anything else, so a reader upgrading has been watching it work for as long as they have
/// had typeset matrices — and a migration that wrote `false` would take a working screen away from
/// them without being asked.
///
/// **v37 carries `multiline_paste_ask`**, the Terminal page's switch over the card a paste of
/// several lines raises in a shell that would run them one by one (owner's ruling 2026-09-22:
/// "one row, 'ask before pasting several lines', on by default").
///
/// **It lands on**, and unlike v36 that is the ruling rather than a behaviour carried forward:
/// every build before this one sent the lines straight in, and the owner ruled that a paste into
/// such a shell asks first. The row is what keeps the question a choice — a reader who wants the
/// old road has one press that gives it back.
///
/// **v38 carries `web_color_scheme`**, the Appearance page's `Web pages` row: which colour scheme a
/// web pane tells the page to prefer (`prefers-color-scheme`) — Folio's own theme, or always light,
/// or always dark (owner's ruling 2026-09-21, 0.4.4 ticket 09) — see [`WebColorSchemeV1`].
///
/// **It lands on `FollowTheme`**, which is the ruling rather than a behaviour carried forward:
/// every build before this one told the page nothing, so the engine answered with the operating
/// system's own mode, and the owner ruled that a page follows Folio instead. The row is what keeps
/// that a choice — `Light` or `Dark` pins either.
///
/// **v39 carries `web_pages_used`**, a receipt about this profile and not a preference: whether a
/// web page has ever committed in it (0.4.5 ticket 60) — see [`WebPagesUsedV1`]. No row shows it
/// and no import moves it.
///
/// **It lands on `Never`**, because nothing in a v38 file says whether a page was ever opened. The
/// structural step stays pure; the upgrade is completed at startup by the window process, which
/// reads the saved session it has already loaded for typed page records and writes `Used` through
/// the receipt's one writer when it finds one.
///
/// **v40 carries `resume_agents`**, the Agents page's switch over bringing back, after a restart,
/// the agent a pane was running — through the vendor's own resume command (0.4.9 plan row 195).
///
/// **It lands on**, which is the owner's ruling rather than a behaviour carried forward ("agent
/// 要自动 resume, 可以有开关, 默认打开", 2026-09-18): no build before this one resumed an agent,
/// and the row keeps the resume a choice — off, a pane comes back as its profile, as before.
///
/// **v41 carries `close_keeps_running`**, the switch over what closing the run's last ordinary
/// window does (0.4.10 plan row 87, part 87a): on, the window is put away and its shells and
/// agents keep running; off, the close ends the run, as every build before this one did.
///
/// **It lands on**, which is the owner's ruling (2026-11-14, R2) rather than a behaviour carried
/// forward: the row is born now, so no reader has chosen, and a wrong "off" is the loss the row
/// exists for (an accidental close ending every agent of the session).
///
/// **v42 carries `first_hide_toast`**, a receipt about this machine and not a preference: whether
/// the one notification that says Folio is still running after its last window was put away has
/// been shown here (0.4.10 plan row 87, part 87d; ruling R12) — see [`FirstHideToastV1`]. No row
/// shows it and no import moves it.
///
/// **It lands on `NotShown`**: the put-away is new to every reader of a v41 file, so every one of
/// them is owed the sentence once.
///
/// **v43 carries `connectors`**, the accounts of Folio's connectors (0.5.0 T-05-CONNECTOR-ACCOUNTS;
/// `docs/plans/design/folio-mcp-and-connectors-2026-11-30.md` §6.1) — see [`ConnectorsV1`]. Only the
/// records: an account's app password is kept in the system's secret store under the account's
/// id, never here.
///
/// **It lands empty**: no build before this one held an account.
///
/// **v44 carries `connectors.calendar`**, the calendars read from an ICS address the person
/// pasted (0.5.0 T-05-ICS-READER; MCN §6.1) — see [`CalendarAccountV1`]. Only the records: the
/// address is a secret (whoever has it reads the calendar) and is kept in the system's secret
/// store under the calendar's id, never here.
///
/// **It lands empty**: no build before this one read a calendar.
///
/// **v45 carries `browser`**, the person's named browser profiles (0.5.0 T-05-BROWSER-PROFILES;
/// `docs/plans/design/browser-multi-instance-2026-11-30.md` §2) — see [`BrowserV1`]. Only the
/// records: a profile's cookies and sign-ins stay in its own folder, which the engine keeps.
///
/// **It lands empty**: no build before this one had a named profile.
///
/// **v46 carries a named profile's `store`**, the identifier of its WebKit store on macOS (0.5.0
/// T-05-BROWSER-PROFILES-MACOS; the browser note §4) — see [`BrowserProfileV1::store`]. Optional
/// and written only where there is one: no build before this one opened a named profile on macOS,
/// and Windows names a profile's folder after its id.
///
/// **v47 carries `signed_in_profiles_always_allowed`**, the master switch of the grant door (0.5.0
/// T-05-AGENTS-PAGE; the MCP note §5) — see [`SettingsV1::signed_in_profiles_always_allowed`]. Off
/// by default; the step writes it off into every document it walks, because no earlier build had
/// the switch.
///
/// **v48 carries `browser.social_sites`**, the sites the person has listed as social (0.5.0
/// T-05-BROWSER-TOOLS; the browser note §6): on a page of one of them, on any named profile, an
/// agent's `browser_act` is refused and only `browser_propose` — asked every time — acts. See
/// [`BrowserV1::social_sites`].
///
/// **It lands on the seed** ([`SOCIAL_SITES_SEED`], the coordinator's ruling of 2026-12-05, for
/// the owner's approval): no earlier build had a list, and a list that landed empty would let an
/// agent act on every social site until the person wrote one.
pub const SETTINGS_SCHEMA_VERSION: u32 = 48;

/// The profile id a `settings.json` that has never named one is read as.
///
/// The empty string rather than `"pwsh"`, and the difference is the whole point:
/// this crate does not know what profiles exist. `"pwsh"` written here would be
/// this file asserting a fact about `bt-app`'s table — a spelling that would go
/// on being written into every settings file long after the table had been
/// renamed around it. An empty id names no profile, which every reader already
/// has to handle (a file written by a *newer* build can name a profile this one
/// has never heard of), so "not chosen" arrives through the path "chosen, but
/// gone" already goes down instead of through a second one.
pub const DEFAULT_PROFILE_UNSET: &str = "";

/// The terminal font family a `settings.json` that has never named one is read as.
///
/// The empty string rather than `"Consolas"`, and it is [`DEFAULT_PROFILE_UNSET`]'s
/// reasoning applied to a face instead of a shell: this crate does not know which
/// families the machine has. `"Consolas"` written here would be a settings file
/// asserting that a particular face exists — a spelling that goes on being written
/// into every file long after the reader's default has moved, and one that cannot
/// be told apart from a user who deliberately picked Consolas out of the list. An
/// unnamed family means "whatever this build's default face is", which every
/// reader already has to handle, because a family the file names may equally have
/// been uninstalled since.
pub const DEFAULT_TERMINAL_FONT_FAMILY: &str = "";

/// The CJK family a `settings.json` that has never named one is read as.
///
/// Empty means the renderer's platform chain. A concrete family here would turn
/// an automatic fallback into a choice the reader never made.
pub const DEFAULT_TERMINAL_CJK_FONT_FAMILY: &str = "";

/// The terminal font size, in logical pixels, of a file that has never named one.
///
/// 16 because that is the number `bt_render`'s `BASE_FONT_SIZE_LOGICAL_PX` has
/// been since the first frame this product drew; the row writes the answer down
/// rather than changing it.
pub const DEFAULT_TERMINAL_FONT_SIZE: u8 = 16;

/// The scheme in force under a Light theme when the file has never named one.
///
/// The empty string, and it is [`DEFAULT_PROFILE_UNSET`]'s ruling reaching a
/// third table — first a shell, then a face, now a palette. This crate does not
/// know which schemes exist: the list is a product table plus whatever the user
/// has dropped into the schemes folder, and it is assembled a whole crate away.
/// `"Folio Light"` written here would be a settings file asserting a fact about
/// that table, would go on being written into every file long after the built-in
/// default had been renamed or retired around it, and — the half that actually
/// costs something — could not be told apart from a user who opened the list and
/// picked Folio Light deliberately. An unnamed scheme means "whatever this
/// build's default palette is", which every reader already has to handle,
/// because a scheme the file names may equally have been deleted since.
pub const DEFAULT_LIGHT_SCHEME: &str = "";

/// The scheme in force under a Dark theme when the file has never named one.
///
/// [`DEFAULT_LIGHT_SCHEME`]'s reasoning, unchanged, on the other side of the
/// theme. The two are a pair rather than one field with a mode attached because
/// `theme_mode` already owns the mode: it decides which of the two is read, and
/// these two decide what is read *as*. A single `scheme` field would force a
/// user who follows the system to accept one palette in both, which is the one
/// thing a light-and-dark product must not make them do.
pub const DEFAULT_DARK_SCHEME: &str = "";

/// The picture drawn behind the window when the file has never named one.
///
/// The empty string, and here it is not [`DEFAULT_PROFILE_UNSET`]'s deferral but
/// a plain absence: there is no picture this build could have meant, so "" is
/// the value itself and not a stand-in for one. A **path** and not a copied
/// file, because a wallpaper is a file the user already owns and already
/// organises; copying it into the settings folder would leave two of it, and the
/// one they later edit would be the wrong one. The path is not validated here —
/// a file that has since been moved, renamed or unplugged is the ordinary case,
/// and the reader's answer is §5.4 逐叶降级: draw no picture and keep the name,
/// so that plugging the drive back in restores it without a second trip through
/// the chooser.
pub const DEFAULT_BACKGROUND_IMAGE: &str = "";

/// How much of the picture reaches the window, as a whole percentage.
///
/// 100 because a person who has just chosen a picture wants to see whether they
/// chose the right one; fading it is the second decision, and a row that
/// arrived pre-faded would make the first one impossible to judge.
pub const DEFAULT_BACKGROUND_IMAGE_OPACITY: u8 = 100;

/// How much of the window's ground is there at all, as a whole percentage.
///
/// 100 — an opaque window, which is what every build before this one drew. The
/// migration writes this same number for the same reason `v5_to_v6` wrote
/// `Auto`: it records the behaviour that was already in force rather than
/// choosing a new one.
pub const DEFAULT_BACKGROUND_OPACITY: u8 = 100;

/// The floor under [`DEFAULT_BACKGROUND_OPACITY`] (user ruling 2026-08-17).
///
/// Thirty percent and not zero. Below roughly a third the ground stops being a
/// surface and becomes a hole: the desktop behind it competes with the grid for
/// every pixel that is not a glyph, panes stop reading as panes because their
/// own fills vanish with the clear, and the window's edges are the only thing
/// left saying where it is. A floor is also what makes "text stays opaque" a
/// promise worth making — there is no setting from which this window can be
/// made unreadable.
pub const MINIMUM_BACKGROUND_OPACITY: u8 = 30;

/// **How much of the monitor's work area a summoned terminal covers**, as a whole
/// percentage, when nobody has said otherwise (v27, `docs/DESIGN.md` §7.54).
///
/// Forty, which is the proportion the window has to be to be worth summoning:
/// tall enough that a command's output does not scroll away as it arrives, and
/// short enough that the window it came down over is still readable underneath —
/// which is the whole reason a person reaches for this shape rather than opening
/// an ordinary window.
pub const DEFAULT_QUAKE_HEIGHT: u8 = 40;

/// The floor under [`DEFAULT_QUAKE_HEIGHT`].
///
/// Twenty percent, and a floor rather than zero for [`MINIMUM_BACKGROUND_OPACITY`]'s
/// reason turned on a different axis: below about a fifth of a screen the window
/// is a strip with a tab bar and no room for a shell under it, and a summon that
/// produced one would read as a window that failed to open. There is no setting
/// from which this window can be made useless.
pub const MINIMUM_QUAKE_HEIGHT: u8 = 20;

/// **How much of the monitor's work area a summoned terminal covers**, as a whole percentage of
/// its *width*, when nobody has said otherwise (v28, `docs/DESIGN.md` §7.54).
///
/// Sixty, and it is a number a real machine handed back rather than one this file reasoned to.
/// The window shipped spanning the whole work area, because spanning it was thought to be the
/// shape; on a 4K ultrawide the reader who has to work in it reported it as simply too wide — a
/// line of output starts at one edge of the desk and ends at the other, and the eye crosses the
/// whole of it to read a prompt. Sixty leaves the window wider than any ordinary terminal a person
/// opens by hand while keeping the whole of it inside one turn of the head.
pub const DEFAULT_QUAKE_WIDTH: u8 = 60;

/// The floor under [`DEFAULT_QUAKE_WIDTH`].
///
/// Thirty percent, [`MINIMUM_QUAKE_HEIGHT`]'s argument turned onto the other axis: below about a
/// third of a screen the window is narrower than the lines the shell in it will draw, and a summon
/// whose every line wrapped would read as a window that opened wrong. There is no setting from
/// which this window can be made useless.
pub const MINIMUM_QUAKE_WIDTH: u8 = 30;

/// **Whether a summoned terminal goes away when the keyboard leaves it**, when nobody has said
/// otherwise (v30, user ruling 2026-09-03, `docs/DESIGN.md` §7.54c).
///
/// **Off**, and the sentence the ruling turns on is「点到其他程序不是关闭临时终端的途径」: clicking
/// into another window is how a person *uses* the machine in front of them, not how they put a
/// terminal away. v27 shipped this on, arguing that a window above every other window is covering
/// the thing the reader just turned to; what that argument left out is that the reader who turns to
/// a browser to read an error message, or to a password manager to fetch a token, has not finished
/// with the terminal at all — and on the way back the command they were half way through typing is
/// gone, along with everything the summon had on the glass.
///
/// The window is still one keystroke from gone: the summon chord dismisses it, which is the gesture
/// that says so on purpose. This default only stops a *click somewhere else* from being read as
/// that gesture. The reader who does want the strip to vanish the moment they look away has the row
/// to say it on, which is why the row exists.
pub const DEFAULT_QUAKE_DISMISS_ON_BLUR: bool = false;

/// **How far below the top of the work area a summoned terminal hangs**, in logical pixels, when
/// nobody has said otherwise (v31, user ruling 2026-09-05, `docs/DESIGN.md` §7.54e).
///
/// Twelve, and the number is not new — next29 wired it into `bt_app::quake` as a constant for the
/// reason §7.54b gives: this window is drawn with rounded corners, and a rounded window flush
/// against the top of a display shows two square notches where the corners stop being the window
/// and the desktop behind is not yet the desktop. What is new is that it has a row, so a reader who
/// wants the panel flush against the edge, or further down it, has a number to say so with.
pub const DEFAULT_QUAKE_TOP_GAP: u32 = 12;

/// The ceiling over [`DEFAULT_QUAKE_TOP_GAP`].
///
/// Sixty-four logical pixels, which is about a title bar and a half: past it the gap stops reading
/// as a seam under the top of the screen and starts reading as a window that failed to reach it.
/// The floor is zero and needs no constant — flush against the edge is a shape a reader may want,
/// and it is the shape this window had before the gap was invented.
pub const MAXIMUM_QUAKE_TOP_GAP: u32 = 64;

/// **What comes back when a run that had a summoned terminal starts again**, when nobody has said
/// otherwise (v31, user ruling 2026-09-05, `docs/DESIGN.md` §7.54e).
///
/// The third rung, and the ruling is that a summoned terminal is a **standing** thing: the tabs a
/// reader keeps in it are the ones they keep, and coming back to an empty prompt in the wrong folder
/// every morning is the product forgetting what it was told. Nothing on this ladder ever runs
/// anything — see [`QuakeRestoreV1`].
pub const DEFAULT_QUAKE_RESTORE: QuakeRestoreV1 = QuakeRestoreV1::FoldersAndPinnedCommands;

/// The height cap a `settings.json` that has never named one is read as: **none**.
///
/// Zero is the value and "no limit" is the sentence, and it is the default because it is what
/// every build before the row existed did. A product that started capping blocks the day it grew
/// a control for capping them would be answering a question on the reader's behalf with the one
/// answer they cannot have asked for.
pub const DEFAULT_BLOCK_MAX_HEIGHT: u32 = 0;

/// How many lines of past output a pane keeps when the file has never named a number:
/// **100,000**, per pane.
///
/// Not a new answer. It is `bt_app`'s `M0_FROZEN_LINE_QUOTA`, which has been the capacity of
/// every pane this product has ever drawn, moved to the place a user can now reach it from —
/// so the row ships without changing what anybody's terminal does. A product that started
/// keeping less history the day it grew a control for history would be answering a question
/// on the reader's behalf with the one answer they cannot have asked for, which is the same
/// sentence [`DEFAULT_BLOCK_MAX_HEIGHT`] is written under.
pub const DEFAULT_SCROLLBACK_LINES: u32 = 100_000;

/// How tall a focus card's body stands when the file has never named a number: **160** logical
/// pixels.
///
/// Not a new answer. It is `bt_render`'s `DEFAULT_FOCUS_MINI_HEIGHT_LOGICAL_PX`, the height every
/// card has had since F2 (2026-08-20), moved to the place a reader can now reach it from — so the
/// row ships without changing what anybody's column looks like. The number is spelled here rather
/// than imported for [`DEFAULT_SCROLLBACK_LINES`]'s reason: this crate is the file format and does
/// not depend on the renderer, and the two are held together by the test that reads them both.
pub const DEFAULT_FOCUS_CARD_HEIGHT: u32 = 160;

/// `settings.json` v25 — docs/M2-persistence-schema-v1.md §2:
/// ```json
/// {
///   "schema_version": 25,
///   "theme_mode": "System" | "Light" | "Dark",
///   "display_formulas": true | false,
///   "inline_formulas": true | false,
///   "repair_row_breaks": true | false,
///   "tables": true | false,
///   "block_max_height": 0 | 120 | 240 | 480,
///   "default_profile": "pwsh" | "wsl" | "gitbash" | "cmd" | "",
///   "git_panel": true | false,
///   "split_direction": "Auto" | "Right" | "Down",
///   "language": "System" | "English" | "Chinese",
///   "terminal_font_family": "Consolas" | "Cascadia Mono" | … | "",
///   "terminal_font_size": 10..=24,
///   "light_scheme": "Solarized Light" | … | "",
///   "dark_scheme": "Nord" | … | "",
///   "background_image": "C:\\Users\\me\\Pictures\\ridge.jpg" | "",
///   "background_fit": "Stretch" | "Fill" | "Tile",
///   "background_image_opacity": 0..=100,
///   "background_opacity": 30..=100,
///   "acrylic": true | false,
///   "always_on_top": true | false,
///   "advanced_open": ["appearance", …],
///   "scrollback_lines": 25000 | 50000 | 100000 | 200000,
///   "focus_mode": true | false,
///   "minimum_contrast": "Off" | "Ratio2" | "Ratio3" | "Ratio45",
///   "web_color_scheme": "FollowTheme" | "Light" | "Dark",
///   "terminal_notifications": true | false,
///   "shell_integration": true | false,
///   "focus_card_height": 160 | 240 | 320,
///   "line_wrapping": true | false,
///   "key_hints": true | false,
///   "turn_end_notification": true | false,
///   "cards_gesture_hint_offer": true | false,
///   "copy_on_select": true | false,
///   "multiline_paste_ask": true | false,
///   "resume_agents": true | false,
///   "close_keeps_running": true | false,
///   "update_check": true | false,
///   "quake_height": 20..=100,
///   "quake_width": 30..=100,
///   "quake_dismiss_on_blur": true | false,
///   "quake_profile_id": "pwsh" | "wsl" | ... | "",
///   "quake_startup_command": "fastfetch" | "",
///   "quake_top_gap": 0..=64,
///   "quake_restore": "Nothing" | "Folders" | "FoldersAndPinnedCommands",
///   "web_pages_used": "Never" | "Used",
///   "first_hide_toast": "NotShown" | "Shown",
///   "connectors": { "mail": [ { "id": "m1", "generation": 1, "name": "…", "address": "…",
///                               "login": "…", "imap": { "host": "…", "port": 993,
///                               "security": "Implicit" | "StartTls" }, "smtp": { … },
///                               "state": "Kept" | "Keeping" | "NotKept" | "Removing" } ],
///                   "minted": 1 },
///   "browser": { "profiles": [ { "id": "p1", "name": "…", "made": 1764800000, "used": 0,
///                                "ask_before_acting": true | false,
///                                "social": true | false } ],
///                "minted": 1 }
/// }
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SettingsV1 {
    pub schema_version: u32,
    pub theme_mode: ThemeModeV1,
    /// Whether detected display math (`$$…$$`, LaTeX environments) is *drawn*
    /// as a typeset band. Off leaves detection entirely alone — the scanner,
    /// the ownership ledger and every guard keep running, and the source text
    /// simply stays on screen instead of being covered. This is a presentation
    /// policy, not a detection one; see `MathLayoutOptions` in bt-term for the
    /// detection-side bits, which this deliberately does not touch.
    pub display_formulas: bool,
    /// Whether a `$…$` run *inside a command's output* is drawn as a typeset
    /// inline formula. The sibling of `display_formulas`, and presentation policy
    /// in exactly the same sense: off leaves the scanner and every guard running
    /// and simply keeps the source text on screen.
    ///
    /// It is a separate switch rather than a second meaning for `display_formulas`
    /// because the two carry different risk. A `$$…$$` pair is a whole-line
    /// delimiter that ordinary terminal text effectively never produces by
    /// accident; a lone `$` is the most overloaded byte a shell prints. Someone
    /// who wants typeset blocks but wants every `$` in a log left alone must be
    /// able to say so, and that is one switch, not a preference we guess.
    pub inline_formulas: bool,
    /// Whether the detector repairs the row separators that a coding agent's own
    /// final redraw of a finished answer eats — `\\` at the end of a row comes
    /// back as `\` — before handing a display block to the typesetter.
    ///
    /// Unlike the two switches above this one is not presentation policy: it
    /// decides what *text* the typesetter is given, and it is here because the
    /// damage it compensates for is another program's, which means the day that
    /// program stops doing it, this stops being a repair and becomes a guess.
    /// A reader who would rather see a formula fail than see Folio touch it must
    /// be able to say so without waiting for a release. What the switch never
    /// changes is the terminal's own bytes: copy and show-source answer with the
    /// text that arrived either way.
    #[serde(default = "default_repair_row_breaks")]
    pub repair_row_breaks: bool,
    /// Whether a detected GFM pipe table in command output is *drawn* as a
    /// rendered block. The last switch on the Rendered blocks page, and
    /// presentation policy in exactly the sense the two above it are: off leaves
    /// the scanner running and simply keeps the pipe text on screen, so turning
    /// it back on costs one frame and re-arms the same proven tables.
    ///
    /// A switch of its own rather than a third meaning for `display_formulas`,
    /// for the reason `inline_formulas` gives: the two features fail
    /// differently. A `$$` pair is a delimiter a program writes on purpose; a
    /// pipe is ordinary punctuation, and someone who wants typeset formulas with
    /// every `|` in their logs left alone has to be able to say exactly that.
    pub tables: bool,
    /// **How tall a rendered block may stand before it scrolls inside itself**, in logical
    /// pixels, and `0` for no limit at all (the Rendered blocks page's `Maximum height` row,
    /// mock-up 4370).
    ///
    /// `0` and not `Option<u32>`, because the file is meant to be read and edited by hand and
    /// `"block_max_height": 0` says "no limit" in the same shape every other number in this
    /// document says its own value; a key that is sometimes `null` and sometimes a number asks a
    /// person editing it to know which of two grammars this line is in. The type that *does*
    /// carry the distinction is `bt_term::MathLayoutOptions::block_max_height_px`, which is a
    /// `NonZeroU32` — and the conversion happens once, at the door, where zero stops being a
    /// number and becomes an absence.
    ///
    /// **Logical pixels, not rows.** The cap is applied to a *picture*: a formula raster and a
    /// table's laid-out box are both scaled by the window's DPI and neither is a whole number of
    /// text rows, so a limit counted in rows would have to be converted into the units the
    /// clamp actually works in and would land somewhere between two of them. The mock-up's own
    /// list — 120, 240, 480 — is in pixels for that reason and this stores exactly what it
    /// offers.
    ///
    /// This crate does not clamp it. A file naming a height this build's picker does not offer
    /// is honoured as written — the number is meaningful at every value, unlike a scheme name or
    /// a profile id — and the picker simply shows no tick. See `settings::block_max_height_index`.
    pub block_max_height: u32,
    /// Which profile a new tab — and the window's opening tab — starts from.
    ///
    /// **A profile id, never an index.** The mock-up's `state.defaultProfile` is
    /// a number into its `PROFILES` array, and it can be, because that array is a
    /// literal in the same file. Here the list is a product table that reorders
    /// between builds and a number would silently come to mean a different shell
    /// — `docs/DESIGN.md` §7.1.4's "稳定 profile_id（不是标题、不是展示对象）" is
    /// the same rule this file already follows for a session's leaves.
    ///
    /// This crate does not validate it. An id naming a profile the reading build
    /// does not have is the ordinary case rather than corruption — a profile
    /// removed from the table, or a file written by a newer build — and the
    /// reader's answer is `§5.4 逐叶降级`: fall to the profile it can always
    /// start. [`DEFAULT_PROFILE_UNSET`] is the same case reached from the other
    /// side.
    pub default_profile: String,
    /// Whether a Files column offers its second page at all (user ruling,
    /// 2026-08-15).
    ///
    /// **The Git panel's master switch, and it is a switch and not a preference.**
    /// Off is not "the page is hidden": it is the page not existing — no `Files |
    /// Git` strip above the tree, no chord that reaches it, and, the reason the
    /// switch was asked for, **not one process spawned against the repository**.
    /// A product that reads a git repository whenever a folder is open owes the
    /// user a way to say no that is actually a no, and a switch that merely hid
    /// the drawing would not be one.
    ///
    /// On by default. The panel is the feature this build shipped; a feature that
    /// arrives switched off is a feature nobody finds.
    pub git_panel: bool,
    /// Which way a split that was never told a direction cuts (user ruling,
    /// 2026-08-16).
    ///
    /// **It governs only the splits that have no direction of their own**, and
    /// that is the whole of the setting rather than a caveat about it. `Alt+Shift+-`
    /// draws a horizontal rule and `Alt+Shift+=` a vertical one; the four zones of
    /// the pane menu's picker *are* four directions. None of those five asks this
    /// question. What asks it is every verb whose sentence stops at "split": the
    /// duplicate chord, `Split with…`, `New terminal in folder…`, `Duplicate pane`
    /// — and for seven months each of those silently answered `Auto`.
    ///
    /// [`SplitDirectionV1::Auto`] by default, because that is what the answer was
    /// before there was a question, and a setting that arrives having changed
    /// something is a setting that broke a habit to announce itself.
    pub split_direction: SplitDirectionV1,
    /// **Where a web preview's address field sends something that is not an
    /// address** (`docs/DESIGN.md` §7.7 ②, 方案 §0's five extras: 「非 URL 输入
    /// 走默认搜索引擎(可设)」).
    ///
    /// A named engine and not a URL template, and the reason is what a template
    /// would be: a string a person can put anything in, read out of a settings
    /// file, and handed to a browser engine — which is the one shape §3's whole
    /// URL policy exists to refuse. Three names, three constants in this build,
    /// and every one of them still goes through `webnav::address_bar` on its way
    /// out.
    pub search_engine: SearchEngineV1,
    /// Which language the window's own words are drawn in (user ruling,
    /// 2026-08-10; shipped 2026-08-17).
    ///
    /// **The mode, never the resolved language** — `ThemeModeV1`'s rule, and it
    /// is the same rule because it is the same shape of question. Someone who
    /// picks `System` is saying "ask Windows", and a file that recorded
    /// `Chinese` instead would freeze the Windows they had that day: switch the
    /// OS to English later and Folio would still come up Chinese, with nothing
    /// in the file to say the user had never asked for that.
    ///
    /// It lives here rather than in `session.json` for the reason `theme_mode`
    /// does: a language is a preference a person holds about a program, not a
    /// shape this one window happened to be left in. (`cursor_style` and
    /// `tab_layout` are in the session file, and that is history rather than a
    /// pattern to follow.)
    ///
    /// **Read exactly once, at startup.** The window's widths are measured and
    /// cached, and there is no language revision to invalidate them with — see
    /// `bt_app::i18n`, which argues it at length and owns the row's promise that
    /// a change applies at the next start.
    pub language: LanguageV1,
    /// Which face the **grid** is drawn in — never the window's own chrome
    /// (`docs/DESIGN.md` §7.1.6c-3b).
    ///
    /// The distinction is the field's whole meaning and not a caveat about it.
    /// A terminal's font is a monospace grid: every cell is one advance wide,
    /// the renderer measures that advance once and every glyph, box-drawing rule
    /// and cursor position is derived from it. The chrome's labels are set in a
    /// proportional sans whose cap height is measured at construction and treated
    /// as a property of the face; there is no field here that moves it, on
    /// purpose, and §7.1.6c-3b names the two things that would have to change
    /// first.
    ///
    /// A family **name**, never a path: the file the name resolves to moves with
    /// a Windows update, and two machines that both have "Cascadia Mono" do not
    /// have it in the same place. [`DEFAULT_TERMINAL_FONT_FAMILY`] is the
    /// unnamed case; a named family that this machine does not have degrades the
    /// same way, to the build's default face, per §5.4 逐叶降级.
    pub terminal_font_family: String,
    /// Which installed family draws Han, kana and hangul in the terminal grid.
    ///
    /// Empty is automatic: the renderer walks its named platform chain. This is
    /// separate from [`Self::terminal_font_family`] so choosing a proportional
    /// CJK face cannot move ASCII off the monospace grid.
    #[serde(default)]
    pub terminal_cjk_font_family: String,
    /// How large the grid's face is drawn, in **logical** pixels — the number
    /// before the monitor's scale factor multiplies it.
    ///
    /// Logical and not physical for the reason `theme_mode` stores a mode: a
    /// physical size would freeze the monitor the choice was made on, so moving
    /// the window to a 150% display would shrink the text the user had just
    /// sized. The renderer multiplies by the scale factor of whichever monitor
    /// the window is on, every time it changes, and has since the first frame.
    ///
    /// A `u8` because the row offers a list, not a spinner, and no monospace
    /// grid on a terminal wants three digits. This crate does not clamp it: a
    /// file written by a newer build may name a size this one's list does not
    /// contain, and the reader's answer is to draw at that size, which it can.
    pub terminal_font_size: u8,
    // `psreadline_invite` — how far the PSReadLine invitation had got — is retired
    // (T-INTEGRATION-INJECT-2-BUILD, owner ruling Q3 of 2026-10-15): Folio's Windows
    // PowerShell panes run Folio's own PSReadLine and nothing invites anybody to install
    // one. serde ignores the key, so a file an earlier build wrote loads, and it is not
    // written again; the v7 -> v8 migration still inserts it for a file that old, which is
    // harmless for the same reason.
    /// Which colour scheme the window is painted in while the theme resolves to
    /// Light (`docs/DESIGN.md` §7.1.6c-4a).
    ///
    /// **The whole window, grid and chrome alike** — and that is the opposite of
    /// `terminal_font_family`'s distinction, deliberately. A scheme is
    /// twenty-one colours: the ANSI sixteen, plus a background, a foreground, a
    /// cursor, a selection and an accent. The window's own hundred-and-thirty-odd
    /// surface colours are *derived* from those by the renderer and stored
    /// nowhere, which is what stops a scheme from being a skin: nobody has to
    /// name a divider, and no scheme can produce a window whose tab strip
    /// disagrees with the terminal beside it. Nothing about that derivation is
    /// this crate's business; what is stored here is a name.
    ///
    /// It is stored **beside** `theme_mode` rather than folded into it because
    /// the two answer different questions and a user changes them at different
    /// rates. `theme_mode` says light or dark, possibly by deferring to Windows;
    /// this says what light *looks like* when it comes. Someone who follows the
    /// system gets both of their choices honoured, one per side, without the
    /// file having to record which side happened to be showing the day they
    /// chose.
    ///
    /// A scheme **name**, never a path or an index: the file a scheme lives in
    /// moves when the user reorganises their schemes folder, and a number into a
    /// list that is part built-in and part user-supplied means a different
    /// palette the moment either half changes. This crate does not validate it —
    /// a name no scheme answers to is the ordinary case (deleted, renamed,
    /// written by a newer build), and the reader's answer is §5.4 逐叶降级: fall
    /// to the build's default palette, which is where
    /// [`DEFAULT_LIGHT_SCHEME`] arrives from the other side.
    pub light_scheme: String,
    /// Which colour scheme the grid is painted in while the theme resolves to
    /// Dark — [`Self::light_scheme`]'s twin, and everything said there holds
    /// here.
    ///
    /// Both are read on every startup and whenever the resolved theme flips;
    /// only one of the two is in force at a time, and which one is
    /// `theme_mode`'s answer, not this field's. The pair is why a user who runs
    /// Windows on a light-at-noon schedule does not get one palette forced on
    /// them at both ends of the day.
    pub dark_scheme: String,
    /// The file a picture is drawn from, behind the whole window and beneath
    /// every pane — [`DEFAULT_BACKGROUND_IMAGE`] when there is none.
    ///
    /// One path and not one per pane, because a split is two views of one place
    /// and a picture cut in half at every divider would move every time a
    /// divider did. It is also one path and not one per theme: a picture is not
    /// a colour, nothing about it is derived from the canvas, and a reader who
    /// wanted a different picture at night has said nothing that this file could
    /// have inferred from the two scheme rows above.
    pub background_image: String,
    /// How that picture meets a window that is not its shape.
    pub background_fit: BackgroundFitV1,
    /// How much of the picture reaches the window, 0–100 whole percent.
    ///
    /// A whole percentage and not a float, for two reasons that agree: the row
    /// that writes it is a slider stepping in fives, so no value between two
    /// integers can ever be produced; and a `f32` in this struct would cost
    /// [`SettingsV1`]'s `Eq`, which is what lets a settings write compare itself
    /// against what is already loaded and cost nothing when nothing moved.
    ///
    /// Out-of-range values are the reader's problem and not this crate's — a
    /// file written by hand may say 400, and the answer is the same one a
    /// missing scheme gets: clamp at the surface that has to draw it.
    pub background_image_opacity: u8,
    /// How much of the window's ground is there at all, 30–100 whole percent —
    /// [`MINIMUM_BACKGROUND_OPACITY`] is the floor and the reason it exists.
    ///
    /// The ground is the clear plus the panes' own fills. Everything drawn on
    /// top of it — every glyph, every menu, every dialog and float — stays
    /// opaque at every setting, which is not a policy this crate enforces but
    /// the shape of the renderer that reads it: only the clear carries this
    /// alpha, and every later draw blends over it.
    pub background_opacity: u8,
    /// Whether Windows blurs whatever is behind the window
    /// (`DWMWA_SYSTEMBACKDROP_TYPE` = `DWMSBT_TRANSIENTWINDOW`).
    ///
    /// Stored even where the running Windows has never heard of the attribute,
    /// because a settings file outlives the machine it was written on: a user
    /// who turns it on, copies their profile to a newer laptop and finds it off
    /// has been silently overruled by a build that had no right to an opinion.
    pub acrylic: bool,
    /// Whether the window sits above other windows (`HWND_TOPMOST`).
    ///
    /// A window posture and not a ground colour, and the one field in this block
    /// that is visible with a picture, a blur and an opacity all switched off.
    pub always_on_top: bool,
    /// **Which settings pages have their `Advanced` group open** (user ruling
    /// 2026-08-17, `docs/DESIGN.md` §7.1.6c-5).
    ///
    /// A list of page keys and not a flag per page, and the shape is the ruling
    /// read literally: disclosure is per page, so what is recorded is *which*
    /// pages a reader has opened — and a page that has never been opened leaves
    /// no line in the file, exactly as an unedited shortcut leaves none in
    /// `keybindings.json`. A fresh install writes `[]`.
    ///
    /// This crate does not validate the keys. A key naming a page the reading
    /// build has no page for is the ordinary case rather than corruption — a
    /// page retired between builds, or a file written by a newer one — and the
    /// reader's answer is §5.4 逐叶降级: `bt_app::settings::AdvancedOpen::from_keys`
    /// drops what it does not know and honours everything beside it.
    ///
    /// It is a preference and not a window shape, which is why it is here and
    /// not in `session.json`: a person who has decided they want to see the
    /// background-picture rows has decided it about the product, not about the
    /// window they happened to have open.
    #[serde(default)]
    pub advanced_open: Vec<String>,
    /// **How many lines of past output one terminal pane keeps** — the Terminal page's
    /// `Scrollback` row, and the frozen-history capacity `bt_transcript::TranscriptStore`
    /// enforces.
    ///
    /// **Lines and not bytes**, because a line is the unit the reader scrolls in and the
    /// unit the picture on the right edge is drawn from. Bytes would make the same file
    /// mean a different amount of history on a machine that prints wider lines, which is
    /// the one thing a number in a settings file must not do.
    ///
    /// **Never zero and never a sentinel**, which is where this key differs from
    /// [`SettingsV1::block_max_height`]. There, `0` is a legal answer that means "no
    /// limit"; here there is no such answer to spell, because P2-9 has ruled that真·无限
    /// 回滚 is not a thing this product does — unbounded history means writing output to
    /// disk, which is the "输出历史" honeypot under another name. Every value of this key
    /// is a real capacity, so a reader editing the file by hand cannot write a number that
    /// silently means its opposite.
    ///
    /// This crate does not clamp it. A file naming a capacity this build's picker does not
    /// offer is honoured as written — every positive number is meaningful, unlike a scheme
    /// name or a profile id — and the picker simply shows no tick. Zero is the one value
    /// that has no meaning as a capacity, and it is answered at the door rather than here:
    /// `bt_app::scrollback_quota` turns it into the same `NonZeroUsize` every other value
    /// becomes. See `settings::scrollback_index`.
    #[serde(default = "default_scrollback_lines")]
    pub scrollback_lines: u32,
    /// **What shape a new window opens in** — the Appearance page's `Focus mode` row, and the
    /// only half of that mode which outlives the process (DESIGN §7.1.6b′, §2.4 rule three).
    ///
    /// The bit a window is *currently* in lives on the window (`WindowRuntime::focus_mode`),
    /// because "what is this window doing right now" is a fact about one window and five doors
    /// can turn it. This key is the other half of the same `dwm_dark_mode` shape: the setting
    /// says what every *new* window is born as, and the row in Appearance is what makes the
    /// answer survive a restart. A layout mode somebody may live in has to be a place they can
    /// come back to; a mode that reset itself every launch would be a verb wearing a
    /// preference's clothes.
    ///
    /// `false` is the default and is not a judgement about the mode — it is what every build
    /// before v15 did, which is the sentence every migration in this file is written under.
    ///
    /// It is emphatically **not** a second spelling of `session.json`'s `tab_layout` /
    /// `sidebar_mode`. Focus mode supersedes the chrome those two describe while it is on and
    /// writes neither of them, so both survive it untouched and there is nothing to restore on
    /// the way out.
    #[serde(default)]
    pub focus_mode: bool,
    /// **The floor a cell's ink is held to against the paper it is printed on** — the
    /// Appearance page's `Minimum contrast` row (DESIGN §2.6).
    ///
    /// The one setting in this document that overrides a colour a *program* asked for, which
    /// is exactly why it exists: a scheme is free to give ANSI bright-black a value within a
    /// hair of its own background, and when it does, everything printed in that colour is
    /// gone. `Off` is the default and the honest one — a terminal's first duty is to show what
    /// was sent — but a reader who cannot read their own prompt is not being served by that
    /// duty, so the floor is offered rather than assumed.
    #[serde(default)]
    pub minimum_contrast: MinimumContrastV1,
    /// **Which colour scheme a web pane tells its page to prefer** (v38, owner's ruling
    /// 2026-09-21) — see [`WebColorSchemeV1`].
    ///
    /// `#[serde(default)]` because [`WebColorSchemeV1::FollowTheme`] is both the shipped answer
    /// and the honest reading of a file that never named one: nobody who left the line out asked
    /// for a page that disagrees with the window it is in.
    #[serde(default)]
    pub web_color_scheme: WebColorSchemeV1,

    /// **Whether a program may put a message on the desktop** — the Terminal page's
    /// `Notifications` row, and the switch behind `OSC 9` / `OSC 777;notify` (DESIGN §7.6).
    ///
    /// **It is the door those sequences knock on, and not only the final write** (DESIGN
    /// §7.1.5o ③′, user ruling 2026-08-26). An announcement a program wrote down its own tty is a
    /// desktop message, which is this row's own sentence, so with the row off the lane is not
    /// walked at all — no trace, no bit set. It used to be `turn_end_notification` that decided
    /// this, which meant a build script's `OSC 9;deploy failed` went missing because somebody had
    /// turned off being told when their agent stopped talking. Two unrelated statements, one
    /// switch, and neither row's words hinted at it.
    ///
    /// Off is silence and not concealment: no toast is raised, and the pane's own unread dot goes
    /// on saying what it always said. It does not un-write the AppUserModelID — that key is where
    /// Windows keeps the *user's* choices about Folio's notifications, and taking it away would
    /// throw those away rather than honour them (see `bt_platform::Notifier`).
    ///
    /// `true` is the default, and it is a ruling with the terminals split down the middle behind
    /// it: foot, WezTerm and Ghostty ship these sequences enabled, Windows Terminal ships
    /// `compatibility.allowOSC777` off and iTerm2 ships its escape-generated alerts off. What
    /// decides it here is that Folio's own gate is the strict one — nothing is raised while the
    /// pane is on screen in a focused window — so the case the conservative terminals are
    /// guarding against, a `cat` of a hostile file interrupting the person watching it, cannot
    /// happen. A feature that has to be found in Settings before it works once is a feature most
    /// of its users never learn they have.
    #[serde(default = "default_terminal_notifications")]
    pub terminal_notifications: bool,

    /// **Whether new PowerShell panes receive Folio's process-scoped integration loader.**
    ///
    /// This is additive in the current schema: old files omit it and therefore receive the
    /// shipped answer, `true`. Retired `powershell_integration_offer` and
    /// `powershell_install_pending` keys are ignored by serde, so documents written by earlier
    /// builds continue to load without preserving a second answer to this question.
    #[serde(default = "default_shell_integration")]
    pub shell_integration: bool,
    /// **How tall a focus card's body stands**, in logical pixels — the Appearance page's
    /// `Focus card height` row (`docs/DESIGN.md` §7.1.6b′, user ruling 2026-08-21).
    ///
    /// A quantity and not a name, so it is written as the number: 160, 240 or 320 are the rungs
    /// this build's picker offers, and 160 is what every card was before the row existed.
    ///
    /// **Carried through unclamped**, on [`SettingsV1::block_max_height`]'s footing and for its
    /// reason: every positive value is a real height, this crate has no picker to check against,
    /// and a reader that snapped a file's number to the nearest rung would be reporting a value
    /// the file does not contain. A height this build's list does not offer simply shows no tick
    /// — see `settings::SettingsRow::selected_index`.
    #[serde(default = "default_focus_card_height")]
    pub focus_card_height: u32,
    /// **Whether entering Cards still owes the reader the `Alt`+wheel bubble** — spent by the
    /// bubble itself the first time it is shown, and given back by `Reset to defaults` on the
    /// Appearance page, which is the page Cards lives on (`docs/DESIGN.md` §7.21, user ruling
    /// 2026-08-27).
    ///
    /// **It has no row of its own, and that is the ruling rather than an omission.** A row would
    /// be a switch for turning off something that has already happened once and will not happen
    /// again, which is a control with no reader — and putting a new surface on the glass for one
    /// gesture is the very trade this hint exists to stop being made.
    ///
    /// `true` is the default because the gesture it names has no other door. `Alt`+wheel over a
    /// card scrolls that card's own window, and the 2026-08-26 audit filed it 丙1 — invented
    /// here, and with not one clue on the glass: the column refuses tooltips, a card carries no
    /// chevron, the wheel is not in the shortcut table, and the only sentence anywhere about it
    /// is on the tail of a settings row about *height*. A feature that can only be found by
    /// holding down a key nobody was told about does not exist.
    ///
    /// **A receipt and not a taste, and it lives here anyway.** A reader never sets this to
    /// `false`; the window does, on the frame the bubble first appears. It is in this file rather
    /// than in a record of its own because it is a tiny durable receipt rather than a separate
    /// document with its own lifecycle.
    #[serde(default = "default_cards_gesture_hint_offer")]
    pub cards_gesture_hint_offer: bool,
    /// **Whether a line too long for the pane wraps onto the next row** — the Terminal page's
    /// `Line wrapping` row (`docs/plans/horizontal-scroll/plan.md`, ladder one).
    ///
    /// `true` is the wrap every terminal in this product's history has done, and it is the
    /// default for exactly that reason. `false` flattens each logical line onto one presentation
    /// row and reads it through a horizontal window, which is a different document on screen —
    /// different row counts, a different scroll extent, a different answer to "which row is this
    /// anchor on" — and therefore a member of `bt_doc::LayoutKey` as well as a key here.
    ///
    /// **It says nothing to the program.** The grid stays exactly as wide as it was, `DECAWM` is
    /// untouched, and a child that asks its size gets the same answer either way; what moves is
    /// only how this window presents what it already stored. A setting that changed the child's
    /// world would be ladder two, which is spiked and not built.
    #[serde(default = "default_line_wrapping")]
    pub line_wrapping: bool,
    /// **Whether a modifier held on its own raises the card that lists what it starts** — the
    /// General page's `Shortcut hints` row (`docs/DESIGN.md` §7.1.5e′).
    ///
    /// `true`, because the card is an offer rather than a change: it appears only after a hand has
    /// held modifiers for the better part of a second without pressing anything, it never takes a
    /// key, and it leaves the instant one is pressed. A reader who does not want it switches it off
    /// once and this key remembers.
    ///
    /// **It says nothing to the shortcut table.** Every chord is bound, in force and dispatched
    /// exactly as it was with this off; what the key governs is whether the window offers to *say
    /// so*. That is why it is a settings key and not a member of any layout's identity.
    #[serde(default = "default_key_hints")]
    pub key_hints: bool,
    /// **Whether the end of a turn is allowed to reach the desktop** — the **Agents** page's
    /// `Turn finished` row (`docs/plans/attention/plan.md` §11.7, user ruling 2026-08-25; the row
    /// moved off the Terminal page by the categorisation ruling of the same day, and this sentence
    /// said `Terminal` until 2026-08-26 — `bt_app::settings::SettingsRow::category` is the one
    /// that decides).
    ///
    /// One key and not two, though the ruling names two arms — a taskbar flash on a window that
    /// has not got the keyboard, and a toast on one that is minimised. "May the end of a turn
    /// reach the desktop" is one sentence, and two switches would make legal two combinations
    /// nobody asked for: flashing without toasting, and toasting without flashing. If the two are
    /// ever wanted apart that is a second row, not a changed judgement.
    ///
    /// **What it does *not* cover is a message a program wrote itself** (DESIGN §7.1.5o ③′, user
    /// ruling 2026-08-26). This row's sentence is about an agent going quiet, so it governs the
    /// arrivals that say only that — a hook `Stop`, a bare bell, an `OSC 1337;…=once` arm, a codex
    /// `notify`, a pi `agent_settled`. An `OSC 9;<text>` or `OSC 777;notify` carries the program's
    /// own words and answers to `terminal_notifications` instead. Which door an arrival knocks on
    /// is decided by *who is speaking*, in one exhaustive match
    /// (`bt_app::attention::NotificationSwitches::admits`), so a new way of hearing about a turn
    /// ending has to choose a row at compile time.
    ///
    /// **It governs how far, never what the pane says.** Off leaves the bell dot, the unread dot
    /// and the attention queue's own badge exactly as they were: this key is about the desktop
    /// outside the window, which is the division `terminal_notifications` is filed under and the
    /// one the ledger's own predicate is kept clear of.
    ///
    /// `true` is the default and it is the ruling's own. The arm that runs most of the time costs
    /// the reader a flash on a taskbar button they are not currently looking at, and a feature
    /// that has to be found in Settings before it works once is a feature most of its users never
    /// learn they have.
    #[serde(default = "default_turn_end_notification")]
    pub turn_end_notification: bool,
    /// **Whether dragging a selection in the terminal writes it to the clipboard the moment the
    /// drag lets go** — no row of its own until the 2026-08-26 gesture audit gave it one
    /// (`docs/plans/ui-style/invisible-gestures-2026-08-26.md`, 丙4).
    ///
    /// The audit's whole complaint is that the write is **invisible**: a hand drags across three
    /// lines, lets go, and the clipboard now holds those three lines with nothing on screen having
    /// said so — no flash, no toast, no mark on the selection. A person who then presses `Ctrl+C`
    /// expecting the interrupt they always get, or pastes somewhere else expecting whatever they
    /// copied last, finds out the clipboard moved only by what comes out of the paste. Windows
    /// Terminal's own `copyOnSelect` ships `false` for the same reason, so a reader arriving from
    /// that product carries no muscle memory that would make the write expected either.
    ///
    /// `true` is the default anyway, and it is not this row choosing the behaviour — see
    /// [`SETTINGS_SCHEMA_VERSION`]'s v24 note. Every build before this key existed already copied a
    /// drag's selection the instant it was let go; the key exists so that behaviour has a name and
    /// a door, and a reader who wants the interrupt back on a plain drag now has one press that
    /// closes it.
    #[serde(default = "default_copy_on_select")]
    pub copy_on_select: bool,
    /// **Whether a paste of several lines into a shell that would run them one by one asks
    /// first** (v37, owner's ruling 2026-09-22).
    ///
    /// Only a shell that has not asked for bracketed paste is ever asked about: a program that
    /// set `?2004` receives the block as one lump and runs nothing, so there is nothing to ask.
    /// Off, every paste takes the road it took before this key existed.
    #[serde(default = "default_multiline_paste_ask")]
    pub multiline_paste_ask: bool,
    /// **Whether a pane whose agent was running comes back through that agent's own resume
    /// command** after Folio restarts (v40, 0.4.9 plan row 195; owner's ruling 2026-09-18).
    ///
    /// Off, the record a pane keeps of its agent is still written — so turning this back on works
    /// at the next start — and a restored pane comes back as its profile, as before this key.
    #[serde(default = "default_resume_agents")]
    pub resume_agents: bool,
    /// **Whether closing the run's last ordinary window puts it away instead of ending the run**
    /// (v41, 0.4.10 plan row 87; owner's rulings 2026-11-14, R1 and R2).
    ///
    /// On, the close that would end the run hides that window and keeps everything in it running
    /// (its shells, its agents, its scrollback); a second launch or a click on one of its
    /// notifications brings it back as it was, and only a quit ends the run. Off, the close ends
    /// the run, as every build before this key did.
    #[serde(default = "default_close_keeps_running")]
    pub close_keeps_running: bool,
    /// **Whether this build asks the releases page whether a newer one exists** (v26,
    /// `docs/DESIGN.md` §7.51).
    ///
    /// The only key in this file that governs a network request, and the request it governs is
    /// one `GET` of one fixed address, at most once a day, carrying nothing about the machine or
    /// the person at it. What comes back is a version number; what is done with it is a mark on
    /// the gear and a line in this dialog. Nothing is downloaded and nothing is replaced, whatever
    /// this key says.
    ///
    /// Off, the thread is never started and `update-check.json` is never written. It is not a
    /// quieter check — there is no check.
    #[serde(default = "default_update_check")]
    pub update_check: bool,
    /// **How much of the monitor's work area the summoned terminal covers**, as a whole
    /// percentage of its height (v27, `docs/DESIGN.md` §7.54).
    ///
    /// A percentage and not a pixel count, because the window this describes is not placed by a
    /// hand: it is computed afresh at every summon against whichever monitor the pointer is over,
    /// and a height in pixels would mean one thing on the laptop panel and another on the desk
    /// screen. The width is not a setting at all — the window spans the work area, which is what
    /// makes it the shape it is.
    ///
    /// Out-of-range values are the reader's problem and not this crate's, on
    /// [`Self::background_image_opacity`]'s own terms: a file written by hand may say 400, and the
    /// answer is to clamp at the surface that has to place the window.
    #[serde(default = "default_quake_height")]
    pub quake_height: u8,
    /// **How wide the summoned terminal opens**, as a whole percentage of that same work area
    /// (v28, `docs/DESIGN.md` §7.54).
    ///
    /// [`Self::quake_height`]'s twin on the other axis, and it exists because the sentence that
    /// used to stand in that field's note — "the width is not a setting at all" — turned out to be
    /// a claim about a 16:9 laptop panel. What the window is *centred* in is not stored anywhere
    /// and cannot be: a percentage and a work area are the whole of the rectangle, so there is no
    /// second number here that could ever disagree with them.
    ///
    /// Out-of-range values are the reader's problem and not this crate's, on
    /// [`Self::quake_height`]'s own terms: the clamp belongs at the surface that places the window.
    #[serde(default = "default_quake_width")]
    pub quake_width: u8,
    /// **Whether the summoned terminal goes away when the keyboard leaves it** (v27; default
    /// reversed in v30).
    ///
    /// **Off** — see [`DEFAULT_QUAKE_DISMISS_ON_BLUR`], which carries the argument. v27 shipped it
    /// on, reasoning that a window above every other window is covering the thing the reader turned
    /// to; the ruling that reversed it is that clicking into another program is not a way of closing
    /// a terminal, and a strip that empties the moment the eye moves is one a person cannot read an
    /// error message beside. On is for the reader who wants exactly that, which is why the row is
    /// still here.
    #[serde(default = "default_quake_dismiss_on_blur")]
    pub quake_dismiss_on_blur: bool,
    /// **Which profile the summoned terminal opens on** (v31, `docs/DESIGN.md` §7.54e).
    ///
    /// [`Self::default_profile`]'s own vocabulary, and the empty string means the same thing here
    /// that it means there: *whatever the default profile is*. That is the shipped value, so a
    /// reader who changes their default profile takes this window with them without having been
    /// asked the same question twice; a reader who wants the summoned terminal to be the one shell
    /// that is always `pwsh` writes an id here and it stops following.
    ///
    /// An id this build has never heard of degrades exactly as [`Self::default_profile`]'s does —
    /// this crate has no profile registry to validate against, and §5.4 is per leaf.
    #[serde(default)]
    pub quake_profile_id: String,
    /// **A command the summoned terminal runs once per run, on the first summon** (v31,
    /// `docs/DESIGN.md` §7.54e).
    ///
    /// **The one string in this file this product ever executes**, and it is executed because the
    /// reader wrote it into a row whose own sentence says so. Everything else the summoned terminal
    /// puts in front of a shell is *typed and left unpressed* — see [`QuakeRestoreV1`] — and the
    /// difference is not a matter of degree: a command restored out of a document is a command
    /// somebody ran once, and a command in this key is a command somebody asked for every time.
    ///
    /// Empty ships, because a command nobody wrote is a command nobody wants run.
    #[serde(default)]
    pub quake_startup_command: String,
    /// **How far below the top of the work area the summoned window hangs**, in logical pixels
    /// (v31, `docs/DESIGN.md` §7.54e).
    ///
    /// Logical and not physical, for [`QuakePlacementV1`]'s reason one file over: this is a distance
    /// a person judged by eye, and the unit that means the same thing at every scale is the one it
    /// has to be stored in.
    ///
    /// Out-of-range values are the reader's problem and not this crate's, on [`Self::quake_height`]'s
    /// own terms: the clamp belongs at the surface that places the window.
    #[serde(default = "default_quake_top_gap")]
    pub quake_top_gap: u32,
    /// **What comes back when a run that had a summoned terminal starts again** (v31,
    /// `docs/DESIGN.md` §7.54e) — see [`QuakeRestoreV1`] for the three answers and why there are
    /// three of them.
    #[serde(default = "default_quake_restore")]
    pub quake_restore: QuakeRestoreV1,
    /// **Whether the first-run card has been put up on this machine** (v32,
    /// `docs/DESIGN.md` §7.56) — see [`FirstRunCardV1`].
    ///
    /// `#[serde(default)]` and not a named function, because
    /// [`FirstRunCardV1::NotShown`] is the honest answer to a missing key: a file
    /// without it is a file the migration has not walked, and the migration is
    /// the only thing that can tell an upgrading reader from a new one. The card
    /// asks a second question of its own before it appears — whether there was a
    /// `settings.json` at all — so a hand-written file that omits the key does
    /// not raise it.
    #[serde(default)]
    pub first_run_card: FirstRunCardV1,
    /// **Whether a web page has ever committed in this profile** (v39, 0.4.5 ticket 60) — see
    /// [`WebPagesUsedV1`]. A receipt about this machine, beside `first_run_card`: no Settings row,
    /// and an import leaves it as it stands.
    ///
    /// `#[serde(default)]` because [`WebPagesUsedV1::Never`] is the honest reading of a missing key:
    /// a file that does not say so is not evidence that a page was ever opened.
    #[serde(default)]
    pub web_pages_used: WebPagesUsedV1,
    /// **Whether this machine has been told that Folio is still running after its last window was
    /// put away** (v42, 0.4.10 plan row 87, part 87d; ruling R12) — see [`FirstHideToastV1`]. A
    /// receipt about this machine, beside `first_run_card`: no Settings row, and an import leaves
    /// it as it stands.
    ///
    /// `#[serde(default)]` because [`FirstHideToastV1::NotShown`] is the honest reading of a
    /// missing key: a file that does not say so is not evidence that the sentence was ever shown.
    #[serde(default)]
    pub first_hide_toast: FirstHideToastV1,
    /// **The connectors' accounts** (v43, 0.5.0 T-05-CONNECTOR-ACCOUNTS) — see [`ConnectorsV1`].
    /// Settings ▸ Connectors writes it; nothing secret is in it.
    ///
    /// `#[serde(default)]` because no accounts is the honest reading of a missing key.
    #[serde(default)]
    pub connectors: ConnectorsV1,
    /// **The person's named browser profiles** (v45, 0.5.0 T-05-BROWSER-PROFILES) — see
    /// [`BrowserV1`]. Settings ▸ Connectors ▸ Browser profiles and a page's `⌄` write it.
    ///
    /// `#[serde(default)]` because no named profile is the honest reading of a missing key.
    #[serde(default)]
    pub browser: BrowserV1,
    /// **The master switch *Signed-in profiles are always allowed*** (v47, 0.5.0
    /// T-05-AGENTS-PAGE; `docs/plans/design/folio-mcp-and-connectors-2026-11-30.md` §5): while on,
    /// an agent's read and use of a named browser profile is admitted without its card; a social
    /// site's post, reply or like is still asked every time. Settings ▸ Agents writes it.
    ///
    /// `#[serde(default)]` because off is both the shipped answer and the honest reading of a
    /// missing key: no build before this one had the switch.
    #[serde(default)]
    pub signed_in_profiles_always_allowed: bool,
    /// **What a second start of Folio opens when one is already running** (v33,
    /// `docs/DESIGN.md` §7.59) — see [`LaunchOpensV1`].
    ///
    /// `#[serde(default)]` because [`LaunchOpensV1::NewWindow`] is both the shipped answer and the
    /// honest reading of a missing key: a file written before this key existed was written by a
    /// build whose second launch opened a tab, and the migration is what carries that fact — see
    /// [`SETTINGS_SCHEMA_VERSION`]'s v33 note. A hand-written file that omits the key is a file
    /// whose owner has said nothing, and what this product does when nobody has said anything is
    /// what every other Windows terminal does.
    #[serde(default)]
    pub launch_opens: LaunchOpensV1,
    /// **Whether the Option key is Alt rather than text** — the General page's
    /// `Option key sends Alt` row (v34, macOS plan §8 Q9, ruled 2026-09-12).
    ///
    /// Off is the shipped answer and it is the platform's: `⌥a` composes an `å`
    /// and the child hears the two bytes of one, exactly as it does under
    /// Terminal.app and iTerm2. On, the same press is `ESC a` and every accented
    /// character on that keyboard stops being typeable — which is the trade, and
    /// why it is a row and not a rule.
    ///
    /// **One key for a question with two answers, though winit offers four.**
    /// `OptionAsAlt` can name the left Option key or the right one separately;
    /// the ruling asked for a setting, and a row with four values where a reader
    /// has two is a row that has to be thought about. The split is one value away
    /// on the day somebody asks for it.
    ///
    /// `#[serde(default)]` because `false` is the honest missing-key answer for
    /// the reason the v34 note gives: no document written before this key existed
    /// was written on a machine with an Option key on it.
    #[serde(default)]
    pub option_sends_alt: bool,
}

/// How much of a summoned terminal a new run puts back — `docs/DESIGN.md` §7.54e.
///
/// **Three rungs and not a `bool`, because the third one costs something the second does not.**
/// Restoring where each tab stood is free: a folder is a fact about a place, and a shell opened in
/// it has done nothing. Restoring what a pinned tab last *ran* means this document holds a line the
/// reader typed, and holding one is a decision separate from holding the folder it was typed in.
///
/// **No rung of this ladder ever runs anything.** The third one writes the remembered line to the
/// pty **without a newline**, so it stands at the prompt exactly as if it had been typed and not
/// yet submitted; `Enter` is the reader's. That is the whole of the ruling and it is why the third
/// rung can ship as the default at all.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum QuakeRestoreV1 {
    /// Nothing. The document's summoned window is dropped at the door, and the next summon opens a
    /// new one on [`SettingsV1::quake_profile_id`] — which is what a reader who treats this window
    /// as scratch space is asking for.
    Nothing,
    /// Every tab, each on the profile and in the folder it stood in.
    Folders,
    /// The same, and a pinned tab additionally arrives with the last command it ran typed at its
    /// prompt and **not** submitted.
    #[default]
    FoldersAndPinnedCommands,
}

/// `serde`'s door for a v14 key that is missing from a file this build is reading.
///
/// A function rather than `#[serde(default)]`'s `Default::default()`, because a `u32`'s own
/// default is `0` and zero lines is not a capacity — a file that had lost this key would
/// come back as a pane that keeps nothing.
fn default_scrollback_lines() -> u32 {
    DEFAULT_SCROLLBACK_LINES
}

/// `serde`'s door for the v27 height key, missing from every file written before it.
///
/// A function and not `#[serde(default)]`, for [`default_scrollback_lines`]'s reason: a `u8`'s own
/// default is `0`, and a window nought percent of the screen tall is not a smaller window, it is
/// no window at all.
fn default_quake_height() -> u8 {
    DEFAULT_QUAKE_HEIGHT
}

/// `serde`'s door for the v28 width key, missing from every file written before it.
///
/// [`default_quake_height`]'s twin and for its reason: a `u8`'s own default is `0`, and a window
/// nought percent of the screen wide is not a narrower window, it is no window at all.
fn default_quake_width() -> u8 {
    DEFAULT_QUAKE_WIDTH
}

/// `serde`'s door for the v31 gap key, missing from every file written before it.
///
/// A function and not `#[serde(default)]`, for [`default_scrollback_lines`]'s reason: a `u32`'s own
/// default is `0`, and zero is a real answer on this row — flush against the top of the screen —
/// so a file that had lost the key would come back holding a shape somebody could have chosen.
fn default_quake_top_gap() -> u32 {
    DEFAULT_QUAKE_TOP_GAP
}

/// `serde`'s door for the v31 restore key.
///
/// A function for [`default_quake_top_gap`]'s reason turned round: the enum's own `Default` happens
/// to be the same rung today, and a key whose door was deleted the day they lined up is a key that
/// would flip silently the next time [`DEFAULT_QUAKE_RESTORE`] moved.
fn default_quake_restore() -> QuakeRestoreV1 {
    DEFAULT_QUAKE_RESTORE
}

/// And the v27 dismissal key, whose answer v30 reversed.
///
/// Still a named function rather than `#[serde(default)]`, even though the answer is now
/// `bool::default()`'s own: the two agree today by arithmetic and not by argument, and a key whose
/// door was deleted the day they happened to line up is a key that would silently flip the next time
/// [`DEFAULT_QUAKE_DISMISS_ON_BLUR`] moved. The constant is the one place the answer is written.
fn default_quake_dismiss_on_blur() -> bool {
    DEFAULT_QUAKE_DISMISS_ON_BLUR
}

/// `serde`'s door for a v15 key missing from a file this build is reading.
///
/// A function rather than `#[serde(default)]` for [`default_scrollback_lines`]'s reason turned
/// round: a `bool`'s own default is `false`, and this key's default is `true`. A file that lost
/// the key would otherwise come back silent, which is the one answer its owner cannot be assumed
/// to have given.
fn default_terminal_notifications() -> bool {
    true
}

/// `serde`'s door for the additive shell-integration key when an older file is read.
///
/// [`default_terminal_notifications`]'s twin and for its reason: the default is `true` and a
/// `bool`'s own default is `false`, so an older file with no answer would otherwise turn off a
/// feature that ships on.
fn default_shell_integration() -> bool {
    true
}

/// `true`, and the word in the field's name is what makes that readable: an *offer* defaults to
/// being owed. See [`SettingsV1::cards_gesture_hint_offer`].
fn default_cards_gesture_hint_offer() -> bool {
    true
}

/// [`default_scrollback_lines`]'s reason exactly: a `u32`'s own default is `0`, and a card with
/// no body at all is not a height anybody chose — it is the field having been dropped.
fn default_focus_card_height() -> u32 {
    DEFAULT_FOCUS_CARD_HEIGHT
}

/// `serde`'s door for a v21 key missing from a file this build is reading.
///
/// [`default_terminal_notifications`]'s reason exactly: a `bool`'s own default is `false`, and a
/// file that had lost this key would come back as a pane that stopped wrapping — a document nobody
/// asked for, on the strength of an absent line.
fn default_line_wrapping() -> bool {
    true
}

/// `serde`'s door for a v22 key missing from a file this build is reading.
///
/// The retired v18 offer default's reason exactly: a `bool`'s own default is `false`, so a file
/// that had lost this one would come back as a reader who had switched the offer off — the one
/// answer this product must not put in somebody's mouth.
fn default_key_hints() -> bool {
    true
}

/// `serde`'s door for a v23 key missing from a file this build is reading.
///
/// [`default_terminal_notifications`]'s reason exactly: a `bool`'s own default is `false`, and a
/// file that had lost this key would come back as a reader who had switched the turn-end lane off
/// — an answer they never gave, arrived at from an absent line.
fn default_turn_end_notification() -> bool {
    true
}

/// `serde`'s door for a v24 key missing from a file this build is reading.
///
/// [`default_line_wrapping`]'s reason exactly, and it is the same *kind* of key: a `bool`'s own
/// default is `false`, and a file that had lost this one would come back as a pane that had
/// stopped copying a drag's selection — a habit every build before this key existed actually had,
/// silently broken on the strength of an absent line.
fn default_copy_on_select() -> bool {
    true
}

/// `serde`'s door for a v26 key missing from a file this build is reading.
///
/// A function and not `#[serde(default)]` for the reason every `bool` above it has one: `false` is
/// what a `bool` answers on its own, and `false` here is a reader who switched the check off — an
/// answer they never gave, arrived at from an absent line.
fn default_update_check() -> bool {
    true
}

/// The same door for a v36 key missing from a file this build is reading, and the same reason
/// `false` must not be what an absent line means: `false` here is a reader who asked Folio to stop
/// repairing an agent's eaten row separators, which is an answer nobody gives by leaving a line out.
fn default_repair_row_breaks() -> bool {
    true
}

/// The same door for a v37 key missing from a file this build is reading: `false` here is a
/// reader who turned the question off, which is an answer nobody gives by leaving a line out.
fn default_multiline_paste_ask() -> bool {
    true
}

/// The same door for v40's key: `false` is a reader who turned the resume off, which is an answer
/// nobody gives by leaving a line out.
fn default_resume_agents() -> bool {
    true
}

/// The same door for v41's key: `false` is a reader who asked a close to end the run, which is an
/// answer nobody gives by leaving a line out.
fn default_close_keeps_running() -> bool {
    true
}

impl Default for SettingsV1 {
    fn default() -> Self {
        Self {
            schema_version: SETTINGS_SCHEMA_VERSION,
            theme_mode: ThemeModeV1::default(),
            display_formulas: true,
            inline_formulas: true,
            repair_row_breaks: true,
            tables: true,
            block_max_height: DEFAULT_BLOCK_MAX_HEIGHT,
            default_profile: DEFAULT_PROFILE_UNSET.to_owned(),
            git_panel: true,
            split_direction: SplitDirectionV1::default(),
            search_engine: SearchEngineV1::default(),
            language: LanguageV1::default(),
            terminal_font_family: DEFAULT_TERMINAL_FONT_FAMILY.to_owned(),
            terminal_cjk_font_family: DEFAULT_TERMINAL_CJK_FONT_FAMILY.to_owned(),
            terminal_font_size: DEFAULT_TERMINAL_FONT_SIZE,
            light_scheme: DEFAULT_LIGHT_SCHEME.to_owned(),
            dark_scheme: DEFAULT_DARK_SCHEME.to_owned(),
            background_image: DEFAULT_BACKGROUND_IMAGE.to_owned(),
            background_fit: BackgroundFitV1::default(),
            background_image_opacity: DEFAULT_BACKGROUND_IMAGE_OPACITY,
            background_opacity: DEFAULT_BACKGROUND_OPACITY,
            acrylic: false,
            always_on_top: false,
            // Every group shut, which is the ruling's own default: progressive
            // disclosure that arrived already disclosed would be a longer page
            // with a triangle on it.
            advanced_open: Vec::new(),
            scrollback_lines: DEFAULT_SCROLLBACK_LINES,
            // The shape every window this product has ever opened in.
            focus_mode: false,
            // Every colour a program asks for, drawn as it was asked for.
            minimum_contrast: MinimumContrastV1::Off,
            // A page asks the window it is in, which is the owner's ruling of 2026-09-21.
            web_color_scheme: WebColorSchemeV1::FollowTheme,

            terminal_notifications: true,
            // Every safe PowerShell launch receives the process-scoped loader.
            shell_integration: true,
            // The body every card has stood on since F2 — see
            // `DEFAULT_FOCUS_CARD_HEIGHT`.
            focus_card_height: DEFAULT_FOCUS_CARD_HEIGHT,
            // What every terminal this product has ever drawn did with a line too long for its
            // pane.
            line_wrapping: true,
            // A hand that has stopped on its modifiers is offered the list, once it has really
            // stopped.
            key_hints: true,
            turn_end_notification: true,
            // A reader who has never been in Cards is owed the one sentence that makes the
            // gesture in it findable.
            cards_gesture_hint_offer: true,
            // A drag that lets go of a selection has always written it to the clipboard; the row
            // gives that habit a name rather than choosing it.
            copy_on_select: true,
            // The owner's ruling of 2026-09-22: on by default.
            multiline_paste_ask: true,
            // The owner's ruling of 2026-09-18: on by default (row 195).
            resume_agents: true,
            // The owner's ruling of 2026-11-14 (R2): on by default (row 87).
            close_keeps_running: true,
            // A preview has no other way to say that it has been superseded.
            update_check: true,
            // Tall enough to read a command's output, short enough that the window it came down
            // over is still there under it.
            quake_height: DEFAULT_QUAKE_HEIGHT,
            // Wide enough that nothing an ordinary terminal draws has to wrap, narrow enough that
            // one line of it is read without crossing a 4K desk.
            quake_width: DEFAULT_QUAKE_WIDTH,
            // Turning to another window is how a person works, not how they put a terminal away.
            quake_dismiss_on_blur: DEFAULT_QUAKE_DISMISS_ON_BLUR,
            quake_profile_id: DEFAULT_PROFILE_UNSET.to_owned(),
            quake_startup_command: String::new(),
            quake_top_gap: DEFAULT_QUAKE_TOP_GAP,
            quake_restore: DEFAULT_QUAKE_RESTORE,
            // A file being written for the first time is a machine that has not
            // been asked yet. The migration is what makes this untrue for
            // everybody who was already here.
            first_run_card: FirstRunCardV1::NotShown,
            // A profile being written for the first time has opened no page.
            web_pages_used: WebPagesUsedV1::Never,
            // A machine whose file is being written for the first time has put no window away.
            first_hide_toast: FirstHideToastV1::NotShown,
            // No account has been added.
            connectors: ConnectorsV1::default(),
            // No browser profile has been named.
            browser: BrowserV1::default(),
            signed_in_profiles_always_allowed: false,
            // Starting a program again opens that program — see `LaunchOpensV1`.
            launch_opens: LaunchOpensV1::NewWindow,
            // Option composes text, which is what the key does everywhere else
            // on the machine it is printed on (§8 Q9).
            option_sends_alt: false,
        }
    }
}

/// **What a second start of Folio opens** — `docs/DESIGN.md` §7.59.
///
/// Two answers, and the default is the first because it is the one a person arrives holding.
/// Windows Terminal's `windowingBehavior` ships `useNew` and offers `useExisting`; VS Code is the
/// other model, and a reader who wanted that model would have to be able to say so. So this row is
/// Windows Terminal's question in Folio's words, with Windows Terminal's default.
///
/// **Neither value governs how many processes there are.** A Folio is one process holding one data
/// directory whatever this says; what the two answers choose between is a window of that process
/// and a tab in one of its windows.
///
/// **Neither value is asked about a launch that means "a shell in this folder"** — Explorer's
/// entry and `folio-here.cmd` — which always opens a tab. That is not an exception to this row; it
/// is the difference between asking for Folio and asking for a terminal standing somewhere.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum LaunchOpensV1 {
    /// A window of its own, in the running process.
    #[default]
    NewWindow,
    /// A tab in the window the reader was last in.
    TabInLastWindow,
}

/// How a background picture meets a window that is not its shape —
/// `docs/DESIGN.md` §7.1.6c-4b.
///
/// Three values and not a scale factor, because each one is a different
/// sentence about what may be lost, and there is no number that interpolates
/// between "the aspect ratio" and "the edges".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum BackgroundFitV1 {
    /// The picture takes the window's shape. Nothing is cropped and the aspect
    /// ratio is whatever the window's is.
    Stretch,
    /// The picture keeps its own shape and covers the window, the overflowing
    /// edge cropped evenly on both sides. The default: it is the only one of the
    /// three that both fills the window and leaves the picture looking like
    /// itself, and it is what every desktop in this product's world calls
    /// "fill".
    #[default]
    Fill,
    /// The picture repeats at its own pixel size from the window's top-left.
    /// Nothing is scaled and nothing is cropped except by the window's edge —
    /// the answer for a texture rather than a photograph.
    Tile,
}

/// Whether the first-run card has been put up on this machine —
/// `docs/DESIGN.md` §7.56.
///
/// **Two values and not a `bool`**: the default has to be the one a migrated
/// file cannot land on by accident. A
/// `bool` named `first_run_card_shown` would read `false` out of every document
/// that predates the key, and `false` there would mean "put the card up" to
/// every reader who has been using this program for months.
///
/// **Written when the card goes up, not when it is answered.** A crash, an
/// `Alt+F4`, or a process killed while the card is on screen must not bring it
/// back: the reader saw it, and a card that reappears after being closed is a
/// card that will be closed faster the second time.
///
/// **None of the card's answers is stored here.** Explorer and agent state are
/// read from the registry and the agents' own files, and `update_check` has its
/// own field.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum FirstRunCardV1 {
    /// Never shown. The only state from which the card appears.
    #[default]
    NotShown,
    /// Put up once. Nothing shows it again, whatever the answer was.
    Shown,
}

/// **Whether a web page has ever committed in this profile** (0.4.5 ticket 60, D-64).
///
/// The one input that decides whether Folio makes a spare web controller at idle: a profile that
/// has opened a page is given one for its first page of the run, and a profile that never has pays
/// nothing — no controller, no browser processes (owner's ruling 2026-09-25, option A).
///
/// **Two values and not a `bool`, for [`FirstRunCardV1`]'s reason**: the default is the one a
/// migrated file lands on, and it has to be the one that asks for nothing.
///
/// **Written by one function, never by a row.** The first successful top-level navigation to a
/// page that is not blank writes `Used`, and so does the startup reconciliation that finds a typed
/// page record in the saved session. Nothing writes `Never` back.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum WebPagesUsedV1 {
    /// No page has committed here, as far as this profile knows.
    #[default]
    Never,
    /// A page has committed here, or the saved session holds one.
    Used,
}

/// **Whether the first put-away has been told on this machine** (0.4.10 plan row 87, part 87d;
/// ruling R12): the one notification, "Folio is still running", that the first close of the last
/// window puts on the desktop, because Windows 11 parks a new notification-area icon out of sight
/// and the first close would otherwise look like a quit.
///
/// **Two values and not a `bool`, for [`FirstRunCardV1`]'s reason**: the default is the one a
/// migrated file lands on, and it has to be the one that still owes the sentence.
///
/// **Written by one function, never by a row**: the put-away that hands the notification to the
/// desktop writes `Shown`. Nothing writes `NotShown` back.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum FirstHideToastV1 {
    /// Never shown. The only state from which the notification is raised.
    #[default]
    NotShown,
    /// Shown once. Nothing shows it again.
    Shown,
}

/// **The accounts of Folio's connectors** (v43, 0.5.0 T-05-CONNECTOR-ACCOUNTS): what Settings ▸
/// Connectors adds and removes — the mail accounts, and since v44 the calendars read from an ICS
/// address (0.5.0 T-05-ICS-READER).
///
/// **Records, never secrets.** An account's app password is kept in the system's secret store
/// (`bt_platform::secret_store`) under the key `mail:<id>`, a calendar's address under
/// `calendar:<id>`; this document holds what is needed to find them and to say which is which,
/// and nothing an agent could log in or read a calendar with.
///
/// **Read through [`ConnectorsV1::accepted`]** (Codex review of T-05-11b, P2): every document this
/// build reads — the start's, a re-read, a merge's, an import's — goes through serde, and serde
/// builds this type only from what it accepts. A record that is not well formed
/// ([`MailAccountV1::is_well_formed`]) or repeats an id is dropped, and `minted` is raised past
/// every number a record of the file carries, so a number is never handed out a second time.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "ConnectorsRead")]
pub struct ConnectorsV1 {
    /// The mail accounts, in the order they were added.
    #[serde(default)]
    pub mail: Vec<MailAccountV1>,
    /// **The calendars** (v44, 0.5.0 T-05-ICS-READER), in the order they were added.
    #[serde(default)]
    pub calendar: Vec<CalendarAccountV1>,
    /// **The last account number handed out**: a mail account's id is `m<number>` and a
    /// calendar's `c<number>`, from this one count, and a number is never handed out twice, so an
    /// id never names a second account after its first is removed (a grant names an account by
    /// its id, MCN §5).
    #[serde(default)]
    pub minted: u64,
}

/// [`ConnectorsV1`] as a file says it, before [`ConnectorsV1::accepted`].
#[derive(Deserialize)]
struct ConnectorsRead {
    #[serde(default)]
    mail: Vec<MailAccountV1>,
    #[serde(default)]
    calendar: Vec<CalendarAccountV1>,
    #[serde(default)]
    minted: u64,
}

impl From<ConnectorsRead> for ConnectorsV1 {
    fn from(read: ConnectorsRead) -> Self {
        Self {
            mail: read.mail,
            calendar: read.calendar,
            minted: read.minted,
        }
        .accepted()
    }
}

impl ConnectorsV1 {
    /// **The accounts this build accepts**: `minted` raised to the highest number any record
    /// carries, the records kept and dropped alike, and then every record dropped that is not well
    /// formed or repeats an earlier record's id.
    #[must_use]
    pub fn accepted(mut self) -> Self {
        let highest = self
            .mail
            .iter()
            .filter_map(|record| mail_account_number(&record.id))
            .chain(
                self.calendar
                    .iter()
                    .filter_map(|record| calendar_account_number(&record.id)),
            )
            .max()
            .unwrap_or(0);
        self.minted = self.minted.max(highest);
        let mut seen = std::collections::BTreeSet::new();
        self.mail
            .retain(|record| record.is_well_formed() && seen.insert(record.id.clone()));
        self.calendar
            .retain(|record| record.is_well_formed() && seen.insert(record.id.clone()));
        self
    }

    /// **The number the next account takes**: one past every number handed out, or `None` once
    /// every number has been — an add is refused then, rather than given a number an account had.
    #[must_use]
    pub fn next_number(&self) -> Option<u64> {
        self.minted.checked_add(1)
    }
}

/// **The number in a mail account's id**: `m<number>`, the number from 1 and written without a
/// leading zero, so one number has one id.
#[must_use]
pub fn mail_account_number(id: &str) -> Option<u64> {
    let digits = id.strip_prefix('m')?;
    let number: u64 = digits.parse().ok()?;
    (number > 0 && digits == number.to_string()).then_some(number)
}

/// **The number in a calendar's id**: `c<number>`, written as [`mail_account_number`] writes a
/// mail account's.
#[must_use]
pub fn calendar_account_number(id: &str) -> Option<u64> {
    let digits = id.strip_prefix('c')?;
    let number: u64 = digits.parse().ok()?;
    (number > 0 && digits == number.to_string()).then_some(number)
}

/// **A host a mail server can be reached at**: an IP address, or a DNS name — dot-separated
/// labels of letters, digits and hyphens, each 1 to 63 bytes and neither starting nor ending with
/// a hyphen, 253 bytes in all at most.
#[must_use]
pub fn is_mail_host(host: &str) -> bool {
    if host.parse::<std::net::IpAddr>().is_ok() {
        return true;
    }
    !host.is_empty()
        && host.len() <= 253
        && host.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        })
}

/// **A mail address**: `local@domain`, the local part 1 to 64 bytes with no space or control
/// character and no `@`, the domain a DNS name ([`is_mail_host`]), 254 bytes in all at most.
#[must_use]
pub fn is_mail_address(address: &str) -> bool {
    let Some((local, domain)) = address.split_once('@') else {
        return false;
    };
    address.len() <= 254
        && !local.is_empty()
        && local.len() <= 64
        && !local
            .chars()
            .any(|glyph| glyph.is_whitespace() || glyph.is_control() || glyph == '@')
        && domain.parse::<std::net::IpAddr>().is_err()
        && is_mail_host(domain)
}

/// **Where an account stands between its record and its secret** (Codex review of T-05-11b, P1):
/// the record is written before its password is kept and before its password is deleted, so a
/// start that finds one of the two pending states knows a step may not have finished, and asks
/// the secret store.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum MailAccountStateV1 {
    /// The password is kept. A record without the key is one: no build wrote another state
    /// without writing the key.
    #[default]
    Kept,
    /// The record was written and its password is being kept, or was.
    Keeping,
    /// The password was found not kept after an add that did not finish.
    NotKept,
    /// The person asked for the account to go: its password is being deleted, or was.
    Removing,
}

/// **One mail account**: IMAP and SMTP with an app password (MCN §6.1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MailAccountV1 {
    /// Folio's own id for the account, `m<number>`: the secret store's key and the grant's name
    /// for it. Never the address.
    pub id: String,
    /// The account's generation: a frozen send names it (MCN §5).
    pub generation: u64,
    /// The name the person gave it.
    pub name: String,
    /// The mail address.
    pub address: String,
    /// The login the servers take.
    pub login: String,
    /// Where mail is read.
    pub imap: MailServerV1,
    /// Where mail is sent.
    pub smtp: MailServerV1,
    /// Where the record stands with its secret.
    #[serde(default)]
    pub state: MailAccountStateV1,
}

impl MailAccountV1 {
    /// **Whether this build takes the record**: an id `m<number>`, a generation from 1, a mail
    /// address, a login with no control character, and two well-formed servers.
    #[must_use]
    pub fn is_well_formed(&self) -> bool {
        mail_account_number(&self.id).is_some()
            && self.generation > 0
            && is_mail_address(&self.address)
            && !self.login.is_empty()
            && !self.login.chars().any(char::is_control)
            && !self.name.chars().any(char::is_control)
            && self.imap.is_well_formed()
            && self.smtp.is_well_formed()
    }
}

/// **How often a calendar's feed is read again** when it is asked for (0.5.0 T-05-ICS-READER),
/// in minutes, unless its record says otherwise: a feed read less long ago than this is answered
/// from what was read, with the time it was read.
pub const DEFAULT_CALENDAR_REFRESH_MINUTES: u32 = 30;

/// The shortest and the longest refresh a calendar's record may name, in minutes: a feed is not
/// asked more than once every five minutes, nor trusted for more than a day.
pub const CALENDAR_REFRESH_RANGE: std::ops::RangeInclusive<u32> = 5..=1440;

/// **One calendar, read from an ICS address the person pasted** (v44, 0.5.0 T-05-ICS-READER;
/// MCN §6.1): Google's *Secret address in iCal format*, a published Outlook calendar, any
/// `https://` or `webcal://` feed. Read-only.
///
/// The address itself is not here: it is a secret, kept in the system's secret store under
/// `calendar:<id>`. What is here is what the Connectors page shows and what the reader needs to
/// know besides it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CalendarAccountV1 {
    /// Folio's own id for the calendar, `c<number>`: the secret store's key and the grant's name
    /// for it. Never the address.
    pub id: String,
    /// The calendar's generation (MCN §5): another address is another calendar.
    pub generation: u64,
    /// The name the person gave it.
    pub name: String,
    /// **The host the address names** (`calendar.google.com`), which the page shows so two
    /// calendars can be told apart without the address.
    pub host: String,
    /// How long a feed read is answered from before it is read again, in minutes
    /// ([`CALENDAR_REFRESH_RANGE`]).
    #[serde(default = "default_calendar_refresh")]
    pub refresh_minutes: u32,
    /// Where the record stands with its secret, in a mail account's four states.
    #[serde(default)]
    pub state: MailAccountStateV1,
}

/// [`DEFAULT_CALENDAR_REFRESH_MINUTES`], for serde.
fn default_calendar_refresh() -> u32 {
    DEFAULT_CALENDAR_REFRESH_MINUTES
}

impl CalendarAccountV1 {
    /// **Whether this build takes the record**: an id `c<number>`, a generation from 1, a host
    /// ([`is_mail_host`]: a DNS name or an IP address), a name with no control character, and a
    /// refresh inside [`CALENDAR_REFRESH_RANGE`].
    #[must_use]
    pub fn is_well_formed(&self) -> bool {
        calendar_account_number(&self.id).is_some()
            && self.generation > 0
            && is_mail_host(&self.host)
            && !self.name.chars().any(char::is_control)
            && CALENDAR_REFRESH_RANGE.contains(&self.refresh_minutes)
    }
}

/// One server of a mail account.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MailServerV1 {
    /// The host's name, which the certificate is checked against.
    pub host: String,
    /// The port.
    pub port: u16,
    /// How the port speaks TLS.
    pub security: MailSecurityV1,
}

impl MailServerV1 {
    /// A host this build can reach ([`is_mail_host`]) and a port from 1 to 65535.
    #[must_use]
    pub fn is_well_formed(&self) -> bool {
        is_mail_host(&self.host) && self.port > 0
    }
}

/// **How a mail server's port speaks TLS**: from the first byte, or after `STARTTLS`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum MailSecurityV1 {
    /// IMAP 993, SMTP 465.
    #[default]
    Implicit,
    /// IMAP 143, SMTP 587.
    StartTls,
}

/// **The person's named browser profiles** (v45, 0.5.0 T-05-BROWSER-PROFILES; the browser note
/// §2): what a page's `⌄` and Settings ▸ Connectors ▸ Browser profiles add, rename and delete.
///
/// **Records, never what a site keeps.** A profile's cookies, storage and sign-ins live in its own
/// folder, `BrowserProfiles\Named\<id>` beside the web folder of Folio's own profile, which the
/// engine writes; this document holds the id that folder is named after, the name the person gave
/// it and two flags the agents' doors read. Folio's own profile and a Blank one have no record:
/// the first is not the person's to name, and the second ends with its pane.
///
/// **Read through [`BrowserV1::accepted`]**, [`ConnectorsV1`]'s rule: a record whose id is not
/// `p<number>`, whose name is not one a reader could have typed, or whose id or name an earlier
/// record already has, is dropped where the document is read, and `minted` is raised past every
/// number a record carries.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "BrowserRead")]
pub struct BrowserV1 {
    /// The named profiles, in the order they were made.
    #[serde(default)]
    pub profiles: Vec<BrowserProfileV1>,
    /// **The last profile number handed out**: a profile's id is `p<number>`, and a number is
    /// never handed out twice, so a folder or a grant that named a deleted profile never names a
    /// later one.
    #[serde(default)]
    pub minted: u64,
    /// **The WebKit stores of deleted named profiles** (v46, 0.5.0 T-05-BROWSER-PROFILES-MACOS,
    /// Codex review item 5): written in the same file write that takes a deleted profile's record
    /// out, the last [`BROWSER_RETIRED_STORES_KEPT`] of them, so that a record naming one — a
    /// stale or restored copy of the record — is not opened again by a later Folio: WebKit would
    /// make a new, empty store under the identifier it removed. Written only where there is one.
    ///
    /// **Within two limits** (Codex's second pass, nit; the coordinator's bound): the 65th
    /// retirement lets go of the oldest, and a record naming that one opens again, on a new, empty
    /// store; and a whole older `settings.json` restored brings its own, older list with it, so a
    /// store retired after that file was written is not on it. Inside a process the store book's
    /// removed set refuses every removed store regardless.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub retired_stores: Vec<String>,
    /// **The sites the person has listed as social** (v47, 0.5.0 T-05-BROWSER-TOOLS; the browser
    /// note §6): host names, lowercase ASCII, each matching itself and every subdomain of it. On
    /// such a site, on any named profile, an agent acts only through a proposal the person
    /// answers. No row edits it in 0.5.0; the file does.
    #[serde(default = "social_sites_seed")]
    pub social_sites: Vec<String>,
}

/// **No profile, no number handed out, no store retired, and the social sites' seed.**
impl Default for BrowserV1 {
    fn default() -> Self {
        Self {
            profiles: Vec::new(),
            minted: 0,
            retired_stores: Vec::new(),
            social_sites: social_sites_seed(),
        }
    }
}

/// **The social sites a list starts with** (v47; the coordinator's ruling of 2026-12-05 — the
/// owner approves it): the sites a person is likeliest to be signed into and post on.
pub const SOCIAL_SITES_SEED: [&str; 15] = [
    "xiaohongshu.com",
    "douyin.com",
    "weibo.com",
    "zhihu.com",
    "bilibili.com",
    "x.com",
    "twitter.com",
    "facebook.com",
    "instagram.com",
    "threads.net",
    "tiktok.com",
    "youtube.com",
    "reddit.com",
    "linkedin.com",
    "mastodon.social",
];

/// [`SOCIAL_SITES_SEED`], as a list.
#[must_use]
pub fn social_sites_seed() -> Vec<String> {
    SOCIAL_SITES_SEED
        .iter()
        .map(|site| (*site).to_owned())
        .collect()
}

/// **Whether `site` is one a list may hold**: a host name of dot-separated labels of ASCII letters,
/// digits and hyphens, none empty, at least two labels — so a list entry can never be a scheme, a
/// path, a port or a whole top-level domain.
#[must_use]
pub fn is_social_site_entry(site: &str) -> bool {
    let labels: Vec<&str> = site.split('.').collect();
    site.len() <= 253
        && labels.len() >= 2
        && labels.iter().all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
        })
}

/// **How many retired stores [`BrowserV1::retired_stores`] keeps**: the newest, by the order they
/// were retired.
pub const BROWSER_RETIRED_STORES_KEPT: usize = 64;

/// [`BrowserV1`] as a file says it, before [`BrowserV1::accepted`].
#[derive(Deserialize)]
struct BrowserRead {
    #[serde(default)]
    profiles: Vec<BrowserProfileV1>,
    #[serde(default)]
    minted: u64,
    #[serde(default)]
    retired_stores: Vec<String>,
    #[serde(default = "social_sites_seed")]
    social_sites: Vec<String>,
}

impl From<BrowserRead> for BrowserV1 {
    fn from(read: BrowserRead) -> Self {
        Self {
            profiles: read.profiles,
            minted: read.minted,
            retired_stores: read.retired_stores,
            social_sites: read.social_sites,
        }
        .accepted()
    }
}

impl BrowserV1 {
    /// **The profiles this build accepts**: `minted` raised to the highest number any record
    /// carries, the records kept and dropped alike, and then every record dropped that is not well
    /// formed or repeats an earlier record's id, (letter case aside) its name, or its WebKit store.
    #[must_use]
    pub fn accepted(mut self) -> Self {
        let highest = self
            .profiles
            .iter()
            .filter_map(|record| browser_profile_number(&record.id))
            .max()
            .unwrap_or(0);
        self.minted = self.minted.max(highest);
        let mut ids = std::collections::BTreeSet::new();
        let mut names = std::collections::BTreeSet::new();
        let mut stores = std::collections::BTreeSet::new();
        self.profiles.retain(|record| {
            record.is_well_formed()
                && ids.insert(record.id.clone())
                && names.insert(record.name.to_lowercase())
                && record
                    .store
                    .as_ref()
                    .is_none_or(|store| stores.insert(store.clone()))
        });
        let mut retired = std::collections::BTreeSet::new();
        self.retired_stores
            .retain(|store| is_browser_store(store) && retired.insert(store.clone()));
        let over = self
            .retired_stores
            .len()
            .saturating_sub(BROWSER_RETIRED_STORES_KEPT);
        self.retired_stores.drain(..over);
        // A site is written as the person wrote it, read lowercased; one that is no host name
        // (`is_social_site_entry`) or repeats an earlier one is dropped.
        let mut sites = std::collections::BTreeSet::new();
        self.social_sites = std::mem::take(&mut self.social_sites)
            .into_iter()
            .map(|site| site.trim().trim_end_matches('.').to_ascii_lowercase())
            .filter(|site| is_social_site_entry(site) && sites.insert(site.clone()))
            .collect();
        self
    }

    /// **Whether `host` is on the person's list of social sites** (v47): the host itself, or a
    /// subdomain of a listed site, compared without case and without a trailing dot.
    #[must_use]
    pub fn is_social_host(&self, host: &str) -> bool {
        let host = host.trim_end_matches('.').to_ascii_lowercase();
        self.social_sites.iter().any(|site| {
            host == *site
                || host
                    .strip_suffix(site.as_str())
                    .is_some_and(|rest| rest.ends_with('.'))
        })
    }

    /// **Retire a deleted profile's store**: kept with the others, the oldest let go of past
    /// [`BROWSER_RETIRED_STORES_KEPT`]; a store already retired is not kept twice.
    pub fn retire_store(&mut self, store: String) {
        if !self.retired_stores.contains(&store) {
            self.retired_stores.push(store);
        }
        let over = self
            .retired_stores
            .len()
            .saturating_sub(BROWSER_RETIRED_STORES_KEPT);
        self.retired_stores.drain(..over);
    }

    /// **Whether `store` was a deleted profile's**: a record naming it is never opened.
    #[must_use]
    pub fn is_retired(&self, store: &str) -> bool {
        self.retired_stores.iter().any(|retired| retired == store)
    }

    /// **The number the next profile takes**: one past every number handed out, or `None` once
    /// every number has been.
    #[must_use]
    pub fn next_number(&self) -> Option<u64> {
        self.minted.checked_add(1)
    }
}

/// **One named browser profile** (the browser note §2): the person signs in once and it is kept.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BrowserProfileV1 {
    /// Folio's own id for the profile, `p<number>`: its folder's name and the grant's name for it.
    /// Never the name the person gave it, which can change.
    pub id: String,
    /// The name the person gave it.
    pub name: String,
    /// When it was made, in seconds since 1970.
    pub made: u64,
    /// When a pane last opened on it, in seconds since 1970; `0` for never.
    #[serde(default)]
    pub used: u64,
    /// **Ask before acting** (the browser note §6): an agent may read this profile's pages, and
    /// acts on them only through a proposal the person answers. The grant door (ticket 22) and the
    /// browser tools (ticket 25) read it.
    #[serde(default)]
    pub ask_before_acting: bool,
    /// **The person uses this profile for social sites** (the browser note §2, §6): marking it so
    /// turns *Ask before acting* on with it. The browser tools (ticket 25) read it.
    #[serde(default)]
    pub social: bool,
    /// Where the record stands between the file and the profile's folder.
    #[serde(default)]
    pub state: BrowserProfileStateV1,
    /// **The profile's WebKit store on macOS** (0.5.0 T-05-BROWSER-PROFILES-MACOS; the browser
    /// note §4): the identifier of its `WKWebsiteDataStore`, a UUID in lowercase canonical text
    /// ([`is_browser_store`]). WebKit keys a store by a UUID and not by a name, so Folio mints one
    /// when the profile is added, in the same write that reserves its number — the store is never
    /// opened before the file holds it — and forgets it with the record once the store is
    /// removed. Never handed out again: a removed identifier opened again is a new, empty store
    /// (measured on macOS 26.6.2, 2026-12-05). `None` on Windows, where the profile's folder is
    /// named after its id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub store: Option<String>,
}

/// **Where a named browser profile stands between its record and its folder** (Codex review of
/// T-05-BROWSER-PROFILES, P1): the record is written before the profile's folder is first opened
/// and before it is removed, so a number is never opened on until the file holds it, and a start
/// that finds a profile `Removing` removes its folder again before the record goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum BrowserProfileStateV1 {
    /// In use: offered in a page's list. A record without the key is one: no build wrote another
    /// state without writing the key.
    #[default]
    Ready,
    /// Written, and not yet known to be in the file: its number is reserved, and nothing opens on
    /// it until the file holds it.
    Reserving,
    /// The person deleted it: nothing opens on it, and its folder is being removed, or was. The
    /// record goes once the folder has.
    Removing,
}

impl BrowserProfileV1 {
    /// **Whether this build takes the record**: an id `p<number>` and a well-formed name.
    #[must_use]
    pub fn is_well_formed(&self) -> bool {
        browser_profile_number(&self.id).is_some()
            && is_browser_profile_name(&self.name)
            && self.store.as_deref().is_none_or(is_browser_store)
    }
}

/// **Text that names a profile's WebKit store** ([`BrowserProfileV1::store`]): a UUID in lowercase
/// canonical form, `8-4-4-4-12` hexadecimal digits, and not the nil UUID — WebKit refuses that one
/// (its header: "Throws exception if identifier is 0"). One spelling per store, so two records that
/// name one store are seen to.
#[must_use]
pub fn is_browser_store(text: &str) -> bool {
    let groups: Vec<&str> = text.split('-').collect();
    groups.iter().map(|group| group.len()).eq([8, 4, 4, 4, 12])
        && groups.iter().all(|group| {
            group
                .bytes()
                .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
        })
        && text.bytes().any(|byte| byte != b'0' && byte != b'-')
}

/// **The number in a browser profile's id**: `p<number>`, the number from 1 and written without a
/// leading zero, so one number has one id — and an id is always one plain folder name.
#[must_use]
pub fn browser_profile_number(id: &str) -> Option<u64> {
    let digits = id.strip_prefix('p')?;
    let number: u64 = digits.parse().ok()?;
    (number > 0 && digits == number.to_string()).then_some(number)
}

/// The longest name a browser profile takes, in characters.
pub const BROWSER_PROFILE_NAME_MAX: usize = 64;

/// **A name a browser profile can have**: 1 to [`BROWSER_PROFILE_NAME_MAX`] characters, no
/// control character, and no space at either end.
#[must_use]
pub fn is_browser_profile_name(name: &str) -> bool {
    !name.is_empty()
        && name.chars().count() <= BROWSER_PROFILE_NAME_MAX
        && name.trim() == name
        && !name.chars().any(char::is_control)
}

/// Which language the interface is written in — `docs/DESIGN.md` §7.1.6c-3.
///
/// Three values, of which one is not a language: `System` is the answer "ask the
/// operating system", stored as itself so that it goes on meaning that. The two
/// named ones are the two columns `bt_app::i18n`'s table has; a third language
/// is a fourth variant here and a third literal per arm there.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum LanguageV1 {
    #[default]
    System,
    English,
    Chinese,
}

/// Which way a direction-less split cuts — `docs/DESIGN.md` §7.1.6.
///
/// Three values and not two plus a boolean, because `Auto` is not "no choice":
/// it is a rule (cut across the pane's longer side, so both halves come out as
/// square as the pane allows) and it is the one Windows Terminal's
/// `duplicatePane` takes by default. A user who picks `Right` is turning that
/// rule off, not declining to answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum SplitDirectionV1 {
    /// Across the pane's longer side.
    #[default]
    Auto,
    /// Always side by side, the new pane on the right.
    Right,
    /// Always stacked, the new pane below.
    Down,
}

/// Which engine a web preview's address field hands a non-address to —
/// `docs/DESIGN.md` §7.7 ②.
///
/// **Three names rather than a template.** A URL template in a settings file is
/// a string a person can put anything into, and the thing on the other end of it
/// is a browser engine — which is precisely the shape §3's URL policy spends
/// three pages refusing. So the file carries a *name*, this build carries the
/// three addresses, and the composed URL goes out through `webnav::address_bar`
/// exactly as a typed one does.
///
/// **DuckDuckGo is the default**, and the argument is the address field's own
/// job: what a reader types is what they get. It is the one of the three that
/// needs no account and no cookie to answer, and that returns the same page in
/// every region — so an address somebody reads out of this window is an address
/// somebody else can retype. The other two are here because a person who has an
/// account with one of them is not being asked to give it up.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum SearchEngineV1 {
    #[default]
    DuckDuckGo,
    Bing,
    Google,
}

/// The contrast floor a terminal cell's ink is held to against its own paper — `docs/DESIGN.md`
/// §2.6.
///
/// Four values, and they are Windows Terminal's four to the letter (`Off`, `2:1`, `3:1`,
/// `4.5:1`) because this is one of the few rows where a user arriving from that product carries
/// a number in their head: somebody who has typed `"experimental.minimumContrastRatio": 4.5`
/// means the WCAG AA text ratio, and a Folio that offered `4:1` beside it would be asking them
/// to re-derive an answer they already have. The three ratios are the accessibility bars
/// themselves — 3:1 is WCAG AA for large text and for non-text objects, 4.5:1 is AA for body
/// text, and 2:1 is below both on purpose: it is the "just make it visible" rung, for a reader
/// who wants their scheme back the moment it stops being invisible rather than made compliant.
///
/// Named `Ratio45` rather than `Ratio4_5` because these are wire values (§2's PascalCase
/// pin), and a variant with an underscore in it would be a key with an underscore in it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum MinimumContrastV1 {
    /// Every colour drawn as the program asked for it.
    #[default]
    Off,
    /// 2:1 — visible, and no claim beyond that.
    Ratio2,
    /// 3:1 — WCAG AA for large text and non-text objects.
    Ratio3,
    /// 4.5:1 — WCAG AA for body text.
    Ratio45,
}

/// **Which colour scheme a web pane asks its page for** — the `prefers-color-scheme` the engine
/// reports (owner's ruling 2026-09-21, 0.4.4 ticket 09).
///
/// Three values and not a switch, because none of them is the absence of another: `FollowTheme`
/// reads Folio's light or dark at the moment it is asked, and the other two pin one. What a page
/// does with the answer is the page's: a site with no dark style looks the same under all three,
/// and nothing here forces one on it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum WebColorSchemeV1 {
    /// Light while Folio's ground is light, dark while it is dark.
    #[default]
    FollowTheme,
    /// Always light.
    Light,
    /// Always dark.
    Dark,
}

/// `docs/DESIGN.md` §7.1.6: "主题 System/Light/Dark 跟随系统".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ThemeModeV1 {
    #[default]
    System,
    Light,
    Dark,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_is_system_theme_at_current_version() {
        let defaults = SettingsV1::default();
        assert_eq!(defaults.schema_version, SETTINGS_SCHEMA_VERSION);
        assert_eq!(defaults.theme_mode, ThemeModeV1::System);
    }

    /// PIN — a settings file that has never been asked about profiles names no
    /// profile, and says so with an id rather than with a number.
    ///
    /// The number is the trap this pins shut: the mock-up stores an *index*, and
    /// an index is the one spelling that survives a round trip while quietly
    /// changing meaning the day the profile table gains a row above it.
    #[test]
    fn the_default_profile_is_unchosen_and_spelled_as_an_id() {
        let defaults = SettingsV1::default();
        assert_eq!(defaults.default_profile, DEFAULT_PROFILE_UNSET);
        let wire = serde_json::to_value(&defaults).unwrap();
        assert_eq!(wire["default_profile"], serde_json::Value::from(""));
        assert!(
            wire["default_profile"].is_string(),
            "a profile is named, never numbered"
        );
    }

    /// PIN — a settings file that has never been asked which way a split goes
    /// answers `Auto`, and says so with a word rather than with a number.
    ///
    /// Both halves matter. `Auto` because it is what every direction-less split
    /// did before the setting existed, and a default that changed behaviour on
    /// upgrade would be the setting announcing itself by breaking a habit; a word
    /// because an ordinal would go on meaning `Right` the day a fourth direction
    /// is inserted above it — the same trap `default_profile` is pinned against
    /// one test up.
    #[test]
    fn a_split_with_no_direction_of_its_own_defaults_to_the_longer_edge() {
        let defaults = SettingsV1::default();
        assert_eq!(defaults.split_direction, SplitDirectionV1::Auto);
        assert_eq!(defaults.search_engine, SearchEngineV1::DuckDuckGo);
        let wire = serde_json::to_value(&defaults).unwrap();
        assert_eq!(wire["split_direction"], serde_json::Value::from("Auto"));
    }

    /// PIN — a settings file that has never been asked which language to speak
    /// answers `System`, and says so with a word.
    ///
    /// `System` because it is the answer every user got before the question
    /// existed — a machine's Windows is the only thing that has ever decided
    /// this — and a word for `default_profile`'s reason one test up: an ordinal
    /// would go on meaning `English` the day a language is inserted above it.
    #[test]
    fn a_settings_file_that_was_never_asked_follows_the_operating_system() {
        let defaults = SettingsV1::default();
        assert_eq!(defaults.language, LanguageV1::System);
        let wire = serde_json::to_value(&defaults).unwrap();
        assert_eq!(wire["language"], serde_json::Value::from("System"));
    }

    /// PIN — every language survives a round trip, which is the whole of what
    /// this field owes a reader.
    #[test]
    fn every_language_survives_a_round_trip_through_the_file() {
        for language in [LanguageV1::System, LanguageV1::English, LanguageV1::Chinese] {
            let settings = SettingsV1 {
                language,
                ..SettingsV1::default()
            };
            let text = serde_json::to_string(&settings).unwrap();
            let read: SettingsV1 = serde_json::from_str(&text).unwrap();
            assert_eq!(read.language, language);
            assert_eq!(read, settings);
        }
    }

    /// PIN — the round trip, which is the whole of what this field owes a reader:
    /// what was chosen is what comes back.
    #[test]
    fn every_split_direction_survives_a_round_trip_through_the_file() {
        for direction in [
            SplitDirectionV1::Auto,
            SplitDirectionV1::Right,
            SplitDirectionV1::Down,
        ] {
            let settings = SettingsV1 {
                split_direction: direction,
                ..SettingsV1::default()
            };
            let text = serde_json::to_string(&settings).unwrap();
            let read: SettingsV1 = serde_json::from_str(&text).unwrap();
            assert_eq!(read.split_direction, direction);
            assert_eq!(read, settings);
        }
    }

    /// PIN — a settings file that has never been asked which face to draw the
    /// grid in names no family, and says so with the empty string rather than
    /// with `"Consolas"`.
    ///
    /// The named default is the trap. `"Consolas"` on disk is indistinguishable
    /// from a user who opened the list and picked Consolas out of it, so the day
    /// the build's default face moves, every file ever written pins the old one
    /// — and this crate would be asserting that a particular family exists on a
    /// machine it knows nothing about. It is `default_profile`'s ruling, and the
    /// same empty string carries it.
    #[test]
    fn the_default_terminal_fonts_are_unnamed_and_sixteen_logical_pixels() {
        let defaults = SettingsV1::default();
        assert_eq!(defaults.terminal_font_family, DEFAULT_TERMINAL_FONT_FAMILY);
        assert_eq!(
            defaults.terminal_cjk_font_family,
            DEFAULT_TERMINAL_CJK_FONT_FAMILY
        );
        assert_eq!(defaults.terminal_font_size, DEFAULT_TERMINAL_FONT_SIZE);
        assert_eq!(
            DEFAULT_TERMINAL_FONT_SIZE, 16,
            "16 logical pixels is what `bt_render::BASE_FONT_SIZE_LOGICAL_PX` has \
             been since the first frame; the row writes that answer down rather \
             than changing it"
        );
        let wire = serde_json::to_value(&defaults).unwrap();
        assert_eq!(wire["terminal_font_family"], serde_json::Value::from(""));
        assert_eq!(
            wire["terminal_cjk_font_family"],
            serde_json::Value::from("")
        );
        assert!(
            wire["terminal_font_family"].is_string(),
            "a family is named, never numbered — an index into a machine's font \
             list means a different face on the next machine"
        );
        assert_eq!(wire["terminal_font_size"], serde_json::Value::from(16));
    }

    /// RED (T-INTEGRATION-INJECT-2-BUILD) — **the retired invitation key is read past and never
    /// written**: a file carrying `psreadline_invite` at each of the four values an earlier
    /// build wrote loads whole, every other field as written, and the file written back from it
    /// carries no such key (a settings key retired the way `powershell_integration_offer` was).
    ///
    /// MUTATION: give `SettingsV1` `#[serde(deny_unknown_fields)]` — the old files do not load.
    #[test]
    fn the_retired_psreadline_invitation_key_loads_and_is_not_written_back() {
        let written = serde_json::to_value(SettingsV1::default()).unwrap();
        assert!(written.get("psreadline_invite").is_none(), "not written");
        for state in ["NotAsked", "Declined", "Installed", "Dismissed"] {
            let mut old = serde_json::to_value(SettingsV1 {
                terminal_font_size: 18,
                ..SettingsV1::default()
            })
            .unwrap();
            old["psreadline_invite"] = serde_json::Value::from(state);
            let read: SettingsV1 = serde_json::from_value(old)
                .unwrap_or_else(|error| panic!("a file with {state} loads: {error}"));
            assert_eq!(read.terminal_font_size, 18, "{state}: the rest is read");
            let again = serde_json::to_value(&read).unwrap();
            assert!(
                again.get("psreadline_invite").is_none(),
                "{state}: not written back"
            );
        }
    }

    /// PIN — a named family and a chosen size survive a round trip, including a
    /// size this build's own list does not offer.
    ///
    /// The odd size is the half worth pinning: a file written by a newer build
    /// may name 17, and this crate's job is to hand it back unchanged rather
    /// than to snap it onto a list it does not own. Clamping here would be the
    /// persistence layer holding an opinion about the row's options.
    #[test]
    fn a_chosen_family_and_size_survive_a_round_trip_including_an_unlisted_size() {
        for (family, cjk_family, size) in [
            ("Cascadia Mono", "Microsoft YaHei UI", 14u8),
            ("MS Gothic", "DengXian", 24),
            ("Consolas", "SimSun", 17),
            ("", "", 10),
        ] {
            let settings = SettingsV1 {
                terminal_font_family: family.to_owned(),
                terminal_cjk_font_family: cjk_family.to_owned(),
                terminal_font_size: size,
                ..SettingsV1::default()
            };
            let text = serde_json::to_string(&settings).unwrap();
            let read: SettingsV1 = serde_json::from_str(&text).unwrap();
            assert_eq!(read.terminal_font_family, family);
            assert_eq!(read.terminal_cjk_font_family, cjk_family);
            assert_eq!(read.terminal_font_size, size);
            assert_eq!(read, settings);
        }
    }

    /// PIN — a settings file that has never been asked which palette to paint
    /// the grid in names neither scheme, and says so with two empty strings
    /// rather than with this build's two default names.
    ///
    /// It is the font row's ruling one field over, and the trap is the same one
    /// wearing a different hat. `"Folio Dark"` on disk is indistinguishable from
    /// a user who opened the list and picked Folio Dark, so the day the built-in
    /// default palette is renamed, retired or improved, every file ever written
    /// pins the old name and the user never sees the new one. The pair is also
    /// pinned as a *pair*: a default that filled in only one side would leave
    /// the other to be guessed, which is the thing having two fields exists to
    /// prevent.
    #[test]
    fn the_default_schemes_are_unnamed_on_both_sides_of_the_theme() {
        let defaults = SettingsV1::default();
        assert_eq!(defaults.light_scheme, DEFAULT_LIGHT_SCHEME);
        assert_eq!(defaults.dark_scheme, DEFAULT_DARK_SCHEME);
        assert_eq!(
            DEFAULT_LIGHT_SCHEME, "",
            "an unnamed scheme means `this build's default palette`, which every \
             reader already handles because a named scheme may equally have been \
             deleted since"
        );
        assert_eq!(DEFAULT_DARK_SCHEME, "");
        let wire = serde_json::to_value(&defaults).unwrap();
        assert_eq!(wire["light_scheme"], serde_json::Value::from(""));
        assert_eq!(wire["dark_scheme"], serde_json::Value::from(""));
        assert!(
            wire["light_scheme"].is_string() && wire["dark_scheme"].is_string(),
            "a scheme is named, never numbered — an index into a list that is part \
             built-in and part user-supplied means a different palette the moment \
             either half changes"
        );
    }

    /// PIN — a chosen pair survives a round trip, including a name this build
    /// has never heard of and a pair that names one side only.
    ///
    /// Both of the odd cases are the point. A scheme this build cannot resolve
    /// is the ordinary case rather than corruption — deleted, renamed, or
    /// written by a newer build — and this crate's job is to hand the name back
    /// unchanged rather than to correct it against a table it does not own. And
    /// a file that names a dark scheme while leaving Light unset is a user who
    /// has only ever run dark; the empty side must stay empty rather than being
    /// helpfully filled in with the other one.
    #[test]
    fn a_chosen_pair_of_schemes_survives_a_round_trip_including_unknown_names() {
        for (light, dark) in [
            ("Solarized Light", "Solarized Dark"),
            ("", "Nord"),
            ("Folio Light", ""),
            ("a-scheme-this-build-never-heard-of", "Gruvbox Dark"),
            ("", ""),
        ] {
            let settings = SettingsV1 {
                light_scheme: light.to_owned(),
                dark_scheme: dark.to_owned(),
                ..SettingsV1::default()
            };
            let text = serde_json::to_string(&settings).unwrap();
            let read: SettingsV1 = serde_json::from_str(&text).unwrap();
            assert_eq!(read.light_scheme, light);
            assert_eq!(read.dark_scheme, dark);
            assert_eq!(read, settings);
        }
    }

    #[test]
    fn wire_values_match_spec_pascal_case() {
        assert_eq!(
            serde_json::to_string(&ThemeModeV1::System).unwrap(),
            "\"System\""
        );
        assert_eq!(
            serde_json::to_string(&ThemeModeV1::Light).unwrap(),
            "\"Light\""
        );
        assert_eq!(
            serde_json::to_string(&ThemeModeV1::Dark).unwrap(),
            "\"Dark\""
        );
        assert_eq!(
            serde_json::to_string(&BackgroundFitV1::Stretch).unwrap(),
            "\"Stretch\""
        );
        assert_eq!(
            serde_json::to_string(&BackgroundFitV1::Fill).unwrap(),
            "\"Fill\""
        );
        assert_eq!(
            serde_json::to_string(&BackgroundFitV1::Tile).unwrap(),
            "\"Tile\""
        );
    }

    /// PIN — a file that has never been asked about its ground reads as the
    /// ground every build before v10 drew.
    ///
    /// Five of the six are that behaviour recorded. The sixth, `background_fit`,
    /// is the one genuine choice, and it is unreachable until a picture is
    /// named — which is why it is allowed to be a real answer rather than an
    /// empty one, unlike the scheme and family fields above.
    #[test]
    fn a_settings_file_that_was_never_asked_draws_no_picture_on_an_opaque_ground() {
        let defaults = SettingsV1::default();
        assert_eq!(defaults.background_image, DEFAULT_BACKGROUND_IMAGE);
        assert_eq!(
            defaults.background_image, "",
            "an unnamed picture, for the reason a wallpaper differs from a \
             palette: there is no built-in one to fall back to"
        );
        assert_eq!(defaults.background_fit, BackgroundFitV1::Fill);
        assert_eq!(defaults.background_image_opacity, 100);
        assert_eq!(defaults.background_opacity, 100);
        assert!(!defaults.acrylic);
        assert!(!defaults.always_on_top);
        const {
            assert!(
                MINIMUM_BACKGROUND_OPACITY < DEFAULT_BACKGROUND_OPACITY,
                "the floor has to be under the default or the default is the floor"
            );
        }
    }

    /// PIN — every fit survives a round trip, and so does a ground whose four
    /// numbers are all off their defaults.
    ///
    /// The percentages are `u8` rather than `f32` and this is where that is
    /// worth something: `65` written is `65` read, on every machine, with no
    /// question about which of two neighbouring floats the file happened to
    /// carry. It is also what keeps [`SettingsV1`]'s `Eq`, which is how a
    /// settings write that moved nothing costs nothing.
    #[test]
    fn every_background_fit_survives_a_round_trip_with_its_ground() {
        for fit in [
            BackgroundFitV1::Stretch,
            BackgroundFitV1::Fill,
            BackgroundFitV1::Tile,
        ] {
            let settings = SettingsV1 {
                background_image: r"C:\Users\me\Pictures\ridge line.jpg".to_owned(),
                background_fit: fit,
                background_image_opacity: 45,
                background_opacity: 65,
                acrylic: true,
                always_on_top: true,
                ..SettingsV1::default()
            };
            let text = serde_json::to_string(&settings).unwrap();
            let read: SettingsV1 = serde_json::from_str(&text).unwrap();
            assert_eq!(read.background_fit, fit);
            assert_eq!(
                read.background_image,
                r"C:\Users\me\Pictures\ridge line.jpg"
            );
            assert_eq!(read.background_image_opacity, 45);
            assert_eq!(read.background_opacity, 65);
            assert!(read.acrylic);
            assert!(read.always_on_top);
            assert_eq!(read, settings);
        }
    }

    /// PIN — a percentage this crate cannot vouch for still round-trips.
    ///
    /// A hand-edited file may say 7 where the floor is 30, and this crate is not
    /// the place that argues with it: the same ruling `light_scheme` gets for a
    /// palette name nothing answers to (§5.4 逐叶降级). Clamping here would mean
    /// a file quietly rewritten on the first launch that read it, and the person
    /// who typed 7 would never learn that anything had happened.
    #[test]
    fn a_ground_opacity_under_the_floor_is_stored_as_written_and_argued_with_elsewhere() {
        let settings = SettingsV1 {
            background_opacity: 7,
            background_image_opacity: 200,
            ..SettingsV1::default()
        };
        let text = serde_json::to_string(&settings).unwrap();
        let read: SettingsV1 = serde_json::from_str(&text).unwrap();
        assert_eq!(read.background_opacity, 7);
        assert_eq!(read.background_image_opacity, 200);
    }

    /// A mail account record with id `id`, well formed.
    fn mail_account(id: &str) -> MailAccountV1 {
        MailAccountV1 {
            id: id.to_owned(),
            generation: 1,
            name: "Work".to_owned(),
            address: "someone@example.com".to_owned(),
            login: "someone@example.com".to_owned(),
            imap: MailServerV1 {
                host: "imap.example.com".to_owned(),
                port: 993,
                security: MailSecurityV1::Implicit,
            },
            smtp: MailServerV1 {
                host: "smtp.example.com".to_owned(),
                port: 587,
                security: MailSecurityV1::StartTls,
            },
            state: MailAccountStateV1::Kept,
        }
    }

    /// RED (0.5.0 T-05-CONNECTOR-ACCOUNTS; Codex review of T-05-11b, P2) — **a file's accounts are
    /// accepted only well formed and once each, and `minted` is never behind a record's number**:
    /// a port 0, a host that is no DNS name or IP address, an address that is not one, an id that
    /// is not `m<number>` and a repeated id are each dropped where the document is read, and a
    /// file whose `minted` is behind its records (or missing) reads with `minted` at the highest
    /// number any record carried — so the next add never takes an id a record had.
    ///
    /// MUTATION: drop the `#[serde(from = …)]` — the port 0 and the repeat read, and the next add
    /// reuses `m7`.
    #[test]
    fn a_files_mail_accounts_are_accepted_well_formed_once_each_and_never_behind_minted() {
        let mut port_zero = mail_account("m2");
        port_zero.smtp.port = 0;
        let mut slash_host = mail_account("m3");
        slash_host.imap.host = "/".to_owned();
        let mut not_an_address = mail_account("m4");
        not_an_address.address = "not-an-address".to_owned();
        let bad_id = mail_account("m05");
        let mut repeat = mail_account("m1");
        repeat.name = "Second".to_owned();
        let mut ip_host = mail_account("m6");
        ip_host.imap.host = "192.0.2.7".to_owned();
        ip_host.smtp.host = "::1".to_owned();
        let mut value = serde_json::to_value(SettingsV1::default()).unwrap();
        value["connectors"] = serde_json::json!({
            "mail": [
                mail_account("m1"), port_zero, slash_host, not_an_address, bad_id, repeat,
                ip_host, mail_account("m7"),
            ],
        });
        let read: SettingsV1 = serde_json::from_value(value).unwrap();
        let ids: Vec<&str> = read
            .connectors
            .mail
            .iter()
            .map(|record| record.id.as_str())
            .collect();
        assert_eq!(ids, ["m1", "m6", "m7"]);
        assert_eq!(
            read.connectors.mail[0].name, "Work",
            "the first of a repeated id stands"
        );
        assert_eq!(
            read.connectors.minted, 7,
            "minted is raised past every record's number"
        );
        assert_eq!(read.connectors.next_number(), Some(8));
        let exhausted = ConnectorsV1 {
            mail: Vec::new(),
            calendar: Vec::new(),
            minted: u64::MAX,
        };
        assert_eq!(
            exhausted.next_number(),
            None,
            "an add is refused, not given a used number"
        );

        for (host, accepted) in [
            ("imap.example.com", true),
            ("localhost", true),
            ("xn--bcher-kva.example", true),
            ("::1", true),
            ("", false),
            ("/", false),
            ("imap..example.com", false),
            ("-imap.example.com", false),
            ("imap_mail.example.com", false),
            ("imap example.com", false),
        ] {
            assert_eq!(is_mail_host(host), accepted, "{host:?}");
        }
        for (address, accepted) in [
            ("someone@example.com", true),
            ("first.last+tag@example.com", true),
            ("not-an-address", false),
            ("@example.com", false),
            ("someone@", false),
            ("some one@example.com", false),
            ("a@b@example.com", false),
            ("someone@192.0.2.7", false),
        ] {
            assert_eq!(is_mail_address(address), accepted, "{address:?}");
        }
        assert_eq!(mail_account_number("m12"), Some(12));
        for id in ["m0", "m012", "x1", "m", "m-1"] {
            assert_eq!(mail_account_number(id), None, "{id:?}");
        }
    }

    /// A record from before the state was written reads as `Kept`: only an add or a removal of
    /// this build writes another state, and it writes it before the secret moves.
    #[test]
    fn a_mail_account_without_a_state_reads_as_kept() {
        let mut value = serde_json::to_value(mail_account("m1")).unwrap();
        value.as_object_mut().unwrap().remove("state");
        let read: MailAccountV1 = serde_json::from_value(value).unwrap();
        assert_eq!(read.state, MailAccountStateV1::Kept);
    }

    /// A named browser profile as the tests write one.
    fn browser_profile(id: &str, name: &str) -> BrowserProfileV1 {
        BrowserProfileV1 {
            id: id.to_owned(),
            name: name.to_owned(),
            made: 1_764_800_000,
            used: 0,
            ask_before_acting: false,
            social: false,
            state: BrowserProfileStateV1::Ready,
            store: None,
        }
    }

    /// RED (Codex review of T-05-BROWSER-PROFILES, P1) — **a profile's state is written and read
    /// back, and a record without one reads as `Ready`**: a reservation and a removal survive a
    /// restart as what they were, so a start knows which step may not have finished.
    ///
    /// MUTATION: `#[serde(skip)]` on `state` — a `Removing` record reads back `Ready`, and its
    /// folder is opened on again.
    #[test]
    fn a_browser_profiles_state_survives_the_file_and_defaults_to_ready() {
        for state in [
            BrowserProfileStateV1::Ready,
            BrowserProfileStateV1::Reserving,
            BrowserProfileStateV1::Removing,
        ] {
            let record = BrowserProfileV1 {
                state,
                ..browser_profile("p3", "work")
            };
            let read: BrowserProfileV1 =
                serde_json::from_value(serde_json::to_value(&record).unwrap()).unwrap();
            assert_eq!(read.state, state);
        }
        let mut value = serde_json::to_value(browser_profile("p3", "work")).unwrap();
        value.as_object_mut().unwrap().remove("state");
        let read: BrowserProfileV1 = serde_json::from_value(value).unwrap();
        assert_eq!(read.state, BrowserProfileStateV1::Ready);
    }

    /// RED (0.5.0 T-05-BROWSER-PROFILES) — **a file's browser profiles are accepted well formed and
    /// once each, by id and by name, and `minted` is never behind a record's number**: an id that is
    /// not `p<number>` (a path, a leading zero), an empty or padded name, a repeated id and a name
    /// another record has in other letter case are each dropped where the document is read — so no
    /// record can name a folder outside `BrowserProfiles\Named`, and two rows never read alike.
    ///
    /// MUTATION: drop the `#[serde(from = …)]` — the path-shaped id reads, and the next profile
    /// reuses `p7`.
    #[test]
    fn a_files_browser_profiles_are_accepted_well_formed_once_each_and_never_behind_minted() {
        let mut value = serde_json::to_value(SettingsV1::default()).unwrap();
        value["browser"] = serde_json::json!({
            "profiles": [
                browser_profile("p1", "school Canvas"),
                browser_profile(r"..\..\Desktop", "Escape"),
                browser_profile("p05", "Leading zero"),
                browser_profile("p2", ""),
                browser_profile("p3", " padded"),
                browser_profile("p1", "Repeated id"),
                browser_profile("p4", "SCHOOL canvas"),
                browser_profile("p7", "my Xiaohongshu"),
            ],
        });
        let read: SettingsV1 = serde_json::from_value(value).unwrap();
        let ids: Vec<&str> = read
            .browser
            .profiles
            .iter()
            .map(|record| record.id.as_str())
            .collect();
        assert_eq!(ids, ["p1", "p7"]);
        assert_eq!(read.browser.profiles[0].name, "school Canvas");
        assert_eq!(
            read.browser.minted, 7,
            "minted is raised past every record's number"
        );
        assert_eq!(read.browser.next_number(), Some(8));
        let exhausted = BrowserV1 {
            profiles: Vec::new(),
            minted: u64::MAX,
            retired_stores: Vec::new(),
            social_sites: Vec::new(),
        };
        assert_eq!(exhausted.next_number(), None);
    }

    /// RED (0.5.0 T-05-BROWSER-PROFILES-MACOS) — **a profile's WebKit store survives the file,
    /// and a file's stores are accepted only as one spelling of a real UUID, once each**: the
    /// identifier is what a named profile's pages open on macOS, so a store the file forgot would
    /// open the profile on a new, empty store; a malformed one, the nil UUID (WebKit throws on it)
    /// or one an earlier record already names (two profiles over one store) drops the record. A
    /// record without one writes no key.
    ///
    /// MUTATION: drop the store check from `accepted` — the second record naming the first's
    /// store reads, and two profiles share one store.
    #[test]
    fn a_profiles_store_survives_the_file_and_is_accepted_once_and_well_formed() {
        let uuid = "6f1c2a3b-4d5e-4f60-8a7b-9c0d1e2f3a4b";
        let with = |id: &str, name: &str, store: &str| BrowserProfileV1 {
            store: Some(store.to_owned()),
            ..browser_profile(id, name)
        };
        let settings = SettingsV1 {
            browser: BrowserV1 {
                profiles: vec![with("p1", "work", uuid), browser_profile("p2", "home")],
                minted: 2,
                retired_stores: vec![String::from("0b6e8f2a-1c3d-4e5f-9a8b-7c6d5e4f3a2b")],
                social_sites: social_sites_seed(),
            },
            ..SettingsV1::default()
        };
        let text = serde_json::to_string(&settings).unwrap();
        let read: SettingsV1 = serde_json::from_str(&text).unwrap();
        assert_eq!(read.browser.profiles[0].store.as_deref(), Some(uuid));
        let value = serde_json::to_value(browser_profile("p2", "home")).unwrap();
        assert!(value.get("store").is_none(), "no store, no key");

        let mut value = serde_json::to_value(SettingsV1::default()).unwrap();
        value["browser"] = serde_json::json!({
            "profiles": [
                with("p1", "work", uuid),
                with("p2", "Same store", uuid),
                with("p3", "Upper case", "6F1C2A3B-4D5E-4F60-8A7B-9C0D1E2F3A4C"),
                with("p4", "Nil", "00000000-0000-0000-0000-000000000000"),
                with("p5", "Short", "6f1c2a3b-4d5e-4f60-8a7b"),
                with("p6", "Path", "../../Library"),
                with("p7", "Other store", "0b6e8f2a-1c3d-4e5f-9a8b-7c6d5e4f3a2b"),
            ],
            "minted": 7,
        });
        let read: SettingsV1 = serde_json::from_value(value).unwrap();
        let ids: Vec<&str> = read
            .browser
            .profiles
            .iter()
            .map(|record| record.id.as_str())
            .collect();
        assert_eq!(ids, ["p1", "p7"]);
        assert_eq!(read.browser.minted, 7);
        assert!(is_browser_store(uuid));
        assert!(!is_browser_store(""));
    }

    /// RED (0.5.0 T-05-BROWSER-PROFILES-MACOS, Codex review item 5) — **a deleted profile's store
    /// is kept retired in the file, the newest 64, each once and only as a real UUID**: the list
    /// survives a write and a read, a malformed or repeated entry is dropped where it is read, and
    /// past the bound the oldest goes first.
    ///
    /// MUTATION: `#[serde(skip)]` on `retired_stores` — a later Folio forgets every retirement.
    #[test]
    fn a_deleted_profiles_store_stays_retired_in_the_file_within_its_bound() {
        let uuid = |n: usize| format!("6f1c2a3b-4d5e-4f60-8a7b-{n:012x}");
        let mut browser = BrowserV1::default();
        browser.retire_store(uuid(1));
        browser.retire_store(uuid(1));
        assert_eq!(browser.retired_stores, [uuid(1)]);
        let settings = SettingsV1 {
            browser: browser.clone(),
            ..SettingsV1::default()
        };
        let read: SettingsV1 =
            serde_json::from_str(&serde_json::to_string(&settings).unwrap()).unwrap();
        assert!(read.browser.is_retired(&uuid(1)));
        assert!(!read.browser.is_retired(&uuid(2)));
        let mut value = serde_json::to_value(SettingsV1::default()).unwrap();
        value["browser"] = serde_json::json!({
            "profiles": [],
            "minted": 0,
            "retired_stores": [uuid(1), "not a store", uuid(1), uuid(2)],
        });
        let read: SettingsV1 = serde_json::from_value(value).unwrap();
        assert_eq!(read.browser.retired_stores, [uuid(1), uuid(2)]);
        for n in 3..=BROWSER_RETIRED_STORES_KEPT + 5 {
            browser.retire_store(uuid(n));
        }
        assert_eq!(browser.retired_stores.len(), BROWSER_RETIRED_STORES_KEPT);
        assert!(!browser.is_retired(&uuid(1)), "the oldest goes first");
        assert!(browser.is_retired(&uuid(BROWSER_RETIRED_STORES_KEPT + 5)));
    }

    /// RED (0.5.0 T-05-BROWSER-PROFILES) — **both of a profile's flags survive the file**: *Ask
    /// before acting* and *Social sites* are what the grant door and the browser tools read, so a
    /// flag the file forgot would be an agent acting freely on a profile the person marked.
    ///
    /// MUTATION: `#[serde(skip)]` on `social` (plant P4) — the round trip reads it `false`.
    #[test]
    fn a_profiles_two_flags_and_its_times_survive_the_file() {
        let mut marked = browser_profile("p3", "my Xiaohongshu");
        marked.ask_before_acting = true;
        marked.social = true;
        marked.used = 1_764_900_000;
        let settings = SettingsV1 {
            browser: BrowserV1 {
                profiles: vec![marked.clone(), browser_profile("p4", "school Canvas")],
                minted: 4,
                retired_stores: Vec::new(),
                social_sites: social_sites_seed(),
            },
            ..SettingsV1::default()
        };
        let text = serde_json::to_string(&settings).unwrap();
        let read: SettingsV1 = serde_json::from_str(&text).unwrap();
        assert_eq!(read.browser, settings.browser);
        assert!(read.browser.profiles[0].social, "the social mark is kept");
        assert!(read.browser.profiles[0].ask_before_acting);
        let mut value = serde_json::to_value(&marked).unwrap();
        for key in ["used", "ask_before_acting", "social"] {
            value.as_object_mut().unwrap().remove(key);
        }
        let bare: BrowserProfileV1 = serde_json::from_value(value).unwrap();
        assert_eq!(
            (bare.used, bare.ask_before_acting, bare.social),
            (0, false, false)
        );
    }

    /// **A name is what a reader could have typed**: trimmed, no control character, at most
    /// [`BROWSER_PROFILE_NAME_MAX`] characters (counted as characters, so a Chinese name is not
    /// cut at a third of its length); an id is `p<number>` and nothing else.
    #[test]
    fn a_browser_profile_name_is_trimmed_printable_and_bounded() {
        assert!(is_browser_profile_name("my Xiaohongshu"));
        assert!(is_browser_profile_name(
            &"档".repeat(BROWSER_PROFILE_NAME_MAX)
        ));
        assert!(!is_browser_profile_name(
            &"档".repeat(BROWSER_PROFILE_NAME_MAX + 1)
        ));
        for refused in ["", " a", "a ", "a\tb", "a\nb"] {
            assert!(!is_browser_profile_name(refused), "{refused:?}");
        }
        assert_eq!(browser_profile_number("p12"), Some(12));
        for refused in ["p0", "p012", "q1", "p", r"p1\x", "P1"] {
            assert_eq!(browser_profile_number(refused), None, "{refused:?}");
        }
    }

    /// RED (0.5.0 T-05-ICS-READER) — **a file's calendars are accepted well formed, once each
    /// across both lists, and never behind `minted`**: a calendar with no host, a refresh outside
    /// its range or an id that is not `c<number>` is dropped, an id a mail account already holds
    /// is dropped, a record without a refresh reads the default, and the count is raised past the
    /// calendars' numbers too.
    ///
    /// MUTATION: leave `calendar` out of [`ConnectorsV1::accepted`]'s count, and `minted` stays 1.
    #[test]
    fn a_files_calendars_are_accepted_well_formed_and_share_the_count() {
        let calendar = |id: &str, host: &str, refresh: u32| {
            serde_json::json!({
                "id": id, "generation": 1, "name": "Team", "host": host,
                "refresh_minutes": refresh, "state": "Kept"
            })
        };
        let mut bare = calendar("c4", "calendar.example.com", 30);
        bare.as_object_mut().unwrap().remove("refresh_minutes");
        let value = serde_json::json!({
            "mail": [serde_json::to_value(mail_account("m1")).unwrap()],
            "calendar": [
                calendar("c2", "calendar.example.com", 30),
                calendar("c3", "", 30),
                calendar("c5", "calendar.example.com", 1),
                calendar("m1", "calendar.example.com", 30),
                calendar("c9x", "calendar.example.com", 30),
                bare,
            ],
            "minted": 1
        });
        let read: ConnectorsV1 = serde_json::from_value(value).unwrap();
        let ids: Vec<&str> = read
            .calendar
            .iter()
            .map(|record| record.id.as_str())
            .collect();
        assert_eq!(ids, ["c2", "c4"]);
        assert_eq!(
            read.calendar[1].refresh_minutes,
            DEFAULT_CALENDAR_REFRESH_MINUTES
        );
        assert_eq!(read.mail.len(), 1);
        assert_eq!(
            read.minted, 5,
            "a dropped record's number is not handed out again"
        );
        assert_eq!(calendar_account_number("c12"), Some(12));
        for id in ["c0", "c012", "m1", "c", "c-1"] {
            assert_eq!(calendar_account_number(id), None, "{id:?}");
        }
    }
}
