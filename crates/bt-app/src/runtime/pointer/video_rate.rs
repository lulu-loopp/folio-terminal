//! **A press while a recording's speed list is up** (owner's ruling 2026-12-01, 0.4.11 plan row
//! 23). The list is one more member of the menu family and is answered by its three rules — a row
//! runs on a left press, the list's own padding swallows, a press outside puts it away and goes on
//! being the press it was — and the file menu's fourth: a press on the speed button that raised
//! it is spent putting it away ([`Runtime::press_on_its_own_trigger`]). Written here, where the
//! button and the press are read.

use crate::window_seam::prelude::*;
use crate::{Popup, Runtime, profiles};
use anyhow::Result;
use winit::event::{ElementState, MouseButton};

impl<B: Backend> Runtime<'_, B> {
    /// **The speed list's answer to a press or a release** — `true` when it took it, and the press
    /// goes no further.
    ///
    /// A release over the list is taken as its press was, so a release that ends a press made
    /// elsewhere does not reach what is under the list.
    pub(crate) fn press_video_rate_menu(
        &mut self,
        state: ElementState,
        button: MouseButton,
    ) -> Result<bool> {
        let (Some(layout), Some(position)) =
            (self.video_rate_menu_layout(), self.window.pointer_position)
        else {
            return Ok(false);
        };
        if let Some(row) = profiles::rate_list_hit(&layout, position.x, position.y) {
            if state == ElementState::Pressed
                && button == MouseButton::Left
                && let Some(row) = row
            {
                self.run_video_rate_row(row)?;
            }
            return Ok(true);
        }
        if state != ElementState::Pressed {
            return Ok(false);
        }
        let own = self.press_on_its_own_trigger(Popup::VideoRate, position);
        if own.dismisses() {
            self.close_video_rate_menu()?;
        }
        Ok(own.ends_the_press())
    }
}
