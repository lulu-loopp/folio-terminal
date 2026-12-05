//! **One line of editable text**, and everything a caret does to it (T4, v2 ③).
//!
//! # Why this is a module and not a field on the graph
//!
//! This window already had two single-line editors when the graph asked for a
//! third: the tab-name editor in `main.rs`, and the preview's own edit surface.
//! Both grew their caret arithmetic where they stood, which is how a build ends
//! up with three answers to "what does `Ctrl+←` do at the start of a word" — and
//! two of them will be wrong in a different way.
//!
//! So the third one is written here instead, with no idea what it is inside:
//! it holds a `String`, a caret, a selection anchor and an IME composition, and
//! it answers commands. It does not know about fonts, rectangles, seats or git.
//! What that buys immediately is a search field with real word-jump and real
//! shift-selection for the cost of the tests below; what it buys later is that
//! the in-pane search the preview is owed can have the same field rather than a
//! fourth one.
//!
//! **The tab rename has migrated** (0.3, the files column's second batch). It
//! was deliberately left behind by the slice that introduced this type — a
//! surface with its own tests and its own IME path, and moving it in the same
//! breath would have made the type's first proof a refactor rather than a
//! feature — and it moved the day the files column needed a *second* field of
//! the same kind, to type a new file's name into. That is the moment the debt
//! had to be paid rather than a tidy-up: the alternative was a fourth
//! single-line editor, written beside the third, in the same file.
//!
//! What that editor keeps for itself is what this module says it holds no
//! opinion about — where the drawn window onto a long draft starts
//! (`TabRename::first_visible`), and what a name may legally be. What it gains
//! is everything here: shift-selection, the word verbs, a clipboard, and a
//! composition drawn at the caret instead of thrown away.
//!
//! # Bytes, not characters
//!
//! The caret is a **byte index into a `String`**, always on a character
//! boundary. The alternative — a character count — is a number that has to walk
//! the string to be used for anything, and every use here is either a slice or a
//! comparison. Every motion below lands on a boundary by construction, because
//! every one of them is computed from `char_indices`.

/// Where a caret can be asked to go.
///
/// **A closed list and not a key code**, for the reason `crate::files`'s own
/// `TreeCommand` is one: what `Home` does to a line is a fact about the line,
/// and it has to be assertable without a keyboard. The translation from winit
/// lives beside the window that reads winit.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TextMove {
    Left,
    Right,
    /// To the start of the word behind the caret — `Ctrl+←`.
    WordLeft,
    /// To the end of the word ahead of it — `Ctrl+→`.
    WordRight,
    Home,
    End,
}

/// One line of text with a caret in it.
///
/// `Default` is an empty field with the caret at zero, which is what a field
/// nobody has typed into is.
///
/// **A masked field** ([`Self::masked`], 0.5.0 T-05-CONNECTOR-ACCOUNTS) holds a password: it is
/// drawn as one bullet per character, its `Debug` withholds the text, its word motions take the
/// whole line as one word, and its bytes are overwritten when it is cleared, taken or dropped.
///
/// **Its buffer never moves** (Codex review of T-05-11b, P1): a masked field's text and
/// composition live in allocations of [`MASKED_CAPACITY`] bytes taken up front, an edit that
/// would not fit is refused rather than let the `String` grow (a grown `String` leaves its old
/// allocation behind, unzeroed), and every edit that shortens it zeroes the bytes it gave up
/// ([`wipe_spare`]), so nothing of a password outlives its place in the field. Its clone is an
/// empty masked field: `Clone` never copies a password.
#[derive(Default, Eq, PartialEq)]
pub struct TextField {
    text: String,
    /// Byte index, on a character boundary.
    caret: usize,
    /// The other end of the selection, also a byte index. **Equal to the caret
    /// when there is no selection**, rather than an `Option`: every motion moves
    /// the caret and then either drags the anchor along or leaves it, and a
    /// separate "is there a selection" flag is a second thing to keep in step
    /// with a fact the two numbers already state.
    anchor: usize,
    /// What the IME is composing, which is **not part of [`Self::text`]**.
    ///
    /// A composition is text the reader has not committed: it is drawn at the
    /// caret and it disappears if they press Escape, so folding it into the
    /// buffer would mean un-typing it on cancel — which is the bug every
    /// hand-rolled IME field has. It arrives through [`Self::set_preedit`] and
    /// leaves through the commit, which is an ordinary [`Self::insert`].
    preedit: String,
    /// Whether this field holds a password ([`Self::masked`]).
    masked: bool,
}

/// What a masked field draws for each character it holds.
pub const MASK_BULLET: char = '\u{2022}';

/// **The room a masked field has, and its limit**: taken up front, so a password never moves
/// (a `String` that grows leaves its old allocation behind unzeroed), and never exceeded — an edit
/// that would need more is refused. An app password is a few dozen bytes.
pub(crate) const MASKED_CAPACITY: usize = 256;

/// **Zeros over every byte `buffer`'s allocation holds**, its spare room included, leaving it
/// empty with the allocation kept. The zeros are written as characters pushed into room the
/// `String` already has, so nothing is reallocated, and handed to `black_box` so the write is not
/// dropped as one nobody reads. A courtesy to the memory, not a boundary: this crate has no
/// `unsafe` for a volatile write.
pub(crate) fn wipe_string(buffer: &mut String) {
    let room = buffer.capacity();
    #[cfg(test)]
    crate::test_support::note_wiped(buffer.as_ptr(), room);
    buffer.clear();
    buffer.extend(std::iter::repeat_n('\0', room));
    std::hint::black_box(buffer.as_str());
    buffer.clear();
}

/// **Zeros over every byte `bytes`' allocation holds**, its spare room included, leaving it
/// empty with the allocation kept: [`wipe_string`] for bytes, written the same way.
pub(crate) fn wipe_bytes(bytes: &mut Vec<u8>) {
    let room = bytes.capacity();
    #[cfg(test)]
    crate::test_support::note_wiped(bytes.as_ptr(), room);
    bytes.clear();
    bytes.extend(std::iter::repeat_n(0, room));
    std::hint::black_box(bytes.as_slice());
    bytes.clear();
}

/// **Zeros over the bytes past `buffer`'s end**, up to its capacity: what an edit that shortened
/// it, or moved its tail down, left behind.
fn wipe_spare(buffer: &mut String) {
    let length = buffer.len();
    let spare = buffer.capacity() - length;
    buffer.extend(std::iter::repeat_n('\0', spare));
    std::hint::black_box(buffer.as_str());
    buffer.truncate(length);
}

impl Clone for TextField {
    /// A masked field's clone is an empty masked field: no copy of a password is ever made.
    fn clone(&self) -> Self {
        if self.masked {
            return Self::masked_with_room(self.text.capacity());
        }
        Self {
            text: self.text.clone(),
            caret: self.caret,
            anchor: self.anchor,
            preedit: self.preedit.clone(),
            masked: false,
        }
    }
}

impl std::fmt::Debug for TextField {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut field = f.debug_struct("TextField");
        if self.masked {
            field.field(
                "text",
                &format_args!("<{} characters>", self.text.chars().count()),
            );
        } else {
            field
                .field("text", &self.text)
                .field("preedit", &self.preedit);
        }
        field
            .field("caret", &self.caret)
            .field("anchor", &self.anchor)
            .field("masked", &self.masked)
            .finish()
    }
}

impl Drop for TextField {
    fn drop(&mut self) {
        if self.masked {
            self.overwrite();
        }
    }
}

impl TextField {
    /// **An empty field for a password**: drawn masked, never in `Debug`, overwritten when its
    /// text goes.
    #[must_use]
    pub fn masked() -> Self {
        Self::masked_with_room(MASKED_CAPACITY)
    }

    /// **An empty masked field of `room` bytes** (0.5.0 T-05-ICS-READER): a calendar's private
    /// address is a secret like a password and longer than one, so its field is given more room
    /// up front. Everything else is [`Self::masked`]'s: the room is taken once and never grown.
    #[must_use]
    pub fn masked_with_room(room: usize) -> Self {
        Self {
            text: String::with_capacity(room),
            preedit: String::with_capacity(room),
            masked: true,
            ..Self::default()
        }
    }

    /// **Hand the text over and leave the field empty**: the `String` itself moves, so its bytes
    /// are not copied; the composition, if any, is overwritten.
    pub fn take_text(&mut self) -> String {
        let room = if self.masked { self.text.capacity() } else { 0 };
        let text = std::mem::replace(&mut self.text, String::with_capacity(room));
        self.caret = 0;
        self.anchor = 0;
        self.clear_preedit();
        text
    }

    /// Zeros over the text's and the composition's whole allocations, then both emptied.
    fn overwrite(&mut self) {
        wipe_string(&mut self.text);
        wipe_string(&mut self.preedit);
    }

    /// The composition emptied, its whole allocation overwritten first when the field is masked.
    fn clear_preedit(&mut self) {
        if self.masked {
            wipe_string(&mut self.preedit);
        } else {
            self.preedit.clear();
        }
    }

    /// Whether `incoming` bytes fit where `replaced` bytes of the text go, for a masked field
    /// (any edit fits an ordinary one).
    fn fits(&self, replaced: usize, incoming: usize) -> bool {
        !self.masked || self.text.len() - replaced + incoming <= self.text.capacity()
    }

    /// A byte offset of the text, as an offset into what a masked field draws.
    fn masked_offset(&self, text: &str, at: usize) -> usize {
        text[..at].chars().count() * MASK_BULLET.len_utf8()
    }
    /// A field already holding this text, caret at the end.
    ///
    /// At the end and not at the start, because what it is for is "restore what
    /// was typed here" and a caret at zero would put the next keystroke in front
    /// of it.
    ///
    /// Only the tests build one this way today — the graph's field is born empty
    /// and typed into. It is kept because it is the one constructor a *restore*
    /// would use, and because every test below would otherwise open with four
    /// lines of `insert`.
    #[must_use]
    pub fn holding(text: &str) -> Self {
        Self {
            caret: text.len(),
            anchor: text.len(),
            text: text.to_owned(),
            preedit: String::new(),
            masked: false,
        }
    }

    /// **A field holding `text` with its first `selected` bytes selected**, and
    /// the caret at that selection's far end.
    ///
    /// The constructor a *rename* opens through (`TabRename::seed`), which is
    /// why it is a prefix and not an arbitrary pair: every door onto that editor
    /// selects from the start of the name — the whole draft on a tab, the stem
    /// on a file — and one constructor is what stops each door seeding its own
    /// pair of numbers and disagreeing with the next.
    ///
    /// The caret goes to the **end** of the prefix rather than to zero because
    /// that is what a forward selection is: the anchor is where the drag began
    /// and the caret is the end it was dragged to, which is what the browser's
    /// `setSelectionRange(0, dot)` means and what every verb below already
    /// assumes.
    ///
    /// `selected == 0` is the honest way to say "no selection", and it is what a
    /// field opened on a name with nothing worth pre-selecting gets.
    #[must_use]
    pub fn holding_selected(text: &str, selected: usize) -> Self {
        debug_assert!(
            text.is_char_boundary(selected),
            "a selection ends on a character boundary"
        );
        Self {
            caret: selected,
            anchor: 0,
            text: text.to_owned(),
            preedit: String::new(),
            masked: false,
        }
    }

    #[must_use]
    pub fn text(&self) -> &str {
        &self.text
    }

    /// The run the selection covers, empty when there is none — what a copy or
    /// a cut puts on the clipboard.
    #[must_use]
    pub fn selected_text(&self) -> &str {
        // Nothing of a password is handed out as a selection: no copy, no drag.
        if self.masked {
            return "";
        }
        &self.text[self.selection()]
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    /// Where the caret is, as a byte index — what the tests assert against and
    /// what a second reader of this field would place a candidate window from.
    #[must_use]
    pub fn caret(&self) -> usize {
        self.caret
    }

    /// The selected range, low end first. Empty when there is no selection.
    #[must_use]
    pub fn selection(&self) -> std::ops::Range<usize> {
        self.caret.min(self.anchor)..self.caret.max(self.anchor)
    }

    /// The text in front of the caret — what a painter measures to place it.
    ///
    /// The **caret's own** side and not the selection's, because a caret is
    /// where the next character goes however the selection was dragged.
    #[must_use]
    pub fn before_caret(&self) -> &str {
        &self.text[..self.caret]
    }

    #[must_use]
    pub fn preedit(&self) -> &str {
        &self.preedit
    }

    /// **What the field reads as right now** — the committed text with the
    /// composition spliced in where it is drawn.
    ///
    /// This is the string a reader is looking at, and it is deliberately *not*
    /// [`Self::text`]: the buffer is what survives an Escape, and what is on
    /// the glass is the buffer with the pre-edit standing at the caret. A
    /// surface that filters a list as you type has to filter against what is on
    /// the glass, or a Chinese query narrows nothing until the moment it is
    /// committed — which is a box that appears to ignore half of what was typed
    /// into it.
    ///
    /// Spliced at the caret rather than over the selection, on the painter's own
    /// arithmetic: a composition pushes the caret along and does not consume the
    /// selection until it commits, and one reading is what keeps the string that
    /// is measured and the string that is queried the same string.
    ///
    /// Borrowed when there is no composition, which is the ordinary case and
    /// every keystroke of it.
    #[must_use]
    pub fn composed(&self) -> std::borrow::Cow<'_, str> {
        if self.masked {
            let count = self.text.chars().count() + self.preedit.chars().count();
            return std::borrow::Cow::Owned(std::iter::repeat_n(MASK_BULLET, count).collect());
        }
        if self.preedit.is_empty() {
            return std::borrow::Cow::Borrowed(&self.text);
        }
        let mut composed = String::with_capacity(self.text.len() + self.preedit.len());
        composed.push_str(&self.text[..self.caret]);
        composed.push_str(&self.preedit);
        composed.push_str(&self.text[self.caret..]);
        std::borrow::Cow::Owned(composed)
    }

    /// **The selection as it stands in [`Self::composed`]** — what a painter that
    /// draws the composed string draws the selection and the caret from
    /// (T-SETTINGS-FIELDS-IME-POSITION).
    ///
    /// [`Self::selection`] while nothing is being composed. During a composition it
    /// is a bare caret just past the pre-edit: the letters being composed push the
    /// caret along and are not a selection, and the selection they will replace on
    /// commit is not shown over the composed string it no longer lines up with.
    #[must_use]
    pub fn composed_selection(&self) -> std::ops::Range<usize> {
        if self.masked {
            let selection = self.selection();
            if !self.preedit.is_empty() {
                let caret = self.masked_offset(&self.text, self.caret)
                    + self.masked_offset(&self.preedit, self.preedit.len());
                return caret..caret;
            }
            return self.masked_offset(&self.text, selection.start)
                ..self.masked_offset(&self.text, selection.end);
        }
        if self.preedit.is_empty() {
            return self.selection();
        }
        let caret = self.caret + self.preedit.len();
        caret..caret
    }

    /// What the IME is composing right now, or nothing when it has finished.
    ///
    /// A masked field refuses a composition longer than its room, and composes nothing.
    pub fn set_preedit(&mut self, text: &str) {
        self.clear_preedit();
        if self.masked && text.len() > self.preedit.capacity() {
            return;
        }
        self.preedit.push_str(text);
    }

    /// Put text in, replacing whatever is selected.
    ///
    /// The one door every character comes through — a keystroke, an IME commit,
    /// a paste — so "typing replaces the selection" is one rule written once.
    ///
    /// **A masked field refuses what would not fit in its room** ([`MASKED_CAPACITY`]) and
    /// answers `false`: the field keeps what it held, and its allocation never moves. Whatever the
    /// edit shortened or moved down is zeroed.
    pub fn insert(&mut self, text: &str) -> bool {
        let range = self.selection();
        if !self.fits(range.len(), text.len()) {
            self.clear_preedit();
            return false;
        }
        self.text.replace_range(range.clone(), text);
        if self.masked {
            wipe_spare(&mut self.text);
        }
        self.caret = range.start + text.len();
        self.anchor = self.caret;
        self.clear_preedit();
        true
    }

    /// Backspace: the selection if there is one, otherwise the character behind.
    ///
    /// Returns whether anything changed, so a caller can tell "nothing happened"
    /// from "something did" without comparing strings — which is what decides
    /// whether the search is re-asked.
    pub fn backspace(&mut self) -> bool {
        if self.selection().is_empty() {
            let Some(at) = self.previous_boundary(self.caret) else {
                return false;
            };
            self.anchor = at;
        }
        self.delete_selection()
    }

    /// Delete: the selection if there is one, otherwise the character ahead.
    pub fn delete(&mut self) -> bool {
        if self.selection().is_empty() {
            let Some(at) = self.next_boundary(self.caret) else {
                return false;
            };
            self.anchor = at;
        }
        self.delete_selection()
    }

    /// `Ctrl+Backspace`: the selection if there is one, otherwise the word
    /// behind the caret.
    ///
    /// The word is [`Self::word_boundary`]'s, which is the same edge `Ctrl+←`
    /// stops at — so "delete a word" and "walk a word" cannot disagree about
    /// where a word starts, which is the way a hand-rolled pair of these ends up
    /// eating a hyphen in one direction and not the other.
    pub fn delete_word_back(&mut self) -> bool {
        if self.selection().is_empty() {
            self.anchor = self.word_boundary(false);
        }
        self.delete_selection()
    }

    fn delete_selection(&mut self) -> bool {
        let range = self.selection();
        if range.is_empty() {
            return false;
        }
        self.text.replace_range(range.clone(), "");
        if self.masked {
            wipe_spare(&mut self.text);
        }
        self.caret = range.start;
        self.anchor = range.start;
        self.clear_preedit();
        true
    }

    /// Everything, selected — `Ctrl+A`.
    pub fn select_all(&mut self) {
        self.anchor = 0;
        self.caret = self.text.len();
    }

    /// **Put the caret at `at`**, keeping the selection's other end where it is
    /// when `extend` and dropping it onto the caret otherwise: a press puts a
    /// caret, a drag or a `Shift`+press carries the far end of a selection that
    /// began wherever the anchor stands (0.4.9 plan row 179).
    ///
    /// `at` is the pointer's answer ([`caret_at_x`]) and lands on a character
    /// boundary for the reason every motion above does: an offset past the end
    /// is the end, and one inside a character is the boundary in front of it.
    pub fn place(&mut self, at: usize, extend: bool) {
        // A masked field is drawn as bullets, so the offset a press names is one into them: the
        // character it counts is the one placed at.
        let at = if self.masked {
            self.text
                .char_indices()
                .map(|(start, _)| start)
                .nth(at / MASK_BULLET.len_utf8())
                .unwrap_or(self.text.len())
        } else {
            at
        };
        let mut at = at.min(self.text.len());
        while !self.text.is_char_boundary(at) {
            at -= 1;
        }
        self.caret = at;
        if !extend {
            self.anchor = at;
        }
    }

    /// Empty the field and the composition with it.
    pub fn clear(&mut self) {
        if self.masked {
            wipe_string(&mut self.text);
        }
        self.text.clear();
        self.caret = 0;
        self.anchor = 0;
        self.clear_preedit();
    }

    /// Move the caret, dragging the selection's far end along when `select`.
    ///
    /// **An unselecting motion collapses to the edge it moved towards**, which
    /// is what every text field on this platform does and is not the same as
    /// "move one character from the caret": with `abc` selected, pressing `←`
    /// puts the caret at `a` and pressing `→` puts it after `c`, and neither
    /// moves it a character further. Written out because the naive version — drop
    /// the selection, then move — eats a character every time.
    pub fn step(&mut self, motion: TextMove, select: bool) {
        let selection = self.selection();
        if !select && !selection.is_empty() && matches!(motion, TextMove::Left | TextMove::Right) {
            self.caret = match motion {
                TextMove::Left => selection.start,
                _ => selection.end,
            };
            self.anchor = self.caret;
            return;
        }
        self.caret = match motion {
            TextMove::Left => self.previous_boundary(self.caret).unwrap_or(0),
            TextMove::Right => self.next_boundary(self.caret).unwrap_or(self.text.len()),
            TextMove::WordLeft => self.word_boundary(false),
            TextMove::WordRight => self.word_boundary(true),
            TextMove::Home => 0,
            TextMove::End => self.text.len(),
        };
        if !select {
            self.anchor = self.caret;
        }
    }

    fn previous_boundary(&self, from: usize) -> Option<usize> {
        self.text[..from]
            .char_indices()
            .next_back()
            .map(|(at, _)| at)
    }

    fn next_boundary(&self, from: usize) -> Option<usize> {
        self.text[from..]
            .chars()
            .next()
            .map(|first| from + first.len_utf8())
    }

    /// The next word edge in one direction.
    ///
    /// **Two classes and not a dictionary**: a run of word characters, or a run
    /// of anything else, with whitespace skipped on the way out. That is what
    /// every editor's `Ctrl+←` does, and it is the rule that makes
    /// `refactor(git): fix` walk in the five steps a reader expects rather than
    /// in one.
    fn word_boundary(&self, forwards: bool) -> usize {
        // A password is one word: its spaces are not where a reader would stop, and a stop there
        // would say where they are.
        if self.masked {
            return if forwards { self.text.len() } else { 0 };
        }
        let chars: Vec<(usize, char)> = self.text.char_indices().collect();
        let end = self.text.len();
        // The caret's position in `chars`, as an index into the list of starts.
        let at = chars
            .iter()
            .position(|(start, _)| *start >= self.caret)
            .unwrap_or(chars.len());
        if forwards {
            let mut index = at;
            while index < chars.len() && chars[index].1.is_whitespace() {
                index += 1;
            }
            let word = index < chars.len() && is_word(chars[index].1);
            while index < chars.len()
                && !chars[index].1.is_whitespace()
                && is_word(chars[index].1) == word
            {
                index += 1;
            }
            chars.get(index).map_or(end, |(start, _)| *start)
        } else {
            let mut index = at;
            while index > 0 && chars[index - 1].1.is_whitespace() {
                index -= 1;
            }
            let word = index > 0 && is_word(chars[index - 1].1);
            while index > 0
                && !chars[index - 1].1.is_whitespace()
                && is_word(chars[index - 1].1) == word
            {
                index -= 1;
            }
            chars.get(index).map_or(end, |(start, _)| *start)
        }
    }
}

/// Whether a character belongs to a word, for the word walk.
///
/// Alphanumeric or `_`, which is the rule the shell's own word motions use and
/// the one a reader typing `fix_the_thing` means. Deliberately not "not
/// punctuation": a hyphenated branch name is two words to every editor there is,
/// and pretending otherwise here would make one field disagree with the terminal
/// beside it.
fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// **Where a press at `x` puts the caret in a line drawn from `from` on**
/// (0.4.9 plan row 179): the byte offset of the seam nearest `x`, where a seam
/// is a grapheme boundary of `text[from..]` and `seam_x(at)` is how far the
/// seam at byte `at` stands from the drawn window's left edge.
///
/// **The nearest seam and not the letter the pointer is inside**, which is this
/// window's rule on every face it has (§7.1.3q, `preview_edit::byte_at_x`): a
/// press on the right half of a character puts the caret after it, and a press
/// exactly on a character's middle belongs to the seam in front of it. A seam
/// is a grapheme boundary and never a `char` one, so a press never lands inside
/// a cluster — between a letter and its accent, or inside an emoji sequence.
///
/// A press left of the first seam is the first seam — the drawn window's own
/// start, which is where a box scrolled along a long draft begins — and one
/// past the last is the end of the line.
///
/// A free function over a closure because this module knows nothing about
/// fonts: the caller has the shaped run, and this is only the walk along it.
pub fn caret_at_x(text: &str, from: usize, x: f32, seam_x: impl Fn(usize) -> f32) -> usize {
    let mut best = from;
    let mut best_distance = (seam_x(from) - x).abs();
    let mut at = from;
    for cluster in bt_unicode::graphemes(&text[from..]) {
        at += cluster.len();
        let distance = (seam_x(at) - x).abs();
        // Strictly nearer: a tie stays with the seam in front.
        if distance < best_distance {
            best = at;
            best_distance = distance;
        }
    }
    best
}

/// **How strongly a selection inside a one-line chrome field is washed**: the
/// accent at this alpha, behind the text (0.4.9 plan row 180, ruling 1 — the
/// settings dialog's own recipe, §7.1.6c-6b, now every field's).
pub const SELECTION_WASH_ALPHA: f32 = 0.30;

/// **One line of a field as a painter laid it out** (0.4.9 plan rows 179 and
/// 180): where the line's first seam would stand in the window, how far the
/// line has been pushed left inside its box, the string on the glass, and where
/// each of that string's boundaries fell.
///
/// **Left behind by the painter and read by the press**, never measured a
/// second time: a press finds the seam under the pointer in the very table the
/// frame was laid out from, so the caret it puts and the letters on the glass
/// cannot disagree. One type for every field the window draws — the name
/// editor's six subjects, the find bar, the graph's search, the palette's box,
/// the git prompt and each field of the settings dialog.
///
/// The scroll is a distance in pixels and not a byte, because a settings field
/// is pushed left by exactly as much as keeps its caret inside the box, which is
/// rarely a seam. A box that scrolls by whole seams (the name editor's
/// `first_visible`) says the same thing as `advances.upto(first_visible)`.
#[derive(Clone, Debug, PartialEq)]
pub struct DrawnRun {
    /// The window pixel the run's own left edge stands on — the box's inside
    /// edge, where the first visible seam is drawn.
    pub left: f32,
    /// How far the run has been pushed left inside its box: the pixel of the
    /// line that stands at [`Self::left`].
    pub scroll_px: f32,
    /// The string on the glass, a composition included
    /// ([`TextField::composed`]); empty while a placeholder is drawn in its
    /// place, which is no text a caret can stand in.
    pub shown: String,
    /// Every boundary of [`Self::shown`], as the shaper placed it.
    pub advances: bt_render::ChromeTextAdvances,
}

impl DrawnRun {
    /// **The seam a press at window pixel `x` names** — the nearest one
    /// ([`caret_at_x`]), with a press left of the run's box taken as a press on
    /// its edge: a press in a field's padding, or on the tab body around a name,
    /// is a press at the first letter drawn and never on a letter scrolled out
    /// of sight (row 179 R6).
    #[must_use]
    pub fn press_at(&self, x: f32) -> usize {
        self.seam_nearest(x.max(self.left))
    }

    /// **The seam a drag at window pixel `x` reaches** — the nearest one, the
    /// letters scrolled out of the box included (row 179's review F5): a drag
    /// carried past either edge of a scrolled box reaches the seam that far
    /// along the line, and the box scrolls to the caret as it does for a key.
    /// So the hidden head is revealed by dragging left exactly as the hidden
    /// tail is by dragging right — one walk, two directions.
    #[must_use]
    pub fn drag_to(&self, x: f32) -> usize {
        self.seam_nearest(x)
    }

    fn seam_nearest(&self, x: f32) -> usize {
        caret_at_x(&self.shown, 0, x - self.left + self.scroll_px, |at| {
            self.advances.upto(at)
        })
    }

    /// **Where a selection of [`Self::shown`] is washed**, as the window pixels
    /// of its two ends cut to the run's box (`left` to `right`); `None` for a
    /// bare caret and for a selection scrolled wholly out of the box.
    #[must_use]
    pub fn selection_span(
        &self,
        selection: std::ops::Range<usize>,
        right: f32,
    ) -> Option<[f32; 2]> {
        selection_span(
            &self.advances,
            selection,
            self.left - self.scroll_px,
            [self.left, right],
        )
    }
}

/// **Where a selection is washed**, from the shaped run it is a range of: the
/// window pixels of its two ends, the run's first seam standing at `origin`,
/// cut to `clip` (the run's box, left and right) — `None` for a bare caret or
/// for a selection wholly outside the box.
///
/// The one span every field's selection is drawn in (0.4.9 plan row 180,
/// ruling 1), read off the same table the press reads.
#[must_use]
pub fn selection_span(
    advances: &bt_render::ChromeTextAdvances,
    selection: std::ops::Range<usize>,
    origin: f32,
    clip: [f32; 2],
) -> Option<[f32; 2]> {
    if selection.is_empty() {
        return None;
    }
    let from = (origin + advances.upto(selection.start)).max(clip[0]);
    let to = (origin + advances.upto(selection.end)).min(clip[1]);
    (from < to).then_some([from, to])
}

/// **What a clipboard can put into a field that holds one line.**
///
/// The first line and nothing after it, with the control characters taken out
/// of what is left. Two decisions, and each has an alternative worth naming:
///
/// * **The first line, not every line joined.** A field with one row can only
///   show one, so a multi-line paste has to lose something either way; losing
///   the rows after the first is a loss the reader can see and undo, while
///   joining them puts a query on the glass that matches nothing and looks like
///   one thing they typed.
/// * **Control characters removed, not escaped or kept.** A tab, a NUL or the
///   `\u{1b}` at the head of an escape sequence are not characters anybody meant
///   to search for; kept, they are invisible glyphs that make a query fail for a
///   reason nothing on the glass explains.
///
/// A free function because it is a fact about the clipboard and a one-line
/// field, not about any particular one — the caller inserts the answer through
/// the same [`TextField::insert`] a keystroke goes through.
#[must_use]
pub fn one_line(text: &str) -> String {
    text.split(['\r', '\n'])
        .next()
        .unwrap_or_default()
        .chars()
        .filter(|ch| !ch.is_control())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RED (Codex review of T-05-11b, P1) — **a masked field's buffer never moves**: its text and
    /// its composition stay in the allocations they were born with through typing, shortening,
    /// deleting and composing; an insert or a composition past [`MASKED_CAPACITY`] is refused and
    /// the field keeps what it held; and `take_text` hands over that very allocation, leaving a
    /// fresh one of the same room behind.
    ///
    /// MUTATION: drop the room check in `insert` — the oversized paste lands, the `String` grows
    /// and its old allocation, password and all, goes back to the allocator unzeroed.
    #[test]
    fn a_masked_fields_buffer_never_moves_and_refuses_what_would_not_fit() {
        let mut field = TextField::masked();
        let (text_at, preedit_at) = (field.text.as_ptr(), field.preedit.as_ptr());
        let unmoved = |field: &TextField| {
            assert_eq!(field.text.as_ptr(), text_at, "the text moved");
            assert_eq!(field.preedit.as_ptr(), preedit_at, "the composition moved");
            assert_eq!(field.text.capacity(), MASKED_CAPACITY);
            assert_eq!(field.preedit.capacity(), MASKED_CAPACITY);
        };
        assert!(field.insert(&"p".repeat(200)));
        assert!(
            !field.insert(&"q".repeat(MASKED_CAPACITY - 199)),
            "an insert past the room"
        );
        assert_eq!(field.text().len(), 200, "the field keeps what it held");
        assert!(field.insert(&"r".repeat(MASKED_CAPACITY - 200)));
        assert_eq!(field.text().len(), MASKED_CAPACITY);
        unmoved(&field);

        // Shortened by a shorter password over the whole, then by deletes.
        field.select_all();
        assert!(field.insert("short pass"));
        assert!(field.backspace());
        field.step(TextMove::Home, false);
        assert!(field.delete());
        assert_eq!(field.text(), "hort pas");
        field.select_all();
        assert!(field.delete());
        assert!(field.is_empty());
        unmoved(&field);

        // A composition past the room composes nothing; one within it composes.
        field.set_preedit(&"x".repeat(MASKED_CAPACITY + 1));
        assert!(field.preedit.is_empty());
        field.set_preedit("abc");
        assert_eq!(field.preedit, "abc");
        assert!(field.insert("abc"), "the commit");
        assert!(field.preedit.is_empty());
        unmoved(&field);

        let taken = field.take_text();
        assert_eq!(taken, "abc");
        assert_eq!(
            taken.as_ptr(),
            text_at,
            "the allocation itself is handed over"
        );
        assert_eq!(taken.capacity(), MASKED_CAPACITY);
        assert!(field.is_empty());
        assert_eq!(
            field.text.capacity(),
            MASKED_CAPACITY,
            "a fresh room behind"
        );

        // An ordinary field takes any length.
        let mut plain = TextField::default();
        assert!(plain.insert(&"q".repeat(MASKED_CAPACITY * 2)));
    }

    /// RED (Codex review of T-05-11b, P1) — **`wipe_string` leaves the allocation where it was,
    /// empty**: the input temporaries a password passes through (a paste's line, the clipboard's
    /// reply, an IME event's text, a keystroke's filtered text) are wiped in place, not dropped as
    /// they were.
    #[test]
    fn wipe_string_empties_a_buffer_in_place() {
        let mut buffer = String::with_capacity(64);
        buffer.push_str("zqxw plnt pass word");
        let at = buffer.as_ptr();
        wipe_string(&mut buffer);
        assert!(buffer.is_empty());
        assert_eq!(buffer.as_ptr(), at);
        assert_eq!(buffer.capacity(), 64);
        let mut empty = String::new();
        wipe_string(&mut empty);
        assert_eq!(empty.capacity(), 0, "nothing allocated for nothing");
    }

    /// RED (Codex review of T-05-11b, P1) — **a masked field's clone holds no password, and its
    /// `Debug` none either**: `Clone` gives an empty masked field, and `Debug` says how many
    /// characters there are.
    ///
    /// MUTATION: derive `Clone` — the clone carries the password.
    #[test]
    fn a_masked_fields_clone_and_debug_hold_no_password() {
        let mut field = TextField::masked();
        field.insert("zqxw plnt");
        let clone = field.clone();
        assert!(clone.is_empty() && clone.masked);
        assert_eq!(clone.text.capacity(), MASKED_CAPACITY);
        let said = format!("{field:?}");
        assert!(
            !said.contains("zqxw") && said.contains("<9 characters>"),
            "{said}"
        );
        let plain = TextField::holding("visible");
        assert_eq!(plain.clone().text(), "visible");
    }

    /// RED — **a masked field shows bullets and nothing of its text**: one bullet per character
    /// drawn, the caret and a press counted in bullets, no selection handed out, `Debug` without
    /// the text, the word motions over the whole line, and `take_text` leaving it empty
    /// (0.5.0 T-05-CONNECTOR-ACCOUNTS).
    ///
    /// MUTATION: return the text from `composed` for a masked field — the draw carries it.
    #[test]
    fn a_masked_field_shows_bullets_and_nothing_of_its_text() {
        let mut field = TextField::masked();
        field.insert("pa ss");
        assert_eq!(field.composed(), MASK_BULLET.to_string().repeat(5));
        assert_eq!(field.composed_selection(), 15..15);
        field.place(3, false);
        assert_eq!(
            field.caret(),
            1,
            "the second bullet's seam is the second character's"
        );
        field.select_all();
        assert_eq!(field.selected_text(), "");
        assert_eq!(field.composed_selection(), 0..15);
        let debug = format!("{field:?}");
        assert!(!debug.contains("pa ss"), "{debug}");
        field.place(0, false);
        field.step(TextMove::WordRight, false);
        assert_eq!(field.caret(), 5, "the line is one word");
        assert_eq!(field.take_text(), "pa ss");
        assert!(field.is_empty() && field.masked);
        assert_eq!(field.composed(), "");
    }

    /// T4 — typing goes in at the caret, and a selection is what it replaces.
    #[test]
    fn typing_lands_at_the_caret_and_replaces_whatever_is_selected() {
        let mut field = TextField::default();
        field.insert("fix");
        assert_eq!(field.text(), "fix");
        assert_eq!(field.caret(), 3);
        field.step(TextMove::Home, false);
        field.insert("hot");
        assert_eq!(field.text(), "hotfix");
        assert_eq!(field.caret(), 3, "the caret follows what was typed");

        field.select_all();
        assert_eq!(field.selection(), 0..6);
        field.insert("x");
        assert_eq!(field.text(), "x", "typing over a selection replaces it");
        assert_eq!(field.selection(), 1..1, "and leaves nothing selected");
    }

    /// T4 — backspace and delete take a character, or the selection when there
    /// is one, and say whether they took anything.
    #[test]
    fn backspace_and_delete_take_one_character_or_the_whole_selection() {
        let mut field = TextField::holding("abc");
        assert!(field.backspace());
        assert_eq!(field.text(), "ab");
        field.step(TextMove::Home, false);
        assert!(
            !field.backspace(),
            "there is nothing behind the start of the line"
        );
        assert!(field.delete());
        assert_eq!(field.text(), "b");
        assert!(field.delete(), "the last character still goes");
        assert!(field.is_empty());
        assert!(!field.delete(), "and an empty line has nothing to take");

        let mut field = TextField::holding("abcdef");
        field.step(TextMove::Home, false);
        field.step(TextMove::Right, true);
        field.step(TextMove::Right, true);
        assert_eq!(field.selection(), 0..2);
        assert!(field.backspace());
        assert_eq!(field.text(), "cdef", "the selection, not one character");
    }

    /// T4 — Home and End, and shift-selection to each.
    #[test]
    fn home_and_end_reach_the_ends_and_shift_selects_on_the_way() {
        let mut field = TextField::holding("branch name");
        field.step(TextMove::Home, false);
        assert_eq!(field.caret(), 0);
        assert!(field.selection().is_empty());
        field.step(TextMove::End, true);
        assert_eq!(field.selection(), 0..11, "shift dragged the far end along");
        field.step(TextMove::Home, false);
        assert!(
            field.selection().is_empty(),
            "a motion without shift drops the selection"
        );
    }

    /// T4 — an unselecting arrow collapses to the edge it moved towards rather
    /// than stepping a character past it.
    #[test]
    fn an_arrow_out_of_a_selection_lands_on_its_edge() {
        let mut field = TextField::holding("abcdef");
        field.step(TextMove::Home, false);
        field.step(TextMove::Right, true);
        field.step(TextMove::Right, true);
        field.step(TextMove::Right, true);
        assert_eq!(field.selection(), 0..3);
        field.step(TextMove::Left, false);
        assert_eq!(field.caret(), 0, "left goes to the selection's own start");

        field.select_all();
        field.step(TextMove::Right, false);
        assert_eq!(field.caret(), 6, "and right to its end");
    }

    /// T4 — the word walk crosses runs of word characters and runs of
    /// punctuation separately, and skips the whitespace between them.
    #[test]
    fn the_word_walk_stops_at_every_edge_a_reader_expects() {
        let mut field = TextField::holding("fix(git): the thing");
        field.step(TextMove::Home, false);
        let mut stops = Vec::new();
        for _ in 0..8 {
            field.step(TextMove::WordRight, false);
            stops.push(field.caret());
        }
        assert_eq!(
            stops,
            vec![3, 4, 7, 9, 13, 19, 19, 19],
            "fix | ( | git | ): | the | thing, and then the end holds"
        );

        let mut back = Vec::new();
        for _ in 0..8 {
            field.step(TextMove::WordLeft, false);
            back.push(field.caret());
        }
        assert_eq!(
            back,
            vec![14, 10, 7, 4, 3, 0, 0, 0],
            "the same edges, walked the other way"
        );
    }

    /// T4 — a word jump with shift selects what it crossed.
    #[test]
    fn a_word_jump_with_shift_selects_what_it_crossed() {
        let mut field = TextField::holding("one two");
        field.step(TextMove::WordLeft, true);
        assert_eq!(field.selection(), 4..7);
        field.insert("three");
        assert_eq!(field.text(), "one three");
    }

    /// T4 — a composition is drawn but is not in the text until it is committed,
    /// and a cancelled one leaves nothing behind.
    #[test]
    fn a_composition_is_not_in_the_text_until_it_is_committed() {
        let mut field = TextField::holding("v");
        field.set_preedit("ni'hao");
        assert_eq!(field.text(), "v", "the buffer is untouched while composing");
        assert_eq!(field.preedit(), "ni'hao");
        field.set_preedit("");
        assert_eq!(
            field.text(),
            "v",
            "and a cancelled composition un-types nothing"
        );
        field.set_preedit("ni");
        field.insert("\u{4f60}");
        assert_eq!(field.text(), "v\u{4f60}");
        assert!(
            field.preedit().is_empty(),
            "a commit ends the composition it came out of"
        );
    }

    /// T4 — every motion lands on a character boundary, whatever is in the line.
    #[test]
    fn every_motion_lands_on_a_character_boundary() {
        let mut field = TextField::holding("a\u{4f60}\u{597d}b");
        field.step(TextMove::Home, false);
        for _ in 0..6 {
            field.step(TextMove::Right, false);
            assert!(field.text().is_char_boundary(field.caret()));
        }
        assert_eq!(field.caret(), field.text().len());
        for _ in 0..6 {
            field.step(TextMove::Left, false);
            assert!(field.text().is_char_boundary(field.caret()));
        }
        assert_eq!(field.caret(), 0);
        assert_eq!(field.before_caret(), "");
    }

    /// PIN — **what the field reads as is the buffer with the composition
    /// standing in it** (user ruling 2026-09-05).
    ///
    /// The half of the palette's live narrowing that is a fact about a field
    /// rather than about a list: `composed` is the string on the glass, `text`
    /// is the string that survives an Escape, and they are two different
    /// questions with two different answers.
    ///
    /// MUTATIONS:
    /// (1) return `text` from `composed` — the second assertion goes red, and a
    ///     composed query narrows nothing until it commits;
    /// (2) splice the pre-edit at the end instead of the caret — the third goes
    ///     red, and the string that is filtered stops being the string that is
    ///     drawn;
    /// (3) fold the pre-edit into `text` — the fourth goes red, and cancelling
    ///     a composition would have to un-type it.
    #[test]
    fn the_composed_reading_is_the_buffer_with_the_composition_in_it() {
        let mut field = TextField::holding("git");
        assert_eq!(
            field.composed(),
            "git",
            "with nothing composing, it is the text"
        );

        field.set_preedit("ni");
        assert_eq!(
            field.composed(),
            "gitni",
            "a composition is part of the reading"
        );

        field.step(TextMove::Home, false);
        assert_eq!(
            field.composed(),
            "nigit",
            "and it stands where the caret is, which is where it is drawn"
        );

        assert_eq!(field.text(), "git", "the buffer never saw it");
        field.set_preedit("");
        assert_eq!(
            field.composed(),
            "git",
            "so cancelling restores the reading"
        );
    }

    /// PIN — **`Ctrl+Backspace` deletes to the same edge `Ctrl+←` walks to.**
    ///
    /// MUTATIONS:
    /// (1) delete to the previous whitespace instead — the second case keeps
    ///     `(` and this goes red;
    /// (2) ignore the selection and always eat a word — the last case goes red,
    ///     and a selected line loses a word beyond it.
    #[test]
    fn ctrl_backspace_takes_the_word_the_word_walk_would_have_crossed() {
        let mut field = TextField::holding("fix the thing");
        assert!(field.delete_word_back());
        assert_eq!(field.text(), "fix the ");

        let mut punctuated = TextField::holding("fix(git");
        assert!(punctuated.delete_word_back());
        assert_eq!(punctuated.text(), "fix(", "punctuation is its own run");
        assert!(punctuated.delete_word_back());
        assert_eq!(punctuated.text(), "fix");

        let mut empty = TextField::default();
        assert!(!empty.delete_word_back(), "nothing behind, nothing deleted");

        let mut selected = TextField::holding("fix the thing");
        selected.select_all();
        assert!(selected.delete_word_back());
        assert_eq!(selected.text(), "", "a selection is what a delete takes");
    }

    /// PIN — **a clipboard reaches a one-line field as one line of printable
    /// text** (user ruling 2026-09-05).
    ///
    /// MUTATIONS:
    /// (1) join the lines with a space instead of cutting — the second
    ///     assertion goes red;
    /// (2) keep the control characters — the third goes red, and a query holds
    ///     glyphs nothing on the glass explains.
    #[test]
    fn a_pasted_clipboard_is_cut_to_its_first_line_and_stripped() {
        assert_eq!(one_line("settings"), "settings");
        assert_eq!(
            one_line("first\r\nsecond\r\nthird"),
            "first",
            "the rows after the first are not this field's to show"
        );
        assert_eq!(
            one_line("a\tb\u{0}c\u{1b}d"),
            "abcd",
            "and a control character is not a character anybody searched for"
        );
        assert_eq!(one_line(""), "");
        assert_eq!(one_line("\nsecond"), "", "the first line is the first line");
        assert_eq!(
            one_line("\u{4f60}\u{597d}\nthere"),
            "\u{4f60}\u{597d}",
            "the cut is by line and not by byte"
        );
    }

    /// The seams of `ab中cd` as a font would draw them: ten pixels a letter,
    /// twenty for the ideograph — `(byte offset, pixels from the line's start)`.
    const SEAMS: [(usize, f32); 6] = [
        (0, 0.0),
        (1, 10.0),
        (2, 20.0),
        (5, 40.0),
        (6, 50.0),
        (7, 60.0),
    ];

    /// How far the seam at a byte offset stands from the left edge of a window
    /// drawn from `from` on, read off [`SEAMS`].
    fn seam_x(from: usize) -> impl Fn(usize) -> f32 {
        let x = |at: usize| {
            SEAMS
                .iter()
                .find(|(offset, _)| *offset == at)
                .map(|(_, x)| *x)
                .expect("asked only at a seam")
        };
        move |at| x(at) - x(from)
    }

    /// RED (0.4.9 plan row 179) — **a press lands on the nearest seam, and a
    /// press exactly on a character's middle on the seam in front of it**,
    /// ideographs included: the left half of `中` puts the caret before it, the
    /// right half after it.
    ///
    /// MUTATION: take a tie to the far seam (`<=` for `<`) — the middle of `a`
    /// and the middle of `中` go red.
    #[test]
    fn a_press_lands_on_the_nearest_seam_and_a_middle_on_the_one_in_front() {
        let text = "ab\u{4e2d}cd";
        let at = |x: f32| caret_at_x(text, 0, x, seam_x(0));
        assert_eq!(at(4.0), 0, "the left half of `a`");
        assert_eq!(at(6.0), 1, "the right half of `a`");
        assert_eq!(at(5.0), 0, "the middle of `a` belongs to the seam in front");
        assert_eq!(at(29.0), 2, "the left half of the ideograph");
        assert_eq!(at(31.0), 5, "the right half of the ideograph");
        assert_eq!(
            at(30.0),
            2,
            "the ideograph's middle belongs to the seam in front"
        );
        assert_eq!(at(-8.0), 0, "left of the text is its start");
        assert_eq!(at(400.0), text.len(), "past the text is its end");
    }

    /// RED (row 179) — **a line drawn from `from` on is measured from there**:
    /// a box scrolled along its draft has its first visible seam at its left
    /// edge, and nothing in front of `from` is a seam a press can reach.
    #[test]
    fn a_press_in_a_scrolled_line_counts_from_the_first_seam_drawn() {
        let text = "ab\u{4e2d}cd";
        let at = |x: f32| caret_at_x(text, 2, x, seam_x(2));
        assert_eq!(at(-30.0), 2, "left of the window is the window's start");
        assert_eq!(at(1.0), 2);
        assert_eq!(at(21.0), 5, "past the ideograph's middle");
        assert_eq!(at(31.0), 6, "just right of the seam after `c`");
        assert_eq!(at(36.0), 7, "past `d`'s middle is the end");
    }

    /// RED (row 179) — **a seam is a grapheme boundary**: `e` with a combining
    /// acute is one cluster of three bytes, and no press lands between the
    /// letter and its accent, however close to the letter's edge it is.
    #[test]
    fn a_press_never_lands_inside_a_cluster() {
        let text = "e\u{301}x";
        let seams = |at: usize| match at {
            0 => 0.0,
            3 => 10.0,
            4 => 20.0,
            _ => panic!("byte {at} is no seam"),
        };
        assert_eq!(caret_at_x(text, 0, 9.0, seams), 3);
        assert_eq!(caret_at_x(text, 0, 1.0, seams), 0);
    }

    /// RED (row 179) — **a placed caret drops the selection, and an extended
    /// one carries its far end**, and either lands on a character boundary.
    #[test]
    fn placing_the_caret_collapses_or_extends_the_selection() {
        let mut field = TextField::holding_selected("ab\u{4e2d}cd", 7);
        field.place(1, false);
        assert_eq!((field.caret(), field.selection()), (1, 1..1));
        field.place(5, true);
        assert_eq!((field.caret(), field.selection()), (5, 1..5));
        field.place(0, true);
        assert_eq!((field.caret(), field.selection()), (0, 0..1));
        field.place(3, false);
        assert_eq!(
            field.caret(),
            2,
            "inside the ideograph is the seam in front of it"
        );
        field.place(99, false);
        assert_eq!(field.caret(), 7, "past the end is the end");
    }

    /// `abcdef`, ten pixels a letter, its run's left edge at pixel 100 and pushed left by
    /// `scroll_px`: a box that shows from the letter at `scroll_px / 10`.
    fn ten_a_letter(scroll_px: f32) -> DrawnRun {
        DrawnRun {
            left: 100.0,
            scroll_px,
            shown: "abcdef".to_owned(),
            advances: bt_render::ChromeTextAdvances::from_stops(
                (0..=6_u8).map(|at| (usize::from(at), 10.0 * f32::from(at))),
            ),
        }
    }

    /// RED (0.4.9 plan row 180) — **a press counts from the first letter drawn**: in a box pushed
    /// left by two letters, the box's edge is the seam before `c`, a press inside the box finds the
    /// seam under it, and a press left of the box (in its padding) is a press on its edge — never a
    /// letter scrolled out of sight (row 179 R6).
    ///
    /// MUTATION (`plant-180-a-press-finds-the-seam-under-it-in-a-scrolled-run.py`): drop the
    /// press's clamp to the run's left edge — a press in the padding lands on a hidden letter.
    #[test]
    fn a_press_finds_the_seam_under_it_in_a_scrolled_run() {
        let run = ten_a_letter(20.0);
        assert_eq!(
            run.press_at(100.0),
            2,
            "the box's edge is the first seam drawn"
        );
        assert_eq!(
            run.press_at(114.0),
            3,
            "and a press inside it the seam under it"
        );
        assert_eq!(
            run.press_at(60.0),
            2,
            "a press left of the box is a press on its edge"
        );
        assert_eq!(run.press_at(400.0), 6, "and one past the text its end");
    }

    /// RED (row 179's review F5, decided in row 180) — **a drag carried past the left edge of a
    /// scrolled box reaches the letters scrolled out of it**, as one carried past the right edge
    /// reaches the tail: the drag is not clamped to the box the way the press is.
    ///
    /// MUTATION (`plant-180-f5-drag-clamped.py`): clamp `drag_to` as `press_at` is — the drag
    /// stops at the seam before `c`.
    #[test]
    fn a_drag_past_the_left_edge_of_a_scrolled_box_reaches_the_hidden_head() {
        let run = ten_a_letter(20.0);
        assert_eq!(
            run.drag_to(90.0),
            1,
            "one letter left of the box is the seam before `b`"
        );
        assert_eq!(run.drag_to(-500.0), 0, "and far past it the line's start");
    }

    /// RED (row 180, ruling 1) — **a selection is washed between its two seams on the glass**,
    /// cut to the run's box, and a bare caret or a selection scrolled wholly out of the box draws
    /// no wash.
    #[test]
    fn a_selection_is_washed_between_its_seams_and_cut_to_the_box() {
        let run = ten_a_letter(20.0);
        assert_eq!(run.selection_span(3..5, 200.0), Some([110.0, 130.0]));
        assert_eq!(
            run.selection_span(0..4, 200.0),
            Some([100.0, 120.0]),
            "the part scrolled out of the box is not washed"
        );
        assert_eq!(
            run.selection_span(1..6, 125.0),
            Some([100.0, 125.0]),
            "nor the part past the box's right edge"
        );
        assert_eq!(run.selection_span(4..4, 200.0), None, "a bare caret");
        assert_eq!(
            run.selection_span(0..2, 200.0),
            None,
            "a selection out of the box"
        );
    }
}
