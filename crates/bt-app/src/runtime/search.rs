//! `search` — moved out of `main.rs`'s `impl Runtime` blocks by
//! `scripts/dev/bt-app-move-topic.py`. Bodies unchanged.

use crate::input::Keystroke;
use crate::runtime::panes::frame_row_of_anchor;
use crate::window_seam::prelude::*;
use crate::{
    LeafSearchRescan, PointerTarget, Runtime, SearchRefresh, SearchScanCache, ShellSession,
    hang_watch, input, marks, search, seats, tooltip,
};
use anyhow::Result;
use bt_layout::SeatId;
use std::sync::Arc;
use std::time::Instant;
use winit::dpi::PhysicalPosition;
use winit::event::Ime;
use winit::keyboard::{Key, NamedKey};

impl<B: Backend> Runtime<'_, B> {
    /// Note which rail the pointer is on, open or fold the bucket under it, and
    /// aim every rail's clocks at where the hand has left them. Returns whether
    /// the rail owns this pointer — a press there is a jump and not a selection.
    ///
    /// **One hot rail at a time** (mock 8478-8483): the mock-up's `pointermove` is
    /// delegated on `#termhost` and resets every *other* rail before it touches
    /// the one under the pointer, so two panes can never both be lit. Here that is
    /// the cooling loop below, and it is also the whole of `pointerleave` — a
    /// `None` position cools everything, which is what [`Self::pointer_left`]
    /// calls it with.
    /// Which of the capsule's controls the pointer is on, and whether it is on the capsule at all.
    ///
    /// The `bool` is what the routing below it reads: a pointer standing on the capsule is not
    /// standing on the rail, on a hyperlink or on a cell, and the pane must not be told about it
    /// (R5 — the two surfaces share the pane's top-right corner and a short pane puts the rail's
    /// own block under the capsule's box).
    pub(in crate::runtime) fn drive_search_hover(
        &mut self,
        position: Option<PhysicalPosition<f64>>,
    ) -> Result<bool> {
        let hover = position.and_then(|at| self.search_at(at));
        if self.window.search_hover != hover {
            self.window.search_hover = hover;
            if self.refresh_overlay() {
                self.present_chrome_change()?;
            }
        }
        Ok(hover.is_some())
    }

    /// The tip anchors the capsule's own controls register (B66's `title=` texts).
    ///
    /// The field and the capsule's padding register nothing: a box you are typing into does not
    /// need a sentence about what it is, and the placeholder already says `Find`. The six that do
    /// are marks and two-letter labels — `Aa`, `ab`, `.*`, a chevron each way and a cross — which
    /// is exactly the case a tip exists for: an idiom is a guess until something says what it does.
    pub(in crate::runtime) fn search_tip_anchors(&self, anchors: &mut tooltip::TooltipAnchors) {
        let Some(capsule) = self.window.search_layout else {
            return;
        };
        for element in [
            search::SearchElement::Toggle(search::SearchFlag::Case),
            search::SearchElement::Toggle(search::SearchFlag::Word),
            search::SearchElement::Toggle(search::SearchFlag::Regex),
            search::SearchElement::Previous,
            search::SearchElement::Next,
            search::SearchElement::Close,
        ] {
            let rect = match element {
                search::SearchElement::Toggle(flag) => capsule.toggle(flag),
                search::SearchElement::Previous => capsule.previous,
                search::SearchElement::Next => capsule.next,
                _ => capsule.close,
            };
            anchors.push(
                tooltip::TooltipAnchorId::SearchControl(element),
                rect,
                search::tip_text(element),
            );
        }
    }

    /// Where the capsule stands this frame, or `None` when there is nothing to stand on.
    ///
    /// Re-laid every frame rather than cached, and the reason is the counter: `1/17` and `10/17`
    /// are different widths, so the capsule's own width is a function of what it is saying. It is
    /// four `max`es and one row of additions — cheaper than deciding whether it is stale.
    pub(in crate::runtime) fn search_capsule(&mut self) -> Option<search::Capsule> {
        let seat = self.window.search.seat()?;
        let scale = self.window.renderer.scale_factor() as f32;
        let (rect, head) = seats::search_capsule_host(&self.seats, &self.seat_layout, seat, scale)?;
        let counter = self.window.search.counter();
        let width = self.window.renderer.measure_chrome_text(
            &mut self.app.gpu,
            &counter,
            search::COUNTER_FONT_LOGICAL_PX * scale,
        ) + 2.0 * search::COUNTER_PADDING_X_LOGICAL_PX * scale;
        Some(search::lay_out(rect, head, scale, width))
    }

    /// Which toggles the capsule's current host can honour (§7.7 ②).
    ///
    /// A terminal answers all three — the regex engine behind it is this
    /// product's own. A page answers the case fold and no more:
    /// `ICoreWebView2FindOptions` carries a term, a case fold and a
    /// highlight-all, and neither a word boundary nor a pattern appears
    /// anywhere in that interface.
    fn search_flags_offered(&self) -> search::SearchFlags {
        let on_a_page = self
            .window
            .search
            .seat()
            .is_some_and(|seat| self.seat_holds_a_page(seat));
        search::SearchFlags {
            case_sensitive: true,
            whole_word: !on_a_page,
            regex: !on_a_page,
        }
    }

    /// `Ctrl+F` / `Ctrl+Shift+F`, and the `Find…` a menu row will send here.
    ///
    /// *"Reopening refocuses the capsule and keeps the last query: search is a staying state, not a
    /// popup"* (B80). So this is one verb for both cases — a fresh capsule and a re-focus — and the
    /// difference between them is entirely inside [`search::SearchState::open`].
    pub(in crate::runtime) fn open_search(&mut self, seat: SeatId) -> Result<()> {
        if !self.seat_can_search(seat) {
            return Ok(());
        }
        // Opening on a second pane closes the first, which is what "one search, one pane" means at
        // the point it is enforced: the old pane's highlights have to go before the new pane's
        // arrive, or a window with two panes would end up wearing two sets.
        if let Some(previous) = self
            .window
            .search
            .seat()
            .filter(|previous| *previous != seat)
        {
            self.clear_search_highlights(previous);
        }
        self.window.search.open(seat);
        // **One field holds the keys at a time** (Codex's part-2 review, P2-8): a question's field
        // lets the keyboard go as the capsule takes it, so keys, the IME and a paste all find the
        // capsule — the line typed in the question stays.
        if let Some(hold) = self.window.question_field.as_mut() {
            hold.holds_keyboard = false;
        }
        // Which kind of host is under it, so the counter knows whether an empty
        // tally means "none" or "nobody has been asked".
        self.window
            .search
            .set_counts_its_own(self.seat_holds_a_page(seat));
        // **The capsule takes the keyboard back from a page** (§7.7 ②), and it
        // has to for the address field's reason one door over: a page keeps
        // every key this window's table does not claim, and §7.8 ④ measured that
        // **a bare printable key never enters `AcceleratorKeyPressed` at all**.
        // A field raised over a page that still holds the keys is a field you
        // can open, switch and close, and never type in.
        //
        // Only over a page. A terminal never had the Win32 focus to begin with,
        // and calling `SetFocus` on the window it is already in would be this
        // window taking something from itself.
        if self.seat_holds_a_page(seat) {
            let _ = self.window.window.take_keyboard_focus();
        }
        self.refresh_search(SearchRefresh::Asked)?;
        self.after_search_change()
    }

    /// Put the capsule away. Returns whether there was one, so Esc's ladder can tell whether this
    /// rung answered.
    ///
    /// **Nothing scrolls** (B63) and **the query stays** (B62, D-8): what is emptied is the hit
    /// set, the current match and the seat, and what survives is every character typed and every
    /// toggle switched. That is what makes `Ctrl+F` after a tab switch a continuation rather than a
    /// fresh start.
    pub(in crate::runtime) fn close_search(&mut self) -> Result<bool> {
        let Some(seat) = self.window.search.seat() else {
            return Ok(false);
        };
        self.clear_search_highlights(seat);
        // A page keeps its own highlights, so putting the capsule away has to
        // tell the engine as well — otherwise the marks stay on a document
        // nobody is searching any more.
        if let Some(web) = self.web_on_mut(seat)
            && let Err(error) = web.find_stop()
        {
            crate::diagnostics::stderr_line(format!("BT_WEB {error}"));
        }
        self.window.search.close();
        self.window.search_layout = None;
        self.window.search_hover = None;
        self.window.search_scan = None;
        self.after_search_change()?;
        Ok(true)
    }

    /// Take the highlights off one pane and repaint it.
    pub(in crate::runtime) fn clear_search_highlights(&mut self, seat: SeatId) {
        if let Some(leaf) = self.sessions.get_mut(&seat) {
            leaf.view.projection.set_search_highlights(None);
        }
    }

    /// One frame's worth of everything a **reader-caused** change to the search owes the window:
    /// the searched pane is repainted, and the chrome is rebuilt around the new count.
    ///
    /// **Only ever called for a change the reader made, or a walk's slice on its own turn**
    /// ([`Self::advance_search_scan`], which has no frame in hand and whose hits nothing else would
    /// draw). The rebuilds that *output* causes go through [`Self::refresh_search`]'s quiet path
    /// instead, and the difference is not a preference: that path runs at the top of
    /// [`Self::publish_frame_inner`], with a frame already being composed, so asking for another one
    /// from inside it would be the publish re-entering itself once per line the shell prints.
    pub(crate) fn after_search_change(&mut self) -> Result<()> {
        if let Some(seat) = self.window.search.seat() {
            self.repaint_pane_change(seat)?;
        } else {
            self.publish_interaction_frame()?;
        }
        // **The chrome as well as the overlay, since §7.1.6i.** Which seat the
        // capsule stands on is a *chrome* fact now: a lone pane's corner ghost
        // shares the capsule's corner and its lane and stands down whole while
        // one is up, so the pass that draws it has to be re-run on both edges of
        // the capsule's life. Before this the chrome was untouched here, and a
        // ghost would have sat under an open capsule until some unrelated event
        // happened to rebuild the layer.
        //
        // Both rebuilds run, and then one present: `||` would skip the overlay
        // on every frame the chrome happened to move.
        let chrome_changed = self.refresh_chrome();
        let overlay_changed = self.refresh_overlay();
        if chrome_changed || overlay_changed {
            self.present_chrome_change()?;
        }
        Ok(())
    }

    /// The same, for a rebuild that arrived under a frame already being built.
    ///
    /// The pane needs nothing: the highlights were installed on its projection a moment ago and the
    /// frame about to be projected will carry them. The *chrome* does need rebuilding, because the
    /// counter is part of it and a line freezing can change `3/17` to `3/18` — but it is rebuilt
    /// without asking for a present, since the present is already on its way.
    fn after_quiet_search_change(&mut self) {
        let _ = self.refresh_overlay();
    }

    /// Re-scan, if anything the answer depends on has moved.
    ///
    /// `road` says who is asking ([`SearchRefresh`]). [`SearchRefresh::Asked`] is the reader —
    /// typed, flipped a toggle, opened the capsule — and suspends the "nothing changed, leave it
    /// alone" shortcut. Its other half is B58's rule about *which* match becomes current: a rebuild
    /// the reader caused starts from where the eye is, while one that output caused keeps the match
    /// the eye is on — and a slice of a walk in progress re-decides it until the reader walks
    /// ([`search::SearchState::keeps_current`]).
    ///
    /// **No debounce anywhere.** A keystroke's result is on the next frame; the things that make
    /// that affordable are [`SearchScanCache`]'s split by plane and, since ticket 51, the bound on
    /// how much history one keystroke reads — the volatile planes and the newest slice land on that
    /// frame, and the rest on the turns after it. Not a timer.
    pub(in crate::runtime) fn refresh_search(&mut self, road: SearchRefresh) -> Result<()> {
        let Some(seat) = self.window.search.seat() else {
            self.window.search_scan = None;
            return Ok(());
        };
        // **The page's own branch, and it stops here** (§7.7 ②). Everything
        // below this line reads a transcript: frozen lines, a live grid, a scan
        // cache keyed on a source generation. A document inside an engine has
        // none of those, and the engine counts its own matches — so what this
        // host owes is the term and the one flag the engine can honour, and the
        // count arrives later as `WebOutcome::FindMatches`.
        if self.seat_holds_a_page(seat) {
            // **Typing does not search a page** (§7.7 ②, ruled 2026-08-22 on the
            // machine). A terminal's capsule searches on every keystroke because
            // the search is this window's own regex over its own transcript and
            // touches nothing; `ICoreWebView2Find::Start` **moves the keyboard
            // into the page**, and there is no option that says otherwise — so a
            // live find over a page is a field that takes one character and then
            // types into the document. What runs the find is the ask: `Enter`,
            // the two walk buttons, `F3`. See `WebSeat::find_or_step`.
            //
            // What a keystroke *does* do is take the last answer down: a tally
            // is about a term, and the term has just changed.
            let query = self.window.search.query().to_owned();
            // **Only when the term has actually moved.** This runs on the quiet
            // path too — once per published frame — and a tally forgotten every
            // frame is a counter that can never be filled in (found on the
            // machine, 2026-08-22: the matches lit up and the count stayed
            // blank). What the seat was asked is the one place that knows.
            let asked = self
                .web_on(seat)
                .map(|web| web.found().to_owned())
                .unwrap_or_default();
            if asked != query {
                self.window.search.forget_engine_matches();
            }
            if query.is_empty()
                && let Some(web) = self.web_on_mut(seat)
                && let Err(error) = web.find_stop()
            {
                crate::diagnostics::stderr_line(format!("BT_WEB {error}"));
            }
            self.window.search_scan = None;
            return self.settle_search_change(road);
        }
        // A pane that has gone — closed, torn into another tab, turned into a preview — ends the
        // search silently (B64/B77). There is nothing to search and nothing to draw on.
        if !self.sessions.contains_key(&seat) {
            self.close_search()?;
            return Ok(());
        }
        // A program that took the alternate screen while the capsule was up takes the capsule with
        // it (D-5, R3). The query survives, exactly as a tab switch leaves it.
        if !self.seat_can_search(seat) {
            self.close_search()?;
            return Ok(());
        }
        let compiled = match search::engine(self.window.search.flags(), self.window.search.query())
        {
            Ok(compiled) => Some(compiled),
            // An empty query is the state the capsule opens in, not a fault: no hits, no count, no
            // red. A pattern the engine refused is the red one, and its own message is the tip.
            Err(bt_transcript::search::SearchError::Empty) => None,
            Err(bt_transcript::search::SearchError::Pattern(message)) => {
                let changed =
                    !self.window.search.hits().is_empty() || self.window.search.error().is_none();
                self.window
                    .search
                    .install(Vec::new(), Some(message), false, None);
                self.window.search_scan = None;
                if changed {
                    self.install_search_highlights(seat);
                    self.settle_search_change(road)?;
                }
                return Ok(());
            }
        };
        let Some(compiled) = compiled else {
            let changed =
                !self.window.search.hits().is_empty() || self.window.search.error().is_some();
            self.window.search.install(Vec::new(), None, false, None);
            self.window.search_scan = None;
            if changed {
                self.install_search_highlights(seat);
                self.settle_search_change(road)?;
            }
            return Ok(());
        };

        let revision = self.window.search_revision;
        let crate::TerminalPane {
            session: leaf,
            view,
            ..
        } = self.sessions.get(&seat).expect("the seat was just checked");
        // **The pattern over the transcript, under its own name** (T-STATION-SPLIT) — see
        // [`hang_watch::Station::SearchScan`]. Bracketed around the scan itself and not around
        // this function, which leaves through eight doors; there is no early return between
        // these two lines.
        let leaving_scan = hang_watch::enter(hang_watch::Station::SearchScan);
        let rescan = rescan_leaf_for_search(
            &compiled,
            leaf,
            seat,
            revision,
            self.window.search_scan.as_ref(),
            road,
            self.app.trace_perf,
        );
        hang_watch::at(leaving_scan);
        // **What the scan cost, and how much of it was new** — one line per refresh the capsule is
        // open on a terminal. `lines_scanned` is the number this split exists to hold down: at
        // most one slice on the frame a question changes and on each turn of its walk, and the
        // lines the shell has frozen since on every other one. A recording where it tracks
        // `frozen_lines` while a shell prints is the incremental step having been lost; one where
        // it passes `SEARCH_HISTORY_SLICE` on a keystroke is the bound having been lost.
        if self.app.trace_perf {
            crate::diagnostics::stderr_line(format!(
                "BT_PERF_TRACE search_scan lines_scanned={} frozen_lines={} history_us={} history_hits={} history_complete={} live_rows={} volatile_hits={}",
                rescan.lines_scanned,
                rescan.cache.history.window().len,
                rescan.history_us,
                rescan.cache.history.hits().len(),
                rescan.cache.history.is_complete(),
                rescan.live_rows,
                rescan.cache.volatile_hits.len(),
            ));
        }
        if rescan.unchanged && road != SearchRefresh::Asked {
            return Ok(());
        }
        // Where the eye is: the viewport's own anchor when the pane has been scrolled, and nothing
        // when it is riding the live bottom — where "the first match at or below the top" is the
        // first match of all.
        let from = view
            .projection
            .scroll_anchor()
            .map(|anchor| anchor.source.clone());
        let keep_current = self
            .window
            .search
            .keeps_current(road == SearchRefresh::Asked, rescan.carried_complete);
        let mut hits = rescan.cache.history.hits().to_vec();
        hits.extend(rescan.cache.volatile_hits.iter().cloned());
        self.window
            .search
            .install(hits, None, keep_current, from.as_ref());
        self.window.search_scan = Some(rescan.cache);
        self.install_search_highlights(seat);
        self.settle_search_change(road)
    }

    /// **The turn's clock for a walk in progress** (ticket 51, D-38): one more slice of the history
    /// a changed question still owes, and a frame for what it found.
    ///
    /// Does nothing — and costs one `Option` read — unless the cache is a partial answer, which is
    /// every turn but the few after a keystroke in a pane with a long history. The turn's wake fold
    /// asks for an immediate turn while one is ([`Self::search_walk_deadline`]), so a walk needs no
    /// timer and no other event to finish: each turn reads one slice, and the loop is free between
    /// them for the next key. Everything else is [`Self::refresh_search`]'s: a closed capsule, a
    /// pane that has gone or taken the alternate screen, and a page all end the walk there.
    pub(in crate::runtime) fn advance_search_scan(&mut self) -> Result<()> {
        if !self
            .window
            .search_scan
            .as_ref()
            .is_some_and(SearchScanCache::walking)
        {
            return Ok(());
        }
        // **One slice is one unit of deferrable work** (0.4.6 A4): read only while the turn's
        // allowance has time left. A turn that has spent it reads nothing; the cache keeps the
        // walk's cursor, so the next turn reads the same slice this one would have.
        hang_watch::deferrable(|| self.refresh_search(SearchRefresh::Walk)).unwrap_or(Ok(()))
    }

    /// `now`, while a walk is in progress, so the loop turns again at once and the next slice is
    /// read — or, on a turn whose deferrable work yielded, the frame boundary it yielded to
    /// ([`hang_watch::deferred_until`]); nothing otherwise. See [`Self::advance_search_scan`].
    pub(in crate::runtime) fn search_walk_deadline(&self, now: Instant) -> Option<Instant> {
        self.window
            .search_scan
            .as_ref()
            .is_some_and(SearchScanCache::walking)
            .then(|| hang_watch::deferred_until(now))
    }

    /// Which of the two roads a finished rebuild takes back to the glass.
    fn settle_search_change(&mut self, road: SearchRefresh) -> Result<()> {
        match road {
            SearchRefresh::Asked | SearchRefresh::Walk => self.after_search_change(),
            SearchRefresh::Output => {
                self.after_quiet_search_change();
                Ok(())
            }
        }
    }

    /// Hand the searched pane's projection the hit set it paints from.
    pub(crate) fn install_search_highlights(&mut self, seat: SeatId) {
        let highlights = Arc::clone(self.window.search.highlights());
        if let Some(leaf) = self.sessions.get_mut(&seat) {
            leaf.view.projection.set_search_highlights(Some(highlights));
        }
    }

    /// `Enter` / `F3` / the `▲▼` buttons — walk one match, wrapping at both ends.
    pub(in crate::runtime) fn step_search(&mut self, forwards: bool) -> Result<()> {
        // On a page the walk is the engine's: it owns the highlights, the
        // scroll and which match is current, and it reports the new tally back
        // through `WebOutcome::FindMatches`.
        if let Some(seat) = self.window.search.seat()
            && self.seat_holds_a_page(seat)
        {
            let query = self.window.search.query().to_owned();
            let case_sensitive = self.window.search.flags().case_sensitive;
            if let Some(web) = self.web_on_mut(seat)
                && let Err(error) = web.find_or_step(&query, case_sensitive, forwards)
            {
                crate::diagnostics::stderr_line(format!("BT_WEB {error}"));
            }
            return Ok(());
        }
        if self.window.search.step(forwards).is_none() {
            return Ok(());
        }
        self.after_current_hit_moved()
    }

    /// **A press on a match tick of the results rail** (B40-B41, S4).
    ///
    /// Neither a step forwards nor a step back — *"this one"* — which is why
    /// `SearchState` has had `set_current` since S3 waiting for exactly this
    /// caller. Everything after the selection is the walk's own tail, shared
    /// below rather than restated, so a tick and the `▼` button leave the window
    /// in states that cannot drift apart.
    ///
    /// An index the hit set no longer holds does nothing at all. It is reachable
    /// only through a rail built against a hit set that has since been replaced —
    /// one frame's worth of staleness at most — and moving the reader to a hit
    /// they did not point at would be worse than the press appearing not to land.
    pub(in crate::runtime) fn select_search_hit(&mut self, index: usize) -> Result<()> {
        if self.window.search.set_current(index).is_none() {
            return Ok(());
        }
        self.after_current_hit_moved()
    }

    /// Scroll to the current match — **but only if it is not already on screen** (B54).
    ///
    /// *"Typing toward a visible match must not yank the viewport."* So the question asked is about
    /// the picture on the glass, not about the projection's arithmetic: the pane's last presented
    /// frame is asked which row is showing this anchor, and a row that is wholly inside the pane is
    /// a row the reader can already read.
    ///
    /// When it does scroll, the match lands **a third of the way down** rather than at the top,
    /// which is the one place this differs from the command rail's jump: a command is the start of
    /// output you read downwards, and a match is a point you read *around*.
    pub(crate) fn reveal_current_search_hit(&mut self) -> Result<()> {
        let Some(seat) = self.window.search.seat() else {
            return Ok(());
        };
        let Some(anchor) = self.window.search.current().map(|hit| hit.anchor.clone()) else {
            return Ok(());
        };
        let scale = self.window.renderer.scale_factor() as f32;
        let Some(body) = seats::pane_body_viewport(&self.seats, &self.seat_layout, seat, scale)
        else {
            return Ok(());
        };
        let pane_height = i64::from(body.height) * bt_viewport::SUBPIXELS_PER_PX;
        let visible = self
            .pane_frame(seat)
            .and_then(|frame| frame_row_of_anchor(frame, &anchor))
            .is_some_and(|row| {
                search::row_is_wholly_visible(row.top_subpixels, row.height_subpixels, pane_height)
            });
        if visible {
            return Ok(());
        }
        let Some(leaf) = self.sessions.get_mut(&seat) else {
            return Ok(());
        };
        leaf.view
            .projection
            .set_scroll_anchor(Some(bt_viewport::ScrollAnchor {
                source: anchor,
                local_offset: search::landing_offset_subpixels(pane_height),
            }));
        // A hit scrolled to is a scroll, and the bar says where it landed
        // (P2-9 slice 1).
        self.wake_terminal_thumb(seat);
        Ok(())
    }

    /// One key, with the capsule's field holding the keyboard.
    ///
    /// Returns whether the key was the field's at all — **everything is** (B69: *"search keys are
    /// the search box's; the terminal must not hear them"*), which is why every branch below
    /// returns `true` and why this rung sits beside the files column's and the preview's rather
    /// than above the shortcut table: a field holding the keyboard is not a modal, so the window's
    /// own chords still work over it, and only *typing* is claimed.
    pub(in crate::runtime) fn search_field_key(&mut self, event: &Keystroke) -> Result<bool> {
        if !self.window.search.is_focused() {
            return Ok(false);
        }
        let shift = self.window.modifiers.shift_key();
        // The application's modifier, whichever key it is printed on here
        // (M1-7): this box's own `Ctrl+A` and `Ctrl+F` are `Cmd+A` and `Cmd+F` on
        // a Mac, where `Ctrl+A` is the child's start-of-line and not a field's.
        let control = input::is_command_chord(self.window.modifiers);
        let mut edited = false;
        match &event.logical_key {
            // Enter walks the matches; `Shift+Enter` walks them backwards (B70). It is a walk and
            // not a commit because there is nothing to commit — the search is already live.
            // Repeats travel: holding Enter walks on through the matches, which
            // is what a held arrow does in every list in this window and what a
            // find bar does everywhere else. It is not a verb being repeated —
            // it is one continuous "further".
            Key::Named(NamedKey::Enter) => {
                self.step_search(!shift)?;
                return Ok(true);
            }
            // *"The box is single-line — vertical arrows are free to mean prev/next"* (B71, user
            // ask 2026-07-18). There is no line below to move to, so the key that would have been
            // wasted is given the verb the reader wants next.
            Key::Named(NamedKey::ArrowDown) => {
                self.step_search(true)?;
                return Ok(true);
            }
            Key::Named(NamedKey::ArrowUp) => {
                self.step_search(false)?;
                return Ok(true);
            }
            // `Ctrl+F` with the caret already in the box selects what is there (B73), so
            // the chord means the same thing wherever it is pressed: "put me in the search,
            // ready to replace the query".
            Key::Character(text) if control && text.eq_ignore_ascii_case("f") => {
                self.window.search.field_mut().select_all();
            }
            // **`Alt+C` / `Alt+W` / `Alt+R` — the three toggles from the keyboard**, which is what
            // VS Code's find bar binds and what a reader who never takes their hands off the keys
            // needs: the mock-up gives the toggles a click and nothing else (B74), so there is no
            // prototype rule to follow here and the reference product's is taken.
            //
            // **Not rows of `shortcuts::BINDINGS`**, and for `graph_key_of`'s stated reason: that
            // table is the chord registry the future editing panel edits, and every row in it is a
            // chord this window *claims* from the shell. These three are claimed from nothing —
            // they exist only while the capsule's field holds the keyboard, at which point there
            // is no shell listening — exactly as the graph's own six keys and the files column's
            // arrows are out of the table. Putting one of the three families in and not the others
            // would be the audit saying two things.
            Key::Character(text) if self.window.modifiers.alt_key() && !control => {
                if let Some(flag) = search::toggle_for_letter(text) {
                    self.toggle_search_flag(flag)?;
                }
                return Ok(true);
            }
            // The editing keys every one-line field shares (AUDIT-hardcode RT-2) — a
            // chord is never typed as its letter there (M1-7, X-3 §4 ③). Everything
            // else is swallowed: a key the field has no use for is still not the
            // shell's while the caret is in the field.
            key => {
                edited = input::one_line_field_key(
                    self.window.search.field_mut(),
                    key,
                    self.window.modifiers,
                ) == Some(input::FieldEdit::Typed);
            }
        }
        if edited {
            self.window.search_revision = self.window.search_revision.wrapping_add(1);
            self.refresh_search(SearchRefresh::Asked)?;
        }
        if self.refresh_overlay() {
            self.present_chrome_change()?;
        }
        Ok(true)
    }

    /// Flip one toggle and re-ask (`Aa` / `ab` / `.*`).
    fn toggle_search_flag(&mut self, flag: search::SearchFlag) -> Result<()> {
        // A toggle the host cannot honour is not switched, and the press is the
        // whole of what happens: the box is drawn in the surface's structural
        // ink rather than a verb's, so what is refused here is what the capsule
        // already said it could not do.
        if !self.search_flags_offered().is_on(flag) {
            return Ok(());
        }
        self.window.search.flags_mut().toggle(flag);
        self.window.search_revision = self.window.search_revision.wrapping_add(1);
        // *"Any press hands the caret back"* (B74) — the capsule is one control, and a toggle you
        // pressed with the mouse leaves you able to keep typing.
        self.window.search.focus();
        self.refresh_search(SearchRefresh::Asked)
    }

    /// **Which part of the capsule owns this point**, as the one router says
    /// ([`Self::pointer_target_at`], owner's ruling 2026-10-04) — so a capsule
    /// under a floating window answers nothing, and the hover and the press
    /// cannot disagree about it.
    pub(in crate::runtime) fn search_at(
        &mut self,
        position: PhysicalPosition<f64>,
    ) -> Option<search::SearchElement> {
        match self.pointer_target_at(position)? {
            PointerTarget::Search(element) => Some(element),
            _ => None,
        }
    }

    /// The capsule as it was last drawn, hit-tested at this point — for
    /// [`Self::pointer_target_at`] to place in the in-pane order.
    pub(in crate::runtime) fn search_part_at(
        &self,
        position: PhysicalPosition<f64>,
    ) -> Option<search::SearchElement> {
        let capsule = self.window.search_layout?;
        search::hit(&capsule, position.x as f32, position.y as f32)
    }

    /// A press on the capsule. Returns whether it landed there at all.
    pub(in crate::runtime) fn press_search(
        &mut self,
        position: PhysicalPosition<f64>,
    ) -> Result<bool> {
        let Some(element) = self.search_at(position) else {
            return Ok(false);
        };
        match element {
            search::SearchElement::Close => {
                self.close_search()?;
                return Ok(true);
            }
            search::SearchElement::Toggle(flag) => self.toggle_search_flag(flag)?,
            search::SearchElement::Previous => {
                self.window.search.focus();
                self.step_search(false)?;
            }
            search::SearchElement::Next => {
                self.window.search.focus();
                self.step_search(true)?;
            }
            search::SearchElement::Field => {
                self.window.search.focus();
                self.after_search_change()?;
                // **And the caret goes where the press is** (0.4.9 plan row 180): the press
                // that hands the keyboard back puts the caret at the seam under it, and a drag
                // from there selects (ruling 7: it collapses B76's select-all, as a click into
                // any text box does).
                if let Some(seat) = self.window.search.seat() {
                    let leaf = crate::LeafId { tab: self.id, seat };
                    self.press_field(crate::runtime::pointer::FieldDrag::FindBar(leaf), position)?;
                }
            }
            search::SearchElement::Body => {
                self.window.search.focus();
                self.after_search_change()?;
            }
        }
        Ok(true)
    }

    /// What the field is showing, and where its caret stands.
    ///
    /// The composition opens a space at the caret: what is drawn is the text with the pre-edit
    /// spliced in where the next character would go, and the caret stands after it. A field that
    /// painted the composition *over* the text would show both sharing cells neither can be read
    /// in — the bug the terminal's own preedit path was fixed for on 2026-08-13, and the shape the
    /// commit graph's field already answers.
    pub(in crate::runtime) fn search_field_look(&mut self) -> (String, bool, f32) {
        let field = self.window.search.field();
        let typed = field.text().to_owned();
        let before = field.before_caret().to_owned();
        let preedit = field.preedit().to_owned();
        let shown = format!(
            "{before}{preedit}{}",
            &typed[before.len().min(typed.len())..]
        );
        let scale = self.window.renderer.scale_factor() as f32;
        let font = search::FIELD_FONT_LOGICAL_PX * scale;
        let caret_x = self.window.renderer.measure_chrome_text(
            &mut self.app.gpu,
            &format!("{before}{preedit}"),
            font,
        );
        if shown.is_empty() {
            (search::field_placeholder().to_owned(), false, caret_x)
        } else {
            (shown, true, caret_x)
        }
    }

    /// The capsule's own level of the overlay stack, or nothing when it is down.
    pub(in crate::runtime) fn search_layers(&mut self) -> Vec<marks::OverlayLayer> {
        let Some(capsule) = self.search_capsule() else {
            self.window.search_layout = None;
            self.window.drawn_fields.find_bar = None;
            return Vec::new();
        };
        self.window.search_layout = Some(capsule);
        let scale = self.window.renderer.scale_factor() as f32;
        let palette = bt_render::chrome_palette();
        let counter = self.window.search.counter();
        let flags = self.window.search.flags();
        let broken = self.window.search.error().is_some();
        let focused = self.window.search.is_focused();
        let hover = self.window.search_hover;
        let (text, typed, caret_x) = self.search_field_look();
        // **The run the field is drawn as, left for a press to read** (0.4.9 plan row 180), and
        // the selection's wash read off the same table.
        let field = self.window.search.field();
        let shown = if typed {
            field.composed().into_owned()
        } else {
            String::new()
        };
        let selected = field.composed_selection();
        let [left, right] = capsule.text_run(scale);
        let advances = {
            let (gpu, renderer) = (&mut self.app.gpu, &mut self.window.renderer);
            renderer.chrome_text_advances(gpu, &shown, search::FIELD_FONT_LOGICAL_PX * scale)
        };
        let run = crate::text_field::DrawnRun {
            left,
            scroll_px: 0.0,
            shown,
            advances,
        };
        let selection = run.selection_span(selected, right);
        self.window.drawn_fields.find_bar = Some(run);
        vec![search::build(
            &capsule,
            &search::CapsuleLook {
                text: &text,
                typed,
                caret_x,
                focused,
                selection,
                broken,
                counter: &counter,
                flags,
                offered: self.search_flags_offered(),
                hover,
            },
            &palette,
            scale,
        )]
    }

    /// **The contrast floor, changed while the window is up** (DESIGN §2.6).
    ///
    /// Hot, like the scheme rows beside it and for the same reason: what this row changes is on
    /// screen while the row is being pressed, and a floor that took effect at the next launch
    /// would be a row nobody could evaluate. The renderer's own
    /// `bt_render::set_minimum_contrast` advances the theme revision on a real change, which is
    /// what discards the composed rows shaped under the old floor — so the work here is the
    /// file, the push, and one repaint.
    /// **Where a non-address goes** (§7.7 ②, 方案 §0's five extras).
    ///
    /// One write and nothing else: the engine is read at the moment the address
    /// field commits, so there is no cached copy anywhere to push it into and
    /// nothing on the glass changes until somebody types a word.
    pub(crate) fn apply_search_engine(
        &mut self,
        engine: bt_persist::SearchEngineV1,
    ) -> Result<bool> {
        let mut settings = self.app.settings_store.loaded().clone();
        settings.search_engine = engine;
        Ok(self.app.settings_store.store(settings))
    }

    /// A composition aimed at the search capsule (§7.1.5d, D-7).
    ///
    /// The pre-edit is *not* folded into the query, which is what makes Escape
    /// during a composition un-type nothing: it is drawn at the caret, it pushes
    /// the caret along, and it leaves through the commit — an ordinary insert.
    /// So the search is re-asked on the commit and never on the pre-edit: a
    /// half-composed `ni'hao` is not a query anybody asked for, and scanning a
    /// hundred thousand lines for it on the way to the two characters it becomes
    /// would be work done for a string the reader never typed.
    pub(in crate::runtime) fn search_ime(&mut self, event: &Ime) -> Result<()> {
        if !self.window.search.is_focused() {
            return Ok(());
        }
        match event {
            Ime::Preedit(text, _) => {
                self.window.search.field_mut().set_preedit(text);
                if self.refresh_overlay() {
                    self.present_chrome_change()?;
                }
                return Ok(());
            }
            Ime::Commit(text) => {
                self.window.search.field_mut().insert(text);
            }
            Ime::Enabled | Ime::Disabled => return Ok(()),
        }
        self.window.search_revision = self.window.search_revision.wrapping_add(1);
        self.refresh_search(SearchRefresh::Asked)?;
        if self.refresh_overlay() {
            self.present_chrome_change()?;
        }
        Ok(())
    }

    /// What both ways of choosing a match owe the window: the viewport reveals it
    /// if it is off screen, the projection is handed the new current ground, and
    /// the counter is rebuilt around it.
    fn after_current_hit_moved(&mut self) -> Result<()> {
        self.reveal_current_search_hit()?;
        if let Some(seat) = self.window.search.seat() {
            self.install_search_highlights(seat);
        }
        self.after_search_change()
    }
}

/// **Re-ask one terminal pane's search** — the scan half of `Runtime::refresh_search`, a free
/// function so the budget each road may spend can be pinned over a real leaf.
///
/// `cache` is carried only while it is an answer to **the same question**: the same seat and the
/// same [`crate::WindowRuntime::search_revision`]. Anything else — a new query, a flipped toggle,
/// another pane — starts a new walk, and the old cursor is never read again. The history half reads
/// at most [`SearchRefresh::walk_budget`] owed lines on top of whatever froze since the last scan.
pub(crate) fn rescan_leaf_for_search(
    compiled: &bt_transcript::search::CompiledSearch,
    leaf: &ShellSession,
    seat: SeatId,
    revision: u64,
    cache: Option<&SearchScanCache>,
    road: SearchRefresh,
    timed: bool,
) -> LeafSearchRescan {
    let transcript = leaf.terminal_model().transcript();
    // **The previous answer, and only while it is an answer to the same question.** Seat and
    // revision are what "the same question" means here; the plane having moved under it is not a
    // reason to throw it away, it is the reason it is passed in.
    let previous = cache.filter(|cache| cache.seat == seat && cache.revision == revision);
    let started = timed.then(Instant::now);
    let history = search::scan_history_slice(
        compiled,
        transcript,
        previous.map(|cache| &cache.history),
        road.walk_budget(),
    );
    let history_us = started.map_or(0, |at| at.elapsed().as_micros());
    // The two volatile planes, every time: fifty rows of grid and whatever has scrolled out but not
    // frozen. Their cost is a property of the screen, so re-scanning them unconditionally is what
    // buys "the word you are typing is findable the instant it is echoed".
    let live: Vec<search::LiveRow> = leaf
        .terminal_model()
        .live_rows()
        .iter()
        .enumerate()
        .map(|(row, captured)| search::live_row(row as u32, &captured.cells))
        .collect();
    let volatile_hits = search::scan_volatile(
        compiled,
        transcript,
        &live,
        leaf.terminal_model().grid_generation(),
    );
    // Nothing happened when the question, the lines read and the volatile hits are all the ones the
    // last scan saw. `reads_as` stands in for the history hits because it is what they are a
    // function of — and it moves with a walk's cursor, so a slice is never mistaken for nothing.
    let unchanged = previous.is_some_and(|cache| {
        cache.history.reads_as(&history.scan) && cache.volatile_hits == volatile_hits
    });
    LeafSearchRescan {
        lines_scanned: history.lines_scanned,
        history_us,
        live_rows: live.len(),
        unchanged,
        carried_complete: previous.is_some_and(|cache| cache.history.is_complete()),
        cache: SearchScanCache {
            seat,
            revision,
            history: history.scan,
            volatile_hits,
        },
    }
}
