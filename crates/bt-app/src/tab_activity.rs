//! **Which files a tab's panes touched, when, and from which pane** — O3a's per-tab activity model
//! (`docs/plans/roadmap-0.5-2026-09-27.md` §2.O, revision (h)), built in 0.5.0 without its view so
//! that MC1's `recent_files` has something to read.
//!
//! **Two witnesses, and only two.** A file is *mentioned* when a terminal pane of the tab printed a
//! name the disk then said is a file — the same recognition, on the same verdict, that makes the
//! name clickable ([`TabActivity::note_mention`]). It is *opened* when the person put it on a
//! preview surface of the tab — a document, a picture, a video or a local page
//! ([`TabActivity::note_person_open`]). Neither witness says that anything wrote the file: a
//! program that prints a path may have read it, listed it, quoted it or failed to find it a moment
//! later, so a mention is never presented as an edit (the plan row's own words: "mentioned, never
//! labelled as edited"). What an agent wrote is O3b's file-event adapter, and is not here.
//!
//! **The tab owns it, by holding it.** The model is a field of the tab's own state, so the three
//! things the plan asks of it are properties of where it lives rather than rules somebody keeps: a
//! tab that moves to another window takes it whole (a tab moves whole), a tab that closes drops it
//! with everything else it held, and one tab's writers cannot reach another tab's model without
//! naming that tab. The writers are the window's: the path verdict's landing, routed to the tab
//! that asked, and the preview's landing doors, on the tab whose pool the file goes into.
//!
//! **Read and unread are this model's.** An entry is unread when a mention arrived after the last
//! time the person opened the file — the person has not looked at what was said about it since it
//! was said. Opening it reads it. Nothing else changes the bit.
//!
//! **Not persisted.** The plan's brief says so unless a ruling says otherwise, and no ruling does:
//! a restarted tab starts with an empty model, pins included.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use bt_layout::SeatId;

/// **How many files one tab remembers** (T-05-RECENT-MODEL: "bounded per tab").
///
/// Past it the entry touched longest ago that is not pinned leaves. Sixty-four is a working
/// session's worth of files for one tab and a bounded answer for `recent_files`; the bound is on
/// the model, so a reader never has to choose which of a longer list to drop.
pub(crate) const TAB_ACTIVITY_CAPACITY: usize = 64;

/// **How many of those may be pinned at once.**
///
/// Pinned entries never leave by eviction, so their number is held below
/// [`TAB_ACTIVITY_CAPACITY`]: eviction always finds an unpinned entry to take, and the model's
/// length is bounded whatever is pinned. A pin past this is refused rather than taken by unpinning
/// another.
pub(crate) const TAB_ACTIVITY_PINNED_CAPACITY: usize = 16;

/// **What the model saw happen to a file**, as a word the reader can print.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[allow(
    dead_code,
    reason = "T-05-MCP-PANE-TOOLS until 2027-01-31: `recent_files` (ticket 24) names each entry's witnesses; the model has no other reader in 0.5.0"
)]
pub(crate) enum ActivityWitness {
    /// A terminal pane of the tab printed its name, and the disk said it is a file.
    Mentioned,
    /// The person put it on a preview surface of the tab.
    Opened,
}

impl ActivityWitness {
    /// The word for this witness — `mentioned` or `opened`, and nothing that claims a write.
    #[allow(
        dead_code,
        reason = "T-05-MCP-PANE-TOOLS until 2027-01-31: `recent_files` (ticket 24) prints these words; the model has no other reader in 0.5.0"
    )]
    pub(crate) fn witness_word(self) -> &'static str {
        match self {
            Self::Mentioned => "mentioned",
            Self::Opened => "opened",
        }
    }
}

/// **One time a witness saw the file**: from which pane of the tab, and when.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[allow(
    dead_code,
    reason = "T-05-MCP-PANE-TOOLS until 2027-01-31: `recent_files` (ticket 24) reads each sighting's pane and moment; the model has no other reader in 0.5.0"
)]
pub(crate) struct Sighting {
    /// The pane of the tab it happened in: the terminal that printed the name, or the preview
    /// pane the file landed on. `None` for a floating preview window, which is no pane of the
    /// tab's tree. A pane's number is its tab's ([`SeatId`]), and the model is its tab's too.
    pub(crate) pane: Option<SeatId>,
    pub(crate) at: SystemTime,
}

/// **One file in a tab's activity**: the latest sighting by each witness, whether the person has
/// looked since the last mention, and whether it is pinned.
#[derive(Clone, Debug, Eq, PartialEq)]
#[allow(
    dead_code,
    reason = "T-05-MCP-PANE-TOOLS until 2027-01-31: `recent_files` (ticket 24) reads these fields; the model has no other reader in 0.5.0"
)]
pub(crate) struct FileActivity {
    /// The file, in the spelling its writer was handed: a mention's is the path resolver's
    /// door-ready name (`bt_term::PathVerdict::door_ready`), an open's the name the preview door
    /// was given.
    pub(crate) path: PathBuf,
    pub(crate) mentioned: Option<Sighting>,
    pub(crate) opened: Option<Sighting>,
    /// A mention arrived after the person last opened it (or it was never opened).
    pub(crate) unread: bool,
    pub(crate) pinned: bool,
}

impl FileActivity {
    /// Each witness that has seen the file, with its latest sighting, the newer first.
    #[allow(
        dead_code,
        reason = "T-05-MCP-PANE-TOOLS until 2027-01-31: `recent_files` (ticket 24) lists each entry's witnesses; the model has no other reader in 0.5.0"
    )]
    pub(crate) fn witnesses(&self) -> Vec<(ActivityWitness, Sighting)> {
        let mut seen: Vec<(ActivityWitness, Sighting)> = [
            self.mentioned
                .map(|sighting| (ActivityWitness::Mentioned, sighting)),
            self.opened
                .map(|sighting| (ActivityWitness::Opened, sighting)),
        ]
        .into_iter()
        .flatten()
        .collect();
        seen.sort_by(|(_, a), (_, b)| b.at.cmp(&a.at));
        seen
    }
}

/// **One tab's activity**: at most [`TAB_ACTIVITY_CAPACITY`] files, the one touched most recently
/// first.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) struct TabActivity {
    entries: VecDeque<FileActivity>,
}

impl TabActivity {
    /// **A terminal pane of this tab printed `path`, and the disk said it is a file.** The entry
    /// comes to the front, its mention is now, and it is unread.
    pub(crate) fn note_mention(&mut self, path: PathBuf, pane: SeatId, at: SystemTime) {
        let entry = self.touched(path);
        entry.mentioned = Some(Sighting {
            pane: Some(pane),
            at,
        });
        entry.unread = true;
        self.evict_past_capacity();
    }

    /// **The person put `path` on a preview surface of this tab** (`pane` is `None` for a
    /// floating window). The entry comes to the front, its open is now, and it is read.
    pub(crate) fn note_person_open(&mut self, path: PathBuf, pane: Option<SeatId>, at: SystemTime) {
        let entry = self.touched(path);
        entry.opened = Some(Sighting { pane, at });
        entry.unread = false;
        self.evict_past_capacity();
    }

    /// **Pin or unpin the entry for `path`.** `false` when there is no such entry, or when a pin
    /// would pass [`TAB_ACTIVITY_PINNED_CAPACITY`]; a pin does not move the entry.
    #[allow(
        dead_code,
        reason = "T-05-MCP-PANE-TOOLS until 2027-01-31: ticket 24 reads the pin; its writer is O3a's Recent view (0.5.5), which has no ticket yet"
    )]
    pub(crate) fn pin_activity(&mut self, path: &Path, pinned: bool) -> bool {
        let pinned_now = self.entries.iter().filter(|entry| entry.pinned).count();
        let Some(entry) = self.entries.iter_mut().find(|entry| entry.path == path) else {
            return false;
        };
        if pinned && !entry.pinned && pinned_now >= TAB_ACTIVITY_PINNED_CAPACITY {
            return false;
        }
        entry.pinned = pinned;
        true
    }

    /// **What the tab has seen**: the pinned entries first, then the rest, each part with the
    /// one touched most recently first.
    #[allow(
        dead_code,
        reason = "T-05-MCP-PANE-TOOLS until 2027-01-31: `recent_files` (ticket 24) is this list's reader; the model has no other reader in 0.5.0"
    )]
    pub(crate) fn activity_entries(&self) -> Vec<&FileActivity> {
        let (pinned, rest): (Vec<&FileActivity>, Vec<&FileActivity>) =
            self.entries.iter().partition(|entry| entry.pinned);
        pinned.into_iter().chain(rest).collect()
    }

    /// The entry for `path`, brought to the front — a new one when the tab has not seen it.
    fn touched(&mut self, path: PathBuf) -> &mut FileActivity {
        let entry = match self.entries.iter().position(|entry| entry.path == path) {
            Some(index) => self
                .entries
                .remove(index)
                .unwrap_or_else(|| unreachable!("`position` found an entry at {index}")),
            None => FileActivity {
                path,
                mentioned: None,
                opened: None,
                unread: false,
                pinned: false,
            },
        };
        self.entries.push_front(entry);
        &mut self.entries[0]
    }

    /// Past [`TAB_ACTIVITY_CAPACITY`], the unpinned entry touched longest ago leaves — there is
    /// always one, because [`TAB_ACTIVITY_PINNED_CAPACITY`] is smaller.
    fn evict_past_capacity(&mut self) {
        while self.entries.len() > TAB_ACTIVITY_CAPACITY {
            let Some(oldest) = self.entries.iter().rposition(|entry| !entry.pinned) else {
                unreachable!("fewer pins than places: an unpinned entry is always there to leave");
            };
            self.entries.remove(oldest);
        }
    }
}

const _: () = assert!(TAB_ACTIVITY_PINNED_CAPACITY < TAB_ACTIVITY_CAPACITY);

#[cfg(test)]
#[path = "tab_activity_tests.rs"]
mod tests;
