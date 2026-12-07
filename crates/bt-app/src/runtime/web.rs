//! `web` — moved out of `main.rs`'s `impl Runtime` blocks by
//! `scripts/dev/bt-app-move-topic.py`. Bodies unchanged.

use crate::runtime::preview::{preview_image_placement, shown_address, source_opens_as_a_page};
use crate::window_seam::prelude::*;
use crate::{
    AppEvent, FOOT_REVEAL_FEEDBACK, LeafId, PageKeepsake, PreviewSurface, RenameExit, Runtime,
    TabRename, WebHeadVerb, WebPlacement, browser_profiles, hang_watch, input, marks, preview,
    restore, seats, web_thumb, web_trace, web_warmup, webhost, webnav, websheet,
};
use anyhow::{Result, anyhow};
use bt_layout::SeatId;
use std::collections::BTreeSet;
use std::path::Path;
use std::time::Instant;
use winit::dpi::PhysicalPosition;
use winit::event::{ElementState, MouseButton};

impl<B: Backend> Runtime<'_, B> {
    /// **The page on `leaf` handed the keyboard** — the engine's native handoff
    /// (`WebSeat::focus_page`) and the receipt this window keeps of it (`web_keyboard`), written
    /// only when the engine took it. `None` when no page stands on `leaf`; `Err` with why when
    /// the engine would not take the keyboard.
    pub(crate) fn hand_the_page_the_keyboard(
        &mut self,
        leaf: LeafId,
    ) -> Option<Result<(), String>> {
        let handed = self.window.web.get(&leaf)?.focus_page();
        if handed.is_ok() {
            self.window.web_keyboard = Some(leaf);
        }
        Some(handed)
    }

    /// **The web engine, asked for on an idle turn after startup** (0.4.5 ticket 54,
    /// D-64; `docs/ARCHITECTURE.md` §5.3 row 21).
    ///
    /// Called from [`Self::turn`] by the window that turns the application's clocks,
    /// under its own station. Tells the clock about this window's presented frame
    /// (the grace is counted from the first), and asks it whether this is the turn:
    /// once per process, [`web_warmup::WEB_ENGINE_WARMUP_AFTER`] after the first
    /// frame, [`web_warmup::WEB_ENGINE_WARMUP_QUIET`] after the last stir, with the
    /// restore card down and nobody having asked for the environment yet. The ask is
    /// the process's own door ([`bt_platform::warm_web_environment`]), the same
    /// creation call and options a page's `request_environment` makes; it never waits,
    /// and its failure is one `diagnostics.log` line.
    pub(crate) fn warm_web_engine(&mut self, now: Instant) {
        self.app.web_warmup.saw_frame(self.window.last_present_at);
        let restore_card_up = self.web_warmup_waits_for_the_restore_card();
        // What the door answered is already said where it matters: a failure is the
        // clock's one `diagnostics.log` line, and the ask's cost is this station's. **The ask is
        // one unit of deferrable work** (0.4.6 A4): on a turn whose allowance is spent it is not
        // made, and the clock asks again on the next.
        let _ = self.app.web_warmup.deferred_turn(
            now,
            restore_card_up,
            hang_watch::heartbeat(),
            &mut web_warmup::ThisProcess,
            crate::diagnostics::note,
        );
        // **The clock's second stage: the spare web controller** (0.4.5 ticket 60, D-64) — on its
        // own quiet turn after the environment's, for a profile whose history holds a page, while
        // no window holds one. At most once per process. **One unit of deferrable work** (A4):
        // the clock is not asked on a turn whose allowance is spent, so its turn is not used up.
        let pages_used =
            self.app.settings_store.loaded().web_pages_used == bt_persist::WebPagesUsedV1::Used;
        if self.app.web_warmup.spare_due(now, restore_card_up) {
            let _ = hang_watch::deferrable(|| {
                let due = self.app.web_warmup.spare_turn(
                    now,
                    restore_card_up,
                    pages_used,
                    self.app.web_pages_open,
                );
                if let Some(due) = due {
                    web_trace::line(|| format!("spare turn due={due:?}"));
                    if due == web_warmup::SpareDue::Make {
                        let began = Instant::now();
                        hang_watch::during(hang_watch::Station::WebSpare, || {
                            self.make_spare_web_controller();
                        });
                        web_trace::line(|| {
                            format!("spare made held_us={}", began.elapsed().as_micros())
                        });
                    }
                }
            });
        }
        // **And its clock** (SW-6): a spare still being made is drained only on a quiet turn, so
        // its controller call never lands inside a burst of typing. A run that is retiring turns
        // it from the loop's own doors instead.
        if self.app.run_retiring_until.is_none() {
            let quiet = self.app.web_warmup.is_quiet(now, restore_card_up);
            let creating = self.app.web_spare.phase() == bt_platform::SparePhase::Creating;
            let epoch = bt_platform::web_environment_epoch();
            let advance = |spare: &mut crate::web_spare::WebSpare, drain_creating: bool| {
                let _ = spare.advance(now, drain_creating, epoch, None, &mut |line| {
                    crate::diagnostics::note(line);
                });
            };
            if creating && quiet {
                // The quiet-gated turns that carry the controller call and the install burst:
                // their hold is written down, which is the whole of what the stage is for. **The
                // drain is one unit of deferrable work** (A4); on a turn whose allowance is spent
                // the clock turns without it, as on a turn that is not quiet.
                let drained = hang_watch::deferrable(|| {
                    let began = Instant::now();
                    hang_watch::during(hang_watch::Station::WebSpare, || {
                        advance(&mut self.app.web_spare, true);
                    });
                    let held = began.elapsed();
                    let phase = self.app.web_spare.phase();
                    if held.as_micros() >= 1_000 || phase != bt_platform::SparePhase::Creating {
                        web_trace::line(|| {
                            format!("spare advance held_us={} phase={phase:?}", held.as_micros())
                        });
                    }
                });
                if drained.is_none() {
                    advance(&mut self.app.web_spare, false);
                }
            } else {
                advance(&mut self.app.web_spare, quiet);
            }
        }
    }

    /// **Make the spare web controller** (ticket 60, turn B of the design note's §4): its
    /// never-shown parent and its seat — the pane's own `WebSeat::open`, under the parked policy,
    /// at this window's scale and scheme — stood on the parent's glass at 800 × 600 so the engine
    /// is sized before its blank page loads (SW-5). The controller call itself comes on a later
    /// quiet turn, when the environment's answer is read. A failure is one diagnostics line and no
    /// spare: nothing is retried.
    fn make_spare_web_controller(&mut self) {
        // The spare's parent and its tree are one owner-thread door (`doors::CompositorBirth`);
        // a refusal is this road's own `Err`: one line, and no spare.
        let parent = match bt_platform::admission::admitted::<
            bt_platform::admission::doors::CompositorBirth,
            _,
        >(bt_platform::spare_parent)
        .unwrap_or_else(|refused| Err(refused.to_string()))
        {
            Ok(Some(parent)) => parent,
            Ok(None) => return,
            Err(error) => {
                crate::diagnostics::note(&crate::web_spare::retired_line(&error));
                return;
            }
        };
        // **The spare's browser pane id, minted now** (B1b): a page that adopts the spare adopts
        // its id, as it adopts everything else the seat was born with. An id already issued is a
        // spare not made, said as every other.
        let proxy = self.app.event_proxy.clone();
        let opened = self
            .app
            .session_registry
            .mint_browser_pane(bt_platform::attention_pipe::unguessable_bits())
            .map_err(|_| "a fresh browser pane id was already issued".to_owned())
            .and_then(|pane| {
                webhost::WebSeat::open_parked(
                    bt_platform::PageVisual {
                        tab: crate::web_spare::SPARE_TAB,
                        seat: 1,
                    },
                    pane,
                    &parent,
                    self.window.renderer.scale_factor(),
                    self.web_color_scheme_in_force(),
                    Box::new(move || {
                        let _ = proxy.send_event(AppEvent::WebPageSpoke);
                    }),
                )
            });
        let (mut seat, said) = match opened {
            Ok(opened) => opened,
            Err(error) => {
                crate::diagnostics::note(&crate::web_spare::retired_line(&error));
                return;
            }
        };
        // An engine that refused where it stood has nothing to park: the seat and the window go
        // now, on a thread that is pumping, with no controller under either.
        if let Some(webhost::WebOutcome::Fault(error)) = said
            .iter()
            .find(|outcome| matches!(outcome, webhost::WebOutcome::Fault(_)))
        {
            crate::diagnostics::note(&crate::web_spare::retired_line(error));
            return;
        }
        if let Err(error) = seat.stand_parked(parent.compositor(), crate::web_spare::PARKED_BOUNDS)
        {
            crate::diagnostics::note(&crate::web_spare::retired_line(&error));
            return;
        }
        web_trace::line(|| String::from("spare made"));
        self.app
            .web_spare
            .created(seat, parent, bt_platform::web_environment_epoch());
    }

    /// **Whether the restore card is up in this window** — the one condition of the
    /// warm-up that is not a stir, because it stands for as long as the reader leaves
    /// it (ticket 54). The same two facts the card's own keyboard rung and layout ask.
    pub(crate) fn web_warmup_waits_for_the_restore_card(&self) -> bool {
        self.restore_card_is_up()
    }

    /// **The page on one seat of the tab in front, and the one door to it** —
    /// every reader of a hosted page goes through this pair.
    ///
    /// It is a pair of one-line functions on purpose: it was written when
    /// `WindowRuntime::web` was one page, because `BT_WEB_DEV` was the only way
    /// to reach one, and every caller already asked "the page on *this* seat".
    /// Slice ③ made the field a map keyed by seat, F1b′ re-keyed it by
    /// [`LeafId`], and on both days the lookup changed here and in no other
    /// place — which is what the pair was for.
    pub(in crate::runtime) fn web_on(&self, seat: SeatId) -> Option<&webhost::WebSeat> {
        self.window.web.get(&self.leaf_here(seat))
    }

    pub(in crate::runtime) fn web_on_mut(&mut self, seat: SeatId) -> Option<&mut webhost::WebSeat> {
        let leaf = self.leaf_here(seat);
        self.window.web.get_mut(&leaf)
    }

    /// **The download sheet, when a page is showing one** (§7.7 ④, W2 slice ④).
    ///
    /// Its rectangle is stored beside the layer for the search capsule's own
    /// reason: the press router is `&self` and cannot lay anything out, so the
    /// box you can press has to be the box that was drawn.
    pub(in crate::runtime) fn web_sheet_layers(&mut self) -> Vec<marks::OverlayLayer> {
        self.window.web_sheet_layouts.clear();
        // **Every page of *this tab* that is showing one** (user ruling
        // 2026-09-06). A sheet is drawn over the body of the page it came from,
        // so the walk is this tab's own preview seats: the window's map spans
        // every tab, and a page on a tab that is not on the glass has no body
        // rectangle here to stand on. Two pages side by side are two cards, each
        // in its own pane — the same sentence the pane heads, the switchers and
        // the search capsules already say once per seat.
        let standing: Vec<(SeatId, String, String, String)> = self
            .seats
            .preview_seats()
            .into_iter()
            .filter_map(|seat| {
                let fault = self.web_on(seat)?.fault()?;
                if !fault.stands_over_the_page() {
                    return None;
                }
                Some((
                    seat,
                    fault.say(),
                    fault.detail().unwrap_or_default(),
                    fault.verb_text()?.text().to_owned(),
                ))
            })
            .collect();
        let scale = self.window.renderer.scale_factor() as f32;
        let palette = bt_render::chrome_palette();
        let mut layers = Vec::new();
        for (seat, say, detail, verb) in standing {
            let Some(body) =
                seats::preview_seat_body_rect(&self.seats, &self.seat_layout, seat, scale)
            else {
                continue;
            };
            let width = self.window.renderer.measure_chrome_text(
                &mut self.app.gpu,
                &verb,
                websheet::verb_font_px(scale),
            );
            // **The sentence is wrapped before the card is laid out**, because
            // how many lines it takes is what decides how tall the card is. The
            // wrap is `restore::wrap` — the one in this window that knows a Latin
            // word may not be broken and a run of ideographs may — because a
            // second one would be a second answer about where a line ends.
            let say_font = websheet::say_font_px(scale);
            let say_width = websheet::say_width(body, scale);
            let (gpu, renderer) = (&mut self.app.gpu, &mut self.window.renderer);
            let say_lines = restore::wrap(&say, say_width, |text| {
                renderer.measure_chrome_text(gpu, text, say_font)
            });
            let layout = websheet::lay_out(body, width, say_lines.len(), !detail.is_empty(), scale);
            layers.push(websheet::build(
                &layout,
                websheet::SheetContent {
                    say: &say_lines,
                    detail: &detail,
                    verb: &verb,
                    verb_hovered: self.window.seat_pointer.hover
                        == Some(seats::ChromeTarget::PreviewFaultVerb(seat)),
                    close_hovered: self.window.seat_pointer.hover
                        == Some(seats::ChromeTarget::PreviewSheetClose(seat)),
                },
                &palette,
            ));
            self.window.web_sheet_layouts.push((seat, layout));
        }
        layers
    }

    /// [`Self::web_on`] for a surface — the pair's second half, moved across.
    pub(in crate::runtime) fn web_of(&self, surface: PreviewSurface) -> Option<&webhost::WebSeat> {
        self.window.web.get(&self.rail_page(surface)?)
    }

    /// **Open one web address on this window's own seat**, or report that the
    /// door would not have it (§7.1.5g ⑥).
    ///
    /// One door and not a second: `webnav::address_bar` is what an address typed
    /// into the head, restored from a session or read out of `pins.json` goes
    /// through, and [`Self::open_web_page`]'s own contract is that every caller
    /// has passed it first. A link printed in the terminal and a link written
    /// into a document are strings from outside exactly as those are, so they
    /// are judged by the same rule and land on the same seat — which is also
    /// what keeps two surfaces from giving two answers about one string.
    ///
    /// `false` means the door refused, and the *caller* says so: the two callers
    /// have two mouths — the terminal's hover line under the cells the address
    /// is printed in, and a notice standing on the preview surface — and neither
    /// can speak for the other's surface. What must not differ, and does not, is
    /// the judgement.
    ///
    /// `Search` is unreachable from a string that already carries a scheme —
    /// `webnav::check` only offers one where there is none — and is folded in
    /// with the refusal rather than given a verb of its own, so that an arm
    /// which can never run cannot grow a behaviour nobody meant.
    pub(in crate::runtime) fn open_web_address_here(&mut self, url: &str) -> Result<bool> {
        match webnav::address_bar(url) {
            webnav::Decision::Navigate(url) => {
                self.open_web_page(&url)?;
                Ok(true)
            }
            webnav::Decision::Refuse(_) | webnav::Decision::Search(_) => Ok(false),
        }
    }

    /// Put the page where the seat is — and punch the hole that lets it be
    /// seen — or take both away.
    ///
    /// **The two halves are one decision and are made here together.** The page
    /// is composed *under* wgpu's visual, so it is visible exactly where this
    /// surface is transparent; a frame that moved one and not the other would be
    /// a page peeping out beside its own pane, and there is no third place the
    /// two could be reconciled.
    pub(in crate::runtime) fn sync_web_page(&mut self, now: Instant) {
        // **A station inside a frame** (see [`hang_watch::Station::WebPlace`]).
        // This runs from `pane_draws`, which is inside whatever the frame's own
        // station is, so the one being left is put back below rather than the
        // rest of the frame being charged here. The empty-window arm returns
        // before it, because a window with no page makes no call worth timing.
        if self.window.web.is_empty() {
            self.window.renderer.set_web_holes(Vec::new());
            // A window with no page has no page holding its keyboard, and the
            // edge is asked here too: the last page in a window can be closed
            // while it is the one being typed into, and the keys have to come
            // back to a window that no longer has anywhere to ask.
            self.settle_the_web_keyboard();
            return;
        }
        let leaving_station = hang_watch::enter(hang_watch::Station::WebPlace);
        let scale = self.window.renderer.scale_factor() as f32;
        let motion = self.app.motion;
        let obstructed = self.a_modal_covers_the_window();
        // Every page, and its answer read off the tab that holds it — a page on a
        // tab nobody is looking at has no placement in *this* tab's layout, and
        // `preview_image_placement` says so by answering `None`, which is the
        // same `Hidden` a page under a modal gets.
        let pages: Vec<LeafId> = self.window.web.keys().copied().collect();
        let active = self.window.active_tab;
        let mut placements: Vec<WebPlacement> = Vec::with_capacity(pages.len());
        // **And the pages a modal is standing over**, gathered on the same walk
        // because the answer is made of the same five facts (§7.8 ⑩). Empty on
        // every frame no dialog is open.
        let mut keepsakes: Vec<PageKeepsake> = Vec::new();
        for leaf in pages {
            let seat = leaf.seat;
            let transform = self.window.pane_motion.transform_of(seat, now, motion);
            // **Each page measured against its own tab's tree**, not against
            // whichever tab is in front. A page on a background tab still has a
            // rectangle, and the engine still has to be told its size — see
            // `webhost::WebSeat::apply_presence`. Asking the active tab would
            // answer `None` for every page but one, which is how a restored
            // window's second page came up against zero by zero and never loaded.
            //
            // The page names its own tab since F1b′, so the tab is found by id
            // rather than by asking every tree which one holds a seat with this
            // number — a question two of them could answer yes to.
            let Some(index) = self.window.tabs.iter().position(|tab| tab.id == leaf.tab) else {
                placements.push(WebPlacement {
                    leaf,
                    presence: webhost::WebPresence::Hidden,
                    rect: None,
                    above: None,
                    // A page with no rectangle has nothing standing over it.
                    cover: Vec::new(),
                });
                continue;
            };
            // **A seat that has been asked to go is already gone**, whatever
            // rectangle its pane still has: its visual left the composition tree
            // with `host.close()`, and a hole cut for it would be the desktop
            // showing through the document that replaced it - for as long as ten
            // seconds, which is what the browser-exit wait can be.
            if self
                .window
                .web
                .get(&leaf)
                .is_some_and(webhost::WebSeat::is_closing)
            {
                placements.push(WebPlacement {
                    leaf,
                    presence: webhost::WebPresence::Hidden,
                    rect: None,
                    above: None,
                    // A page with no rectangle has nothing standing over it.
                    cover: Vec::new(),
                });
                continue;
            }
            // **A page that has been popped out is measured against its float**
            // (§7.14a). Its seat left the tree when the window opened, so the
            // layout has no rectangle for it and never will again; the float's
            // body is where it lives now. And a float floats across tab switches
            // — that is what §7.1.2 made it for — so the page inside one is not
            // hidden by the tab behind it changing.
            let floated = self.float_holding_the_page(leaf);
            // **And whether this pane is reading the page's source instead**
            // (§7.7 ⑭). Asked of the surface the page is drawn on, which is the
            // float when one is carrying it — the flip is the *view's*, and a
            // page carried into a window keeps the face it was turned to.
            let sourced = self
                .page_source_shown_on(match floated {
                    Some(id) => PreviewSurface::Float(id),
                    None => PreviewSurface::Seat(leaf),
                })
                .is_some();
            let tab = &self.window.tabs[index];
            let body = match floated {
                // **The page's own rectangle, off the corners and the grip**
                // (§7.39). A float is the page's pane, and its rounded face and
                // its resize grip are the two things a single opaque engine
                // rectangle would otherwise cover; `float_body_rect` is the body
                // raised clear of both, and it is the bounds, the hole and the
                // pointer region all at once.
                Some(id) => self.float_inset_body_rect(id, scale),
                None => {
                    preview_image_placement(&tab.seats, &tab.seat_layout, seat, scale, transform)
                        .map(|placement| {
                            [
                                placement.seat.x as f32,
                                placement.seat.y as f32,
                                (placement.seat.x + placement.seat.width) as f32,
                                (placement.seat.y + placement.seat.height) as f32,
                            ]
                        })
                }
            };
            // **A seat showing a card has no page to show** (§7.7 ④, W2 slice
            // ④). Four of the five failures replace the seat's content, and the
            // card is drawn as ordinary pane chrome — which the transparency
            // hole would erase, since it is punched over everything the seats
            // draw (§7.8 ②). So the page goes first and the hole with it, which
            // is also the honest account: a WebView that is dead, absent or
            // refused has nothing to put there. Asked of *this* seat's own
            // fault, because a card is a seat's state and not the window's.
            let carded = self
                .window
                .web
                .get(&leaf)
                .and_then(webhost::WebSeat::fault)
                .is_some_and(|fault| !fault.stands_over_the_page());
            // The size comes off the rectangle whatever is standing over it; the
            // presence is the second question, and a page on a tab nobody is
            // looking at answers it the same way a page under a modal does.
            let rect = webhost::web_presence(body, false).bounds();
            // **The four reasons that are not the modal**, asked separately
            // because the difference is what a pane draws (§7.8 ⑩): a page the
            // dialog alone took away is a page the reader was looking at a
            // moment ago and expects to still be there under the scrim, and one
            // of the other four is a page that has no business on this glass at
            // all.
            let elsewhere =
                a_page_is_off_the_glass(false, floated.is_some(), index == active, carded, sourced);
            let presence = webhost::web_presence(body, obstructed || elsewhere);
            if obstructed
                && !elsewhere
                && let webhost::WebPresence::Shown(bounds) = webhost::web_presence(body, false)
            {
                keepsakes.push(PageKeepsake {
                    leaf,
                    rect: bounds.as_rect(),
                    float: floated,
                });
            }
            // **And where in the stack the hole for it is punched** (§7.14c). A
            // float is not a surface standing *over* this page — it is the pane
            // the page is in — so the hole has to be punched above the float's
            // own face, which is drawn a whole overlay pass after the seats are.
            // A docked page keeps the older answer, `None`, which is under the
            // entire stack.
            let above = floated.and_then(|id| self.float_hole_level(id));
            // **One line per decision, and none while the answer stands still**
            // — `BT_WEB_TRACE`'s fourth station, and the one that separates the
            // ways a page comes up empty: it was never given a rectangle, it was
            // given one and hidden, it was hidden by a card, it was placed and
            // the hole was never cut, or — the fifth, and the one the 2026-08-25
            // report cost a whole ticket to see — the hole was cut in a place
            // something drew over afterwards. `above=` is that last one: the
            // level the hole stands on, `-` for the seats' own place under the
            // whole stack. Change-gated against what the seat was last asked, so
            // a still page is silent.
            if self
                .window
                .web
                .get(&leaf)
                .is_some_and(|web| web.wanted() != presence)
            {
                web_trace::line(|| {
                    format!(
                        "place tab={} seat={} floated={} body={} presence={presence:?} \
                         above={} obstructed={} carded={} front={} sourced={}",
                        leaf.tab.0,
                        seat.0,
                        floated.map_or_else(|| String::from("-"), |id| id.to_string()),
                        body.map_or_else(|| String::from("none"), |rect| format!("{rect:?}")),
                        above.map_or_else(|| String::from("-"), |level| level.to_string()),
                        u8::from(obstructed),
                        u8::from(carded),
                        u8::from(index == active),
                        u8::from(sourced),
                    )
                });
            }
            let cover = self.chrome_over(above, body);
            placements.push(WebPlacement {
                leaf,
                presence,
                rect,
                above,
                cover,
            });
        }
        // **A page holds the keyboard only while it is what typing goes into**
        // (§7.7 ④, W2 slice ④, generalised 2026-08-24). Asked once a frame
        // because most of the ways a page stops being it are silent: a scrim
        // rises, a card replaces the seat, the reader presses the pane next door,
        // a field opens on the page's own head. The engine reports the focus it
        // *takes* and nothing at all about the focus it should no longer have.
        self.settle_the_web_keyboard();
        let window = &mut *self.window;
        let mut holes = Vec::new();
        for placement in placements {
            // **The placement is what answers the hole**, so it is asked for its
            // answer rather than only for its failure: a page that could not be
            // placed has no floor, and a refusal that only reached `stderr`
            // while the hole was cut anyway is the shape of the defect this
            // whole slice is about.
            let floored = match window.web.get_mut(&placement.leaf) {
                Some(web) => {
                    match web.place(
                        &window.compositor,
                        placement.presence,
                        placement.rect,
                        &placement.cover,
                    ) {
                        Ok(floored) => floored,
                        Err(error) => {
                            crate::diagnostics::stderr_line(format!(
                                "BT_WEB place failed: {error}"
                            ));
                            false
                        }
                    }
                }
                None => false,
            };
            holes.extend(hole_for(placement.presence, floored, placement.above));
        }
        window.renderer.set_web_holes(holes);
        self.keep_what_the_modal_covers(keepsakes, now);
        hang_watch::at(leaving_station);
    }

    /// **Take the keyboard back from a page that has stopped being what typing
    /// goes into** (§7.7 W2 片④ ⑧, extended by the user report of 2026-08-24).
    ///
    /// The falling edge, and only the falling edge. Nothing here ever *gives* a
    /// page the keyboard: that is a press inside it ([`Self::press_web_page`]),
    /// which is the one door it has ever had, and a rising edge that focused the
    /// engine on its own account would be this window typing into a document
    /// nobody clicked on.
    fn settle_the_web_keyboard(&mut self) {
        let Some(held) = self.window.web_keyboard else {
            return;
        };
        if self.page_is_the_typing_target(held) {
            return;
        }
        self.window.web_keyboard = None;
        if let Err(error) = self.window.window.take_keyboard_focus() {
            crate::diagnostics::stderr_line(format!("BT_WEB focus return failed: {error}"));
        }
    }

    /// Read everything this window's pages have said, and do it.
    pub(crate) fn drive_web_page(&mut self) -> Result<()> {
        if self.window.web.is_empty() {
            return Ok(());
        }
        let window = &mut *self.window;
        let outcomes: Vec<(LeafId, Vec<webhost::WebOutcome>)> = window
            .web
            .iter_mut()
            .map(|(leaf, web)| (*leaf, web.drive(&window.compositor)))
            .collect();
        for (leaf, outcomes) in outcomes {
            self.apply_web_outcomes(leaf, outcomes)?;
        }
        // **And the pictures the worker finished.** Read on the same beat the
        // engine's own words are read on, because the shrinker wakes the loop
        // through the very same event: a card with a new frame is a page having
        // spoken, one thread further out.
        self.collect_page_pictures();
        // **Everything the head, the foot and the cards read arrives here**
        // (§7.7 ②, ③, ④, W2 slice ④): the title, the address, the two history
        // flags, the hover line, the failure. Slice ① needed no repaint because
        // no chrome read the page; every one of those is chrome now, and an
        // engine that speaks between frames would otherwise be a head that says
        // what was true a navigation ago.
        //
        // Asked of `refresh_chrome` rather than tracked per field: it already
        // answers "did anything move", which is the same question and one
        // answer.
        if self.refresh_chrome() {
            self.present_chrome_change()?;
        }
        Ok(())
    }

    /// **What one page said, paid** — addressed by the pane it was said from.
    ///
    /// A [`LeafId`] and not a seat number since F1b′, because an engine answers
    /// from whatever tab it lives on: the window's map spans them all, and a
    /// number read out of one tab names a different pane in the next.
    pub(crate) fn apply_web_outcomes(
        &mut self,
        leaf: LeafId,
        outcomes: Vec<webhost::WebOutcome>,
    ) -> Result<()> {
        for outcome in outcomes {
            match outcome {
                // The chord the page was not allowed to see. It runs on the
                // ordinary door, so that a verb pressed over a web seat and the
                // same verb pressed over a terminal are the same verb.
                webhost::WebOutcome::Run(action) => self.run_shortcut(action)?,
                // The Tab contract's far edge: inside a page `Tab` walks the
                // page's own controls, and at the end of them the keyboard comes
                // back to this window. One call, because a window with one
                // `HWND` and no Win32 controls of its own has exactly one place
                // for the keyboard to come back *to* — and once it is there the
                // next `Tab` is Folio's, which is what "handed back" has to mean
                // before there is a pane order to hand it into.
                webhost::WebOutcome::FocusLeftThePage { .. } => {
                    if let Err(error) = self.window.window.take_keyboard_focus() {
                        crate::diagnostics::stderr_line(format!(
                            "BT_WEB focus return failed: {error}"
                        ));
                    }
                }
                webhost::WebOutcome::Cursor(id) => {
                    self.window.web_cursor = Some(id);
                    self.apply_pointer_cursor();
                }
                // **A sound started or stopped, so the strip is drawn again**
                // (user ruling 2026-08-27; §7.23 ⑩). The bit itself is already
                // on the seat and the strip reads it there — what travels is the
                // change, because a mark that appeared only on the next frame
                // something else happened to repaint would be a mark that
                // sometimes arrived a minute late.
                webhost::WebOutcome::PlayingAudioChanged => {
                    self.refresh_chrome();
                    self.present_chrome_change()?;
                }
                // **A page asked for a dialog and was answered** (R1-21). The
                // moment is already on the seat and the foot reads it there;
                // what travels is the repaint, for the sound's reason exactly —
                // a page answered while nobody is moving the mouse would
                // otherwise say nothing until something else redrew the band.
                webhost::WebOutcome::DialogDismissed => {
                    self.refresh_chrome();
                    self.present_chrome_change()?;
                }
                // **The engine took the keyboard; whether it may keep it is this
                // window's answer, not its own** (§7.7 W2 片④ ⑧, user report
                // 2026-08-24). A controller focuses itself on its own account —
                // one made visible again restores the focus it had when it was
                // hidden — and this event is the only notice of it, arriving a
                // message pump after whatever caused it. Ignoring it is how a
                // page came to be holding every key while the surface this window
                // was drawing the caret in was the address field on that page's
                // own head: opened, selected, and impossible to type in, escape
                // from or click away.
                //
                // `LostFocus` is the same fact from the other side and is where
                // the receipt is torn up, because the keyboard leaving a page is
                // not always this window taking it.
                webhost::WebOutcome::PageFocus(focused) => {
                    if focused {
                        // The receipt is written first either way — it names the
                        // page that has the keys *right now* — and the one place
                        // that decides whether it may keep them decides here too.
                        self.window.web_keyboard = Some(leaf);
                        self.settle_the_web_keyboard();
                    } else if self.window.web_keyboard == Some(leaf) {
                        self.window.web_keyboard = None;
                    }
                }
                // **The page committed, so this seat now has an identity** (slice
                // ③). One row in the tab's pool, keyed by `webnav::switcher_key`
                // of the URL the engine actually loaded — which is why a redirect
                // leaves one row and not two, and why a navigation that never
                // committed leaves none at all.
                webhost::WebOutcome::Committed => {
                    // **A different page is a different picture** (§7.11). Said
                    // here because this is the one outcome that means the seat's
                    // identity moved, and a card that went on showing the last
                    // page's frame would be the only surface in the column
                    // saying something that is not true of the tab it names.
                    self.window.web_thumbs.invalidate(leaf);
                    // And a page that has arrived somewhere is not a door
                    // anybody can still take back (§7.7 ⑨). Said at the two
                    // outcomes that end a blank page's life — this one and
                    // `Gone` — as well as where the address was taken, because a
                    // switcher row and a restore can move a seat without any
                    // field being open.
                    self.forget_a_blank_page(leaf);
                    self.commit_web_page(leaf)?;
                    // **The receipt that this profile opens pages** (0.4.5 ticket 60): the one
                    // writer, handed `Used` on every commit; the store decides whether that is a
                    // write (the first, or a retry).
                    crate::web_spare::note_a_web_page_committed(&mut self.app.settings_store);
                }
                webhost::WebOutcome::Gone => {
                    self.forget_a_blank_page(leaf);
                    self.window.web.remove(&leaf);
                    self.window.web_cursor = None;
                    let live: BTreeSet<LeafId> = self.window.web.keys().copied().collect();
                    self.window.web_thumbs.retain(&live);
                    if self.window.web.is_empty() {
                        self.window.renderer.set_web_holes(Vec::new());
                    }
                }
                // **A capture came back.** The bytes go to the worker; nothing
                // is decoded on this thread, because a page-sized PNG measured
                // 18 ms to decode and resample and the whole projection budget
                // is 3.0 (gate 11).
                webhost::WebOutcome::Captured { png, source } => {
                    let url = self
                        .window
                        .web
                        .get(&leaf)
                        .and_then(webhost::WebSeat::identity)
                        .unwrap_or_default()
                        .to_owned();
                    if let Some(job) = self.window.web_thumbs.arrived(leaf, &url, png, source) {
                        self.page_shrinker().send(job);
                    }
                }
                // Still said out loud, and now also drawn where §7.7 ④ says: the
                // seat keeps the refusal as its own card and this line stays,
                // because the difference between "the policy stopped it" and "it
                // went and came back" is not otherwise visible from outside the
                // process.
                webhost::WebOutcome::Refused(uri) => {
                    crate::diagnostics::stderr_line(format!("BT_WEB refused {uri}"));
                }
                // **A pane an agent opened without an endpoint** — a named profile, a Mac's
                // Blank — **is ready when its first page has arrived** (0.5.0 T-05-BROWSER-TOOLS),
                // and its open fails — its pane closed — when that page did not: a load cancelled
                // or refused is no page to hand over.
                webhost::WebOutcome::Opened { arrived } => {
                    if let Some(web) = self.window.web.get(&leaf)
                        && web.opener().is_some()
                        && !web.asks_an_endpoint()
                    {
                        let pane = web.browser_pane();
                        let opened = if arrived {
                            bt_workbench::tool_face::BrowserOpened::Ready {
                                pane,
                                endpoint: None,
                            }
                        } else {
                            bt_workbench::tool_face::BrowserOpened::Failed {
                                detail: crate::agent_page_tools::PAGE_DID_NOT_LOAD.to_owned(),
                            }
                        };
                        // A failed open's pane is closed, as the face's answer says.
                        if self.app.answer_agent_open(pane, opened) && !arrived {
                            self.close_an_agent_browser(leaf)?;
                        }
                    }
                }
                // **The open's first navigation failed in the engine** (Codex's fifth review,
                // P1-d): the open fails with the engine's words, and its pane is closed.
                webhost::WebOutcome::OpenFailed { detail } => {
                    if let Some(web) = self.window.web.get(&leaf)
                        && web.opener().is_some()
                        && !web.asks_an_endpoint()
                    {
                        let pane = web.browser_pane();
                        let opened = bt_workbench::tool_face::BrowserOpened::Failed {
                            detail: format!(
                                "{}{detail}",
                                crate::agent_page_tools::NAVIGATION_FAILED
                            ),
                        };
                        if self.app.answer_agent_open(pane, opened) {
                            self.close_an_agent_browser(leaf)?;
                        }
                    }
                }
                // **What a browser tool waits on** (0.5.0 T-05-BROWSER-TOOLS): a script's answer,
                // a picture, an agent's own navigation ended.
                webhost::WebOutcome::PageTool { .. }
                | webhost::WebOutcome::PagePicture { .. }
                | webhost::WebOutcome::AgentNavigation { .. } => {
                    self.agent_page_heard(leaf, &outcome);
                }
                // **A window the page asked for** (F-SWEEP-048, #27): a new web pane, or the
                // refusal said where the page is — the line a refused link in a document gets.
                // **Never from an agent's pane** (ticket 20): a pane it opens beside would be on
                // Folio's own profile and take the focus. What the agent opens through its endpoint
                // is its own browser's window, not a Folio pane.
                webhost::WebOutcome::NewWindow(webhost::NewWindow::Open(_))
                    if self
                        .window
                        .web
                        .get(&leaf)
                        .is_some_and(webhost::WebSeat::opened_by_an_agent) =>
                {
                    crate::diagnostics::stderr_line(
                        "BT_WEB an agent's browser pane asked for a window; no pane is opened for it"
                            .to_owned(),
                    );
                }
                webhost::WebOutcome::NewWindow(webhost::NewWindow::Open(url)) => {
                    self.open_web_page_beside(leaf, &url)?;
                }
                webhost::WebOutcome::NewWindow(webhost::NewWindow::Refused(uri)) => {
                    crate::diagnostics::stderr_line(format!(
                        "BT_WEB refused a new window for {uri}"
                    ));
                    let surface = self.surface_of_page(leaf);
                    let refusal = crate::LinkRefusal::of_address(&uri);
                    self.say_address_refused(surface, &uri, refusal)?;
                }
                // What no card covers. The five §7.7 ④ states are drawn by the
                // seat itself; this is the residue, and it goes where `BT_DPI`
                // goes for its reason — a fact with nowhere to be drawn is still
                // a fact.
                webhost::WebOutcome::Fault(text) => {
                    crate::diagnostics::stderr_line(format!("BT_WEB {text}"));
                    self.agent_browser_faulted(leaf, text)?;
                }
                // **What became of a Blank browser, for its agent's pane** (ticket 20).
                webhost::WebOutcome::BlankBrowser(event) => {
                    self.agent_browser_heard(leaf, &event)?;
                }
                // Only a parked spare says this, and a pane's seat is never parked: its owner
                // (`web_spare`) reads it, and a window has nothing to add.
                webhost::WebOutcome::Retired(why) => {
                    crate::diagnostics::stderr_line(format!("BT_WEB {why}"))
                }
                webhost::WebOutcome::FindMatches { count, active } => {
                    self.web_find_reported(count, active)?;
                }
                // **What one page learned about its site's icon, filed for the
                // whole application** (the favicon slice, `docs/DESIGN.md` §7.13, §7.7 ②).
                //
                // Filed here and drawn nowhere: every surface that draws a page
                // already asks the store while it builds its marks, so what this
                // owes is the store and one repaint. The repaint is asked for
                // only when something actually changed — an icon re-announced
                // unchanged, which is what a reload does, must not cost a frame.
                //
                // Decoding happens inside `learn`, on this thread. It is a
                // 32-pixel PNG arriving once per site, not the 1146-pixel
                // photograph §7.11 ③ ⓑ had to move off the render thread; the
                // measurement is in §7.13.
                webhost::WebOutcome::Favicon { site, png } => {
                    let changed = match png {
                        Some(png) => self.app.favicons.borrow_mut().learn(&site, &png),
                        None => self.app.favicons.borrow_mut().forget(&site),
                    };
                    // This window is repainted by `drive_web_page`'s own tail,
                    // which already asks "did anything move" once for every
                    // fact a page can change. What that tail cannot reach is
                    // **the other windows**: the store is the application's, so
                    // a second window standing on the same server is now wearing
                    // a different icon and has no other reason to redraw.
                    self.app.favicons_changed |= changed;
                }
            }
        }
        Ok(())
    }

    /// The clock the browser-exit deadline is hung on, the seat's own mortality,
    /// and the chord list the focus keeps changing.
    pub(in crate::runtime) fn advance_web_page(&mut self, now: Instant) -> Result<()> {
        hang_watch::at(hang_watch::Station::WebPage);
        if self.window.web.is_empty() {
            return Ok(());
        }
        // **A page goes when the seat stops being a page** - either because the
        // seat has left the tree, or because something else has landed on it.
        // Asked of every tab and not of the active one: a web seat on a tab
        // nobody is looking at is still a web seat.
        // The page names its own tab since F1b′, so "is this pane still a page"
        // is asked of that one tab rather than of whichever tab happens to hold a
        // seat with the same number.
        let orphaned: BTreeSet<LeafId> = self
            .window
            .web
            .keys()
            .copied()
            .filter(|leaf| {
                // **A page that has been popped out has not lost its pane; it
                // has taken it with it** (§7.14a). Its seat is closed out of the
                // tree by design, so the tree answers "no pane" for the one case
                // where the browser must *not* be closed — and that answer was
                // the whole of why a popped-out page came up empty.
                let floated = self.float_holding_the_page(*leaf);
                let surface = match floated {
                    Some(id) => PreviewSurface::Float(id),
                    None => PreviewSurface::Seat(*leaf),
                };
                !self
                    .window
                    .tabs
                    .iter()
                    .filter(|tab| tab.id == leaf.tab)
                    .any(|tab| {
                        a_page_still_has_a_pane(
                            floated.is_some(),
                            tab.seats.preview_seats().contains(&leaf.seat),
                            tab.preview_panes.get(surface).is_some_and(|pane| {
                                a_page_was_replaced(
                                    pane.image().map(|image| image.path.as_path()),
                                    pane.source(),
                                )
                            }),
                        )
                    })
            })
            .collect();
        // **Which of them is being asked to go on *this* turn** (§7.10 ④‴), read
        // before the loop below tells any of them, because the loop is what makes
        // the answer false. See [`a_retirement_happens_on_this_turn`] for what
        // asking it every turn instead cost.
        let retiring = a_retirement_happens_on_this_turn(
            orphaned
                .iter()
                .filter_map(|leaf| self.window.web.get(leaf))
                .map(webhost::WebSeat::is_closing),
        );
        let focus = self.shortcut_focus();
        let window = &mut *self.window;
        let mut outcomes: Vec<(LeafId, Vec<webhost::WebOutcome>)> = Vec::new();
        for (leaf, web) in &mut window.web {
            let mut theirs = Vec::new();
            // The chords the page may not keep change with the focus, and the
            // focus changes without anything telling the engine so.
            web.set_claims(&self.app.shortcuts, focus);
            if orphaned.contains(leaf) {
                // **The one synchronous call into the browser on this path.**
                // Everything else in this function is arithmetic over maps and
                // a deadline comparison; `WebSeat::close` reaches
                // `ICoreWebView2Controller::Close`, which runs the page's own
                // teardown in the browser process while this thread waits. It
                // is stationed on its own so that a hold the ledger blames on
                // this turn names four lines of code rather than a hundred —
                // see [`hang_watch::Station::WebRetire`].
                let leaving = hang_watch::enter(hang_watch::Station::WebRetire);
                theirs.extend(web.close(&window.compositor));
                hang_watch::at(leaving);
            }
            theirs.extend(web.tick(now, &window.compositor));
            outcomes.push((*leaf, theirs));
        }
        // **The other half of this turn's cost, stationed apart from the
        // first** — see [`hang_watch::Station::WebOutcomes`] for the 659 ms
        // measurement that made the two worth telling apart. A controller
        // arriving is configured and navigated from here, on this thread.
        let leaving = hang_watch::enter(hang_watch::Station::WebOutcomes);
        for (leaf, theirs) in outcomes {
            self.apply_web_outcomes(leaf, theirs)?;
        }
        hang_watch::at(leaving);
        // **A retirement owes a frame** (W2 slice 5, found on the machine). The
        // hole a page is seen through is punched while a frame is being composed
        // (`sync_web_page`), and this loop runs at the tail of a turn — *after*
        // the redraw. So the frame that drew the document which replaced a page
        // still carried the page's hole, and with the window then idle there was
        // no next frame to take it out: the desktop showed through the pane
        // until something else happened to ask for one.
        //
        // `present_chrome_change` and not a bare `request_redraw`, for the
        // reason written on that function: with no frame queued a redraw finds
        // nothing to draw and skips, and this is precisely a change that belongs
        // to the chrome rather than to a shell's output.
        //
        // **On the turn the retirement happens and not on every turn after it**
        // — see `retiring` above for what the difference cost.
        if retiring {
            self.present_chrome_change()?;
        }
        Ok(())
    }

    /// **A page's request for a window of its own, opened as a new web pane** (F-SWEEP-048,
    /// issue #27) — `url` is already the address bar's answer (`webhost::new_window_verdict`).
    ///
    /// **Beside the page that asked**, on the road the pane menu's splits take: the asking pane
    /// is split in the direction a split with no direction of its own takes
    /// (`Self::settings_split_axis`), the new pane is a preview, and the page opens on it with
    /// nothing minted — so `NavigationStarting` asks the same rule again when it loads — and takes
    /// the keyboard, as a page opened by any door that chose its pane does. The asking page stays
    /// where it is: a link that opens elsewhere never replaces the page it was on, which the
    /// landing rule would do when that page is the tab's reusable preview.
    ///
    /// A page that is not a pane of the tab in front — one carried in a float — has nothing to
    /// split (the split answers `None` for a seat its tree does not hold; it no longer refuses
    /// one for size), and its new page goes where any newly opened page goes
    /// (`Self::open_web_page`), which is never into a float.
    pub(crate) fn open_web_page_beside(&mut self, opener: LeafId, url: &str) -> Result<()> {
        let arriving = if opener.tab == self.id {
            let metrics = self.seat_metrics();
            let dir = self.settings_split_axis(opener.seat);
            self.seats.split_preview(&metrics, opener.seat, dir)
        } else {
            None
        };
        let Some(arriving) = arriving else {
            return self.open_web_page(url);
        };
        self.settle_seat_set_change()?;
        self.open_web_page_on(self.leaf_here(arriving), url, webnav::Mint::Nothing)?;
        self.focus_seat(arriving)
    }

    /// **The surface a page is drawn on** — its pane, or the float carrying it — so that what is
    /// said about the page is said where it is.
    pub(in crate::runtime) fn surface_of_page(&self, leaf: LeafId) -> PreviewSurface {
        self.window
            .float
            .drawn()
            .find(|win| win.preview().and_then(|preview| preview.page) == Some(leaf))
            .map_or(PreviewSurface::Seat(leaf), |win| {
                PreviewSurface::Float(win.epoch)
            })
    }

    /// `BT_WEB_DEV=<url>` — open a preview seat and put that page on it.
    ///
    /// The whole of slice 1's entry, and deliberately the whole of it: no
    /// address field, no verb, no menu row, because those are slice 4's and
    /// putting a provisional one in front of a person is how a provisional one
    /// ships.
    pub(crate) fn open_development_web_page(&mut self) -> Result<()> {
        let Some(url) = webhost::development_target() else {
            return Ok(());
        };
        self.open_web_page(url)
    }

    /// **Go to a page in this tab** — the one door, whatever asked.
    ///
    /// `BT_WEB_DEV` at launch, a switcher row, a pin, a restored session: all of
    /// them arrive here, and every one of them passes `webnav::address_bar`
    /// first, at the call site, because **a pin is not a permission** (`plan.md`
    /// §3) and neither is a session file. What this function owns is the *seat*:
    /// the tab's existing page if it has one, and a landing preview seat if it
    /// has not.
    fn open_web_page(&mut self, url: &str) -> Result<()> {
        self.open_web_page_with(url, webnav::Mint::Nothing)
    }

    /// [`Self::open_web_page`] carrying the host's own note about this target.
    ///
    /// `Mint::Nothing` for every ordinary address, which is what makes the two
    /// spellings one function: an address was gated by `webnav::address_bar` at
    /// its call site and has nothing further to declare, while a controlled file
    /// entry carries the one `file:` URL it minted all the way to the engine.
    pub(crate) fn open_web_page_with(&mut self, url: &str, minted: webnav::Mint) -> Result<()> {
        // **The landing rule and nothing else** (user ruling 2026-09-06). A page
        // is a preview buffer (§7.9), so where a new one goes is the question
        // `preview_landing_surface` already answers for every other kind: the
        // first unlocked preview pane, or a freshly split one when this tab has
        // none. The arm that used to stand here — "whichever pane of this tab
        // already holds a page" — is what made a second page unreachable.
        let Some(PreviewSurface::Seat(leaf)) = self.preview_landing_surface() else {
            crate::diagnostics::stderr_line(format!(
                "BT_WEB no preview seat could be opened for {url}"
            ));
            return Ok(());
        };
        let seat = leaf.seat;
        self.open_web_page_on(self.leaf_here(seat), url, minted)?;
        self.focus_seat(seat)
    }

    /// **Go to a page on one named pane**, without choosing the pane and without
    /// taking the focus.
    ///
    /// [`Self::open_web_page`]'s other half, split off for the door that has both
    /// answers already: a restored session names the pane *and* the page (see
    /// [`Self::revive_web_pages`]), and a restore that moved the focus would land
    /// a window on whichever tab happened to hold a page.
    ///
    /// An engine that is already on this pane is *navigated*; one that is not is
    /// built. Both are the same sentence to the recovery machine — `desired_url`,
    /// last write wins, nothing loaded until the events are installed — which is
    /// why the two arms differ only in whether there is a machine yet.
    ///
    /// **A [`LeafId`] and not a seat number, and this line is the defect F1b′
    /// repaired.** The re-check below spans the whole window, so with a bare seat
    /// number the second tab to open a page found the first tab's engine and
    /// *navigated it*: two tabs on one `.html`, one browser, and an address bar
    /// steering somebody else's page.
    pub(crate) fn open_web_page_on(
        &mut self,
        leaf: LeafId,
        url: &str,
        minted: webnav::Mint,
    ) -> Result<()> {
        let seat = leaf.seat;
        // **This page's own tab, found once.** Every caller builds the leaf out
        // of a tab of this window, so the `None` arm is a tab that closed between
        // the naming and here — nothing to open a page on, and nothing to undo.
        let Some(index) = self.window.tabs.iter().position(|tab| tab.id == leaf.tab) else {
            return Ok(());
        };
        if self.window.web.contains_key(&leaf) {
            let window = &mut *self.window;
            let outcomes = window
                .web
                .get_mut(&leaf)
                .map(|web| web.go(url, minted, &window.compositor))
                .unwrap_or_default();
            return self.apply_web_outcomes(leaf, outcomes);
        }
        // **The spare, if one is parked** (0.4.5 ticket 60): the first eligible page takes the
        // controller made at idle instead of asking for its own. Here, in the arm where this pane
        // has no engine, and nowhere else.
        if self.adopt_spare_web_page(leaf, index, url, &minted)? {
            return Ok(());
        }
        let address = self
            .window
            .window
            .page_address(bt_platform::PageVisual {
                tab: leaf.tab.0,
                seat: seat.0,
            })
            .map_err(|error| anyhow!(error))?;
        let pane = self
            .app
            .session_registry
            .mint_browser_pane(bt_platform::attention_pipe::unguessable_bits())
            .map_err(|_| anyhow!("a fresh browser pane id was already issued"))?;
        let proxy = self.app.event_proxy.clone();
        match webhost::WebSeat::open(
            address,
            pane,
            url,
            minted,
            // **This window's scale factor, at birth** (§7.8 ⑨). Every number a
            // composition-hosted controller holds about the display it is on is
            // a number this window gave it, and the first of them has to be
            // right: a page opened on the second display lays itself out before
            // anything else happens to it.
            self.window.renderer.scale_factor(),
            // **And the colour scheme its pages prefer, at birth** (0.4.4 ticket 09), for the
            // scale's reason: the engine is told it before its first page lays out.
            self.web_color_scheme_in_force(),
            Box::new(move || {
                let _ = proxy.send_event(AppEvent::WebPageSpoke);
            }),
        ) {
            // **A seat, even when the engine refused to start** (§7.36). The
            // second value is what the engine said on the way in — nothing at
            // all on a machine that has one, and on a machine that has not, the
            // fault the seat is already wearing, on its way to `stderr` like
            // every other. See `webhost::WebSeat::open`.
            Ok((web, engine_said)) => self.seat_a_web_page(leaf, index, web, engine_said)?,
            // What is left here is the one failure that is not the engine's: no
            // `%LOCALAPPDATA%`, so there is no profile for any engine to use and
            // no seat to hang a card on.
            Err(error) => crate::diagnostics::stderr_line(format!("BT_WEB {error}")),
        }
        Ok(())
    }

    /// **Move the page on `leaf` to another browser profile** (0.5.0 T-05-BROWSER-PROFILES): the
    /// pane's own engine is built again on that profile's environment, at the page it was showing
    /// (`webhost::WebSeat::move_to_profile`). A named profile's record notes when a pane last
    /// opened on it. A profile this machine cannot name a folder for is said on `stderr`, as a
    /// page with no profile is, and the page stays where it is.
    ///
    /// **Only onto a named profile that is ready, and only from the Folio that writes
    /// `settings.json`** (Codex review of the branch, P1): a profile whose number is not yet in
    /// the file, or whose deletion has begun, is opened on by nobody; and a Folio that does not
    /// write the file opens no named profile at all, because the writer could not ask its browsers
    /// before deleting one. The folders are the application's door's
    /// (`browser_profiles::ProfileFolders`), never read off the machine here.
    pub(crate) fn move_web_page_to_profile(
        &mut self,
        leaf: LeafId,
        profile: &browser_profiles::PaneProfile,
    ) -> Result<()> {
        if let browser_profiles::PaneProfile::Named(id) = profile {
            let ready = self.app.settings_store.writes_the_file()
                && self
                    .app
                    .settings_store
                    .loaded()
                    .browser
                    .profiles
                    .iter()
                    .any(|record| {
                        record.id == *id && record.state == bt_persist::BrowserProfileStateV1::Ready
                    });
            if !ready {
                return Ok(());
            }
        }
        let Some(web_folder) = self.app.profile_folders.web_folder().map(Path::to_path_buf) else {
            return Ok(());
        };
        // Every choice is the page's latest from here: a store's write still under way for an
        // earlier one moves it nowhere (Codex's second pass on ticket 14, item 3).
        let choice = self.note_profile_choice(leaf);
        // A named profile's store is its record's (0.5.0 T-05-BROWSER-PROFILES-MACOS): read where
        // profiles are stores, and handed over whatever this machine keeps them in. A record naming
        // a deleted profile's store is never opened; one with no store yet — carried from before
        // v46 — is given one through `settings.json`, and the page moves when the file holds it
        // (`FolioApp::answer_browser_profiles`), never before.
        let keeping = self.app.profile_folders.profile_keeping();
        let store = match profile {
            browser_profiles::PaneProfile::Named(id) => {
                let browser = &self.app.settings_store.loaded().browser;
                match browser_profiles::named_store_of(browser, id) {
                    Ok(store) => store.map(str::to_owned),
                    Err(error) => {
                        crate::diagnostics::stderr_line(format!("BT_WEB {error}"));
                        return Ok(());
                    }
                }
            }
            browser_profiles::PaneProfile::Own | browser_profiles::PaneProfile::Blank => None,
        };
        // **A store opens only once the file holds it** (Codex's second pass, item 1): a profile
        // with no store is given one, and one whose store is still on its way to the file —
        // given by an earlier choice — is waited for; either way the page moves on the turn the
        // file holds it, never before.
        if let (
            browser_profiles::PaneProfile::Named(id),
            browser_profiles::ProfileKeeping::Stores { .. },
        ) = (profile, keeping)
        {
            let on_file = self
                .app
                .settings_store
                .on_disk()
                .browser
                .profiles
                .iter()
                .find(|record| record.id == *id)
                .and_then(|record| record.store.clone());
            if store.is_none() || store != on_file {
                self.give_a_profile_its_store(leaf, id, keeping, choice);
                return Ok(());
            }
        }
        let request = match browser_profiles::environment_request(
            profile,
            &web_folder,
            keeping,
            store.as_deref(),
        ) {
            Ok(request) => request,
            Err(error) => {
                crate::diagnostics::stderr_line(format!("BT_WEB {error}"));
                return Ok(());
            }
        };
        let Some(web) = self.window.web.get_mut(&leaf) else {
            return Ok(());
        };
        let outcomes = web.move_to_profile(request);
        if let browser_profiles::PaneProfile::Named(id) = profile {
            let now = browser_profiles::now_seconds();
            self.store_browser_profiles(|browser| browser_profiles::mark_used(browser, id, now));
        }
        self.apply_web_outcomes(leaf, outcomes)
    }

    /// **A page's seat enters this window** — the one bookkeeping tail, whichever road made the
    /// seat: a controller of its own, or the spare's adopted (ticket 60, SW-3).
    pub(super) fn seat_a_web_page(
        &mut self,
        leaf: LeafId,
        index: usize,
        web: webhost::WebSeat,
        engine_said: Vec<webhost::WebOutcome>,
    ) -> Result<()> {
        self.window.web.insert(leaf, web);
        // The pane stops showing whatever document it was on the moment
        // it becomes a page: one seat shows one thing, and a buffer left
        // pointed at from underneath a browser is a switcher row claiming
        // to be current while a page covers it.
        //
        // **Except the buffer that is the page itself**, which a restore
        // has already put there and which the first commit will put there
        // again: clearing it would blank the head and the foot for as long
        // as the engine takes to come up, which on a cold profile is the
        // better part of a second.
        //
        // **On this page's own tab, and named as one** (F1b′, found on
        // the machine; §7.12 ⓑ made the name carry it). What that cost,
        // measured: a window restored with a page in each of two tabs
        // cleared the first tab's buffer twice and left the second tab's
        // file buffer standing under its own engine, so
        // `advance_web_page` read that buffer as "something else landed
        // here" and closed the page it had just opened. One of the two
        // pages was gone within a frame of arriving. It was cured here
        // first, by reaching the tab through `leaf.tab` while
        // `PreviewSurface::Seat` still held a bare number; the surface
        // now carries the whole leaf, so the two lines below say it
        // rather than work around it.
        let surface = PreviewSurface::Seat(leaf);
        let showing_a_page = self.window.tabs[index]
            .preview_panes
            .get(surface)
            .is_some_and(|pane| {
                matches!(pane.content(), crate::pane_content::PaneContent::Page(_))
            });
        if !showing_a_page {
            self.leave_preview_buffer_in(index, surface);
        }
        // **And the picture with it** — unconditionally again, since
        // route B (2026-08-28; §7.44 ④).
        //
        // This carried an exception while a video was played by a page:
        // a player shell was the one navigation whose pane had to keep
        // its `PreviewImageState`, because that state was the pane's
        // whole account of the recording the browser was playing. There
        // is no such navigation any more. A recording is played by an
        // engine this window drives and drawn on its own glass, and it
        // never travels through this door at all — so every page that
        // reaches here is a page, and every page replaces what the pane
        // was showing.
        self.clear_preview_image_in(index, surface);
        self.apply_web_outcomes(leaf, engine_said)?;
        Ok(())
    }

    /// **Hand the parked spare to this pane, as one transaction** (ticket 60, SW-3), and answer
    /// whether it did. `false` is every page's ordinary road — no spare parked, one that is no
    /// longer fit (retired on the spot), or a handoff that refused where it stood (the spare
    /// retires, and the pane builds its own controller, a real request recorded as such).
    ///
    /// `Moved`: the seat is the pane's, through [`Self::seat_a_web_page`]; then the window's scale
    /// and scheme (a setter's error is a fault on a seat that is already the pane's); then the
    /// address, navigated on the first bounds this window gives it (SW-5). `Lost`: the seat is the
    /// pane's and rebuilding here; the address waits for the rebuild.
    fn adopt_spare_web_page(
        &mut self,
        leaf: LeafId,
        index: usize,
        url: &str,
        minted: &webnav::Mint,
    ) -> Result<bool> {
        if self.app.web_spare.phase() != bt_platform::SparePhase::Parked {
            return Ok(false);
        }
        let leaving = hang_watch::enter(hang_watch::Station::WebAdopt);
        let began = Instant::now();
        let page = bt_platform::PageVisual {
            tab: leaf.tab.0,
            seat: leaf.seat.0,
        };
        let address = self
            .window
            .window
            .page_address(page)
            .map_err(|error| anyhow!(error))?;
        let mut door = WindowHandoff {
            to: &self.window.compositor,
            address,
            outcomes: Vec::new(),
            answered: None,
        };
        let adoption = crate::web_spare::adopt(
            &mut self.app.web_spare,
            bt_platform::web_environment_epoch(),
            &mut door,
            Instant::now() + webhost::BROWSER_EXIT_DEADLINE,
        );
        let (said, answered) = (door.outcomes, door.answered);
        if let Some(answered) = answered {
            web_trace::line(|| {
                format!(
                    "adopt {} from=spare outcome={answered} held_us={}",
                    web_trace::seat(page),
                    began.elapsed().as_micros()
                )
            });
        }
        let adopted = match adoption {
            crate::web_spare::Adoption::BuildYourOwn => false,
            crate::web_spare::Adoption::Moved(mut web) => {
                web.becomes_a_page();
                self.seat_a_web_page(leaf, index, web, said)?;
                let scale = self.window.renderer.scale_factor();
                let scheme = self.web_color_scheme_in_force();
                let window = &mut *self.window;
                let mut outcomes = Vec::new();
                if let Some(web) = window.web.get_mut(&leaf) {
                    if let Err(error) = web.set_device_scale(scale) {
                        outcomes.push(webhost::WebOutcome::Fault(error));
                    }
                    if let Err(error) = web.set_color_scheme(scheme) {
                        outcomes.push(webhost::WebOutcome::Fault(error));
                    }
                    outcomes.extend(web.go_adopted(url, minted.clone(), &window.compositor));
                }
                self.apply_web_outcomes(leaf, outcomes)?;
                true
            }
            crate::web_spare::Adoption::Lost(mut web) => {
                web.becomes_a_page();
                self.seat_a_web_page(leaf, index, web, said)?;
                let window = &mut *self.window;
                let outcomes = window
                    .web
                    .get_mut(&leaf)
                    .map(|web| web.go(url, minted.clone(), &window.compositor))
                    .unwrap_or_default();
                self.apply_web_outcomes(leaf, outcomes)?;
                true
            }
        };
        hang_watch::at(leaving);
        if adopted {
            // The first placement is what sizes the page and releases its address, so a frame is
            // owed now rather than whenever something else happens to ask for one.
            self.present_chrome_change()?;
        }
        Ok(adopted)
    }

    /// **The colour scheme a page in this window prefers, right now** — the `Web pages` row read
    /// against the ground in force (0.4.4 ticket 09).
    ///
    /// The ground and not the theme's name, at the one threshold the whole product takes its
    /// light-or-dark decision at, so a page and the window it stands in answer the question the
    /// same way — `dwm_dark_mode_owed` asks exactly this of the same colour.
    pub(crate) fn web_color_scheme_in_force(&self) -> bt_platform::WebColorScheme {
        webhost::web_color_scheme(
            self.app.settings_store.loaded().web_color_scheme,
            !bt_render::background_is_light(bt_render::background_rgb()),
        )
    }

    /// **Tell every page in this window which colour scheme it prefers** (0.4.4 ticket 09).
    ///
    /// Asked by [`Self::adopt_new_palette`], which every window runs for every palette change and
    /// for the `Web pages` row, so no door that moves the answer can leave a page behind. A seat
    /// already holding the answer is not told again — see
    /// [`webhost::tell_all_seat_its_color_scheme`].
    pub(crate) fn tell_web_pages_their_color_scheme(&mut self) {
        let scheme = self.web_color_scheme_in_force();
        let (_, failure) =
            webhost::tell_all_seat_its_color_scheme(self.window.web.values_mut(), scheme);
        if let Some(error) = failure {
            crate::diagnostics::stderr_line(format!("BT_WEB {error}"));
        }
    }

    /// **Every page a restored tab was on, put back on the engine** (`plan.md`
    /// §5 片③ 恢复; §4's state machine does the rest).
    ///
    /// `create_tab_state` brings the *buffer* back — that is what makes the head,
    /// the foot, the switcher row and the tab's name right on the first frame —
    /// and this is what makes it a page again rather than a picture of one. The
    /// two are deliberately separate: a buffer is content and belongs to the tab,
    /// while an engine is a controller on a window's `HWND`, and only this side of
    /// the restore has a window.
    ///
    /// **A session file is not an authorisation either.** The URL goes through
    /// `webnav::address_bar` exactly as a pin does and for the pin's own reason:
    /// the document is editable, may have been written by an older build, and may
    /// name a target this policy no longer allows. What comes back is the
    /// *normalised* answer, so a restore navigates where a fresh open would.
    ///
    /// Asked by index, like [`Self::request_revived_previews`] beside it, because
    /// a restore builds every tab before it activates any of them.
    /// [`Self::revive_web_pages`] for every tab this window opened holding.
    ///
    /// A loop and not a call on the active tab, for the reason the head reads
    /// beside it are a loop: a page on a tab nobody is looking at is still a
    /// page, and a window that only revived the tab it opened on would leave the
    /// others showing a head and a foot over a hole.
    pub(crate) fn revive_all_web_pages(&mut self) -> Result<()> {
        for index in 0..self.window.tabs.len() {
            self.revive_web_pages(index)?;
        }
        Ok(())
    }

    /// Hand one address to whatever this machine opens `https` with.
    ///
    /// **Through the address door first, without exception.** Every string that
    /// reaches here came from somewhere — a download the engine started, the
    /// page's own committed URL, a constant of this build — and 「钉不是授权」
    /// is the same sentence about all of them: the check is at the point of use,
    /// not at the point of storage. `shell_execute` is what hands an arbitrary
    /// scheme to whatever the machine registered for it, and `address_bar` is
    /// what makes sure the scheme is not arbitrary.
    /// **And only from a press** (R1-16). Every caller is a gesture: a card's
    /// one button, a foot's one verb, a settings row's one press, a `Ctrl`
    /// click on a printed address. There is deliberately no caller that is an
    /// *event* — a page that starts a download reaches the reader through a
    /// card whose button is this call, rather than through this call directly,
    /// so one address leaving this window is always one press that asked for
    /// it.
    ///
    /// Answers whether the address passed the door and went to the OS hand-off
    /// lane (2026-09-22). A caller that owes the reader a refusal of its own —
    /// the door's now, the system's when the lane answers — hands [`browser_ask`]
    /// off itself, naming what the system's refusal draws
    /// ([`crate::handoff_lane::Ask::if_refused`]).
    pub(crate) fn hand_url_to_the_browser(&mut self, url: &str) -> Result<bool> {
        let Some(ask) = browser_ask(url) else {
            return Ok(false);
        };
        self.hand_off(ask)?;
        Ok(true)
    }

    /// **`Ctrl+L`, and the double click on the name cell** — the address
    /// field's two doors (§7.7 ②).
    ///
    /// One function for both, which is what "the second door onto the same
    /// room" means here: the editor, its seeding and its selection are decided
    /// once, so a URL typed after a double click and one typed after the chord
    /// cannot be seeded differently.
    pub(in crate::runtime) fn open_web_address(&mut self) -> Result<()> {
        // **The page holding the keyboard, and not the seat holding it**
        // (§7.7 ⑩ 欠账, 2026-08-25; user report: `Ctrl+L` did nothing over a
        // torn-off page). `focused_web_seat` is docked-only *by design* — it
        // exists to hang chrome off a pane head, and a floated page has no head
        // in the layout — but this chord is not asking where to hang anything.
        // It is asking which browser the letters are about, and
        // `page_with_the_keyboard` has answered that for both hosts since
        // §7.14c. The field itself was already keyed by leaf and needed no
        // change at all: what was missing was a door that could name one.
        let Some(leaf) = self.page_with_the_keyboard() else {
            return Ok(());
        };
        self.open_web_address_on(leaf)
    }

    pub(crate) fn open_web_address_on(&mut self, leaf: LeafId) -> Result<()> {
        // **Whatever field was open leaves first, and the page is asked for
        // after it has** (§7.7 ⑨). Closing an address field is one of the two
        // ways a blank page is taken back, so the page this was called about can
        // stop existing between the call and this line — and a field opened over
        // a pane that has just gone is a caret nobody can see.
        // Reading the address afterwards is also simply the more truthful of the
        // two orders: what the box is seeded with is what the pane is showing
        // now.
        self.finish_rename(RenameExit::Blur)?;
        // **Seeded with what the row is showing** (found on a real window, 2026-08-24; the
        // address asked for since T-WEB-PANE-ADDRESS): one string, `WebSeat::row_address`, read
        // by the row and by this box, so the reader never has to retype what is in front of them
        // to correct one character of it.
        let Some(url) = self
            .window
            .web
            .get(&leaf)
            .map(webhost::WebSeat::row_address)
        else {
            return Ok(());
        };
        // **Seeded in the spelling the row is showing** (user ruling
        // 2026-08-25): a local file is a path here too, and `WebSeat::go_to`
        // mints it back into a `file:` URL on the way out. A field that opened
        // on a different spelling of what is printed above the caret would be
        // asking the reader to accept a substitution they never made.
        let url = shown_address(&url);
        // **The field takes the keyboard back from the page, and it has to**
        // (found on the machine, 2026-08-22: `Ctrl+L` opened a field nothing
        // could be typed into). A page keeps every key this window's table does
        // not claim, and §7.8 ④ measured the shape of that exactly: **a bare
        // printable key never enters `AcceleratorKeyPressed` at all**. So a
        // field raised over a page that still holds the keys is a field that can
        // be opened, selected and dismissed, and never typed in.
        //
        // The same sentence the download sheet and a modal already make, said at
        // the third surface this window stands over a page with: whatever is
        // asking for keys takes them.
        let _ = self.window.window.take_keyboard_focus();
        self.window.rename = Some(TabRename::open_address(leaf, &url));
        self.window
            .rename_blink
            .reset(Instant::now(), self.app.motion);
        self.refresh_chrome();
        self.present_chrome_change()
    }

    /// `F12`, and the head's `</>` tool.
    /// **Addressed by leaf and not by seat** (§7.14c). Every other verb in
    /// [`Scope::WebPage`]'s neighbourhood hangs chrome off a pane head and so
    /// needs a seat; this one opens a window of the engine's own and needs
    /// nothing of the layout, so it answers for a page carried into a float
    /// exactly as it does for a docked one.
    pub(in crate::runtime) fn open_web_dev_tools(&mut self) -> Result<()> {
        let Some(leaf) = self.page_with_the_keyboard() else {
            return Ok(());
        };
        self.open_web_dev_tools_at(leaf)
    }

    fn open_web_dev_tools_at(&mut self, leaf: LeafId) -> Result<()> {
        if let Some(web) = self.window.web.get(&leaf)
            && let Err(error) = web.open_dev_tools()
        {
            crate::diagnostics::stderr_line(format!("BT_WEB {error}"));
        }
        Ok(())
    }

    /// One of the head's three navigation buttons, or the `</>` beside them.
    pub(in crate::runtime) fn run_web_head_verb(
        &mut self,
        surface: PreviewSurface,
        verb: WebHeadVerb,
    ) -> Result<()> {
        let Some(leaf) = self.rail_page(surface) else {
            return Ok(());
        };
        if verb == WebHeadVerb::DevTools {
            return self.open_web_dev_tools_at(leaf);
        }
        let Some(web) = self.window.web.get_mut(&leaf) else {
            return Ok(());
        };
        let outcome = match verb {
            WebHeadVerb::Back => web.walk_history(false),
            WebHeadVerb::Forward => web.walk_history(true),
            WebHeadVerb::Reload => web.reload_or_stop(),
            WebHeadVerb::DevTools => Ok(()),
        };
        if let Err(error) = outcome {
            crate::diagnostics::stderr_line(format!("BT_WEB {error}"));
        }
        self.refresh_chrome();
        self.present_chrome_change()
    }

    /// The one verb on the failure card this seat is showing (§7.7 ④).
    pub(in crate::runtime) fn run_web_fault_verb(&mut self, seat: SeatId) -> Result<()> {
        let Some(verb) = self
            .web_on(seat)
            .and_then(|web| web.fault())
            .and_then(webhost::WebFault::verb)
        else {
            return Ok(());
        };
        match verb {
            webhost::WebFaultVerb::DownloadTheRuntime => {
                self.hand_url_to_the_browser(webhost::RUNTIME_DOWNLOAD_PAGE)?;
                Ok(())
            }
            // **Not the head's reload** (user ruling 2026-08-25): the head's
            // three buttons talk to a host that exists, and this card is on
            // screen precisely because none does. It goes back to
            // `CreateCoreWebView2Environment` through the same effect a browser
            // crash takes, so the one road to a new engine stays one road.
            webhost::WebFaultVerb::RestartTheEngine => {
                let leaf = self.leaf_here(seat);
                let window = &mut *self.window;
                let outcomes = window
                    .web
                    .get_mut(&leaf)
                    .map(|web| web.restart_engine(&window.compositor))
                    .unwrap_or_default();
                self.apply_web_outcomes(leaf, outcomes)?;
                self.refresh_chrome();
                self.present_chrome_change()
            }
            webhost::WebFaultVerb::Reload => {
                let surface = self.preview_here(seat);
                self.run_web_head_verb(surface, WebHeadVerb::Reload)
            }
            // The page is still there — that is the whole reason this card is a
            // sheet — so what is handed over is the address it is standing on.
            webhost::WebFaultVerb::OpenPageInBrowser => {
                let page = self
                    .web_on(seat)
                    .map(|web| web.page().url.clone())
                    .unwrap_or_default();
                self.hand_url_to_the_browser(&page)?;
                Ok(())
            }
            // **The press a cancelled download now waits for** (R1-16). The
            // address is the one the card is showing, and this is the only way
            // it leaves the window.
            webhost::WebFaultVerb::OpenDownloadInBrowser(target) => {
                self.hand_url_to_the_browser(&target)?;
                Ok(())
            }
        }
    }

    /// A press anywhere on the download sheet. Returns whether it landed there.
    pub(in crate::runtime) fn press_web_sheet(
        &mut self,
        position: PhysicalPosition<f64>,
    ) -> Result<bool> {
        let (x, y) = (position.x as f32, position.y as f32);
        // **The card the press landed in, and no other.** With a card per page
        // the scrim is a card's own and stops at that page's body, so a press is
        // asked of each in the order they were drawn and spent by the first that
        // covers it.
        let Some((seat, layout)) = self
            .window
            .web_sheet_layouts
            .iter()
            .find(|(_, layout)| websheet::covers(layout, x, y))
            .cloned()
        else {
            return Ok(false);
        };
        match websheet::hit(&layout, seat, x, y) {
            Some(seats::ChromeTarget::PreviewSheetClose(_)) => {
                self.dismiss_web_sheet_on(seat)?;
            }
            Some(_) => self.run_web_fault_verb(seat)?,
            None => {}
        }
        Ok(true)
    }

    /// Take one page's download sheet away — the `×` on the card itself, which
    /// names the page it is standing on.
    fn dismiss_web_sheet_on(&mut self, seat: SeatId) -> Result<bool> {
        let dismissed = self
            .web_on_mut(seat)
            .is_some_and(webhost::WebSeat::dismiss_sheet);
        if dismissed {
            self.refresh_chrome();
            self.present_chrome_change()?;
        }
        Ok(dismissed)
    }

    /// Take the download sheets away. The one card with an Escape, and the
    /// reason is that there is a page under it to come back to.
    ///
    /// Asked of this tab's pages, on `web_sheet_layers`' own argument: the sheet
    /// an Escape can be about is a sheet that is on the glass, and the window's
    /// map spans tabs nobody is looking at.
    ///
    /// **Every card standing in this tab, and not one of them** (user ruling
    /// 2026-09-06). Escape has no pointer to name a card with, and there is no
    /// keyboard focus on a card either — so the key means what it means to every
    /// other layer of this window: take away what is standing in front of the
    /// thing I am looking at. Pressing it twice to clear two cards would be a
    /// hidden order nobody can see; the `×` on each card is the way to spend
    /// them one at a time, and it names its own page.
    pub(in crate::runtime) fn dismiss_web_sheet(&mut self) -> Result<bool> {
        let seats = self.seats.preview_seats();
        let mut dismissed = false;
        for seat in seats {
            dismissed |= self
                .web_on_mut(seat)
                .is_some_and(webhost::WebSeat::dismiss_sheet);
        }
        if dismissed {
            self.refresh_chrome();
            self.present_chrome_change()?;
        }
        Ok(dismissed)
    }

    pub(in crate::runtime) fn revive_web_pages(&mut self, index: usize) -> Result<()> {
        let Some(tab) = self.window.tabs.get(index) else {
            return Ok(());
        };
        let id = tab.id;
        let pages: Vec<(LeafId, String, webnav::Mint)> = tab
            .preview_panes
            .iter()
            .filter_map(|(surface, pane)| {
                let PreviewSurface::Seat(leaf) = surface else {
                    return None;
                };
                debug_assert_eq!(leaf.tab, id, "a tab's panes are filed under its own leaves");
                let (url, minted) = revived_page_of(pane.source()?)?;
                Some((leaf, url, minted))
            })
            .collect();
        for (leaf, url, minted) in pages {
            self.open_web_page_on(leaf, &url, minted)?;
        }
        Ok(())
    }

    /// **A page loaded, so the seat has an identity and the pool has a row.**
    ///
    /// The identity is `webnav::switcher_key` of what the engine actually
    /// committed — `webhost::WebSeat::identity`, which is
    /// `WebMachine::recoverable_url`, which is the *one* ledger (see
    /// [`webhost::WebOutcome::Committed`]). Three consequences fall out rather
    /// than being arranged: a redirect leaves one row because only the committed
    /// address is ever keyed; a failed navigation leaves none because the machine
    /// did not move; and re-visiting an address finds the row already there,
    /// because `PreviewPool::open` finds before it makes.
    ///
    /// The row is listed under the page's *title* once slice ④ reads one; until
    /// then it is listed under its site, which is what a Recent row and an
    /// unopened pin already print (`webnav::site_label`).
    fn commit_web_page(&mut self, leaf: LeafId) -> Result<()> {
        // **An agent's page is neither saved nor listed** (0.5.0 ticket 20, ruling 9): its pane
        // holds no buffer, so the layout writes an empty preview pane in its slot and the tab's
        // switcher has no row for it.
        let Some(url) = self
            .window
            .web
            .get(&leaf)
            .filter(|web| !web.opened_by_an_agent())
            .and_then(webhost::WebSeat::identity)
        else {
            return Ok(());
        };
        let key = webnav::switcher_key(url);
        let source = preview::PreviewSource::Web(key.clone());
        let surface = PreviewSurface::Seat(leaf);
        // **This page's own tab, which is not always the one in front.** A page
        // commits on whatever tab it lives on, so the row goes in that tab's
        // pool: a navigation that commits while another tab is up would otherwise
        // put its buffer in that other tab's pool, and the row would appear in a
        // switcher belonging to a tab that has never been to it. Measured on the
        // real window — a page opened at launch under the restore prompt,
        // committing after the prompt had put a restored tab in front of it, left
        // its row in the restored tab and none in its own.
        //
        // Named by the key rather than searched for by seat number since F1b′:
        // the page carries its own tab, so there is nothing to look up and no
        // second tab that could answer to the same number.
        let Some(index) = self
            .window
            .tabs
            .iter()
            .position(|state| state.id == leaf.tab)
        else {
            return Ok(());
        };
        let tab = &mut self.window.tabs[index];
        let shown = tab.preview_panes.showing();
        // The name it already had where it has been here before, and its site
        // where it has not. A title is slice ④'s to read.
        let name = tab.preview_pool.get(&source).map_or_else(
            || webnav::site_label(&key),
            |buffer| buffer.name().to_owned(),
        );
        let (held, _) = tab.preview_pool.open_held(source, name, &shown);
        // No caret and no scroll to file or restore: a page's view is the
        // engine's, and this window has never held one.
        tab.preview_panes.entry(surface).show_source(held);
        self.mark_session_dirty(Instant::now());
        self.refresh_preview_for_layout();
        self.refresh_chrome();
        self.present_chrome_change()
    }

    /// **Which page a point is inside**, as the pages stand on the glass this
    /// frame — and `None` for a point that is on none of them.
    ///
    /// Asked of what each seat was actually *told* (`shown_at`) rather than of
    /// the layout, which is the same rule the single-page version kept: a page
    /// hidden behind a modal is not somewhere a click can land, and the engine's
    /// own bounds are the only account of that which cannot be a frame stale.
    ///
    /// **Less whatever this window has standing on it** (§7.7 ②, ④, W2 slice
    /// ④). Two of this window's own surfaces are drawn *over* a page — the
    /// search capsule in the pane's top-right corner, and the download sheet —
    /// and both are overlay layers, which is above the transparency hole and
    /// therefore above the page (§7.8 ②). One subtraction here rather than four
    /// guards, because the press, the wheel, the hover and the cursor all ask
    /// this same question: a pointer that is over the capsule is not over the
    /// page, whatever the rectangles say. The subtraction is at this door and
    /// not at [`Self::point_is_on_the_web_page`]'s, so that the forwarders which
    /// ask *which* page also get it — a click on the capsule that is forwarded
    /// to the page underneath is the same bug read the other way round.
    ///
    /// **And the tab list is a third such surface** (user report, next23 #211).
    /// An icon rail *opens over* the panes rather than reflowing them — the
    /// stage keeps only `--railpark` clear (Q179,
    /// [`seats::RailState::terminal_inset_logical_px`]) — so the panel's whole
    /// trailing run, the `×` on every row included, stands inside the rectangle
    /// a page in the tab underneath was given. The press ladder asks the page
    /// before it asks the chrome router, so every one of those pixels was being
    /// handed to the engine: a preview-only tab's row could be hovered and lit
    /// and its `×` pressed, and the click went into the document. Nothing about
    /// the close verb was broken — `close_tab` never sees the press at all.
    ///
    /// This is [`seats::ChromeTarget::RailBody`]'s own sentence said to the one
    /// surface that is not drawn by wgpu: *a surface drawn over another surface
    /// answers for every pixel it covers*. It was already true of the files tree
    /// the rail covers; a page is the same case with a different painter.
    pub(in crate::runtime) fn web_page_at(
        &self,
        position: PhysicalPosition<f64>,
    ) -> Option<LeafId> {
        // **And a hand that is already carrying something is not a hand the page
        // can have** (user report, 0.2.2: a pane dragged over a page could not be
        // let go of).
        //
        // First of the subtractions, because it does not depend on where the
        // pointer is at all. A held gesture — in any window, the slot being the
        // application's (T-POINTER-CAPTURE cut 6) — is a press that has not
        // finished: the release that ends it is owed to whatever the press began
        // on, and every one of those endings — the drop, the divider, the
        // scrubber, the thumb, the selection — is answered *below* the ladder's
        // page arm in [`Self::mouse_input`]. So a page that answered here
        // swallowed the release and the gesture stayed latched to the hand: the
        // landing was drawn, the pane never moved, and the next pointer move went
        // on dragging something nobody was holding any more.
        //
        // It is one subtraction and not a guard at each of the four askers for
        // the reason the three below it are one: the press, the wheel, the hover
        // and the cursor all ask this same question, and a page that is not under
        // the hand must not be under any of them either — a link lighting up
        // beneath a carried pane, or the page's own I-beam standing in for the
        // closed hand, are the same answer read on a different instrument.
        if self.a_gesture_holds_the_pointer() {
            return None;
        }
        self.page_under_the_hand(position)
    }

    /// **The page whose shown bounds hold this point**, asking nothing about
    /// what stands over it — [`Self::web_page_at`] subtracts that, and the
    /// pointer router asks the layers above the page first.
    pub(in crate::runtime) fn web_page_shown_at(
        &self,
        position: PhysicalPosition<f64>,
    ) -> Option<LeafId> {
        self.window.web.iter().find_map(|(leaf, web)| {
            let bounds = web.shown_at()?;
            (position.x >= f64::from(bounds.x)
                && position.y >= f64::from(bounds.y)
                && position.x < f64::from(bounds.x + bounds.width as i32)
                && position.y < f64::from(bounds.y + bounds.height as i32))
            .then_some(*leaf)
        })
    }

    /// Whether a point is inside any page this frame.
    pub(in crate::runtime) fn point_is_on_the_web_page(
        &self,
        position: PhysicalPosition<f64>,
    ) -> bool {
        self.web_page_at(position).is_some()
    }

    /// Forward one mouse event to a page, in the window's own coordinates.
    pub(in crate::runtime) fn send_to_web_page(
        &mut self,
        leaf: LeafId,
        event: bt_platform::WebMouseEvent,
        position: PhysicalPosition<f64>,
    ) {
        let now = Instant::now();
        let Some(web) = self.window.web.get_mut(&leaf) else {
            return;
        };
        if let Err(error) = web.send_mouse(event, (position.x as i32, position.y as i32), now) {
            crate::diagnostics::stderr_line(format!("BT_WEB {error}"));
        }
    }

    /// The same, for the page a point is over — and nothing at all when it is
    /// over none.
    fn send_to_web_page_at(
        &mut self,
        event: bt_platform::WebMouseEvent,
        position: PhysicalPosition<f64>,
    ) {
        if let Some(leaf) = self.web_page_at(position) {
            self.send_to_web_page(leaf, event, position);
        }
    }

    /// The pointer, forwarded to the page — and the page told when it left.
    ///
    /// The second half is not symmetrical with the first because the engine will
    /// not take a `LEAVE` at all (`w0p-evidence.md` §1 gate 3): what tells a page
    /// the pointer has gone is a move to a point outside its rectangle, which is
    /// what the position already is on the frame the pointer crosses out.
    pub(in crate::runtime) fn drive_web_pointer(&mut self, position: PhysicalPosition<f64>) {
        if self.window.web.is_empty() {
            return;
        }
        // **A hand on a surface inside a pane is not on the page under it**
        // (T-STRIP-HOVER-THROUGH): the page hears that the hand has left, as it
        // does when the hand goes anywhere else the router says is not the page.
        let inside = self
            .web_page_at(position)
            .filter(|_| self.in_pane_surface_at(position).is_none());
        if inside.is_none() && !self.window.web_pointer_inside {
            return;
        }
        // **The page the pointer just left hears about it too**, and it hears the
        // only thing the engine will accept: a move to somewhere it is not. A
        // window with two pages has a boundary between them, and a page that was
        // never told the hand had gone keeps a hover lit under a page it is no
        // longer under.
        let leaving: Vec<LeafId> = self
            .window
            .web
            .keys()
            .copied()
            .filter(|leaf| Some(*leaf) != inside)
            .collect();
        for leaf in leaving {
            self.send_to_web_page(
                leaf,
                bt_platform::WebMouseEvent::Move,
                PhysicalPosition::new(-1.0, -1.0),
            );
        }
        self.window.web_pointer_inside = inside.is_some();
        if let Some(leaf) = inside {
            self.send_to_web_page(leaf, bt_platform::WebMouseEvent::Move, position);
        } else {
            // The page's cursor stops being the answer the moment the pointer is
            // out of its rectangle, and the answer has to be re-asked to say so.
            self.window.web_cursor = None;
        }
        self.apply_pointer_cursor();
    }

    /// A button, over the page.
    pub(in crate::runtime) fn press_web_page(
        &mut self,
        state: ElementState,
        button: MouseButton,
        position: PhysicalPosition<f64>,
    ) -> Result<()> {
        let down = state == ElementState::Pressed;
        if down {
            // **Blur, before the page takes the keyboard** (user report
            // 2026-08-24). `chrome_mouse_input`'s own guard says "a press
            // anywhere else — the page below very much included — is a blur that
            // commits", and it was telling the truth about everything it could
            // reach: this branch returns two rungs above it, so a press inside a
            // page ran no blur at all. What that left behind is the worst shape
            // a keyboard surface can be in — the field still standing on the
            // head, and every key from here on going into the engine, so the
            // field could not be typed in, escaped from, or clicked away.
            //
            // Before `web_page_at` is asked, not after: closing an address field
            // can take a blank page back with it (§7.7 ⑨), and a leaf read
            // before that is a pane this press would then be forwarded into
            // after it had gone.
            self.finish_rename(RenameExit::Blur)?;
        }
        let Some(leaf) = self.web_page_at(position) else {
            return Ok(());
        };
        if down {
            // **A press inside a page is a press inside its pane, and the pane
            // comes forward** — whichever kind of surface that pane is (§7.14c).
            //
            // A docked page's pane is a seat, and it takes the layout focus
            // exactly as any pane does when it is pressed (D40). A page carried
            // into a float has no seat at all: the float *is* its pane, and
            // `press_float`'s rule ⑤ — "a press anywhere inside a window brings
            // it to the front" — never reached it, because a float carrying a
            // page has no body of its own to press and this branch returns two
            // rungs above that function. Without the raise no float is ever the
            // focused preview surface, so `page_with_the_keyboard` has nothing
            // to answer with and the settling loop takes the keys straight back.
            // Focusing the pane *under* the window would be worse than nothing:
            // it is the layout focus moving to a pane nobody pressed.
            if self.float_holding_the_page(leaf).is_some() {
                self.raise_the_float_holding(leaf)?;
            } else {
                self.focus_pane_at(position)?;
            }
            // **A station, because this is a `return` nobody can see from
            // outside** (`BT_MOUSE_TRACE`'s own rule). Which seat the press
            // landed the focus on is the whole of whether `Ctrl+L` and `F12`
            // are claimed from the page a moment later.
            self.mouse_trace(|| {
                format!(
                    "press_web_page focus={:?} page_leaf={:?} holds={}",
                    self.seats.focus(),
                    Some(leaf),
                    self.page_holds_the_keyboard()
                )
            });
            if let Some(web) = self.window.web.get(&leaf) {
                if let Err(error) = web.focus_page() {
                    crate::diagnostics::stderr_line(format!("BT_WEB focus failed: {error}"));
                }
                // **The receipt is written where the keyboard is handed over**,
                // and this is the only place this window ever hands it over.
                // `GotFocus` says the same thing again a message pump later; it
                // is the engine's own account and arrives for focus this window
                // never gave, which is why both are read — but the press is what
                // makes the sentence true, so the press is where it is recorded.
                self.window.web_keyboard = Some(leaf);
            }
        }
        let Some(event) = web_mouse_button(button, down) else {
            return Ok(());
        };
        self.send_to_web_page(leaf, event, position);
        Ok(())
    }

    /// A wheel notch, over the page.
    ///
    /// **Not the window's scroll**: the pane a page sits in has no document of
    /// its own to move, and the two axes are the page's exactly as they are in
    /// any other browser.
    pub(in crate::runtime) fn scroll_web_page(
        &mut self,
        position: PhysicalPosition<f64>,
        x: f32,
        y: f32,
    ) {
        // **`Ctrl`+wheel zooms the page** (方案 §0's five extras).
        //
        // Nothing is being taken from anything, and since ticket 37 that is true
        // for a reason rather than by absence: over a *terminal* the same gesture
        // steps that pane's own text size (`docs/RULES.md` row 28), and over a
        // page it is the page's zoom. Each surface scales itself, and this rung
        // stands above the terminal's on the wheel's road, so a notch over a page
        // never reaches a pane. A picture still zooms on the *bare* wheel.
        //
        // The notch is not forwarded as well. A page that received both would
        // scroll while it zoomed, which is the one combination no browser does.
        //
        // **And it is `⌘`+wheel on a Mac** (§13.45 ①), asked of the same
        // function a click on a link asks: the gesture is "this notch is for
        // Folio", and the key that says so is the platform's. Control could not
        // stay there either — on that desk it is the system's own screen-zoom
        // modifier, and it is the one this window has just handed the secondary
        // click.
        if input::pointer_chord_held(self.window.modifiers_held) && y != 0.0 {
            // The page under the pointer, which is the page the notch was aimed
            // at — the same question every other wheel event on this path asks.
            if let Some(leaf) = self.web_page_at(position)
                && let Some(web) = self.window.web.get_mut(&leaf)
            {
                match web.zoom_by(y > 0.0) {
                    // **The page moved, so the foot says where to** (user ruling
                    // 2026-08-25): the seat recorded the factor the engine
                    // settled on, and this is the frame that has to show it.
                    // `Ok(None)` is a notch at the end of the ladder — nothing
                    // moved, so there is nothing to confirm, which is also what
                    // keeps a wall of `300%` off the glass under a held wheel.
                    Ok(Some(_)) => {
                        if self.refresh_chrome() {
                            // The wheel is not on a `?` path, and a failure to
                            // present a confirmation is not worth taking the
                            // gesture down over.
                            let _ = self.present_chrome_change();
                        }
                    }
                    Ok(None) => {}
                    Err(error) => crate::diagnostics::stderr_line(format!("BT_WEB {error}")),
                }
            }
            return;
        }
        // `WHEEL_DELTA`, which is what a page's own `deltaY` is derived from.
        let notch = |value: f32| (value * 120.0).round().clamp(-32768.0, 32767.0) as i16;
        if y != 0.0 {
            self.send_to_web_page_at(bt_platform::WebMouseEvent::Wheel(notch(y)), position);
        }
        if x != 0.0 {
            self.send_to_web_page_at(
                bt_platform::WebMouseEvent::HorizontalWheel(notch(x)),
                position,
            );
        }
    }

    /// **Every page in this window has its last frame kept, and a page a modal
    /// covers draws it** (§7.8 ⑩).
    ///
    /// Called at the tail of [`Self::sync_web_page`], after every page has been
    /// told whether it is on the glass, because that is the fact the whole lane
    /// stands on: a hidden WebView never answers a `CapturePreview`, so the ask
    /// has to be made while the page is still up and the answer kept against the
    /// moment it is not.
    ///
    /// The three things it does are one sentence each:
    ///
    /// * **ask** — every page on the glass is photographed on `web_thumb`'s own
    ///   two-second clock, whether or not a card is looking at it. This is the
    ///   line §7.11 ⑪ⓑ said would need a ruling ("真要抹掉它,得让模式关着的时候
    ///   也照相"), and here is the ruling: the cost is the ask (0.115 ms) and a
    ///   40 KB comparison, nothing is decoded for a page nobody is drawing, and
    ///   what it buys is that no dialog ever opens onto a blank pane.
    /// * **decode** — a page the dialog is standing over needs its frame *now*,
    ///   and the bytes are already in hand. One job per page per modal, because
    ///   `frame_job` refuses while one is out or one has landed.
    /// * **let go** — the dialog came down, the pages are back, and forty
    ///   megabytes of standing-in pixels are released.
    fn keep_what_the_modal_covers(&mut self, keepsakes: Vec<PageKeepsake>, now: Instant) {
        let demands: Vec<web_thumb::PageDemand> = self
            .window
            .web
            .iter()
            .map(|(leaf, web)| web_thumb::PageDemand {
                leaf: *leaf,
                url: web.identity().unwrap_or_default().to_owned(),
                facts: web.capture_facts(),
                card: None,
            })
            .collect();
        self.photograph_pages(demands, now);
        if keepsakes.is_empty() {
            // Asked of the keepsakes and not of `a_modal_covers_the_window`,
            // which would be a second reading of the same frame: a window with
            // no page under a dialog is holding no frames for one, whichever of
            // the two facts is the reason.
            self.window.web_thumbs.drop_frames();
        }
        for keepsake in &keepsakes {
            if let Some(job) = self.window.web_thumbs.frame_job(keepsake.leaf) {
                self.page_shrinker().send(job);
            }
        }
        self.window.page_keepsakes = keepsakes;
    }

    /// **Whether this page is what typing goes into right now** — the one
    /// question [`Runtime::web_keyboard`] is kept against.
    ///
    /// [`Self::page_holds_the_keyboard`] asked of one leaf, plus the two
    /// surfaces that stand over a page without moving the layout focus at all:
    ///
    /// * a **name editor** — the address field is drawn on this page's own head
    ///   and the seat under it never stops being focused, so nothing else in
    ///   this window would ever notice that the keys had to move;
    /// * a **modal's scrim**, and this seat's own **fault** — a card that
    ///   replaced the page, or a download sheet standing over it. Per leaf,
    ///   because a card in one pane has no business taking the keyboard from the
    ///   page in the pane beside it.
    fn page_is_the_typing_target(&self, leaf: LeafId) -> bool {
        self.window.rename.is_none()
            && !self.a_modal_covers_the_window()
            && self
                .window
                .web
                .get(&leaf)
                .is_some_and(|web| web.fault().is_none())
            // **The leaf and not the seat** (§7.14c). A page carried into a
            // float has no seat left in the tree, so a comparison that went
            // through one answered `false` for it every frame — and this is the
            // predicate the settling loop takes the keyboard back on.
            && self.page_with_the_keyboard() == Some(leaf)
    }

    /// This window's thumbnail shrinker, started the first time a page is
    /// actually photographed.
    ///
    /// Lazy because most windows never open a page and a thread that decodes
    /// nothing is still a thread; and per window for `web_thumbs`' reason — a
    /// seat id names a seat of *this* window.
    pub(crate) fn page_shrinker(&mut self) -> &web_thumb::PageShrinker {
        self.window.web_shrinker.get_or_insert_with(|| {
            let proxy = self.app.event_proxy.clone();
            web_thumb::PageShrinker::start(move || {
                // The same nudge the engine's own callbacks use: a picture that
                // finished while the window was idle would otherwise sit unread
                // until somebody moved the mouse.
                let _ = proxy.send_event(AppEvent::WebPageSpoke);
            })
        })
    }

    /// A page's magnification has been said long enough: the foot goes back to
    /// being the hover line (user ruling 2026-08-25).
    ///
    /// [`Self::advance_foot_reveal`]'s twin, and it is a twin rather than a line
    /// inside it for the same reason that one is not a line inside
    /// `advance_float`: **the slot is cleared here and not merely ignored by the
    /// reader**, because a slot that stayed full would hand
    /// [`Self::next_deadline`] a wake-up that is already in the past on every
    /// turn for the rest of the session — the `WaitUntil` pin's own definition
    /// of a loop that never sleeps.
    pub(crate) fn advance_page_foot_clocks(&mut self, now: Instant) -> Result<()> {
        let expired: Vec<LeafId> = self
            .window
            .web
            .iter()
            .filter(|(_, web)| {
                let over = |at: Instant| now.saturating_duration_since(at) >= FOOT_REVEAL_FEEDBACK;
                web.zoom_said().is_some_and(|(_, at)| over(at))
                    || web.dialog_said().is_some_and(over)
            })
            .map(|(leaf, _)| *leaf)
            .collect();
        if expired.is_empty() {
            return Ok(());
        }
        for leaf in expired {
            if let Some(web) = self.window.web.get_mut(&leaf) {
                hang_watch::during(hang_watch::Station::ClockWebZoom, || {
                    web.forget_the_zoom_it_said()
                });
                hang_watch::during(hang_watch::Station::ClockWebDialog, || {
                    web.forget_the_dialog_it_said()
                });
            }
        }
        if self.refresh_chrome() {
            self.present_chrome_change()?;
        }
        Ok(())
    }
}

/// **Where a switcher row's target actually goes**, or `None` for one this
/// window will not go to (`plan.md` §3「钉不是授权」).
///
/// The *second* of the pin's two validations, as a function so it can be shot at
/// without a window. It is `webnav::address_bar` and nothing else: the same door
/// a typed address goes through, because a row that came out of `pins.json` is a
/// string somebody may have edited by hand, may have written under an older
/// policy, or may have pinned before this one tightened.
///
/// A search cannot come out of this door either. The row's string was written by
/// this window as a URL, and one that no longer reads as one is a row that has
/// been edited into something else — so it is refused rather than searched for.
pub(crate) fn switcher_row_destination(target: &str) -> Option<String> {
    match webnav::address_bar(target) {
        webnav::Decision::Navigate(url) => Some(url),
        webnav::Decision::Search(_) | webnav::Decision::Refuse(_) => None,
    }
}

/// **Whether a switcher row may be written into `pins.json`** — the *first* of
/// the pin's two validations.
///
/// A page is kept only if this window would navigate to it now, so a target the
/// policy refuses never reaches the file at all. A file is not asked: whether a
/// path is still there is a filesystem question, and `pins.json`'s own header
/// records that this store deliberately does not ask it.
///
/// **What a stored row navigates to, and the mint it needs to get there**
/// (W2 slice 5).
///
/// [`switcher_row_destination`] is the answer for an address; this is the answer
/// for *any* stored string, and the difference is one case. A `file:` URL in a
/// switcher row, a `session.json` or a `pins.json` is a **name for a path**, and
/// it cannot be a permission for one: `webnav::address_bar` refuses `file:` from
/// every door and always will, because a string is exactly the thing that could
/// have been edited. So the string is taken back to the disk - decoded to a
/// path, canonicalised, and minted again by the same
/// `Runtime::open_preview_web_file` performs - and what authorises the load is
/// the mint that came out of that, never the row.
///
/// The consequence is worth stating: a page whose file has been moved or deleted
/// does not come back, and the row that names it does nothing when pressed.
/// That is the same answer a pin the policy no longer allows already gives
/// (section 7.9 5), for the same reason - nothing happening is more honest than
/// a dialog about a file that is not there.
pub(crate) fn page_destination(target: &str) -> Option<(String, webnav::Mint)> {
    if let Some(named) = webnav::LocalFileUrl::parse(target) {
        let (path, tail) = named.into_path_and_tail();
        let canonical = std::fs::canonicalize(path).ok()?;
        let mint = webnav::Mint::file(&canonical).ok()?;
        let url = format!("{}{tail}", mint.target()?);
        return Some((url, mint));
    }
    Some((switcher_row_destination(target)?, webnav::Mint::Nothing))
}

/// **Whether the content on a web seat has been replaced by something else**
/// (W2 slice 5).
///
/// The other half of "one seat shows one thing". `Runtime::open_web_page_on`
/// already owns the half that runs when a page lands - the document under it
/// stops being pointed at - and until slice ⑤ nothing could travel the other
/// way, because the only door into a page was `BT_WEB_DEV`. A files column that
/// opens pages makes it an everyday gesture: double-click `report.html`, then
/// double-click `notes.md`, and without this the head, the foot and the tab name
/// all say `notes.md` while a browser is still on the glass in front of the
/// document.
///
/// **`None` is not "something else".** There is a window between a page being
/// asked for and its first commit in which the pane points at nothing at all -
/// `open_web_page_on` clears the outgoing buffer on purpose - and reading that
/// as a replacement would close every page a frame after it opened.
///
/// A predicate rather than a condition written into the retirement loop,
/// because it is a claim about content that is worth being able to ask on its
/// own, and because the loop that consumes it is walking two maps at once.
pub(crate) fn a_page_was_replaced(
    picture: Option<&Path>,
    buffer: Option<&preview::PreviewSource>,
) -> bool {
    // **The exception a player needed is gone with the player** (route B slice
    // ②, 2026-08-28; §7.44 ④).
    //
    // This function used to take a third argument — the recording the engine on
    // this pane was playing — and carry a whole clause for it. Route A put a
    // browser on a video's pane while the *pane* went on pointing at the
    // recording, so the ordinary reading of "one seat shows one thing" looked at
    // that pane, saw a file that was not a URL, and closed the browser inside a
    // frame of it opening. The clause was the repair.
    //
    // A recording never reaches a browser now. So the ordinary reading is the
    // whole reading again: a pane showing a picture or a document, with a page
    // open on it, is a pane something else has landed on.
    picture.is_some() || buffer.is_some_and(|source| source.web_url().is_none())
}

/// **Whether this page still has a pane to be drawn on** — the rule
/// [`Runtime::advance_web_page`] retires a browser by (§7.14a, user report
/// 2026-08-25).
///
/// Three facts and no fourth: whether a float is carrying this page, whether the
/// seat it was opened on is still a preview seat in its tab's tree, and whether
/// whatever pane it is drawn on has had [`a_page_was_replaced`] happen to it.
///
/// **The float answers *instead of* the tree, not beside it**, and that is the
/// whole of this ticket's repair. Popping a pane out closes its seat — that is
/// `pop_out_preview`'s design and not an accident of it — so a rule that only
/// asked the tree said "this page has no pane" about the one page a reader had
/// just carried into a window of its own, and the browser was closed inside a
/// float that went on drawing its head, its foot and an empty middle.
pub(crate) fn a_page_still_has_a_pane(floated: bool, seat_stands: bool, replaced: bool) -> bool {
    (floated || seat_stands) && !replaced
}

/// **Whether this page must come off the glass this frame** — the other half of
/// [`Runtime::sync_web_page`]'s answer, and the one a float changes (§7.14a).
///
/// Three of the four reasons are unchanged: a modal is painted over the whole
/// window by wgpu and a page is *under* wgpu, so a hole through a scrim would be
/// a page read clearly through a dimmed window; a failure card replaces the
/// seat's content and the hole would erase it; and a page on a tab nobody is
/// looking at costs nothing precisely because it is hidden.
///
/// **The fourth is a float's exemption from the third.** A floating window is on
/// the glass across tab switches — that is §7.1.2's ruling and the whole of what
/// a float is for — so "which tab is in front" says nothing about a page inside
/// one. Written as its own clause rather than folded into the caller's `body`,
/// because a page hidden for the wrong reason and a page with no rectangle look
/// identical from the outside and are two different defects.
/// **The fifth is the reader having asked to see the source instead** (user
/// ruling 2026-08-26; DESIGN §7.7 ⑭). A page turned over with `</>` is drawn by
/// nobody — the pane's own document pipeline is drawing that file's markup in
/// the same rectangle — and a hole left punched over it would show a live
/// browser through the text it is the source of.
///
/// It belongs here rather than in the caller's `body` for the reason written
/// above about the third: this page **has** a rectangle and is entitled to it
/// the moment the reader turns back, so the engine keeps being told its bounds
/// and keeps its whole self. What it loses is one `SetIsVisible`, which is the
/// only difference between a page that is hidden and a page that is gone.
pub(crate) fn a_page_is_off_the_glass(
    obstructed: bool,
    floated: bool,
    in_front: bool,
    carded: bool,
    sourced: bool,
) -> bool {
    obstructed || (!floated && !in_front) || carded || sourced
}

/// **U8 — the preview seat's picture rides its own pane's tween.**
///
/// A preview pane is a pane: it FLIPs exactly as its neighbours do, its head
/// glides with the rest of the chrome, and its picture has to travel with it or
/// the two arrive a fifth of a second apart — which is the pane visibly coming
/// apart, and is on screen the first time anyone opens a preview, because
/// landing one *is* a structural edit.
///
/// The pair is [`super::panes::animated_pane_viewports`]' and not a second sampler beside it.
/// `preview_body_viewport` delegates to `pane_body_viewport`, so this is
/// literally the terminal seats' computation applied to one more seat: extent
/// from the solve, corner from the tween. That equality is what makes R2 hold
/// here for free — no frame of a flight changes the extent, so no frame of a
/// flight can re-run the scale worker.
/// **A hole is only ever cut where a floor already stands** (§7.14; user ruling
/// 2026-08-25).
///
/// # What a hole costs when it is wrong
///
/// A web pane is a hole: `bt_render::WindowRenderer::set_web_holes` writes
/// `(0, 0, 0, 0)` over the pane's rectangle so the page composed underneath can
/// be seen at all. Nothing else in the tree paints there — and this window is
/// `CreateTargetForHwnd(hwnd, topmost = true)` over a per-pixel-alpha HWND, so a
/// hole with nothing under it is not a dark rectangle, it is *the desktop*.
///
/// The two things that can be under it are the page's own visual and, since
/// §7.14, the floor beneath that. **The page arrives on the browser's clock and
/// the floor arrives on the pane's**, which is why the floor is what the hole is
/// asked about: `floored` is what `webhost::WebSeat::place` returns, and it is
/// `true` exactly when the compositor has been given this rectangle and did not
/// refuse it.
///
/// Before this rule the hole was cut off `presence` alone, so a page's **first**
/// open — where the engine does not exist yet and the floor was minted with it —
/// opened a hole over nothing. Measured on the machine (release, cold profile,
/// isolated `APPDATA`/`LOCALAPPDATA`): twelve presented frames carried the hole
/// with no engine, spanning 403 ms, and a magenta board behind the window was
/// photographed filling the entire pane body from 88.5 ms to 514.6 ms after the
/// page was asked for.
///
/// A function and not two lines at the call site because it is the whole of the
/// ruling and it is pure — the part that can be wrong without a window, and
/// therefore the part a test can hold.
///
/// # And where in the stack it is punched (§7.14c, 2026-08-25)
///
/// `above` is [`bt_render::WebHole::above`] and it is this window's second
/// answer, not the renderer's: **a page's pane is not always a seat.** A docked
/// page passes `None` and is punched under the whole overlay stack, where every
/// surface over its pane is entitled to cover it. A page carried into a float
/// passes that float's own layer, because the float is its pane — a hole under
/// the stack is a hole the float's face paints straight back over, which is the
/// report this argument exists to answer.
pub(crate) fn hole_for(
    presence: webhost::WebPresence,
    floored: bool,
    above: Option<usize>,
) -> Option<bt_render::WebHole> {
    match presence {
        webhost::WebPresence::Shown(bounds) if floored => Some(bt_render::WebHole {
            rect: bounds.as_rect(),
            above,
        }),
        _ => None,
    }
}

/// **What a restored pane's identity comes back as, when it comes back as a
/// page** — the two stored spellings of one thing (user ruling 2026-08-23).
///
/// A session file, a Recent seed and a pinned row can all name a local page two
/// ways: as the URL a page committed to (`PreviewSourceV1::Url`, written by
/// every page opened since W2 slice ⑤) and as the path a document was opened
/// from (`PreviewSourceV1::File`, which is what a `.html` dropped on a pane or
/// chosen in the switcher wrote while `.html` was still text). **Both are the
/// same file and both come back as the page**, which is this ruling in the one
/// place a restore can apply it — the pool is seeded before a window exists, so
/// `open_preview_source_on`'s fork is not on this path.
///
/// Neither spelling is trusted as a permission. The URL arm is
/// [`page_destination`] unchanged — decode, canonicalise, mint again — and the
/// path arm is those same three steps with no string to decode first, which is
/// exactly what `Runtime::open_preview_web_file` does for a double click. A file
/// that has been moved or deleted comes back as nothing at all, which is the
/// answer §7.9 ⑤ already gives for a row this window would not navigate to now.
pub(crate) fn revived_page_of(source: &preview::PreviewSource) -> Option<(String, webnav::Mint)> {
    if let Some(url) = source.web_url() {
        return page_destination(url);
    }
    let path = source_opens_as_a_page(source)?;
    let canonical = std::fs::canonicalize(path).ok()?;
    let mint = webnav::Mint::file(&canonical).ok()?;
    let url = mint.target()?.to_owned();
    Some((url, mint))
}

/// One of this window's mouse buttons, in the vocabulary `SendMouseInput`
/// speaks.
///
/// `Other` is refused rather than guessed at: WebView2 knows two X buttons and
/// a mouse with a fifth is a mouse whose fifth button this window has never had
/// a meaning for either.
fn web_mouse_button(button: MouseButton, down: bool) -> Option<bt_platform::WebMouseEvent> {
    use bt_platform::WebMouseEvent as Event;
    Some(match (button, down) {
        (MouseButton::Left, true) => Event::LeftDown,
        (MouseButton::Left, false) => Event::LeftUp,
        (MouseButton::Right, true) => Event::RightDown,
        (MouseButton::Right, false) => Event::RightUp,
        (MouseButton::Middle, true) => Event::MiddleDown,
        (MouseButton::Middle, false) => Event::MiddleUp,
        (MouseButton::Back, true) => Event::XDown(1),
        (MouseButton::Back, false) => Event::XUp(1),
        (MouseButton::Forward, true) => Event::XDown(2),
        (MouseButton::Forward, false) => Event::XUp(2),
        (MouseButton::Other(_), _) => return None,
    })
}

/// **Whether this turn is the one a page is retired on** (§7.10 ④‴).
///
/// The argument is "already closing?" for each of the pages this turn found
/// orphaned — a page whose pane has left the tree, or whose pane is now showing
/// something else. [`webhost::WebSeat::close`] is idempotent and the wait for
/// the browser process to end runs for as long as ten seconds
/// (`w0p-evidence.md` §4.2), so that set stays non-empty for the whole of the
/// wait and, on the graceful path, can stay non-empty until the deadline
/// because the exit event never arrives at all.
///
/// **What the retirement owes the glass is one frame, and one is a count.** The
/// hole a page is seen through is punched while a frame is composed, and a
/// retirement happens after that frame — so the picture on the glass still
/// carries the hole and a frame has to be asked for. Asking on every turn
/// instead is a window that spends the whole ten seconds going round its own
/// loop as fast as it can: [`Runtime::present_chrome_change`] requests a redraw
/// whether or not it found a picture to re-queue, that redraw is answered at the
/// tail of the same turn, and the next turn asks again. **Read off the three
/// statements rather than timed on a machine** — it is a closed loop with no
/// wait in it, and what that costs is whatever one present costs, which on the
/// reporting machine is a 4K one.
///
/// A pure function over the one bit that separates the two, so the rule can be
/// read without a browser: whether a page is *going* is a question about the
/// tree, and whether it is going **now** is a question about what it was already
/// told.
#[must_use]
pub(crate) fn a_retirement_happens_on_this_turn(
    mut orphaned_pages_closing: impl Iterator<Item = bool>,
) -> bool {
    orphaned_pages_closing.any(|already_closing| !already_closing)
}

/// **The page's window, as the adoption transaction's handoff door** (ticket 60, SW-3): park the
/// spare's seat, then walk `WebSeat::rehost` from the spare's parent into this window, with
/// `take_focus = false`.
struct WindowHandoff<'a, C: CompositorDoor> {
    to: &'a C,
    address: webhost::SeatAddress,
    outcomes: Vec<webhost::WebOutcome>,
    /// The handoff's own word for the trace: `Moved`, `KeptSource` or `Lost`.
    answered: Option<&'static str>,
}

impl<C: CompositorDoor> crate::web_spare::Handoff<webhost::WebSeat, bt_platform::SpareParent>
    for WindowHandoff<'_, C>
{
    fn park(&mut self, seat: &mut webhost::WebSeat) -> Result<(), String> {
        match seat.park_for_handoff() {
            Ok(visible) => {
                crate::diagnostics::note(&crate::web_spare::taken_line(visible));
                Ok(())
            }
            Err(error) => {
                self.answered = Some("KeptSource");
                Err(error)
            }
        }
    }

    fn rehost(
        &mut self,
        seat: &mut webhost::WebSeat,
        parent: &bt_platform::SpareParent,
    ) -> crate::web_spare::HandedOff {
        use crate::web_spare::HandedOff;
        let report = seat.rehost(
            parent.compositor(),
            self.to,
            self.address,
            false,
            &mut self.outcomes,
        );
        let (word, handed) = match report {
            webhost::RehostReport::Moved => ("Moved", HandedOff::Moved),
            // A fit spare has a controller, so there is always something to hand over; an answer
            // that moved nothing is a refusal like any other.
            webhost::RehostReport::AddressOnly => (
                "KeptSource",
                HandedOff::SourceKept(String::from("nothing to hand over")),
            ),
            webhost::RehostReport::SourceKept(error) => {
                ("KeptSource", HandedOff::SourceKept(error))
            }
            webhost::RehostReport::Rebuilding(error) => ("Lost", HandedOff::Lost(error)),
        };
        self.answered = Some(word);
        handed
    }
}

/// **An address for the system browser, as the OS hand-off lane is asked it** — `None` when the
/// address door refuses it ([`webnav::address_bar`]), and otherwise the hand-off of the address
/// the door made of it, refused in the web hand-off's words.
pub(in crate::runtime) fn browser_ask(url: &str) -> Option<crate::handoff_lane::Ask> {
    let webnav::Decision::Navigate(target) = webnav::address_bar(url) else {
        return None;
    };
    Some(crate::handoff_lane::Ask::new(
        bt_platform::Handoff::Address(target),
        crate::handoff_lane::Refusal {
            stderr: Some((
                "recoverable web hand-off failure",
                "hand a page's address to the system browser",
            )),
            program_notice: false,
        },
    ))
}

#[cfg(test)]
#[path = "browser_profile_tests.rs"]
mod browser_profile_tests;
