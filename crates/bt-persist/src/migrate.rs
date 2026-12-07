//! Read fallback chain and the forward-migration scaffold —
//! docs/M2-persistence-schema-v1.md §1.3 and §5.4.
//!
//! §1.3's rules, implemented here exactly as numbered:
//! 1. "只向前迁移,不支持降级" — [`migrate_value`] walks `from..to` applying one
//!    registered step per version, never backwards.
//! 2. "读到 `schema_version > current`…不尝试部分解析" — [`read_with_fallback`]
//!    checks this *before* attempting to parse anything beyond the version
//!    envelope, and falls back to defaults wholesale.
//! 3. "迁移函数只做结构升级,不做语义修复" — migration steps operate on raw
//!    `serde_json::Value`s and are never handed the per-leaf degradation
//!    logic in `layout.rs`/`session.rs`; that runs afterward, once, on the
//!    fully-migrated-and-parsed value (see `SessionV1::degrade_in_place`).
//! 4. "未识别字段…静默丢弃" — this falls out of plain `serde` semantics: none
//!    of the types in this crate set `#[serde(deny_unknown_fields)]`, so
//!    unrecognized keys are ignored during `Deserialize` and never
//!    reappear on the next `Serialize`. No code here does that dropping on
//!    purpose; it is default behavior being *relied on*, not implemented.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use bt_platform::admission::WorkerCtx;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

/// One migration step: transforms a JSON value at schema_version `N` (the
/// key it is registered under) into schema_version `N+1`. Structural only —
/// see this module's doc comment, rule 3. Both `settings.json` and
/// `session.json` use this scaffold for their registered forward migrations.
pub type MigrationStep = fn(Value) -> Value;

/// Migration table for `settings.json`. v2 adds the display-formula render
/// switch; every v1 file was written by a build that always drew formulas, so
/// the step carries that behaviour forward rather than imposing a new one.
/// v3 adds the inline-formula switch — see [`migrate_settings_v2_to_v3`] for why
/// that one does *not* carry its predecessor's behaviour forward.
pub const SETTINGS_MIGRATIONS: &[(u32, MigrationStep)] = &[
    (1, migrate_settings_v1_to_v2),
    (2, migrate_settings_v2_to_v3),
    (3, migrate_settings_v3_to_v4),
    (4, migrate_settings_v4_to_v5),
    (5, migrate_settings_v5_to_v6),
    (6, migrate_settings_v6_to_v7),
    (7, migrate_settings_v7_to_v8),
    (8, migrate_settings_v8_to_v9),
    (9, migrate_settings_v9_to_v10),
    (10, migrate_settings_v10_to_v11),
    (11, migrate_settings_v11_to_v12),
    (12, migrate_settings_v12_to_v13),
    (13, migrate_settings_v13_to_v14),
    (14, migrate_settings_v14_to_v15),
    (15, migrate_settings_v15_to_v16),
    (16, migrate_settings_v16_to_v17),
    (17, migrate_settings_v17_to_v18),
    (18, migrate_settings_v18_to_v19),
    (19, migrate_settings_v19_to_v20),
    (20, migrate_settings_v20_to_v21),
    (21, migrate_settings_v21_to_v22),
    (22, migrate_settings_v22_to_v23),
    (23, migrate_settings_v23_to_v24),
    (24, migrate_settings_v24_to_v25),
    (25, migrate_settings_v25_to_v26),
    (26, migrate_settings_v26_to_v27),
    (27, migrate_settings_v27_to_v28),
    (28, migrate_settings_v28_to_v29),
    (29, migrate_settings_v29_to_v30),
    (30, migrate_settings_v30_to_v31),
    (31, migrate_settings_v31_to_v32),
    (32, migrate_settings_v32_to_v33),
    (33, migrate_settings_v33_to_v34),
    (34, migrate_settings_v34_to_v35),
    (35, migrate_settings_v35_to_v36),
    (36, migrate_settings_v36_to_v37),
    (37, migrate_settings_v37_to_v38),
    (38, migrate_settings_v38_to_v39),
    (39, migrate_settings_v39_to_v40),
    (40, migrate_settings_v40_to_v41),
    (41, migrate_settings_v41_to_v42),
    (42, migrate_settings_v42_to_v43),
    (43, migrate_settings_v43_to_v44),
    (44, migrate_settings_v44_to_v45),
    (45, migrate_settings_v45_to_v46),
    (46, migrate_settings_v46_to_v47),
    (47, migrate_settings_v47_to_v48),
];

fn migrate_settings_v1_to_v2(mut value: Value) -> Value {
    if let Some(object) = value.as_object_mut() {
        object.insert("schema_version".to_owned(), Value::from(2));
        object.insert("display_formulas".to_owned(), Value::from(true));
    }
    value
}

/// v2 -> v3: the inline-formula switch, defaulted **on** (user ruling).
///
/// This deliberately breaks the symmetry with `migrate_settings_v1_to_v2`, and
/// the difference is worth stating because the two steps look alike. That step
/// carried a behaviour forward: a v1 user had been watching `$$…$$` blocks get
/// typeset for as long as they had used the product, and a migration that
/// silently stopped doing it would be taking something away. There is no such
/// behaviour to carry here — a v2 build never rendered an inline `$…$` at all,
/// because the detector was disabled outright pending a sound disambiguator, so
/// "off" would not be preserving a user's status quo, only freezing an absence.
/// A feature shipping for the first time takes the product's default, and the
/// ruling sets that default to on.
fn migrate_settings_v2_to_v3(mut value: Value) -> Value {
    if let Some(object) = value.as_object_mut() {
        object.insert("schema_version".to_owned(), Value::from(3));
        object.insert("inline_formulas".to_owned(), Value::from(true));
    }
    value
}

/// v3 -> v4: which profile a new tab starts from, defaulted to **unchosen**.
///
/// The third shape these three steps have taken, and it is neither of the first
/// two. `v1_to_v2` carried a behaviour forward and `v2_to_v3` took the product's
/// default for a feature shipping new; this one writes the *absence* of a choice,
/// because a v3 user was never offered the question. Writing `"pwsh"` here would
/// look identical today — PowerShell is what the reader falls back to — and would
/// differ the moment the fallback moved: every migrated file would be pinning a
/// decision its owner never made, indistinguishable from one they had.
fn migrate_settings_v3_to_v4(mut value: Value) -> Value {
    if let Some(object) = value.as_object_mut() {
        object.insert("schema_version".to_owned(), Value::from(4));
        object.insert(
            "default_profile".to_owned(),
            Value::from(crate::settings::DEFAULT_PROFILE_UNSET),
        );
    }
    value
}

/// v4 -> v5: the Git panel's master switch, defaulted **on**.
///
/// The second step to take the product's default for a feature shipping new, and
/// it takes it for `migrate_settings_v2_to_v3`'s reason rather than
/// `v1_to_v2`'s: a v4 build had no Git page at all, so there is no behaviour to
/// carry forward and "off" would freeze an absence rather than preserve a status
/// quo. The one thing worth saying about writing `true` here is what it does *not*
/// do — the panel still reads nothing until a Git page is actually looked at, so
/// a migrated user's first session after this step spawns exactly as many `git`
/// processes as their last one did: none.
fn migrate_settings_v4_to_v5(mut value: Value) -> Value {
    if let Some(object) = value.as_object_mut() {
        object.insert("schema_version".to_owned(), Value::from(5));
        object.insert("git_panel".to_owned(), Value::from(true));
    }
    value
}

/// v5 -> v6: which way a direction-less split cuts, defaulted to **`Auto`**.
///
/// The first of these five steps to be a plain `v1_to_v2`: a behaviour carried
/// forward, not a product default taken for a feature shipping new. Every v5
/// build cut a direction-less split across the pane's longer side — the
/// duplicate chord, and later the pane head's `⊞` — and it did so with no way to
/// ask for anything else. `Auto` is therefore not this step choosing on the
/// user's behalf; it is the answer their build has been giving them all along,
/// written down at the moment it became a question.
fn migrate_settings_v5_to_v6(mut value: Value) -> Value {
    if let Some(object) = value.as_object_mut() {
        object.insert("schema_version".to_owned(), Value::from(6));
        object.insert("split_direction".to_owned(), Value::from("Auto"));
    }
    value
}

/// v6 -> v7: which language the interface is written in, defaulted to
/// **`System`**.
///
/// A third shape again, and the closest of the six to `v1_to_v2`: not a
/// behaviour carried forward exactly, but the *only* answer that has ever been
/// given. Every build before this one drew its own words in English and read
/// nothing to decide that; `System` is what that silence turns out to have
/// meant on an English Windows, and it is the answer a Chinese-Windows user
/// would have wanted all along. Writing `English` here would look identical on
/// the machine the migration runs on and would differ on the next one — it would
/// pin a decision its owner never made, indistinguishable from one they had,
/// which is exactly what `v3_to_v4` refused to do with `"pwsh"`.
fn migrate_settings_v6_to_v7(mut value: Value) -> Value {
    if let Some(object) = value.as_object_mut() {
        object.insert("schema_version".to_owned(), Value::from(7));
        object.insert("language".to_owned(), Value::from("System"));
    }
    value
}

/// v7 -> v8: the grid's face, its size, and how far the PSReadLine invitation
/// has got — all three carrying **what the build already did** forward.
///
/// The first step here to insert three keys at once, and that is the ruling
/// rather than a shortcut: all three arrive with their readers in one change, so
/// splitting them across three versions would be three migrations describing one
/// moment. What matters is that none of the three values is a choice made on the
/// user's behalf.
///
/// - `""` for the family is `v3_to_v4`'s answer exactly — a v7 build drew
///   Consolas because that was the only face it had, not because anyone picked
///   it, and writing `"Consolas"` would pin a decision its owner never made
///   *and* freeze the default the day it moves.
/// - `16` for the size is `v5_to_v6`'s answer: it is the number every v7 build
///   drew at, written down at the moment it became a question.
/// - `"NotAsked"` is the literal truth. A v7 build had no invitation, so this
///   user has not been offered anything and is owed the offer once.
fn migrate_settings_v7_to_v8(mut value: Value) -> Value {
    if let Some(object) = value.as_object_mut() {
        object.insert("schema_version".to_owned(), Value::from(8));
        object.insert("terminal_font_family".to_owned(), Value::from(""));
        object.insert("terminal_font_size".to_owned(), Value::from(16));
        object.insert("psreadline_invite".to_owned(), Value::from("NotAsked"));
    }
    value
}

/// v8 -> v9: which colour scheme is painted on each side of the theme, both
/// left **unnamed**.
///
/// `v3_to_v4`'s answer for the third time, and the third table it applies to:
/// a shell, then a face, now a palette. A v8 build painted one light palette
/// and one dark one because those were the only two it had, not because anyone
/// chose them, and writing this build's two default names here would look
/// identical on the machine the migration runs on while pinning a decision its
/// owner never made — indistinguishable, ever after, from a user who opened the
/// list and picked those two out of it. The day the built-in palette is renamed
/// or improved, a migrated file would still be asking for the old name and the
/// user would never see the new one.
///
/// Two keys in one step for [`crate::SETTINGS_SCHEMA_VERSION`]'s reason: the
/// two are one decision's two halves. Filling in one side and leaving the other
/// absent would leave a hole for the reader to guess at — and it is a hole the
/// user would fall into on the first day their Windows flipped the other way.
fn migrate_settings_v8_to_v9(mut value: Value) -> Value {
    if let Some(object) = value.as_object_mut() {
        object.insert("schema_version".to_owned(), Value::from(9));
        object.insert(
            "light_scheme".to_owned(),
            Value::from(crate::settings::DEFAULT_LIGHT_SCHEME),
        );
        object.insert(
            "dark_scheme".to_owned(),
            Value::from(crate::settings::DEFAULT_DARK_SCHEME),
        );
    }
    value
}

/// v9 -> v10: the window's ground (a picture, its fit, two percentages) and two
/// window postures, every one of them writing down **what a v9 build already
/// did**.
///
/// This is `v5_to_v6`'s kind of step and not `v3_to_v4`'s, and the difference is
/// worth stating because six keys appearing at once looks like the other kind. A
/// v9 build drew no picture, at an opaque ground, with no system backdrop and no
/// topmost bit — not because nobody had been asked, but because those were the
/// only behaviours it had. So the values written here are not defaults chosen on
/// the user's behalf; they are the behaviour already in force, recorded. The
/// test of that distinction is the one `v3_to_v4` fails: a user who never opens
/// this page must see no change whatsoever after the migration, and here they
/// do not.
///
/// Six keys in one step for [`crate::SETTINGS_SCHEMA_VERSION`]'s reason. The
/// four ground keys in particular cannot be split: `background_fit` and the two
/// percentages are meaningless without `background_image`, and a file carrying
/// one of them and not the others would describe a picture nobody chose.
fn migrate_settings_v9_to_v10(mut value: Value) -> Value {
    if let Some(object) = value.as_object_mut() {
        object.insert("schema_version".to_owned(), Value::from(10));
        object.insert(
            "background_image".to_owned(),
            Value::from(crate::settings::DEFAULT_BACKGROUND_IMAGE),
        );
        // Serialised through the enum rather than as a bare `"Fill"` literal, so
        // that renaming the variant is a compile error here instead of a silent
        // migration onto a value no reader answers to.
        object.insert(
            "background_fit".to_owned(),
            serde_json::to_value(crate::settings::BackgroundFitV1::default())
                .expect("a fieldless enum serialises to a JSON string"),
        );
        object.insert(
            "background_image_opacity".to_owned(),
            Value::from(crate::settings::DEFAULT_BACKGROUND_IMAGE_OPACITY),
        );
        object.insert(
            "background_opacity".to_owned(),
            Value::from(crate::settings::DEFAULT_BACKGROUND_OPACITY),
        );
        object.insert("acrylic".to_owned(), Value::from(false));
        object.insert("always_on_top".to_owned(), Value::from(false));
    }
    value
}

/// One key, and it carries no behaviour forward because there is none to carry:
/// every v10 file was written by a build with no Advanced group at all, so the
/// honest reading of one is "no page has been opened", which is also the
/// default. See `SettingsV1::advanced_open`.
fn migrate_settings_v10_to_v11(mut value: Value) -> Value {
    if let Some(object) = value.as_object_mut() {
        object.insert("schema_version".to_owned(), Value::from(11));
        object.insert("advanced_open".to_owned(), Value::Array(Vec::new()));
    }
    value
}

/// One key, and it carries a behaviour forward rather than choosing a default — the v1→v2 shape,
/// not the v2→v3 one. Every build that wrote a v11 file rendered no tables at all, so there is no
/// preference in such a file to preserve; what there *is* is the product's answer to a question
/// that file was never asked, and the product's answer is the same `true` a fresh install gets.
/// Writing `false` would be inventing a refusal on the reader's behalf; leaving the key out would
/// leave the next reader to guess. See `SettingsV1::tables`.
fn migrate_settings_v11_to_v12(mut value: Value) -> Value {
    if let Some(object) = value.as_object_mut() {
        object.insert("schema_version".to_owned(), Value::from(12));
        object.insert("tables".to_owned(), Value::from(true));
    }
    value
}

/// One key, and it carries a behaviour forward for the third time running. Every build that
/// wrote a v12 file drew every rendered block at its full height, whatever that was, because
/// there was no control that could have said otherwise; `0` is that behaviour written down, and
/// it is the same `0` a fresh install gets. Choosing a cap here would be capping blocks on a
/// reader who never asked for it, on the strength of a control they have not seen yet. See
/// `SettingsV1::block_max_height`.
fn migrate_settings_v12_to_v13(mut value: Value) -> Value {
    if let Some(object) = value.as_object_mut() {
        object.insert("schema_version".to_owned(), Value::from(13));
        object.insert(
            "block_max_height".to_owned(),
            Value::from(crate::DEFAULT_BLOCK_MAX_HEIGHT),
        );
    }
    value
}

/// One key, and it carries a behaviour forward for the fourth time running — with the one
/// difference that here the behaviour was a written number rather than an absence. Every build
/// that wrote a v13 file kept exactly 100,000 frozen lines a pane, because `M0_FROZEN_LINE_QUOTA`
/// said so and there was no control that could say otherwise; this step writes that number into
/// the file rather than choosing a new one, so a reader who has never opened the row keeps the
/// history they already had. Shrinking here would delete a stranger's output on the strength of
/// a control they have not seen; growing here would spend their memory the same way. See
/// `SettingsV1::scrollback_lines`.
fn migrate_settings_v13_to_v14(mut value: Value) -> Value {
    if let Some(object) = value.as_object_mut() {
        object.insert("schema_version".to_owned(), Value::from(14));
        object.insert(
            "scrollback_lines".to_owned(),
            Value::from(crate::DEFAULT_SCROLLBACK_LINES),
        );
    }
    value
}

/// One key, a fifth time, and here the behaviour being carried forward is the plainest kind
/// there is: no build that wrote a v14 file had a focus mode at all, so the answer every one of
/// them gave is `false` and this step writes it down. The temptation a settings key like this
/// invites — shipping the new mode *on* because it is the reason the version moved — is the
/// same mistake `migrate_settings_v13_to_v14` refuses about scrollback: a reader who has never
/// seen the row must open the window they opened yesterday. See `SettingsV1::focus_mode`.
fn migrate_settings_v14_to_v15(mut value: Value) -> Value {
    if let Some(object) = value.as_object_mut() {
        object.insert("schema_version".to_owned(), Value::from(15));
        object.insert("focus_mode".to_owned(), Value::from(false));
    }
    value
}

/// One key, a sixth time, and this one is the strongest case in the table for the rule the
/// five before it follow. Every build that wrote a v15 file drew each cell in exactly the
/// colour the program named, so `"Off"` is the behaviour being carried forward — but unlike
/// `focus_mode`, choosing otherwise here would not merely open a different window: it would
/// **re-ink output the reader has already read**, on the strength of a row they have never
/// seen, in a scheme they deliberately chose. The floor is a repair somebody asks for. See
/// `SettingsV1::minimum_contrast`.
fn migrate_settings_v15_to_v16(mut value: Value) -> Value {
    if let Some(object) = value.as_object_mut() {
        object.insert("schema_version".to_owned(), Value::from(16));
        object.insert("minimum_contrast".to_owned(), Value::from("Off"));
    }
    value
}

/// v16 -> v17: whether a program may put a message on the desktop, defaulted **on**.
///
/// One key a seventh time, and the first of the seven to take the product's default rather than the
/// answer earlier builds gave — because they gave none. No build that wrote a v16 file could
/// raise a desktop notification at all, so `false` here would not be preserving anybody's status
/// quo, only freezing an absence; that is exactly `migrate_settings_v2_to_v3`'s distinction, and
/// it reaches the opposite conclusion from `migrate_settings_v14_to_v15` for the opposite reason.
/// The difference between the two cases is whether the feature *replaces* something the reader
/// was already living with. Focus mode changes the window they open every morning. This changes
/// nothing they can see until a program asks for it, and a program that asks has been told to.
/// See `SettingsV1::terminal_notifications`.
fn migrate_settings_v16_to_v17(mut value: Value) -> Value {
    if let Some(object) = value.as_object_mut() {
        object.insert("schema_version".to_owned(), Value::from(17));
        object.insert("terminal_notifications".to_owned(), Value::from(true));
    }
    value
}

/// v17 -> v18: whether a PowerShell pane with no integration is offered one, defaulted **on**.
///
/// One key an eighth time, and the second to take the product's default rather than the answer
/// earlier builds gave — for `migrate_settings_v16_to_v17`'s reason exactly: no build that could
/// write a v17 file offered anything, so `false` would freeze an absence rather than preserve a
/// status quo. What separates this from `migrate_settings_v14_to_v15` is the same test: focus
/// mode changes the window a reader opens every morning, and this changes nothing at all in a
/// window whose PowerShell already loads the script — which is most of the ways a reader can
/// arrive here, because a reader who installed it by hand is exactly the reader the criterion
/// recognises. See `SettingsV1::powershell_integration_offer`.
fn migrate_settings_v17_to_v18(mut value: Value) -> Value {
    if let Some(object) = value.as_object_mut() {
        object.insert("schema_version".to_owned(), Value::from(18));
        object.insert("powershell_integration_offer".to_owned(), Value::from(true));
    }
    value
}

/// v18 -> v19: how tall a focus card's body stands, defaulted to **the height it already was**.
///
/// One key a ninth time, and it lands the way v13–v16 did rather than the way v17 and v18 did: this
/// feature does not arrive with the row, it has been on screen since 2026-08-20 at exactly one
/// height, so `160` is a behaviour being carried forward and not a product default being chosen.
/// A migration that wrote a taller card here would change the shape of a column somebody has been
/// living in, on the strength of a row they have never seen — `migrate_settings_v15_to_v16`'s
/// sentence, on a surface instead of a colour.
///
/// See `SettingsV1::focus_card_height`, and that field's note on why this step stamps the number
/// it does: it is the one it was handed second.
fn migrate_settings_v18_to_v19(mut value: Value) -> Value {
    if let Some(object) = value.as_object_mut() {
        object.insert("schema_version".to_owned(), Value::from(19));
        object.insert(
            "focus_card_height".to_owned(),
            Value::from(crate::settings::DEFAULT_FOCUS_CARD_HEIGHT),
        );
    }
    value
}

/// v19 -> v20: which engine a web preview's address field hands a non-address to
/// (`docs/DESIGN.md` §7.7 ②, W2 slice ④).
///
/// One key a tenth time, and it lands the way v17 and v18 did rather than the way v13–v16 did:
/// there was no behaviour here to carry forward. Before this key there was no address field and
/// no way at all to type a word into a web preview, so the migration is not choosing between a
/// habit and a product default — it is writing the default the feature ships with, which is the
/// one `SearchEngineV1` argues for.
fn migrate_settings_v19_to_v20(mut value: Value) -> Value {
    if let Some(object) = value.as_object_mut() {
        object.insert("schema_version".to_owned(), Value::from(20));
        object.insert("search_engine".to_owned(), Value::from("DuckDuckGo"));
    }
    value
}

/// v20 -> v21: whether a line too long for the pane wraps, defaulted to **the thing it has always
/// done** (`docs/plans/horizontal-scroll/plan.md` §5.7, ladder one level two).
///
/// One key an eleventh time, and it lands the way v13–v16 and v19 did rather than the way v17–v20
/// did. The distinction those steps are written under is whether there is a habit to carry or only
/// a default to choose, and here there is nothing but habit: every terminal this product has ever
/// drawn wrapped, so `true` preserves the document on somebody's screen rather than choosing a
/// side. Writing `false` here would flatten every pane in the world on the strength of a row its
/// owner has never seen — `migrate_settings_v15_to_v16`'s sentence, applied to a line instead of a
/// colour.
///
/// See `SettingsV1::line_wrapping`, and `bt_doc::LayoutKey::line_wrapping` for why this answer is
/// part of a layout's identity and not a render flag.
fn migrate_settings_v20_to_v21(mut value: Value) -> Value {
    if let Some(object) = value.as_object_mut() {
        object.insert("schema_version".to_owned(), Value::from(21));
        object.insert("line_wrapping".to_owned(), Value::from(true));
    }
    value
}

/// v21 -> v22: whether a held modifier raises the card that lists what it starts, defaulted **on**
/// (`docs/DESIGN.md` §7.1.5e′).
///
/// One key a twelfth time, and it lands the way `migrate_settings_v16_to_v17` did rather than the
/// way `migrate_settings_v20_to_v21` did. The distinction those steps are written under is whether
/// there is a habit to carry or only a default to choose, and here there is no habit at all: no
/// build that could write a v22 file ever drew this card, so there is no answer to carry forward
/// and `false` would freeze an absence. What is being defaulted on is an **offer** — a surface a
/// hand has to deliberately stop for, that takes no key and leaves the moment one is pressed — and
/// a reader who does not want it has one press that ends the offering for good.
///
/// See `SettingsV1::key_hints`.
fn migrate_settings_v21_to_v22(mut value: Value) -> Value {
    if let Some(object) = value.as_object_mut() {
        object.insert("schema_version".to_owned(), Value::from(22));
        object.insert("key_hints".to_owned(), Value::from(true));
    }
    value
}

/// v22 -> v23: whether the end of a turn may reach the desktop, defaulted **on**
/// (`docs/plans/attention/plan.md` §11.7, user ruling 2026-08-25).
///
/// One key a thirteenth time, and it lands the way `migrate_settings_v21_to_v22` did rather than
/// the way `migrate_settings_v20_to_v21` did. The distinction those steps are written under is
/// whether there is a habit to carry or only a default to choose, and here there is no habit: no
/// build that could write a v23 file ever flashed a taskbar button or raised a toast when an agent
/// stopped talking, because until this slice nothing in the product knew a turn had ended. `false`
/// would freeze an absence rather than preserve a status quo.
///
/// What is being defaulted on is the *quietest* of the three answers the lane can give — a flash
/// on a taskbar button of a window the reader is not looking at, and nothing at all while they
/// are. The loud one, a desktop toast, is reached only by a window that is minimised or on another
/// virtual desktop, which is the one case where nothing inside the window can be seen.
///
/// See `SettingsV1::turn_end_notification`.
fn migrate_settings_v22_to_v23(mut value: Value) -> Value {
    if let Some(object) = value.as_object_mut() {
        object.insert("schema_version".to_owned(), Value::from(23));
        object.insert("turn_end_notification".to_owned(), Value::from(true));
    }
    value
}

/// **v23 → v24.** Whether entering Cards still owes the reader the `Alt`+wheel bubble.
///
/// `true` for a file written before this build, and that is the step's one real decision: an
/// existing reader has *not* been shown the sentence, because there was no sentence to be shown.
/// Migrating them in as already-spent would use the schema step to hide the feature from exactly
/// the readers who have been living without it longest.
///
/// See `SettingsV1::cards_gesture_hint_offer`.
fn migrate_settings_v23_to_v24(mut value: Value) -> Value {
    if let Some(object) = value.as_object_mut() {
        object.insert("schema_version".to_owned(), Value::from(24));
        object.insert("cards_gesture_hint_offer".to_owned(), Value::from(true));
    }
    value
}

/// v24 -> v25: whether dragging a selection writes it to the clipboard, defaulted **on**
/// (`docs/plans/ui-style/invisible-gestures-2026-08-26.md`, 丙4).
///
/// One key a fifteenth time, and it lands the way `migrate_settings_v20_to_v21` did rather than
/// the way the two steps above it did. The distinction every step in this ladder is written under
/// is whether there is a habit to carry or only a default to choose, and the three of us are a
/// clean set of examples: v23 chose a default for a lane that had never existed, v24 chose one for
/// a sentence nobody had ever been shown, and this one **carries a habit and nothing else**. Every
/// build that could write a file this step reads already wrote a drag's selection to the clipboard
/// the instant it was let go — silently, and with no row to name it by. `false` here would not
/// preserve a status quo, it would end one: every reader this step ever runs for has been living
/// with the write since before the key existed, and taking it away on the strength of an upgrade
/// would be the migration changing their terminal's behaviour rather than describing it.
///
/// See `SettingsV1::copy_on_select`.
fn migrate_settings_v24_to_v25(mut value: Value) -> Value {
    if let Some(object) = value.as_object_mut() {
        object.insert("schema_version".to_owned(), Value::from(25));
        object.insert("copy_on_select".to_owned(), Value::from(true));
    }
    value
}

/// v25 -> v26: whether the releases page is asked once a day whether a newer build exists,
/// defaulted **on** (`docs/DESIGN.md` §7.51).
///
/// **The one step in this ladder that turns something on that had never happened**, and the
/// distinction the step above draws is the reason it has to be written out rather than assumed.
/// v25 carried a habit forward; there is no habit here. Every build that could have written a file
/// this step reads made no network request of any kind, so `true` is this migration *starting*
/// something, which is the thing a silent default is least allowed to do.
///
/// It is written that way anyway, and the argument is the same one the key's own default is made
/// under. What the switch permits is one `GET` of one fixed address, at most once a day, carrying
/// nothing about the machine or the person at it, and answered by a mark on the gear that
/// downloads nothing. What `false` would cost is the thing the switch exists for: a reader still
/// running the preview they installed in August has no other way to be told that the crash they
/// worked around was fixed in September. `docs/PRIVACY.md` and both READMEs say what is asked and
/// how to switch it off, in the same commit as this line, because a default that starts a request
/// is only defensible if it is documented before it ships.
///
/// See `SettingsV1::update_check`.
fn migrate_settings_v25_to_v26(mut value: Value) -> Value {
    if let Some(object) = value.as_object_mut() {
        object.insert("schema_version".to_owned(), Value::from(26));
        object.insert("update_check".to_owned(), Value::from(true));
    }
    value
}

/// v26 -> v27: the two keys the summoned terminal has — how tall it opens and whether it goes
/// away when the keyboard leaves it (0.2 shortcut terminal, `docs/DESIGN.md` §7.54).
///
/// **Two keys on one rung**, which is a departure from every step above this one and is the honest
/// shape here: they are two halves of one window's description, they arrive in one release, and a
/// v26.5 is a version number for a document nobody has ever written. The rule the ladder actually
/// keeps is that a rung is a *release* of this file's shape, not a key.
///
/// **Neither carries a habit forward, and neither starts anything.** v26 above had to argue its
/// default because the thing it switched on was a network request that had never been made; these
/// two describe a window that does not exist until a reader binds a key to summon it, and the
/// summon ships bound to nothing. So a file migrated by this step behaves exactly as it did before
/// it: the values are what the window *would* open as, written down so that the row in the dialog
/// has something true to draw before anybody has touched it.
///
/// See `SettingsV1::quake_height` and `SettingsV1::quake_dismiss_on_blur`.
fn migrate_settings_v26_to_v27(mut value: Value) -> Value {
    if let Some(object) = value.as_object_mut() {
        object.insert("schema_version".to_owned(), Value::from(27));
        object.insert(
            "quake_height".to_owned(),
            Value::from(crate::DEFAULT_QUAKE_HEIGHT),
        );
        object.insert("quake_dismiss_on_blur".to_owned(), Value::from(true));
    }
    value
}

/// v27 -> v28: how wide the summoned terminal opens (user ruling, 2026-09-02, `docs/DESIGN.md`
/// §7.54).
///
/// **The first step on this ladder that changes what an existing reader's window looks like**, and
/// it is deliberate. (v30 below is the second, and it is this paragraph's argument again.) Every
/// build from v27 spanned the work area, so `100` is the value that would carry the old behaviour
/// forward — and it is not the value written here. The width was never a
/// preference anybody expressed, because there was no row to express it on; it was a consequence
/// of a shape chosen on a 16:9 panel, and the machine that found it out was a 4K ultrawide, where
/// a summoned window reaches from one edge of the desk to the other. Carrying `100` forward would
/// be preserving an accident under the name of preserving a choice.
///
/// So this lands the v25 way — the step that named a habit rather than inventing one — with the
/// sign reversed: it names what the window *should* have been, and the reader who really did want
/// the full span has a row to say so on, which is the thing they did not have before.
///
/// See `SettingsV1::quake_width`.
fn migrate_settings_v27_to_v28(mut value: Value) -> Value {
    if let Some(object) = value.as_object_mut() {
        object.insert("schema_version".to_owned(), Value::from(28));
        object.insert(
            "quake_width".to_owned(),
            Value::from(crate::DEFAULT_QUAKE_WIDTH),
        );
    }
    value
}

/// **v29 gives an existing reader the icon**, on the v13–16 shape.
///
/// `true` and not `false`, and the choice is the same one the key's own default makes: this is not
/// a preference being carried forward — nobody could have expressed one — and a reader upgrading
/// into a build that can stay resident is a reader who should be able to see that it has. The cost
/// of being wrong is one icon and one row to turn it off; the cost of the other answer is a
/// program that starts staying resident with nothing on the screen to say so.
fn migrate_settings_v28_to_v29(mut value: Value) -> Value {
    if let Some(object) = value.as_object_mut() {
        object.insert("schema_version".to_owned(), Value::from(29));
        object.insert("tray_icon".to_owned(), Value::from(true));
    }
    value
}

/// v29 -> v30: the summoned terminal stops going away when the keyboard leaves it (user ruling,
/// 2026-09-03, `docs/DESIGN.md` §7.54c).
///
/// **The second step on this ladder that overwrites a value an existing file already carries**, and
/// it is [`migrate_settings_v27_to_v28`]'s argument word for word. Every build since v27 dismissed
/// the window on blur, so `true` is the value that would carry the old behaviour forward — and it
/// is not the value written here. **Dismissal on blur was never a preference anybody expressed: the
/// row was born with the feature, already set.** Nobody chose it, because there was no moment at
/// which the question was put; a reader who has never opened the General page has said nothing about
/// it at all. Carrying `true` forward would be preserving the shape v27 guessed at under the name of
/// preserving a choice — exactly what v28 refused to do with the width that used to be wired shut.
///
/// The ruling behind the reversal is 「点到其他程序不是关闭临时终端的途径」: clicking into another
/// window is how a person uses the machine in front of them, not how they put a terminal away.
///
/// **The readers who did express something are not disturbed by this step, which is the other half
/// of why writing is safe.** Somebody who found the row and turned it off is already holding
/// `false`, and `false` is what this writes; the only files it changes are the ones whose owner had
/// no opinion to change. Whoever wants the old behaviour has a row to ask for it on — the thing they
/// did have before, and still do.
///
/// See `SettingsV1::quake_dismiss_on_blur` and [`crate::DEFAULT_QUAKE_DISMISS_ON_BLUR`].
fn migrate_settings_v29_to_v30(mut value: Value) -> Value {
    if let Some(object) = value.as_object_mut() {
        object.insert("schema_version".to_owned(), Value::from(30));
        object.insert(
            "quake_dismiss_on_blur".to_owned(),
            Value::from(crate::DEFAULT_QUAKE_DISMISS_ON_BLUR),
        );
    }
    value
}

/// v30 -> v31: the notification-area icon is withdrawn, and the summoned terminal gets the four
/// keys its own settings section is made of (user ruling, 2026-09-05, `docs/DESIGN.md` §7.54e).
///
/// **The removal is a `remove` and not an omission, and that is the whole of this step's care.**
/// Rule 4 of this module says an unrecognised key is dropped by `serde` on the way in and never
/// written back, so a step that only bumped the number would *also* leave `tray_icon` out of the
/// next file this build saves. The difference is what the document says in between: a file this
/// build has read and not yet rewritten still holds the key, and a build that still knows it would
/// read it back and stay resident with nothing on the screen. This ladder is the one place a
/// withdrawal can be stated rather than merely happening, so it is stated.
///
/// **The four that arrive are v13-v16 defaults**: nobody could have expressed a preference about a
/// row that did not exist, so writing the shipped value is writing what the reader already has.
/// `quake_profile_id` is the empty string, which is `default_profile`'s own word for "whatever the
/// default profile is"; `quake_startup_command` is empty, because a command nobody wrote is a
/// command nobody wants run; `quake_top_gap` is the twelve logical pixels next29 wired shut; and
/// `quake_restore` is the third rung, which is the ruling.
///
/// See `SettingsV1::quake_restore` and [`crate::QuakeRestoreV1`].
fn migrate_settings_v30_to_v31(mut value: Value) -> Value {
    if let Some(object) = value.as_object_mut() {
        object.insert("schema_version".to_owned(), Value::from(31));
        object.remove("tray_icon");
        object.insert(
            "quake_profile_id".to_owned(),
            Value::from(crate::DEFAULT_PROFILE_UNSET),
        );
        object.insert("quake_startup_command".to_owned(), Value::from(""));
        object.insert(
            "quake_top_gap".to_owned(),
            Value::from(crate::DEFAULT_QUAKE_TOP_GAP),
        );
        object.insert(
            "quake_restore".to_owned(),
            serde_json::to_value(crate::DEFAULT_QUAKE_RESTORE)
                .unwrap_or_else(|_| Value::from("FoldersAndPinnedCommands")),
        );
    }
    value
}

/// v31 -> v32: the first-run card's two keys, and the rule that an upgrading reader never meets it
/// (user ruling, 2026-09-06, `docs/DESIGN.md` §7.56).
///
/// **This step is the rule, not a default.** `first_run_card` is written `Shown` — the state the
/// card is never raised from — into every document that reaches this rung, and that one line is the
/// whole of "somebody who was already here does not get asked". The alternative was a second probe
/// at startup asking whether this reader looked like an old one, which is a second opinion about a
/// fact this ladder already knows: a file at v31 was written by a build that had no card, so its
/// owner has been answering these four questions one row at a time for as long as they have had
/// this program.
///
/// It is therefore neither the v13-v16 shape (a default for something that did not exist) nor the
/// v28 shape (overwriting a value the file already carries). Nothing here is overwritten, and the
/// value written is not the shipped default — `FirstRunCardV1::NotShown` is — because the shipped
/// default is the answer for a *new* machine and this step is only ever walked by an old one.
///
/// `powershell_install_pending` is the v13-v16 shape and is written `false`: an intent is something
/// a reader records by leaving a row of the card on, and this step's whole subject is readers who
/// never saw it.
///
/// See [`crate::FirstRunCardV1`] and `SettingsV1::powershell_install_pending`.
fn migrate_settings_v31_to_v32(mut value: Value) -> Value {
    if let Some(object) = value.as_object_mut() {
        object.insert("schema_version".to_owned(), Value::from(32));
        object.insert(
            "first_run_card".to_owned(),
            serde_json::to_value(crate::FirstRunCardV1::Shown)
                .unwrap_or_else(|_| Value::from("Shown")),
        );
        object.insert("powershell_install_pending".to_owned(), Value::from(false));
    }
    value
}

/// v32 -> v33: `launch_opens`, the row that says what a second start of Folio opens (user ruling,
/// 2026-09-11, `docs/DESIGN.md` §7.59).
///
/// **The v13-v16 shape: a default for a thing that did not exist.** The value written is
/// [`crate::LaunchOpensV1::NewWindow`], which is the shipped default, and writing the shipped
/// default into an old document is the whole of the step.
///
/// **It is deliberately not the behaviour these documents were written under.** Every build from
/// 0.2.4 to this one opened a tab on a second launch, unconditionally; there was no key, so there
/// was nothing anybody could have said about it. A step that carried the tab forward would be
/// preserving a behaviour nobody chose — the v28 argument exactly, and it points the same way here:
/// where the file records no opinion, what it should be given is the answer this build would give a
/// new machine. The ruling is that the tab was the wrong default; a reader who wants it back has a
/// row that says so in its own words.
///
/// The key could equally have been left absent, since `#[serde(default)]` reads absent as
/// `NewWindow`. It is written because this ladder's steps are read as the road from an old document
/// to this one, and a rung that walks past its own key says nothing about a version it is named for.
fn migrate_settings_v32_to_v33(mut value: Value) -> Value {
    if let Some(object) = value.as_object_mut() {
        object.insert("schema_version".to_owned(), Value::from(33));
        object.insert(
            "launch_opens".to_owned(),
            serde_json::to_value(crate::LaunchOpensV1::NewWindow)
                .unwrap_or_else(|_| Value::from("NewWindow")),
        );
    }
    value
}

/// v33 -> v34: `option_sends_alt`, the row that says what the Option key is (macOS plan §8 Q9,
/// ruled 2026-09-12; M1-7).
///
/// **The v13-v16 shape, and the one rung on this ladder where "the answer every build before it
/// gave" and "the shipped default" cannot come apart.** Every document this step walks was written
/// by a build that ran on Windows, where there is no Option key; `false` is therefore both the
/// behaviour these files were written under (vacuously) and what this build would tell a new
/// machine. The two arguments the ladder above spends most of its length distinguishing — v13-v16's
/// habit and v28's default — agree here, and the step is written down anyway so that the rung is
/// not read later as having had a choice it did not have.
///
/// See [`crate::SETTINGS_SCHEMA_VERSION`]'s v34 note for why the key is written into every
/// document rather than only into a Mac's.
fn migrate_settings_v33_to_v34(mut value: Value) -> Value {
    if let Some(object) = value.as_object_mut() {
        object.insert("schema_version".to_owned(), Value::from(34));
        object.insert("option_sends_alt".to_owned(), Value::from(false));
    }
    value
}

/// v34 -> v35: the terminal grid's separately chosen CJK family.
///
/// Empty is the automatic platform chain and therefore the only honest value
/// for a document whose reader was never offered this question.
fn migrate_settings_v34_to_v35(mut value: Value) -> Value {
    if let Some(object) = value.as_object_mut() {
        object.insert("schema_version".to_owned(), Value::from(35));
        object.insert("terminal_cjk_font_family".to_owned(), Value::from(""));
    }
    value
}

/// v35 -> v36: the row-break repair switch, defaulted **on**.
///
/// This is the v1 -> v2 kind of step and not the v2 -> v3 kind: there is a behaviour to carry
/// forward. Every build that could have written a v35 document repaired an agent's eaten row
/// separators unconditionally, with no way to say otherwise, so a reader arriving here has been
/// seeing repaired matrices all along. `true` preserves the screen they have; `false` would be
/// this step revoking a feature on their behalf.
fn migrate_settings_v35_to_v36(mut value: Value) -> Value {
    if let Some(object) = value.as_object_mut() {
        object.insert("schema_version".to_owned(), Value::from(36));
        object.insert("repair_row_breaks".to_owned(), Value::from(true));
    }
    value
}

/// v36 -> v37: the multi-line paste question, defaulted **on** (owner's ruling 2026-09-22).
///
/// [`migrate_settings_v7_to_v8`]'s one-key shape. `true` is the ruling itself rather than a
/// behaviour carried forward: the question is new, and the owner ruled that it is asked unless a
/// reader turns it off. No sibling is read or rewritten.
fn migrate_settings_v36_to_v37(mut value: Value) -> Value {
    if let Some(object) = value.as_object_mut() {
        object.insert("schema_version".to_owned(), Value::from(37));
        object.insert("multiline_paste_ask".to_owned(), Value::from(true));
    }
    value
}

/// v37 -> v38: which colour scheme a web pane asks its page for, defaulted to **Folio's own theme**
/// (owner's ruling 2026-09-21, 0.4.4 ticket 09).
///
/// [`migrate_settings_v7_to_v8`]'s one-key shape. `FollowTheme` is the ruling itself: no earlier
/// build told a page anything, and the owner ruled that a page follows the window it is in. No
/// sibling is read or rewritten.
fn migrate_settings_v37_to_v38(mut value: Value) -> Value {
    if let Some(object) = value.as_object_mut() {
        object.insert("schema_version".to_owned(), Value::from(38));
        object.insert("web_color_scheme".to_owned(), Value::from("FollowTheme"));
    }
    value
}

/// v38 -> v39: the receipt that a web page has committed in this profile, written **`Never`**
/// (0.4.5 ticket 60).
///
/// [`migrate_settings_v7_to_v8`]'s one-key shape, and deliberately pure: nothing in a v38 settings
/// file says whether a page was ever opened, and this step reads no other file. The upgrade is
/// completed where the evidence is — the window process's startup reconciliation reads the saved
/// session it has already loaded and writes `Used` when it holds a typed page record. No sibling is
/// read or rewritten.
fn migrate_settings_v38_to_v39(mut value: Value) -> Value {
    if let Some(object) = value.as_object_mut() {
        object.insert("schema_version".to_owned(), Value::from(39));
        object.insert(
            "web_pages_used".to_owned(),
            serde_json::to_value(crate::WebPagesUsedV1::Never).expect("a unit variant serialises"),
        );
    }
    value
}

/// v39 -> v40: `resume_agents`, the Agents page's switch over bringing a pane's agent back
/// through its vendor's resume command after a restart (0.4.9 plan row 195), written **on**.
///
/// The owner's ruling and not a behaviour carried forward ("agent 要自动 resume, 可以有开关, 默认
/// 打开", 2026-09-18): no build before this one resumed anything, and the switch is what keeps
/// the resume a choice. One key, [`migrate_settings_v38_to_v39`]'s shape; no sibling is read.
fn migrate_settings_v39_to_v40(mut value: Value) -> Value {
    if let Some(object) = value.as_object_mut() {
        object.insert("schema_version".to_owned(), Value::from(40));
        object.insert("resume_agents".to_owned(), Value::Bool(true));
    }
    value
}

/// v40 -> v41: `close_keeps_running`, the switch over what closing the run's last ordinary window
/// does (0.4.10 plan row 87, part 87a), written **on**.
///
/// The owner's ruling and not a behaviour carried forward (2026-11-14, R2: default on, written
/// into existing documents): every build before this one ended the run with that close, and the
/// switch is what keeps the old road a choice. Written rather than left to the reader's default,
/// as v30 wrote `quake_dismiss_on_blur` (§7.54c ①): the row is born now, so no reader has chosen.
/// One key, [`migrate_settings_v39_to_v40`]'s shape; no sibling is read.
fn migrate_settings_v40_to_v41(mut value: Value) -> Value {
    if let Some(object) = value.as_object_mut() {
        object.insert("schema_version".to_owned(), Value::from(41));
        object.insert("close_keeps_running".to_owned(), Value::Bool(true));
    }
    value
}

/// v41 -> v42: `first_hide_toast`, the receipt that the first put-away has been told on this
/// machine (0.4.10 plan row 87, part 87d; ruling R12), written **`NotShown`**.
///
/// Every reader of a v41 file meets the put-away for the first time with this build, so every one
/// of them is owed the sentence once. Written rather than left to the reader's default, as v39
/// wrote `web_pages_used`: the receipt's state is the step's statement, not an absence. One key,
/// [`migrate_settings_v38_to_v39`]'s shape; no sibling is read.
fn migrate_settings_v41_to_v42(mut value: Value) -> Value {
    if let Some(object) = value.as_object_mut() {
        object.insert("schema_version".to_owned(), Value::from(42));
        object.insert(
            "first_hide_toast".to_owned(),
            serde_json::to_value(crate::FirstHideToastV1::NotShown)
                .expect("a unit variant serialises"),
        );
    }
    value
}

/// v42 -> v43: `connectors`, the connectors' accounts (0.5.0 T-05-CONNECTOR-ACCOUNTS), written
/// **empty**: no build before this one held an account. One key, [`migrate_settings_v41_to_v42`]'s
/// shape; no sibling is read.
fn migrate_settings_v42_to_v43(mut value: Value) -> Value {
    if let Some(object) = value.as_object_mut() {
        object.insert("schema_version".to_owned(), Value::from(43));
        // v43's empty record, written as v43 wrote it: the record's type has grown since
        // (v44's `calendar`), and a step writes its own version's shape, not today's.
        object.insert(
            "connectors".to_owned(),
            serde_json::json!({ "mail": [], "minted": 0 }),
        );
    }
    value
}

/// v43 -> v44: `connectors.calendar`, the calendars read from an ICS address (0.5.0
/// T-05-ICS-READER), written **empty** into the `connectors` the document holds: no build before
/// this one read a calendar. One key, [`migrate_settings_v42_to_v43`]'s shape one level down; a
/// document with no `connectors` (one the v43 step never walked, its key's default in force) is
/// given the whole empty record, and nothing else of `connectors` is read or rewritten.
fn migrate_settings_v43_to_v44(mut value: Value) -> Value {
    if let Some(object) = value.as_object_mut() {
        object.insert("schema_version".to_owned(), Value::from(44));
        match object.get_mut("connectors").and_then(Value::as_object_mut) {
            Some(connectors) => {
                connectors.insert("calendar".to_owned(), Value::Array(Vec::new()));
            }
            None => {
                object.insert(
                    "connectors".to_owned(),
                    serde_json::json!({ "mail": [], "calendar": [], "minted": 0 }),
                );
            }
        }
    }
    value
}

/// v44 -> v45: `browser`, the person's named browser profiles (0.5.0 T-05-BROWSER-PROFILES),
/// written **empty**: no build before this one had a named profile. One key,
/// [`migrate_settings_v42_to_v43`]'s shape; no sibling is read — v44's `connectors` (its
/// calendars, T-05-ICS-READER) goes through as it came.
///
/// **v45's empty record, written as v45 writes it**: a literal and not today's
/// [`crate::BrowserV1`] serialised, because a step writes its own version's shape and the record's
/// type may grow after it.
fn migrate_settings_v44_to_v45(mut value: Value) -> Value {
    if let Some(object) = value.as_object_mut() {
        object.insert("schema_version".to_owned(), Value::from(45));
        object.insert(
            "browser".to_owned(),
            serde_json::json!({ "profiles": [], "minted": 0 }),
        );
    }
    value
}

/// v46 adds a named browser profile's optional `store` (0.5.0 T-05-BROWSER-PROFILES-MACOS): the
/// identifier of its WebKit store on macOS. No record a v45 document holds has one — no v45 build
/// opened a named profile on macOS — so the step writes the version and nothing else: a record
/// without the key is a record without a store.
fn migrate_settings_v45_to_v46(mut value: Value) -> Value {
    if let Some(object) = value.as_object_mut() {
        object.insert("schema_version".to_owned(), Value::from(46));
    }
    value
}

/// v47 adds the grant door's master switch `signed_in_profiles_always_allowed` (0.5.0
/// T-05-AGENTS-PAGE), written off: no earlier build had the switch, and off is its shipped answer.
fn migrate_settings_v46_to_v47(mut value: Value) -> Value {
    if let Some(object) = value.as_object_mut() {
        object.insert(
            "signed_in_profiles_always_allowed".to_owned(),
            Value::from(false),
        );
        object.insert("schema_version".to_owned(), Value::from(47));
    }
    value
}

/// v48 adds `browser.social_sites`, the sites the person has listed as social (0.5.0
/// T-05-BROWSER-TOOLS; the browser note §6), landing on the seed: no earlier build had a list,
/// and one that landed empty would let an agent act on every social site. A document with no
/// `browser` (a hand-written one) gains nothing: reading it gives the defaults, the seed among
/// them.
fn migrate_settings_v47_to_v48(mut value: Value) -> Value {
    if let Some(object) = value.as_object_mut() {
        object.insert("schema_version".to_owned(), Value::from(48));
        if let Some(browser) = object.get_mut("browser").and_then(Value::as_object_mut) {
            browser.insert(
                "social_sites".to_owned(),
                Value::from(crate::settings::social_sites_seed()),
            );
        }
    }
    value
}

/// v2 records the keyboard dialect that wrote the chords. A v1 file cannot
/// supply that fact, so it migrates explicitly to `unknown` and keeps the old
/// literal-modifier behaviour.
pub const KEYBINDINGS_MIGRATIONS: &[(u32, MigrationStep)] = &[(1, migrate_keybindings_v1_to_v2)];

fn migrate_keybindings_v1_to_v2(mut value: Value) -> Value {
    if let Some(object) = value.as_object_mut() {
        object.insert("schema_version".to_owned(), Value::from(2));
        object.insert("writing_platform".to_owned(), Value::from("unknown"));
    }
    value
}

/// Migration table for `profiles.json`. It is empty because this document is
/// **a list of departures**: a build that ships a sixth profile, retires a
/// fifth or retunes a fourth's arguments changes nothing here — an entry naming
/// an id this build has never heard of is a row that degrades, and a built-in
/// this file never mentions is a row the reader appends. Neither is a version.
pub const PROFILES_MIGRATIONS: &[(u32, MigrationStep)] = &[];

/// Migration table for `pins.json`. Empty for the same row-oriented reason as
/// profiles, and one of its own: this document's shape is *a list
/// of rows with a category and a target*, and a build that adds a fourth
/// category changes nothing about that shape — an entry naming a category this
/// build has never heard of is a row that is carried and not offered, which
/// `PinEntryV1` already does per row without a version. A step is owed only if
/// the row itself stops being `{kind, target}`.
pub const PINS_MIGRATIONS: &[(u32, MigrationStep)] = &[];

/// Migration table for `update-check.json`. One step, the first this table has
/// carried (0.4.6 ticket U-6): v1 -> v2 adds `skipped_tag`. The two halves of the
/// fallback chain still apply — a file written by a *newer* build is refused
/// rather than misread, which for this document means one extra question asked
/// of the releases page and nothing else.
pub const UPDATE_CHECK_MIGRATIONS: &[(u32, MigrationStep)] = &[(1, migrate_update_check_v1_to_v2)];

/// Migration table for `release-keys.json` (0.4.10 plan row 102). Empty: v1 is the first version.
pub const RELEASE_KEYS_MIGRATIONS: &[(u32, MigrationStep)] = &[];

/// Migration table for `grants.json` (0.5.0 T-05-CARD). Empty: v1 is the first version.
pub const GRANTS_MIGRATIONS: &[(u32, MigrationStep)] = &[];

/// v1 -> v2: the version the reader skipped, written **`null`**.
///
/// [`migrate_settings_v3_to_v4`]'s shape — the absence of a choice — for its
/// reason: a v1 build had no **Skip this version**, so no v1 reader has skipped
/// anything, and any tag written here would be a decision nobody made. The other
/// three fields are carried as they are.
fn migrate_update_check_v1_to_v2(mut value: Value) -> Value {
    if let Some(object) = value.as_object_mut() {
        object.insert("schema_version".to_owned(), Value::from(2));
        object.insert("skipped_tag".to_owned(), Value::Null);
    }
    value
}

/// Migration table for `session.json`. Schema v2 adds the runtime theme and maps every v1 session
/// to the historical dark default.
pub const SESSION_MIGRATIONS: &[(u32, MigrationStep)] = &[
    (1, migrate_session_v1_to_v2),
    (2, migrate_session_v2_to_v3),
    (3, migrate_session_v3_to_v4),
    (4, migrate_session_v4_to_v5),
    (5, migrate_session_v5_to_v6),
    (6, migrate_session_v6_to_v7),
    (7, migrate_session_v7_to_v8),
    (8, migrate_session_v8_to_v9),
    (9, migrate_session_v9_to_v10),
    (10, migrate_session_v10_to_v11),
    (11, migrate_session_v11_to_v12),
    (12, migrate_session_v12_to_v13),
    (13, migrate_session_v13_to_v14),
    (14, migrate_session_v14_to_v15),
    (15, migrate_session_v15_to_v16),
    (16, migrate_session_v16_to_v17),
    (17, migrate_session_v17_to_v18),
];

fn migrate_session_v1_to_v2(mut value: Value) -> Value {
    if let Some(object) = value.as_object_mut() {
        object.insert("schema_version".to_owned(), Value::from(2));
        object.insert("theme".to_owned(), Value::from("dark"));
    }
    value
}

fn migrate_session_v2_to_v3(mut value: Value) -> Value {
    if let Some(object) = value.as_object_mut() {
        object.insert("schema_version".to_owned(), Value::from(3));
        object.insert("cursor_style".to_owned(), Value::from("bar"));
    }
    value
}

fn migrate_session_v3_to_v4(mut value: Value) -> Value {
    if let Some(object) = value.as_object_mut() {
        object.insert("schema_version".to_owned(), Value::from(4));
    }
    value
}

fn migrate_session_v4_to_v5(mut value: Value) -> Value {
    if let Some(object) = value.as_object_mut() {
        object.insert("schema_version".to_owned(), Value::from(5));
        object.insert("tab_layout".to_owned(), Value::from("horizontal"));
        object.insert("sidebar_mode".to_owned(), Value::from("expanded"));
    }
    value
}

/// v5 -> v6: `profile_id` becomes a **stable profile slug** everywhere it appears.
///
/// The migration `docs/M2-persistence-schema-v1.md` §3.3 predicted in as many words:
/// "profile 系统落地后,这个字段的语义升级为真正的 `ProfileId`,是一次 `schema_version`
/// bump 加一次一次性迁移(把可执行路径映射到新建的默认 profile)". The profile system has
/// landed, so this is that migration.
///
/// **What was on disk.** Two conventions at once, which is the whole reason a migration is
/// owed rather than a read-time guess. §3.3 specified the v1 transitional value as the
/// normalized path of the shell that started the pane (`C:\Program Files\PowerShell\7\pwsh.exe`),
/// and the fixtures in this crate carry exactly that; the application, meanwhile, has always
/// written the short id `"pwsh"`. A field with two spellings is a field that cannot be compared,
/// and `recent`'s dedup key is `profile_id + cwd + manual_name` — so the same shell in the same
/// folder was already capable of occupying two Recent rows.
///
/// **Why the slug won** (ruling 2026-08-10): a path is neither stable nor an identity. `pwsh.exe`
/// moves between `%ProgramFiles%`, the Store alias and `PATH` without the user doing anything,
/// `BT_SHELL` moves it anywhere at all, and two profiles may legitimately run one binary — which
/// is precisely what "PowerShell" and a future "PowerShell with different arguments" would do.
///
/// **Rule 3 ("迁移函数只做结构升级,不做语义修复") is not bent here.** This is not a repair of a
/// damaged value; it is the schema's own vocabulary being restated, exactly as §3.3 scheduled.
/// The step rewrites nothing else, and every `profile_id` it does not recognize is **left
/// verbatim** — see [`profile_slug`].
///
/// It is also the first step to walk *below* the top-level object. Every earlier one inserted a
/// key beside `schema_version`; this one has to reach every `term` leaf of every tab's tree and
/// every `term` seed in `recent`, because that is where the field it renames actually lives.
///
/// **`recent[].key` is deliberately left alone**, and that is not an oversight even though the
/// key is documented as `profile_id + cwd + manual_name` and therefore now disagrees with the
/// seed beside it. The key is write-only state: `SeedVault::from_persisted` reads only `seed` and
/// `timestamp` and never the key, and `to_persisted` recomputes it from the seed on every save —
/// so a stale key is inert on disk and is gone the first time the vault is written. Rewriting it
/// here would mean this crate reconstructing a key format §3.5 explicitly says it neither
/// computes nor validates, in order to fix something nothing reads.
fn migrate_session_v5_to_v6(mut value: Value) -> Value {
    if let Some(object) = value.as_object_mut() {
        object.insert("schema_version".to_owned(), Value::from(6));
        if let Some(tabs) = object.get_mut("tabs").and_then(Value::as_array_mut) {
            for tab in tabs {
                if let Some(root) = tab.get_mut("root") {
                    migrate_profile_ids_in_tree(root);
                }
            }
        }
        if let Some(recent) = object.get_mut("recent").and_then(Value::as_array_mut) {
            for entry in recent {
                if let Some(seed) = entry.get_mut("seed") {
                    migrate_profile_id_in_leaf(seed);
                }
            }
        }
    }
    value
}

/// v6 -> v7: which page each Files column was on (R1).
///
/// The second step to walk below the top-level object, and unlike
/// `v5_to_v6` it walks the tabs' trees **and not `recent`**. That is not an
/// omission: a vault entry's seed is a [`RecentSeedV1`](crate::RecentSeedV1),
/// which for a column is `{ root }` and nothing else — the whole of what a closed
/// tab can be rebuilt from — so there is no column state there to give a page to.
/// Inserting a key into it would write a field the schema does not have, and the
/// reader would drop it on the next save.
///
/// Every document written before this one was written by a build with a single
/// page, so `"files"` is not a default being imposed — it is the state those
/// columns were provably in.
fn migrate_session_v6_to_v7(mut value: Value) -> Value {
    if let Some(object) = value.as_object_mut() {
        object.insert("schema_version".to_owned(), Value::from(7));
        if let Some(tabs) = object.get_mut("tabs").and_then(Value::as_array_mut) {
            for tab in tabs {
                if let Some(root) = tab.get_mut("root") {
                    migrate_files_views_in_tree(root);
                }
            }
        }
    }
    value
}

/// **v7 → v8 — the version alone, and that is the whole step.**
///
/// v8 exists because [`crate::RecentSeedV1`] gained a third shape (`preview`)
/// for the tab shape §7.1.6h added. Nothing in a v7 document acquires a field, a
/// meaning or a default: no v7 build could write a `preview` seed, so every
/// entry in an old vault is already exactly what it should be at v8 and a step
/// that touched one would be inventing a fact rather than upgrading a structure
/// (rule 3, this file's own header).
///
/// The version still has to move, and the reason is the reader on the *other*
/// side: `RecentSeedV1` has no `#[serde(other)]` arm, so a v7 build handed a
/// document containing a `preview` seed would fail to parse it altogether. With
/// the version bumped it refuses for the right reason instead — §5.4's
/// future-version refusal, which is a sentence the user can act on ("this file
/// was written by a newer Folio") rather than a corruption report about a file
/// that is perfectly well formed.
fn migrate_session_v7_to_v8(mut value: Value) -> Value {
    if let Some(object) = value.as_object_mut() {
        object.insert("schema_version".to_owned(), Value::from(8));
    }
    value
}

/// **v8 → v9 — `window` becomes `windows[]`, and the old document is window
/// zero.**
///
/// The step `docs/M2-persistence-schema-v1.md` §3.1 wrote down in v1 and left
/// unpaid for seven versions: "多窗口落地时用 schema_version bump 把 `window`
/// 升格为 `windows[]`". Multiwindow slice D is that day.
///
/// **Four keys move and nothing else happens.** `window`, `tab_layout`,
/// `sidebar_mode`, `tabs` and `active_tab` were all sentences about the one
/// window a v8 document could describe, so they go inside the one entry a v8
/// document becomes; `theme`, `cursor_style` and `recent` stay where they are,
/// because they were never about a window at all — they are the process's
/// (`docs/DESIGN.md` §2.4's own question, asked of a file). No value is
/// invented, reinterpreted or dropped: a reader who upgrades and looks at their
/// window sees the window they left, in the place they left it, wearing the rail
/// they left it wearing.
///
/// **The wrap is unconditional**, even for a document whose `tabs` is empty.
/// Deciding here that an empty tab list "means no window" would be this step
/// answering a product question (rule 3: 迁移函数只做结构升级,不做语义修复) —
/// the reader already has that rule and applies it to every entry, old and new
/// alike, rather than only to the one that came through here.
///
/// A key that is somehow missing is left missing rather than defaulted, for the
/// same reason: [`SessionWindowV1`](crate::SessionWindowV1) carries `#[serde(default)]`
/// on exactly the fields whose absence has a right answer, and a migration that
/// wrote those defaults in would be making a claim the reader is better placed
/// to make.
fn migrate_session_v8_to_v9(mut value: Value) -> Value {
    if let Some(object) = value.as_object_mut() {
        object.insert("schema_version".to_owned(), Value::from(9));
        let mut window = serde_json::Map::new();
        for (was, becomes) in [
            ("window", "placement"),
            ("tab_layout", "tab_layout"),
            ("sidebar_mode", "sidebar_mode"),
            ("tabs", "tabs"),
            ("active_tab", "active_tab"),
        ] {
            if let Some(moved) = object.remove(was) {
                window.insert(becomes.to_owned(), moved);
            }
        }
        object.insert(
            "windows".to_owned(),
            Value::Array(vec![Value::Object(window)]),
        );
    }
    value
}

/// v9 -> v10: where each pane's focus card aims its window (§7.1.6b′, user ruling 2026-08-21).
///
/// `v6_to_v7`'s shape on the other kind of leaf, and it walks the same two places for the same
/// reason: **the tabs' trees and not `recent`**. A vault entry's seed for a shell is
/// `{ profile_id, cwd, manual_name }` — the whole of what a closed tab can be rebuilt from — and a
/// card's aim is not part of rebuilding one; inserting a key there would write a field the schema
/// does not have.
///
/// It walks `windows[]` rather than a top-level `tabs`, which is the one difference from
/// `v6_to_v7`: v9 moved the tab list inside a window object, and a step written against the older
/// shape would silently touch nothing at all.
///
/// The answer written is `0` — the tail — because that is where every card has looked since F2.
fn migrate_session_v9_to_v10(mut value: Value) -> Value {
    if let Some(object) = value.as_object_mut() {
        object.insert("schema_version".to_owned(), Value::from(10));
        if let Some(windows) = object.get_mut("windows").and_then(Value::as_array_mut) {
            for window in windows {
                let Some(tabs) = window.get_mut("tabs").and_then(Value::as_array_mut) else {
                    continue;
                };
                for tab in tabs {
                    if let Some(root) = tab.get_mut("root") {
                        migrate_card_skips_in_tree(root);
                    }
                }
            }
        }
    }
    value
}

/// Walks a persisted layout tree, giving every `term` leaf its aim.
///
/// Structurally recursive over `children` for [`migrate_profile_ids_in_tree`]'s reason.
fn migrate_card_skips_in_tree(node: &mut Value) {
    if let Some(children) = node.get_mut("children").and_then(Value::as_array_mut) {
        for child in children {
            migrate_card_skips_in_tree(child);
        }
    }
    migrate_card_skip_in_leaf(node);
}

/// The insert itself, on one `term`-shaped object. Gated on `kind` for
/// [`migrate_profile_id_in_leaf`]'s reason, and it leaves a `card_skip` that is somehow already
/// there alone: a key this step did not write is a key some other writer meant.
fn migrate_card_skip_in_leaf(leaf: &mut Value) {
    let Some(object) = leaf.as_object_mut() else {
        return;
    };
    if object.get("kind").and_then(Value::as_str) != Some("term") {
        return;
    }
    if !object.contains_key("card_skip") {
        object.insert("card_skip".to_owned(), Value::from(0));
    }
}

/// **v10 → v11 — a preview row may name a page, and no v10 row does** (Web 预览块 W2 片③, user
/// ruling 2026-08-22).
///
/// `v7_to_v8`'s step exactly, and for its sentence: the bump exists for a distinction no v10
/// document can draw. Every string a v10 build ever wrote into a pane's `cur`, a pool row's `path`
/// or a `preview` vault seed was a path on a disk, which is precisely what
/// [`PreviewSourceV1`](crate::PreviewSourceV1)'s default says — so the honest step writes no field
/// and invents no key (rule 3: 迁移函数只做结构升级,不做语义修复).
///
/// **The version is still owed.** Nothing in this crate refuses an unknown key, so a v10 build
/// handed a v11 document would read `http://localhost:5173/app` out of `cur` as a *path* and hand
/// it to a filesystem — a silent misreading rather than a refusal. The version number is what turns
/// that into §5.4's future-version refusal, which is a sentence the reader can act on ("this file
/// was written by a newer Folio").
fn migrate_session_v10_to_v11(mut value: Value) -> Value {
    if let Some(object) = value.as_object_mut() {
        object.insert("schema_version".to_owned(), Value::from(11));
    }
    value
}

/// **v11 → v12 — a window may be the one a global key summons, and no v11 window is** (0.2
/// 快捷终端, `docs/DESIGN.md` §7.54).
///
/// `v10_to_v11`'s step exactly, and for its sentence: the bump exists for a distinction no v11
/// document can draw. Every window a v11 build ever wrote was an ordinary one, which is precisely
/// what [`SessionWindowV1::quake`](crate::SessionWindowV1)'s default says — so the honest step
/// writes no field and invents no key (rule 3: 迁移函数只做结构升级，不做语义修复).
///
/// **The version is still owed**, and here more literally than in v11's case. A v11 build handed a
/// v12 document would read the quake window as an ordinary one and open it — visible, at the
/// saved rectangle, with no key to dismiss it and the `always_on_top` posture of whatever the
/// settings file happened to say. That is not a misreading a person could diagnose; the version
/// number is what turns it into §5.4's future-version refusal, which is a sentence they can act
/// on.
fn migrate_session_v11_to_v12(mut value: Value) -> Value {
    if let Some(object) = value.as_object_mut() {
        object.insert("schema_version".to_owned(), Value::from(12));
    }
    value
}

/// **v13 takes the number and nothing else** (rule 3).
///
/// [`crate::SessionWindowV1::quake_placements`] is a list of rectangles a reader's *hand* made,
/// and no v12 document can contain one: the build that wrote it had no way to record the gesture.
/// The absent key and the empty list are therefore the same sentence, which is exactly the
/// condition under which this ladder's steps are allowed to be one line.
fn migrate_session_v12_to_v13(mut value: Value) -> Value {
    if let Some(object) = value.as_object_mut() {
        object.insert("schema_version".to_owned(), Value::from(13));
    }
    value
}

/// **v14 takes the number and nothing else** (rule 3), on v13's own argument.
///
/// [`crate::TermLeafV1::last_command`] is the line a shell was last told to run, and no v12 or v13
/// document can carry one: the builds that wrote them never read a command mark into the file. The
/// absent key and the empty string are therefore the same sentence — "this pane has no remembered
/// line" — which is the condition under which a step on this ladder is allowed to be one line.
fn migrate_session_v13_to_v14(mut value: Value) -> Value {
    if let Some(object) = value.as_object_mut() {
        object.insert("schema_version".to_owned(), Value::from(14));
    }
    value
}

/// **v15 takes the number and nothing else** (rule 3), and the empty list is the whole of what a
/// v14 document can honestly say.
///
/// [`crate::SessionV1::recent_folders`] records a gesture — a reader pointing a files column at a
/// folder — and no build before this one watched for it, so there is no older key to read the
/// answer out of and nothing to reconstruct it from. A step that invented rows here would be
/// filling the reader's list with places it had guessed at; the absent key and the empty list are
/// the same sentence, which is the condition under which a step of this ladder is one line.
fn migrate_session_v14_to_v15(mut value: Value) -> Value {
    if let Some(object) = value.as_object_mut() {
        object.insert("schema_version".to_owned(), Value::from(15));
    }
    value
}

/// **v16 takes the number and nothing else** (rule 3), and no record is the whole of what a v15
/// document can honestly say.
///
/// [`crate::TermLeafV1::agent`] is what an agent's own hook said from inside a pane, and no build
/// before this one kept it, so there is no older key to read it out of. A pane restored from a v15
/// document comes back as its profile, exactly as it did under the build that wrote it.
fn migrate_session_v15_to_v16(mut value: Value) -> Value {
    if let Some(object) = value.as_object_mut() {
        object.insert("schema_version".to_owned(), Value::from(16));
    }
    value
}

/// **v17 takes the number and nothing else** (rule 3): a v16 agent record keeps no launch, and
/// "not read" is not "read, and empty".
///
/// [`crate::AgentRecordV1::launch`] is what the agent's own hook read of how the agent was started,
/// and no build before this one read it. A record migrated from v16 has no `launch` key, and its
/// pane resumes exactly as the build that wrote it resumed it — with the vendor's own defaults, and
/// no line about arguments it never knew of.
fn migrate_session_v16_to_v17(mut value: Value) -> Value {
    if let Some(object) = value.as_object_mut() {
        object.insert("schema_version".to_owned(), Value::from(17));
    }
    value
}

/// **v18 takes the number and invents no id** (rule 3): a v17 pane has no session id, and an id
/// made up here would be no session the registry issued. A pane read without one is a new session
/// ([`crate::TermLeafV1::session`]).
fn migrate_session_v17_to_v18(mut value: Value) -> Value {
    if let Some(object) = value.as_object_mut() {
        object.insert("schema_version".to_owned(), Value::from(18));
    }
    value
}

/// Walks a persisted layout tree, giving every `files` leaf its page.
///
/// Structurally recursive over `children` for the reason
/// [`migrate_profile_ids_in_tree`] gives: a node shape this build does not
/// recognize is a node whose children it must still not lose.
fn migrate_files_views_in_tree(node: &mut Value) {
    if let Some(children) = node.get_mut("children").and_then(Value::as_array_mut) {
        for child in children {
            migrate_files_views_in_tree(child);
        }
    }
    migrate_files_view_in_leaf(node);
}

/// The insert itself, on one `files`-shaped object. Gated on `kind` for
/// [`migrate_profile_id_in_leaf`]'s reason, and it leaves a `view` that is
/// somehow already there alone: a key this step did not write is a key some other
/// writer meant.
fn migrate_files_view_in_leaf(leaf: &mut Value) {
    let Some(object) = leaf.as_object_mut() else {
        return;
    };
    if object.get("kind").and_then(Value::as_str) != Some("files") {
        return;
    }
    if !object.contains_key("view") {
        object.insert("view".to_owned(), Value::from("files"));
    }
}

/// Walks a persisted layout tree, migrating the `profile_id` of every `term` leaf.
///
/// Structural recursion over `children` rather than over the two node types this build happens to
/// know: a migration reads documents written by *older* builds, and a node shape it does not
/// recognize is a node whose children it must still not lose. Anything without `children` and
/// without a `term` kind is passed over untouched.
fn migrate_profile_ids_in_tree(node: &mut Value) {
    if let Some(children) = node.get_mut("children").and_then(Value::as_array_mut) {
        for child in children {
            migrate_profile_ids_in_tree(child);
        }
    }
    migrate_profile_id_in_leaf(node);
}

/// The rewrite itself, on one `term`-shaped object.
///
/// Gated on `kind == "term"` rather than on the mere presence of a `profile_id` key, so a future
/// leaf kind that happens to carry a field of that name is not quietly rewritten by a step that
/// knows nothing about it.
fn migrate_profile_id_in_leaf(leaf: &mut Value) {
    let Some(object) = leaf.as_object_mut() else {
        return;
    };
    if object.get("kind").and_then(Value::as_str) != Some("term") {
        return;
    }
    let Some(current) = object.get("profile_id").and_then(Value::as_str) else {
        return;
    };
    let slug = profile_slug(current).to_owned();
    object.insert("profile_id".to_owned(), Value::from(slug));
}

/// The v6 slug for a v5 `profile_id`, which may be a slug already, an executable path, or
/// something this build has never seen.
///
/// The table is keyed on the executable's **file name**, case-insensitively, because that is the
/// only part of a Windows shell path that carries the identity: the directories differ between an
/// MSI install, a `winget` install and a Store alias, and none of those differences means the user
/// picked a different profile.
///
/// **The two PowerShells map to two slugs**, and this reverses an earlier reading of the same
/// ruling. While the application offered a single `PowerShell` profile whose resolution order ran
/// `BT_SHELL` → PowerShell 7 → Windows PowerShell, which end a machine landed on was a fact about
/// the machine rather than a choice, and one slug was right. The application now offers the two as
/// separate profiles (Windows Terminal's arrangement, and the one a person with both installed
/// expects), so which of them a pane was running is again something the user picked — and the
/// executable a v1–v5 document recorded is the only surviving record of it. Folding both onto
/// `"pwsh"` would spend that record: a pane that ran 5.1 would come back as PowerShell 7 wherever
/// one is installed, which is a different shell with a different language version, and no later
/// build could recover what it had been.
///
/// **An unrecognized value is returned verbatim**, and is not mapped to the default profile. The
/// two are not the same promise: mapping here would erase, permanently and at the next write, a
/// value that a newer build or a hand edit may well understand, whereas keeping it costs only that
/// *this* build shows the pane under the default profile — which is §5.4's 逐叶降级 ("未知
/// profile → 默认") already doing its job at read time, every launch, reversibly. A migration is
/// forever; a degradation is for as long as the build lacks the profile.
///
/// This table is a **historical mapping and not a registry**. It names the executables that
/// Folio actually wrote into v1–v5 documents, plus the slugs those become; the live list
/// of profiles is the application's, and this crate deliberately still has no opinion about which
/// profiles exist (see [`crate::layout::TermLeafV1`]).
fn profile_slug(current: &str) -> &str {
    let file_name = current.rsplit(['\\', '/']).next().unwrap_or(current).trim();
    match () {
        // The two PowerShells are two profiles and always were two programs;
        // this build is simply the first one that has a name for the second.
        // A v1–v5 document recorded the executable that *actually ran*, so the
        // path is a record of which of them it was, and mapping both onto one
        // slug would spend that record to save a line — a pane that ran
        // `powershell.exe` would come back as PowerShell 7 on a machine that has
        // one, which is a different shell with a different language version.
        () if file_name.eq_ignore_ascii_case("pwsh.exe") => "pwsh",
        () if file_name.eq_ignore_ascii_case("powershell.exe") => "winps",
        () if file_name.eq_ignore_ascii_case("wsl.exe") => "wsl",
        () if file_name.eq_ignore_ascii_case("cmd.exe") => "cmd",
        () if file_name.eq_ignore_ascii_case("bash.exe")
            || file_name.eq_ignore_ascii_case("git-bash.exe") =>
        {
            "gitbash"
        }
        () => current,
    }
}

/// Why a read fell back to defaults — surfaced so the caller can build the
/// "显式告警,绝不假装成功" (§5.3/§5.4) message. Never constructed for the
/// "file simply doesn't exist yet" case — see [`ReadReport::NotFound`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FallbackReason {
    /// The file exists but could not even be opened/read (permission
    /// denied, locked by another process, etc.) — distinct from a parse
    /// failure because the bytes were never obtained.
    Io(String),
    /// The bytes were read but are not valid JSON, or do not match the
    /// expected shape at the schema version they claim.
    ParseError(String),
    /// §1.3 rule 2: the file's `schema_version` is newer than this build
    /// understands. Never partially parsed — see this module's doc comment.
    FutureSchemaVersion { found: u32, current: u32 },
    /// The file's `schema_version` is older than current, but no migration
    /// step is registered to bridge from it — this build cannot have
    /// written such a file (nothing precedes v1), so this only fires for
    /// hand-edited or foreign files.
    NoMigrationPath { found: u32 },
    /// **The file is larger than any document this crate writes** (review row
    /// R4-9). Refused on its size alone, before a byte of it is read, so an
    /// oversized file costs a `stat` rather than the memory to hold it.
    TooLarge { bytes: u64, cap: u64 },
}

/// **The most any document this crate reads may be** (review row R4-9).
///
/// Every read here used to be a `std::fs::read` of whatever was at the path,
/// which is the whole file however large — so a `session.json` grown to a
/// gigabyte, by a hand edit or by a disk that repeated a block, was held in
/// memory in full before the first frame and again as a `serde_json::Value`
/// during migration.
///
/// Sixteen mebibytes is deliberately far above anything this product writes and
/// far below anything that hurts: the largest of these documents in practice is
/// a `session.json` with a few hundred tabs in it, which is tens of kilobytes,
/// and the ceiling is here to stop the pathological case rather than to police
/// the ordinary one. A file over it is refused whole, kept, and reported.
pub const MAX_DOCUMENT_BYTES: u64 = 16 * 1024 * 1024;

/// Outcome of a `read_settings`/`read_session` call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReadReport {
    /// No file was there. §5.4 case 1: the normal first-run state, not an
    /// error — callers must not alert on this.
    NotFound,
    /// Parsed successfully (after migration, if any) at the current schema
    /// version.
    Loaded,
    /// The file existed and was read, but could not be used as-is; the
    /// returned value is `T::default()`. §5.4 case 2: callers must alert,
    /// naming the file and `reason`.
    FellBackToDefaults {
        reason: FallbackReason,
        /// **Where the bytes that were refused now are** (review row R4-3).
        ///
        /// The read path used to leave the file alone and say one line on
        /// `stderr`, and the next write then replaced it — so a document
        /// somebody had spent an afternoon hand-editing was gone, with the
        /// only account of it in a console nobody was watching. Now the
        /// refused bytes are kept beside the file under a
        /// `.rejected-<timestamp>` name before anything can overwrite them,
        /// and this is where they went, so the caller can say it out loud.
        ///
        /// `None` when there was nothing to keep — the bytes were never
        /// obtained ([`FallbackReason::Io`]) — or when the keeping itself
        /// failed, which is a directory nobody can write and therefore a
        /// directory where the original is in no danger either.
        kept: Option<std::path::PathBuf>,
    },
}

/// **Whether a refused document's bytes are kept beside it as it is read**
/// (review row R4-3), or left exactly where they are for the caller to keep
/// later.
///
/// Keeping writes into the document's own folder — a `.rejected-<stamp>` copy,
/// or the oversized file renamed away — and a caller that may write nothing
/// durable yet (an update's trial, `bt-app`'s `update_trial`, ticket U-13)
/// reads with [`Keeping::Owed`]: the refusal is reported the same way, with
/// `kept: None`, and the file is untouched. The caller keeps it later by reading
/// again with [`Keeping::Now`], which applies the whole chain to whatever is
/// there then.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Keeping {
    /// Keep the refused bytes now — every read before U-13, and every read
    /// outside a trial.
    Now,
    /// Keep nothing: the caller owes the keeping.
    Owed,
}

impl ReadReport {
    /// **Whether a read with [`Keeping::Owed`] left a keeping owed**: the file
    /// was refused with its bytes in reach (every reason but
    /// [`FallbackReason::Io`], where nothing was obtained and there is nothing
    /// to keep).
    #[must_use]
    pub fn owes_a_copy(&self) -> bool {
        matches!(
            self,
            Self::FellBackToDefaults { reason, kept: None } if !matches!(reason, FallbackReason::Io(_))
        )
    }
}

#[derive(Deserialize)]
struct VersionEnvelope {
    schema_version: u32,
}

/// Applies `read_with_fallback`'s §5.4 chain for one file: missing → silent
/// default; unparseable/future-version → default + explicit reason;
/// otherwise the deserialized value (after migration, if the file was
/// behind current). Never panics — every branch returns a value. A refused
/// file's bytes are kept beside it, or not, as `keeping` says ([`Keeping`]).
pub(crate) fn read_with_fallback<T>(
    path: &Path,
    current_version: u32,
    migrations: &[(u32, MigrationStep)],
    keeping: Keeping,
) -> (T, ReadReport)
where
    T: DeserializeOwned + Default,
{
    let (value, report, _loaded_bytes) =
        read_with_fallback_bytes(path, current_version, migrations, keeping);
    (value, report)
}

/// **The bytes a read of one document had in hand**, beside its [`ReadReport`]
/// (`docs/plans/design/settings-reread-2026-10-11.md` §3.1 and revision (b)10).
///
/// A store's revision is the bytes Folio last read or wrote, and a document
/// refused at start is the revision the next write replaces — so a refusal with
/// its bytes in hand hands them back, beside the default document it stands in
/// for. Shared ([`Arc`]) because one buffer is the revision, and later the job
/// and its receipt, without a copy of a document that may be 16 MiB.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DocumentBytes {
    /// No file was there ([`ReadReport::NotFound`]).
    Absent,
    /// A file was there and no bytes of it were obtained: it would not open, or
    /// it was over [`MAX_DOCUMENT_BYTES`] and refused on its size alone.
    Unobtained,
    /// The bytes that parsed to the returned document.
    Loaded(Arc<[u8]>),
    /// The bytes of a document that was refused; the returned document is the
    /// default.
    Refused { bytes: Arc<[u8]> },
}

impl DocumentBytes {
    /// The bytes, loaded or refused — what the file held, when that is known.
    #[must_use]
    pub fn into_bytes(self) -> Option<Arc<[u8]>> {
        match self {
            Self::Loaded(bytes) | Self::Refused { bytes } => Some(bytes),
            Self::Absent | Self::Unobtained => None,
        }
    }
}

/// [`read_with_fallback`], also returning the bytes the read had in hand
/// ([`DocumentBytes`]): those of a loaded document, and those of a refused one.
pub(crate) fn read_with_fallback_bytes<T>(
    path: &Path,
    current_version: u32,
    migrations: &[(u32, MigrationStep)],
    keeping: Keeping,
) -> (T, ReadReport, DocumentBytes)
where
    T: DeserializeOwned + Default,
{
    let now = keeping == Keeping::Now;
    let bytes = match read_bounded(path, MAX_DOCUMENT_BYTES) {
        Ok(bytes) => bytes,
        Err(BoundedRead::NotFound) => {
            return (T::default(), ReadReport::NotFound, DocumentBytes::Absent);
        }
        Err(BoundedRead::Io(message)) => {
            // Nothing was obtained, so there is nothing to keep: the file is
            // exactly as it was and this build simply could not open it.
            return (
                T::default(),
                ReadReport::FellBackToDefaults {
                    reason: FallbackReason::Io(message),
                    kept: None,
                },
                DocumentBytes::Unobtained,
            );
        }
        Err(BoundedRead::TooLarge { bytes }) => {
            return (
                T::default(),
                ReadReport::FellBackToDefaults {
                    reason: FallbackReason::TooLarge {
                        bytes,
                        cap: MAX_DOCUMENT_BYTES,
                    },
                    // Moved rather than copied — see [`keep_oversized`].
                    kept: if now { keep_oversized(path) } else { None },
                },
                DocumentBytes::Unobtained,
            );
        }
    };

    // Every refusal below this line has the bytes in hand, so every one of them
    // keeps them. One call rather than five sites, so a reason added later
    // cannot be the one that forgets.
    match parse_document::<T>(&bytes, current_version, migrations) {
        Ok(value) => (
            value,
            ReadReport::Loaded,
            DocumentBytes::Loaded(bytes.into()),
        ),
        Err(reason) => (
            T::default(),
            ReadReport::FellBackToDefaults {
                kept: if now {
                    keep_rejected(path, &bytes)
                } else {
                    None
                },
                reason,
            },
            DocumentBytes::Refused {
                bytes: bytes.into(),
            },
        ),
    }
}

/// **The one reading of a document's bytes** — the half of
/// [`read_with_fallback`] that has nothing to do with a disk.
///
/// Split out so that a document which arrives some other way than off its own
/// path — a part of an exported bundle (`crate::export`) — is read by exactly
/// the chain a hand-edited file is: the version envelope first, a future version
/// refused whole and never partly parsed, an older one walked forward through
/// `migrations`, and the typed parse last. A second reader for the same document
/// would be a second place for the rules to drift apart.
pub(crate) fn parse_document<T>(
    bytes: &[u8],
    current_version: u32,
    migrations: &[(u32, MigrationStep)],
) -> Result<T, FallbackReason>
where
    T: DeserializeOwned,
{
    let envelope: VersionEnvelope =
        serde_json::from_slice(bytes).map_err(|e| FallbackReason::ParseError(e.to_string()))?;

    if envelope.schema_version > current_version {
        return Err(FallbackReason::FutureSchemaVersion {
            found: envelope.schema_version,
            current: current_version,
        });
    }

    if envelope.schema_version < current_version {
        let value: Value =
            serde_json::from_slice(bytes).map_err(|e| FallbackReason::ParseError(e.to_string()))?;
        let migrated = migrate_value(value, envelope.schema_version, current_version, migrations)
            .map_err(|found| FallbackReason::NoMigrationPath { found })?;
        return serde_json::from_value::<T>(migrated)
            .map_err(|e| FallbackReason::ParseError(e.to_string()));
    }

    serde_json::from_slice::<T>(bytes).map_err(|e| FallbackReason::ParseError(e.to_string()))
}

/// Why [`read_bounded`] answered with nothing.
pub(crate) enum BoundedRead {
    NotFound,
    Io(String),
    TooLarge { bytes: u64 },
}

/// **Every byte this crate reads off a disk passes through here** (review row
/// R4-9).
///
/// The size is asked of the directory entry first, so a file over the ceiling
/// costs a `stat` and no memory at all; then the read itself is taken through
/// `Read::take` at the same ceiling, because a file can grow between the two and
/// the second bound is the one that is actually true of the bytes in hand. A
/// file that grew past the ceiling in that window reads as oversized, which is
/// the answer a `stat` a moment later would have given.
pub(crate) fn read_bounded(path: &Path, cap: u64) -> Result<Vec<u8>, BoundedRead> {
    use std::io::Read;

    let metadata = match std::fs::metadata(path) {
        Ok(metadata) => metadata,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Err(BoundedRead::NotFound),
        Err(e) => return Err(BoundedRead::Io(e.to_string())),
    };
    if metadata.len() > cap {
        return Err(BoundedRead::TooLarge {
            bytes: metadata.len(),
        });
    }
    let file = match bt_platform::file_reads::open(bt_platform::file_reads::Lane::Settings, path) {
        Ok(file) => file,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Err(BoundedRead::NotFound),
        Err(e) => return Err(BoundedRead::Io(e.to_string())),
    };
    // `cap + 1` so that a file which reached exactly the ceiling reads whole and
    // one which passed it is caught rather than silently truncated into a parse
    // error about a document nobody wrote.
    let mut bytes = Vec::new();
    if let Err(e) = file.take(cap + 1).read_to_end(&mut bytes) {
        return Err(BoundedRead::Io(e.to_string()));
    }
    if bytes.len() as u64 > cap {
        return Err(BoundedRead::TooLarge {
            bytes: bytes.len() as u64,
        });
    }
    Ok(bytes)
}

/// **What one stable read of a document found** (`docs/plans/design/settings-reread-2026-10-11.md`,
/// revision (b)9): the storage worker's read, for a re-read and for a conditional write's
/// precondition alike.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StableRead {
    /// No file is under the name.
    Absent,
    /// A file is there and its bytes were not obtained: it would not open or read, or it is
    /// over [`MAX_DOCUMENT_BYTES`]. Nothing is known about what it holds.
    Unobtained(String),
    /// The file's bytes, read whole while the file stood still.
    Bytes(Arc<[u8]>),
    /// The file changed while it was being read — its length, modified time or birth time
    /// moved, or it went away. The bytes in hand are not a document anybody saved.
    MovedDuringRead,
}

/// **Read `path` while it stands still**: its metadata, the bounded read
/// ([`read_bounded`], the settings lane), then its metadata again. A writer that changed the
/// file in between is answered [`StableRead::MovedDuringRead`], never with the bytes it was in
/// the middle of writing. On the storage worker only: it waits for the disk.
pub fn read_stable(worker: &WorkerCtx, path: &Path) -> StableRead {
    read_stable_between(worker, path, || {})
}

/// [`read_stable`], with `between` run after the bytes are in hand and before the metadata is
/// asked again — where a racing writer lands. [`read_stable`] passes nothing.
pub fn read_stable_between(worker: &WorkerCtx, path: &Path, between: impl FnOnce()) -> StableRead {
    let _ = worker;
    let before = match std::fs::metadata(path) {
        Ok(metadata) => Standing::of(&metadata),
        Err(error) if error.kind() == io::ErrorKind::NotFound => return StableRead::Absent,
        Err(error) => return StableRead::Unobtained(error.to_string()),
    };
    let bytes = match read_bounded(path, MAX_DOCUMENT_BYTES) {
        Ok(bytes) => bytes,
        // It was there a moment ago: whoever removed it is the writer this read raced.
        Err(BoundedRead::NotFound) => return StableRead::MovedDuringRead,
        Err(BoundedRead::Io(message)) => return StableRead::Unobtained(message),
        Err(BoundedRead::TooLarge { bytes }) => {
            return StableRead::Unobtained(format!(
                "{bytes} bytes, more than the {MAX_DOCUMENT_BYTES} a document may be"
            ));
        }
    };
    between();
    let after = match std::fs::metadata(path) {
        Ok(metadata) => Standing::of(&metadata),
        Err(_) => return StableRead::MovedDuringRead,
    };
    if before != after || after.length != bytes.len() as u64 {
        return StableRead::MovedDuringRead;
    }
    StableRead::Bytes(bytes.into())
}

/// What a file's metadata says about whether it is the same file holding the same bytes: its
/// length, its modified time and its birth time (where the platform records one — a file
/// renamed into place is born anew).
#[derive(PartialEq, Eq)]
struct Standing {
    length: u64,
    modified: Option<SystemTime>,
    born: Option<SystemTime>,
}

impl Standing {
    fn of(metadata: &std::fs::Metadata) -> Self {
        Self {
            length: metadata.len(),
            modified: metadata.modified().ok(),
            born: metadata.created().ok(),
        }
    }
}

/// Put the bytes this read refused beside the file they came from, and answer
/// where they went (review row R4-3).
///
/// Written rather than moved, which is what keeps the read path's own promise:
/// the file itself is not touched here, only copied, so a build that stopped
/// between this line and the next write leaves the reader with both the original
/// and the copy rather than with neither.
///
/// Best-effort by design. A directory that refuses the write is a directory the
/// later write will be refused by too, so the original is in no danger there;
/// and a launch that could not take a copy is not a launch that should stop.
fn keep_rejected(path: &Path, bytes: &[u8]) -> Option<PathBuf> {
    let kept = rejected_sibling(path, SystemTime::now())?;
    std::fs::write(&kept, bytes).ok()?;
    Some(kept)
}

/// **Keep `bytes` beside `path` as a `.rejected-` copy of it**, named as a refused read's copy is
/// ([`rejected_sibling`]), and answer where they went — the write a newer build's Bring back
/// replaces (0.4.10 plan row 68d, R7), kept by the one namer so the carry pass counts it among
/// the document's copies. `None` when no name was free or the write failed.
///
/// **On the disk before it answers** (review N5): unlike a refused read's copy, this one is the
/// only place the older build's write will be once the Bring back lands, so the copy is made a
/// new file (never over another), written whole and flushed (`sync_all`) before `Some`. A copy
/// that could not be written whole is removed again — it is this call's own new file — and the
/// answer is `None`, which writes nothing over the original. On the storage worker, whose context
/// it takes: the flush is a wait on the disk (a `worker-door-body` of the waits registry).
#[must_use]
pub fn keep_beside_as_rejected(worker: &WorkerCtx, path: &Path, bytes: &[u8]) -> Option<PathBuf> {
    use std::io::Write;
    let _ = worker;
    let kept = rejected_sibling(path, SystemTime::now())?;
    keep_as_new_file(kept, |file: &mut std::fs::File| {
        file.write_all(bytes).and_then(|()| file.sync_all())
    })
}

/// [`keep_beside_as_rejected`]'s copy at the name it chose: made a new file — a name already
/// taken (another copy made since the namer looked) is refused, never written over — then
/// `write` fills it. A `write` that fails removes this call's own new file and nothing else.
fn keep_as_new_file(
    kept: PathBuf,
    write: impl FnOnce(&mut std::fs::File) -> io::Result<()>,
) -> Option<PathBuf> {
    let mut file = std::fs::File::create_new(&kept).ok()?;
    if write(&mut file).is_err() {
        drop(file);
        let _ = std::fs::remove_file(&kept);
        return None;
    }
    Some(kept)
}

/// The same keeping for a document too large to have been read (review row
/// R4-9), which is the one case where the bytes are not in hand.
///
/// **Moved rather than copied**, and it is the size that decides it: copying is
/// what [`keep_rejected`] can afford precisely because the bytes fit under the
/// ceiling, and a file that does not fit is one this build must not read in
/// order to duplicate. A rename moves no bytes at all, is a single directory
/// operation, and leaves the whole of the reader's file where they can find it —
/// the same outcome the copy buys, reached the only way that is affordable here.
/// Leaving it in place instead would mean refusing it again at every launch
/// until some later write replaced it with no copy at all.
fn keep_oversized(path: &Path) -> Option<PathBuf> {
    let kept = rejected_sibling(path, SystemTime::now())?;
    std::fs::rename(path, &kept).ok()?;
    Some(kept)
}

/// `<file name>.rejected-<YYYYMMDD-HHMMSS>`, beside the file it is about.
///
/// Beside it rather than in a folder of its own, so it is found by looking where
/// the file is rather than by being told where copies go — the rule
/// `shell_integration`'s `$PROFILE` backup already follows one directory over.
/// UTC, because this crate has no time-zone source and a name that disagreed
/// with the timestamp Explorer shows by a few hours is a smaller problem than
/// one invented from a guess.
///
/// A second refusal within the same second finds the name taken and counts up,
/// so no copy is ever written over another one.
fn rejected_sibling(path: &Path, at: SystemTime) -> Option<PathBuf> {
    let file_name = path.file_name()?;
    let stamp = utc_stamp(at);
    for attempt in 0..REJECTED_SIBLINGS_PER_SECOND {
        let mut name = file_name.to_os_string();
        if attempt == 0 {
            name.push(format!(".rejected-{stamp}"));
        } else {
            name.push(format!(".rejected-{stamp}-{attempt}"));
        }
        let candidate = path.with_file_name(name);
        if !candidate.exists() {
            return Some(candidate);
        }
    }
    None
}

/// **How many copies of one document [`rejected_sibling`] names within one second**: the first,
/// then `-1` to `-63`.
const REJECTED_SIBLINGS_PER_SECOND: u32 = 64;

/// **Where a kept copy stands among its document's copies** (0.4.10 plan row 68f): the UTC
/// second [`rejected_sibling`] named it by, then the count a later copy of the same second took
/// (`0` for the first). Ordered oldest first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct RejectedStamp {
    /// `YYYYMMDDHHMMSS` read as one number, which orders as the time it names.
    pub second: u64,
    /// The `-<n>` after the second, or `0`.
    pub count: u32,
}

/// **Whether `file_name` is a copy this crate keeps of `document`, and where it stands**
/// (0.4.10 plan row 68f): exactly `<document>.rejected-<YYYYMMDD-HHMMSS>` or `…-<n>`, `n` from 1
/// to 63 written with no leading zero, as [`rejected_sibling`] names it, the stamp a real date and
/// time. `None` for every other name, however close: the namer and this reading of its names are
/// one rule, in one place, so a copy is counted only when this crate could have made it.
#[must_use]
pub fn rejected_stamp_of(file_name: &str, document: &str) -> Option<RejectedStamp> {
    let rest = file_name
        .strip_prefix(document)?
        .strip_prefix(".rejected-")?
        .as_bytes();
    if rest.len() < 15 || rest[8] != b'-' {
        return None;
    }
    let digits = |from: usize, to: usize| {
        rest[from..to].iter().try_fold(0u64, |number, byte| {
            byte.is_ascii_digit()
                .then(|| number * 10 + u64::from(byte - b'0'))
        })
    };
    let (date, time) = (digits(0, 8)?, digits(9, 15)?);
    let (year, month, day) = (date / 10_000, date / 100 % 100, date % 100);
    let (hour, minute, second) = (time / 10_000, time / 100 % 100, time % 100);
    let leap = year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400));
    let days_in_month = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return None,
    };
    if day == 0 || day > days_in_month || hour > 23 || minute > 59 || second > 59 {
        return None;
    }
    let count = match &rest[15..] {
        [] => 0,
        [b'-', b'1'..=b'9', tail @ ..] if tail.len() <= 1 => {
            let count = u32::try_from(digits(16, rest.len())?).ok()?;
            if count >= REJECTED_SIBLINGS_PER_SECOND {
                return None;
            }
            count
        }
        _ => return None,
    };
    Some(RejectedStamp {
        second: date * 1_000_000 + time,
        count,
    })
}

/// **The `schema_version` a document's bytes claim**, read from the version envelope alone
/// (0.4.10 plan row 68f): `None` when the bytes are not a JSON object with one. Nothing else in
/// them is read, so the answer is the same for a version this build cannot parse.
#[must_use]
pub fn schema_version_of(bytes: &[u8]) -> Option<u32> {
    serde_json::from_slice::<VersionEnvelope>(bytes)
        .ok()
        .map(|envelope| envelope.schema_version)
}

/// **A kept copy's bytes, read as this crate reads a document** — through the one bounded read
/// ([`read_bounded`], at [`MAX_DOCUMENT_BYTES`]) — or `None` when they were not obtained: the
/// file is gone, will not open, or is over the ceiling (an oversized document's copy is the file
/// itself, renamed, [`keep_oversized`]).
#[must_use]
pub fn read_kept_copy(path: &Path) -> Option<Vec<u8>> {
    read_bounded(path, MAX_DOCUMENT_BYTES).ok()
}

/// `YYYYMMDD-HHMMSS` in UTC, from a wall clock.
///
/// The calendar is Howard Hinnant's `civil_from_days`, the same arithmetic
/// `bt_app::seed` uses for the timestamps inside `session.json`; it is written
/// again here because this crate has no dependency to borrow it from, and the
/// alternative — a bare epoch number in a file name a person is meant to find —
/// is a name nobody can read.
fn utc_stamp(at: SystemTime) -> String {
    let seconds = match at.duration_since(UNIX_EPOCH) {
        Ok(delta) => i64::try_from(delta.as_secs()).unwrap_or(i64::MAX),
        Err(error) => -i64::try_from(error.duration().as_secs()).unwrap_or(i64::MAX),
    };
    let days = seconds.div_euclid(86_400);
    let rest = seconds.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    let (hour, minute, second) = (rest / 3_600, (rest % 3_600) / 60, rest % 60);
    format!("{year:04}{month:02}{day:02}-{hour:02}{minute:02}{second:02}")
}

/// The civil date a count of days since 1970-01-01 names.
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = u32::try_from(if mp < 10 { mp + 3 } else { mp - 9 }).unwrap_or(1);
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// Walks `from..to`, applying the registered step for each version in turn.
/// Returns `Err(v)` naming the first version for which no step is
/// registered — §1.3 rule 1, "只向前迁移": there is no backward path and no
/// guessing across a gap.
fn migrate_value(
    mut value: Value,
    from: u32,
    to: u32,
    migrations: &[(u32, MigrationStep)],
) -> Result<Value, u32> {
    let mut v = from;
    while v < to {
        let step = migrations
            .iter()
            .find(|(ver, _)| *ver == v)
            .map(|(_, f)| *f)
            .ok_or(v)?;
        value = step(value);
        v += 1;
    }
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::Serialize;
    use serde_json::json;

    #[test]
    fn empty_chain_is_identity_when_already_current() {
        let value = json!({"schema_version": 1, "x": 1});
        let migrated = migrate_value(value.clone(), 1, 1, SESSION_MIGRATIONS).unwrap();
        assert_eq!(migrated, value);
    }

    #[test]
    fn missing_step_reports_the_first_unreachable_version() {
        let err = migrate_value(json!({"schema_version": 1}), 1, 3, &[]).unwrap_err();
        assert_eq!(err, 1);
    }

    /// Proves the scaffold can apply more than the one production step by using a synthetic
    /// two-step chain: registering steps 1->2 and 2->3 must apply both in order.
    #[test]
    fn scaffold_applies_multiple_registered_steps_in_order() {
        fn v1_to_v2(v: Value) -> Value {
            let mut obj = v.as_object().cloned().unwrap();
            obj.insert("schema_version".to_string(), json!(2));
            obj.insert("added_in_v2".to_string(), json!("present"));
            Value::Object(obj)
        }
        fn v2_to_v3(v: Value) -> Value {
            let mut obj = v.as_object().cloned().unwrap();
            obj.insert("schema_version".to_string(), json!(3));
            obj.insert("added_in_v3".to_string(), json!(true));
            Value::Object(obj)
        }
        let migrations: &[(u32, MigrationStep)] = &[(1, v1_to_v2), (2, v2_to_v3)];
        let migrated = migrate_value(json!({"schema_version": 1}), 1, 3, migrations).unwrap();
        assert_eq!(migrated["schema_version"], json!(3));
        assert_eq!(migrated["added_in_v2"], json!("present"));
        assert_eq!(migrated["added_in_v3"], json!(true));
    }

    /// PIN — v5 -> v6 writes `Auto` and leaves every sibling exactly as it found
    /// it (rule 3, "迁移函数只做结构升级").
    ///
    /// The value is asserted as the *string* `"Auto"` rather than through the
    /// typed enum, because that is what this layer actually writes: a step is a
    /// `Value -> Value` and the one way it can be wrong at this level is by
    /// spelling the word differently from the `Serialize` impl that has to read
    /// it back. `settings_v5_fixture_migrates_to_v6_…` in `tests/round_trip.rs`
    /// is the other half — it reads the same step's output through the typed API,
    /// so the two spellings are pinned to agree.
    #[test]
    fn real_settings_v5_to_v6_migration_adds_the_longer_edge_default() {
        let migrated = migrate_value(
            json!({
                "schema_version": 5,
                "theme_mode": "Light",
                "display_formulas": false,
                "inline_formulas": true,
                "default_profile": "gitbash",
                "git_panel": false
            }),
            5,
            6,
            SETTINGS_MIGRATIONS,
        )
        .unwrap();
        assert_eq!(migrated["schema_version"], json!(6));
        assert_eq!(migrated["split_direction"], json!("Auto"));
        assert_eq!(migrated["theme_mode"], json!("Light"));
        assert_eq!(migrated["display_formulas"], json!(false));
        assert_eq!(migrated["inline_formulas"], json!(true));
        assert_eq!(migrated["default_profile"], json!("gitbash"));
        assert_eq!(migrated["git_panel"], json!(false));
    }

    /// PIN — v6 -> v7 writes `System` and leaves every sibling exactly as it
    /// found it (rule 3, "迁移函数只做结构升级").
    ///
    /// The fixture is non-default in all six older fields, `split_direction`
    /// deliberately among them: a step that reset a sibling to its default while
    /// inserting its own field is the one failure this shape of test exists to
    /// catch, and the most recently added sibling is the one a copy-paste of the
    /// step above is most likely to clobber.
    #[test]
    fn real_settings_v6_to_v7_migration_adds_the_follow_the_system_default() {
        let migrated = migrate_value(
            json!({
                "schema_version": 6,
                "theme_mode": "Light",
                "display_formulas": false,
                "inline_formulas": true,
                "default_profile": "gitbash",
                "git_panel": false,
                "split_direction": "Down"
            }),
            6,
            7,
            SETTINGS_MIGRATIONS,
        )
        .unwrap();
        assert_eq!(migrated["schema_version"], json!(7));
        assert_eq!(migrated["language"], json!("System"));
        assert_eq!(migrated["theme_mode"], json!("Light"));
        assert_eq!(migrated["display_formulas"], json!(false));
        assert_eq!(migrated["inline_formulas"], json!(true));
        assert_eq!(migrated["default_profile"], json!("gitbash"));
        assert_eq!(migrated["git_panel"], json!(false));
        assert_eq!(migrated["split_direction"], json!("Down"));
    }

    /// PIN — v7 -> v8 writes the unnamed family, 16, and `NotAsked`, and leaves
    /// every sibling exactly as it found it (rule 3, "迁移函数只做结构升级").
    ///
    /// The fixture is non-default in all seven older fields, `language`
    /// deliberately among them for the reason `split_direction` was above: it is
    /// the sibling added one version ago and therefore the one a copy-paste of
    /// the step above would most plausibly reset.
    ///
    /// `""` and not `"Consolas"` is the assertion with teeth. A step that wrote
    /// the build's current default face would pass every test on the machine it
    /// ran on and pin a decision its owner never made into every file on disk.
    #[test]
    fn real_settings_v7_to_v8_migration_adds_an_unnamed_face_and_an_unasked_invitation() {
        let migrated = migrate_value(
            json!({
                "schema_version": 7,
                "theme_mode": "Light",
                "display_formulas": false,
                "inline_formulas": true,
                "default_profile": "gitbash",
                "git_panel": false,
                "split_direction": "Down",
                "language": "Chinese"
            }),
            7,
            8,
            SETTINGS_MIGRATIONS,
        )
        .unwrap();
        assert_eq!(migrated["schema_version"], json!(8));
        assert_eq!(migrated["terminal_font_family"], json!(""));
        assert_eq!(migrated["terminal_font_size"], json!(16));
        assert_eq!(migrated["psreadline_invite"], json!("NotAsked"));
        assert_eq!(migrated["theme_mode"], json!("Light"));
        assert_eq!(migrated["display_formulas"], json!(false));
        assert_eq!(migrated["inline_formulas"], json!(true));
        assert_eq!(migrated["default_profile"], json!("gitbash"));
        assert_eq!(migrated["git_panel"], json!(false));
        assert_eq!(migrated["split_direction"], json!("Down"));
        assert_eq!(migrated["language"], json!("Chinese"));
    }

    /// PIN — v8 -> v9 writes two empty strings and leaves every sibling exactly
    /// as it found it (rule 3, "迁移函数只做结构升级").
    ///
    /// The fixture is non-default in all ten older fields, the three v8 keys
    /// deliberately among them: they are the siblings added one version ago and
    /// therefore the ones a copy-paste of the step above would most plausibly
    /// reset while inserting its own pair.
    ///
    /// `""` twice, and not this build's two default palette names, is the
    /// assertion with teeth — `v7_to_v8`'s `""` for the family, reappearing. A
    /// step that wrote the names it happens to ship with would pass on the
    /// machine it ran on and pin a choice its owner never made into every file
    /// on disk. That *both* are empty is the second half: filling in one side
    /// only would leave the other for the reader to guess.
    #[test]
    fn real_settings_v8_to_v9_migration_adds_two_unnamed_schemes() {
        let migrated = migrate_value(
            json!({
                "schema_version": 8,
                "theme_mode": "Light",
                "display_formulas": false,
                "inline_formulas": true,
                "default_profile": "gitbash",
                "git_panel": false,
                "split_direction": "Down",
                "language": "Chinese",
                "terminal_font_family": "Cascadia Mono",
                "terminal_font_size": 20,
                "psreadline_invite": "Installed"
            }),
            8,
            9,
            SETTINGS_MIGRATIONS,
        )
        .unwrap();
        assert_eq!(migrated["schema_version"], json!(9));
        assert_eq!(migrated["light_scheme"], json!(""));
        assert_eq!(migrated["dark_scheme"], json!(""));
        assert_eq!(migrated["theme_mode"], json!("Light"));
        assert_eq!(migrated["display_formulas"], json!(false));
        assert_eq!(migrated["inline_formulas"], json!(true));
        assert_eq!(migrated["default_profile"], json!("gitbash"));
        assert_eq!(migrated["git_panel"], json!(false));
        assert_eq!(migrated["split_direction"], json!("Down"));
        assert_eq!(migrated["language"], json!("Chinese"));
        assert_eq!(migrated["terminal_font_family"], json!("Cascadia Mono"));
        assert_eq!(migrated["terminal_font_size"], json!(20));
        assert_eq!(migrated["psreadline_invite"], json!("Installed"));
    }

    /// PIN — v9 -> v10 writes down the ground a v9 build already drew, and
    /// leaves every one of the twelve older fields exactly as it found them.
    ///
    /// The six values are asserted as literals rather than against the
    /// constants they came from, and that is the whole point of this test: a
    /// constant compared against itself proves nothing, while `100`, `100`,
    /// `false`, `false`, `""` and `"Fill"` written out here are a second,
    /// independent statement of what "no visible change for a user who never
    /// opens the page" means. Change any default and this test says so.
    ///
    /// `"Fill"` is the one value here that is a *choice* rather than a record,
    /// because a v9 build had no fit at all. It is safe to choose because it is
    /// unreachable until a picture is named: the migration is not answering a
    /// question the user was asked, it is filling the field that the next
    /// question will need.
    #[test]
    fn real_settings_v9_to_v10_migration_writes_down_the_ground_v9_already_drew() {
        let migrated = migrate_value(
            json!({
                "schema_version": 9,
                "theme_mode": "Light",
                "display_formulas": false,
                "inline_formulas": true,
                "default_profile": "gitbash",
                "git_panel": false,
                "split_direction": "Down",
                "language": "Chinese",
                "terminal_font_family": "Cascadia Mono",
                "terminal_font_size": 20,
                "psreadline_invite": "Installed",
                "light_scheme": "Solarized Light",
                "dark_scheme": "Nord"
            }),
            9,
            10,
            SETTINGS_MIGRATIONS,
        )
        .unwrap();
        assert_eq!(migrated["schema_version"], json!(10));
        assert_eq!(
            migrated["background_image"],
            json!(""),
            "no build before this one drew a picture, so there is none to name"
        );
        assert_eq!(migrated["background_fit"], json!("Fill"));
        assert_eq!(migrated["background_image_opacity"], json!(100));
        assert_eq!(
            migrated["background_opacity"],
            json!(100),
            "an opaque window is what v9 drew; the migration records it rather \
             than making somebody's terminal see-through overnight"
        );
        assert_eq!(migrated["acrylic"], json!(false));
        assert_eq!(migrated["always_on_top"], json!(false));
        assert_eq!(migrated["theme_mode"], json!("Light"));
        assert_eq!(migrated["display_formulas"], json!(false));
        assert_eq!(migrated["inline_formulas"], json!(true));
        assert_eq!(migrated["default_profile"], json!("gitbash"));
        assert_eq!(migrated["git_panel"], json!(false));
        assert_eq!(migrated["split_direction"], json!("Down"));
        assert_eq!(migrated["language"], json!("Chinese"));
        assert_eq!(migrated["terminal_font_family"], json!("Cascadia Mono"));
        assert_eq!(migrated["terminal_font_size"], json!(20));
        assert_eq!(migrated["psreadline_invite"], json!("Installed"));
        assert_eq!(migrated["light_scheme"], json!("Solarized Light"));
        assert_eq!(migrated["dark_scheme"], json!("Nord"));
    }

    /// PIN — v20 -> v21 writes down the thing every build before it did, and leaves every one of
    /// its siblings exactly as it found them (rule 3, "迁移函数只做结构升级").
    ///
    /// `true` is asserted as a literal and not against a constant, for
    /// `real_settings_v9_to_v10_…`'s reason: a constant compared with itself proves nothing, while
    /// the word written out here is a second, independent statement that "no visible change for a
    /// reader who never opens the page" means *wrapping*. A step that wrote `false` would take
    /// three quarters of every long line in every scrollback on every machine off the right-hand
    /// edge, and this is the line that says so.
    #[test]
    fn real_settings_v20_to_v21_migration_keeps_every_pane_wrapping() {
        let migrated = migrate_value(
            json!({
                "schema_version": 20,
                "theme_mode": "Light",
                "display_formulas": false,
                "scrollback_lines": 25000,
                "focus_card_height": 320,
                "search_engine": "Google"
            }),
            20,
            21,
            SETTINGS_MIGRATIONS,
        )
        .unwrap();
        assert_eq!(migrated["schema_version"], json!(21));
        assert_eq!(migrated["line_wrapping"], json!(true));
        assert_eq!(migrated["theme_mode"], json!("Light"));
        assert_eq!(migrated["display_formulas"], json!(false));
        assert_eq!(migrated["scrollback_lines"], json!(25000));
        assert_eq!(migrated["focus_card_height"], json!(320));
        assert_eq!(
            migrated["search_engine"],
            json!("Google"),
            "the sibling added one version ago is the one a copy-paste of the \
             step above would most plausibly reset"
        );
    }

    /// PIN §7.1.5e′ — **v21 -> v22 turns the hint card on for a file that predates it**, and
    /// leaves every one of its siblings exactly as it found them (rule 3, "迁移函数只做结构升级").
    ///
    /// `true` written out as a literal, for the test above's reason: a constant compared with
    /// itself proves nothing, and the word here is the second, independent statement that a
    /// default-on offer is what this step decided. A step that wrote `false` would ship the
    /// feature switched off for every reader who has ever opened this product before today —
    /// which is every reader — and this is the line that says so.
    #[test]
    fn real_settings_v21_to_v22_migration_turns_the_hint_card_on() {
        let migrated = migrate_value(
            json!({
                "schema_version": 21,
                "theme_mode": "Light",
                "line_wrapping": false,
                "scrollback_lines": 25000,
                "search_engine": "Google"
            }),
            21,
            22,
            SETTINGS_MIGRATIONS,
        )
        .unwrap();
        assert_eq!(migrated["schema_version"], json!(22));
        assert_eq!(migrated["key_hints"], json!(true));
        assert_eq!(migrated["theme_mode"], json!("Light"));
        assert_eq!(migrated["scrollback_lines"], json!(25000));
        assert_eq!(
            migrated["line_wrapping"],
            json!(false),
            "the sibling added one version ago is the one a copy-paste of the \
             step above would most plausibly reset"
        );
    }

    /// PIN (`docs/plans/ui-style/invisible-gestures-2026-08-26.md` 丙4) — **v24 -> v25 turns
    /// `copy_on_select` on for a file that predates it**, and leaves every one of its siblings
    /// exactly as it found them (rule 3, "迁移函数只做结构升级").
    ///
    /// `true` written out as a literal, for the test above's reason: a constant compared with
    /// itself proves nothing, and the word here is the second, independent statement that carrying
    /// the habit forward is what this step decided. A step that wrote `false` would silently stop
    /// copying a drag's selection for every reader who has ever run this product before today —
    /// which is every reader — and this is the line that says so.
    ///
    /// **It was written as v23 -> v24 and became v24 -> v25 on 2026-08-27**, when the Cards
    /// bubble's own key landed on `main` and claimed that number first. Two steps cannot share
    /// one number, and the ladder is `migrate_value`'s only map of the road: the later slice takes
    /// the later rung, which is the whole of the rule and needs no judgement about which key
    /// mattered more.
    #[test]
    fn real_settings_v24_to_v25_migration_turns_copy_on_select_on() {
        let migrated = migrate_value(
            json!({
                "schema_version": 24,
                "theme_mode": "Light",
                "cards_gesture_hint_offer": false,
                "scrollback_lines": 25000,
                "search_engine": "Google"
            }),
            24,
            25,
            SETTINGS_MIGRATIONS,
        )
        .unwrap();
        assert_eq!(migrated["schema_version"], json!(25));
        assert_eq!(migrated["copy_on_select"], json!(true));
        assert_eq!(migrated["theme_mode"], json!("Light"));
        assert_eq!(migrated["scrollback_lines"], json!(25000));
        assert_eq!(
            migrated["cards_gesture_hint_offer"],
            json!(false),
            "the sibling added one version ago is the one a copy-paste of the \
             step above would most plausibly reset"
        );
    }

    /// RED (`docs/DESIGN.md` §7.54) — **v26 -> v27 writes the summoned terminal's two keys and
    /// touches nothing else** (rule 3, 「迁移函数只做结构升级」).
    ///
    /// The numbers are written out as literals for the step above's reason: a constant compared
    /// with itself proves nothing, and forty and `true` here are the second, independent statement
    /// of what this step decided.
    ///
    /// MUTATION: drop either `insert` and a reader whose file predates the summon opens the dialog
    /// on a row drawn from `u8::default()` — a window nought percent of the screen tall — or one
    /// that says the terminal will stay in front of whatever they turn to. Reset a sibling and the
    /// last three assertions name it.
    #[test]
    fn real_settings_v26_to_v27_migration_writes_the_summoned_windows_two_keys() {
        let migrated = migrate_value(
            json!({
                "schema_version": 26,
                "theme_mode": "Light",
                "update_check": false,
                "copy_on_select": false,
                "scrollback_lines": 25000
            }),
            26,
            27,
            SETTINGS_MIGRATIONS,
        )
        .unwrap();
        assert_eq!(migrated["schema_version"], json!(27));
        assert_eq!(migrated["quake_height"], json!(40));
        assert_eq!(migrated["quake_dismiss_on_blur"], json!(true));
        assert_eq!(
            migrated["update_check"],
            json!(false),
            "the sibling added one version ago is the one a copy-paste of the \
             step above would most plausibly reset"
        );
        assert_eq!(migrated["copy_on_select"], json!(false));
        assert_eq!(migrated["theme_mode"], json!("Light"));
    }

    /// RED (`docs/DESIGN.md` §7.54) — **v27 -> v28 writes the summoned terminal's width and
    /// touches nothing else** (rule 3, 「迁移函数只做结构升级」).
    ///
    /// Sixty is written out as a literal for the step above's reason, and here the literal carries
    /// the whole of the ruling: the *behaviour-preserving* number is `100`, because every v27 build
    /// spanned the work area, and this step deliberately does not write it. See
    /// [`migrate_settings_v27_to_v28`] for why.
    ///
    /// MUTATION: write `100` and a reader who never asked for a window the width of a 4K desk goes
    /// on getting one, with the row in the dialog agreeing that they chose it. Drop the `insert`
    /// altogether and the height key's sibling is missing from a file that names v28 — `serde`
    /// covers it, but the document then says a version it does not carry. Reset a sibling and the
    /// last three assertions name it.
    #[test]
    fn real_settings_v27_to_v28_migration_writes_the_summoned_windows_width() {
        let migrated = migrate_value(
            json!({
                "schema_version": 27,
                "theme_mode": "Light",
                "quake_height": 65,
                "quake_dismiss_on_blur": false,
                "update_check": false
            }),
            27,
            28,
            SETTINGS_MIGRATIONS,
        )
        .unwrap();
        assert_eq!(migrated["schema_version"], json!(28));
        assert_eq!(migrated["quake_width"], json!(60));
        assert_eq!(
            migrated["quake_height"],
            json!(65),
            "the key added one version ago is the one a copy-paste of the step above would most \
             plausibly reset"
        );
        assert_eq!(migrated["quake_dismiss_on_blur"], json!(false));
        assert_eq!(migrated["update_check"], json!(false));
        assert_eq!(migrated["theme_mode"], json!("Light"));
    }

    /// RED (`docs/DESIGN.md` §7.54) — **v11 -> v12 takes the version and writes no field**, and
    /// a v11 window read through it comes back an ordinary window.
    ///
    /// The round trip is the point and not the insert: this is the one kind of step that must be
    /// able to prove it did *nothing* but count. A window the file described is the window the
    /// build gets, `quake` reads `false` from its own serde default, and the key is not in the
    /// document — which is what makes a v12 file with no summoned window byte for byte the v11
    /// file it came from.
    ///
    /// MUTATION: insert `"quake": true` in the step and every window in every file that predates
    /// the summon comes back as a hidden strip nobody can find. Leave the version alone and a v11
    /// build reads a v12 document as its own, opening the summoned window as an ordinary one.
    #[test]
    fn real_session_v11_to_v12_migration_takes_the_number_and_leaves_every_window_ordinary() {
        let migrated = migrate_value(
            json!({
                "schema_version": 11,
                "theme": "dark",
                "windows": [{
                    "placement": {
                        "bounds": {"x": 12, "y": 34, "width": 1280, "height": 800},
                        "dpi": 96,
                        "maximized": false,
                        "monitor_id": ""
                    },
                    "tabs": [],
                    "active_tab": 0
                }],
                "recent": []
            }),
            11,
            12,
            SESSION_MIGRATIONS,
        )
        .unwrap();
        assert_eq!(migrated["schema_version"], json!(12));
        assert!(
            migrated["windows"][0].get("quake").is_none(),
            "the step invents no key — a window that was ordinary stays ordinary by \
             saying nothing at all"
        );
        let session: crate::SessionV1 =
            serde_json::from_value(migrated).expect("a migrated document is this build's own");
        assert_eq!(
            session.schema_version, 12,
            "this step's own number, not the ladder's top"
        );
        assert!(
            !session.windows[0].quake,
            "and the absent key reads as the ordinary window every v11 document \
             held"
        );
        let written = serde_json::to_string(&session).expect("and it serializes");
        assert!(
            !written.contains("quake"),
            "a document with no summoned window in it writes the bytes it always \
             wrote: {written}"
        );
    }

    /// RED (`docs/DESIGN.md` §7.54b ③) — **v12 -> v13 takes the version and writes no field**,
    /// and a v12 window read through it has arranged nothing.
    ///
    /// The one-line step is allowed here for the reason rule 3 states: no v12 document can hold a
    /// `quake_placements` row, because the build that wrote it had no way to record the gesture
    /// that makes one. The absent key and the empty list are the same sentence, and this proves
    /// they are.
    ///
    /// MUTATION: invent a row in the step — even an empty-looking one — and a reader who has never
    /// dragged the summoned window gets a rectangle out of a file on their next press, which is
    /// exactly the thing §7.54 ② refused. Leave the version alone and a v12 build reads a v13
    /// document as its own, silently discarding every arrangement the reader made.
    #[test]
    fn real_session_v12_to_v13_migration_takes_the_number_and_arranges_nothing() {
        let migrated = migrate_value(
            json!({
                "schema_version": 12,
                "theme": "dark",
                "windows": [{
                    "placement": {
                        "bounds": {"x": 12, "y": 34, "width": 1280, "height": 800},
                        "dpi": 96,
                        "maximized": false,
                        "monitor_id": null
                    },
                    "tabs": [],
                    "active_tab": 0,
                    "quake": true
                }],
                "recent": []
            }),
            12,
            13,
            SESSION_MIGRATIONS,
        )
        .unwrap();
        assert_eq!(migrated["schema_version"], json!(13));
        assert!(
            migrated["windows"][0].get("quake_placements").is_none(),
            "the step invents no rectangle - a reader who has arranged nothing has arranged \
             nothing"
        );
        let session: crate::SessionV1 =
            serde_json::from_value(migrated).expect("a migrated document is this build's own");
        assert!(
            session.windows[0].quake,
            "and the window it did describe is still the summoned one"
        );
        assert!(session.windows[0].quake_placements.is_empty());
        let written = serde_json::to_string(&session).expect("and it serializes");
        assert!(
            !written.contains("quake_placements"),
            "a document with no arrangement in it writes the bytes it always wrote: {written}"
        );
    }

    /// RED (`docs/DESIGN.md` §7.5, user ruling 2026-09-05) — **v14 -> v15 takes the version and
    /// leaves the list empty**, and a v14 document read through it has opened nothing.
    ///
    /// The one-line step is allowed for rule 3's reason: no v14 build watched for the gesture that
    /// makes a row here, so there is no older key holding the answer and nothing honest to
    /// reconstruct one from.
    ///
    /// MUTATION: have the step seed the list from the working directories in `windows[]` and a
    /// reader's first look at the menu offers them places they never opened, which is the list
    /// claiming to be a history of a gesture it did not witness. Leave the version alone and a v14
    /// build reads a v15 document as its own, dropping every folder the reader opened.
    #[test]
    fn real_session_v14_to_v15_migration_takes_the_number_and_opens_nothing() {
        let migrated = migrate_value(
            json!({
                "schema_version": 14,
                "windows": [{
                    "tabs": [],
                    "active_tab": 0
                }],
                "recent": []
            }),
            14,
            15,
            SESSION_MIGRATIONS,
        )
        .unwrap();
        assert_eq!(migrated["schema_version"], json!(15));
        assert!(
            migrated.get("recent_folders").is_none(),
            "the step invents no folder - a reader who has opened nothing has opened nothing"
        );
        let session: crate::SessionV1 =
            serde_json::from_value(migrated).expect("a migrated document is this build's own");
        assert!(
            session.recent_folders.is_empty(),
            "and this build reads the absent key as the empty list"
        );
        let written = serde_json::to_string(&session).expect("and it serializes");
        assert!(
            !written.contains("recent_folders"),
            "a document with no folder in it writes the bytes it always wrote: {written}"
        );
    }

    /// RED (`docs/DESIGN.md` §7.5) — **a folder and the moment it was opened survive the file.**
    ///
    /// The other half of the step above, on the same argument the arrangement's pair make: the key
    /// a migration deliberately does not write is still the key this build has to read and write
    /// correctly, and a shape whose only test is its migration is a shape nobody round-tripped.
    ///
    /// MUTATION: drop `skip_serializing_if` and every document grows an empty array; write the
    /// moment as anything but the instant and "3m ago" starts being a phrase stored on disk rather
    /// than one computed when it is drawn.
    #[test]
    fn an_opened_folder_round_trips_with_the_moment_it_was_opened() {
        let session = crate::SessionV1 {
            recent_folders: vec![
                crate::RecentFolderV1 {
                    path: r"D:\Developer\folio".to_owned(),
                    opened_at: "2026-09-05T10:11:12Z".to_owned(),
                },
                crate::RecentFolderV1 {
                    path: r"C:\Users\dev\Documents".to_owned(),
                    opened_at: "2026-09-05T09:00:00Z".to_owned(),
                },
            ],
            ..crate::SessionV1::default()
        };
        let written = serde_json::to_string(&session).expect("a session serializes");
        let read: crate::SessionV1 =
            serde_json::from_str(&written).expect("and reads back as itself");
        assert_eq!(read.recent_folders, session.recent_folders);
        assert_eq!(
            read.recent_folders[0].path, r"D:\Developer\folio",
            "newest first is the order the file keeps, not one the reader recomputes"
        );
    }

    /// RED (`docs/DESIGN.md` §7.54b ③) — **an arrangement survives the file, one row per
    /// display.**
    ///
    /// The other half of the step: the key the migration deliberately does not write is a key this
    /// build must nonetheless read and write correctly, and a schema whose only test is its
    /// migration is a schema nobody has actually round-tripped.
    ///
    /// MUTATION: drop `skip_serializing_if` and every document grows an empty array, so a reader
    /// who never touched the window stops getting the bytes they had. Give the row a `dpi` it does
    /// not need and the two halves of the pair stop being the two facts that are actually used.
    #[test]
    fn a_quake_arrangement_round_trips_one_row_for_each_display() {
        let session = crate::SessionV1 {
            windows: vec![crate::SessionWindowV1 {
                quake: true,
                quake_placements: vec![
                    crate::QuakePlacementV1 {
                        monitor_id: r"\\.\DISPLAY1".to_owned(),
                        bounds: crate::WindowBoundsV1 {
                            x: 100,
                            y: 50,
                            width: 800,
                            height: 400,
                        },
                    },
                    crate::QuakePlacementV1 {
                        monitor_id: r"\\.\DISPLAY2".to_owned(),
                        bounds: crate::WindowBoundsV1 {
                            x: -1920,
                            y: 12,
                            width: 1280,
                            height: 600,
                        },
                    },
                ],
                ..crate::SessionWindowV1::default()
            }],
            ..crate::SessionV1::default()
        };
        let written = serde_json::to_string(&session).expect("it serializes");
        let read: crate::SessionV1 = serde_json::from_str(&written).expect("and reads back");
        assert_eq!(
            read.windows[0].quake_placements,
            session.windows[0].quake_placements
        );
        assert_eq!(
            read.windows[0].quake_placements[1].bounds.x, -1920,
            "a display left of the primary one keeps its negative origin through the file"
        );
    }

    /// RED (`docs/DESIGN.md` §7.54b ⑤) — **v28 -> v29 gives an existing reader the icon.**
    ///
    /// `true` and not `false`, and it is the same choice the key's own default makes: nobody could
    /// have expressed a preference about a thing that did not exist, and a reader upgrading into a
    /// build that can stay resident should be able to see that it has. The cost of being wrong is
    /// one icon and one row to turn it off; the cost of the other answer is a program that starts
    /// staying resident with nothing on the screen to say so.
    ///
    /// MUTATION: write `false` and an upgrading reader gets the new residency rules with no icon
    /// to explain them — which is precisely the `folio.exe`-nobody-can-find state §7.54 refused.
    /// Miss the insert entirely and serde's default rescues it, which is why the assertion is on
    /// the *document* and not only on the parsed value.
    #[test]
    fn real_settings_v28_to_v29_migration_gives_an_existing_reader_the_icon() {
        let migrated = migrate_value(
            json!({
                "schema_version": 28,
                "quake_height": 40,
                "quake_width": 60,
                "quake_dismiss_on_blur": true
            }),
            28,
            29,
            SETTINGS_MIGRATIONS,
        )
        .unwrap();
        assert_eq!(migrated["schema_version"], json!(29));
        assert_eq!(
            migrated["tray_icon"],
            json!(true),
            "the step writes the key rather than leaving it to a default nobody can see"
        );
        assert_eq!(
            migrated["quake_width"],
            json!(60),
            "and the key added one version ago is the one a copy-paste of the step above would \
             most plausibly reset"
        );
    }

    /// RED (`docs/DESIGN.md` §7.54c, user ruling 2026-09-03) — **v29 -> v30 writes
    /// `quake_dismiss_on_blur` false over whatever a file was holding**, and touches nothing else.
    ///
    /// `false` is written and not merely defaulted, and the fixture holds `true` on purpose: this
    /// is one of the two steps on this ladder that overwrites a value an existing file already
    /// carries, so a test that fed it a file already saying `false` would pass against a step that
    /// did nothing at all.
    ///
    /// **Why overwriting is honest here** — the same argument v28 made about the width, and the
    /// reason it is repeated in the assertion message rather than left in the step's doc: dismissal
    /// on blur was never a preference anybody expressed, because **the row was born with the
    /// feature, already set**. There was no moment at which the question was put, so a `true` in an
    /// existing file records the shape v27 guessed at and not a choice its owner made. The readers
    /// who *did* choose are holding `false` already, which is what this writes; the only files it
    /// changes are the ones nobody had an opinion about.
    ///
    /// MUTATION: write `true` — the behaviour-preserving value — and every reader who never opened
    /// the General page goes on losing the summoned terminal the moment they click into a browser,
    /// with the row agreeing that they asked for it. Drop the `insert` and keep the version bump and
    /// serde's default rescues the parse while the document goes on saying `true`, which is why the
    /// assertion is on the migrated *document*. Reset a sibling and the last two assertions name it.
    #[test]
    fn real_settings_v29_to_v30_migration_stops_a_click_elsewhere_closing_the_summon() {
        let migrated = migrate_value(
            json!({
                "schema_version": 29,
                "quake_height": 65,
                "quake_width": 100,
                "quake_dismiss_on_blur": true,
                "tray_icon": false
            }),
            29,
            30,
            SETTINGS_MIGRATIONS,
        )
        .unwrap();
        assert_eq!(migrated["schema_version"], json!(30));
        assert_eq!(
            migrated["quake_dismiss_on_blur"],
            json!(false),
            "the step carried the old behaviour forward instead of the ruling: nobody ever chose \
             dismissal on blur, the row was born with the feature already set"
        );
        assert_eq!(
            migrated["tray_icon"],
            json!(false),
            "the key added one version ago is the one a copy-paste of the step above would most \
             plausibly reset"
        );
        assert_eq!(migrated["quake_width"], json!(100));
        assert_eq!(migrated["quake_height"], json!(65));
    }

    /// RED — **a reader who had already turned the row off is not disturbed by the step that turns
    /// it off for everybody else** (user ruling 2026-09-03).
    ///
    /// The other half of the paragraph above, and it is worth its own test because it is the half
    /// that makes the overwrite defensible: the step is only allowed to write over an existing value
    /// because the value it writes is the one the people with an opinion already hold. A v29 file
    /// saying `false` comes out of v30 saying `false`, which would also be true of a step that did
    /// nothing — so this test is not the proof on its own, it is the pair to the one above.
    #[test]
    fn a_reader_who_had_already_turned_it_off_reads_the_same_after_the_step() {
        let migrated = migrate_value(
            json!({"schema_version": 29, "quake_dismiss_on_blur": false}),
            29,
            30,
            SETTINGS_MIGRATIONS,
        )
        .unwrap();
        assert_eq!(migrated["quake_dismiss_on_blur"], json!(false));
    }

    /// RED (`docs/DESIGN.md` §7.54e, user ruling 2026-09-05) — **v30 -> v31 takes `tray_icon` out
    /// of the document**, and gives the summoned terminal the four keys its section is made of.
    ///
    /// **The removal is the assertion, and it has to be on the document.** Rule 4 of this module
    /// means an unrecognised key never survives a parse, so a step that merely bumped the number
    /// would also produce a `SettingsV1` with no icon in it — and this test would pass against a
    /// step that had done nothing about the withdrawal at all. What the removal buys is the file in
    /// between: a document this build has read and not yet rewritten, handed to a build that still
    /// knows the key, is a program that stays resident with nothing on the screen. So the fixture
    /// carries `true` and the assertion is that the key is *gone*.
    ///
    /// MUTATION: drop the `remove` and the first assertion names the key that is still there. Write
    /// any of the four with a value that is not its constant — `Nothing` for the restore rung, say —
    /// and an upgrading reader silently loses the tabs they kept in that window. Miss an insert
    /// entirely and serde's default rescues the parse while the document stays silent, which is the
    /// second reason every assertion here is on the migrated document.
    #[test]
    fn real_settings_v30_to_v31_migration_drops_the_icon_and_names_the_summoned_terminals_own_keys()
    {
        let migrated = migrate_value(
            json!({
                "schema_version": 30,
                "quake_height": 65,
                "quake_width": 100,
                "quake_dismiss_on_blur": false,
                "tray_icon": true
            }),
            30,
            31,
            SETTINGS_MIGRATIONS,
        )
        .unwrap();
        assert_eq!(migrated["schema_version"], json!(31));
        assert_eq!(
            migrated.get("tray_icon"),
            None,
            "the withdrawn key is still in the document, where a build that knows it would read it \
             back and go on running with nothing on the screen"
        );
        assert_eq!(
            migrated["quake_restore"],
            json!("FoldersAndPinnedCommands"),
            "an upgrading reader loses the tabs they kept in the summoned terminal"
        );
        assert_eq!(
            migrated["quake_top_gap"],
            json!(crate::DEFAULT_QUAKE_TOP_GAP),
            "the gap next29 wired shut is the value the row it finally has starts on"
        );
        assert_eq!(
            migrated["quake_profile_id"],
            json!(""),
            "the summoned terminal follows the default profile until somebody says otherwise"
        );
        assert_eq!(
            migrated["quake_startup_command"],
            json!(""),
            "and it runs nothing on the first summon until somebody writes a command"
        );
        assert_eq!(
            migrated["quake_dismiss_on_blur"],
            json!(false),
            "the key added one version ago is the one a copy-paste of the step above would most \
             plausibly reset"
        );
        assert_eq!(migrated["quake_width"], json!(100));
        assert_eq!(migrated["quake_height"], json!(65));
    }

    /// PIN (§7.56, user ruling 2026-09-06) — **the step from 31 is where "an upgrading reader
    /// never meets the first-run card" is written down, and it is written down once.**
    ///
    /// The card asks the four questions whose answers write something outside `%APPDATA%\Folio`,
    /// and every one of those questions already has a row a reader who was here before has been
    /// answering for months. So the value this step writes is not the shipped default: a new
    /// machine starts at `NotShown` and this document is walked only by a machine that is not new.
    ///
    /// MUTATIONS:
    /// ① write `NotShown`, or drop the insert and let serde's default answer — every existing
    ///    reader is shown a first-run card on their next launch, which is the one thing this
    ///    feature promised not to do;
    /// ② write `true` for the pending intent — an upgrading reader's `$PROFILE` is edited by a
    ///    card they never saw, on the strength of a row they never left on;
    /// ③ forget the `schema_version` line and the ladder never leaves this rung, so the step runs
    ///    again on every read.
    #[test]
    fn real_settings_v31_to_v32_migration_tells_an_existing_reader_the_card_has_been_shown() {
        let migrated = migrate_value(
            json!({
                "schema_version": 31,
                "update_check": false,
                "psreadline_invite": "Dismissed"
            }),
            31,
            32,
            SETTINGS_MIGRATIONS,
        )
        .unwrap();
        assert_eq!(migrated["schema_version"], json!(32));
        assert_eq!(
            migrated["first_run_card"],
            json!("Shown"),
            "a reader who has been using this program for months is shown a card that asks them \
             about four switches they can already see the state of"
        );
        assert_eq!(
            migrated["powershell_install_pending"],
            json!(false),
            "a card nobody saw recorded an intent, and the next PowerShell to start edits a \
             $PROFILE nobody asked it to"
        );
        assert_eq!(
            migrated["update_check"],
            json!(false),
            "the one answer on that card this file already carries is overwritten by the step \
             that was supposed to leave it alone"
        );
        assert_eq!(migrated["psreadline_invite"], json!("Dismissed"));
    }

    /// PIN (§7.56) — **the card's own state is the only thing the card writes, and a brand-new
    /// file starts on the one value it appears from.**
    ///
    /// The pair to the test above, and the reason the two are not one: that one is about the road
    /// from an old document, this one is about the document a new machine writes. They can only
    /// disagree in one direction, and it is the direction that matters.
    ///
    /// MUTATION: give [`crate::FirstRunCardV1`] `Shown` as its `#[default]` and no machine ever
    /// sees the card at all.
    #[test]
    fn a_settings_file_written_from_nothing_has_never_shown_the_card() {
        let fresh = crate::SettingsV1::default();
        assert_eq!(fresh.first_run_card, crate::FirstRunCardV1::NotShown);
        assert!(fresh.shell_integration);
        assert_eq!(
            crate::FirstRunCardV1::default(),
            crate::FirstRunCardV1::NotShown,
            "the default has to be the one a migrated file cannot land on by accident"
        );
    }

    /// RED (§7.59, user ruling 2026-09-11) — **the step from 32 gives an existing reader the
    /// shipped answer to a question they were never asked, and touches nothing else.**
    ///
    /// A document at v32 was written by a build whose second launch always opened a tab, and it
    /// records no opinion about that because there was no key to record one in. So what this rung
    /// writes is what this build would give a new machine, and the reader who wants the tab back
    /// has a row.
    ///
    /// MUTATIONS:
    /// ① write `TabInLastWindow` and every upgrading reader keeps a default the ruling retired,
    ///    with a row that now disagrees with the shipped one;
    /// ② forget the `schema_version` line and the ladder never leaves this rung, so the step runs
    ///    again on every read;
    /// ③ overwrite a neighbouring key and a preference somebody really did express is lost.
    #[test]
    fn real_settings_v32_to_v33_migration_gives_an_existing_reader_a_window() {
        let migrated = migrate_value(
            json!({
                "schema_version": 32,
                "update_check": false,
                "first_run_card": "Shown"
            }),
            32,
            33,
            SETTINGS_MIGRATIONS,
        )
        .unwrap();
        assert_eq!(migrated["schema_version"], json!(33));
        assert_eq!(
            migrated["launch_opens"],
            json!("NewWindow"),
            "a reader upgrading into this ruling keeps the behaviour the ruling retired"
        );
        assert_eq!(migrated["update_check"], json!(false));
        assert_eq!(migrated["first_run_card"], json!("Shown"));
    }

    /// RED — **a file that has never been asked opens a window, and so does a file that has never
    /// heard of the key.**
    ///
    /// The pair to the test above: that one is the road from an old document, this one is the
    /// document a new machine writes and the hand-written one that omits the line. All three have
    /// to land on the same answer, because a reader who has said nothing has said nothing however
    /// their file came to be.
    ///
    /// MUTATION: make [`crate::LaunchOpensV1::TabInLastWindow`] the `#[default]` and a fresh
    /// install ships the behaviour Windows Terminal's `useExisting` has to be asked for.
    #[test]
    fn a_settings_file_that_never_named_a_landing_opens_a_window() {
        assert_eq!(
            crate::SettingsV1::default().launch_opens,
            crate::LaunchOpensV1::NewWindow
        );
        assert_eq!(
            crate::LaunchOpensV1::default(),
            crate::LaunchOpensV1::NewWindow
        );
        let mut written = serde_json::to_value(crate::SettingsV1 {
            launch_opens: crate::LaunchOpensV1::TabInLastWindow,
            ..crate::SettingsV1::default()
        })
        .expect("a settings document serialises");
        written
            .as_object_mut()
            .expect("a settings document is an object")
            .remove("launch_opens");
        let absent: crate::SettingsV1 =
            serde_json::from_value(written).expect("this key has a default");
        assert_eq!(absent.launch_opens, crate::LaunchOpensV1::NewWindow);
    }

    /// RED (issue #10) — a v34 file acquires automatic CJK selection without
    /// changing a neighbouring preference the reader chose.
    #[test]
    fn real_settings_v34_to_v35_migration_adds_an_automatic_cjk_family() {
        let migrated = migrate_value(
            json!({
                "schema_version": 34,
                "terminal_font_family": "Cascadia Mono",
                "option_sends_alt": true
            }),
            34,
            35,
            SETTINGS_MIGRATIONS,
        )
        .unwrap();
        assert_eq!(migrated["schema_version"], json!(35));
        assert_eq!(migrated["terminal_cjk_font_family"], json!(""));
        assert_eq!(migrated["terminal_font_family"], json!("Cascadia Mono"));
        assert_eq!(migrated["option_sends_alt"], json!(true));
    }

    /// RED — **a reader upgrading past v35 keeps the repaired matrices they already had.**
    ///
    /// MUTATIONS:
    /// ① write `false` and every agent-printed matrix on every upgraded machine comes back as a
    ///    single row, on a question its reader was never asked;
    /// ② forget the `schema_version` line and the ladder never leaves this rung;
    /// ③ overwrite a neighbouring key and a preference somebody really did express is lost.
    #[test]
    fn real_settings_v35_to_v36_migration_keeps_an_existing_reader_their_repair() {
        let migrated = migrate_value(
            json!({
                "schema_version": 35,
                "display_formulas": false,
                "terminal_cjk_font_family": "Microsoft YaHei",
                "option_sends_alt": true
            }),
            35,
            36,
            SETTINGS_MIGRATIONS,
        )
        .unwrap();
        assert_eq!(migrated["schema_version"], json!(36));
        assert_eq!(
            migrated["repair_row_breaks"],
            json!(true),
            "every build that could have written a v35 document made this repair unconditionally"
        );
        assert_eq!(migrated["display_formulas"], json!(false));
        assert_eq!(
            migrated["terminal_cjk_font_family"],
            json!("Microsoft YaHei")
        );
        assert_eq!(migrated["option_sends_alt"], json!(true));

        // And a v36 document that simply omits the line means the same thing, because leaving a
        // line out is not the way a reader asks for a repair to stop.
        let mut written = serde_json::to_value(crate::SettingsV1 {
            repair_row_breaks: false,
            ..crate::SettingsV1::default()
        })
        .expect("a settings document serialises");
        written
            .as_object_mut()
            .expect("a settings document is an object")
            .remove("repair_row_breaks");
        let absent: crate::SettingsV1 =
            serde_json::from_value(written).expect("this key has a default");
        assert!(absent.repair_row_breaks);
    }

    /// RED (0.4.4 ticket 02) — **the v36 -> v37 step adds the paste question's key, on, and
    /// leaves every sibling exactly as it found it.**
    ///
    /// The step is one key on its own day. A step that rewrote a neighbour would be answering a
    /// question on the reader's behalf that the ruling never asked, and a step that forgot the
    /// version line would leave the ladder on this rung forever.
    ///
    /// MUTATION: write `false` in `migrate_settings_v36_to_v37` — the first assertion goes red;
    /// drop its `schema_version` line — the second does.
    #[test]
    fn migrate_settings_v36_to_v37_adds_one_key_and_leaves_every_sibling_alone() {
        let before = json!({
            "schema_version": 36,
            "copy_on_select": false,
            "repair_row_breaks": false,
            "terminal_cjk_font_family": "Microsoft YaHei",
            "option_sends_alt": true
        });
        let migrated = migrate_value(before.clone(), 36, 37, SETTINGS_MIGRATIONS).unwrap();
        assert_eq!(
            migrated["multiline_paste_ask"],
            json!(true),
            "the owner ruled the question on by default"
        );
        assert_eq!(migrated["schema_version"], json!(37));
        let (before, after) = (
            before.as_object().expect("an object"),
            migrated.as_object().expect("an object"),
        );
        assert_eq!(after.len(), before.len() + 1, "exactly one key is added");
        for (key, value) in before {
            if key != "schema_version" {
                assert_eq!(&after[key], value, "`{key}` was rewritten by the step");
            }
        }

        // And a v37 document that omits the line means the same thing.
        let mut written = serde_json::to_value(crate::SettingsV1 {
            multiline_paste_ask: false,
            ..crate::SettingsV1::default()
        })
        .expect("a settings document serialises");
        written
            .as_object_mut()
            .expect("a settings document is an object")
            .remove("multiline_paste_ask");
        let absent: crate::SettingsV1 =
            serde_json::from_value(written).expect("this key has a default");
        assert!(absent.multiline_paste_ask);
    }

    /// RED (0.4.4 ticket 09) — **the v37 -> v38 step adds the web pane's colour-scheme key, on
    /// Folio's own theme, and leaves every sibling exactly as it found it.**
    ///
    /// One key on its own day, like every rung since v7. A step that rewrote a neighbour would be
    /// answering a question on the reader's behalf the ruling never asked — `theme_mode` above all,
    /// which this key reads and must never write — and a step that forgot the version line would
    /// leave the ladder on this rung forever.
    ///
    /// MUTATION: write `"Light"` in `migrate_settings_v37_to_v38` — the first assertion goes red;
    /// drop its `schema_version` line — the second does.
    #[test]
    fn migrate_settings_v37_to_v38_adds_one_key_and_leaves_every_sibling_alone() {
        let before = json!({
            "schema_version": 37,
            "theme_mode": "Dark",
            "minimum_contrast": "Ratio3",
            "multiline_paste_ask": false,
            "search_engine": "Bing"
        });
        let migrated = migrate_value(before.clone(), 37, 38, SETTINGS_MIGRATIONS).unwrap();
        assert_eq!(
            migrated["web_color_scheme"],
            json!("FollowTheme"),
            "the owner ruled that a page follows Folio's theme"
        );
        assert_eq!(migrated["schema_version"], json!(38));
        let (before, after) = (
            before.as_object().expect("an object"),
            migrated.as_object().expect("an object"),
        );
        assert_eq!(after.len(), before.len() + 1, "exactly one key is added");
        for (key, value) in before {
            if key != "schema_version" {
                assert_eq!(&after[key], value, "`{key}` was rewritten by the step");
            }
        }

        // And the spelling the step writes is the enum's own: a whole v37 document, walked up
        // the rung, reads back as `FollowTheme` — while a v38 document that omits the line means
        // the same thing.
        let mut whole = serde_json::to_value(crate::SettingsV1::default()).expect("serialises");
        let object = whole
            .as_object_mut()
            .expect("a settings document is an object");
        object.remove("web_color_scheme");
        object.insert("schema_version".to_owned(), json!(37));
        let walked = migrate_value(whole, 37, 38, SETTINGS_MIGRATIONS).unwrap();
        let read: crate::SettingsV1 =
            serde_json::from_value(walked).expect("the migrated document deserialises");
        assert_eq!(read.web_color_scheme, crate::WebColorSchemeV1::FollowTheme);
        let mut written = serde_json::to_value(crate::SettingsV1 {
            web_color_scheme: crate::WebColorSchemeV1::Dark,
            ..crate::SettingsV1::default()
        })
        .expect("a settings document serialises");
        assert_eq!(written["web_color_scheme"], json!("Dark"));
        written
            .as_object_mut()
            .expect("a settings document is an object")
            .remove("web_color_scheme");
        let absent: crate::SettingsV1 =
            serde_json::from_value(written).expect("this key has a default");
        assert_eq!(
            absent.web_color_scheme,
            crate::WebColorSchemeV1::FollowTheme
        );
    }

    /// RED (row 195) — **the v39 -> v40 step writes `resume_agents` on, and leaves every sibling
    /// exactly as it found it.** The owner ruled the resume on by default (2026-09-18); a step
    /// that wrote `false` would leave every upgrading reader without the feature they asked for.
    ///
    /// MUTATION: write `false` in `migrate_settings_v39_to_v40` — the first assertion goes red.
    #[test]
    fn migrate_settings_v39_to_v40_writes_the_resume_switch_on_and_leaves_every_sibling_alone() {
        let before = json!({
            "schema_version": 39,
            "theme_mode": "Dark",
            "web_pages_used": "Used",
            "turn_end_notification": false
        });
        let migrated = migrate_value(before.clone(), 39, 40, SETTINGS_MIGRATIONS).unwrap();
        assert_eq!(migrated["resume_agents"], json!(true));
        assert_eq!(migrated["schema_version"], json!(40));
        for (key, value) in before.as_object().expect("an object") {
            if key != "schema_version" {
                assert_eq!(&migrated[key], value, "{key} is left as it was");
            }
        }
    }

    /// RED (0.4.10 plan row 87, part 87a, T12) — **the v40 -> v41 step writes
    /// `close_keeps_running` on and leaves every sibling exactly as it found it, and the three
    /// places a default lives agree on it.** The owner ruled the switch on and written into
    /// existing documents (2026-11-14, R2); a step that only moved the version would leave every
    /// upgrading reader with a key their file does not say, and a default that differed between
    /// the step, `SettingsV1::default` and a document that omits the line would make the answer
    /// depend on which road the document came by.
    ///
    /// MUTATION (P12): drop the `close_keeps_running` line from `migrate_settings_v40_to_v41` —
    /// the first assertion goes red.
    #[test]
    fn migrate_settings_v40_to_v41_writes_the_close_switch_on_and_leaves_every_sibling_alone() {
        let before = json!({
            "schema_version": 40,
            "theme_mode": "Dark",
            "resume_agents": false,
            "quake_dismiss_on_blur": false,
            "turn_end_notification": false
        });
        let migrated = migrate_value(before.clone(), 40, 41, SETTINGS_MIGRATIONS).unwrap();
        assert_eq!(
            migrated["close_keeps_running"],
            json!(true),
            "the owner ruled the switch on, written into the documents that exist"
        );
        assert_eq!(migrated["schema_version"], json!(41));
        let (before, after) = (
            before.as_object().expect("an object"),
            migrated.as_object().expect("an object"),
        );
        assert_eq!(after.len(), before.len() + 1, "exactly one key is added");
        for (key, value) in before {
            if key != "schema_version" {
                assert_eq!(&after[key], value, "`{key}` was rewritten by the step");
            }
        }

        // And the round trip's defaults say the same: a whole v40 document the step carries reads
        // as on, the product's own default is on, and a v41 document that omits the line means on.
        let mut whole = serde_json::to_value(crate::SettingsV1::default())
            .expect("a settings document serialises");
        let fields = whole
            .as_object_mut()
            .expect("a settings document is an object");
        fields.remove("close_keeps_running");
        fields.insert("schema_version".to_owned(), json!(40));
        let carried = migrate_value(whole, 40, 41, SETTINGS_MIGRATIONS).unwrap();
        let read: crate::SettingsV1 =
            serde_json::from_value(carried).expect("the migrated document reads");
        assert!(read.close_keeps_running);
        assert!(crate::SettingsV1::default().close_keeps_running);
        let mut written = serde_json::to_value(crate::SettingsV1 {
            close_keeps_running: false,
            ..crate::SettingsV1::default()
        })
        .expect("a settings document serialises");
        written
            .as_object_mut()
            .expect("a settings document is an object")
            .remove("close_keeps_running");
        let absent: crate::SettingsV1 =
            serde_json::from_value(written).expect("this key has a default");
        assert!(absent.close_keeps_running);
    }

    /// RED (0.4.10 plan row 87, part 87d, T21) — **the v41 -> v42 step writes `first_hide_toast` as
    /// `NotShown` and leaves every sibling exactly as it found it, and the three places a default
    /// lives agree on it.** The key is a receipt (ruling R12): every reader of a v41 file meets the
    /// put-away for the first time with this build, so the step states that the sentence is owed
    /// rather than leaving it to a key the file does not have.
    ///
    /// MUTATION (87d-P37): drop the `first_hide_toast` insert from `migrate_settings_v41_to_v42` —
    /// the first assertion goes red.
    #[test]
    fn migrate_settings_v41_to_v42_writes_the_receipt_not_shown_and_leaves_every_sibling_alone() {
        let before = json!({
            "schema_version": 41,
            "theme_mode": "Dark",
            "close_keeps_running": false,
            "first_run_card": "Shown",
            "web_pages_used": "Used",
            "terminal_notifications": false
        });
        let migrated = migrate_value(before.clone(), 41, 42, SETTINGS_MIGRATIONS).unwrap();
        assert_eq!(
            migrated["first_hide_toast"],
            json!("NotShown"),
            "every reader of a v41 file is owed the sentence once"
        );
        assert_eq!(migrated["schema_version"], json!(42));
        let (before, after) = (
            before.as_object().expect("an object"),
            migrated.as_object().expect("an object"),
        );
        assert_eq!(after.len(), before.len() + 1, "exactly one key is added");
        for (key, value) in before {
            if key != "schema_version" {
                assert_eq!(&after[key], value, "`{key}` was rewritten by the step");
            }
        }

        // And the round trip's defaults say the same: a whole v41 document the step carries reads
        // as owed, the product's own default is owed, and a v42 document that omits the line is.
        let mut whole = serde_json::to_value(crate::SettingsV1::default())
            .expect("a settings document serialises");
        let fields = whole
            .as_object_mut()
            .expect("a settings document is an object");
        fields.remove("first_hide_toast");
        fields.insert("schema_version".to_owned(), json!(41));
        let carried = migrate_value(whole, 41, 42, SETTINGS_MIGRATIONS).unwrap();
        let read: crate::SettingsV1 =
            serde_json::from_value(carried).expect("the migrated document reads");
        assert_eq!(read.first_hide_toast, crate::FirstHideToastV1::NotShown);
        assert_eq!(
            crate::SettingsV1::default().first_hide_toast,
            crate::FirstHideToastV1::NotShown
        );
        let mut written = serde_json::to_value(crate::SettingsV1 {
            first_hide_toast: crate::FirstHideToastV1::Shown,
            ..crate::SettingsV1::default()
        })
        .expect("a settings document serialises");
        written
            .as_object_mut()
            .expect("a settings document is an object")
            .remove("first_hide_toast");
        let absent: crate::SettingsV1 =
            serde_json::from_value(written).expect("this key has a default");
        assert_eq!(absent.first_hide_toast, crate::FirstHideToastV1::NotShown);
    }

    /// RED (0.5.0 T-05-CONNECTOR-ACCOUNTS) — **the v42 -> v43 step writes `connectors` empty and
    /// leaves every sibling exactly as it found it**, and a v43 document without the key reads as
    /// no accounts.
    #[test]
    fn migrate_settings_v42_to_v43_writes_no_accounts_and_leaves_every_sibling_alone() {
        let before = json!({
            "schema_version": 42,
            "theme_mode": "Dark",
            "first_hide_toast": "Shown",
            "terminal_notifications": false
        });
        let migrated = migrate_value(before.clone(), 42, 43, SETTINGS_MIGRATIONS).unwrap();
        assert_eq!(migrated["connectors"], json!({ "mail": [], "minted": 0 }));
        assert_eq!(migrated["schema_version"], json!(43));
        let (before, after) = (
            before.as_object().expect("an object"),
            migrated.as_object().expect("an object"),
        );
        assert_eq!(after.len(), before.len() + 1, "exactly one key is added");
        for (key, value) in before {
            if key != "schema_version" {
                assert_eq!(&after[key], value, "`{key}` was rewritten by the step");
            }
        }
        let mut whole = serde_json::to_value(crate::SettingsV1::default())
            .expect("a settings document serialises");
        let fields = whole
            .as_object_mut()
            .expect("a settings document is an object");
        fields.remove("connectors");
        fields.insert("schema_version".to_owned(), json!(42));
        let carried = migrate_value(whole.clone(), 42, 43, SETTINGS_MIGRATIONS).unwrap();
        let read: crate::SettingsV1 =
            serde_json::from_value(carried).expect("the migrated document reads");
        assert_eq!(read.connectors, crate::ConnectorsV1::default());
        whole
            .as_object_mut()
            .expect("an object")
            .insert("schema_version".to_owned(), json!(43));
        let absent: crate::SettingsV1 =
            serde_json::from_value(whole).expect("this key has a default");
        assert!(absent.connectors.mail.is_empty());
    }

    /// RED (0.5.0 T-05-BROWSER-PROFILES) — **the v44 -> v45 step writes `browser` empty and leaves
    /// every sibling exactly as it found it** — v44's `connectors`, its calendars with it, among
    /// them — and a v45 document without the key reads as no named profile.
    #[test]
    fn migrate_settings_v44_to_v45_writes_no_profiles_and_leaves_every_sibling_alone() {
        let before = json!({
            "schema_version": 44,
            "theme_mode": "Dark",
            "connectors": { "mail": [], "calendar": [], "minted": 3 },
            "terminal_notifications": false
        });
        let migrated = migrate_value(before.clone(), 44, 45, SETTINGS_MIGRATIONS).unwrap();
        assert_eq!(migrated["browser"], json!({ "profiles": [], "minted": 0 }));
        assert_eq!(migrated["schema_version"], json!(45));
        let (before, after) = (
            before.as_object().expect("an object"),
            migrated.as_object().expect("an object"),
        );
        assert_eq!(after.len(), before.len() + 1, "exactly one key is added");
        for (key, value) in before {
            if key != "schema_version" {
                assert_eq!(&after[key], value, "`{key}` was rewritten by the step");
            }
        }
        let mut whole = serde_json::to_value(crate::SettingsV1::default())
            .expect("a settings document serialises");
        let fields = whole
            .as_object_mut()
            .expect("a settings document is an object");
        fields.remove("browser");
        fields.insert("schema_version".to_owned(), json!(44));
        let carried = migrate_value(whole.clone(), 44, 45, SETTINGS_MIGRATIONS).unwrap();
        let read: crate::SettingsV1 =
            serde_json::from_value(carried).expect("the migrated document reads");
        assert_eq!(read.browser, crate::BrowserV1::default());
        whole
            .as_object_mut()
            .expect("an object")
            .insert("schema_version".to_owned(), json!(45));
        let absent: crate::SettingsV1 =
            serde_json::from_value(whole).expect("this key has a default");
        assert!(absent.browser.profiles.is_empty());
    }

    /// RED (0.5.0 T-05-AGENTS-PAGE) — **the v46 -> v47 step writes the master switch off and the
    /// version, and leaves every sibling as it found it**; the carried document reads with the
    /// switch off.
    ///
    /// MUTATION: write the switch `true` — a v46 reader had no switch, so nothing was allowed by it.
    #[test]
    fn migrate_settings_v46_to_v47_writes_the_master_switch_off() {
        let before = json!({
            "schema_version": 46,
            "theme_mode": "Dark",
            "browser": { "profiles": [], "minted": 0 },
            "connectors": { "mail": [], "calendar": [], "minted": 0 }
        });
        let migrated = migrate_value(before.clone(), 46, 47, SETTINGS_MIGRATIONS).unwrap();
        assert_eq!(migrated["schema_version"], json!(47));
        assert_eq!(migrated["signed_in_profiles_always_allowed"], json!(false));
        for (key, value) in before.as_object().expect("an object") {
            if key != "schema_version" {
                assert_eq!(&migrated[key], value, "`{key}` was rewritten by the step");
            }
        }
        let mut whole = serde_json::to_value(crate::SettingsV1::default())
            .expect("a settings document serialises");
        whole["schema_version"] = json!(46);
        whole
            .as_object_mut()
            .expect("an object")
            .remove("signed_in_profiles_always_allowed");
        let carried = migrate_value(whole, 46, 47, SETTINGS_MIGRATIONS).unwrap();
        let read: crate::SettingsV1 =
            serde_json::from_value(carried).expect("the migrated document reads");
        assert!(!read.signed_in_profiles_always_allowed);
    }

    /// RED (0.5.0 T-05-BROWSER-PROFILES-MACOS) — **the v45 -> v46 step writes the version and
    /// nothing else**: every record a v45 document holds keeps every key it had and gains no
    /// `store` (no v45 build opened a named profile on macOS), every sibling is left as found, and
    /// the carried document reads with each profile's store `None`.
    ///
    /// MUTATION: write `"store": null` into each record — the key appears where v46's own shape
    /// writes none.
    #[test]
    fn migrate_settings_v45_to_v46_writes_the_version_and_leaves_every_record_alone() {
        let profile = json!({
            "id": "p2",
            "name": "school Canvas",
            "made": 1_764_800_000_u64,
            "used": 0,
            "ask_before_acting": true,
            "social": false,
            "state": "Ready"
        });
        let before = json!({
            "schema_version": 45,
            "theme_mode": "Dark",
            "browser": { "profiles": [profile.clone()], "minted": 2 },
            "connectors": { "mail": [], "calendar": [], "minted": 0 }
        });
        let migrated = migrate_value(before.clone(), 45, 46, SETTINGS_MIGRATIONS).unwrap();
        assert_eq!(migrated["schema_version"], json!(46));
        assert_eq!(
            migrated["browser"]["profiles"][0], profile,
            "the record is untouched"
        );
        let (before, after) = (
            before.as_object().expect("an object"),
            migrated.as_object().expect("an object"),
        );
        assert_eq!(after.len(), before.len(), "no key is added");
        for (key, value) in before {
            if key != "schema_version" {
                assert_eq!(&after[key], value, "`{key}` was rewritten by the step");
            }
        }
        let mut whole = serde_json::to_value(crate::SettingsV1::default())
            .expect("a settings document serialises");
        whole["schema_version"] = json!(45);
        whole["browser"] = json!({ "profiles": [profile], "minted": 2 });
        let carried = migrate_value(whole, 45, 46, SETTINGS_MIGRATIONS).unwrap();
        let read: crate::SettingsV1 =
            serde_json::from_value(carried).expect("the migrated document reads");
        assert_eq!(read.browser.profiles.len(), 1);
        assert_eq!(read.browser.profiles[0].store, None);
    }

    /// RED (0.5.0 T-05-BROWSER-TOOLS) — **the v47 -> v48 step writes the social sites' seed into
    /// `browser` and leaves every other key as it found it** — 26's master switch among them; a v48
    /// document without the key reads as the seed.
    ///
    /// MUTATION: write the list empty — every social site is open to an agent's acts.
    #[test]
    fn migrate_settings_v47_to_v48_lands_on_the_social_sites_seed() {
        let profile = json!({
            "id": "p2",
            "name": "school Canvas",
            "made": 1_764_800_000_u64,
            "used": 0,
            "ask_before_acting": false,
            "social": false,
            "state": "Ready"
        });
        let before = json!({
            "schema_version": 47,
            "theme_mode": "Dark",
            "signed_in_profiles_always_allowed": true,
            "browser": { "profiles": [profile.clone()], "minted": 2 }
        });
        let migrated = migrate_value(before.clone(), 47, 48, SETTINGS_MIGRATIONS).unwrap();
        assert_eq!(migrated["schema_version"], json!(48));
        assert_eq!(
            migrated["signed_in_profiles_always_allowed"],
            json!(true),
            "26's switch, as the person left it"
        );
        assert_eq!(
            migrated["browser"],
            json!({
                "profiles": [profile],
                "minted": 2,
                "social_sites": crate::settings::SOCIAL_SITES_SEED
            })
        );
        assert_eq!(migrated["theme_mode"], before["theme_mode"]);
        let mut whole = serde_json::to_value(crate::SettingsV1::default())
            .expect("a settings document serialises");
        whole["browser"]
            .as_object_mut()
            .expect("an object")
            .remove("social_sites");
        let absent: crate::SettingsV1 =
            serde_json::from_value(whole).expect("this key has a default");
        assert_eq!(
            absent.browser.social_sites,
            crate::settings::social_sites_seed()
        );
    }

    /// RED (0.5.0 T-05-ICS-READER) — **the v43 -> v44 step writes `connectors.calendar` empty
    /// and leaves the mail accounts and every sibling exactly as it found them**; a document with
    /// no `connectors` is given the empty record, and a v44 document without the key reads as no
    /// calendars.
    #[test]
    fn migrate_settings_v43_to_v44_writes_no_calendars_and_leaves_the_mail_alone() {
        let mail = json!([{
            "id": "m1",
            "generation": 1,
            "name": "Work",
            "address": "someone@example.com",
            "login": "someone@example.com",
            "imap": { "host": "imap.example.com", "port": 993, "security": "Implicit" },
            "smtp": { "host": "smtp.example.com", "port": 465, "security": "Implicit" },
            "state": "Kept"
        }]);
        let before = json!({
            "schema_version": 43,
            "theme_mode": "Dark",
            "connectors": { "mail": mail.clone(), "minted": 1 }
        });
        let migrated = migrate_value(before.clone(), 43, 44, SETTINGS_MIGRATIONS).unwrap();
        assert_eq!(migrated["schema_version"], json!(44));
        assert_eq!(
            migrated["connectors"],
            json!({ "mail": mail, "calendar": [], "minted": 1 })
        );
        assert_eq!(migrated["theme_mode"], before["theme_mode"]);
        assert_eq!(
            migrated.as_object().expect("an object").len(),
            before.as_object().expect("an object").len(),
            "no top-level key is added beside `connectors`"
        );
        // And a whole v43 document the step carries reads at this build's version, its mail
        // account kept and no calendar.
        let mut whole = serde_json::to_value(crate::SettingsV1::default())
            .expect("a settings document serialises");
        let fields = whole
            .as_object_mut()
            .expect("a settings document is an object");
        fields.insert("schema_version".to_owned(), json!(43));
        fields.insert(
            "connectors".to_owned(),
            json!({ "mail": mail.clone(), "minted": 1 }),
        );
        let carried = migrate_value(whole, 43, 44, SETTINGS_MIGRATIONS).unwrap();
        let read: crate::SettingsV1 =
            serde_json::from_value(carried).expect("the migrated document reads");
        assert_eq!(read.connectors.mail.len(), 1);
        assert!(read.connectors.calendar.is_empty());

        let bare =
            migrate_value(json!({ "schema_version": 43 }), 43, 44, SETTINGS_MIGRATIONS).unwrap();
        assert_eq!(
            bare["connectors"],
            json!({ "mail": [], "calendar": [], "minted": 0 })
        );

        let absent: crate::ConnectorsV1 =
            serde_json::from_value(json!({ "mail": [], "minted": 0 })).expect("a v43 record");
        assert!(absent.calendar.is_empty());
    }

    /// The v15 -> v16 session step takes the number and nothing else: no older key holds an agent.
    #[test]
    fn migrate_session_v15_to_v16_takes_the_number_and_invents_no_agent() {
        let before = json!({
            "schema_version": 15,
            "windows": [],
            "recent": [],
            "recent_folders": []
        });
        let migrated = migrate_value(before.clone(), 15, 16, SESSION_MIGRATIONS).unwrap();
        let mut expected = before;
        expected["schema_version"] = json!(16);
        assert_eq!(migrated, expected);
    }

    /// RED (row 74, T4) — **the v16 -> v17 session step takes the number and invents no launch**: a
    /// v16 pane's agent record comes through with exactly its keys, and no `launch` key — the key
    /// whose absence makes the resume what v16's was.
    ///
    /// MUTATION (plant `plant-74-old-record-invents.py`): the step writes `launch: {}` into each
    /// record — the record grows a key and the comparison goes red.
    #[test]
    fn migrate_session_v16_to_v17_takes_the_number_and_invents_no_launch() {
        let before = json!({
            "schema_version": 16,
            "windows": [{
                "tabs": [{
                    "root": {
                        "kind": "term",
                        "profile": "claude",
                        "agent": {
                            "vendor": "claude-code",
                            "resume_id": "0f8b6a2e-3c1d-4e5f-9a7b-1c2d3e4f5a6b",
                            "cwd": "C:\\work"
                        }
                    }
                }]
            }],
            "recent": [],
            "recent_folders": []
        });
        let migrated = migrate_value(before.clone(), 16, 17, SESSION_MIGRATIONS).unwrap();
        let mut expected = before;
        expected["schema_version"] = json!(17);
        assert_eq!(migrated, expected);
        let agent = &migrated["windows"][0]["tabs"][0]["root"]["agent"];
        assert!(agent.get("launch").is_none(), "no launch key: {agent}");
    }

    /// RED (C1; the session-identity note's §2.7) — **the v17 -> v18 session step takes the number
    /// and invents no session id**: a v17 pane comes through with exactly its keys, and no
    /// `session` key — the key whose absence makes the pane a new session.
    ///
    /// MUTATION: the step writes a made-up `session` into each term leaf — the leaf grows a key
    /// and the comparison goes red.
    #[test]
    fn migrate_session_v17_to_v18_takes_the_number_and_invents_no_session() {
        let before = json!({
            "schema_version": 17,
            "windows": [{
                "tabs": [{
                    "root": {
                        "kind": "term",
                        "profile_id": "pwsh",
                        "cwd": "C:\\work",
                        "manual_name": null,
                        "card_skip": 0
                    }
                }]
            }],
            "recent": [],
            "recent_folders": []
        });
        let migrated = migrate_value(before.clone(), 17, 18, SESSION_MIGRATIONS).unwrap();
        let mut expected = before;
        expected["schema_version"] = json!(18);
        assert_eq!(migrated, expected);
        let leaf = &migrated["windows"][0]["tabs"][0]["root"];
        assert!(leaf.get("session").is_none(), "no session key: {leaf}");
    }

    /// RED (60) — **the v38 -> v39 step adds the web-pages receipt as `Never`, and leaves every
    /// sibling exactly as it found it.**
    ///
    /// Nothing in a v38 settings file says whether a page was ever opened, so the step writes the
    /// value that asks for nothing and reads no other file; the startup reconciliation, which has
    /// the saved session in hand, is what writes `Used` for a profile whose history holds a page.
    /// A step that wrote `Used` would give every upgrading profile a 91 MB spare it may never use.
    ///
    /// MUTATION: write `"Used"` in `migrate_settings_v38_to_v39` — the first assertion goes red;
    /// drop its `schema_version` line — the second does.
    #[test]
    fn migrate_settings_v38_to_v39_adds_the_receipt_as_never_and_leaves_every_sibling_alone() {
        let before = json!({
            "schema_version": 38,
            "theme_mode": "Dark",
            "first_run_card": "Shown",
            "web_color_scheme": "Light",
            "search_engine": "Bing"
        });
        let migrated = migrate_value(before.clone(), 38, 39, SETTINGS_MIGRATIONS).unwrap();
        assert_eq!(
            migrated["web_pages_used"],
            json!("Never"),
            "the settings file alone is no evidence that a page was ever opened"
        );
        assert_eq!(migrated["schema_version"], json!(39));
        let (before, after) = (
            before.as_object().expect("an object"),
            migrated.as_object().expect("an object"),
        );
        assert_eq!(after.len(), before.len() + 1, "exactly one key is added");
        for (key, value) in before {
            if key != "schema_version" {
                assert_eq!(&after[key], value, "`{key}` was rewritten by the step");
            }
        }
        // A whole v38 document walked up the rung reads back as `Never`, and so does a v39
        // document that omits the line.
        let mut whole = serde_json::to_value(crate::SettingsV1::default()).expect("serialises");
        let object = whole
            .as_object_mut()
            .expect("a settings document is an object");
        object.remove("web_pages_used");
        object.insert("schema_version".to_owned(), json!(38));
        let walked = migrate_value(whole.clone(), 38, 39, SETTINGS_MIGRATIONS).unwrap();
        let read: crate::SettingsV1 =
            serde_json::from_value(walked).expect("the migrated document deserialises");
        assert_eq!(read.web_pages_used, crate::WebPagesUsedV1::Never);
        let absent: crate::SettingsV1 =
            serde_json::from_value(whole).expect("this key has a default");
        assert_eq!(absent.web_pages_used, crate::WebPagesUsedV1::Never);
    }

    #[test]
    fn real_session_v1_to_v2_migration_adds_the_dark_default() {
        let migrated = migrate_value(
            json!({"schema_version": 1, "window": {}}),
            1,
            2,
            SESSION_MIGRATIONS,
        )
        .unwrap();
        assert_eq!(migrated["schema_version"], json!(2));
        assert_eq!(migrated["theme"], json!("dark"));
    }

    #[test]
    fn real_session_v2_to_v3_migration_adds_the_bar_cursor_default() {
        let migrated = migrate_value(
            json!({"schema_version": 2, "theme": "light", "window": {}}),
            2,
            3,
            SESSION_MIGRATIONS,
        )
        .unwrap();
        assert_eq!(migrated["schema_version"], json!(3));
        assert_eq!(migrated["theme"], json!("light"));
        assert_eq!(migrated["cursor_style"], json!("bar"));
    }

    #[test]
    fn real_session_v3_to_v4_migration_preserves_explicit_theme_modes() {
        for theme in ["dark", "light"] {
            let migrated = migrate_value(
                json!({"schema_version": 3, "theme": theme, "cursor_style": "bar"}),
                3,
                4,
                SESSION_MIGRATIONS,
            )
            .unwrap();
            assert_eq!(migrated["schema_version"], json!(4));
            assert_eq!(migrated["theme"], json!(theme));
            assert_eq!(migrated["cursor_style"], json!("bar"));
        }
    }

    #[test]
    fn real_session_v4_to_v5_migration_adds_the_horizontal_expanded_defaults() {
        let migrated = migrate_value(
            json!({
                "schema_version": 4,
                "theme": "system",
                "cursor_style": "underline",
                "active_tab": 3,
                "window": {}
            }),
            4,
            5,
            SESSION_MIGRATIONS,
        )
        .unwrap();
        assert_eq!(migrated["schema_version"], json!(5));
        assert_eq!(migrated["tab_layout"], json!("horizontal"));
        assert_eq!(migrated["sidebar_mode"], json!("expanded"));
        // Rule 3 ("迁移函数只做结构升级"): everything the v4 document already
        // carried must come through byte-identical, including fields this step
        // has no opinion about.
        assert_eq!(migrated["theme"], json!("system"));
        assert_eq!(migrated["cursor_style"], json!("underline"));
        assert_eq!(migrated["active_tab"], json!(3));
        assert_eq!(migrated["window"], json!({}));
    }

    /// PIN — v5 -> v6 maps every executable path on the disk to its profile slug, in every
    /// place `profile_id` is written: a tab's tree, a nested split's leaves, and `recent`.
    ///
    /// Red gate, and it is the reason this test enumerates places rather than values: every
    /// migration before this one wrote a single key beside `schema_version`, so a step that
    /// touched only the top-level object would have looked exactly like its four predecessors
    /// and passed any test that checked `schema_version` and one field. The field this step
    /// renames is not at the top level at all — it is once per pane, arbitrarily deep in a
    /// split tree, and once per Recent row. A `recent` list left unmigrated is the failure that
    /// would survive longest unnoticed: the tabs would come back correctly and only the menu's
    /// marks would be wrong.
    #[test]
    fn real_session_v5_to_v6_migration_rewrites_profile_ids_everywhere_they_are_written() {
        let migrated = migrate_value(
            json!({
                "schema_version": 5,
                "theme": "system",
                "tabs": [
                    {
                        "root": {
                            "dir": "row",
                            "ratio": 400_000,
                            "children": [
                                {
                                    "kind": "term",
                                    "profile_id": r"C:\Program Files\PowerShell\7\pwsh.exe",
                                    "cwd": r"C:\work",
                                    "manual_name": null
                                },
                                {
                                    "dir": "col",
                                    "ratio": 500_000,
                                    "children": [
                                        {
                                            "kind": "term",
                                            "profile_id":
                                                r"C:\WINDOWS\System32\WindowsPowerShell\v1.0\powershell.exe",
                                            "cwd": r"C:\deep",
                                            "manual_name": "deep"
                                        },
                                        {"kind": "files", "root": r"C:\tree", "open": [], "sel": null, "width": 260}
                                    ]
                                }
                            ]
                        },
                        "pinned": true,
                        "focused_leaf": "leaf-0"
                    }
                ],
                "active_tab": 0,
                "recent": [
                    {
                        "key": "k1",
                        "seed": {"kind": "term", "profile_id": r"C:\WINDOWS\System32\wsl.exe", "cwd": "~", "manual_name": null},
                        "timestamp": "2026-08-10T00:00:00Z"
                    },
                    {
                        "key": "k2",
                        "seed": {"kind": "files", "root": r"D:\notes"},
                        "timestamp": "2026-08-10T00:01:00Z"
                    }
                ],
                "window": {}
            }),
            5,
            6,
            SESSION_MIGRATIONS,
        )
        .unwrap();
        assert_eq!(migrated["schema_version"], json!(6));

        let root = &migrated["tabs"][0]["root"];
        assert_eq!(
            root["children"][0]["profile_id"],
            json!("pwsh"),
            "a first-level term leaf is migrated"
        );
        assert_eq!(
            root["children"][1]["children"][0]["profile_id"],
            json!("winps"),
            "and so is one nested two splits deep — and it arrives at Windows PowerShell rather \
             than at PowerShell 7, because the path is the record of which of the two actually \
             ran and this build has a profile for each"
        );
        assert_eq!(
            migrated["recent"][0]["seed"]["profile_id"],
            json!("wsl"),
            "a Recent seed carries the same field and must be migrated with it"
        );

        // Rule 3: nothing else moved. The files leaf, the ratios, the pin, the cwds and the
        // Recent entry that has no profile at all come through untouched.
        assert_eq!(
            root["children"][1]["children"][1]["root"],
            json!(r"C:\tree")
        );
        assert_eq!(root["ratio"], json!(400_000));
        assert_eq!(migrated["tabs"][0]["pinned"], json!(true));
        assert_eq!(root["children"][0]["cwd"], json!(r"C:\work"));
        assert_eq!(
            root["children"][1]["children"][0]["manual_name"],
            json!("deep")
        );
        assert_eq!(
            migrated["recent"][1]["seed"],
            json!({"kind": "files", "root": r"D:\notes"})
        );
        assert_eq!(migrated["theme"], json!("system"));
    }

    /// PIN — the mapping table itself: every spelling Folio ever wrote, the slugs it
    /// already wrote, and the one case that must **not** be rewritten.
    ///
    /// Red gate for the last of those. Folding an unrecognized value into the default profile
    /// would look harmless — §5.4 already degrades an unknown profile to the default at read
    /// time — and would be the one irreversible act in this file: the read-time degradation
    /// lasts only as long as the build lacks that profile, while a migration that overwrote the
    /// value has destroyed it at the next save.
    #[test]
    fn the_profile_slug_table_maps_what_was_written_and_preserves_what_it_cannot_place() {
        for (written, expected) in [
            // The executable paths §3.3 specified as the v1 transitional value.
            (r"C:\Program Files\PowerShell\7\pwsh.exe", "pwsh"),
            // Two PowerShells, two slugs: the path is the record of which one
            // actually ran, and this build has a profile for each.
            (
                r"C:\WINDOWS\System32\WindowsPowerShell\v1.0\powershell.exe",
                "winps",
            ),
            ("powershell.exe", "winps"),
            ("winps", "winps"),
            (r"C:\WINDOWS\System32\wsl.exe", "wsl"),
            (r"C:\WINDOWS\System32\cmd.exe", "cmd"),
            (r"C:\Program Files\Git\bin\bash.exe", "gitbash"),
            (r"C:\Program Files\Git\git-bash.exe", "gitbash"),
            // A bare name, which is what a `PATH`-resolved shell was written as.
            ("pwsh.exe", "pwsh"),
            // Windows paths are case-insensitive, so the file name comparison is too.
            (r"c:\windows\system32\CMD.EXE", "cmd"),
            // Forward slashes: `BT_SHELL` accepts them and so does the OS.
            ("C:/Program Files/Git/bin/bash.exe", "gitbash"),
            // The slugs the application already wrote are already v6 values.
            ("pwsh", "pwsh"),
            ("wsl", "wsl"),
            ("gitbash", "gitbash"),
            ("cmd", "cmd"),
            // And what this build cannot place is kept, letter for letter.
            ("wsl-ubuntu", "wsl-ubuntu"),
            (r"C:\Tools\my-own-shell.exe", r"C:\Tools\my-own-shell.exe"),
            ("", ""),
        ] {
            assert_eq!(
                profile_slug(written),
                expected,
                "profile_id {written:?} must migrate to {expected:?}"
            );
        }
    }

    /// PIN — a v1 document walks the whole chain and arrives at v6 with its panes intact.
    ///
    /// The chain is what a real user's oldest file actually travels, and each step is written
    /// against the shape its immediate predecessor leaves. Testing only the last hop would miss
    /// a step that stopped composing — which for this one is a live risk, because it is the
    /// first step that reads a *nested* structure rather than the top-level object.
    #[test]
    fn a_v1_document_migrates_all_the_way_to_a_slugged_v6() {
        let migrated = migrate_value(
            json!({
                "schema_version": 1,
                "tabs": [{
                    "root": {"kind": "term", "profile_id": "pwsh.exe", "cwd": r"C:\x", "manual_name": null},
                    "pinned": false,
                    "focused_leaf": "leaf-0"
                }],
                "active_tab": 0,
                "recent": [],
                "window": {}
            }),
            1,
            6,
            SESSION_MIGRATIONS,
        )
        .unwrap();
        assert_eq!(migrated["schema_version"], json!(6));
        assert_eq!(migrated["tabs"][0]["root"]["profile_id"], json!("pwsh"));
        // The four earlier steps still did their own work along the way.
        assert_eq!(migrated["theme"], json!("dark"));
        assert_eq!(migrated["cursor_style"], json!("bar"));
        assert_eq!(migrated["tab_layout"], json!("horizontal"));
        assert_eq!(migrated["sidebar_mode"], json!("expanded"));
    }

    #[derive(Debug, Default, PartialEq, Deserialize, Serialize)]
    struct Fixture {
        schema_version: u32,
        value: String,
    }

    fn write_fixture(dir: &Path, name: &str, contents: &str) -> std::path::PathBuf {
        let path = dir.join(name);
        std::fs::write(&path, contents).unwrap();
        path
    }

    fn unique_dir(tag: &str) -> std::path::PathBuf {
        let dir = bt_testpath::temp_path(&format!("bt-persist-migrate-{tag}"));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// RED (0.4.10 plan row 68d, review N5; re-review F5) — **the Bring back's keep never writes
    /// over an existing copy**: a name already taken is refused and the file there is left as it
    /// was, `write` never called; a `write` that fails removes the keep's own new file and only
    /// that; and on a worker the keep puts the bytes in a new copy beside the file, the file
    /// untouched.
    ///
    /// MUTATION: the copy is made with `File::create`, which writes over a taken name
    /// (`plant-68d-keep-overwrites.py`).
    #[test]
    fn the_bring_backs_keep_never_writes_over_an_existing_copy() {
        let dir = unique_dir("keep-new-file");
        let taken = write_fixture(
            &dir,
            "settings.json.rejected-20261115-000001",
            "an older copy",
        );
        let mut wrote = false;
        let kept = keep_as_new_file(taken.clone(), |_| {
            wrote = true;
            Ok(())
        });
        assert_eq!(kept, None, "a taken name is refused");
        assert!(!wrote, "and nothing is written to it");
        assert_eq!(std::fs::read_to_string(&taken).unwrap(), "an older copy");

        let fresh = dir.join("settings.json.rejected-20261115-000002");
        let kept = keep_as_new_file(fresh.clone(), |_| Err(io::Error::other("the disk is full")));
        assert_eq!(kept, None, "a failed write keeps nothing");
        assert!(!fresh.exists(), "its own new file is removed");
        assert_eq!(
            std::fs::read_to_string(&taken).unwrap(),
            "an older copy",
            "and no other file"
        );

        let file = write_fixture(&dir, "settings.json", "the older build's write");
        let on_worker = file.clone();
        let kept = bt_platform::spawn_at_priority(
            "bt-persist-keep-test",
            bt_platform::ThreadPriority::BelowNormal,
            move |worker| keep_beside_as_rejected(worker, &on_worker, b"the older build's write"),
        )
        .expect("the thread door starts a thread")
        .join()
        .expect("the keep returns")
        .expect("a copy is kept");
        assert_ne!(kept, taken, "beside the copies already there");
        assert_eq!(std::fs::read(&kept).unwrap(), b"the older build's write");
        assert_eq!(
            std::fs::read_to_string(&file).unwrap(),
            "the older build's write",
            "the file itself untouched"
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn missing_file_is_silent_default() {
        let dir = unique_dir("missing");
        let path = dir.join("does-not-exist.json");
        let (value, report) = read_with_fallback::<Fixture>(&path, 1, &[], Keeping::Now);
        assert_eq!(value, Fixture::default());
        assert_eq!(report, ReadReport::NotFound);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn syntax_error_falls_back_with_parse_error_reason() {
        let dir = unique_dir("syntax");
        let path = write_fixture(&dir, "broken.json", "{ not json");
        let (value, report) = read_with_fallback::<Fixture>(&path, 1, &[], Keeping::Now);
        assert_eq!(value, Fixture::default());
        assert!(matches!(
            report,
            ReadReport::FellBackToDefaults {
                reason: FallbackReason::ParseError(_),
                ..
            }
        ));
        // The corrupt file itself must survive the read untouched (§5.4: "原文件不覆盖、不删除").
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "{ not json");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn future_schema_version_refuses_without_partial_parse() {
        let dir = unique_dir("future");
        let path = write_fixture(
            &dir,
            "future.json",
            r#"{"schema_version": 99, "value": "from the future"}"#,
        );
        let (value, report) = read_with_fallback::<Fixture>(&path, 1, &[], Keeping::Now);
        assert_eq!(value, Fixture::default());
        assert!(matches!(
            report,
            ReadReport::FellBackToDefaults {
                reason: FallbackReason::FutureSchemaVersion {
                    found: 99,
                    current: 1
                },
                ..
            }
        ));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn older_version_without_a_registered_migration_falls_back() {
        let dir = unique_dir("nopath");
        let path = write_fixture(
            &dir,
            "old.json",
            r#"{"schema_version": 0, "value": "prehistoric"}"#,
        );
        let (value, report) = read_with_fallback::<Fixture>(&path, 1, &[], Keeping::Now);
        assert_eq!(value, Fixture::default());
        assert!(matches!(
            report,
            ReadReport::FellBackToDefaults {
                reason: FallbackReason::NoMigrationPath { found: 0 },
                ..
            }
        ));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn current_version_loads_normally() {
        let dir = unique_dir("ok");
        let path = write_fixture(
            &dir,
            "ok.json",
            r#"{"schema_version": 1, "value": "hello"}"#,
        );
        let (value, report) = read_with_fallback::<Fixture>(&path, 1, &[], Keeping::Now);
        assert_eq!(
            value,
            Fixture {
                schema_version: 1,
                value: "hello".to_string()
            }
        );
        assert_eq!(report, ReadReport::Loaded);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn unknown_fields_are_silently_dropped() {
        let dir = unique_dir("unknown-fields");
        let path = write_fixture(
            &dir,
            "extra.json",
            r#"{"schema_version": 1, "value": "hello", "from_a_third_party_tool": 42}"#,
        );
        let (value, report) = read_with_fallback::<Fixture>(&path, 1, &[], Keeping::Now);
        assert_eq!(
            value,
            Fixture {
                schema_version: 1,
                value: "hello".to_string()
            }
        );
        assert_eq!(report, ReadReport::Loaded);
        // Re-serializing must not resurrect the unknown field.
        let round_tripped = serde_json::to_string(&value).unwrap();
        assert!(!round_tripped.contains("from_a_third_party_tool"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// RED (review row R4-3) — **the bytes a read refused are still on the disk
    /// afterwards, under a name that says what happened.**
    ///
    /// The document that comes back is defaults, which is §5.4's rule and stays.
    /// What was missing is the copy: the caller writes its own document over this
    /// path within seconds, and until this test the reader's own file — the one
    /// they may have spent an evening hand-editing — was gone with one line on a
    /// console nobody was watching.
    ///
    /// Red gate: return `ReadReport::FellBackToDefaults` without calling
    /// `keep_rejected` and the directory holds one file instead of two.
    #[test]
    fn a_document_that_will_not_parse_is_kept_beside_itself() {
        let dir = unique_dir("kept");
        let path = write_fixture(&dir, "settings.json", "{ this is not json ");

        let (value, report) = read_with_fallback::<Fixture>(&path, 1, &[], Keeping::Now);
        assert_eq!(value, Fixture::default(), "defaults, as §5.4 requires");

        let ReadReport::FellBackToDefaults { reason, kept } = report else {
            panic!("a document that will not parse falls back");
        };
        assert!(matches!(reason, FallbackReason::ParseError(_)));
        let kept = kept.expect("the refused bytes are kept");
        assert_eq!(
            std::fs::read_to_string(&kept).unwrap(),
            "{ this is not json ",
            "byte for byte, so a hand edit can be recovered from it"
        );
        assert_eq!(
            kept.parent(),
            path.parent(),
            "beside the file it is about, not in a folder nobody was told about"
        );
        assert!(
            kept.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("settings.json.rejected-"),
            "the name says which file and when: {kept:?}"
        );
        assert!(path.exists(), "and the original is not moved by the read");

        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// RED (U-13) — **a read that owes its keeping leaves the folder exactly as
    /// it was, reports the same refusal, and says a copy is owed; the read that
    /// pays it keeps the bytes as any read does.**
    ///
    /// An update's trial may write nothing durable before its transaction is
    /// committed (`docs/plans/design/self-update-2026-09-16.md` F-7), and
    /// keeping a refused file is a write into the data folder. So the trial
    /// reads with [`Keeping::Owed`] and keeps later, once it may.
    ///
    /// MUTATION: ignore `keeping` in `read_with_fallback` (keep always).
    #[test]
    fn a_read_that_owes_its_keeping_leaves_the_folder_as_it_was() {
        let dir = unique_dir("owed");
        let path = write_fixture(&dir, "settings.json", "{ this is not json ");

        let (value, report) = read_with_fallback::<Fixture>(&path, 1, &[], Keeping::Owed);
        assert_eq!(value, Fixture::default());
        assert!(
            matches!(
                &report,
                ReadReport::FellBackToDefaults {
                    reason: FallbackReason::ParseError(_),
                    kept: None
                }
            ),
            "{report:?}"
        );
        assert!(report.owes_a_copy());
        let names = |dir: &Path| {
            let mut names: Vec<String> = std::fs::read_dir(dir)
                .unwrap()
                .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
                .collect();
            names.sort();
            names
        };
        assert_eq!(names(&dir), vec!["settings.json".to_string()]);

        let (_, paid) = read_with_fallback::<Fixture>(&path, 1, &[], Keeping::Now);
        assert!(!paid.owes_a_copy(), "{paid:?}");
        assert_eq!(names(&dir).len(), 2, "the copy is kept once it may be");
        assert!(!ReadReport::NotFound.owes_a_copy());
        assert!(
            !ReadReport::FellBackToDefaults {
                reason: FallbackReason::Io("denied".to_owned()),
                kept: None
            }
            .owes_a_copy(),
            "nothing was obtained, so nothing is owed"
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// RED (review row R4-3) — **a document from a newer build is kept too.**
    ///
    /// The arm that costs the most, because it is the one that fires on a
    /// perfectly good file: a reader who ran a newer Folio once and went back to
    /// this one had every preference in it replaced by defaults, and the file
    /// that held them overwritten by the first click they made afterwards.
    #[test]
    fn a_document_from_a_future_version_is_kept_beside_itself() {
        let dir = unique_dir("future");
        let path = write_fixture(
            &dir,
            "settings.json",
            r#"{"schema_version": 99, "value": "theirs"}"#,
        );

        let (_, report) = read_with_fallback::<Fixture>(&path, 1, &[], Keeping::Now);
        let ReadReport::FellBackToDefaults { reason, kept } = report else {
            panic!("a future version falls back");
        };
        assert_eq!(
            reason,
            FallbackReason::FutureSchemaVersion {
                found: 99,
                current: 1
            }
        );
        assert!(
            std::fs::read_to_string(kept.expect("kept"))
                .unwrap()
                .contains("theirs"),
            "the newer build's own document survives being refused"
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// RED (review row R4-9) — **a document larger than the ceiling is refused on
    /// its size, and is not read.**
    ///
    /// Every read here was a `std::fs::read` of whatever was at the path, so the
    /// bound on how much memory a launch spends before its first frame was
    /// whatever the file happened to be. The file below is one byte past the
    /// ceiling, which is the smallest thing that proves the ceiling is applied at
    /// all; the point is that the answer does not depend on the content, because
    /// the content is never looked at.
    ///
    /// Red gate: read with `std::fs::read` and the report is a parse error rather
    /// than a size, because the bytes were read after all.
    #[test]
    fn a_document_past_the_ceiling_is_refused_without_being_read() {
        let dir = unique_dir("huge");
        let path = dir.join("session.json");
        // Valid JSON, so nothing but the size can be what refuses it.
        let mut text = String::from("{\"schema_version\": 1, \"value\": \"");
        text.push_str(&"x".repeat(MAX_DOCUMENT_BYTES as usize + 1));
        text.push_str("\"}");
        std::fs::write(&path, &text).unwrap();

        let (value, report) = read_with_fallback::<Fixture>(&path, 1, &[], Keeping::Now);
        assert_eq!(value, Fixture::default());
        let ReadReport::FellBackToDefaults { reason, kept } = report else {
            panic!("an oversized document falls back");
        };
        assert!(
            matches!(reason, FallbackReason::TooLarge { cap, .. } if cap == MAX_DOCUMENT_BYTES),
            "refused for its size: {reason:?}"
        );
        let kept = kept.expect("an oversized document is kept");
        assert!(kept.exists(), "moved aside rather than copied");
        assert!(
            !path.exists(),
            "and the name is clear, so the next launch is not refused all over again"
        );

        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// RED (U-6) — **a v1 `update-check.json` migrates to v2 with `skipped_tag: null`, keeps its
    /// three fields, and round-trips.**
    ///
    /// The first step `UPDATE_CHECK_MIGRATIONS` has carried. A v1 file is what every machine that
    /// ran 0.4.5 or earlier holds; read by a v2 build before this step existed it had no path
    /// forward, fell back to defaults (a stamp of zero, so an extra question to the releases page)
    /// and lost the tag the reader had already been shown, which lit the gear again.
    ///
    /// MUTATION: empty `UPDATE_CHECK_MIGRATIONS` again and the read falls back with
    /// `NoMigrationPath { found: 1 }`; drop the `skipped_tag` insert and the written document
    /// lacks the key.
    #[test]
    fn a_v1_update_check_migrates_to_v2_with_no_skipped_tag_and_round_trips() {
        let dir = unique_dir("update-check-v1");
        let path = write_fixture(
            &dir,
            "update-check.json",
            r#"{"schema_version": 1, "checked_at_ms": 1756000000000, "latest_tag": "v0.4.6", "seen_tag": "v0.4.5"}"#,
        );
        let (state, report) = crate::read_update_check(&path);
        assert_eq!(report, ReadReport::Loaded, "a v1 file has a path to v2");
        assert_eq!(state.schema_version, 2);
        assert_eq!(state.checked_at_ms, 1_756_000_000_000);
        assert_eq!(state.latest_tag.as_deref(), Some("v0.4.6"));
        assert_eq!(state.seen_tag.as_deref(), Some("v0.4.5"));
        assert_eq!(
            state.skipped_tag, None,
            "nobody skipped anything on a v1 build"
        );

        crate::write_update_check_atomic(&path, &state).unwrap();
        let written: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(written["schema_version"], json!(2));
        assert_eq!(
            written["skipped_tag"],
            Value::Null,
            "the key is written, as null"
        );
        let (again, report) = crate::read_update_check(&path);
        assert_eq!(report, ReadReport::Loaded);
        assert_eq!(again, state, "and what was written reads back whole");

        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// PIN (U-6) — **a damaged `update-check.json` falls back to the default and is kept**, on the
    /// same chain `syntax_error_falls_back_with_parse_error_reason` pins for the generic reader.
    #[test]
    fn a_damaged_update_check_falls_back_to_asking_again_and_is_kept() {
        let dir = unique_dir("update-check-broken");
        let path = write_fixture(&dir, "update-check.json", r#"{"schema_version": 2, "#);
        let (state, report) = crate::read_update_check(&path);
        assert_eq!(state, crate::UpdateCheckV1::default());
        assert_eq!(state.checked_at_ms, 0, "a stamp of zero means ask now");
        let ReadReport::FellBackToDefaults {
            reason: FallbackReason::ParseError(_),
            kept,
        } = report
        else {
            panic!("a damaged document falls back with a parse error: {report:?}");
        };
        assert!(kept.is_some_and(|kept| kept.exists()), "its bytes are kept");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// PIN — the stamp in a kept document's name is a date a person can read.
    #[test]
    fn a_kept_document_is_named_by_the_moment_it_was_refused() {
        // 2026-09-08T01:02:03Z.
        let at = UNIX_EPOCH + std::time::Duration::from_secs(1_788_829_323);
        assert_eq!(utc_stamp(at), "20260908-010203");
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(-1), (1969, 12, 31));
    }

    /// RED (0.4.10 plan row 68f) — **a kept copy's name is read exactly as the namer writes it**:
    /// every name [`rejected_sibling`] gives within one second is read back, in the order it gave
    /// them, and every name it could not have given is not a copy — another document's, a
    /// missing or extra field, a count past the namer's or with a leading zero, a date or a time
    /// that does not exist.
    ///
    /// MUTATION: the stamp's date and time are not checked
    /// (`plant-68f-any-name-counted.py`, with the bt-app half).
    #[test]
    fn a_kept_copys_name_is_read_exactly_as_the_namer_writes_it() {
        let dir = unique_dir("kept-copy-names");
        let path = dir.join("settings.json");
        // 2026-09-08T01:02:03Z.
        let at = UNIX_EPOCH + std::time::Duration::from_secs(1_788_829_323);
        let mut stamps = Vec::new();
        for _ in 0..REJECTED_SIBLINGS_PER_SECOND {
            let named = rejected_sibling(&path, at).expect("a name is free");
            std::fs::write(&named, b"{}").unwrap();
            let name = named.file_name().unwrap().to_str().unwrap().to_owned();
            stamps.push(rejected_stamp_of(&name, "settings.json").expect(&name));
        }
        assert_eq!(rejected_sibling(&path, at), None, "the namer's last name");
        assert!(
            stamps.windows(2).all(|pair| pair[0] < pair[1]),
            "{stamps:?}"
        );
        assert_eq!(
            stamps[0],
            RejectedStamp {
                second: 20_260_908_010_203,
                count: 0
            }
        );
        assert_eq!(stamps[63].count, 63);
        let later = rejected_stamp_of("settings.json.rejected-20260908-010204", "settings.json");
        assert!(
            later > Some(stamps[63]),
            "a later second is newer than any count"
        );
        assert_eq!(
            rejected_stamp_of("settings.json.rejected-20240229-235959", "settings.json"),
            Some(RejectedStamp {
                second: 20_240_229_235_959,
                count: 0
            }),
            "a leap day"
        );
        for name in [
            "settings.json",
            "settings.json.rejected-",
            "session.json.rejected-20260908-010203",
            "my-settings.json.rejected-20260908-010203",
            "settings.json.displaced-20260908-010203",
            "settings.json.rejected-20260908-01020",
            "settings.json.rejected-2026090-8010203",
            "settings.json.rejected-20260908_010203",
            "settings.json.rejected-20260908-010203-",
            "settings.json.rejected-20260908-010203-0",
            "settings.json.rejected-20260908-010203-01",
            "settings.json.rejected-20260908-010203-64",
            "settings.json.rejected-20260908-010203-100",
            "settings.json.rejected-20260908-010203.bak",
            "settings.json.rejected-20260908-010203-mine",
            "settings.json.rejected-20251301-010203",
            "settings.json.rejected-20260931-010203",
            "settings.json.rejected-20250229-010203",
            "settings.json.rejected-20260900-010203",
            "settings.json.rejected-20260908-240000",
            "settings.json.rejected-20260908-016003",
            "settings.json.rejected-20260908-010260",
            "settings.json.rejected-2026090８-010203",
        ] {
            assert_eq!(
                rejected_stamp_of(name, "settings.json"),
                None,
                "{name} is not a copy of settings.json the namer made"
            );
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

// The key sets of the documents this crate reads, pinned per version against
// `docs/plans/DOCUMENT-KEYS.tsv` (0.4.10 plan row 68d).
#[cfg(test)]
#[path = "document_keys_tests.rs"]
mod document_keys_tests;
