//! `windows` — moved out of `main.rs`'s `impl Runtime` blocks by
//! `scripts/dev/bt-app-move-topic.py`. Bodies unchanged.

use super::pointer::Ending;
use super::pointer::touch::let_the_system_translate_touch;
use crate::runtime::panes::end_leaves_of;
use crate::window_seam::Native;
use crate::window_seam::prelude::*;
use crate::{
    App, AppEvent, BrokerAim, BrokerRelease, Drag, DragHandover, DragSource, FormulaSwitches,
    HandoverInto, INITIAL_HEIGHT, INITIAL_WIDTH, LaunchPlan, LeafSeed, NewWindowParts,
    NewWindowPlan, PreviewRestore, PtyWakeSignal, RAIL_TRANSITION, RenameExit, RenameSubject,
    RevealTween, Runtime, TabSeed, TabState, TearGrip, WindowPosture, WindowRuntime, active_item,
    agent_resume, attention_trace, close_wait_over, create_tab_state, dpi_snapshot,
    ensure_metrics_match_authoritative_scale, ensure_swapchain_matches_inner, first_term_leaf,
    float, git, hang_watch, i18n, ime_outbound, ime_report, install_page_ground_color,
    install_theme_class_background, marks, mouse_trace, new_window_runtime, notify,
    opening_window_attributes, plan_launch, presentation_physical_size, preview, profiles, quit,
    rail_state_for, render_sidebar_mode, render_tab_layout, restore, restore_row_seed,
    restore_window_placement, revive_plan_with, scrollback_quota, seats, seed,
    session_sidebar_mode, session_tab_layout, set_option_as_alt, solve_seats, stand_the_window_at,
    startup_window_rect, tabs_a_close_loses, toast, webnav, where_a_save_stands,
    window_surface_target,
};
use crate::{LeafView, TextScale, owner_door, revived_profile};
use anyhow::Context;
use anyhow::{Result, anyhow};
use bt_layout::{SeatId, SizePolicy, WorkAreaHint};
use bt_persist::{
    LayoutNodeV1, LeafNodeV1, SessionSidebarModeV1, SessionTabLayoutV1, SessionWindowV1, TabV1,
    TermLeafV1, WindowBoundsV1, WindowStateV1,
};
use bt_platform::admission::{admitted, doors};
use bt_render::{FrameSource, FrameTrigger, WindowRenderer};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Instant, SystemTime};
use winit::dpi::LogicalSize;
use winit::event_loop::ActiveEventLoop;
use winit::window::WindowId;

/// **What a close's wait leaves the loop to do** (S-6b;
/// [`Runtime::settle_close_wait`]): the two closes a window cannot re-run
/// itself, because they are the loop's.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum AfterTheWait {
    /// Nothing more: the wait goes on, was withdrawn, or was decided here.
    Nothing,
    /// The window's shut, re-run from the top — the close the OS asked for.
    Shut,
    /// The run's end with this ordinary window, re-run from the top: its close.
    EndTheRunWith(WindowId),
}

/// **Which of AppKit's full-screen transitions a held put-away waits on** (0.4.11 plan row 15,
/// part (a); the review's S1): [`Runtime::leave_full_screen_before_the_put_away`] holds the close
/// with one, and [`Runtime::the_full_screen_put_away_goes_on`] lets the close go, or drops it,
/// when that transition has ended.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum FullScreenWait {
    /// The window was on its way into full screen when the close came: once it is in, the re-run
    /// asks the exit; if the entry failed, the re-run puts it away from the desktop.
    TheEntry,
    /// The window was on its way out of full screen — the close's own exit, or one the person
    /// started — when the close came: once it is out, the re-run puts it away; if it is still in
    /// full screen when the exit ends, the close is dropped.
    TheExit,
}

impl<B: Backend> Runtime<'_, B> {
    pub(crate) fn give_foreground_with_retry(&self) -> Result<()> {
        take_owned_keyboard_focus(&self.window.window)
    }

    /// Ask this window to close, as Folio's own request by `road` (0.4.10 plan row 103).
    pub(in crate::runtime) fn request_window_close(
        &self,
        road: bt_platform::close_road::OwnCloseRoad,
    ) -> Result<()> {
        request_owned_window_close(&self.window.window, road)
    }
}

impl Runtime<'_, Native> {
    /// **Open a second window on this application** (multiwindow slice C).
    ///
    /// The first window's door reads four files, revives a saved tree, answers a
    /// command line and boots a GPU; this one does none of those, and the
    /// difference is not a shortcut — every one of them is a question about the
    /// *process*, and the process has already answered it. What is left is what
    /// a window is: a native window, the four Win32 bridges that hang off its
    /// handle, a composition tree, a surface on this application's own device,
    /// and one tab.
    ///
    /// **The seed is the default profile's single tab**, which is the same seed
    /// [`Self::new_tab`] plants and the same one a cold launch with no saved
    /// session plants. One sentence about what "new" means, not three.
    ///
    /// **What the plan changes** (multiwindow slice D). `plan.saved` gives the
    /// window tabs to open instead of that one seed, and the two facts a window
    /// wears otherwise follow one rule each:
    ///
    /// * **the rectangle** is the saved one when the *file* asked for this window
    ///   and the product's own size otherwise. A window a verb asked for must not
    ///   open on top of the window that asked — slice C's note, kept — and a
    ///   window drawn out of the vault gets the same answer for the vault's own
    ///   reason: Recent restores places, never layouts.
    /// * **the rail** is `plan.like`'s when a window asked, and the saved
    ///   window's when the file did. Since schema v9 there is no single answer in
    ///   the file to read: the strip and the sidebar are per-window, so the
    ///   honest answer for a new window is the window the reader was looking at.
    pub(crate) fn open_window(
        event_loop: &ActiveEventLoop,
        app: &mut App,
        plan: &NewWindowPlan,
        like: Option<(SessionTabLayoutV1, SessionSidebarModeV1)>,
    ) -> Result<(WindowId, WindowRuntime)> {
        // The default as a seed spells it — the decided row's id, or the unresolved default while
        // the program walk has not answered the rows it reads (see `Runtime::default_profile_id`).
        let default_profile_id = profiles::default_profile_identity(
            &app.settings_store.loaded().default_profile,
            &app.profile_programs,
        );
        // **Where this window opens** (multiwindow slice D). The saved rectangle
        // when the file asked for the window, and the product's own size when a
        // verb did: a second window opened exactly on top of the first is a
        // second window nobody can see, and slice C left that as the open
        // question this slice answers. The judgment is `restore_window_placement`'s
        // in both cases, so a saved rectangle no monitor can see forfeits its
        // corner here exactly as the first window's does.
        let placement = plan
            .like
            .is_none()
            .then_some(plan.saved.as_deref())
            .flatten()
            .and_then(|saved| restore_window_placement(event_loop, saved));
        let attributes = opening_window_attributes(
            profiles::identity_title(&default_profile_id),
            placement.map_or(
                LogicalSize::new(INITIAL_WIDTH, INITIAL_HEIGHT),
                |placement| placement.size,
            ),
        );
        let attributes = match placement.and_then(|placement| placement.position) {
            Some(position) => attributes.with_position(position),
            None => attributes,
        };
        let window = Arc::new(
            event_loop
                .create_window(attributes)
                .context("create native window")?,
        );
        let mut ime_report = ime_report::Report::default();
        ime_report.created(ime_report::now_ms());
        ime_report.trace_order(window.id(), "created");
        install_theme_class_background(&window);
        hang_watch::during(hang_watch::Station::ImeAllowed, || {
            ime_outbound::line(|| {
                format!(
                    "window={} {}",
                    u64::from(window.id()),
                    ime_outbound::allowed_line(true, "window_construction")
                )
            });
            window.set_ime_allowed(true)
        });
        ime_report.allowed(true, ime_report::now_ms());
        ime_report.trace_order(window.id(), "allowed");
        // A second window answers the Option key the way the first one does —
        // see that constructor's note. The setting is the process's, and a
        // window that opened before or after it was changed is still a window of
        // this program.
        set_option_as_alt(&window, app.settings_store.loaded().option_sends_alt);
        let native = crate::native_window_of(&window)?;
        // A second window is a second owner the clipboard may go through — see
        // the first constructor's note.
        bt_platform::register_clipboard_owner(native);
        let custom_window_frame = bt_platform::CustomWindowFrame::install(
            native,
            bt_platform::CustomFrameGeometry {
                title_bar_logical_px: bt_render::WINDOW_TITLE_BAR_LOGICAL_PX as u32,
            },
            // A second window asks for its turn the way the first one does —
            // see that constructor's note (§13.48).
            {
                let proxy = app.event_proxy.clone();
                Box::new(move || {
                    let _ = proxy.send_event(AppEvent::WindowChromeChanged);
                })
            },
        )
        .map_err(|error| anyhow!(error))
        .context("install self-drawn Win32 window frame")?;
        // A second window answers a finger the way the first one does — see
        // that constructor's note.
        let parked_pans = let_the_system_translate_touch(native, &app.event_proxy);
        // **This window's own chrome, read where it was measured** (M3-3;
        // T-MAC-LIGHTS needs it one step earlier than M3-3 did). `install` is
        // where the platform is asked what it still draws in this bar, and the
        // tabs this constructor is about to build are solved against a stage
        // whose top edge that answer decides — so it is read here, once, and
        // handed down. Every reader after the window exists asks the window
        // (`Runtime::platform_chrome`); there is no window to ask yet.
        let platform_chrome = custom_window_frame.platform_chrome();
        let ime_system_caret = bt_platform::ImeSystemCaret::new(native);
        let math_context_menu = bt_platform::MathContextMenu::new(native)
            .map_err(|error| anyhow!(error))
            .context("install deferred formula context menu")?;
        let folder_picker = bt_platform::FolderPicker::new(native)
            .map_err(|error| anyhow!(error))
            .context("install deferred folder chooser")?;
        let image_picker = bt_platform::ImagePicker::new(native)
            .map_err(|error| anyhow!(error))
            .context("install deferred picture chooser")?;
        // **Reported, not propagated** (`the_m1_startup_path_has_no_fatal_platform_call_off_windows`):
        // the export's dialog is not a reason for a window not to open. A window
        // without one says so when `Export…` is pressed.
        let save_picker = bt_platform::SaveFilePicker::new(native)
            .inspect_err(|error| {
                crate::diagnostics::stderr_line(format!(
                    "recoverable save dialog install failure: {error}"
                ))
            })
            .ok();
        // **Spike Q5 item 3, paid at last.** `WM_NCCALCSIZE` has just made this
        // window's client area its whole outer rectangle, so what winit built is
        // the size asked for plus a native frame margin this window does not
        // wear. The spike's own second window is the evidence it left: it asked
        // for 720x420 logical and got a 1466x911 client, and a window that skips
        // this line opens one frame margin larger every time. Slice A1 left a
        // note at the first window's copy because there was nowhere else to put
        // the line; this is that somewhere.
        let opened_at = dpi_snapshot(&window)?;
        // **F5, and it is the *opening* rectangle rather than a move afterwards**
        // (user report 2026-08-27). This used to be stated in `settle_tear_out`,
        // after the window had been dressed, shown and presented **twice** — so
        // the reader watched a window of the product's default size appear at
        // winit's default corner, on top of the window they had just dragged out
        // of, and then jump. Measured on the machine: `BT_DPI stage=show
        // rect=147,147,2067,1347 swapchain_size=1920x1200`, `stage=first-present`
        // at the same rectangle, and only then `BT_TEAR_OUT … rect=1008,980
        // 1100x820` followed by `stage=resized`.
        //
        // Two of the three things the reader reported follow from that ordering
        // alone. The frame carried into the new rectangle was drawn for the old
        // one, so the pane is solved for a stage that is no longer there; and
        // when the tear-out rectangle is the **larger** of the two, the window
        // minus the swapchain is §7.14's L, which the skirt fills with the
        // ground colour — the dark band in the report.
        //
        // Said here, the whole sequence disappears rather than being smoothed
        // over: the window is still hidden (`with_visible(false)`), the
        // compositor and the swapchain are built two statements below, so they
        // are built **at the size the window will keep**. Nothing moves, nothing
        // is resized, and there is no L for a skirt to cover.
        //
        // Both the dpi and the work area are asked of the *point* and not of this
        // window, which is F5's own rule and now literally unavoidable: the
        // window is standing wherever winit put it, which on a two-monitor
        // desktop is very often not the monitor the hand is over.
        let standing = plan
            .receives
            .as_ref()
            .and_then(|errand| errand.at)
            .map(|(pointer, grip)| {
                let dpi = bt_platform::dpi_at(pointer.0, pointer.1);
                let work = bt_platform::work_area_at(pointer.0, pointer.1)
                    .unwrap_or_else(|_| bt_platform::virtual_screen_rect());
                let rect = tear_out_rect(pointer, grip, dpi, work);
                // One line, on the same terms as `BT_DPI`'s: a tear-out's
                // rectangle is a function of four things read off the machine,
                // and a photograph of a window in the wrong place cannot say
                // which of them was wrong. Printed only when a window is actually
                // being placed, which is once per tear-out.
                crate::diagnostics::stderr_line(format!("BT_TEAR_OUT pointer={},{} grab={:?} size={:?} dpi={dpi} work={},{} {}x{} rect={},{} {}x{}",
                    pointer.0,
                    pointer.1,
                    grip.grab_logical,
                    grip.size_logical,
                    work.left,
                    work.top,
                    work.right - work.left,
                    work.bottom - work.top,
                    rect.left,
                    rect.top,
                    rect.right - rect.left,
                    rect.bottom - rect.top,));
                rect
            });
        // Kept, because this rectangle is also the one this window goes into the vault holding —
        // see the `record_window` below.
        let stood_at = standing.unwrap_or_else(|| {
            startup_window_rect(placement, opened_at.rect, opened_at.authoritative_scale)
        });
        stand_the_window_at(native, stood_at, "state the new window's outer rectangle");
        let physical = window.inner_size();
        let scale_factor = dpi_snapshot(&window)?.authoritative_scale;
        // The program's icon at the scale this window's renderer is born at — the first window's
        // sentence, said by every window this process opens (0.4.10 plan row 71).
        window.wear_the_app_icon(scale_factor);
        // The visual tree first, because the swapchain hangs off it — §2.3's
        // shape, once per window, because a `Compositor` is parameterised by the
        // HWND it composes above. An owner-thread door (`doors::CompositorBirth`): a refusal is
        // this road's own error.
        let compositor = admitted::<doors::CompositorBirth, _>(|token| {
            bt_platform::Compositor::new(token, native)
        })
        .unwrap_or_else(|refused| Err(refused.to_string()))
        .map_err(|error| anyhow!(error))
        .context("open the window's DirectComposition visual tree")?;
        // Beside the first window's, and for its reason: a second window can be
        // opened straight onto a page (`Move pane to new window` on a web seat).
        install_page_ground_color(&compositor);
        // **This application's device, not a second one** (§2.2). The surface is
        // created by the instance that created the device and its format is
        // asked of the same adapter, which is the whole of the sharing contract;
        // the atlas, both pipelines and the one `FontSystem` come with it, and
        // that last is the saving that is not on the GPU at all.
        //
        // The surface and its configure are one owner-thread door (`doors::SurfaceBirth`); a
        // refusal is this road's own error.
        let mut renderer = admitted::<doors::SurfaceBirth, _>(|token| {
            WindowRenderer::new(
                token,
                &mut app.gpu,
                window_surface_target(&window, &compositor),
                physical.width,
                physical.height,
                scale_factor,
            )
            .map_err(anyhow::Error::from)
        })
        .unwrap_or_else(|refused| Err(anyhow::Error::from(refused)))
        .context("open the new window's surface on this application's device")?;
        let translucency_available = renderer
            .alpha_report()
            .is_some_and(bt_render::SurfaceAlphaReport::is_premultiplied);
        ensure_metrics_match_authoritative_scale(renderer.scale_factor(), scale_factor)?;
        ensure_swapchain_matches_inner(&renderer, physical)?;
        let render_physical = presentation_physical_size(renderer.presentation_geometry());
        let pty_wake = PtyWakeSignal::new(app.event_proxy.clone());
        let wake = &pty_wake;
        // **The rail this window opens wearing** (multiwindow slice D). The strip
        // and the sidebar became per-window facts with schema v9, so there is no
        // longer one answer in the file to read: a window the file described
        // wears its own, and a window a verb asked for wears the rail of the
        // window that asked. §2.4 rule 3 still holds — the setting is worn one
        // window at a time — it is only that "one window at a time" now has more
        // than one answer to be.
        let (tab_layout, sidebar_mode) = like
            .or_else(|| {
                plan.saved
                    .as_deref()
                    .map(|saved| (saved.tab_layout, saved.sidebar_mode))
            })
            .unwrap_or_default();
        let rail = rail_state_for(
            render_tab_layout(tab_layout),
            render_sidebar_mode(sidebar_mode),
        );
        // The posture this window opens in, which is that pair joined to the focus
        // bit — the state the two solves below are entitled to, for the reason the
        // first window's own opening solve states.
        let opening_rail = seats::RailState {
            focus: app.settings_store.loaded().focus_mode,
            ..rail
        };
        // **What this window opens holding.** The launch's own split, run over
        // this window's saved tabs (§7.1.4 read one level up): a pinned tab is an
        // answer already given and opens, and the rest is the prompt's to ask
        // about — but only when the launch is what queued this window. A window
        // opened because the reader said "Restore", or pressed a Recent row, is
        // itself the answer, so everything in it opens.
        let saved = plan.saved.as_deref();
        let plan_launched = saved.map(|saved| {
            if plan.ask_about_unpinned {
                plan_launch(&saved.tabs, saved.active_tab as usize, false)
            } else {
                LaunchPlan {
                    open: saved.tabs.clone(),
                    ask: Vec::new(),
                    active_open: Some(saved.active_tab as usize),
                    placeholder: false,
                }
            }
        });
        let roots: Vec<_> = plan_launched
            .as_ref()
            .filter(|plan| !plan.open.is_empty())
            .map(|plan| {
                // **A launch's pinned tabs bring their agents back** (row 195), as the switch on
                // the Agents page says.
                let resuming = agent_resume::Restore::of_this_run(app.settings_store.loaded());
                plan.open
                    .iter()
                    .map(|tab| revive_plan_with(tab, resuming))
                    .collect()
            })
            .unwrap_or_else(|| {
                vec![(
                    // **A window opened to *receive* a tab opens no shell** (user
                    // report 2026-08-27, and the whole of the stall in it).
                    //
                    // The stand-in is scaffolding: it exists because a window has
                    // to hold a tab between being built and being handed the one
                    // it was opened for, and `retire_the_stand_in` takes it away
                    // in the same turn. Until now it was a *terminal*, so every
                    // tear-out paid a `CreatePseudoConsole` + `CreateProcess` for
                    // a shell nobody would ever look at, and then paid
                    // `PtySession::shutdown` to kill it — `child.kill()`,
                    // `child.wait()`, `reader.join()`, all three on the window
                    // thread. Measured on the machine, one tear-out:
                    // `spawn=31.4ms`, `transfer=28.3ms`, **`retire=2922.2ms`** —
                    // three seconds of frozen loop for a shell that was two
                    // hundred milliseconds old.
                    //
                    // `SeatKind::Placeholder` is this program's own word for a
                    // leaf with nothing in it (`LeafNodeV1::Unknown`), and it is
                    // the honest shape here: `create_tab_state` walks
                    // `seats.terminals()` to open sessions, a placeholder is not
                    // one, so the tab costs nothing to make and nothing to
                    // destroy. Nobody ever sees it — the transfer and the
                    // retirement both run before this window is shown (see
                    // [`FolioApp::open_pending_window`]) — and if the transfer is
                    // refused the window is closed without ever having been on
                    // the glass.
                    //
                    // Only for a receiving plan: every other door opens a window
                    // the reader is going to work in, and that window's first tab
                    // is a shell.
                    if plan.receives.is_some() {
                        seats::Seats::lone_seat(&bt_layout::Seat::new(
                            SeatId(1),
                            bt_layout::SeatKind::Placeholder,
                        ))
                        .0
                    } else {
                        seats::Seats::lone_terminal()
                    },
                    TabSeed::default(),
                    BTreeMap::new(),
                    BTreeMap::new(),
                    PreviewRestore::default(),
                )]
            });
        let mut tabs = Vec::with_capacity(roots.len());
        for (seats, seed, leaves, files, preview) in roots {
            let (tab, _) = create_tab_state(
                app.tab_ids.mint(),
                seats,
                LeafView::at(&mut app.gpu, &renderer, TextScale::ACTUAL)?,
                &renderer,
                render_physical,
                wake,
                &mut app.session_registry,
                None,
                &leaves,
                &files,
                &preview,
                seed,
                &app.profile_programs,
                &default_profile_id,
                &app.settings_store.loaded().default_profile,
                // The opening rectangle is this program's, exactly as the first
                // window's is: nobody has taken hold of a frame that has not been
                // shown yet.
                SizePolicy::Lawful,
                opening_rail,
                platform_chrome,
                FormulaSwitches::from_settings(app.settings_store.loaded()),
                scrollback_quota(app.settings_store.loaded().scrollback_lines),
                app.settings_store.loaded().line_wrapping,
            )?;
            tabs.push(tab);
        }
        let active_tab = plan_launched
            .as_ref()
            .and_then(|plan| plan.active_open)
            .unwrap_or(0)
            .min(tabs.len() - 1);
        let pending_restore = plan_launched
            .as_ref()
            .map(|plan| plan.ask.clone())
            .unwrap_or_default();
        // **Which tab, and not which number** — read off the tab that was built
        // rather than written as `TabId(1)`, which stopped being this window's
        // first tab the day the numbering became the application's (F1b).
        let placeholder_tab = plan_launched
            .as_ref()
            .is_some_and(|plan| plan.placeholder)
            .then(|| tabs[0].id);
        let (_, _, terminal_seat, seat_viewport) = solve_seats(
            &tabs[active_tab].seats,
            &renderer,
            render_physical,
            SizePolicy::Lawful,
            opening_rail,
            platform_chrome,
        );
        renderer.set_seat_viewport(terminal_seat);
        let maximized = placement.is_some_and(|placement| placement.maximized);
        let id = window.id();
        // **Before the window is dressed, because dressing reads it** (§7.54).
        //
        // The summoned window's posture is not the `Always on top` row's — it is
        // above every other window because that is what it is for — and
        // `dress_new_window` two dozen lines below is where that is said to DWM.
        // One source of truth for "which window is the summoned one", here, so
        // that the door, the snapshot, the blur and the row all ask the same
        // field rather than four copies of a flag.
        if plan.quake {
            app.quake.adopt(id);
        }
        // **This window's own rectangle is in the vault before anything can ask it for one.**
        //
        // [`Runtime::window_snapshot`] measures a rectangle only while a window is *normal*; the
        // other two postures fall back to what this window last said about itself, and a window
        // that had never said anything fell back to `WindowStateV1::default()` — the product's
        // 100,100,1280,800 placeholder, which is the right answer for "there was no prior session
        // at all" and a wrong one for "this window has not been photographed yet".
        //
        // A **second window restored maximized** is exactly that case: it is maximized from the
        // moment it is shown, so its first snapshot has no measured rectangle, and the corner and
        // extent the file recorded for it were replaced by the placeholder on the first launch
        // after it. The first window never had this because `FolioApp::resumed` seeds its picture
        // with the paragraph it was opened from (`window_pictures: vec![(window.id(), …)]`); this
        // is that same seeding said at the other door, in the one form this door can say it —
        // the rectangle it is standing at, which for a restored window *is* the saved one.
        //
        // The tabs are filled in a few lines below, by `mark_session_dirty` on a runtime that has
        // them; an entry with none is momentary and, were a write to catch it, `plan_windows`
        // drops a window with no tabs on the way back in.
        app.record_window(
            id,
            SessionWindowV1 {
                placement: WindowStateV1 {
                    bounds: persisted_window_bounds(stood_at, scale_factor),
                    dpi: renderer.dpi_milli().get(),
                    maximized,
                    monitor_id: None,
                },
                ..SessionWindowV1::default()
            },
            Instant::now(),
        );
        let mut window = new_window_runtime::<Native>(NewWindowParts {
            ime_report,
            parked_pans,
            favicons: Rc::clone(&app.favicons),
            renderer,
            tabs,
            active_tab,
            pty_wake,
            translucency_available,
            custom_window_frame,
            compositor,
            window,
            math_context_menu,
            folder_picker,
            image_picker,
            save_picker,
            ime_system_caret,
            rail,
            seat_viewport,
            motion: app.motion,
            event_proxy: app.event_proxy.clone(),
            // **The question stays with the window it is about**, so answering it
            // once puts each row back where it came from. The card itself is
            // raised in one window and once per process — see
            // [`App::restore_question`].
            pending_restore,
            // **Never here** (ruling ①). One process asks once, and the window
            // that asks is the one the process opened with; a window that opens
            // afterwards carries its own share of the question and raises no card
            // of its own.
            raise_restore_prompt: false,
            // Only a shell opened *because there was no answer* is scaffolding —
            // the launch's own rule, kept here because this door now takes the
            // same plan the launch does.
            placeholder_tab,
        });
        window.focus_mode = app.settings_store.loaded().focus_mode;
        window.focus_reveal =
            RevealTween::resting(f32::from(u8::from(window.focus_mode)), RAIL_TRANSITION);
        let mut runtime = Runtime {
            app,
            window: &mut window,
        };
        // Dressing takes the window's first picture (`dress_new_window`): the seed above with this
        // window's tabs written into it, so that no turn of the loop can find a paragraph with
        // nothing in it. The fallback it reads is the seed, which is what makes a maximized
        // window's first snapshot carry the rectangle it would unmaximize to instead of the
        // placeholder.
        runtime.dress_new_window()?;
        // **A window that is about to be handed a tab is not shown holding the
        // stand-in** (user report 2026-08-27).
        //
        // Showing is two presents and a `ShowWindow` ([`Runtime::show_new_window`]),
        // and until now both presents happened here — with the scaffolding tab on
        // the stage and, before the line above was written, at the wrong
        // rectangle as well. What the reader saw was the wrong window, and then
        // the right one; F1c's own note two doors up ("the window is standing and
        // has not drawn a frame, so the stand-in tab it opened holding is never
        // seen") had been false since the day it was written.
        //
        // So the receiving door shows the window itself, once the tab has
        // arrived and the stand-in has gone — see
        // [`FolioApp::open_pending_window`]. The window stays hidden in between,
        // which is exactly the state `with_visible(false)` opened it in, and a
        // transfer that is *refused* closes it without it ever having been on the
        // glass.
        // **And a window a key summons is not shown by its door either** (§7.54),
        // for the receiving door's reason one step further out: this window is
        // *born hidden* and stays that way until the press that asked for it is
        // acted on — which on a restore is a press that may never come. See
        // `FolioApp::settle_quake`.
        if plan.receives.is_none() && !plan.quake {
            // Maximized only if the file said this window was: a window a verb
            // asked for is one nobody has told to be.
            runtime.show_new_window(maximized)?;
            // The pages of the tabs this window opened holding, on the launch
            // door's own terms and for its reason.
            runtime.revive_all_web_pages()?;
        }
        Ok((id, window))
    }
}

impl<B: Backend> Runtime<'_, B> {
    /// Everything a window owes itself between "its surface exists" and "it can
    /// be shown", shared by both doors that open one.
    ///
    /// The ground and the two postures are read from settings that belong to the
    /// application, and that is exactly why they are said once *per window*:
    /// §2.4's third rule — the setting changes every window, but the sentence
    /// said to DWM is one window's.
    pub(crate) fn dress_new_window(&mut self) -> Result<()> {
        self.refresh_work_area();
        // **The window's ground, before the first frame** (§7.1.6c-4b). The
        // clear carries the ground's alpha, so a window that put this on after
        // its first present would flash opaque; the picture is decoded here for
        // the same reason. A missing or unreadable file costs a card and an
        // ordinary window, never a failed launch.
        self.reload_background_picture(crate::BackgroundAsk::FIRST)?;
        self.apply_window_ground()?;
        // The two postures, re-applied because they are postures: a window that
        // was told to stay in front last week is a window that stays in front
        // today. Both are best-effort — neither is a reason to refuse to open —
        // and the acrylic call is skipped outright on a Windows that has no such
        // attribute, which is also what greys its row.
        // **The posture is read off the window and not off the settings file**
        // (§7.54). A summoned terminal is above every other window because that
        // is the whole of what summoning it means — a strip that came down
        // *behind* the editor it was called over would be a strip nobody can see
        // — so the row does not get a vote on this one window. Every other window
        // reads the row, exactly as it always did.
        if (self.is_quake_window() || self.app.settings_store.loaded().always_on_top)
            && let Err(error) = self.window.window.set_topmost(true)
        {
            crate::diagnostics::stderr_line(format!("recoverable always-on-top failure: {error}"));
        }
        // Before the backdrop and not after it, though the measurement says
        // either would do: this is also the border's colour, and a window that
        // wore a light border for its first frame would have flickered.
        self.apply_window_dark_mode()?;
        if self.app.acrylic_available
            && self.app.settings_store.loaded().acrylic
            && let Err(error) = self.window.window.set_backdrop(true)
        {
            crate::diagnostics::stderr_line(format!(
                "recoverable system backdrop failure: {error}"
            ));
        }
        // **The pinned tabs' preview panes ask for their files here**, and this
        // is the earliest they can: the worker is a field of the runtime, so
        // there is nothing to ask until the struct above exists. Every other
        // revive door (`answer_restore`, `reopen_recent`) asks the moment it
        // pushes its tab; this is the launch door doing the same, and without it
        // a restored pane sits on "Loading …" forever — measured on the real
        // machine, which is also why it is a loop over every tab rather than
        // over the active one.
        for index in 0..self.window.tabs.len() {
            self.request_revived_previews(index);
        }
        self.apply_window_min_inner_size()?;
        // **The platform's own buttons, put on the band this window is opening
        // with** (T-MAC-LIGHTS x T-MAC-PILL). `CustomWindowFrame::install` was
        // handed Folio's own bar height, because that is the one number a frame
        // knows before anything has measured the platform's; a window opening
        // into a layout that wears the platform's band instead is corrected
        // here — in the step both doors that open a window take, and before the
        // window is on the glass, so no frame is ever drawn with the lights on
        // the wrong axis.
        self.follow_the_window_band()?;
        // **Where the window is, before anything reads it** (ticket 48): the install road drains
        // this window's shells before its first turn, and that drain reads the turn's reading.
        self.observe_window_place();
        // **Written at once, not on the first turn** (ticket 49): a window must not
        // reach the taskbar untitled, and nothing has been sent yet, so the
        // throttle has no interval to hold it for.
        self.want_title();
        self.flush_title(Instant::now());
        self.refresh_chrome();
        // **And the window's first picture, from the panes it was built with** (A3d; review
        // T-05-05C item 3): at both doors, so the first window's paragraph is no longer the file's
        // until something else changes. A restored pane whose saved session this run had already
        // issued was reminted as it was built, and the document now names the id it holds; the
        // store schedules a write when, and only when, the assembled document differs from the
        // one it holds (`SessionStore::record`).
        self.mark_session_dirty(Instant::now());
        Ok(())
    }

    /// **Say which title this window wants** (ticket 49; `docs/ARCHITECTURE.md`
    /// §5.3 row 14).
    ///
    /// The active tab's display title, handed to [`WindowRuntime::title`]. Every
    /// road that can change it — output renaming a tab, a tab switch, a rename
    /// finished, a held-back screen released, a window born — calls this and
    /// nothing else; none of them tells the OS. [`Self::flush_title`] does, once
    /// a turn.
    pub(crate) fn want_title(&mut self) {
        let title = self.display_title();
        self.window.title.want(title);
    }

    /// **The one call to `Window::set_title` in this program** (ticket 49).
    ///
    /// The wanted title reaches the OS only when it differs from the one last
    /// written, and at most once a display frame ([`crate::pace::FrameClock::interval`]);
    /// a title held back is written when its deadline comes, which the turn
    /// folds into its wake-up, so the last one always lands. The interval is the
    /// frame's rather than "once per presented frame" because a minimised or
    /// cloaked window presents nothing, and its taskbar button and Alt+Tab entry
    /// still show the title.
    ///
    /// Stays on this thread (§5.2: window title is native affinity). What this
    /// removes is the repetition; one write that a real change needs can still
    /// wait on the shell, and the station says so when it does.
    pub(crate) fn flush_title(&mut self, now: Instant) {
        let interval = self.window.frame_clock.interval();
        let Some(title) = self.window.title.take_due(interval, now) else {
            return;
        };
        // An owner-thread door (`doors::TitleFlush`, whose station the meter enters). A refusal
        // keeps the title wanted, and the next turn writes it.
        let window = &self.window.window;
        let frame = &self.window.custom_window_frame;
        if admitted::<doors::TitleFlush, _>(|token| {
            owner_door::set_title(token, window, frame, &title)
        })
        .is_err()
        {
            self.window.title.refused(title);
        }
    }

    /// **What this window tells UI Automation, published once a turn at most** (T-UIA-SKELETON,
    /// 88a). Nothing at all until a client has asked (`UiaHook::wanted`); after that, a turn
    /// publishes when what the frames do not say moved — the panes, their bodies, their names,
    /// which one holds the keyboard — and, at most once every
    /// [`crate::uia_report::UIA_FRAME_INTERVAL`], when a presented frame says something the last
    /// publication did not ([`crate::uia_report::UiaReport::due`]); a held change books its wake
    /// in the turn's fold. A client's request to focus a pane is taken here and answered through
    /// the one focus door a chord uses ([`Self::focus_seat`]) when the pane stands in the active
    /// tab. The focus event a publication owes goes to the events lane (R6), never raised on this
    /// thread.
    ///
    /// On the clock run after `flush_title`, for its reason (every road above can change which
    /// tab is active, what a pane is called, or who holds the keyboard), and after the turn's own
    /// present (`pay_the_turns_present`), so a frame the turn presented is published by it.
    pub(crate) fn flush_uia(&mut self, now: Instant) -> Result<()> {
        let Some(hook) = self.window.uia.hook.as_ref() else {
            return Ok(());
        };
        let asked_focus = hook.take_focus_request();
        let wanted = hook.wanted();
        let threads = hook.threads();
        let tab = self.id.0;
        if let Some(pane) = asked_focus
            && pane.tab == tab
            && self.seats.terminals().contains(&SeatId(pane.seat))
        {
            self.focus_seat(SeatId(pane.seat))?;
        }
        if let Some(threads) = threads
            && !self.window.uia.threads_said
        {
            self.window.uia.threads_said = true;
            self.window.window.note(&format!(
                "Folio: UI Automation — a client's first call came on thread {} (the window's \
                 is {})",
                threads.first_call, threads.window
            ));
        }
        if !wanted {
            // Nobody has asked: not even the keys are read.
            return Ok(());
        }
        let keys = self.uia_keys();
        if !self.window.uia.looks(&keys, now) {
            return Ok(());
        }
        let leaving = hang_watch::enter(hang_watch::Station::UiaFlush);
        let window = &mut *self.window;
        let frames = uia_frames(
            &crate::active_item(&window.tabs, window.active_tab).sessions,
            &keys,
        );
        let due = window.uia.due(&keys, &frames, now);
        drop(frames);
        let owed = if due {
            let text = self.uia_publication(&keys);
            hang_watch::during(hang_watch::Station::UiaPublish, || {
                self.window
                    .uia
                    .hook
                    .as_ref()
                    .and_then(|hook| hook.publish(text))
            })
        } else {
            None
        };
        hang_watch::at(leaving);
        if let Some(events) = owed {
            self.app.uia_events.request(events);
        }
        Ok(())
    }

    /// **The window's publication from `keys`**: each pane's presented frame, at the metrics it
    /// was drawn at, in its body.
    pub(crate) fn uia_publication(
        &self,
        keys: &[crate::uia_report::PaneKey],
    ) -> bt_platform::uia::WindowText {
        let panes = keys
            .iter()
            .filter_map(|key| {
                let leaf = self.sessions.get(&SeatId(key.id.seat))?;
                let frame = leaf.view.last_presented_frame.as_ref()?;
                let body = bt_render::SeatViewport {
                    x: key.body[0],
                    y: key.body[1],
                    width: key.body[2],
                    height: key.body[3],
                };
                Some(crate::uia_report::pane_text(
                    key,
                    body,
                    frame,
                    leaf.view.presented_metrics,
                ))
            })
            .collect();
        bt_platform::uia::WindowText { panes }
    }

    /// **What each terminal pane's publication depends on besides its frame** — every terminal
    /// of the active tab with a presented frame, in tree order (R7: the active tab's panes only),
    /// each named by its tab and seat.
    pub(crate) fn uia_keys(&self) -> Vec<crate::uia_report::PaneKey> {
        let scale = self.window.renderer.scale_factor() as f32;
        let window_focused = self.window.window_focused;
        let owner_is_a_shell = self.keyboard_owner_is_a_shell();
        let focused = self.focused_leaf;
        let tab = self.id.0;
        self.seats
            .terminals()
            .into_iter()
            .filter_map(|seat| {
                let body =
                    crate::seats::pane_body_viewport(&self.seats, &self.seat_layout, seat, scale)?;
                self.sessions
                    .get(&seat)?
                    .view
                    .last_presented_frame
                    .as_ref()?;
                Some(crate::uia_report::PaneKey {
                    id: bt_platform::uia::PaneId { tab, seat: seat.0 },
                    body: [body.x, body.y, body.width, body.height],
                    holds_keyboard: super::terminal::seat_holds_the_keyboard(
                        window_focused,
                        true,
                        seat == focused,
                        owner_is_a_shell,
                    ),
                    name: self.pane_title(seat),
                })
            })
            .collect()
    }

    /// Put the window on the screen — the other half of
    /// [`Self::dress_new_window`], with the launch trace between them.
    pub(crate) fn show_new_window(&mut self, maximized: bool) -> Result<()> {
        self.put_the_window_on_the_glass(maximized)
    }

    /// **Put the run's last ordinary window away** (0.4.10 plan row 87, part 87a; R1, R3): the close
    /// that would have ended the run hides the window instead, and keeps everything in it.
    ///
    /// What [`Self::hide_quake_window`] does less its keyboard hand-back — the gesture the window
    /// held is cancelled, and the window leaves the glass through the owner-thread door — plus one
    /// write of the window's picture, so that the document on the disk is the layout as it was put
    /// away. Nothing else: no dirty gate (nothing is lost, so nothing is asked), no teardown
    /// ([`Self::close_window`] is not reached), and the run's sentinel stays where it is.
    ///
    /// **The close's own record is spent here, and said** (review P1-2): every road that puts the
    /// window away (the window-event door's arm, and `FolioApp::close` for a close that reaches it
    /// another way) comes through this one, which takes the arrival the request carried and says
    /// it on the put-away's own close line ([`crate::exit_diagnostics::window_put_away_line`]):
    /// the road, delivery, foreground and pointer row 103 names on a close, for the close that
    /// with the switch on is put away and never closed.
    ///
    /// **And the window's recordings are paused** (the coordinator's ruling of 2026-11-18): a
    /// closed window is not heard; they play again when it is brought back. Its pages are left
    /// running — an agent may be driving them.
    ///
    /// `window_shown` is kept, for `hide_quake_window`'s reason: a hidden window is not a window
    /// that was never shown.
    ///
    /// `platform` is the one the close's rules were asked of (`FolioApp::platform`, part 87c's R1),
    /// handed to the first-hide toast's rule so that a Mac's put-away run on any host says what a
    /// Mac says: nothing.
    ///
    /// **A window in full screen leaves it first** (0.4.11 plan row 15, part (a); R10, measured by
    /// the 87c hand check 10): [`Self::leave_full_screen_before_the_put_away`] asks the exit and
    /// the close waits for it, its arrival kept; `FolioApp::settle_close_waits` re-runs the close
    /// once the frame says the window is out.
    pub(crate) fn put_the_window_away(
        &mut self,
        platform: bt_platform::HostPlatform,
    ) -> Result<()> {
        if self.leave_full_screen_before_the_put_away() {
            return Ok(());
        }
        let how = crate::exit_diagnostics::ClosedHow::Asked(
            self.take_close_asked()
                .unwrap_or(crate::exit_diagnostics::CloseAsked::UNMARKED),
        );
        self.end_capture(Ending::Cancel)?;
        // An owner-thread door (`doors::SetVisible`). A refusal is a hide that had no effect, and
        // the window, still on the glass, is not marked away.
        let hidden = admitted::<doors::SetVisible, _>(|token| {
            owner_door::set_visible(token, &self.window.window, false);
        });
        if hidden.is_err() {
            return Ok(());
        }
        self.window.put_away = true;
        // **And whether its icon still stands for it** (0.4.11 plan row 15, part (c)): on a Mac a
        // turn that ends in it bounces the Dock, as for any window out of sight.
        self.window.put_away_beside_its_icon =
            crate::notify::the_icon_stands_for_a_put_away_window(platform);
        // Off AppKit's Window menu and the Dock tile's list while it is away (part 87c, R5): a row
        // there would order it in behind the door. Nothing to do on Windows, whose taskbar has no
        // button for a hidden window. A refusal is said; the door still brings the window back.
        if let Err(error) = self.window.window.set_listed(false) {
            self.window
                .window
                .note(&format!("BT_PUT_AWAY the window list: {error}"));
        }
        self.window.video.pause_while_away();
        // The turn's facts read again, so that this turn's own fold and present already see a
        // window off the glass (gate 1), not the next turn's.
        self.observe_window_place();
        self.mark_session_dirty(Instant::now());
        let facts = self.closed_facts(self.app.quake.window(), None);
        crate::exit_diagnostics::say_window_put_away(how, facts, |line| {
            self.window.window.note(line);
        });
        self.tell_the_first_put_away(platform);
        Ok(())
    }

    /// **A put-away of a window in full screen waits for the window to leave it** (0.4.11 plan row
    /// 15, part (a); R10 of 2026-11-12, answered by the 87c hand check 10 of 2026-11-25; the
    /// review's S1): a Mac window ordered out of its full-screen Space leaves the Space standing,
    /// black and empty, so the put-away waits — `true`, nothing put away yet, the close's arrival
    /// kept for the re-run — for AppKit's transition to end, as the frame reads it
    /// ([`bt_platform::FullScreen`]); [`Self::the_full_screen_put_away_goes_on`] lets the close go
    /// or drops it then. The transitions are AppKit's animations, and their ends are notifications
    /// that wake the loop: the wait is on them, and on no clock.
    ///
    /// * **In full screen:** the exit is asked and the close waits for it. **An exit AppKit did
    ///   not start** (`CustomWindowFrame::leave_full_screen`'s `Err`: no `WillExit` inside the
    ///   toggle, which is how AppKit answers a toggle it drops) is said, and the window is put away
    ///   as it stands (`false`), the ordinary road — no wait is left for a later turn to spend.
    /// * **On its way out** — the close's own exit, or one the person started: the close waits
    ///   with it, and no second exit is asked, which mid-transition would take the window back in.
    /// * **On its way in:** the close waits for the entry; the re-run then asks the exit, since a
    ///   window ordered out mid-entry leaves its new Space behind as one in full screen does.
    /// * **On the desktop** — every window on Windows — `false`, put away at once.
    fn leave_full_screen_before_the_put_away(&mut self) -> bool {
        let frame = &self.window.custom_window_frame;
        let wait = match frame.full_screen() {
            bt_platform::FullScreen::Off => return false,
            bt_platform::FullScreen::On => {
                if let Err(error) = frame.leave_full_screen() {
                    self.window.window.note(&format!(
                        "BT_PUT_AWAY the full screen: {error}; the window is put away as it stands"
                    ));
                    return false;
                }
                self.window
                    .window
                    .note("BT_PUT_AWAY the window leaves full screen first; it is put away when it is out");
                FullScreenWait::TheExit
            }
            bt_platform::FullScreen::Leaving => FullScreenWait::TheExit,
            bt_platform::FullScreen::Entering => {
                if self.window.put_away_after_full_screen.is_none() {
                    self.window.window.note(
                        "BT_PUT_AWAY the window is entering full screen; it leaves it once it is \
                         in, and is put away when it is out",
                    );
                }
                FullScreenWait::TheEntry
            }
        };
        self.window.put_away_after_full_screen = Some(wait);
        true
    }

    /// **Whether a put-away that waited for a full-screen transition may go on now** (0.4.11
    /// plan row 15, part (a); the review's S1): `true` once, on the first turn the frame reads the
    /// transition it waited on ended — out of full screen after an exit, in it or back on the
    /// desktop after an entry. The caller re-runs the close it held
    /// (`FolioApp::settle_close_waits`), which asks the exit of a window now in full screen.
    /// `false` while the transition runs, and for a window no put-away waits on.
    ///
    /// **An exit that ends in full screen drops the close** (`false`, the hold and the close's
    /// arrival gone, and said): AppKit failed the exit (`windowDidFailToExitFullScreen:`, which
    /// the vendored winit's delegate passes on), or the window went back into full screen — a
    /// different gesture, which the old close does not outlive. Kept, the close would put the
    /// window away whenever the person next left full screen, minutes later perhaps. The person's
    /// next close is asked afresh.
    pub(crate) fn the_full_screen_put_away_goes_on(&mut self) -> bool {
        use bt_platform::FullScreen;
        let Some(wait) = self.window.put_away_after_full_screen else {
            return false;
        };
        let goes_on = match (wait, self.window.custom_window_frame.full_screen()) {
            (FullScreenWait::TheEntry, FullScreen::Entering | FullScreen::Leaving)
            | (FullScreenWait::TheExit, FullScreen::Leaving) => return false,
            (FullScreenWait::TheEntry, FullScreen::On | FullScreen::Off)
            | (FullScreenWait::TheExit, FullScreen::Off) => true,
            (FullScreenWait::TheExit, FullScreen::On | FullScreen::Entering) => false,
        };
        self.window.put_away_after_full_screen = None;
        if !goes_on {
            let _ = self.take_close_asked();
            self.window
                .window
                .note("BT_PUT_AWAY the window stayed in full screen; the close it held is dropped");
        }
        goes_on
    }

    /// **Store the reader's answer about `Keep running when closed`** (0.4.10 plan row 87, part
    /// 87d): the row's press, an import and a hand edit of `settings.json` all come here.
    ///
    /// Nothing waits for a restart: the close reads the loaded settings each time it is asked
    /// (`FolioApp::the_close_keeps_the_run`), so the next close already answers the new way.
    ///
    /// **Off brings every put-away window back** (R8 of T-TRAY-87D) on the loop's next turn, and
    /// nothing here asks for it: the notification-area icon's look at the switch
    /// (`FolioApp::settle_tray`, part 87b) reads the stored Off, brings a put-away window back
    /// through the one door and then takes the icon down (one road, ruled 2026-11-19). Off is the
    /// old behaviour exactly, and no window is left hidden with its icon gone.
    pub(crate) fn apply_close_keeps_running(&mut self, enabled: bool) {
        let mut settings = self.app.settings_store.loaded().clone();
        settings.close_keeps_running = enabled;
        self.app.settings_store.store(settings);
    }

    /// **A close that reached this window while it is put away, ignored**
    /// (`CloseFate::AlreadyAway`, review P1-2): the request's record is spent, and the once-a-run note names the road it came
    /// by, so the tool that closes every top-level window it finds is named by what it sent.
    pub(crate) fn ignore_the_close_while_away(&mut self) {
        let asked = self
            .take_close_asked()
            .unwrap_or(crate::exit_diagnostics::CloseAsked::UNMARKED);
        crate::a_close_reached_a_put_away_window(asked.road_said());
    }

    /// **Bring a put-away window back on the glass** (0.4.10 plan row 87, part 87a; R10, R13): the
    /// window's half of `FolioApp::bring_the_window_back`, the one door every road back takes.
    ///
    /// [`Self::put_the_window_on_the_glass`] — written re-entrant for the summoned terminal, so a
    /// second show is a statement of fact and not a step — with the window as it was: maximized if
    /// it was put away maximized. `false` for a window that is not put away, which is left alone,
    /// and for one that is closing (review P2-1): a window on its way out is never brought back.
    ///
    /// Before the show, the window is held to a monitor that is there now
    /// ([`Self::hold_the_window_to_a_present_monitor`], review P2-3); after it, the recordings the
    /// put-away paused play again.
    pub(crate) fn bring_the_window_back_on_the_glass(&mut self) -> Result<bool> {
        if !self.window.put_away || self.window.leaving.is_some() {
            return Ok(false);
        }
        self.window.put_away = false;
        // Back on the system's lists of the application's windows (part 87c, R5).
        if let Err(error) = self.window.window.set_listed(true) {
            self.window
                .window
                .note(&format!("BT_PUT_AWAY the window list: {error}"));
        }
        let maximized = self.window.window.is_maximized();
        self.hold_the_window_to_a_present_monitor();
        self.put_the_window_on_the_glass(maximized)?;
        self.window.video.play_again_after_away();
        // And read again on the glass, for the put-away's reason the other way round.
        self.observe_window_place();
        Ok(true)
    }

    /// **A put-away window's rectangle held to a monitor that is there now** (0.4.10 plan row 87,
    /// part 87a, review P2-3): a resident run lives through docking and undocking, and the system
    /// does not move a hidden window off a monitor that has gone.
    ///
    /// The judgement is the layout restore's own, unchanged ([`crate::choose_restored_placement`]
    /// over the monitors the platform names, primary first), asked of the paragraph this window
    /// would write ([`Self::window_snapshot`]) as it comes: its bounds are the window's **normal**
    /// rectangle in every posture — the one it stands at while it is normal, the one it last stood
    /// at normal while it is maximised or minimised, which is the rectangle the restore judges
    /// too. A maximised window's own rectangle is the system's maximised frame, which overhangs
    /// its work area and which the restore never measures (re-review P1-4).
    ///
    /// A rectangle the judgement keeps is left where it is. One it fits or moves (one no monitor
    /// can see forfeits its corner to the primary monitor's, as a restored one does) is put where
    /// it says ([`crate::startup_window_rect`], the restore's own conversion):
    /// - a **normal** window is stood there;
    /// - a **maximised or minimised** one is never stood anywhere: the rectangle is written as the
    ///   one it takes when it is next shown normal, the window left hidden and in its posture
    ///   (`keep_normal_rect_while_hidden`), so that un-maximised, or restored from the taskbar, it
    ///   lands on a monitor that is there.
    ///
    /// Nothing is judged where the platform names no monitor. A refused write is said, and the
    /// window comes back where it is.
    fn hold_the_window_to_a_present_monitor(&mut self) {
        let monitors = self.window.window.monitors_to_restore_on();
        let Some(primary) = monitors.first().copied() else {
            return;
        };
        let paragraph = self.window_snapshot();
        let Some(placement) = crate::choose_restored_placement(&paragraph, &monitors) else {
            return;
        };
        let bounds = paragraph.placement.bounds;
        let kept = placement.position
            == Some(winit::dpi::LogicalPosition::new(
                f64::from(bounds.x),
                f64::from(bounds.y),
            ))
            && placement.size == crate::sane_restored_size(bounds);
        if kept {
            return;
        }
        let scale = self.window.renderer.scale_factor().max(f64::MIN_POSITIVE);
        let primary_corner = {
            let left = crate::physical_px(primary.left, scale);
            let top = crate::physical_px(primary.top, scale);
            bt_platform::WindowRect {
                left,
                top,
                right: left,
                bottom: top,
            }
        };
        let rect = crate::startup_window_rect(Some(placement), primary_corner, scale);
        let normal = !self.window.window.is_iconic() && !self.window.window.is_maximized();
        let written = if normal {
            self.window.window.stand_at(rect)
        } else {
            self.window.window.keep_normal_rect_while_hidden(rect)
        };
        if let Err(error) = written {
            self.window
                .window
                .note(&format!("BT_PUT_AWAY the way back: {error}"));
        }
    }

    /// The three things showing a window does, said once for the two doors that
    /// do it.
    pub(in crate::runtime) fn put_the_window_on_the_glass(
        &mut self,
        maximized: bool,
    ) -> Result<()> {
        self.publish_frame(FrameTrigger {
            occurred_at: Instant::now(),
            source: FrameSource::Expose,
        })?;
        // A hidden surface can either accept the clear or report Occluded. In the latter case
        // redraw() republishes the frame; the second call presents immediately after ShowWindow.
        self.redraw()?;
        // Maximize before the window is shown, not after: `SW_MAXIMIZE` reveals a
        // hidden window itself, so this is one transition into the state the
        // session recorded rather than a normal-sized window that jumps. The
        // normal rectangle set above survives as the placement Windows restores
        // the window to when the user unmaximizes it.
        if maximized {
            self.window.window.set_maximized(true);
        }
        // An owner-thread door (`doors::SetVisible`, whose station the meter enters). A refusal
        // leaves the window hidden and takes the show road's own failure.
        admitted::<doors::SetVisible, _>(|token| {
            owner_door::set_visible(token, &self.window.window, true);
        })?;
        self.window.ime_report.shown(ime_report::now_ms());
        self.window
            .ime_report
            .trace_order(self.window.window.id(), "shown");
        self.window.window_shown = true;
        // Showing a hidden Win32 window can synchronously settle it onto a different monitor.
        // Query Win32 directly: winit's cached scale can race during initial monitor placement.
        self.reconcile_authoritative_dpi("show")?;
        // Force one presentation after ShowWindow so the first-present reconciliation below is a
        // visible startup stage even when the hidden pre-clear already succeeded.
        self.publish_frame(FrameTrigger {
            occurred_at: Instant::now(),
            source: FrameSource::Expose,
        })?;
        self.redraw()
    }

    /// **This window is the one the reader is in now** (§7.59).
    ///
    /// Moved to the back rather than appended, so the list stays a history with
    /// one entry per window instead of a log with one entry per visit: a reader
    /// alternating between two windows all afternoon would otherwise grow a
    /// vector for as long as the process runs.
    ///
    /// **The summoned terminal writes itself down like any other window**, and
    /// is filtered out where the list is *read*
    /// ([`crate::update_job::most_recently_active_window`]) rather than where it is written. One
    /// exclusion, at the one door that cares, is a rule that cannot be half-applied — and the fact
    /// this records is true of it: the reader really was in it.
    pub(crate) fn note_this_window_was_visited(&mut self) {
        let id = self.window.window.id();
        self.app.activated.retain(|visited| *visited != id);
        self.app.activated.push(id);
    }

    /// Open a Recent entry as a new tab — the door Recent and Ctrl+Shift+T share.
    ///
    /// Index 0 is "the one I just closed", which is the whole of what undo-close
    /// is: not a separate store, just the front of this one.
    pub(in crate::runtime) fn reopen_recent(&mut self, index: usize) -> Result<()> {
        let Some(entry) = self.app.recent.take(index) else {
            return Ok(());
        };
        let mut pages = entry.previews;
        let render_physical =
            presentation_physical_size(self.window.renderer.presentation_geometry());
        let wake = &self.window.pty_wake;
        let id = self.app.tab_ids.mint();
        // **The one seat the entry names, whichever of the three shapes it is**
        // (§7.1.6h). Everything after this point is shape-blind: the pages, the
        // pins, the `create_tab_state` call and the pin ruling are the same three
        // dozen lines for a shell, a folder and a file, which is the whole reason
        // the shapes are resolved into a seat here rather than into three copies
        // of this function.
        //
        // The `Term` arm used to be the only one, with a `return` under it whose
        // note read "a files place has no shell to start; the pane that would
        // host it is T5's". T5 landed.
        let (mut seats, manual_name, leaf_seed, files) = match entry.seed {
            seed::Seed::Term {
                profile_id,
                cwd,
                manual_name,
            } => {
                let seats = seats::Seats::lone_terminal();
                let leaves =
                    BTreeMap::from([(seats.identity(), recent_term_leaf_seed(&profile_id, cwd))]);
                (seats, manual_name, leaves, BTreeMap::new())
            }
            // A folder tab comes back as the column it was, rooted where it was
            // rooted, at the width a fresh column gets: the vault stores a place
            // and not a layout (§7.1.4), so a remembered width would be the one
            // promise Recent has always declined to make.
            seed::Seed::Files { root } => {
                let (seats, seat) = seats::Seats::lone_seat(
                    &bt_layout::Seat::new(bt_layout::SeatId(1), bt_layout::SeatKind::Files)
                        .with_fixed_extent(bt_layout::FILES_W),
                );
                let files = BTreeMap::from([(
                    seat,
                    seats::FilesLeafState {
                        root,
                        ..seats::FilesLeafState::default()
                    },
                )]);
                (seats, None, BTreeMap::new(), files)
            }
            // And a file tab as the preview it was, on the file it was on.
            //
            // **The seed's path replaces the page list rather than joining it.**
            // The two say the same thing — `preview_pages` reads the tab's
            // preview panes, and a file tab has exactly the one — so appending
            // would reopen a tab with the same file on two panes. The *seed* is
            // the authority because it is what identifies the tab; `previews` is
            // a list of what its panes were showing, which for this shape is a
            // longer way of saying the same word.
            seed::Seed::Preview { path, source } => {
                let (seats, _) = seats::Seats::lone_seat(&bt_layout::Seat::new(
                    bt_layout::SeatId(1),
                    bt_layout::SeatKind::Preview,
                ));
                pages = vec![match source {
                    bt_persist::PreviewSourceV1::File => bt_persist::RecentPreviewV1::File(path),
                    bt_persist::PreviewSourceV1::Url => {
                        bt_persist::RecentPreviewV1::Page { url: path }
                    }
                }];
                (seats, None, BTreeMap::new(), BTreeMap::new())
            }
            // **A window comes back as a window, not as a tab** (multiwindow
            // slice D, ruling ②), so this is the one shape that leaves by
            // another door. Recorded rather than opened, for
            // [`App::pending_new_windows`]'s standing reason — opening a window
            // needs the `ActiveEventLoop`, which a `Runtime` has never held —
            // and the tabs are handed over in the *file's* vocabulary, so that
            // the window is revived by `revive_plan`: the one function a pinned
            // tab at launch, a Restore, a Recent row and Ctrl+Shift+T all
            // already go through.
            seed::Seed::Window { seeds } => {
                let tabs = seeds.iter().map(seeded_tab).collect();
                let id = self.window.window.id();
                self.app
                    .pending_new_windows
                    .push(NewWindowPlan::revived(id, tabs));
                self.mark_session_dirty(Instant::now());
                return Ok(());
            }
        };
        // **The pages come back beside the shell** (裁决 10). Each one lands
        // through the same `add_preview` an open goes through, so the address
        // rule (§7.1.3's far-right seat) is the rule and not a second copy of it
        // — and each pane but the last is pinned on the way past, because a
        // pinned pane is what stops the next file reusing the seat instead of
        // opening beside it (P95). The tab therefore comes back with as many
        // preview panes as it was closed with, and with exactly one of them
        // still the reuse target, which is the arrangement §7.1.3 requires of
        // any tab at rest.
        //
        // Pins are not read back from the entry because they were never written
        // there: Recent restores the places you were, not a layout.
        //
        // **A preview seat the shape already stood up is used before a new one is
        // added** (§7.1.6h). A file tab arrives here holding exactly the pane its
        // page belongs on; calling `add_preview` for it would open a second pane
        // beside the empty one and leave the tab showing its file in the wrong
        // half of itself. Every other shape arrives with no preview seat at all,
        // so the list is empty and the loop is the loop it always was.
        let metrics = self.seat_metrics();
        let mut standing: std::collections::VecDeque<SeatId> =
            seats.preview_seats().into_iter().collect();
        let mut preview_cur: BTreeMap<SeatId, preview::PreviewSource> = BTreeMap::new();
        for (page, is_last) in pages
            .iter()
            .enumerate()
            .map(|(i, page)| (page, i + 1 == pages.len()))
        {
            let seat = match standing.pop_front() {
                Some(seat) => seat,
                None => match seats.add_preview(&metrics) {
                    Some(seat) => seat,
                    None => break,
                },
            };
            preview_cur.insert(seat, preview_source_of_recent(page));
            if !is_last {
                seats.toggle_preview_lock(seat);
            }
        }
        let preview = PreviewRestore::from_pages(preview_cur);
        let born = LeafView::at(&mut self.app.gpu, &self.window.renderer, TextScale::ACTUAL)?;
        // Read before the call, which lends the registry out of `self.app`.
        let default_profile_id = self.default_profile_id();
        let rail_posture = self.rail_posture();
        let platform_chrome = self.platform_chrome();
        let (tab, _) = create_tab_state(
            id,
            seats,
            born,
            &self.window.renderer,
            render_physical,
            wake,
            &mut self.app.session_registry,
            None,
            &leaf_seed,
            &files,
            &preview,
            TabSeed {
                manual_name,
                // A reopened tab is not pinned: it is coming back because you
                // asked for it now, which is not the same as promising to bring
                // it back every time.
                pinned: false,
                // A new tab owns no launch's environment.
                carried_environment: None,
            },
            &self.app.profile_programs,
            &default_profile_id,
            &self.app.settings_store.loaded().default_profile,
            self.window.size_policy,
            // The posture, for [`Self::resolve_seat_layout`]'s reason.
            rail_posture,
            platform_chrome,
            FormulaSwitches::from_settings(self.app.settings_store.loaded()),
            scrollback_quota(self.app.settings_store.loaded().scrollback_lines),
            self.app.settings_store.loaded().line_wrapping,
        )?;
        // Appended, which keeps the pinned run intact without a re-sort: a new
        // unpinned tab belongs at the end by construction.
        self.window.tabs.push(tab);
        self.request_revived_previews(self.window.tabs.len() - 1);
        self.revive_web_pages(self.window.tabs.len() - 1)?;
        self.apply_window_min_inner_size()?;
        self.activate_tab(self.window.tabs.len() - 1, true)
    }

    /// Answer the restore prompt.
    ///
    /// Restoring **appends** — the pinned tabs are already standing and are not
    /// up for discussion (mock-up 7492-7496). Declining keeps whatever you are
    /// looking at, which is why the button says "No thanks" rather than "Start
    /// fresh": fresh is already on the screen.
    ///
    /// Declining is not discarding. The tabs you did not take back go into the
    /// vault, so the door you did not walk through is still there — Ctrl+Shift+T
    /// and the Recent list can both still reach them. Nothing a user had open is
    /// ever dropped on the floor by a single click.
    pub(crate) fn answer_restore(&mut self, restore: bool) -> Result<()> {
        let pending = std::mem::take(&mut self.window.pending_restore);
        if pending.is_empty() {
            return Ok(());
        }
        if !restore {
            let now = SystemTime::now();
            for tab in &pending {
                if let Some(leaf) = first_term_leaf(&tab.root) {
                    self.app.recent.record(
                        seed::Seed::Term {
                            profile_id: leaf.profile_id.clone(),
                            cwd: leaf.cwd.clone(),
                            manual_name: leaf.manual_name.clone(),
                        },
                        // Declining is not discarding, so the entry has to carry
                        // everything taking the tab back would have brought —
                        // including the page it was showing (裁决 10).
                        persisted_preview_pages(tab),
                        now,
                    );
                }
            }
            self.mark_session_dirty(Instant::now());
            return Ok(());
        }
        let render_physical =
            presentation_physical_size(self.window.renderer.presentation_geometry());
        // The placeholder existed only because we had no answer; now we do. It
        // goes only if it is untouched — a shell you have already typed into is
        // yours, not scaffolding.
        let placeholder = self.window.placeholder_tab.take();
        let first_revived = self.window.tabs.len();
        for tab in &pending {
            // **And so do the tabs the reader asked back** (row 195): the card is their "yes".
            let (seats, seed, leaves, files, preview) = revive_plan_with(
                tab,
                agent_resume::Restore::of_this_run(self.app.settings_store.loaded()),
            );
            let wake = &self.window.pty_wake;
            let id = self.app.tab_ids.mint();
            let born = LeafView::at(&mut self.app.gpu, &self.window.renderer, TextScale::ACTUAL)?;
            // Read before the call, which lends the registry out of `self.app`.
            let default_profile_id = self.default_profile_id();
            let rail_posture = self.rail_posture();
            let platform_chrome = self.platform_chrome();
            let (revived, _) = create_tab_state(
                id,
                seats,
                born,
                &self.window.renderer,
                render_physical,
                wake,
                &mut self.app.session_registry,
                None,
                &leaves,
                &files,
                &preview,
                seed,
                &self.app.profile_programs,
                &default_profile_id,
                &self.app.settings_store.loaded().default_profile,
                self.window.size_policy,
                // The posture, for [`Self::resolve_seat_layout`]'s reason.
                rail_posture,
                platform_chrome,
                FormulaSwitches::from_settings(self.app.settings_store.loaded()),
                scrollback_quota(self.app.settings_store.loaded().scrollback_lines),
                self.app.settings_store.loaded().line_wrapping,
            )?;
            self.window.tabs.push(revived);
            self.request_revived_previews(self.window.tabs.len() - 1);
            self.revive_web_pages(self.window.tabs.len() - 1)?;
        }
        if let Some(placeholder) = placeholder
            && self.window.tabs.len() > 1
            && let Some(index) = self
                .window
                .tabs
                .iter()
                .position(|tab| tab.id == placeholder)
        {
            let mut removed = self.window.tabs.remove(index);
            // **The fifth road that ends a pane** ([`end_leaves_of`]). The
            // launch placeholder holds a real shell, which can have asked for
            // attention before the first keystroke would have kept it — so its
            // place is given up before its shell is retired, like every other
            // road's. Every leaf and not the focused one: the same leak
            // `close_tab` carried, and asking for all of them stops this being
            // the copy that is still wrong the day a placeholder holds two.
            let (active, place) = (self.window.active_tab, self.window.place());
            let moving = self.cargo_in_flight();
            end_leaves_of(
                [(index, &mut removed)],
                &mut self.app.session_registry,
                None,
                moving.as_ref(),
                |index| notify::desktop_reach(index == active, place),
                &mut self.window.attention_next_place,
                Instant::now(),
                attention_trace::global(),
            );
        }
        self.apply_window_min_inner_size()?;
        let landing = first_revived.saturating_sub(usize::from(placeholder.is_some()));
        self.activate_tab(landing.min(self.window.tabs.len() - 1), true)
    }

    /// Answer the prompt and put it away.
    ///
    /// **The answer is recorded rather than spent** (multiwindow slice D). One
    /// press has to reach every open window and open the windows that are not
    /// open yet, and a `Runtime` is one window by construction — so it goes where
    /// the other two things a window can ask of the process go, and the loop's
    /// door spends it. `App::pending_new_windows`'s shape, for its reason.
    pub(in crate::runtime) fn answer_restore_prompt(
        &mut self,
        answer: restore::RestoreAnswer,
    ) -> Result<()> {
        self.window.restore_prompt.close();
        self.app.pending_restore_answer = Some(answer == restore::RestoreAnswer::Restore);
        if self.refresh_chrome() {
            self.present_chrome_change()?;
        }
        Ok(())
    }

    /// **The accent ring another window's menu is pointing at** (B9, user
    /// ruling 2026-08-25), or nothing when no menu is pointing here.
    ///
    /// A window with no name of its own cannot be picked out of a list by its
    /// words alone, so the list says which one it means by marking the window
    /// itself — the same answer the drop overlay gives about a rectangle, in the
    /// same accent and drawn by the same halo, one container up.
    ///
    /// **Inside the frame and not around it.** The ring this window can draw is
    /// the one it owns pixels for; a mark outside the client area would be a
    /// mark the compositor never asked for. So it stands on the inner edge,
    /// which is where every other ring in this build stands (a selected tree
    /// row, a focused card).
    pub(in crate::runtime) fn window_ring_layer(&self) -> Vec<marks::OverlayLayer> {
        if self.app.window_ring != Some(self.window_id()) {
            return Vec::new();
        }
        let scale = self.window.renderer.scale_factor() as f32;
        let (width, height) = self.window.renderer.presentation_geometry().swapchain_size;
        let (width, height) = (width as f32, height as f32);
        if width <= 0.0 || height <= 0.0 {
            return Vec::new();
        }
        let stroke = (bt_render::DOCK_PREVIEW_BORDER_LOGICAL_PX * scale)
            .round()
            .max(1.0);
        let radius = bt_render::DOCK_PREVIEW_RADIUS_LOGICAL_PX * scale;
        let inner = [stroke, stroke, width - stroke, height - stroke];
        if inner[2] <= inner[0] || inner[3] <= inner[1] {
            return Vec::new();
        }
        let alpha = f32::from(bt_render::DOCK_SHIFT_BORDER_ALPHA) / 255.0;
        let quads = bt_render::rounded_overlay_halo(
            inner,
            (radius - stroke).max(0.0),
            stroke,
            bt_render::chrome_palette().accent,
            alpha,
        );
        if quads.is_empty() {
            return Vec::new();
        }
        vec![marks::OverlayLayer {
            quads,
            ..Default::default()
        }]
    }

    /// Ask the OS for the work area of the display this window is on.
    ///
    /// tiny-window §4.4: a query that fails leaves the last successful answer in
    /// place, because the work area rarely changes between two queries and
    /// reusing the old number is more honest than inventing one. Having never
    /// succeeded is a different state with a different answer — no minimum at
    /// all, rather than a guess that could lock the user's window.
    pub(in crate::runtime) fn refresh_work_area(&mut self) {
        let Some(rect) = self.window.window.work_area() else {
            return;
        };
        let scale = self.window.renderer.scale_factor().max(f64::MIN_POSITIVE);
        let width = ((rect.right - rect.left).max(0) as f64 / scale).round() as i64;
        let height = ((rect.bottom - rect.top).max(0) as f64 / scale).round() as i64;
        self.window.work_area = WorkAreaHint::Known(bt_layout::LogicalSize::px(width, height));
    }

    /// Hand the OS the technical floor — one pane, whatever the tabs contain.
    ///
    /// **User ruling 2026-08-08.** This used to hand over the largest minimum any tab tree needed,
    /// so a single four-column tab decided how narrow the user's window was allowed to be, for
    /// every tab, forever. That aggregate is gone: it was law aimed at the wrong party. The layout
    /// needs it named have not been repealed, they are enforced where the *program* lays out
    /// (`SizePolicy::Lawful`), and the window is left to the hand that owns it.
    ///
    /// What is left is the floor below which this program does not run — one terminal leaf, the
    /// same constant `sane_restored_size` refuses a saved rectangle under. It is the same for every
    /// tab, which is why there is no aggregate any more rather than an aggregate of one value:
    /// activation cannot alternate a constraint that does not vary.
    ///
    /// The constraint goes to the frame rather than to `Window::set_min_inner_size`: winit 0.30
    /// implements that setter by re-requesting the current inner size, and re-requesting runs
    /// `AdjustWindowRectExForDpi`, which adds a native frame margin this self-drawn window does
    /// not wear. Every call grew the window by that margin. `CustomWindowFrame` states the same
    /// minimum through `WM_GETMINMAXINFO` instead, which asks for no resize at all.
    pub(crate) fn apply_window_min_inner_size(&mut self) -> Result<()> {
        let metrics = self.seat_metrics();
        let floor = self.seats.min_inner_size(&metrics, self.window.work_area);
        let minimum = (
            floor.width.floor_px().max(1),
            floor.height.floor_px().max(1),
        );
        if !window_minimum_changed(&mut self.window.window_min_inner_size, minimum) {
            return Ok(());
        }
        self.window
            .custom_window_frame
            .set_min_client_size(Some((minimum.0.max(0) as u32, minimum.1.max(0) as u32)))
            .map_err(|error| anyhow!(error))
            .context("apply the window's minimum client size")
    }

    /// The durable form of everything **this window** would want back after a
    /// restart. Layout *intent* only (L11): no rectangle, no cols/rows, no DPI
    /// of a seat — those are all recomputed by the next `solve`.
    ///
    /// One window's paragraph of the document and not the document (multiwindow
    /// slice D). What is here is what schema v9 moved inside `windows[]`, which
    /// is `docs/DESIGN.md` §2.4's own question asked about durability: the
    /// rectangle, the rail's resting shape, the tabs and which one was on top.
    /// The theme, the cursor and the vault are the *process's* and are written by
    /// [`App::session_document`], once, over every window's answer to this.
    pub(crate) fn window_snapshot(&self) -> SessionWindowV1 {
        // **Asked once for the paragraph**, because three things below read it and
        // one of them is a per-tab decision: which caption run this window wears is
        // not the question here, but which *kind* of window this is decides its
        // `quake` flag, its arranged rectangles, and whether a pinned tab writes
        // down the line it last ran (§7.54e ④).
        let is_quake = self.is_quake_window();
        let previous = self.app.window_picture(self.window.window.id());
        let scale = self.window.renderer.scale_factor().max(f64::MIN_POSITIVE);
        let posture = if self.window.window.is_iconic() {
            WindowPosture::Minimized
        } else if self.window.window.is_maximized() {
            WindowPosture::Maximized
        } else {
            WindowPosture::Normal
        };
        // The window's *outer* rect, which the self-drawn frame has made the same
        // rectangle as its client area — the one thing `startup_window_rect` can
        // hand back to Win32 without anything in between adjusting it.
        //
        // Measured only while the window is normal, because that is the only
        // posture whose rectangle is the user's; `recorded_window_placement`
        // states what the other two record instead.
        let measured = (posture == WindowPosture::Normal)
            .then(|| self.window.window.outer_rect())
            .flatten()
            .map(|rect| persisted_window_bounds(rect, scale));
        // What this window last said about itself, which is what the two
        // postures that have no rectangle of their own fall back to. A window
        // that has never said anything falls back to the product's placeholder,
        // which is `recorded_window_placement`'s own contract read with no prior
        // reading to offer it.
        let was = previous
            .map(|window| window.placement.clone())
            .unwrap_or_default();
        let (bounds, maximized) =
            recorded_window_placement(posture, measured, was.bounds, was.maximized);
        let tabs = self
            .window
            .tabs
            .iter()
            .map(|tab| TabV1 {
                // Every terminal leaf is asked about itself, so a tab whose two
                // panes stand in two folders writes two folders — and every
                // files leaf likewise, so a column that was rooted somewhere
                // writes *there* instead of the empty string it used to be
                // flattened to on the way past.
                // **A remembered command line is written for one kind of tab and no
                // other** (§7.54e ④): a pinned tab of the summoned terminal. The
                // pin is the reader saying this tab is a standing thing, and a
                // document that collected the last line every pane in every window
                // ran would be keeping a command history nobody asked it to keep.
                root: tab.seats.to_persisted(
                    &|seat| tab.term_leaf(&self.app.session_registry, seat, is_quake && tab.pinned),
                    &|seat| tab.files_state(seat),
                ),
                pinned: tab.pinned,
                // Positional rather than a stable id: the in-order index is a function of the
                // same tree shape the file carries, so it cannot point outside that tree.
                focused_leaf: format!("leaf-{}", focus_leaf_index(&tab.seats)),
                // And what each preview pane was showing, out of a pool that
                // records its files and never their bodies (P151).
                preview: tab.preview_content(),
            })
            .collect();
        let mut window = SessionWindowV1 {
            placement: WindowStateV1 {
                bounds,
                dpi: self.window.renderer.dpi_milli().get(),
                maximized,
                monitor_id: was.monitor_id,
            },
            tab_layout: session_tab_layout(self.window.rail.layout),
            sidebar_mode: session_sidebar_mode(self.window.rail.mode),
            tabs,
            active_tab: self.window.active_tab as u32,
            // **The one fact about this window that is neither where it is nor
            // what is in it** (§7.54). Its placement above is written like every
            // other window's and is deliberately never read back — a summon
            // computes its rectangle from the monitor the pointer is on, every
            // time. See `quake::Quake::placement`.
            quake: is_quake,
            // **And the rectangles a hand made**, which are the one thing about
            // this window that *is* read back — filed under the display they
            // were made on, so that the objection above stays answered. Empty
            // for every other window, because only this one has them.
            quake_placements: if is_quake {
                self.app.quake.placements()
            } else {
                Vec::new()
            },
        };
        // A question that was never answered is not a "no". Tabs still waiting on
        // the restore prompt go back to the file exactly as they came out of it,
        // so closing the window mid-question asks again next time rather than
        // deciding on the user's behalf (§7.1.4: "未答复计划并回 lastSession,
        // 不得丢失"). They are appended unpinned, which is what they were.
        window
            .tabs
            .extend(self.window.pending_restore.iter().map(|tab| TabV1 {
                pinned: false,
                ..tab.clone()
            }));
        window
    }

    /// Record a meaningful change and start the debounce window (§5.1).
    ///
    /// **From every window, into its own slot** (multiwindow slice D). Slice C
    /// had to turn all but one window away here, because the file held one
    /// window; schema v9 holds them all, so what this does instead is put *this*
    /// window's paragraph where it belongs and hand the assembled document to the
    /// one store. Two windows that both change something in the same frame
    /// therefore produce one write and not two — see [`App::record_window`].
    pub(crate) fn mark_session_dirty(&mut self, now: Instant) {
        let snapshot = self.window_snapshot();
        let id = self.window.window.id();
        self.app.record_window(id, snapshot, now);
    }

    /// **The window's ground, put in force** (§7.1.6c-4b) — the one place the
    /// picture, the fit and the two percentages reach the renderer.
    ///
    /// One function and not four, because they are one value: `set_window_ground`
    /// takes the whole ground and answers `Unchanged` when nothing moved, so a
    /// settings write that touched something else costs no revision and no
    /// repaint. Every caller here (a row, a chooser, startup) goes through this,
    /// which is what keeps "what is stored" and "what is drawn" one reading
    /// rather than four that have to agree.
    ///
    /// **Under a Windows contrast theme, an opaque ground with no picture** (owner ruling
    /// 2026-10-28, row 90 ⑦; [`ground_under_contrast`]). The file keeps what it says, and the
    /// ground it describes is back the moment the theme goes off.
    pub(crate) fn apply_window_ground(&mut self) -> Result<bool> {
        let stored = self.app.settings_store.loaded();
        let ground = bt_render::WindowGround {
            image: self.window.background_picture.clone(),
            fit: match stored.background_fit {
                bt_persist::BackgroundFitV1::Stretch => bt_render::BackgroundFit::Stretch,
                bt_persist::BackgroundFitV1::Fill => bt_render::BackgroundFit::Fill,
                bt_persist::BackgroundFitV1::Tile => bt_render::BackgroundFit::Tile,
            },
            image_opacity: f32::from(stored.background_image_opacity) / 100.0,
            // A machine whose surface is opaque draws an opaque ground whatever
            // the file says. Not a clamp on the stored value — the file keeps
            // what its owner wrote, and moving the profile to a machine that can
            // honour it restores the window they set up.
            alpha: if self.window.translucency_available {
                f32::from(stored.background_opacity) / 100.0
            } else {
                1.0
            },
        };
        let ground = ground_under_contrast(ground, bt_render::high_contrast_in_force().is_some());
        if bt_render::set_window_ground(ground) == bt_render::ThemeChange::Unchanged {
            return Ok(false);
        }
        // The clear colour moved, so the class background brush behind it has to
        // as well — it is what shows in the band a resize opens up, and a window
        // whose ground is half see-through must not flash an opaque rectangle
        // there. `adopt_new_palette` is the same path a scheme change takes, and
        // for the same reason: the ground rides `theme_revision`.
        self.adopt_new_palette()?;
        Ok(true)
    }

    /// **Which canvas this window tells DWM it is wearing** (§7.1.6c-4f
    /// amendment) — and therefore how dark DWM tints the acrylic plate behind
    /// the ground, and what colour it draws the window's one-pixel border.
    ///
    /// Read off `background_rgb()` and not off the settings file, for
    /// `scheme_in_force`'s reason: the answer has to be about the colours the
    /// glass is actually showing. A `BT_BG` override, or a "dark scheme" whose
    /// file happens to name a pale background, both get the plate their own
    /// luma asks for rather than the one their row is called.
    ///
    /// Best-effort and silent about the ordinary case: an old Windows refuses
    /// the attribute and keeps the border it had.
    pub(in crate::runtime) fn apply_window_dark_mode(&mut self) -> Result<()> {
        let Some(dark) = dwm_dark_mode_owed(self.window.dwm_dark_mode, bt_render::background_rgb())
        else {
            return Ok(());
        };
        self.window.dwm_dark_mode = Some(dark);
        if let Err(error) = self.window.window.set_dark_mode(dark) {
            crate::diagnostics::stderr_line(format!("recoverable dark-mode failure: {error}"));
        }
        Ok(())
    }

    /// **Whether something is standing in front of this window that a drop must
    /// not go under** (review 2026-09-17 P1-b).
    ///
    /// The line this draws is the one [`Self::focus_the_pane_a_path_landed_in`]
    /// is the other side of. A files column, a preview and the search capsule
    /// borrow the keyboard and can simply be asked for it back, so a drop takes
    /// it. A quit card, a settings page, the dirty gate, the first-run card, the
    /// PSReadLine invitation, any open menu or popup, the command palette and
    /// the tab-name box are **answered**: they own the keyboard because the
    /// window is waiting for a reply, and the reply is `Enter`.
    ///
    /// So a file let go of over one of them is refused outright rather than
    /// written into whatever terminal happens to be behind it. Three things
    /// would otherwise all be wrong at once: a path typed into a pane the reader
    /// cannot see, a window brought to the front over the card it is asking
    /// about, and — worst — the next `Enter` answering the card instead of
    /// running the command they just built.
    ///
    /// Read off [`Self::keyboard_owner`] rather than from a list of surfaces of
    /// its own, so that a modal added to this window is covered by this the day
    /// it takes the keyboard.
    pub(in crate::runtime) fn a_modal_holds_the_window(&self) -> bool {
        self.keyboard_owner().is_modal()
    }

    /// **Bring this window to the front, because a drop is the reader pointing
    /// at it** (owner's ruling 2026-09-17).
    ///
    /// The two steps [`FolioApp::raise_for_a_launch`] makes for a second start,
    /// from the window's own side and for the same reason: un-minimise first,
    /// because a foreground call on an iconified window brings it forward on
    /// some configurations without restoring it, and then the one platform door
    /// that actually takes the keyboard.
    ///
    /// **This is not focus stealing, and the gesture is why.** A file let go of
    /// over this window is the reader saying "this one, here" with their hand;
    /// answering it by typing a path into a window that stays behind the one
    /// they dragged from is the drop half-honoured. It happens on no other road:
    /// a clipboard paste is made *in* this window and an internal drag never
    /// left it.
    ///
    /// `bt_platform::hotkey::give_foreground_to` and not winit's
    /// `focus_window()`, because only one of the two is enough on macOS:
    /// `makeKeyAndOrderFront:` raises a window inside its own application, and
    /// the call there pairs it with `-[NSApplication activate]` so the
    /// application itself becomes the frontmost one. On Windows it is the
    /// foreground-lock dance with the answer read back. **Failure is silent to
    /// the reader and one line in the log**, which is that door's own rule:
    /// there is nothing a person can do about a foreground lock, and the path is
    /// on the command line either way.
    pub(in crate::runtime) fn bring_this_window_forward(&mut self) {
        if let Err(error) = crate::bring_owned_window_forward(&self.window.window) {
            crate::diagnostics::stderr_line(format!("BT_DROP {error}"));
        }
    }

    /// **This window, as a worker addresses it.**
    ///
    /// The outer half of every address on the four decoration lanes. See
    /// [`ShellAddress`] for why a `TabId` is not enough on its own: the counters
    /// that mint the inner halves start again in every window, and the channels
    /// the answers come home on are the application's.
    pub(crate) fn window_id(&self) -> WindowId {
        self.window.window.id()
    }

    /// Put the question, and report what putting it came to.
    ///
    /// [`restore::GateRaise::Raised`] means the gate is now up and the caller
    /// must stop — which is the whole protocol: a gate is not a callback, it is
    /// a *pause*, and the verb that was interrupted is re-run from the top once
    /// it is answered ([`Self::answer_dirty_gate`] takes the request off the gate
    /// *before* it re-runs anything, so the re-run finds the gate free).
    ///
    /// **A gate that is already up answers [`restore::GateRaise::Busy`], and busy
    /// never lets the caller go on** (ticket 58). It used to answer `false`, the
    /// word for "nothing to ask", so an OS close requested while a tab's close
    /// was still being asked about shut the window and dropped the buffer the
    /// question was about. Only [`restore::GateRaise::NothingToAsk`] authorises
    /// the verb ([`restore::GateRaise::proceeds`]).
    pub(crate) fn raise_dirty_gate(
        &mut self,
        request: restore::GateRequest,
    ) -> Result<restore::GateRaise> {
        let window = &mut *self.window;
        let raised = raise_dirty_gate_over(
            &mut window.dirty_gate,
            &window.tabs,
            window.active_tab,
            request,
        );
        if raised == restore::GateRaise::Raised && self.refresh_overlay() {
            self.present_chrome_change()?;
        }
        Ok(raised)
    }

    /// **Put a question whose verb only the answer performs** — the git
    /// requests, where the gate stands in front of the write rather than behind
    /// an interrupted verb, so the confirmed answer in [`Self::answer_dirty_gate`]
    /// is where the repository is asked.
    ///
    /// Nothing is done here whatever the gate says: raised, the reader is asked;
    /// busy, the reader is already being asked about something else and this
    /// press is dropped (ticket 58). Every git request names what it is about
    /// ([`dirty_gate_names`]), so it is never nothing to ask.
    pub(in crate::runtime) fn ask_before_the_verb(
        &mut self,
        request: restore::GateRequest,
    ) -> Result<()> {
        let _raised_or_busy = self.raise_dirty_gate(request)?;
        Ok(())
    }

    /// Spend the answer.
    ///
    /// **Discard empties the pool first and then re-runs the verb**, in that
    /// order and never the other: the gate raises itself off the pool, so a
    /// re-run against a pool still holding dirty buffers would put the same
    /// question again forever.
    pub(in crate::runtime) fn answer_dirty_gate(
        &mut self,
        answer: restore::GateAnswer,
    ) -> Result<()> {
        let Some(request) = self.window.dirty_gate.take() else {
            return Ok(());
        };
        if self.refresh_overlay() {
            self.present_chrome_change()?;
        }
        match (request, answer) {
            // **The two exits answer all three buttons in one place**
            // ([`Self::answer_exit`]): a window's own shut, and the run's end
            // asked in the summoned terminal, whose confirmed answer re-runs the
            // close of the ordinary window that ends it.
            (restore::GateRequest::Shut, answer) => self.answer_exit(self.window_id(), answer),
            (restore::GateRequest::ShutWithTheRun(closing), answer) => {
                self.answer_exit(closing, answer)
            }
            // "取消不关" — nothing happens, and nothing is lost. The one answer a
            // gate must be able to give.
            (_, restore::GateAnswer::Cancel) => Ok(()),
            // Only an exit offers `Save all` (`GateRequest::offers_save`), so from
            // here the answer goes through with the request: the button that
            // would send any of these down a save is not drawn.
            (restore::GateRequest::ClosePane(seat), _) => {
                // The pool is the tab's, so emptying it leaves *every* surface
                // naming a buffer that is gone — the view each of them was on has
                // to be filed and let go, not only the pane being closed.
                self.preview_pool.clear();
                for surface in self.preview_surfaces() {
                    self.clear_preview_view(surface);
                }
                self.close_pane(seat)
            }
            (restore::GateRequest::CloseTab(index), _) => {
                if let Some(tab) = self.window.tabs.get_mut(index) {
                    tab.preview_pool.clear();
                }
                self.close_tab(index)
            }
            // The one request whose confirmed verb is not a re-run of something
            // that was interrupted: nothing was in flight, because the gate is in
            // front of the write rather than behind it. So this is where the
            // question is actually asked of the repository (R13's pessimism
            // starts one line later, when the row dims).
            (
                restore::GateRequest::GitDiscard {
                    origin,
                    path,
                    untracked,
                },
                _,
            ) => {
                let verb = if untracked {
                    git::GitWriteVerb::DiscardUntracked
                } else {
                    git::GitWriteVerb::Discard
                };
                self.issue_git_write(&origin, verb, vec![path])
            }
            // **The two ref deletions** (v2 ④), keyed by root rather than by
            // seat: the surface that asked may have gone while the gate stood,
            // and either surface on this repository can carry the write — every
            // cache on it re-reads when the receipt lands
            // ([`git::GitWriteVerb::moves_refs`]).
            (restore::GateRequest::GitDeleteBranch { root, name }, _) => {
                let Some(origin) = self.git_origin_for_root(&root) else {
                    return Ok(());
                };
                self.issue_git_write(
                    &origin,
                    git::GitWriteVerb::DeleteBranch { name },
                    Vec::new(),
                )
            }
            (restore::GateRequest::GitDeleteTag { root, name }, _) => {
                let Some(origin) = self.git_origin_for_root(&root) else {
                    return Ok(());
                };
                self.issue_git_write(&origin, git::GitWriteVerb::DeleteTag { name }, Vec::new())
            }
            // **The detaching checkout**, on the two deletions' own shape: the
            // gate stands in front of the verb rather than behind it, so this is
            // where the repository is actually asked.
            (
                restore::GateRequest::GitCheckout {
                    root, target, kind, ..
                },
                _,
            ) => {
                let Some(origin) = self.git_origin_for_root(&root) else {
                    return Ok(());
                };
                self.checkout_at(&origin, target, kind)
            }
            // The gate stands *in front of* this one too (`GitDiscard`'s shape),
            // so the confirmed answer is the deletion itself rather than a re-run
            // of something that was interrupted.
            (restore::GateRequest::ClearScrollback(seat), _) => self.clear_pane_scrollback(seat),
        }
    }

    /// **Spend an answer to one of the two exits**, whose confirmed verb is the
    /// close of `closes` — this window for its own shut, the run's last ordinary
    /// window for the run's end asked in the summoned terminal
    /// (T-SUMMON-DIRTY-PREVIEW).
    ///
    /// **`Save all` writes first and closes only if all of it landed** (B1,
    /// user ruling 2026-08-25), which is [`quit::Quit::saved`]'s own rule one
    /// surface down and for its reason: a shut that closed the window after a
    /// half-finished save would take the half that is still only in memory
    /// with it. The failures are named on their own pane as their answers come
    /// back, and on the window's card; the window stays, so the reader can see
    /// them there.
    ///
    /// **`Discard` drops only the dirty buffers**: every tab is about to be
    /// written to `session.json`, and its pool goes with it as the list of files
    /// the switcher will list next launch (`TabState::preview_content`) —
    /// measured on the real machine, where emptying it wrote `"pool": []` and a
    /// three-file history came back empty. See [`answer_an_exit_over`],
    /// which is the whole of this but the write.
    ///
    /// The close is the one verb this does not own: it is the event loop's, and
    /// it is re-requested ([`crate::WindowRuntime::window_close_requested`]) rather than
    /// performed here so that everything else a close does still happens in the
    /// order it always did — and, for the run's end, so that `Cancel` leaves the
    /// ordinary window open and the summoned terminal never stands alone.
    ///
    /// **`Save all` hands every save to the storage worker and waits** (S-6b):
    /// the window thread writes nothing ([`Self::save_and_wait`]); the shut is
    /// held across turns until the saves have answered, and goes only if all of
    /// them landed.
    fn answer_exit(&mut self, closes: WindowId, answer: restore::GateAnswer) -> Result<()> {
        if answer == restore::GateAnswer::Save {
            return self.save_and_wait(closes);
        }
        self.window.window_close_requested =
            answer_an_exit_over(&mut self.window.tabs, closes, answer, false);
        Ok(())
    }

    /// **`Save all`, answered on an exit's question** (S-6b): the open editor
    /// committed as Enter commits it, then every dirty buffer's save handed to
    /// the storage worker ([`Self::save_every_dirty_preview`]), and the shut
    /// held while they are on their way ([`restore::CloseWait`] with `saving`).
    /// A save refused at the hand-over is said on the pane that shows its file,
    /// now; the wait finds it unsaved and the window stays.
    fn save_and_wait(&mut self, closes: WindowId) -> Result<()> {
        let awaited = self.hand_over_every_save()?;
        let now = Instant::now();
        let request = if closes == self.window_id() {
            restore::GateRequest::Shut
        } else {
            restore::GateRequest::ShutWithTheRun(closes)
        };
        self.window.dirty_gate.wait(restore::CloseWait {
            request,
            tab: None,
            awaited,
            until: now + restore::CLOSE_WAITS_FOR_A_SAVE,
            saving: true,
        });
        Ok(())
    }

    /// **Every save this window owes, handed to the storage worker** — `Save all` on a
    /// shut's question (S-6b) and this window's half of the quit's `Save` (S-6c): the open
    /// editor committed as Enter commits it, then every dirty buffer's save handed over as
    /// a press hands it ([`Self::save_every_dirty_preview`]; the window thread writes
    /// nothing), the panes repainted. Answers every buffer a close of this window would
    /// lose something of, as each stands now ([`preview::PreviewPool::close_awaited`]):
    /// what the wait that follows waits for.
    pub(crate) fn hand_over_every_save(&mut self) -> Result<Vec<preview::Awaited>> {
        if self.uncommitted_edit_name().is_some() {
            self.finish_rename(RenameExit::Blur)?;
        }
        let handed = self.save_every_dirty_preview();
        self.repaint_preview()?;
        Ok(handed.awaited)
    }

    /// **A close waiting for its saves, looked at again** (S-6b) — on every turn
    /// of the loop while one waits (`FolioApp::settle_close_waits`), which the
    /// saves' answers wake (`DocumentsAnswered`) and its bound
    /// ([`restore::DirtyGate::waits_until`]) ends.
    ///
    /// | what the wait finds ([`preview::AtTheClose`]) | what happens |
    /// |---|---|
    /// | a body edited (or reloaded) since the close was asked | withdrawn: nothing happens, and the next close asks again |
    /// | a save still on its way, before the bound | the close goes on waiting |
    /// | a save still on its way, at the bound | the question, as it always was, with the line saying a save is still on its way |
    /// | a conflict the pane says | withdrawn: the pane stays, saying the conflict |
    /// | every buffer saved | the close re-run from the top: nothing to ask, so it closes |
    /// | a save that did not land — refused, failed on, the worker gone | the close re-run from the top: it asks, the pane having said why once |
    ///
    /// The shut's own `Save all` (`saving`) decides on the same findings: every
    /// buffer saved re-requests the close; one that did not land, or a conflict,
    /// keeps the window and names them on its card, as the synchronous save
    /// always did; at the bound the question is put again, saying a save is
    /// still on its way. A pane's close is re-run only while its tab is still
    /// the one in front, a tab's only while that tab stands — otherwise the
    /// close is withdrawn. What the loop itself must re-run — a window's shut,
    /// or the run's end — is answered for it to do.
    pub(crate) fn settle_close_wait(&mut self, now: Instant) -> Result<AfterTheWait> {
        // Taken while it is looked at, and put back if it goes on waiting: every
        // other road out of here is the wait's end.
        let Some(wait) = self.window.dirty_gate.take_wait() else {
            return Ok(AfterTheWait::Nothing);
        };
        let found = what_a_close_wait_found(&self.window.tabs, &wait);
        let finds = |what: preview::AtTheClose| found.iter().any(|(_, at)| *at == what);
        let stands = restore::SavesFound::of(&found, now, wait.until);
        match stands {
            restore::SavesFound::Edited => return Ok(AfterTheWait::Nothing),
            restore::SavesFound::OnTheirWay => {
                self.window.dirty_gate.wait(wait);
                return Ok(AfterTheWait::Nothing);
            }
            restore::SavesFound::PastTheBound | restore::SavesFound::Answered => {}
        }
        let Some(request) = self.close_as_it_stands(&wait) else {
            return Ok(AfterTheWait::Nothing);
        };
        if stands == restore::SavesFound::PastTheBound {
            self.window.dirty_gate.open_after_the_wait(request);
            if self.refresh_overlay() {
                self.present_chrome_change()?;
            }
            return Ok(AfterTheWait::Nothing);
        }
        if wait.saving {
            let unsaved: Vec<String> = found
                .into_iter()
                .filter(|(_, at)| *at != preview::AtTheClose::Saved)
                .map(|(name, _)| name)
                .collect();
            // **Every save landed, and something a close would lose is still
            // here** (round 3): a body undone since its save, which the landing
            // left in no file. The shut is re-run from the top and asks about it,
            // as any close does; closing here would lose it unasked.
            let still_losing = self
                .window
                .tabs
                .iter()
                .any(|tab| tab.preview_pool.close_names().next().is_some());
            if unsaved.is_empty() && still_losing {
                return Ok(match request {
                    restore::GateRequest::ShutWithTheRun(closing) => {
                        AfterTheWait::EndTheRunWith(closing)
                    }
                    _ => AfterTheWait::Shut,
                });
            }
            let closes = match request {
                restore::GateRequest::ShutWithTheRun(closing) => closing,
                _ => self.window_id(),
            };
            self.window.window_close_requested = answer_an_exit_over(
                &mut self.window.tabs,
                closes,
                restore::GateAnswer::Save,
                unsaved.is_empty(),
            );
            if unsaved.is_empty() {
                return Ok(AfterTheWait::Nothing);
            }
            self.toast(
                toast::ToastKind::Error,
                toast::ToastAnchor::Window,
                None,
                i18n::quit_not_saved(&unsaved.join(", ")),
            )?;
            return self.repaint_preview().map(|()| AfterTheWait::Nothing);
        }
        if finds(preview::AtTheClose::Conflict) {
            return Ok(AfterTheWait::Nothing);
        }
        match request {
            restore::GateRequest::ClosePane(seat) => self.close_pane(seat)?,
            restore::GateRequest::CloseTab(index) => self.close_tab(index)?,
            restore::GateRequest::Shut => return Ok(AfterTheWait::Shut),
            restore::GateRequest::ShutWithTheRun(closing) => {
                return Ok(AfterTheWait::EndTheRunWith(closing));
            }
            _ => {}
        }
        Ok(AfterTheWait::Nothing)
    }

    /// **The close a wait holds, as it can be re-run now** — `None` when its
    /// subject has moved: a pane's tab no longer the one in front (the close
    /// reads the tab in front), or a tab no longer in the strip. A tab that only
    /// moved in the strip is closed where it now stands.
    fn close_as_it_stands(&self, wait: &restore::CloseWait) -> Option<restore::GateRequest> {
        match &wait.request {
            restore::GateRequest::ClosePane(seat) => {
                (Some(self.id) == wait.tab).then_some(restore::GateRequest::ClosePane(*seat))
            }
            restore::GateRequest::CloseTab(_) => self
                .window
                .tabs
                .iter()
                .position(|tab| Some(tab.id) == wait.tab)
                .map(restore::GateRequest::CloseTab),
            other => Some(other.clone()),
        }
    }

    /// **The close an answer re-requested, taken by the event loop** — once: the
    /// request is spent by the taking, so the next event closes nothing.
    pub(crate) fn take_close_request(&mut self) -> Option<WindowId> {
        self.window.window_close_requested.take()
    }

    /// **A close request has reached this window: note which road it came by** (0.4.10 plan row
    /// 103) — the close witness's record of it, taken once, and where the pointer was, named by
    /// this window's own chrome ([`Self::pointer_at_close`]). The wait's re-run of a held close
    /// (`WindowRuntime::close_rerun`) is not a request and keeps the arrival it re-runs;
    /// every other request replaces whatever was held (R7). Nothing is decided here: the gate and
    /// the close go on exactly as before (不当保姆).
    pub(crate) fn note_close_arrival(&mut self) {
        if std::mem::take(&mut self.window.close_rerun) {
            return;
        }
        let arrival = self.window.window.take_close_arrival();
        let pointer = self.pointer_at_close(arrival.map(|arrival| arrival.pointer));
        self.window.close_asked = Some(crate::exit_diagnostics::CloseAsked { arrival, pointer });
    }

    /// **The held close's arrival, spent by the close it belongs to** (0.4.10 plan row 103, R7):
    /// `FolioApp::close` takes it when the close is performed. Every write of
    /// `WindowRuntime::close_asked` is in this module, with [`Self::note_close_arrival`].
    pub(crate) fn take_close_asked(&mut self) -> Option<crate::exit_diagnostics::CloseAsked> {
        self.window.close_asked.take()
    }

    /// **The next `CloseRequested` is (or is not) the wait's re-run of a held close** —
    /// `FolioApp::settle_close_waits` says which before it re-runs one (0.4.10 plan row 103, R7).
    pub(crate) fn mark_close_rerun(&mut self, rerun: bool) {
        self.window.close_rerun = rerun;
    }

    /// **The showing summoned terminal's `×` is a hide, not a close**: the close witness's record
    /// of the request is spent and nothing is held; a wait's re-run brought no record of its own
    /// (0.4.10 plan row 103).
    pub(crate) fn spend_close_arrival(&mut self) {
        if !std::mem::take(&mut self.window.close_rerun) {
            let _ = self.window.window.take_close_arrival();
        }
    }

    /// **What this window is as it closes** (0.4.10 plan row 103): ordinary or the summoned
    /// terminal (`summon`), its id, how many tabs and panes it holds, and the ordinary windows
    /// left when the run goes on.
    pub(crate) fn closed_facts(
        &self,
        summon: Option<WindowId>,
        windows_left: Option<usize>,
    ) -> crate::exit_diagnostics::ClosedFacts {
        let id = self.window.window.id();
        crate::exit_diagnostics::ClosedFacts {
            window: if summon == Some(id) {
                crate::exit_diagnostics::ClosedWindow::Summon
            } else {
                crate::exit_diagnostics::ClosedWindow::Ordinary
            },
            id: u64::from(id),
            tabs: self.window.tabs.len(),
            panes: self
                .window
                .tabs
                .iter()
                .map(|tab| tab.seats.pane_count())
                .sum(),
            windows_left,
        }
    }

    /// **What this window would lose if the process left now**, by name.
    ///
    /// One window's contribution to the summary card's one list. Two classes,
    /// and the boundary between them is *what outlives the quit*:
    ///
    /// * **Dirty preview buffers.** A pool carries paths and never bodies
    ///   (P151), so an edited buffer that is not written back is gone the moment
    ///   the process is — the same fact the shut gate is built on, asked about
    ///   every window instead of this one.
    /// * **An open editor whose draft is an actual edit** — see
    ///   [`Self::uncommitted_edit_name`].
    ///
    /// Every tab's pool and not the active tab's, on the shut gate's own
    /// reasoning: a dirty buffer on a tab nobody is looking at is still a dirty
    /// buffer.
    pub(crate) fn quit_dirty_names(&self) -> Vec<String> {
        self.window
            .tabs
            .iter()
            .flat_map(|tab| {
                let where_ = tab.display_title();
                tab.preview_pool
                    .quit_names()
                    .map(|name| unsaved_line(name, &where_))
                    .collect::<Vec<_>>()
            })
            .chain(self.uncommitted_edit_name())
            .collect()
    }

    /// **What this window's panes are running** (0.4.10 plan row 87, part 87e): every tab's, on
    /// [`Self::quit_dirty_names`]' own reasoning — a command running on a tab nobody is looking at
    /// ends on quit all the same. The one reader is [`crate::running_work`].
    pub(crate) fn window_running_work(&self) -> crate::running_work::RunningWork {
        self.window
            .tabs
            .iter()
            .fold(crate::running_work::RunningWork::NONE, |work, tab| {
                work + tab.tab_running_work()
            })
    }

    /// **What this window's buffers came to under the quit's `Save`, said on its card**
    /// (S-6c; `FolioApp::settle_the_quits_saves`): the buffers whose saves did not land —
    /// refused, failed, met another writer's bytes, or edited since they were handed over —
    /// named as the synchronous save always named them ("Not saved: …"), and the ones still
    /// on their way to the disk when the quit stopped waiting, in their own true words.
    /// One card for each, in this window, because the buffers it names are here; the panes
    /// have said each reason as its answer came back.
    pub(crate) fn say_the_quits_saves(
        &mut self,
        not_saved: &[String],
        on_its_way: &[String],
    ) -> Result<()> {
        if !not_saved.is_empty() {
            self.toast(
                toast::ToastKind::Error,
                toast::ToastAnchor::Window,
                None,
                i18n::quit_not_saved(&not_saved.join(", ")),
            )?;
        }
        if !on_its_way.is_empty() {
            self.toast(
                toast::ToastKind::Error,
                toast::ToastAnchor::Window,
                None,
                i18n::quit_save_on_its_way(&on_its_way.join(", ")),
            )?;
        }
        self.repaint_preview()
    }

    /// **Take this window off the screen and let go of everything it holds**
    /// (slice E2 phase ④).
    ///
    /// [`Self::close_window`]'s second half with its first half deliberately
    /// absent. The picture has been taken and the document is on the disk; a
    /// window that photographed itself again here would be re-recording after the
    /// teardown of the windows before it had already begun — the interleaving
    /// §2.9 exists to forbid — and would hand the store a second document after
    /// the one this quit already judged.
    ///
    /// Hidden rather than dropped, because the loop is still running: the wait
    /// for the browsers to go needs windows to keep turning
    /// ([`Self::advance_retirement`]), and a reader must not be looking at three
    /// dead terminals while it does.
    pub(crate) fn retire_window(&mut self) -> Result<()> {
        self.let_go_of_this_window()
    }

    /// **The other windows, as the submenu names them** (B9, user ruling
    /// 2026-08-25) — in the order they were opened, which is the order the
    /// ordinals count in.
    ///
    /// Read off [`App::windows_open`], which is the directory `FolioApp`
    /// publishes at each turn's head and as each window opens: a `Runtime` is
    /// one window by construction and can
    /// see no other, so the list has to be handed down rather than walked here.
    ///
    /// **This window is not in it.** A pane already in this window has nothing
    /// to move, and a row that did nothing would be a row.
    pub(in crate::runtime) fn other_window_rows(&self) -> Vec<String> {
        let here = self.window.window.id();
        self.app
            .windows_open
            .iter()
            .filter(|open| open.id != here)
            .map(|open| i18n::window_row(open.ordinal, open.tabs))
            .collect()
    }

    /// The same list as ids, in the same order — what a press on row `n` is
    /// about.
    pub(in crate::runtime) fn other_window_ids(&self) -> Vec<WindowId> {
        let here = self.window.window.id();
        self.app
            .windows_open
            .iter()
            .filter(|open| open.id != here)
            .map(|open| open.id)
            .collect()
    }

    /// **Ring the window this menu row is pointing at** (B9, user ruling
    /// 2026-08-25), or take the ring off.
    ///
    /// Written on the application because the window that draws it is not the
    /// window the pointer is in — the whole point of the mark. `FolioApp` spends
    /// it in the same turn (`settle_window_ring`), which is
    /// [`App::pending_new_windows`]'s standing shape and its standing reason.
    pub(in crate::runtime) fn aim_at_window(&mut self, window: Option<WindowId>) {
        self.app.window_ring = window;
    }

    /// One floating window, drawn — dispatched on **who is inside it**.
    ///
    /// The chassis is shared and the two tenants differ only in what fills the
    /// three strips, which is P49's difference table made structural: one branch
    /// per tenant, both handing the same [`float::build`] a [`float::FloatChrome`]
    /// and a body.
    pub(in crate::runtime) fn float_window(
        &mut self,
        id: float::FloatId,
        now: Instant,
    ) -> Option<marks::OverlayLayer> {
        if self
            .window
            .float
            .drawn()
            .find(|win| win.epoch == id)?
            .preview()
            .is_some()
        {
            return self.preview_float_layer(id, now);
        }
        self.files_float_layer(id, now)
    }

    /// **The hand opened somewhere this window does not own** (multiwindow slice
    /// F2).
    ///
    /// Answers whether the release has been taken over. Everything it can do
    /// here it does — J120's settle, so the tab list this payload was travelling
    /// through goes back to the order it was in — and everything it cannot, it
    /// writes down: moving a tab into another window, or opening a window to hold
    /// it, are [`FolioApp`]'s and are spent at the loop's door in this same turn.
    pub(in crate::runtime) fn hand_over_across_windows(&mut self, drag: &Drag) -> Result<bool> {
        let Some(broker) = self.app.drag_broker.as_ref() else {
            return Ok(false);
        };
        // Only the window that is holding the payload may spend the broker's
        // answer. Any other window reaching this line is a button-up that did not
        // belong to this gesture.
        if broker.source != self.window_id() {
            return Ok(false);
        }
        let verdict = broker_verdict(&broker.cargo, &broker.aim);
        // The road's second station ([`Runtime::foreign_strip_landing`] is the
        // first): **what the release decided, and off which aim**. Formatted
        // ahead of the closure because a `Debug` of the aim is real work — the
        // gate's own rule for the handful of stations that must compute a field
        // rather than merely format one ([`mouse_trace::is_on`]).
        let traced_aim = mouse_trace::is_on().then(|| format!("{:?}", broker.aim));
        self.mouse_trace(|| {
            format!(
                "hand_over_across_windows verdict={verdict:?} aim={}",
                traced_aim.unwrap_or_default()
            )
        });
        if verdict == BrokerRelease::Local {
            return Ok(false);
        }
        let cargo = broker.cargo.clone();
        let grip = broker.grip;
        let pointer = broker.pointer;
        let from = self.window_id();
        // The strip goes home first, on every one of these paths. A reorder made
        // on the way to a drop is part of that drop's gesture (J120), and a
        // payload that has left the window entirely must not leave half of one
        // behind in the tab list it walked through.
        self.settle_home(drag);
        let into = match verdict {
            // Over one of our windows, on nothing it offers: J120's clean
            // nothing, and the settle above is the whole of it.
            BrokerRelease::Nothing | BrokerRelease::Local => return Ok(true),
            BrokerRelease::Into { window, landing } => HandoverInto::Window { window, landing },
            BrokerRelease::NewWindow => HandoverInto::NewWindow {
                pointer: (pointer.0.round() as i32, pointer.1.round() as i32),
                grip,
            },
        };
        self.app.pending_handover = Some(DragHandover { cargo, from, into });
        Ok(true)
    }

    /// **Put the platform's own window buttons on the band this window wears**
    /// (T-MAC-LIGHTS x T-MAC-PILL, the owner's rulings of 2026-09-12 read
    /// together).
    ///
    /// The two rulings meet on one number. A window whose tab strip stands in
    /// its bar wears Folio's 40 and the three lights are centred on it; every
    /// layout that puts the tab list down the side wears a header of the
    /// platform's own height instead, and centring the lights on *that* is
    /// exactly where the platform had them. So there is no second rule for the
    /// vertical layouts — there is one rule, and [`seats::window_band_px`] is
    /// the number it is given.
    ///
    /// **A door and not an argument to `install`, because the band changes while
    /// the window is open.** `Tab layout`, `Sidebar` and focus mode all move a
    /// window between the two bars without relaunching it. So this is said three
    /// times and in one voice: once in [`Self::dress_new_window`], before the
    /// window is ever shown, and again after each of the two writes of the
    /// posture ([`Self::set_rail_state`], [`Self::set_focus_mode`]). What a host
    /// does about it is `bt-platform`'s to decide; one that draws nothing in
    /// this bar answers `Ok(())`.
    ///
    /// **Read off the window and not off a caller's arguments**, and after the
    /// write rather than before it: the band comes from [`Self::rail_posture`],
    /// so the buttons follow the posture the stage is about to be solved with
    /// and not the one it had.
    ///
    /// **Logical pixels**, which is the unit the frame speaks
    /// ([`bt_platform::CustomFrameGeometry`]) and the unit AppKit places a
    /// button in; `window_band_px` answers in the physical pixels the stage is
    /// solved in, so the scale it was solved at is divided back out here.
    pub(crate) fn follow_the_window_band(&self) -> Result<()> {
        let scale = self.window.renderer.scale_factor() as f32;
        let band = seats::window_band_px(scale, self.platform_chrome());
        self.window
            .custom_window_frame
            .set_window_band(band / scale)
            .map_err(|reason| anyhow!(reason))
            .context("place the platform's window buttons on this window's band")
    }

    /// Whether this window is iconic — Win32's own answer, and the same one
    /// [`Runtime::window_snapshot`] asks before it believes a rectangle.
    pub(in crate::runtime) fn window_is_iconic(&self) -> bool {
        let iconic = self.window.window.is_iconic();
        self.window.diagnostic_minimized.set(iconic);
        iconic
    }

    /// A scale change hands the layout a *logical* rectangle no hand chose.
    ///
    /// The physical window on screen is still the user's and still the size they left it; the
    /// rectangle the solver works in is not, because it was computed from a scale factor that
    /// arrived from the system. So the program takes the layout back (user ruling 2026-08-08, DPI
    /// adjudicated as a program event) and the seats fold rather than turn into slivers. One drag
    /// of the frame returns it, which is the whole of what "advice" means here.
    ///
    /// Claimed *before* the resize below, and with the size that resize will carry, so the
    /// `Resized` Windows sends alongside every `WM_DPICHANGED` is recognised as this program's own
    /// rather than read as a hand on the frame.
    /// **The window moved, so every page in it is told where its own menus
    /// go** (§7.7 ⑩, user report 2026-08-25).
    ///
    /// A composition-hosted page renders into a visual and receives no window
    /// messages, so `ICoreWebView2Controller::NotifyParentWindowPositionChanged`
    /// is the only notice the engine gets that the screen rectangle it hangs its
    /// own windows off has moved. `Bounds` says where the seat is *inside* the
    /// window ([`bt_platform::WebHost::set_bounds`]); this says where the window
    /// is. Both are needed and neither implies the other.
    ///
    /// A refusal is said out loud and dropped: a page whose engine would not
    /// take the notice is a page whose context menu opens in the wrong place,
    /// which is not a reason to fail a window move.
    pub(crate) fn window_moved(&mut self) -> Result<()> {
        self.remember_summoned_arrangement();
        // **The window may be on another panel now** (owner's report
        // 2026-09-18), and the two displays a window is dragged between are
        // routinely not the same rate. Unconditional for
        // [`Self::reoffer_ime_cursor_area`]'s reason, one line down: "the window
        // is on a different display now" is not a question this program can
        // answer more cheaply than the platform can re-derive the answer.
        self.follow_the_display();
        // The input method's copy of the caret rectangle is in screen
        // coordinates and this is the event that invalidated it
        // (`reoffer_ime_cursor_area`). Unconditional, because "the window is on
        // a different display now" is not a question this program can answer
        // more cheaply than the platform can re-derive the rectangle.
        self.reoffer_ime_cursor_area();
        for web in self.window.web.values() {
            if let Err(error) = web.parent_window_moved() {
                crate::diagnostics::stderr_line(format!("BT_WEB {error}"));
            }
        }
        Ok(())
    }

    /// **Whether a modal card or the settings sheet covers the whole window** — the one reading of
    /// "the window is asking and nothing under it answers". A hosted page is hidden under it, a
    /// wheel notch under it is nobody's once the first-run card and the settings sheet have had
    /// the notches that scroll them, and nothing under it lights on a hover (0.4.5 ticket 57 made
    /// the last two ask this, and put the restore card on it by its one reading).
    pub(crate) fn a_modal_covers_the_window(&self) -> bool {
        self.app.quit.as_ref().is_some_and(quit::Quit::is_asking)
            || self.window.dirty_gate.is_open()
            || self.window.first_run.is_open()
            || self.paste_card_seat().is_some()
            || self.update_card_is_up()
            || self.copy_back_card_is_up()
            || self.window.settings.is_open()
            || self.restore_card_is_up()
    }

    /// **The window lost the keyboard** (`WindowEvent::Focused(false)`) — a lifecycle door of
    /// T-POINTER-CAPTURE's R-9, and the whole of what a blur says: the rename commits, the
    /// gesture a held button was making is cancelled, the glance, the hint card, the palette and
    /// the input method's caret go, and the summoned window is told it may go too.
    pub(crate) fn window_blurred(&mut self) -> Result<()> {
        self.observe_ime_focus(false);
        // Losing the window is a blur, and blur commits (J102). The
        // mock-up's editor is a real focusable element and gets this
        // from the DOM; here it has to be said. A press that was still
        // being held goes with it — the button-up will arrive to a
        // window that is no longer listening.
        let committed = self.finish_rename(RenameExit::Blur);
        // K129. Losing the window is losing the Win32 mouse capture, and
        // capture loss is this platform's `pointercancel`: the pointer
        // stream ends with no button-up to end it. It is the only such
        // signal winit surfaces — there is no `WM_CAPTURECHANGED` event —
        // and an un-torn-down drag would leave a tab floating over a strip
        // nobody is holding any more. Same path as Esc: never mind.
        // F72: the same capture loss ends a divider drag, and ends it
        // the same way — restoring the one ratio it had been moving.
        // Left holding the button over a window that is no longer
        // listening, the gesture was never finished, and a drag nobody
        // finished did not choose a ratio.
        //
        // **And every other gesture with them** (T-POINTER-CAPTURE R-9): a
        // thumb, a scrubber, a carried window or a selection stops following a
        // hand that is gone, and a press handed to a program is told its
        // button came up — one ending, which each gesture answers its own way.
        let cancelled = self.end_capture(Ending::Cancel);
        // P149's `window blur`: a glance is about where the pointer is,
        // and a window that is not listening has no pointer.
        self.hide_file_peek();
        // And §7.1.5e′'s: a card about the keys under your hands is a
        // card about a keyboard this window no longer has. `hide` and
        // not `spend` — nothing was pressed, so a hand that comes back
        // still holding `Ctrl` is answered again. And the input method's
        // context goes with the keyboard: the keyboard's own door
        // ([`Runtime::blurred`]) says both.
        self.blurred();
        // **And the command palette** (DESIGN.md §7.55): 失焦即收. It is
        // a box for aiming at something *now*, and a window the reader
        // has left is a window they are not aiming at — coming back to
        // a half-typed query over a stale list would be this product
        // holding a question nobody is still asking. It is the one
        // popup that goes here, and the difference is real: every other
        // one is anchored to a control the reader can see and come back
        // to, while this one is anchored to an intent.
        let _ = self.close_command_palette();
        self.window.tab_clicks.interrupt();
        self.window.ime_cursor.reset();
        // The system caret is the focused window's alone (a Win32 caret is the
        // thread's): its slot forgets what it told, and the window's own offers
        // keep it down until the focus comes back (T-CARET-EVERY-LAYOUT).
        self.forget_system_caret();
        hang_watch::during(hang_watch::Station::ImeCaretDestroy, || {
            self.destroy_ime_caret("window_blur")
        });
        self.set_cursor_focus(false, Instant::now());
        // **The summoned terminal goes when the keyboard does** (§7.54),
        // and it goes on the *next* turn: hiding a window inside the
        // event that says it lost the focus is asking Windows to move the
        // focus while it is telling you about the focus. A bit and a turn
        // — see `FolioApp::settle_quake`, where every other thing this
        // window does out of the ordinary is also spent.
        //
        // The switch is read there and not here for the same reason the
        // hide is: what this arm knows is that the keyboard left, which
        // is true whatever the row says. Only a window that is actually
        // on the screen leaves a bit, because a blur that arrives after
        // it has gone is a blur about nothing - hiding it is what moved
        // the focus in the first place.
        if self.is_quake_window() && self.app.quake.is_showing() {
            self.app.quake.note_blur();
        }
        committed.and(cancelled).and_then(|()| {
            self.publish_frame(FrameTrigger {
                occurred_at: Instant::now(),
                source: FrameSource::Expose,
            })
        })
    }

    /// **Close this window** (multiwindow slice C).
    ///
    /// Everything here is about one window and would be owed a second time by a
    /// second one: the rename it was in the middle of, the caret it lent the
    /// IME, and the shells it is the only reader of. The process's own half —
    /// dropping the run sentinel — is [`App::finish`], and it happens once, when
    /// the last window has gone.
    ///
    /// The session snapshot is taken here rather than in `App::finish` because
    /// it is a picture of *this window's* tabs, and by the time the last window
    /// has closed there is nothing left to photograph.
    ///
    /// **`ending` is the whole of the close semantics** (multiwindow slice D,
    /// ruling ②). A window closed while others remain is a window the *user*
    /// closed: it leaves the document and its seed goes into the vault, so
    /// "重开丢的窗从 Recent 一步找回" is one press and the file keeps describing
    /// what is actually open. Closing the last one is the *process* ending, which
    /// is this product's own long-standing sentence (§2.5), and there the window
    /// stays in the file — that is what makes the next launch open what you left.
    ///
    /// Nothing is asked either way: closing a window raises no prompt. The one
    /// question a shut can ask is the dirty gate, and it has already been asked,
    /// at the door, before this is reached.
    pub(crate) fn close_window(&mut self, ending: bool) -> Result<()> {
        // **A window that closes takes the gesture it was holding** (T-POINTER-CAPTURE R-9): a
        // cancel, said while the window, its tabs and its shells are all still here to be told.
        self.end_capture(Ending::Cancel)?;
        // §7.1.4: "未提交的重命名在序列化前提交（blur 语义,输入到一半关窗不丢
        // 新名字）". Before the snapshot below, not after — the name has to be on
        // the tab by the time the tab is written down.
        self.finish_rename(RenameExit::Blur)?;
        let now = Instant::now();
        if ending {
            self.mark_session_dirty(now);
        } else {
            self.vault_this_window(SystemTime::now());
            let id = self.window.window.id();
            self.app.forget_window(id, now);
        }
        self.let_go_of_this_window()
    }

    /// **What a decided, not yet performed cross-window handover is carrying out
    /// of this window**, if one is — the cargo [`end_leaves_of`] does not end,
    /// because it is about to stand in another window.
    ///
    /// The handover is recorded at the button-up and spent at the loop's door
    /// later in the same turn, and a window closing in that turn is settled
    /// before it ([`FolioApp::settle_drag_handover`]).
    pub(in crate::runtime) fn cargo_in_flight(&self) -> Option<DragSource> {
        let here = self.window.window.id();
        self.app
            .pending_handover
            .as_ref()
            .filter(|handover| handover.from == here)
            .map(|handover| handover.cargo.clone())
    }

    /// **Empty a window that was opened to receive a tab which never arrived**
    /// (multiwindow slice F1c).
    ///
    /// The move was refused, so this window holds nothing but the stand-in it
    /// opened with — a window the reader never asked for. Emptying it before the
    /// shut is what keeps it out of Recent: [`Self::vault_this_window`] records
    /// nothing for a window with no tabs, which is the same rule the emptied
    /// *source* of a move leaves by, rather than a second one written for this
    /// door.
    ///
    /// **Every shell is told**, and none of them is waited for
    /// (T-PANE-CLOSE-OFF-THREAD): each goes to its own teardown thread, which is
    /// where a child that will not die is now said out loud. The tabs are taken
    /// off the window first, as they always were, so nothing here is reaching
    /// into a window that is still holding them.
    ///
    /// **And every pane's place is given up before its shell is**, here and not
    /// in the [`Self::close_window`] that follows: the panes leave the window on
    /// this road, so this road is the one that ends them, and the close after it
    /// finds no tab left to end a second time.
    pub(crate) fn abandon_a_window_nothing_arrived_in(&mut self) -> Result<()> {
        let mut tabs = std::mem::take(&mut self.window.tabs);
        let (active, place) = (self.window.active_tab, self.window.place());
        let moving = self.cargo_in_flight();
        end_leaves_of(
            tabs.iter_mut().enumerate(),
            &mut self.app.session_registry,
            None,
            moving.as_ref(),
            |index| notify::desktop_reach(index == active, place),
            &mut self.window.attention_next_place,
            Instant::now(),
            attention_trace::global(),
        );
        self.window.active_tab = 0;
        self.window.placeholder_tab = None;
        Ok(())
    }

    /// **Everything this window is holding on to, let go** — the shut's second
    /// half, said once.
    ///
    /// Split out by multiwindow slice E2 so that a quit can spend it without the
    /// first half: [`Self::close_window`] decides where the window's *record*
    /// goes and then calls this, and [`Self::retire_window`] calls this alone,
    /// because a quit has already recorded every window at once.
    ///
    /// **Every child is told, whatever the one before it answered**, and the
    /// first refusal is what comes back. A loop that stopped at the first
    /// failure would leave the shells after it running behind a window nobody
    /// can see — the one outcome worse than an error, and the reason `fail`'s
    /// own comment says so about windows.
    fn let_go_of_this_window(&mut self) -> Result<()> {
        // **A window let go is no longer put away** (0.4.10 plan row 87, part 87a, review P2-1):
        // on every road that ends a window, so that nothing brings a closing window back.
        self.window.put_away = false;
        // **Off the screen first, and on every road that ends a window**
        // (§7.34, user report 2026-08-27: 关掉旧 folio 再开新的,输入法就坏了).
        //
        // Measured on the machine: a window that had hosted a page is **never
        // destroyed** — the process leaves in 200ms and the `HWND` is still a
        // window a minute later, with the browser tree it started still running.
        // Five seconds is Windows' ghosting threshold, so `dwm.exe` puts a
        // `Ghost` window over the corpse, and that ghost takes the foreground
        // and the keyboard focus from the window the reader has just launched.
        // A ghost has **no input context** (`ImmGetDefaultIMEWnd` = 0): Chinese
        // cannot be composed at all and every key rings `MessageBeep`. That is
        // the whole of the report, and the two symptoms are one window.
        //
        // The quit's phase ④ already knew this — [`Self::retire_window`] hid the
        // window before letting go, and said why: 「a reader must not be looking
        // at three dead terminals」. What it did not know is that the sentence is
        // not about the reader's patience but about the window's *lifetime*: an
        // ordinary shut relied on the drop chain to destroy the `HWND`, and the
        // drop chain does not always get to. Hiding does not depend on anything
        // getting round to it, on the browser going, or on why the handle
        // survives: a window that is not on the screen cannot be ghosted and
        // cannot hold the foreground. So the hide moves down here, where every
        // road that ends a window already meets — the ordinary close, the quit's
        // retirement, `exiting`, and the failure stop.
        // An owner-thread door (`doors::SetVisible`, whose station the meter enters). A refusal
        // is a hide that had no effect: the letting go carries on.
        let _ = admitted::<doors::SetVisible, _>(|token| {
            owner_door::set_visible(token, &self.window.window, false);
        });
        hang_watch::during(hang_watch::Station::ImeCaretDestroy, || {
            self.destroy_ime_caret("window_teardown")
        });
        // **The page's controller is closed here, beside the children.** A
        // controller merely dropped leaves a browser process nobody points at
        // for as long as the environment lives — which for the last window is
        // no time at all, and for one window among several is the rest of the
        // session. The wait for that browser to go is the state machine's; on
        // the ordinary shut this window is not around for it, and on a quit the
        // loop is deliberately still turning so that it can be.
        for web in self.window.web.values_mut() {
            let _ = web.close(&self.window.compositor);
        }
        // **Every recording is told to stop, through its door, and none is waited for**
        // (T-DROP-DOORS, D-80): each engine thread is asked to leave and let go of, and the
        // one wait for them is the process's, at exit, before the platform they decode on
        // is taken down (`bt_platform::video::shutdown_media_session`).
        self.window.video.shutdown_all();
        // **Every child is told and none of them is waited for**
        // (T-PANE-CLOSE-OFF-THREAD). Each session comes out of its leaf, so
        // nothing left in this window can reach one that is being taken apart,
        // and each goes to its own teardown thread — which is where a child that
        // will not go is now said out loud, rather than as an error carried back
        // to a window that has already gone. The quit does not walk out in front
        // of them: its `Retire` step waits on
        // [`bt_pty::wait_for_retirements`] once every window has let go.
        //
        //
        // **Every place first, then every shell**, through the one ending step
        // ([`end_leaves_of`]). The window's tabs are all still here: a tab
        // closed as the last one left them here for this road to end. A window
        // closed and then retired by a quit before it is reaped comes down this
        // road twice, and the step's own mark makes the second walk give no
        // place up; a tab a pending handover is carrying out of this window is
        // not ending, and keeps its places.
        let (active, place) = (self.window.active_tab, self.window.place());
        let moving = self.cargo_in_flight();
        end_leaves_of(
            self.window.tabs.iter_mut().enumerate(),
            &mut self.app.session_registry,
            None,
            moving.as_ref(),
            |index| notify::desktop_reach(index == active, place),
            &mut self.window.attention_next_place,
            Instant::now(),
            attention_trace::global(),
        );
        // **And the grant questions its agents asked end with them** (0.5.0 T-05-CARD, the fix
        // round of 2026-12-04): their sessions have just ended in the registry, so each asker
        // hears *no longer asked* now, once, while the window is still letting go — not at the
        // loop's next turn. A tab a handover is carrying out keeps its sessions, and its
        // questions with them.
        self.app.settle_grant_cards();
        Ok(())
    }

    /// **Put this window in the vault as one row** (multiwindow slice D, ruling
    /// ②).
    ///
    /// Closing a tab has always filled Recent; closing a window closes every tab
    /// in it, and one gesture that discards six tabs with no way back would be
    /// the asymmetry `seed`'s own header exists to prevent. One row rather than
    /// six, because what was lost was a window.
    ///
    /// A tab whose identity leaf seeds nothing contributes nothing, on
    /// [`TabState::seed`]'s standing rule — an unwritable row is not written
    /// rather than written as a guess — and a window that seeds nothing at all is
    /// not recorded, because an empty row would offer to reopen nothing.
    ///
    /// The pages are deliberately **not** carried. A [`seed::RecentEntry`]'s
    /// `previews` list belongs to one tab, and a window's row stands for several;
    /// flattening every tab's pages into one list would reopen the first tab
    /// holding all of them. What each tab was showing rides in its own child
    /// seed, which for a preview tab is the file itself.
    fn vault_this_window(&mut self, at: SystemTime) {
        // **The tabs it was still being asked about go in with it.** An
        // unanswered question is not a "no" (§7.1.4), and for an *open* window
        // that promise is kept by `window_snapshot` folding them back into the
        // file — but this window is leaving the file. So the row that stands for
        // it carries them, which is the only place left that can, and the
        // question loses the rows it can no longer land on.
        let pending = std::mem::take(&mut self.window.pending_restore);
        let seeds: Vec<seed::Seed> = self
            .window
            .tabs
            .iter()
            .filter_map(|tab| tab.seed(&self.app.session_registry))
            .chain(pending.iter().map(restore_row_seed))
            .collect();
        self.app
            .restore_question
            .retain(|asked| !pending.contains(asked));
        if seeds.is_empty() {
            return;
        }
        self.app
            .recent
            .record(seed::Seed::Window { seeds }, Vec::new(), at);
    }

    /// **The draft in this window's open editor, when committing it would change
    /// something that outlives the quit** (v3 复审 ④-a：非文件缓冲).
    ///
    /// The two that qualify, and what `Save` means for each:
    ///
    /// * [`RenameSubject::Tab`] — the manual name, which is written into
    ///   `session.json` and comes back next launch. `Save` = Enter.
    /// * [`RenameSubject::PreviewName`] — a file moving on disk. `Save` = Enter
    ///   again, and a rename the filesystem refuses raises its own card
    ///   (`rename_preview_file`) rather than holding the quit up: what is in
    ///   front of the reader afterwards is the window they still have.
    ///
    /// **[`RenameSubject::WebAddress`] is deliberately not one of them.** What
    /// committing that draft does is *navigate*, and the page it would navigate
    /// is the page this quit is closing — so there is nothing for it to lose, and
    /// a card that listed it would be naming a loss that cannot happen. It is
    /// still settled with the other two when the answer arrives, because a draft
    /// abandoned by `Discard` must not then be committed at the door.
    ///
    /// A draft equal to what is already committed is **not** an edit: the
    /// commonest way out of this editor is opening it, changing your mind and
    /// clicking away (`finish_rename`'s own note), and a card raised over that
    /// would be asking about a keystroke nobody made.
    fn uncommitted_edit_name(&self) -> Option<String> {
        let editor = self.window.rename.as_ref()?;
        match &editor.subject {
            RenameSubject::Tab(id) => {
                let was = self
                    .window
                    .tabs
                    .iter()
                    .find(|tab| tab.id == *id)
                    .and_then(|tab| tab.manual_name.clone());
                let draft = editor.committed_name();
                (draft != was).then(|| draft.unwrap_or_else(|| editor.text().to_owned()))
            }
            RenameSubject::PreviewName { source, .. } => {
                let was = source
                    .file_path()
                    .and_then(std::path::Path::file_name)
                    .map(|name| name.to_string_lossy().into_owned());
                let draft = editor.text().trim().to_owned();
                (!draft.is_empty() && Some(&draft) != was.as_ref()).then_some(draft)
            }
            // **B5's two new doors, and the crumb is the same loss the head
            // is.** A draft open on the last segment is the same file, not
            // committed, so a quit that discarded it would lose exactly what the
            // head's own draft loses.
            RenameSubject::PreviewCrumb { source, .. } => {
                let was = source
                    .file_path()
                    .and_then(std::path::Path::file_name)
                    .map(|name| name.to_string_lossy().into_owned());
                let draft = editor.text().trim().to_owned();
                (!draft.is_empty() && Some(&draft) != was.as_ref()).then_some(draft)
            }
            // A tree row's draft cannot be compared against a committed name
            // without walking a live tree, and the card is built where there is
            // no tree to walk — so it names the draft whenever there is one,
            // which is the honest over-report: a card that lists a name nobody
            // changed costs one line, and a card that omits one loses a rename.
            RenameSubject::FilesRow { .. } => {
                let draft = editor.text().trim().to_owned();
                (!draft.is_empty()).then_some(draft)
            }
            // **A name for a file that does not exist yet is a loss too** (0.3),
            // and there is nothing to compare it against at all: no entry on the
            // disk carries this name, so any draft is uncommitted by
            // construction. Naming it costs one line on the card; leaving it out
            // would discard a file the reader had already decided to make.
            RenameSubject::FilesNew { .. } => {
                let draft = editor.text().trim().to_owned();
                (!draft.is_empty()).then_some(draft)
            }
            RenameSubject::WebAddress { .. } => None,
        }
    }

    /// Spend the summary card's one answer, whichever window it was pressed in.
    pub(crate) fn answer_quit_card(&mut self, answer: quit::QuitAnswer) -> Result<()> {
        let Some(quit) = self.app.quit.as_mut() else {
            return Ok(());
        };
        if !quit.is_asking() {
            return Ok(());
        }
        quit.answer(answer);
        if self.refresh_overlay() {
            self.present_chrome_change()?;
        }
        Ok(())
    }
}

/// **[`restore_row_seed`] run backwards: the tab one vault seed reopens as**
/// (multiwindow slice D).
///
/// A window drawn out of Recent has to become a *window full of tabs*, and the
/// only door that builds a window's tabs is the one the session file goes
/// through — `revive_plan`, which every other route into a revived tab already
/// shares by this module's own rule ("if this had its own revive path the three
/// would drift, and the one that drifts is always the one you use least"). So
/// rather than teaching that door a second vocabulary, a seed is written out in
/// the vocabulary it already reads.
///
/// **Not pinned, and standing on nothing it was not given.** A reopened tab is
/// coming back because you asked for it now, which is not the same as promising
/// to bring it back forever — [`Runtime::reopen_recent`]'s own ruling, kept here
/// because this is the same gesture. A files column is born at the width a fresh
/// column gets and with nothing expanded, for that function's reason: the vault
/// stores a place and not a layout.
pub(crate) fn seeded_tab(seed: &seed::Seed) -> TabV1 {
    let (root, preview) = match seed {
        seed::Seed::Term {
            profile_id,
            cwd,
            manual_name,
        } => (
            LayoutNodeV1::Leaf(LeafNodeV1::Term(TermLeafV1 {
                profile_id: profile_id.clone(),
                cwd: cwd.clone(),
                manual_name: manual_name.clone(),
                card_skip: 0,
                last_command: String::new(),
                agent: None,
                session: None,
            })),
            None,
        ),
        seed::Seed::Files { root } => (
            LayoutNodeV1::Leaf(LeafNodeV1::Files(bt_persist::FilesLeafV1 {
                root: root.clone(),
                open: Vec::new(),
                sel: None,
                width: bt_layout::FILES_W.floor_px().max(0) as u32,
                view: bt_persist::FilesViewV1::Files,
                remotes_open: false,
            })),
            None,
        ),
        seed::Seed::Preview { path, source } => (
            LayoutNodeV1::Leaf(LeafNodeV1::Preview(bt_persist::PreviewLeafV1 {
                pinned: false,
            })),
            Some(bt_persist::TabPreviewV1 {
                panes: vec![bt_persist::PreviewPaneV1 {
                    leaf: "leaf-0".to_owned(),
                    cur: Some(path.clone()),
                    cur_source: *source,
                    graph: None,
                }],
                pool: vec![bt_persist::PreviewPoolEntryV1 {
                    path: path.clone(),
                    name: match source {
                        // A file is listed by its last segment, as it always was.
                        // A page has no title here — the vault stores a place and
                        // never a name — so it is listed by its site, through the
                        // one splitter every page row asks (§7.7 ③).
                        bt_persist::PreviewSourceV1::File => profiles::cwd_leaf(path).to_owned(),
                        bt_persist::PreviewSourceV1::Url => webnav::site_label(path),
                    },
                    source: *source,
                }],
            }),
        ),
        // **A window inside a window is a shape nothing constructs** — the vault
        // records a window's *tabs*, and a tab is never a window. It is written
        // as the tab its first child is rather than refused, so that a document
        // that somehow held one is legible instead of losing a tab silently.
        seed::Seed::Window { .. } => {
            return seed.first_tab().map_or_else(
                || TabV1 {
                    root: LayoutNodeV1::Leaf(LeafNodeV1::Unknown),
                    pinned: false,
                    focused_leaf: "leaf-0".to_owned(),
                    preview: None,
                },
                seeded_tab,
            );
        }
    };
    TabV1 {
        root,
        pinned: false,
        focused_leaf: "leaf-0".to_owned(),
        preview,
    }
}

/// `n lines`, and `1 line` for the one that is not plural.
///
/// A function rather than a `format!` at the call site because the singular is
/// exactly the sort of thing that is right in the first sentence somebody writes
/// and wrong in the second: this window says "1 line" in one place today and
/// will say it in every gate, tip and card that ever counts rows.
pub(crate) fn lines_phrase(lines: usize) -> String {
    if lines == 1 {
        "1 line".to_owned()
    } else {
        format!("{lines} lines")
    }
}

/// The dirty buffers one gate is about, by name and in the pool's own order —
/// [`Runtime::gate_dirty_names`]' list, over the window's tabs and which one is
/// active, so that the gate's decision ([`raise_dirty_gate_over`]) can be run on
/// real tabs without a window.
pub(crate) fn dirty_gate_names(
    tabs: &[TabState],
    active_tab: usize,
    request: &restore::GateRequest,
) -> Vec<String> {
    // **Each name says which tab it is in** (B1, user ruling 2026-08-25),
    // and it is added here because here is the only place that can see a
    // tab: the card is handed a list of lines and has no window to ask.
    //
    // A shut is the one request whose list can span more than one tab, so it
    // is the one that needs saying — but the sentence is added by every one
    // of the three, because a reader looking at a card does not know which
    // question raised it and a name that carries its room in one card and
    // not in another is two cards.
    // **And a clean buffer whose save has not landed** (S-6b, the coordinator's
    // ruling on R1): the close would leave nobody to say how that save ended.
    let one_tab = |tab: &TabState| {
        let where_ = tab.display_title();
        tab.preview_pool
            .close_names()
            .map(|name| unsaved_line(name, &where_))
            .collect::<Vec<_>>()
    };
    match request {
        // The pane's tab, the tab, or every tab: the pools the close would lose.
        restore::GateRequest::ClosePane(_)
        | restore::GateRequest::CloseTab(_)
        | restore::GateRequest::Shut
        | restore::GateRequest::ShutWithTheRun(_) => tabs_a_close_loses(tabs, active_tab, request)
            .into_iter()
            .flatten()
            .flat_map(one_tab)
            .collect(),
        // A discard names one file, and it is never empty — which matters,
        // because `raise_dirty_gate` treats an empty list as "there is
        // nothing to ask about" and lets the verb through. There is always
        // something to ask about here: that is what makes it a discard.
        restore::GateRequest::GitDiscard { path, .. } => vec![path.clone()],
        // A ref deletion names the ref, for the same reason and with the
        // same consequence: the list is never empty, so `raise_dirty_gate`
        // never lets one of these through unasked.
        restore::GateRequest::GitDeleteBranch { name, .. }
        | restore::GateRequest::GitDeleteTag { name, .. } => vec![name.clone()],
        // A detaching checkout names where it is about to put you, and it is
        // never empty either — `said` is a short hash and a subject, or a
        // tag's name, worked out at the moment the menu row was pressed and
        // carried rather than looked up again from a history that may have
        // been re-read since.
        restore::GateRequest::GitCheckout { said, .. } => vec![said.clone()],
        // **An empty scrollback is asked nothing** (ticket #62), which is
        // the emptiness rule this list was written for, applied to a fourth
        // subject: `raise_dirty_gate` reads an empty list as "there is
        // nothing to lose here" and lets the verb through, and a pane whose
        // history and staging are both empty has nothing an ED3 could take.
        // The clear still runs; it simply runs unasked, because a question
        // whose only honest answer is "nothing happens either way" is not a
        // question.
        restore::GateRequest::ClearScrollback(seat) => active_item(tabs, active_tab)
            .sessions
            .get(seat)
            .map(|crate::TerminalPane { session: leaf, .. }| {
                leaf.terminal_model().scrollback_line_count()
            })
            .filter(|lines| *lines > 0)
            .map(|lines| vec![lines_phrase(lines)])
            .unwrap_or_default(),
    }
}

/// **One row of an exit card: a file, and the tab it is in** (B1, user ruling
/// 2026-08-25).
///
/// A free function because both collectors need it and neither owns the other:
/// the shut gate reads one window's tabs and the quit card reads every window's,
/// and a card whose rows were built two ways would be two cards.
///
/// A tab with nothing to call itself contributes no dash and no empty room —
/// `display_title` can be a blank string on a tab whose shell has said nothing
/// yet, and `notes.md — ` is a sentence with a hole in it.
fn unsaved_line(name: &str, tab: &str) -> String {
    let tab = tab.trim();
    if tab.is_empty() {
        return name.to_owned();
    }
    format!("{name} \u{2014} {tab}")
}

pub(crate) fn window_minimum_changed(applied: &mut Option<(i64, i64)>, next: (i64, i64)) -> bool {
    if *applied == Some(next) {
        return false;
    }
    *applied = Some(next);
    true
}

/// **Put `request` to a window's gate over that window's tabs** (ticket 58) —
/// the whole of [`Runtime::raise_dirty_gate`] except the repaint.
///
/// What the request would lose is read off the tabs, and the gate answers with
/// it: [`restore::GateRaise::Busy`] while another question is up or a close
/// waits (its request kept), [`restore::GateRaise::NothingToAsk`] when nothing
/// is at risk, [`restore::GateRaise::Waiting`] when the request is a close and
/// a save of every dirty buffer it would lose is already on its way — the close
/// waits for their answers instead of asking ([`close_wait_over`], S-6b) — and
/// otherwise [`restore::GateRaise::Raised`] with the gate now holding this one.
pub(crate) fn raise_dirty_gate_over(
    gate: &mut restore::DirtyGate,
    tabs: &[TabState],
    active_tab: usize,
    request: restore::GateRequest,
) -> restore::GateRaise {
    let at_risk = dirty_gate_names(tabs, active_tab, &request);
    if gate.verdict(&at_risk) == restore::GateRaise::Raised
        && let Some(wait) = close_wait_over(tabs, active_tab, &request, Instant::now())
    {
        gate.wait(wait);
        return restore::GateRaise::Waiting;
    }
    gate.raise(request, &at_risk)
}

/// **What has become of every buffer a close waits for**, by name, read off the
/// window's tabs (S-6b): a buffer no pool here holds any more — its tab gone, or
/// discarded — loses nothing, and is read as saved.
pub(crate) fn what_a_close_wait_found(
    tabs: &[TabState],
    wait: &restore::CloseWait,
) -> Vec<(String, preview::AtTheClose)> {
    wait.awaited
        .iter()
        .map(|awaited| {
            where_a_save_stands(tabs, *awaited).map_or_else(
                || (String::new(), preview::AtTheClose::Saved),
                |(name, found)| (name.to_owned(), found),
            )
        })
        .collect()
}

/// **What an answer to one of the two exits comes to over the asking window's
/// tabs** (B1; T-SUMMON-DIRTY-PREVIEW): the window whose close the loop is asked
/// to re-run — `closes`, the window itself for a shut and the run's last ordinary
/// window for [`restore::GateRequest::ShutWithTheRun`] — or `None` when nothing
/// closes. The whole of [`Runtime::answer_exit`] but the write, which `Save all`
/// hands to the storage worker and waits for across turns (S-6b): its answer is
/// spent here once the saves have answered (`Runtime::settle_close_wait`;
/// `saved_all`: whether all of them landed).
///
/// `Cancel` touches nothing and closes nothing. `Save all` closes only when every
/// write landed ([`quit::Quit::saved`]'s rule one surface down). `Discard` drops
/// the dirty buffers and only those: the rest of each pool is the list of files
/// the switcher shows next launch (`TabState::preview_content`), and the gate
/// raises itself off the dirty ones, so the re-run close finds nothing to ask.
pub(crate) fn answer_an_exit_over(
    tabs: &mut [TabState],
    closes: WindowId,
    answer: restore::GateAnswer,
    saved_all: bool,
) -> Option<WindowId> {
    match answer {
        restore::GateAnswer::Cancel => None,
        restore::GateAnswer::Save => saved_all.then_some(closes),
        restore::GateAnswer::Discard => {
            for tab in tabs {
                tab.preview_pool.discard_dirty();
            }
            Some(closes)
        }
    }
}

/// **F5 — the rectangle a torn-out window opens in.**
///
/// *"屏幕命中与 work-area 一律物理坐标;期望尺寸 = 源窗**逻辑**外框换算到目标显示器
/// DPI;**保持抓握点相对 tab 的 offset** 再做 work-area clamp;走
/// `set_window_outer_rect`"*.
///
/// The dpi is the **target** monitor's, which is the whole of the mixed-dpi
/// half: a window torn from a 100% display onto a 200% one has to grow, in
/// pixels, to stay the same size to the eye, and the grip has to grow with it or
/// the tab slides out from under the hand at the boundary.
///
/// The clamp moves before it resizes, and resizes only for a window that will
/// not fit the display at all. A window nudged an inch left is still the window
/// the reader tore off; a window silently shrunk to fit is not.
pub(crate) fn tear_out_rect(
    pointer: (i32, i32),
    grip: TearGrip,
    dpi: u32,
    work: bt_platform::WindowRect,
) -> bt_platform::WindowRect {
    let physical = |logical: f32| {
        bt_platform::logical_px_for_dpi(logical.max(0.0).round().max(1.0) as u32, dpi.max(1))
    };
    let work_width = work.right.saturating_sub(work.left).max(1);
    let work_height = work.bottom.saturating_sub(work.top).max(1);
    let width = physical(grip.size_logical.0).min(work_width);
    let height = physical(grip.size_logical.1).min(work_height);
    // The grip is clamped to the window it is inside: a grab point past the
    // right-hand edge of a window that has just been shrunk to fit the display
    // would put the whole window off to the left of the pointer.
    let grab_x = physical(grip.grab_logical.0).min(width);
    let grab_y = physical(grip.grab_logical.1).min(height);
    let left = (pointer.0 - grab_x).clamp(work.left, work.right - width);
    let top = (pointer.1 - grab_y).clamp(work.top, work.bottom - height);
    bt_platform::WindowRect {
        left,
        top,
        right: left + width,
        bottom: top + height,
    }
}

/// The table [`BrokerRelease`] is, stated once and away from every window.
///
/// **The cargo is an argument because one cell of the table depends on it**
/// (§7.1.1, 2026-08-30). F1's 「拖到无窗处=撕成新窗」 is a sentence about a *pane
/// or a tab* — a thing that is already in this program and is being asked to
/// live in a window of its own. A row is a path on the disk; there is no window
/// for it to become, and tearing one off would be inventing a verb the ruling
/// does not have. So a row let go over the desktop is J120's clean nothing,
/// which is also what it was before a row could open a broker at all.
pub(crate) fn broker_verdict(cargo: &DragSource, aim: &BrokerAim) -> BrokerRelease {
    match aim {
        BrokerAim::Home => BrokerRelease::Local,
        BrokerAim::Window {
            window,
            landing: Some(landing),
        } => BrokerRelease::Into {
            window: *window,
            landing: *landing,
        },
        BrokerAim::Window { landing: None, .. } => BrokerRelease::Nothing,
        BrokerAim::Away => match cargo {
            DragSource::Row(_) => BrokerRelease::Nothing,
            DragSource::Tab(_) | DragSource::Pane(_) => BrokerRelease::NewWindow,
        },
    }
}

pub(crate) fn focus_leaf_index(seats: &seats::Seats) -> usize {
    seats
        .tree()
        .seats_in_order()
        .iter()
        .position(|seat| seat.id == seats.focus())
        .unwrap_or(0)
}

/// The files a *saved* tab's preview panes were showing, read straight off the
/// document — what the restore prompt puts in the vault when you decline it.
///
/// Declining is not discarding (see [`Runtime::answer_restore`]), so the entry
/// it writes has to carry everything the tab would have come back with. This is
/// [`TabState::preview_pages`]'s opposite number for a tab that was never built.
fn persisted_preview_pages(tab: &TabV1) -> Vec<bt_persist::RecentPreviewV1> {
    tab.preview
        .iter()
        .flat_map(|content| content.panes.iter())
        .filter_map(|pane| {
            let cur = pane.cur.as_ref()?;
            Some(match pane.cur_source {
                bt_persist::PreviewSourceV1::File => bt_persist::RecentPreviewV1::File(cur.clone()),
                bt_persist::PreviewSourceV1::Url => {
                    bt_persist::RecentPreviewV1::Page { url: cur.clone() }
                }
            })
        })
        .collect()
}

/// The same, for the vault's shaped row.
pub(crate) fn preview_source_of_recent(
    row: &bt_persist::RecentPreviewV1,
) -> preview::PreviewSource {
    match row {
        bt_persist::RecentPreviewV1::File(path) => preview::PreviewSource::file(path),
        bt_persist::RecentPreviewV1::Page { url } => preview::PreviewSource::Web(url.clone()),
    }
}

/// **The ground a window wears under a Windows contrast theme** (T-HIGH-CONTRAST, owner ruling
/// 2026-10-28, row 90 ⑦): opaque and with no picture, whatever the file says.
///
/// A picture under text and a desktop showing through it are the two things a contrast theme
/// cannot promise legible: the theme names the colour behind every word, and either one puts
/// something else there. The fit and the picture's own opacity are kept, so the value that
/// comes back when the theme goes off is the one the file describes. The system's blur needs
/// nothing of its own: it is seen only through a translucent ground.
pub(crate) fn ground_under_contrast(
    ground: bt_render::WindowGround,
    contrast_on: bool,
) -> bt_render::WindowGround {
    if contrast_on {
        bt_render::WindowGround {
            image: None,
            alpha: 1.0,
            ..ground
        }
    } else {
        ground
    }
}

/// The `DWMWA_USE_IMMERSIVE_DARK_MODE` a painted background asks for, or `None`
/// when the window has already said it (§7.1.6c-4f amendment).
///
/// **Keyed on the painted background's own luma**, at the one threshold the
/// whole product takes its dark/light decision at
/// (`bt_render::background_is_light`) — so this cannot become a second opinion
/// about which canvas is on screen. The scheme's *name* has no vote: a user
/// whose Dark scheme file names a pale background gets the light plate that
/// background asks for, which is the same rule `scheme_in_force` follows.
///
/// **`None` is not "no", it is "already said".** A window that has never spoken
/// is told even when the answer is the light one DWM assumes by default: the
/// default is DWM's assumption, not this window's statement, and the two part
/// company the moment anything else on the machine changes it.
pub(crate) fn dwm_dark_mode_owed(said: Option<bool>, background: [u8; 3]) -> Option<bool> {
    let dark = !bt_render::background_is_light(background);
    (said != Some(dark)).then_some(dark)
}

fn take_owned_keyboard_focus(window: &impl WindowHost) -> Result<()> {
    if window.take_foreground() {
        Ok(())
    } else {
        Err(anyhow!("the window could not take the keyboard"))
    }
}

fn request_owned_window_close(
    window: &impl WindowHost,
    road: bt_platform::close_road::OwnCloseRoad,
) -> Result<()> {
    window.request_close(road).map_err(|error| anyhow!(error))
}

/// The `(bounds, maximized)` pair a snapshot should record.
///
/// Only a normal window's rectangle is the user's. The other two postures keep
/// what was already recorded, for the same reason stated once and applied
/// twice: a rectangle nobody chose must never displace the one somebody did.
///
/// - **Maximized** — the rectangle is the monitor's. Recording it would leave
///   the size the user actually chose nowhere to be found, and the next
///   unmaximize *and* the next start would both adopt a screen-sized "normal".
/// - **Minimized** — the rectangle is the icon's: parked far off-screen at a
///   token size. Recording it left `x = -16000, 157x25` in the file, and the
///   next start could not seat the layout in a window that small and exited.
///   The `maximized` flag is held too, and that is not incidental: `IsZoomed`
///   answers false for an iconic window even when it will restore maximized, so
///   trusting it here would quietly forget a maximized window over a minimize.
pub(crate) fn recorded_window_placement(
    posture: WindowPosture,
    measured: Option<WindowBoundsV1>,
    saved_bounds: WindowBoundsV1,
    saved_maximized: bool,
) -> (WindowBoundsV1, bool) {
    match posture {
        WindowPosture::Normal => (measured.unwrap_or(saved_bounds), false),
        WindowPosture::Maximized => (saved_bounds, true),
        WindowPosture::Minimized => (saved_bounds, saved_maximized),
    }
}

/// The logical rectangle the session file records, from the physical outer rect
/// Win32 reports. The inverse of [`startup_window_rect`]'s scaling: for every
/// scale factor Windows can report (never below 1.0), rounding out to physical
/// and back in lands on the same logical numbers, so a window nobody touched is
/// written back byte for byte on every restart.
pub(crate) fn persisted_window_bounds(rect: bt_platform::WindowRect, scale: f64) -> WindowBoundsV1 {
    let scale = scale.max(f64::MIN_POSITIVE);
    WindowBoundsV1 {
        x: (f64::from(rect.left) / scale).round() as i32,
        y: (f64::from(rect.top) / scale).round() as i32,
        width: (f64::from(rect.right.saturating_sub(rect.left)) / scale)
            .round()
            .max(1.0) as u32,
        height: (f64::from(rect.bottom.saturating_sub(rect.top)) / scale)
            .round()
            .max(1.0) as u32,
    }
}

/// **The shell a Recent row asks back** (the `Term` arm of `Runtime::reopen_recent`), as the
/// seed its one pane is born from.
///
/// The seed's own profile, never the default one — H66's contract read for a Recent row: the
/// shell you are asking back is the shell you had, and "whatever the default is today" is a
/// different tab wearing this one's folder. The saved id, or the fallback's when this build has
/// no such row — `revive_plan`'s own reading, for the same reason. Whether the folder still
/// stands is asked by the pane's birth (`profiles::BirthPlace`), never this thread.
pub(crate) fn recent_term_leaf_seed(profile_id: &str, cwd: String) -> LeafSeed {
    let (profile, unknown_profile_id) = revived_profile(profile_id);
    LeafSeed {
        profile,
        cwd: Some(cwd)
            .filter(|cwd| !cwd.is_empty())
            .map(|cwd| profiles::SeedPlace::Carried(PathBuf::from(cwd))),
        unknown_profile_id,
        card_skip: 0,
        prefill: None,
        carried_environment: None,
        agent: crate::agent_resume::SeedAgent::None,
        saved_session: None,
    }
}

/// **Each published pane's presented frame, at the metrics it was drawn at**, in `keys`' order —
/// what [`crate::uia_report::UiaReport::due`] compares with the last publication. Read from the
/// active tab's shells alone, so the window's report can be written beside it.
fn uia_frames<'a>(
    sessions: &'a BTreeMap<SeatId, crate::TerminalPane>,
    keys: &[crate::uia_report::PaneKey],
) -> Vec<(&'a bt_viewport::ViewportFrame, bt_render::CellMetrics)> {
    keys.iter()
        .filter_map(|key| {
            let view = &sessions.get(&SeatId(key.id.seat))?.view;
            Some((view.last_presented_frame.as_ref()?, view.presented_metrics))
        })
        .collect()
}

#[cfg(test)]
#[path = "windows_tests.rs"]
mod tests;

// On every host since 87c (0.4.10 plan row 87): each test names the platform it pins
// (`FolioApp::platform`), so a Mac's put-away runs on a Windows runner and a Windows one on a Mac.
#[cfg(test)]
#[path = "put_away_tests.rs"]
mod put_away_tests;

// The put-away run on the roads only Windows has: Folio's quit from outside and the system's
// question at the end of the session, both Windows messages, with 87e's T10f (those messages
// while a command runs) and T10h (the quit from the run's icon in the notification area)
// (part 87c, R11 of 2026-11-20).
#[cfg(all(test, windows))]
#[path = "put_away_windows_tests.rs"]
mod put_away_windows_tests;
