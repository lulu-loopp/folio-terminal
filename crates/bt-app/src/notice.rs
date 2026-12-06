//! **One strip: a sentence, some words and a close, across the top of one
//! pane's body** (`docs/DESIGN.md` §7.1.6j, user ruling 2026-08-21; widened by
//! the user ruling of 2026-08-29).
//!
//! What this module knows is a band: a sentence that gives way, a row of
//! pressable words that never do, and an `×` that outlives both. A **preview**
//! whose file moved on the disk under unsaved edits wears it in the same row of
//! the same body, because a reader who meets both states must not meet two
//! heights, two grounds and two ideas of where the close button lives.
//!
//! Spec authority is `docs/design/ui-mockup.html`: the `.pnotice` block for the
//! surface and its three design notes, and `psNoticeHtml` / `psNoticePress` for
//! what it says and what a press means. Every number below is that stylesheet's.
//!
//! **It takes a row and the body yields**, which is the one thing that separates
//! it from the search capsule it otherwise borrows from. The capsule overlays a
//! corner because search is a state entered on purpose and left in seconds; this
//! is a notice nobody asked for that stays until it is answered, and a strip
//! parked on the terminal's first line would hide output for as long as it is
//! up. So the pane's body is measured one bar shorter while it is there —
//! [`crate::seats::pane_body_viewport`] is the one place that subtraction is
//! made, exactly where the pane head's own is made.
//!
//! **It is not a dialog and it does not dim.** The pane behind it is a working
//! shell — the shell it is about — and a question over a working app is not a
//! gate in front of one. (`crate::restore` was the first precedent for that
//! sentence; its card became a full-window gate in 0.4.5 ticket 57, because it
//! asks about the whole window. This strip asks about one pane and stays what
//! it was.)
//!
//! **Its ground is `--panel`.** It is a band in the pane's own column, not a
//! thing floating over the text, so it takes the floor the panes sit on rather
//! than a floating window's face; a `--menu` surface with a shadow under it
//! would be the capsule wearing a bar's shape. Every ink below is that ground's
//! own composite — the title bar's family, which is `--panel`'s.

use bt_render::{ChromeLabel, ChromeLabelWeight, ChromePalette, OverlayQuad, rounded_overlay_fill};

use crate::{
    i18n::Text,
    marks::{ChromeMark, ChromeSprite, OverlayLayer},
};

/// `.pnotice { height: 30px }` — and it is the pane head's own 30, because the
/// two are the same kind of band and a reader who sees both must not see two
/// heights.
pub const BAR_HEIGHT_LOGICAL_PX: f32 = 30.0;
/// UI-SPEC.md S6: strip padding is 12px leading and 6px trailing.
const PADDING_LEFT_LOGICAL_PX: f32 = 12.0;
const PADDING_RIGHT_LOGICAL_PX: f32 = 6.0;
/// `gap: 8px`.
const GAP_LOGICAL_PX: f32 = 8.0;
/// `font-size: 12px`, for the sentence and for the verbs alike.
pub const FONT_LOGICAL_PX: f32 = 12.0;
/// Verbs keep their 3px by 7px padding; UI-SPEC.md R6 sets their radius to 6px.
const VERB_PADDING_X_LOGICAL_PX: f32 = 7.0;
const VERB_HEIGHT_LOGICAL_PX: f32 = 22.0;
const VERB_RADIUS_LOGICAL_PX: f32 = 6.0;
/// `.pn-act:last-of-type { margin-right: 2px }` — the trailing column belongs to
/// the `×`, so the last verb and the close can never share a pixel however long
/// the word gets.
const VERB_TRAILING_GAP_LOGICAL_PX: f32 = 2.0;
/// A 22px close tool with a 10px glyph; UI-SPEC.md R8 sets its radius to 5px.
const CLOSE_BOX_LOGICAL_PX: f32 = 22.0;
const CLOSE_RADIUS_LOGICAL_PX: f32 = 5.0;
const CLOSE_GLYPH_LOGICAL_PX: f32 = 10.0;

/// One of the strip's pressable words.
///
/// Three and not two, because the strip has two states and the second one
/// offers a different verb — see [`Notice`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoticeVerb {
    /// Throw this window's unsaved edits away and take the file as it now is.
    ReloadFromDisk,
    /// Keep the edits and take the strip down. Nothing is written and nothing is
    /// read; the disagreement is still there, and a save — conditional on the bytes the
    /// buffer last read or wrote ([`crate::preview::PreviewBuffer::request_save`]) — is still
    /// the thing that will report it.
    KeepMyEdits,
    /// **Hand the file to the machine** — the one way out of a page this window
    /// will not let you edit (owner's ruling 2026-09-12).
    ///
    /// The verb the refused page's card has offered since `3af60fa` and the same
    /// door (`Runtime::open_preview_externally_on`), said on the pill that
    /// answers a reader who has just tried to type into a file too large to
    /// edit: a refusal with no way out is a refusal that leaves the reader
    /// holding the file and nothing to do with it.
    OpenExternally,
    /// **An answer on a grant strip** (0.5.0 T-05-CARD, the coordinator's ruling of
    /// 2026-12-04: option A) — *Allow*, *Deny* or *Always allow*, pressed with the pointer only.
    Grant(crate::grant_card::GrantVerb),
    /// **The grant strip's `⌄`**: the write's record, and the agent's reason, shown under the
    /// strip or put back — with, in a pane too narrow for them, the answers the row had no room
    /// for. Drawn as the house's chevron rather than as a word.
    GrantRecord,
    /// **The strip a pane wears while every question its agent asked was put away**: *Show*, the
    /// person's way back to the oldest of them (the fix round of 2026-12-04).
    GrantReopen,
    /// **One of the agent's choices on a question strip** (`card_ask`; 0.5.0 T-05-MCP-PANE-TOOLS,
    /// the coordinator's ruling of 2026-12-05): the `n`th, counted from 0, in the agent's own
    /// words — which the strip carries ([`NoticeSay::words`]), never this table.
    QuestionChoice(u8),
    /// **A question strip's text field**: it takes the keyboard only when the person clicks into
    /// it. Drawn as a field holding what was typed, not as a word.
    QuestionField,
    /// **A question strip's *Answer***: the field's line, sent — as `Enter` in the field sends it.
    QuestionAnswer,
    /// **The question strip a pane wears while every question its agent asked was put away**:
    /// *Show*, the grant strip's word for the same way back.
    QuestionReopen,
    /// The record's pager, one page back. A chevron, turned to the left.
    RecordEarlier,
    /// The record's pager, one page on. A chevron, turned to the right.
    RecordLater,
    /// **An answer on the offer of Folio's MCP entry** (0.5.0 T-05-REGISTRATION, V6a) — *Add* or
    /// *Not now*, pressed with the pointer only.
    Offer(crate::mcp_offer::OfferVerb),
}

impl NoticeVerb {
    /// The word — empty for the `⌄`, which is a mark.
    #[must_use]
    pub fn text(self) -> &'static str {
        match self {
            Self::ReloadFromDisk => Text::PreviewDiskReload.text(),
            Self::KeepMyEdits => Text::PreviewDiskKeep.text(),
            Self::OpenExternally => Text::PreviewOpenExternally.text(),
            Self::Grant(verb) => {
                <crate::grant_card::GrantVerb as crate::update_card::Verbs>::text(verb)
            }
            Self::GrantReopen | Self::QuestionReopen => Text::GrantStripShow.text(),
            Self::QuestionAnswer => Text::QuestionAnswer.text(),
            // The agent's words and the field's line are the strip's ([`NoticeBar::word`]).
            Self::QuestionChoice(_) | Self::QuestionField => "",
            Self::Offer(verb) => verb.text(),
            Self::GrantRecord | Self::RecordEarlier | Self::RecordLater => "",
        }
    }

    /// **Drawn as a mark in the close tool's box** rather than as a word: measured as
    /// [`tool_verb_width`], not against the font.
    #[must_use]
    pub fn is_mark(self) -> bool {
        matches!(
            self,
            Self::GrantRecord | Self::RecordEarlier | Self::RecordLater
        )
    }

    /// **Which of a grant strip's verbs gives way first** in a narrow pane ([`NoticeDrops::ByRank`]):
    /// the higher the sooner. *Always allow* goes first, *Allow* and *Deny* go together — a row
    /// that offered one of the two answers and not the other would lean the person towards it —
    /// and the `⌄`, which opens what the row had no room for, is never ranked away.
    fn drop_rank(self) -> u8 {
        match self {
            Self::Grant(crate::grant_card::GrantVerb::AlwaysAllow) => 2,
            // The offer's two answers go together, as *Allow* and *Deny* do.
            Self::Grant(_) | Self::Offer(_) => 1,
            _ => 0,
        }
    }
}

/// **The width a question strip's text field is measured as**, in physical pixels: a word's
/// width, which [`verb_box_width`] pads as it pads a word.
#[must_use]
pub fn question_field_width(scale: f32) -> f32 {
    (QUESTION_FIELD_LOGICAL_PX * scale).round()
}

/// **The padding inside a question strip's field**, in physical pixels: where its line starts and
/// where the caret's offset is counted from — the painter's and the IME's one answer.
#[must_use]
pub fn question_field_pad(scale: f32) -> f32 {
    (VERB_PADDING_X_LOGICAL_PX * scale).round()
}

/// **How far the question field's line is drawn left of its box** so its caret stays inside: no
/// shift while the caret is within the box, then the caret's overrun. One reading for the painter
/// and the IME's caret (Codex's part-2 review, P2-9), so a candidate list follows the letters.
#[must_use]
pub fn question_field_shift(caret: f32, inside_width: f32) -> f32 {
    (caret - inside_width.max(0.0)).max(0.0)
}

/// **The question field's caret, in window pixels**, for a field box `field` and a caret `caret`
/// pixels into its line: inside its padding, shifted by [`question_field_shift`].
#[must_use]
pub fn question_field_caret_x(field: [f32; 4], caret: f32, scale: f32) -> f32 {
    let pad = question_field_pad(scale);
    let inside_width = (field[2] - pad) - (field[0] + pad);
    field[0] + pad + caret - question_field_shift(caret, inside_width)
}

/// The question strip's text field's width inside its padding, in logical pixels: room for a
/// short line, which scrolls with its caret past that.
const QUESTION_FIELD_LOGICAL_PX: f32 = 180.0;

/// **The width a mark-sized verb is measured as** (the grant strip's `⌄`), in physical pixels:
/// what [`verb_box_width`] pads out to the close tool's own 22 px box.
#[must_use]
pub fn tool_verb_width(scale: f32) -> f32 {
    ((CLOSE_BOX_LOGICAL_PX * scale).round() - 2.0 * (VERB_PADDING_X_LOGICAL_PX * scale).round())
        .max(0.0)
}

/// **The record under a grant strip, opened by its `⌄`** (0.5.0 T-05-CARD): a panel over the top
/// of the pane's body, on the ground every floating surface in this window takes. It claims the
/// pointer over its whole frame, as the strip does.
///
/// **The whole of it, never cut** (the fix round of 2026-12-04): every entry is wrapped to the
/// panel's width ([`wrap_record`]) — a value with lines of its own keeps them — and what does not
/// fit is a page away, behind the pager in its foot. The answers a narrow strip had no room for
/// stand in its foot too, so a pane too narrow for the row still offers every answer.
#[derive(Clone, Debug, PartialEq)]
pub struct NoticeRecord {
    pub frame: [f32; 4],
    /// Each line of this page: its box and its words.
    pub lines: Vec<([f32; 4], String)>,
    /// The page shown, counted from 0, and how many there are.
    pub page: usize,
    pub pages: usize,
    /// **The foot**: the pager's two marks when there is more than one page, then the answers the
    /// strip's row dropped, each in its box.
    pub verbs: Vec<(NoticeVerb, [f32; 4])>,
    /// `n / m`, between the pager's marks.
    pub page_label: Option<([f32; 4], String)>,
}

/// One line of the record panel, in logical pixels: the strip's own 12 px type on an 18 px line.
const RECORD_LINE_LOGICAL_PX: f32 = 18.0;
/// The panel's padding, the strip's own leading and a gap above and below.
const RECORD_PAD_Y_LOGICAL_PX: f32 = 6.0;
/// One row of the panel's foot: a verb's 22 px box with 3 px above and below it.
const RECORD_FOOT_ROW_LOGICAL_PX: f32 = 28.0;
/// The pager's `n / m`, between its two marks.
const RECORD_PAGE_LABEL_LOGICAL_PX: f32 = 56.0;
/// **The most lines one page shows**, so the panel never covers the whole of a tall pane: a
/// longer record is a page away.
pub const RECORD_PAGE_LINES: usize = 12;
/// **The least of the sentence a grant strip keeps** before its verbs give way, in logical
/// pixels: enough to say who asks, ellipsized — the request stays on the row.
const SENTENCE_FLOOR_LOGICAL_PX: f32 = 120.0;

/// **How wide a line of the record panel under `bar` may be**, in physical pixels: the panel is
/// the strip's own width less the strip's leading on both sides.
#[must_use]
pub fn record_text_width(bar: &NoticeBar, scale: f32) -> f32 {
    (bar.frame[2] - bar.frame[0] - 2.0 * (PADDING_LEFT_LOGICAL_PX * scale).round()).max(0.0)
}

/// **The record's entries as the panel's lines**: each entry's own lines kept, and each of those
/// wrapped to `width` at the last space that fits — or, in a run with no space in it, at the
/// last character that fits. Nothing is dropped and nothing is ellipsized; an empty entry is an
/// empty line.
///
/// `measure` answers a text's width at `font_px` against the font that will draw it; each
/// character is measured once.
#[must_use]
pub fn wrap_record(
    entries: &[String],
    width: f32,
    font_px: f32,
    measure: &mut dyn FnMut(&str, f32) -> f32,
) -> Vec<String> {
    let mut widths: std::collections::HashMap<char, f32> = std::collections::HashMap::new();
    let mut wrapped = Vec::new();
    for entry in entries {
        let mut paragraphs = entry.lines().peekable();
        if paragraphs.peek().is_none() {
            wrapped.push(String::new());
            continue;
        }
        for paragraph in paragraphs {
            let characters: Vec<char> = paragraph.chars().collect();
            let mut width_of = |character: char| {
                *widths
                    .entry(character)
                    .or_insert_with(|| measure(&character.to_string(), font_px))
            };
            let line_of = |from: usize, to: usize| -> String {
                characters[from..to]
                    .iter()
                    .collect::<String>()
                    .trim_end()
                    .to_owned()
            };
            let mut start = 0;
            let mut used = 0.0;
            let mut last_space: Option<usize> = None;
            let mut at = 0;
            while at < characters.len() {
                let character = characters[at];
                let advance = width_of(character);
                if used + advance > width && at > start {
                    if character.is_whitespace() {
                        // The space that would overrun is the break itself.
                        wrapped.push(line_of(start, at));
                        start = at + 1;
                        used = 0.0;
                        last_space = None;
                        at += 1;
                        continue;
                    }
                    match last_space {
                        Some(space) => {
                            wrapped.push(line_of(start, space));
                            start = space + 1;
                            used = characters[start..at]
                                .iter()
                                .map(|character| width_of(*character))
                                .sum();
                        }
                        None => {
                            wrapped.push(line_of(start, at));
                            start = at;
                            used = 0.0;
                        }
                    }
                    last_space = None;
                }
                if character.is_whitespace() {
                    last_space = Some(at);
                }
                used += advance;
                at += 1;
            }
            wrapped.push(line_of(start, characters.len()));
        }
    }
    wrapped
}

/// **The record panel laid out under `bar`**, from the top of `body` (the pane's body below the
/// strip): `page` of `wrapped` ([`wrap_record`]'s lines), at most [`RECORD_PAGE_LINES`] of them
/// and as many as the body has room for, and a foot flowed in rows the panel's width — the pager
/// first when there is more than one page, then `spill`, the answers the strip had no room for,
/// with their measured widths. `page` past the last is the last. `None` only when there is
/// nothing to show.
///
/// **The panel always opens** (Codex second pass, 2026-12-04): a body too short for the padded
/// panel loses the padding first, and a page is never less than one line. A body shorter than
/// one line and the foot's rows — a pane squeezed to a sliver — gets that much all the same: the
/// panel hangs past the body's foot over what is below, as a menu does, so the `⌄` always shows
/// the record and the answers the row dropped.
#[must_use]
pub fn lay_out_record(
    bar: &NoticeBar,
    body: [f32; 4],
    wrapped: &[String],
    page: usize,
    spill: &[(NoticeVerb, f32)],
    scale: f32,
) -> Option<NoticeRecord> {
    let total = wrapped.len();
    if total == 0 && spill.is_empty() {
        return None;
    }
    let line = (RECORD_LINE_LOGICAL_PX * scale).round().max(1.0);
    let foot_row = (RECORD_FOOT_ROW_LOGICAL_PX * scale).round().max(1.0);
    let pad_y = (RECORD_PAD_Y_LOGICAL_PX * scale).round();
    let pad_x = (PADDING_LEFT_LOGICAL_PX * scale).round();
    let gap = gap_px(scale);
    let inner = [bar.frame[0] + pad_x, bar.frame[2] - pad_x];
    let tool = (CLOSE_BOX_LOGICAL_PX * scale).round();
    let label = (RECORD_PAGE_LABEL_LOGICAL_PX * scale).round();
    let answers: Vec<(NoticeVerb, f32)> = spill
        .iter()
        .map(|(verb, width)| (*verb, verb_box_width(*width, scale)))
        .collect();
    let height = body[3] - body[1];

    // How many lines a page shows above a foot of `rows` rows, and the padding it keeps: padded
    // while a padded line still fits, unpadded after, and never fewer than one line.
    let lines_above = |rows: usize| -> (usize, f32) {
        let left = height - foot_row * rows as f32;
        let pad = if left - 2.0 * pad_y >= line {
            pad_y
        } else {
            0.0
        };
        let fit = ((left - 2.0 * pad) / line).floor().max(1.0) as usize;
        (fit.min(RECORD_PAGE_LINES), pad)
    };
    let answer_widths: Vec<f32> = answers.iter().map(|(_, width)| *width).collect();
    let plain = flow_record_foot(&answer_widths, inner[1] - inner[0], gap);
    let (fit, pad) = lines_above(plain.len());
    let (pager, rows, per_page, pad) = if total <= fit {
        (false, plain, total, pad)
    } else {
        // The pager is the foot's first unit, so it shares a row with the answers it has room for.
        let widths: Vec<f32> = std::iter::once(2.0 * tool + label)
            .chain(answer_widths.iter().copied())
            .collect();
        let rows = flow_record_foot(&widths, inner[1] - inner[0], gap);
        let (per_page, pad) = lines_above(rows.len());
        (true, rows, per_page, pad)
    };
    let pages = if pager { total.div_ceil(per_page) } else { 1 };
    let page = page.min(pages - 1);
    let first = page * per_page;
    let shown = &wrapped[first.min(total)..(first + per_page).min(total)];
    // A paged record keeps one height on every page, so the pager does not move under the hand.
    let shown_rows = if pager { per_page } else { shown.len() };

    let top = bar.frame[3];
    let mut y = top + pad;
    let lines = shown
        .iter()
        .enumerate()
        .map(|(at, text)| {
            let line_top = y + line * at as f32;
            (
                [inner[0], line_top, inner[1], line_top + line],
                text.clone(),
            )
        })
        .collect();
    y += line * shown_rows as f32;

    let verb_height = (VERB_HEIGHT_LOGICAL_PX * scale).round();
    let mut verbs = Vec::new();
    let mut page_label = None;
    for row in &rows {
        let row_top = (y + (foot_row - verb_height) / 2.0).round();
        let mut left = inner[0];
        for &unit in row {
            if pager && unit == 0 {
                let earlier = [left, row_top, left + tool, row_top + verb_height];
                let label_box = [
                    earlier[2],
                    row_top,
                    earlier[2] + label,
                    row_top + verb_height,
                ];
                let later = [
                    label_box[2],
                    row_top,
                    label_box[2] + tool,
                    row_top + verb_height,
                ];
                verbs.push((NoticeVerb::RecordEarlier, earlier));
                verbs.push((NoticeVerb::RecordLater, later));
                page_label = Some((label_box, format!("{} / {}", page + 1, pages)));
                left = later[2] + gap;
            } else {
                let (verb, box_width) = answers[if pager { unit - 1 } else { unit }];
                verbs.push((
                    verb,
                    [left, row_top, left + box_width, row_top + verb_height],
                ));
                left += box_width + gap;
            }
        }
        y += foot_row;
    }
    let frame = [bar.frame[0], top, bar.frame[2], y + pad];
    Some(NoticeRecord {
        frame,
        lines,
        page,
        pages,
        verbs,
        page_label,
    })
}

/// **The record panel's foot, flowed**: each unit of `widths` in order, a row taking units while
/// they fit `room` with `gap` between them; a unit wider than `room` stands alone on its row.
/// Answers each row's units by index.
fn flow_record_foot(widths: &[f32], room: f32, gap: f32) -> Vec<Vec<usize>> {
    let mut rows: Vec<Vec<usize>> = Vec::new();
    let mut used = 0.0;
    for (at, &width) in widths.iter().enumerate() {
        match rows.last_mut() {
            Some(row) if used + gap + width <= room => {
                row.push(at);
                used += gap + width;
            }
            _ => {
                rows.push(vec![at]);
                used = width;
            }
        }
    }
    rows
}

/// What the strip is saying, which decides what it offers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Notice {
    /// **A preview's file was rewritten under unsaved edits** (user ruling
    /// 2026-08-29). Two verbs, and they are the two answers a person can give:
    /// take the file, or keep what you typed.
    DiskChanged,
    /// **A preview's file is gone.** **No** verb at all: there is nothing to
    /// reload and nothing to keep — the buffer is already kept, which is the
    /// ruling — so the only control is the `×` that says "I have read this".
    DiskDeleted,
}

impl Notice {
    /// The sentence.
    #[must_use]
    pub fn text(self) -> &'static str {
        match self {
            Self::DiskChanged => Text::PreviewDiskChanged.text(),
            Self::DiskDeleted => Text::PreviewDiskDeleted.text(),
        }
    }

    /// The verbs, left to right.
    #[must_use]
    pub fn verbs(self) -> &'static [NoticeVerb] {
        match self {
            // **Reload on the right**, nearest the `×`: it is the destructive
            // one, and the layout drops words leftmost-first when the pane
            // narrows — so the word that survives a narrow pane must be the one
            // whose absence is recoverable. Keeping the edits is what happens
            // anyway if nothing is pressed.
            Self::DiskChanged => &[NoticeVerb::KeepMyEdits, NoticeVerb::ReloadFromDisk],
            Self::DiskDeleted => &[],
        }
    }
}

/// **Which of the two shapes this notice is drawn in** (owner's ruling
/// 2026-09-12).
///
/// One module and two shapes, because they are one piece of furniture answering
/// one question — *here is something you did not ask for, and here is what you
/// can do about it* — on two kinds of surface:
///
/// * a **band** across the top of a pane's body: a terminal is a column of rows,
///   there is nothing to float over, and a strip parked on the first line would
///   hide output for as long as it is up. It takes a row and the body yields.
/// * a **pill** over the bottom edge of a preview's body, which is what every
///   preview's news is since the ruling: a document, a picture or a recording is
///   a *surface*, and a message that lasts a second is not worth a row that
///   stands there all day. It costs the layout nothing and the body never moves.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum NoticeShape {
    /// A row of the pane's own layout, hairline and `×` included.
    #[default]
    Band,
    /// A bubble floating over the bottom edge of a body — see
    /// [`crate::seats::news_pill_box`], which cuts the rectangle this is laid
    /// out in.
    Pill,
}

/// **What one notice is saying this frame**, which is not always a [`Notice`].
///
/// The strip's two sentences are a fixed pair of states and choose their own
/// verbs. A preview's pill carries those two *and* the two the ruling of
/// 2026-09-12 gave it — a flashed confirmation with no verb at all, and the
/// reason a page would not take an edit, whose words come from the buffer and
/// cannot be a variant of an enum. So the layout is handed the sentence and the
/// verbs rather than deriving them, and [`Self::band`] is how the fixed states
/// still say themselves once.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NoticeSay<'a> {
    pub text: &'a str,
    pub verbs: &'a [NoticeVerb],
    /// The words [`NoticeVerb::QuestionChoice`]`(n)` draws, `words[n]` — the agent's; empty on
    /// every strip but a question's.
    pub words: &'a [String],
    /// What a question strip's text field shows; `None` on every other strip.
    pub field: Option<NoticeField<'a>>,
    pub shape: NoticeShape,
    /// Whether a band wears its `×`. A pill never does, whatever this says.
    pub closable: bool,
    /// What gives way when the row is too narrow for everything on it.
    pub drops: NoticeDrops,
}

/// **What a question strip's field shows**: the line as typed (a composition included), and, while
/// the field holds the keyboard, where its caret stands — the width of what is before it, in
/// physical pixels, measured by the caller against the font that draws it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NoticeField<'a> {
    pub text: &'a str,
    pub caret: Option<f32>,
}

/// **What gives way on a row too narrow for it**, in what order.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum NoticeDrops {
    /// The house's order since §7.43: the sentence first, then the verbs leftmost first.
    #[default]
    LeftmostFirst,
    /// **A grant strip's order** (the fix round of 2026-12-04): the sentence keeps a floor
    /// (`SENTENCE_FLOOR_LOGICAL_PX`), so the request stays on the row, and the verbs give way by
    /// [`NoticeVerb::drop_rank`] — *Always allow* first, then *Allow* and *Deny* together — into
    /// the record its `⌄` opens. The `⌄` stays while it has something to open: the record
    /// (`opens_record`) or an answer the row dropped.
    ByRank { opens_record: bool },
    /// **A question strip's order** (0.5.0 T-05-MCP-PANE-TOOLS): the sentence gives way first; a
    /// row that still cannot hold every verb offers none of them and gives the sentence back. A
    /// row that offered some of the agent's choices and not the others would lean the person
    /// towards those it kept.
    Together,
}

impl<'a> NoticeSay<'a> {
    /// One of the fixed preview states in the band form.
    #[must_use]
    pub fn band(notice: Notice) -> Self {
        Self {
            text: notice.text(),
            verbs: notice.verbs(),
            words: &[],
            field: None,
            shape: NoticeShape::Band,
            closable: true,
            drops: NoticeDrops::LeftmostFirst,
        }
    }

    /// **A grant strip** (0.5.0 T-05-CARD): the band, with the desk's own sentence and verbs, its
    /// verbs giving way by rank ([`NoticeDrops::ByRank`]). `opens_record` is whether its `⌄` has a
    /// record to open; `closable` is false on the strip that only says the agent is waiting,
    /// which has nothing left to put away.
    #[must_use]
    pub fn grant(
        text: &'a str,
        verbs: &'a [NoticeVerb],
        opens_record: bool,
        closable: bool,
    ) -> Self {
        Self {
            text,
            verbs,
            words: &[],
            field: None,
            shape: NoticeShape::Band,
            closable,
            drops: NoticeDrops::ByRank { opens_record },
        }
    }

    /// **A question strip** (`card_ask`; the coordinator's ruling of 2026-12-05): the band, with
    /// the agent's question as its sentence, its choices as `words`, or its text field; every verb
    /// or none ([`NoticeDrops::Together`]). `closable` is false on the strip that only says the
    /// agent is waiting.
    #[must_use]
    pub fn question(
        text: &'a str,
        verbs: &'a [NoticeVerb],
        words: &'a [String],
        field: Option<NoticeField<'a>>,
        closable: bool,
    ) -> Self {
        Self {
            text,
            verbs,
            words,
            field,
            shape: NoticeShape::Band,
            closable,
            drops: NoticeDrops::Together,
        }
    }

    /// **The word `verb` draws on this strip**: an agent's choice from [`Self::words`], every
    /// other verb's from the table.
    #[must_use]
    pub fn word(&self, verb: NoticeVerb) -> &'a str {
        match verb {
            NoticeVerb::QuestionChoice(n) => {
                self.words.get(usize::from(n)).map_or("", String::as_str)
            }
            _ => verb.text(),
        }
    }

    /// A pill with words of its own — a confirmation, or a refusal's reason.
    #[must_use]
    pub fn pill(text: &'a str, verbs: &'a [NoticeVerb]) -> Self {
        Self {
            text,
            verbs,
            words: &[],
            field: None,
            shape: NoticeShape::Pill,
            closable: false,
            drops: NoticeDrops::LeftmostFirst,
        }
    }
}

/// Something on the strip the pointer can be over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoticeElement {
    Verb(NoticeVerb),
    Close,
    /// The strip's own width, which answers no press but takes it — a bar with a
    /// hole in it would let a click through onto a terminal cell that is not
    /// under the pointer.
    Body,
}

/// Every rectangle the strip draws and hit-tests, in physical pixels.
#[derive(Clone, Debug, PartialEq)]
pub struct NoticeBar {
    pub frame: [f32; 4],
    /// Which shape this is, which the paint needs and the hit test does not: a
    /// pill is a rounded surface of its own and a band is a row of the pane's.
    pub shape: NoticeShape,
    /// The hairline across its foot — the whole of its separation from the
    /// terminal below, exactly as the pane head's is. Zero-height on a pill,
    /// which has no row below it to be separated from.
    pub edge: [f32; 4],
    /// Where the sentence goes. What gives way in a narrow pane, because a strip
    /// whose verbs had been squeezed out would be a strip with nothing to press.
    pub text: [f32; 4],
    pub verbs: Vec<(NoticeVerb, [f32; 4])>,
    /// The `×`, and **`None` on a pill**: a preview's news either expires by
    /// itself or is a question whose own verbs are the two answers to it —
    /// `Keep my edits` is the `×` said in words, which is the door
    /// `Runtime::close_pane_notice` has always been (user ruling 2026-08-29).
    pub close: Option<[f32; 4]>,
    /// **The grant strip's record, when its `⌄` has opened it** — `None` on every other strip.
    pub record: Option<NoticeRecord>,
    /// **The verbs the row had no room for**, in the order they were given. On a grant strip they
    /// stand in the foot of the record its `⌄` opens.
    pub dropped: Vec<NoticeVerb>,
    /// The agent's choices a question strip's verbs draw ([`NoticeSay::words`]).
    pub words: Vec<String>,
    /// A question strip's field: its line, and its caret's offset while it holds the keyboard.
    pub field: Option<(String, Option<f32>)>,
}

impl NoticeBar {
    /// **What a question strip's choices say past their boxes** (Codex's part-2 r2 review, P2-6):
    /// on a strip whose sentence gave its room to the choices — each choice in an equal box, its
    /// word clipped to it — every choice's tip says the question and that choice whole, so two
    /// choices clipped alike are told apart before one is pressed. Nothing on a strip that shows
    /// its sentence: there the choices stand at their own width. Each tip is the choice's index,
    /// its box and its words.
    #[must_use]
    pub fn question_choice_tips(&self, question: &str) -> Vec<(u8, [f32; 4], String)> {
        if self.text[2] > self.text[0] {
            return Vec::new();
        }
        self.verbs
            .iter()
            .filter_map(|(verb, box_)| match verb {
                NoticeVerb::QuestionChoice(n) => {
                    Some((*n, *box_, format!("{question}\n{}", self.word(*verb))))
                }
                _ => None,
            })
            .collect()
    }

    /// **The word `verb` draws on this bar** — [`NoticeSay::word`], kept with the bar.
    #[must_use]
    pub fn word(&self, verb: NoticeVerb) -> &str {
        match verb {
            NoticeVerb::QuestionChoice(n) => {
                self.words.get(usize::from(n)).map_or("", String::as_str)
            }
            _ => verb.text(),
        }
    }
}

/// The gap between two things on a notice, in physical pixels — a whole number,
/// because a run of boxes laid out from one end of a strip must land on the same
/// pixel however many of them there are.
fn gap_px(scale: f32) -> f32 {
    (GAP_LOGICAL_PX * scale).round()
}

/// The box one verb is drawn in, around its measured word.
///
/// One function rather than one expression in [`lay_out`], because
/// [`pill_content_width`] has to know the same number: a pill is sized to the
/// run before the run is laid out in it, and a box measured by one rounding and
/// filled by another is a button that falls off the end of its own pill.
fn verb_box_width(width: f32, scale: f32) -> f32 {
    (width + 2.0 * (VERB_PADDING_X_LOGICAL_PX * scale).round()).round()
}

/// **The pill's own horizontal padding**, in physical pixels and a whole number
/// of them — [`crate::seats::NEWS_PILL_PAD_X_LOGICAL_PX`] at this scale.
///
/// Rounded here and rounded there ([`crate::seats::news_pill_box`] rounds the
/// same constant the same way), which is the whole of why it is a function: the
/// pill is as wide as its content plus these two paddings, and a padding that
/// was 12.6 px when the box was sized and 13 px when the words were placed would
/// take that half pixel out of the last word.
#[must_use]
pub fn pill_pad_x(scale: f32) -> f32 {
    (crate::seats::NEWS_PILL_PAD_X_LOGICAL_PX * scale).round()
}

/// **How wide the inside of a pill has to be to hold what it says** — the
/// sentence, the boxes of the verbs beside it, and the gaps [`lay_out`] leaves
/// between them, in physical pixels (owner's ruling 2026-09-12).
///
/// `text_width` and `widths` are measured by the caller against the font that
/// will draw them, for [`lay_out`]'s own reason: this module has no font, and a
/// width guessed from a character count fits in English and clips in Chinese.
///
/// Add [`pill_pad_x`] twice and you have the pill's width, which is what
/// [`crate::seats::news_pill_box`] does with this number. It is not a second
/// measurement of the row: the boxes are [`verb_box_width`]'s, the gaps are
/// [`gap_px`]'s, and there are `n + 1` of them because [`lay_out`] leaves one
/// between each pair of words and **two** between the sentence and the first of
/// them — the sentence's own right margin and the run's own left one, which the
/// band has always had and which a pill that hugs its content must pay for
/// rather than absorb.
#[must_use]
pub fn pill_content_width(text_width: f32, widths: &[f32], scale: f32) -> f32 {
    let gap = gap_px(scale);
    let run: f32 = widths
        .iter()
        .map(|width| verb_box_width(*width, scale) + gap)
        .sum();
    if widths.is_empty() {
        text_width.max(0.0)
    } else {
        text_width.max(0.0) + run + gap
    }
}

/// Lay the strip out in `strip`, the row [`crate::seats::pane_notice_strip`]
/// took from the pane's body.
///
/// `widths` is each verb's measured text width in physical pixels, in the order
/// [`Notice::verbs`] gives them — measured by the caller for the reason the
/// search capsule's counter is: this module has no font, and a width guessed
/// from a character count is a box that fits in English and clips in Chinese.
///
/// **Laid out from the right.** The `×` keeps its column, the verbs keep theirs,
/// and the sentence takes what is left — which can be nothing, and a sentence
/// with no room is a sentence that is not drawn rather than one that overruns
/// the words beside it.
///
/// **On a pill, "what is left" is usually exactly what was asked for**, because
/// the box was cut to this arithmetic before this ran: [`pill_content_width`] is
/// the same three numbers ([`verb_box_width`], [`gap_px`], [`pill_pad_x`]) added
/// up rather than placed, and [`crate::seats::news_pill_box`] hands their sum
/// back as a rectangle. The order above is still the one that decides, and it
/// still decides something, because that rectangle is clamped to the body: a
/// pill in a narrow pane is a row that ran out of room like any other.
///
/// # What gives way, in what order (user ruling 2026-08-28, §7.43)
///
/// Gate 5's 700×420 window photographed the strip with the sentence lying across
/// `Add to $PROFILE`. The sentence *was* already being given the leftovers — and
/// the leftovers were being computed against verbs that had walked off the
/// strip's left edge, so "what is left" was a negative number that clamped to
/// the whole width and the label was drawn over the words it was supposed to
/// stop short of.
///
/// So the order is now written down and it is the ruling's: **a button is never
/// cut and never wrapped**. First the sentence is elided to what is left of the
/// row (the caller does that, with the font — see [`build`]); then, when the
/// buttons themselves no longer fit between the `×` and the strip's own left
/// padding, the sentence goes entirely and the buttons keep the row; then the
/// buttons go, leftmost first, because the one nearest the `×` is the one the
/// second state leaves standing alone. What survives every width is the `×`,
/// which is the only control that can end the asking without an answer.
#[must_use]
pub fn lay_out(strip: [f32; 4], say: NoticeSay<'_>, widths: &[f32], scale: f32) -> NoticeBar {
    let px = |logical: f32| logical * scale;
    let hairline = px(1.0).round().max(1.0);
    let pill = say.shape == NoticeShape::Pill;
    let middle = (strip[1] + strip[3]) / 2.0;
    let centred_box = |height: f32| {
        let top = (middle - height / 2.0).round();
        (top, top + height)
    };

    // **A pill has no `×`** — its own verbs are the whole of what it offers, and
    // the trailing column they would have kept clear of one is theirs.
    let close = (!pill && say.closable).then(|| {
        let close_box = px(CLOSE_BOX_LOGICAL_PX).round();
        let (close_top, close_bottom) = centred_box(close_box);
        let close_right = (strip[2] - px(PADDING_RIGHT_LOGICAL_PX)).round();
        [
            close_right - close_box,
            close_top,
            close_right,
            close_bottom,
        ]
    });

    let verb_height = px(VERB_HEIGHT_LOGICAL_PX).round();
    let (verb_top, verb_bottom) = centred_box(verb_height);
    let gap = gap_px(scale);
    let pad_left = if pill {
        pill_pad_x(scale)
    } else {
        px(PADDING_LEFT_LOGICAL_PX)
    };
    let text_left = (strip[0] + pad_left).round();
    let mut right = match close {
        Some(close) => close[0] - px(VERB_TRAILING_GAP_LOGICAL_PX).round(),
        None if pill => strip[2] - pill_pad_x(scale),
        None => (strip[2] - px(PADDING_RIGHT_LOGICAL_PX)).round(),
    };
    let mut offered: Vec<(NoticeVerb, f32)> = say
        .verbs
        .iter()
        .copied()
        .zip(widths.iter().copied())
        .collect();
    let mut dropped: Vec<NoticeVerb> = Vec::new();
    if let NoticeDrops::ByRank { opens_record } = say.drops {
        // **The request keeps its floor and the answers give way by rank**, into the record the
        // `⌄` opens: a grant strip whose sentence had gone would be a row of answers to a
        // question nobody can read.
        let floor = px(SENTENCE_FLOOR_LOGICAL_PX).round();
        let room = right - text_left;
        let run = |offered: &[(NoticeVerb, f32)]| -> f32 {
            offered
                .iter()
                .map(|(_, width)| verb_box_width(*width, scale) + gap)
                .sum()
        };
        // The run, the gap that keeps the sentence off it, and the sentence's floor.
        while run(&offered) + gap + floor > room {
            let Some(rank) = offered
                .iter()
                .map(|(verb, _)| verb.drop_rank())
                .max()
                .filter(|rank| *rank > 0)
            else {
                break;
            };
            offered.retain(|(verb, _)| {
                let keep = verb.drop_rank() != rank;
                if !keep {
                    dropped.push(*verb);
                }
                keep
            });
        }
        // The `⌄` with nothing to open is not offered.
        if !opens_record && dropped.is_empty() {
            offered.retain(|(verb, _)| *verb != NoticeVerb::GrantRecord);
        }
    }
    let mut verbs: Vec<(NoticeVerb, [f32; 4])> = Vec::new();
    let verbs_right = right;
    let mut placed = 0;
    for (verb, width) in offered.iter().rev() {
        let box_width = verb_box_width(*width, scale);
        let left = right - box_width;
        // **A word that does not fit is a word that is not offered**, and every
        // word to the left of it goes with it: they are laid out right to left,
        // so the first one to run out of room is the first one whose neighbours
        // have less room still. Drawing it anyway is what put a button half off
        // the strip and a sentence on top of the other half.
        if left < text_left {
            break;
        }
        verbs.push((*verb, [left, verb_top, right, verb_bottom]));
        right = left - gap;
        placed += 1;
    }
    let unplaced: Vec<NoticeVerb> = offered[..offered.len() - placed]
        .iter()
        .map(|(verb, _)| *verb)
        .collect();
    let all_placed = unplaced.is_empty();
    dropped.splice(0..0, unplaced);
    // **Every verb, always, on a question strip** (Codex's part-2 review, P2-9): a row too narrow
    // for all of the agent's choices at their words' width gives the sentence's room to them, and
    // they share the row in equal boxes, each word clipped to its own — every choice still
    // pressable and still its own index, and a text card's field and *Answer* still there. Only
    // a row with no width at all offers nothing.
    if say.drops == NoticeDrops::Together && !all_placed {
        verbs.clear();
        let count = offered.len() as f32;
        let share = ((verbs_right - text_left) - gap * (count - 1.0)) / count;
        if share >= 1.0 {
            dropped.clear();
            let mut box_right = verbs_right;
            for (verb, _) in offered.iter().rev() {
                verbs.push((*verb, [box_right - share, verb_top, box_right, verb_bottom]));
                box_right -= share + gap;
            }
            right = text_left + gap;
        } else {
            dropped = offered.iter().map(|(verb, _)| *verb).collect();
        }
    }
    // A word had to be dropped, so the row is already narrower than the strip's
    // own furniture: the sentence is gone rather than creeping back into the
    // space the dropped word left, which would be a notice that grows its prose
    // as the pane gets smaller. A grant strip keeps its sentence: its words were
    // dropped so that it could.
    let all_offered = match say.drops {
        NoticeDrops::LeftmostFirst => all_placed,
        NoticeDrops::ByRank { .. } | NoticeDrops::Together => true,
    };
    // Laid out right to left and read left to right, which is the order the
    // caller's `widths` are in and the order a hit test walks.
    verbs.reverse();

    let text_right = if !all_offered {
        text_left
    } else if pill && verbs.is_empty() {
        // **A gap is the space between two things**, and on a bare `Saved` there
        // is nothing to the sentence's right but the pill's own padding. Keeping
        // one here would take a gap's worth off a pill that was sized to the
        // word exactly ([`pill_content_width`]) and elide the last letter of the
        // one word it is up to say. A band always has its `×` out there, so a
        // band always keeps the gap.
        right.max(text_left)
    } else {
        (right - gap).max(text_left)
    };
    NoticeBar {
        frame: strip,
        shape: say.shape,
        // A pill is a surface and not a row: nothing stands under it to be
        // separated from, so its hairline has no height and the paint draws
        // none.
        edge: if pill {
            [strip[0], strip[3], strip[2], strip[3]]
        } else {
            [strip[0], strip[3] - hairline, strip[2], strip[3]]
        },
        text: [text_left, strip[1], text_right, strip[3]],
        verbs,
        close,
        record: None,
        dropped,
        words: say.words.to_vec(),
        field: say.field.map(|field| (field.text.to_owned(), field.caret)),
    }
}

/// **The sentence as much of it as the row it was left can hold** (§7.43).
///
/// The ruling's first clause — 「按钮保持完整,文案截断带省略号」 — turned into the
/// one call this window already makes for that question, with the caller's own
/// font handed in because a prefix is only the right prefix against the face
/// that will draw it.
///
/// **A lone `…` is nothing said.** `settings::ellipsized` answers a bare
/// ellipsis when not even one character fits, which is what CSS draws and is
/// right for a label in a table; in a strip whose other half is a row of buttons
/// it is a dot of noise where a sentence used to be, and the ruling's next
/// clause is that the prose is what disappears. So the floor is one character
/// plus the ellipsis, and under it the row is the buttons and the `×`.
#[must_use]
pub fn sentence(
    say: NoticeSay<'_>,
    bar: &NoticeBar,
    font_px: f32,
    measure: &mut dyn FnMut(&str, f32) -> f32,
) -> String {
    let available = bar.text[2] - bar.text[0];
    if available <= 0.0 {
        return String::new();
    }
    let said = crate::settings::ellipsized(say.text, available, font_px, measure);
    if said.chars().all(|character| character == '\u{2026}') {
        return String::new();
    }
    said
}

/// What is under the pointer, or `None` when the pointer is not on the strip.
#[must_use]
pub fn hit(bar: &NoticeBar, x: f32, y: f32) -> Option<NoticeElement> {
    let inside = |rect: [f32; 4]| x >= rect[0] && x < rect[2] && y >= rect[1] && y < rect[3];
    if let Some(record) = bar.record.as_ref().filter(|record| inside(record.frame)) {
        return Some(
            record
                .verbs
                .iter()
                .find(|(_, box_)| inside(*box_))
                .map_or(NoticeElement::Body, |(verb, _)| NoticeElement::Verb(*verb)),
        );
    }
    if !inside(bar.frame) {
        return None;
    }
    if bar.close.is_some_and(inside) {
        return Some(NoticeElement::Close);
    }
    Some(
        bar.verbs
            .iter()
            .find(|(_, box_)| inside(*box_))
            .map_or(NoticeElement::Body, |(verb, _)| NoticeElement::Verb(*verb)),
    )
}

/// **What the strip claims of the pointer at this point** — [`hit`], less a
/// strip with nothing to press (owner's ruling 2026-09-12).
///
/// A confirmation floating over a document is *the document's* surface for the
/// second it is up: it is neither hovered nor pressed, and the words under it go
/// on answering. Every other strip claims its whole frame, `Body` included — a
/// bar with a hole in it would let a click through onto a cell that is not
/// under the pointer. This is the answer the window's pointer router places
/// above the docked chrome (`Runtime::pointer_target_at`), so the hover and the
/// press ask it and nothing else.
#[must_use]
pub fn claim(bar: &NoticeBar, x: f32, y: f32) -> Option<NoticeElement> {
    if bar.verbs.is_empty() && bar.close.is_none() {
        return None;
    }
    hit(bar, x, y)
}

/// Draw one strip.
///
/// `say` is the sentence **as it fits** — [`Notice::text`] when the whole of it
/// does, and the longest prefix of it with a `…` when it does not. Elided by the
/// caller and not here, on this module's own standing division: the box is a
/// number and the prefix that fills it is a question only something holding a
/// font can answer (`settings::ellipsized`, the same one the settings page's
/// three-line descriptions use). Empty draws nothing, which is what a row with
/// no room for prose is.
#[must_use]
pub fn build(
    bar: &NoticeBar,
    say: &str,
    hover: Option<NoticeElement>,
    palette: &ChromePalette,
    scale: f32,
) -> OverlayLayer {
    let px = |logical: f32| logical * scale;
    let alpha = |value: u8| f32::from(value) / 255.0;
    let pill = bar.shape == NoticeShape::Pill;
    // **A pill is a floating surface and a band is a row of the pane.**
    //
    // The band takes `--panel`, opaque, with the palette's one self-alpha'd
    // border along its foot: it is furniture in the pane's own column and the
    // thing under it is a terminal.
    //
    // The pill takes the raised colour every floating surface in this window
    // takes, let down to `NEWS_PILL_GROUND_ALPHA` so the document reads through
    // it — the ruling's own 92%: a message standing *over* a page rather than
    // cut out of it, which is how a reader knows nothing has moved underneath.
    // Its border is the same ring a menu wears, drawn as the outer of the two
    // rounded fills exactly as a `border: 1px solid` border-box is.
    let mut quads = if pill {
        let radius = px(crate::seats::NEWS_PILL_RADIUS_LOGICAL_PX);
        let border = px(1.0).round().max(1.0);
        let face = [
            bar.frame[0] + border,
            bar.frame[1] + border,
            bar.frame[2] - border,
            bar.frame[3] - border,
        ];
        let mut quads = rounded_overlay_fill(
            bar.frame,
            radius,
            palette.menu_border,
            crate::seats::NEWS_PILL_GROUND_ALPHA,
        );
        quads.extend(rounded_overlay_fill(
            face,
            (radius - border).max(0.0),
            palette.menu_surface,
            crate::seats::NEWS_PILL_GROUND_ALPHA,
        ));
        quads
    } else {
        vec![
            OverlayQuad {
                rect: bar.frame,
                color: palette.termhost,
                alpha: 1.0,
            },
            // `--border` rather than the pane head's `--border-soft`: the head's
            // hairline is a composite over `--termbg` and this band is not on
            // `--termbg`, so it takes the one border in the palette that carries
            // its own alpha and is therefore true on any ground.
            OverlayQuad {
                rect: bar.edge,
                color: palette.menu_border,
                alpha: alpha(palette.menu_border_alpha),
            },
        ]
    };
    let mut labels = Vec::new();
    let mut sprites = Vec::new();

    if bar.text[2] > bar.text[0] && !say.is_empty() {
        labels.push(ChromeLabel {
            mono: false,
            text: say.to_owned(),
            rect: bar.text,
            font_size_px: px(FONT_LOGICAL_PX),
            // `--ink2` over `--panel`: a notice is wayfinding rather than
            // content, and it sits a step below the terminal's own ink for the
            // same reason the title bar does.
            color: palette.title_text,
            align_right: false,
            align_center: false,
            letter_spacing_em: 0.0,
            weight: ChromeLabelWeight::Regular,
            tabular_numerals: false,
            clip: Some(bar.text),
        });
    }

    for (verb, box_) in &bar.verbs {
        let hovered = hover == Some(NoticeElement::Verb(*verb));
        if hovered {
            quads.extend(rounded_overlay_fill(
                *box_,
                px(VERB_RADIUS_LOGICAL_PX),
                palette.caption_hover,
                1.0,
            ));
        }
        if verb.is_mark() {
            sprites.push(verb_mark(
                *verb,
                *box_,
                bar.record.is_some(),
                hovered,
                palette,
                scale,
            ));
            continue;
        }
        // **A question strip's field**: a box on the band holding the line as typed, and its caret
        // while it holds the keyboard. The ring and the raised ground a menu wears, so it reads as
        // a place to type and not as a word to press.
        if *verb == NoticeVerb::QuestionField {
            let border = px(1.0).round().max(1.0);
            quads.push(OverlayQuad {
                rect: *box_,
                color: palette.menu_border,
                alpha: alpha(palette.menu_border_alpha),
            });
            quads.push(OverlayQuad {
                rect: [
                    box_[0] + border,
                    box_[1] + border,
                    box_[2] - border,
                    box_[3] - border,
                ],
                color: palette.menu_surface,
                alpha: 1.0,
            });
            let pad = question_field_pad(scale);
            let inside = [box_[0] + pad, box_[1], box_[2] - pad, box_[3]];
            if let Some((line, caret)) = &bar.field {
                let shift = caret.map_or(0.0, |caret| {
                    question_field_shift(caret, inside[2] - inside[0])
                });
                if !line.is_empty() {
                    labels.push(ChromeLabel {
                        mono: false,
                        text: line.clone(),
                        rect: [inside[0] - shift, inside[1], inside[2], inside[3]],
                        font_size_px: px(FONT_LOGICAL_PX),
                        color: palette.title_text_hover,
                        align_right: false,
                        align_center: false,
                        letter_spacing_em: 0.0,
                        weight: ChromeLabelWeight::Regular,
                        tabular_numerals: false,
                        clip: Some(inside),
                    });
                }
                if let Some(caret) = caret {
                    let x = question_field_caret_x(*box_, *caret, scale).round();
                    let inset = px(4.0).round();
                    quads.push(OverlayQuad {
                        rect: [x, box_[1] + inset, x + border, box_[3] - inset],
                        color: palette.title_text_hover,
                        alpha: 1.0,
                    });
                }
            }
            continue;
        }
        labels.push(ChromeLabel {
            mono: false,
            text: bar.word(*verb).to_owned(),
            rect: *box_,
            font_size_px: px(FONT_LOGICAL_PX),
            // The full ink of this ground against the sentence's muted one, at
            // rest and under the pointer alike: a word that only becomes ink
            // when the pointer finds it is a word nobody knows is pressable.
            //
            // **And the accent on a pill** (owner's ruling 2026-09-12, mock
            // §一: `.notice .act { color: var(--accent) }`). A band is a row of
            // chrome whose words are the only pressable thing in it; a pill is a
            // sentence floating over a document, and the one thing in it you can
            // act on has to say so in a colour rather than by being the only
            // text on the row.
            color: if pill {
                palette.accent
            } else {
                palette.title_text_hover
            },
            align_right: false,
            align_center: true,
            letter_spacing_em: 0.0,
            weight: ChromeLabelWeight::Medium,
            tabular_numerals: false,
            clip: Some(*box_),
        });
    }

    if let Some(close) = bar.close {
        let closing = hover == Some(NoticeElement::Close);
        if closing {
            quads.extend(rounded_overlay_fill(
                close,
                px(CLOSE_RADIUS_LOGICAL_PX),
                palette.caption_hover,
                1.0,
            ));
        }
        sprites.push(ChromeSprite::new(
            ChromeMark::TabClose,
            centred(close, px(CLOSE_GLYPH_LOGICAL_PX)),
            if closing {
                palette.title_text_hover
            } else {
                palette.title_text_muted
            },
        ));
    }

    if let Some(record) = &bar.record {
        // The record stands over the pane's body as a menu does: the raised ground every floating
        // surface in this window takes, inside the ring a menu wears, opaque — the terminal under
        // it is not the thing being read.
        let border = px(1.0).round().max(1.0);
        quads.push(OverlayQuad {
            rect: record.frame,
            color: palette.menu_border,
            alpha: alpha(palette.menu_border_alpha),
        });
        quads.push(OverlayQuad {
            rect: [
                record.frame[0] + border,
                record.frame[1],
                record.frame[2] - border,
                record.frame[3] - border,
            ],
            color: palette.menu_surface,
            alpha: 1.0,
        });
        for (rect, text) in &record.lines {
            labels.push(ChromeLabel {
                mono: false,
                text: text.clone(),
                rect: *rect,
                font_size_px: px(FONT_LOGICAL_PX),
                color: palette.title_text,
                align_right: false,
                align_center: false,
                letter_spacing_em: 0.0,
                weight: ChromeLabelWeight::Regular,
                tabular_numerals: false,
                clip: Some(*rect),
            });
        }
        if let Some((rect, text)) = &record.page_label {
            labels.push(ChromeLabel {
                mono: false,
                text: text.clone(),
                rect: *rect,
                font_size_px: px(FONT_LOGICAL_PX),
                color: palette.title_text_muted,
                align_right: false,
                align_center: true,
                letter_spacing_em: 0.0,
                weight: ChromeLabelWeight::Regular,
                tabular_numerals: true,
                clip: Some(*rect),
            });
        }
        // **The foot's verbs**: the pager's marks, and the answers the row had no room for, drawn
        // as the row draws its own.
        for (verb, box_) in &record.verbs {
            let hovered = hover == Some(NoticeElement::Verb(*verb));
            if hovered {
                quads.extend(rounded_overlay_fill(
                    *box_,
                    px(VERB_RADIUS_LOGICAL_PX),
                    palette.caption_hover,
                    1.0,
                ));
            }
            if verb.is_mark() {
                sprites.push(verb_mark(*verb, *box_, true, hovered, palette, scale));
                continue;
            }
            labels.push(ChromeLabel {
                mono: false,
                text: bar.word(*verb).to_owned(),
                rect: *box_,
                font_size_px: px(FONT_LOGICAL_PX),
                color: palette.title_text_hover,
                align_right: false,
                align_center: true,
                letter_spacing_em: 0.0,
                weight: ChromeLabelWeight::Medium,
                tabular_numerals: false,
                clip: Some(*box_),
            });
        }
    }

    OverlayLayer {
        quads,
        labels,
        sprites,
        ..OverlayLayer::default()
    }
}

/// **A verb drawn as a mark**, in the close tool's box and ink: the `⌄` pointing down while the
/// record is put back and up while it shows (`open`), and the pager's chevron turned to the side
/// it pages towards.
fn verb_mark(
    verb: NoticeVerb,
    box_: [f32; 4],
    open: bool,
    hovered: bool,
    palette: &ChromePalette,
    scale: f32,
) -> ChromeSprite {
    let turned_degrees = match verb {
        NoticeVerb::RecordEarlier => 90,
        NoticeVerb::RecordLater => 270,
        _ if open => 180,
        _ => 0,
    };
    ChromeSprite::new(
        ChromeMark::Chevron { turned_degrees },
        centred(box_, CLOSE_GLYPH_LOGICAL_PX * scale),
        if hovered {
            palette.title_text_hover
        } else {
            palette.title_text_muted
        },
    )
}

/// A box of `size` centred in `rect`.
fn centred(rect: [f32; 4], size: f32) -> [f32; 4] {
    let x = (rect[0] + (rect[2] - rect[0] - size) / 2.0).round();
    let y = (rect[1] + (rect[3] - rect[1] - size) / 2.0).round();
    [x, y, x + size, y + size]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RED (T-INTEGRATION-INJECT-1) — retiring the PowerShell prompt removes
    /// its notice states and verbs without disturbing the preview strip.
    ///
    /// MUTATION: remove `ReloadFromDisk` from `DiskChanged::verbs`.
    #[test]
    fn the_retired_powershell_strip_leaves_only_the_preview_notice_model() {
        let states = [Notice::DiskChanged, Notice::DiskDeleted];
        assert_eq!(
            states.map(Notice::text),
            [
                Text::PreviewDiskChanged.text(),
                Text::PreviewDiskDeleted.text()
            ]
        );
        assert_eq!(
            Notice::DiskChanged.verbs(),
            &[NoticeVerb::KeepMyEdits, NoticeVerb::ReloadFromDisk]
        );
        assert!(Notice::DiskDeleted.verbs().is_empty());
        assert_eq!(
            [
                NoticeVerb::ReloadFromDisk.text(),
                NoticeVerb::KeepMyEdits.text(),
                NoticeVerb::OpenExternally.text(),
            ],
            [
                Text::PreviewDiskReload.text(),
                Text::PreviewDiskKeep.text(),
                Text::PreviewOpenExternally.text(),
            ]
        );
    }

    /// RED (31) — **The notice values follow their UI roles.**
    ///
    /// These product constants differ from their role values on BASE.
    /// MUTATION: restore PADDING_LEFT_LOGICAL_PX to 11.0.
    /// MUTATION: restore PADDING_RIGHT_LOGICAL_PX to 8.0.
    /// MUTATION: restore VERB_RADIUS_LOGICAL_PX to 5.0.
    /// MUTATION: restore CLOSE_RADIUS_LOGICAL_PX to 6.0.
    #[test]
    fn ui_spec_notice_values_follow_the_rule() {
        let rules = [
            (
                PADDING_LEFT_LOGICAL_PX,
                bt_render::SEAT_TITLE_PADDING_LOGICAL_PX,
                "PADDING_LEFT_LOGICAL_PX: UI-SPEC.md S6 strip leading",
            ),
            (
                PADDING_RIGHT_LOGICAL_PX,
                bt_render::SEAT_TITLE_TRAILING_PADDING_LOGICAL_PX,
                "PADDING_RIGHT_LOGICAL_PX: UI-SPEC.md S6 strip trailing",
            ),
            (
                VERB_RADIUS_LOGICAL_PX,
                6.0,
                "VERB_RADIUS_LOGICAL_PX: UI-SPEC.md R6 settings::BUTTON_RADIUS_LOGICAL_PX",
            ),
            (
                CLOSE_RADIUS_LOGICAL_PX,
                crate::seats::PREVIEW_TOOL_RADIUS_LOGICAL_PX,
                "CLOSE_RADIUS_LOGICAL_PX: UI-SPEC.md R8 tool box",
            ),
        ];
        let failures: Vec<_> = rules
            .into_iter()
            .filter(|(actual, expected, _)| actual != expected)
            .collect();
        assert!(failures.is_empty(), "{failures:?}");
    }

    const STRIP: [f32; 4] = [100.0, 40.0, 700.0, 70.0];

    /// A band's `×`. Every test below that reads one is about a band, where
    /// it is always there; a pill has none by the ruling of 2026-09-12.
    fn close_of(bar: &NoticeBar) -> [f32; 4] {
        bar.close.expect("a band wears a close")
    }

    /// RED — **the disk-change pill keeps its two verbs and drops the `×`**
    /// (owner's ruling 2026-09-12; §7.1.3x ②; mock §一).
    ///
    /// The band and the pill are one piece of furniture in two shapes, which is
    /// why they are one module: `Reload` in a window and `Reload` in a pane have
    /// to be the same press of the same button. What changes with the shape is
    /// the ground it is drawn on, the ink of the word you can act on, and the
    /// `×` — which a pill has not got, because `Keep my edits` is that door said
    /// in words and Escape is the ladder it always was.
    ///
    /// RED GATE: give the pill a close box and the last assertion goes red; drop
    /// a verb from it and the first two do.
    #[test]
    fn the_disk_change_pill_keeps_its_two_verbs_and_drops_the_close() {
        let pill = lay_out(
            STRIP,
            NoticeSay::pill(Notice::DiskChanged.text(), Notice::DiskChanged.verbs()),
            &[90.0, 60.0],
            1.0,
        );
        assert_eq!(
            pill.verbs.iter().map(|(verb, _)| *verb).collect::<Vec<_>>(),
            [NoticeVerb::KeepMyEdits, NoticeVerb::ReloadFromDisk],
            "the pill offers something other than the two answers the strip offered"
        );
        let boxes: Vec<[f32; 4]> = pill.verbs.iter().map(|(_, box_)| *box_).collect();
        assert!(
            boxes[0][2] < boxes[1][0],
            "the two words share a pixel: {boxes:?}"
        );
        assert_eq!(
            boxes[1][2],
            STRIP[2] - 10.0,
            "the action does not stand at the pill's own right hand"
        );
        assert_eq!(pill.close, None, "a pill wears an × it has no room to mean");
        assert_eq!(
            pill.edge[3], pill.edge[1],
            "a pill drew a hairline under itself, as though something stood below it"
        );
        // The sentence still takes what is left, and the words still keep their
        // whole boxes — §7.43's order, unchanged by the shape.
        assert!(pill.text[2] <= boxes[0][0]);
        // A confirmation has no verbs at all, and then the sentence has the
        // whole pill: nothing to press, and nothing that takes a press.
        let flash = lay_out(STRIP, NoticeSay::pill("Saved", &[]), &[], 1.0);
        assert!(flash.verbs.is_empty() && flash.close.is_none());
        assert!(flash.text[2] > flash.text[0]);
        // And the band form keeps its row, hairline and ×.
        let band = lay_out(
            STRIP,
            NoticeSay::band(Notice::DiskChanged),
            &[90.0, 100.0],
            1.0,
        );
        assert!(band.close.is_some(), "the terminal's band lost its way out");
        assert!(band.edge[3] > band.edge[1]);
    }

    /// PIN — **a pill sized for its words holds them**, at every scale the
    /// product is drawn at and for every shape of news it carries (owner's
    /// ruling 2026-09-12; §7.1.3x ②).
    ///
    /// [`pill_content_width`] and [`lay_out`] are two readings of one row, and
    /// the pill is the one surface in this window whose *box* is decided by the
    /// first and whose *contents* are placed by the second. A third of a pixel
    /// of disagreement between them is not a hairline: it is the leftmost verb
    /// failing the `left < text_left` test and not being offered at all, or the
    /// sentence coming back with a `…` on a pill that was sized for the whole of
    /// it. Fractional scales are where that would happen — 1.25 and 1.5 are what
    /// a Windows laptop reports — so they are the ones pinned here.
    ///
    /// RED GATE: round the pill's padding one way in [`pill_pad_x`] and the
    /// other way in [`crate::seats::news_pill_box`], or drop the `.ceil()` that
    /// makes the box a whole pixel wider than its words, and the verbs start
    /// falling off at some scale in this table.
    #[test]
    fn a_pill_sized_for_its_words_holds_every_one_of_them() {
        // Wide enough that nothing here is ever clamped: this test is about the
        // hug, and the clamp has its own.
        let body = [0.0, 0.0, 4000.0, 900.0];
        let offered: &[NoticeVerb] = &[NoticeVerb::KeepMyEdits, NoticeVerb::ReloadFromDisk];
        for scale in [1.0, 1.25, 1.5, 1.75, 2.0, 2.5] {
            for text in [0.0, 37.0, 216.4, 511.25] {
                for count in 0..=2 {
                    let widths = [61.5, 44.25][..count].to_vec();
                    let verbs = &offered[..count];
                    let content = pill_content_width(text, &widths, scale);
                    let pill = crate::seats::news_pill_box(body, scale, content)
                        .expect("a body this size holds a pill at any scale");
                    let bar = lay_out(
                        pill,
                        NoticeSay::pill("Changed on disk", verbs),
                        &widths,
                        scale,
                    );
                    assert_eq!(
                        bar.verbs.len(),
                        verbs.len(),
                        "a pill sized for {count} words at scale {scale} offers {} of them",
                        bar.verbs.len()
                    );
                    assert!(
                        bar.text[2] - bar.text[0] >= text,
                        "the sentence was measured at {text} and given \
                         {} of the pill it was sized for, at scale {scale} with {count} words",
                        bar.text[2] - bar.text[0]
                    );
                }
            }
        }
    }

    /// The `×` keeps the trailing column, the verbs keep theirs in the order
    /// they are read, and the sentence takes what is left — the strip's whole
    /// arithmetic, in the order it is decided.
    #[test]
    fn the_close_keeps_the_trailing_column_and_the_sentence_takes_what_is_left() {
        let bar = lay_out(
            STRIP,
            NoticeSay::band(Notice::DiskChanged),
            &[90.0, 100.0],
            1.0,
        );
        assert_eq!(
            close_of(&bar)[2],
            694.0,
            "UI-SPEC.md S6: 6px of padding off the right edge"
        );
        assert_eq!(close_of(&bar)[2] - close_of(&bar)[0], 22.0);
        let boxes: Vec<[f32; 4]> = bar.verbs.iter().map(|(_, box_)| *box_).collect();
        assert_eq!(
            bar.verbs.iter().map(|(verb, _)| *verb).collect::<Vec<_>>(),
            [NoticeVerb::KeepMyEdits, NoticeVerb::ReloadFromDisk],
            "read left to right in the order the notice gives them"
        );
        assert!(
            boxes[0][2] < boxes[1][0],
            "the two words never share a pixel: {boxes:?}"
        );
        assert!(
            boxes[1][2] <= close_of(&bar)[0],
            "nor does the last word share one with the ×"
        );
        assert_eq!(
            boxes[1][2] - boxes[1][0],
            114.0,
            "100 measured + 7 each side"
        );
        assert!(
            bar.text[2] <= boxes[0][0],
            "the sentence stops one gap short of the first word"
        );
        assert_eq!(
            bar.text[0], 112.0,
            "UI-SPEC.md S6: 12px of padding off the left edge"
        );
    }

    /// A pane too narrow to hold the sentence still holds the verbs. The strip
    /// exists to be pressed, and a bar that gave its last pixels to a sentence
    /// nobody can act on would be the wrong half surviving.
    #[test]
    fn a_narrow_pane_keeps_its_verbs_and_gives_up_its_sentence() {
        let bar = lay_out(
            [0.0, 0.0, 275.0, 30.0],
            NoticeSay::band(Notice::DiskChanged),
            &[90.0, 100.0],
            1.0,
        );
        assert_eq!(close_of(&bar)[2] - close_of(&bar)[0], 22.0);
        assert_eq!(bar.verbs.len(), 2);
        assert!(
            bar.text[2] <= bar.text[0],
            "an empty box, which `build` draws nothing into: {:?}",
            bar.text
        );
        assert!(
            build(&bar, "", None, &bt_render::chrome_palette(), 1.0)
                .labels
                .iter()
                .all(|label| label.text != Notice::DiskChanged.text()),
            "the sentence is not drawn where there is no room for it"
        );
    }

    /// The whole frame is claimed. A press on the strip's empty width is the
    /// strip's, because a bar with a hole in it lets a click through onto a
    /// terminal cell that is nowhere near the pointer.
    #[test]
    fn the_strip_claims_its_whole_width_and_answers_for_every_part_of_it() {
        let bar = lay_out(
            STRIP,
            NoticeSay::band(Notice::DiskChanged),
            &[90.0, 100.0],
            1.0,
        );
        assert_eq!(hit(&bar, 105.0, 55.0), Some(NoticeElement::Body));
        assert_eq!(hit(&bar, 690.0, 55.0), Some(NoticeElement::Close));
        let (verb, box_) = bar.verbs[0];
        assert_eq!(
            hit(&bar, (box_[0] + box_[2]) / 2.0, 55.0),
            Some(NoticeElement::Verb(verb))
        );
        assert_eq!(hit(&bar, 105.0, 39.0), None, "above the strip is nobody's");
        assert_eq!(hit(&bar, 105.0, 70.0), None, "nor is the row below it");
    }

    /// **What the router is told a strip claims** (T-STRIP-HOVER-THROUGH,
    /// 2026-10-04): every band, `Body` included, and a strip with nothing to
    /// press not at all — a `Saved` floating over a document leaves the words
    /// under it answering (owner's ruling 2026-09-12).
    ///
    /// Red gate: answer [`hit`] for a verbless pill and the second assertion
    /// fails — the pill would swallow the hover and the press of the page under
    /// it; refuse a band's bare width and the first one does.
    #[test]
    fn a_strip_claims_its_frame_unless_it_has_nothing_to_press() {
        for kind in [Notice::DiskChanged, Notice::DiskDeleted] {
            let say = NoticeSay::band(kind);
            let bar = lay_out(STRIP, say, &vec![80.0; say.verbs.len()], 1.0);
            assert_eq!(claim(&bar, 105.0, 55.0), hit(&bar, 105.0, 55.0));
            assert_eq!(claim(&bar, 690.0, 55.0), Some(NoticeElement::Close));
            for (verb, box_) in &bar.verbs {
                let (x, y) = ((box_[0] + box_[2]) / 2.0, (box_[1] + box_[3]) / 2.0);
                assert_eq!(claim(&bar, x, y), Some(NoticeElement::Verb(*verb)));
            }
        }
        let saved = lay_out(STRIP, NoticeSay::pill("Saved", &[]), &[], 1.0);
        assert_eq!(hit(&saved, 105.0, 55.0), Some(NoticeElement::Body));
        assert_eq!(
            claim(&saved, 105.0, 55.0),
            None,
            "a pill with nothing to press claims nothing"
        );
    }

    /// The second state offers one verb and not three. A card is the report of
    /// one thing that happened, and the moment it offers two answers it is a
    /// dialog.
    /// The verb reuses the pane menu's own string, which is the one this build
    /// already ships for the one function both surfaces call.
    /// A stand-in for a proportional face: every character the same width, which
    /// is all this arithmetic needs and is monotonic in a prefix's length, which
    /// is what `settings::ellipsized`'s binary search needs.
    fn measured(text: &str, font_size_px: f32) -> f32 {
        text.chars().count() as f32 * font_size_px * 0.55
    }

    /// RED — **a button is never drawn under the sentence and never drawn
    /// half** (user ruling 2026-08-28, `docs/DESIGN.md` §7.43).
    ///
    /// Gate 5's 700×420 photograph: `PowerShell integration is not installed.`
    /// lying across `Add to $PROFILE`. Two things were wrong and the second is
    /// the one that made a picture — the verbs were laid out right to left with
    /// nothing stopping them walking off the strip's left edge, so at that width
    /// `Add to $PROFILE` started at a negative x; and the sentence's box was
    /// `(right - gap).max(text_left)`, which with a negative `right` clamps to
    /// the whole row. The label was then drawn from the left padding across
    /// everything.
    ///
    /// The ruling's order, asserted at every width between "roomy" and "one
    /// pixel": the buttons keep whole boxes, the sentence is elided into what is
    /// left, and when a button will not fit whole it is dropped rather than cut,
    /// taking the sentence with it. The `×` outlives everything.
    ///
    /// MUTATIONS: take the `left < text_left` break out and the "wholly inside"
    /// assertion goes red at the narrow widths; restore
    /// `(right - gap).max(text_left)` unconditionally and the "no overlap"
    /// assertion goes red at exactly the widths gate 5 photographed.
    #[test]
    fn a_notice_bars_actions_never_overlap_its_text() {
        let font = FONT_LOGICAL_PX;
        let widths: Vec<f32> = Notice::DiskChanged
            .verbs()
            .iter()
            .map(|verb| measured(verb.text(), font))
            .collect();
        let mut seen_without_every_verb = false;
        let mut seen_elided = false;
        for width in (1..=900).map(|step| step as f32) {
            let strip = [0.0, 0.0, width, 30.0];
            let bar = lay_out(strip, NoticeSay::band(Notice::DiskChanged), &widths, 1.0);
            let available = bar.text[2] - bar.text[0];
            let say = sentence(
                NoticeSay::band(Notice::DiskChanged),
                &bar,
                font,
                &mut measured,
            );
            seen_elided |= say.ends_with('\u{2026}');
            seen_without_every_verb |= bar.verbs.len() < Notice::DiskChanged.verbs().len();

            for (index, (verb, box_)) in bar.verbs.iter().enumerate() {
                // Whole, which is the half of the ruling that is about the
                // buttons: the box is exactly its caption plus its padding, and
                // all of it is on the strip. The caption is looked up by the
                // verb and never by position, because a row that has dropped a
                // word is exactly the row where the two disagree.
                let offered = Notice::DiskChanged
                    .verbs()
                    .iter()
                    .position(|offered| offered == verb)
                    .expect("a word on the strip is one the notice offers");
                assert_eq!(
                    box_[2] - box_[0],
                    (widths[offered] + 2.0 * VERB_PADDING_X_LOGICAL_PX).round(),
                    "at {width}px `{}` is not drawn whole: {box_:?}",
                    verb.text()
                );
                assert!(
                    box_[0] >= strip[0] && box_[2] <= strip[2],
                    "at {width}px `{}` hangs off the strip: {box_:?}",
                    verb.text()
                );
                assert!(
                    box_[2] <= close_of(&bar)[0],
                    "at {width}px `{}` reaches into the ×: {box_:?} / {:?}",
                    verb.text(),
                    bar.close
                );
                if index + 1 < bar.verbs.len() {
                    assert!(
                        box_[2] <= bar.verbs[index + 1].1[0],
                        "at {width}px two words share a pixel: {:?}",
                        bar.verbs
                    );
                }
                // And the sentence's own box stops short of every one of them,
                // which is the half that made the photograph.
                assert!(
                    bar.text[2] <= box_[0] || bar.text[2] <= bar.text[0],
                    "at {width}px the sentence's box runs into `{}`: {:?} / {box_:?}",
                    verb.text(),
                    bar.text
                );
            }
            assert!(
                bar.text[2] <= close_of(&bar)[0] || bar.text[2] <= bar.text[0],
                "at {width}px the sentence's box runs into the ×: {:?}",
                bar.text
            );
            // What is drawn fits what it was given, which is what the elision
            // buys over a clip: a clipped word ends mid-letter and reads as a
            // rendering fault rather than as "there is more".
            if !say.is_empty() {
                assert!(
                    measured(&say, font) <= available,
                    "at {width}px the drawn sentence is wider than its box: {say:?}"
                );
                assert!(
                    Notice::DiskChanged
                        .text()
                        .starts_with(say.trim_end_matches('\u{2026}')),
                    "at {width}px the sentence is not a prefix of itself: {say:?}"
                );
            }
            // The × is the last thing standing, at every width.
            assert_eq!(
                close_of(&bar)[2] - close_of(&bar)[0],
                (CLOSE_BOX_LOGICAL_PX).round()
            );
        }
        assert!(
            seen_elided,
            "no width in the sweep ever elided the sentence, so the ellipsis half \
             of the ruling is untested"
        );
        assert!(
            seen_without_every_verb,
            "no width in the sweep ever dropped a word, so the 「a button is never \
             cut」 half of the ruling is untested"
        );
    }

    /// RED — **and the widths gate 5 actually photographed.**
    ///
    /// A pane in a 700-pixel window is about 660 wide once the window's own
    /// chrome is off it; the sweep above covers it, and this names it so the
    /// number in the report is in the file.
    #[test]
    fn the_seven_hundred_pixel_window_draws_no_word_under_its_sentence() {
        let font = FONT_LOGICAL_PX;
        let widths: Vec<f32> = Notice::DiskChanged
            .verbs()
            .iter()
            .map(|verb| measured(verb.text(), font))
            .collect();
        let bar = lay_out(
            [0.0, 0.0, 660.0, 30.0],
            NoticeSay::band(Notice::DiskChanged),
            &widths,
            1.0,
        );
        assert_eq!(bar.verbs.len(), 2, "both words fit a 660px row whole");
        assert!(
            bar.text[2] <= bar.verbs[0].1[0],
            "the sentence stops short of the first word: {:?} / {:?}",
            bar.text,
            bar.verbs
        );
        let say = sentence(
            NoticeSay::band(Notice::DiskChanged),
            &bar,
            font,
            &mut measured,
        );
        let layer = build(&bar, &say, None, &bt_render::chrome_palette(), 1.0);
        for label in &layer.labels {
            assert!(
                measured(&label.text, font) <= label.rect[2] - label.rect[0] + 0.5,
                "{:?} does not fit the box it is drawn in: {:?}",
                label.text,
                label.rect
            );
        }
    }

    /// Ten pixels a character: a font a test can count.
    fn ten_a_character(text: &str, _size: f32) -> f32 {
        text.chars().count() as f32 * 10.0
    }

    /// RED (the fix round of 2026-12-04, Codex P1 3) — **a record entry is wrapped whole**: at the
    /// last space that fits, a run with no space at the last character that fits, a value's own
    /// lines kept as lines, an empty entry as an empty line — and every character is still there.
    ///
    /// MUTATION: cut each entry to its first line that fits (the panel before the fix round) —
    /// the rest of every long value is gone.
    #[test]
    fn a_record_entry_is_wrapped_whole() {
        let newline = char::from(10);
        let entries = vec![
            "one two three four".to_owned(),
            "abcdefghijklmnop".to_owned(),
            format!("first{newline}second"),
            String::new(),
        ];
        let lines = wrap_record(&entries, 80.0, 12.0, &mut ten_a_character);
        assert_eq!(
            lines,
            [
                "one two", "three", "four", "abcdefgh", "ijklmnop", "first", "second", ""
            ]
        );
        assert!(lines.iter().all(|line| ten_a_character(line, 12.0) <= 80.0));
    }

    /// RED (the fix round of 2026-12-04, Codex P1 3) — **a record longer than a page is paged**:
    /// at most `RECORD_PAGE_LINES` a page and no more than the body holds, a pager in the foot
    /// with `n / m`, a page past the last shown as the last, and the answers the row dropped
    /// flowed into the foot under it.
    ///
    /// MUTATION: lay out every line that fits on one page with no pager — the lines past it are
    /// never reachable.
    #[test]
    fn a_long_record_is_paged_with_the_dropped_answers_in_its_foot() {
        let bar = lay_out(
            [0.0, 0.0, 400.0, 30.0],
            NoticeSay::band(Notice::DiskDeleted),
            &[],
            1.0,
        );
        let wrapped: Vec<String> = (0..30).map(|at| format!("line {at}")).collect();
        let body = [0.0, 30.0, 400.0, 1000.0];
        let spill = [
            (NoticeVerb::Grant(crate::grant_card::GrantVerb::Allow), 40.0),
            (NoticeVerb::Grant(crate::grant_card::GrantVerb::Deny), 40.0),
        ];
        let first = lay_out_record(&bar, body, &wrapped, 0, &spill, 1.0).expect("a panel");
        assert_eq!(first.lines.len(), RECORD_PAGE_LINES);
        assert_eq!(first.pages, 3);
        assert_eq!(
            first.page_label.as_ref().map(|(_, label)| label.as_str()),
            Some("1 / 3")
        );
        let foot: Vec<NoticeVerb> = first.verbs.iter().map(|(verb, _)| *verb).collect();
        assert_eq!(
            foot[..2],
            [NoticeVerb::RecordEarlier, NoticeVerb::RecordLater]
        );
        assert_eq!(foot[2..], spill.map(|(verb, _)| verb));
        let past = lay_out_record(&bar, body, &wrapped, 9, &spill, 1.0).expect("a panel");
        assert_eq!(past.page, 2, "past the last is the last");
        assert_eq!(past.lines[0].1, "line 24");
        assert_eq!(past.lines.len(), 6);
        assert_eq!(past.frame, first.frame, "one height on every page");

        let short = [0.0, 30.0, 400.0, 30.0 + 12.0 + 18.0 * 5.0];
        let squeezed = lay_out_record(&bar, short, &wrapped, 0, &[], 1.0).expect("a panel");
        assert!(squeezed.lines.len() < 5, "no taller than the body");
        assert!(squeezed.frame[3] <= short[3]);
        let all = squeezed.pages * squeezed.lines.len();
        assert!(all >= wrapped.len(), "every line on some page");
        let sliver = lay_out_record(&bar, [0.0, 30.0, 400.0, 40.0], &wrapped, 0, &[], 1.0)
            .expect("a body with no room for a line still opens the panel");
        assert_eq!(sliver.lines.len(), 1, "one line, never none");
        assert!(
            sliver.page_label.is_some(),
            "and the pager to reach the rest"
        );
        assert!(
            lay_out_record(&bar, body, &[], 0, &[], 1.0).is_none(),
            "nothing to show is no panel"
        );
    }

    /// **A short pane still opens the whole record and every dropped answer** (Codex second
    /// pass, 2026-12-04): an 80 px body under a strip whose row dropped two answers, over a
    /// multiline record, used to leave no line once the padding, the pager's row and the
    /// answers' row were taken — `None`, and the `⌄` opened nothing. Now the pager shares the
    /// answers' row and the padding gives way: every height opens a panel with at least one
    /// line, the pager and every answer; from the first height that holds one line and the foot
    /// it fits inside the body, and below that it hangs past the body's foot.
    #[test]
    fn a_short_pane_opens_the_record_with_its_pager_and_its_answers() {
        use crate::grant_card::GrantVerb;
        let bar = lay_out(
            [0.0, 0.0, 400.0, 30.0],
            NoticeSay::band(Notice::DiskDeleted),
            &[],
            1.0,
        );
        // A multiline record: each of its lines is one of the panel's.
        let wrapped: Vec<String> = [
            "program: claude",
            "root: ~/.claude",
            "resource: mail · work",
            "operation: read",
            "why: the agent asked to read today's mail",
        ]
        .map(str::to_owned)
        .to_vec();
        let spill = [
            (NoticeVerb::Grant(GrantVerb::Allow), 40.0),
            (NoticeVerb::Grant(GrantVerb::AlwaysAllow), 90.0),
        ];
        let at = |height: f32| {
            let body = [0.0, 30.0, 400.0, 30.0 + height];
            let record = lay_out_record(&bar, body, &wrapped, 0, &spill, 1.0)
                .unwrap_or_else(|| panic!("a {height} px body opens the panel"));
            (body, record)
        };
        let foot = |record: &NoticeRecord| -> Vec<NoticeVerb> {
            record.verbs.iter().map(|(verb, _)| *verb).collect()
        };

        let (body, eighty) = at(80.0);
        assert!(!eighty.lines.is_empty(), "an 80 px body shows the record");
        assert_eq!(eighty.lines[0].1, "program: claude");
        assert_eq!(
            foot(&eighty),
            [
                NoticeVerb::RecordEarlier,
                NoticeVerb::RecordLater,
                NoticeVerb::Grant(GrantVerb::Allow),
                NoticeVerb::Grant(GrantVerb::AlwaysAllow),
            ],
            "the pager and both answers the row dropped"
        );
        assert!(eighty.frame[3] <= body[3], "inside the body");
        assert!(
            eighty.pages * eighty.lines.len() >= wrapped.len(),
            "every line on some page"
        );
        let last = lay_out_record(&bar, body, &wrapped, usize::MAX, &spill, 1.0).expect("a panel");
        assert_eq!(
            last.lines.last().map(|(_, text)| text.as_str()),
            Some("why: the agent asked to read today's mail"),
            "the last page reaches the last line"
        );

        // One line and one foot row, unpadded, is the first height that fits.
        let first_fit = RECORD_LINE_LOGICAL_PX + RECORD_FOOT_ROW_LOGICAL_PX;
        let (body, fits) = at(first_fit);
        assert_eq!(fits.lines.len(), 1);
        assert!(
            fits.frame[3] <= body[3],
            "the first height that fits holds the panel"
        );
        assert_eq!(foot(&fits), foot(&eighty));
        let (body, short) = at(first_fit - 1.0);
        assert_eq!(short.lines.len(), 1, "one line all the same");
        assert_eq!(foot(&short), foot(&eighty), "and the whole foot");
        assert!(short.frame[3] > body[3], "hanging past the body's foot");
        for height in 0..=200 {
            let (body, record) = at(height as f32);
            assert!(!record.lines.is_empty(), "{height} px: a line");
            let answers = foot(&record)
                .into_iter()
                .filter(|verb| matches!(verb, NoticeVerb::Grant(_)))
                .collect::<Vec<_>>();
            assert_eq!(
                answers,
                spill.map(|(verb, _)| verb),
                "{height} px: every answer"
            );
            assert_eq!(
                record.page_label.is_some(),
                record.pages > 1,
                "{height} px: a pager whenever there is more than one page"
            );
            assert!(
                record.pages * record.lines.len() >= wrapped.len(),
                "{height} px: every line on some page"
            );
            assert_eq!(
                record.frame[3] <= body[3],
                height as f32 >= first_fit,
                "{height} px: inside the body exactly from the first height that fits"
            );
        }
    }

    /// RED (Codex's part-2 review, P2-9) — **a narrow question strip keeps every choice**: four
    /// choices too wide for the row at their words' width share it, in their order, each box
    /// inside the strip and none overlapping; a wide strip lays them at their own widths as before.
    /// The field's line and its caret are shifted by one reading, so the caret stays inside.
    ///
    /// MUTATION: clear the verbs of a `Together` strip that does not fit — no choice is offered.
    #[test]
    fn a_narrow_question_strip_keeps_every_choice() {
        let verbs = [
            NoticeVerb::QuestionChoice(0),
            NoticeVerb::QuestionChoice(1),
            NoticeVerb::QuestionChoice(2),
            NoticeVerb::QuestionChoice(3),
        ];
        let words: Vec<String> = ["Ship it now", "Not yet", "Ask again later", "Never"]
            .iter()
            .map(|word| (*word).to_owned())
            .collect();
        for (width, narrow) in [(1_200.0, false), (220.0, true)] {
            let strip = [0.0, 0.0, width, 32.0];
            let bar = lay_out(
                strip,
                NoticeSay::question("Deploy?", &verbs, &words, None, true),
                &[90.0, 60.0, 120.0, 50.0],
                1.0,
            );
            let placed: Vec<NoticeVerb> = bar.verbs.iter().map(|(verb, _)| *verb).collect();
            assert_eq!(placed, verbs, "{width}: every choice, in its order");
            for pair in bar.verbs.windows(2) {
                assert!(pair[0].1[2] <= pair[1].1[0], "{width}: no overlap");
            }
            for (_, box_) in &bar.verbs {
                assert!(
                    box_[0] >= strip[0] && box_[2] <= strip[2],
                    "{width}: inside"
                );
            }
            let shared = bar.verbs[0].1[2] - bar.verbs[0].1[0];
            assert_eq!(
                narrow,
                (shared - (bar.verbs[3].1[2] - bar.verbs[3].1[0])).abs() < 0.5,
                "{width}: equal boxes only when narrow"
            );
        }
        // Two choices that differ only past the clip are told apart by their tips, which carry
        // the question too (Codex's part-2 r2 review, P2-6); a wide strip needs none.
        let alike: Vec<String> = ["Deploy to staging now", "Deploy to staging later"]
            .iter()
            .map(|word| (*word).to_owned())
            .collect();
        let two = [NoticeVerb::QuestionChoice(0), NoticeVerb::QuestionChoice(1)];
        let narrow = lay_out(
            [0.0, 0.0, 120.0, 32.0],
            NoticeSay::question("Where?", &two, &alike, None, true),
            &[150.0, 155.0],
            1.0,
        );
        let tips = narrow.question_choice_tips("Where?");
        assert_eq!(tips.len(), 2, "a tip on each clipped choice");
        assert_eq!(tips[0].0, 0);
        assert_eq!(tips[1].0, 1);
        assert_ne!(tips[0].2, tips[1].2, "the two choices are told apart");
        assert!(tips[0].2.contains("Where?") && tips[0].2.ends_with("now"));
        assert!(tips[1].2.ends_with("later"));
        let wide = lay_out(
            [0.0, 0.0, 1_200.0, 32.0],
            NoticeSay::question("Where?", &two, &alike, None, true),
            &[150.0, 155.0],
            1.0,
        );
        assert!(wide.question_choice_tips("Where?").is_empty());
        assert_eq!(question_field_shift(40.0, 100.0), 0.0);
        assert_eq!(question_field_shift(140.0, 100.0), 40.0);
        let field = [10.0, 0.0, 130.0, 20.0];
        let x = question_field_caret_x(field, 500.0, 1.0);
        assert!(x <= field[2], "the caret stays in its box: {x}");
    }
}
