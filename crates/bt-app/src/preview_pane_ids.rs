//! **A preview pane's id for the tools** (0.5.0 T-05-MCP-PANE-TOOLS; the coordinator's ruling of
//! 2026-12-05 on preview-pane ids): 128 fresh random bits per preview pane, minted when the pane is
//! made, checked against the set this boot issued, and carried by the pane through every move —
//! the scheme ticket 20 used for a browser pane's id, kept apart from the session registry, which
//! preview panes are not part of.
//!
//! The issued set is the window thread's own: every preview pane is made there, so no lock is
//! taken and nothing else reads it.

use std::cell::RefCell;

use bt_workbench::session::{PreviewPaneId, PreviewPaneIds};

thread_local! {
    /// Every preview pane id this thread issued in this boot.
    static ISSUED: RefCell<PreviewPaneIds> = RefCell::new(PreviewPaneIds::default());
}

/// **The id a preview pane carries**, minted when the pane is made (its `Default`): fresh bits
/// drawn again in the never-seen case that this boot issued them already.
#[derive(Debug, Eq, PartialEq)]
pub(crate) struct PreviewToolId(PreviewPaneId);

impl PreviewToolId {
    /// The id an agent names the pane by.
    pub(crate) const fn get(&self) -> PreviewPaneId {
        self.0
    }
}

impl Default for PreviewToolId {
    fn default() -> Self {
        ISSUED.with(|issued| {
            let mut issued = issued.borrow_mut();
            loop {
                if let Ok(id) = issued.mint(bt_platform::attention_pipe::unguessable_bits()) {
                    return Self(id);
                }
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::PreviewToolId;

    /// Two panes made in one boot never carry one id.
    #[test]
    fn each_preview_pane_is_minted_its_own_id() {
        let first = PreviewToolId::default();
        let second = PreviewToolId::default();
        assert_ne!(first.get(), second.get());
        assert_eq!(first.get().to_string().len(), 32);
    }
}
