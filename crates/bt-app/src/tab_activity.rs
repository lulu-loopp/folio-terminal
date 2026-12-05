//! **Which files a tab's panes touched, when, and from which pane** — O3a's per-tab activity model
//! (`docs/plans/roadmap-0.5-2026-09-27.md` §2.O, revision (h)), built in 0.5.0 without its view so
//! that MC1's `recent_files` has something to read.
//!
//! **Two witnesses, and only two.** A file is *mentioned* when a terminal pane of the tab printed a
//! name the disk then said is a file — the same recognition, on the same verdict, that makes the
//! name clickable ([`TabActivity::note_mention`]). It is *opened* when a preview surface of the tab
//! admitted it at the person's open — a document, a picture, a video or a local page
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
//! **One file, one entry, whichever spelling reached it.** The two witnesses are handed a file by
//! different roads: a mention in the path resolver's door-ready spelling, a page in the disk's
//! canonical spelling, a document in whatever its door was given. Entries are matched by
//! [`activity_key_on`], a pure normalisation of those forms — no disk is asked for it.
//!
//! **Not persisted.** The plan's brief says so unless a ruling says otherwise; the pins' persistence
//! is decided with O3a's view (coordinator, 2026-12-03). A restarted tab starts with an empty model,
//! pins included.

use std::collections::VecDeque;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use bt_layout::SeatId;
use bt_platform::HostPlatform;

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
pub(crate) enum ActivityWitness {
    /// A terminal pane of the tab printed its name, and the disk said it is a file.
    Mentioned,
    /// A preview surface of the tab admitted it at the person's open.
    Opened,
}

impl ActivityWitness {
    /// The word for this witness — `mentioned` or `opened`, and nothing that claims a write.
    #[allow(
        dead_code,
        reason = "T-05-O3A-RECENT-VIEW until 2027-06-30: O3a's Recent view (0.5.5) prints these words; `recent_files` answers the moments by field"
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
    reason = "T-05-O3A-RECENT-VIEW until 2027-06-30: `recent_files` reads each sighting's moment; its pane is O3a's Recent view's (0.5.5)"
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
pub(crate) struct FileActivity {
    /// The file, in the spelling its latest witness was handed: a mention's is the path
    /// resolver's door-ready name (`bt_term::PathVerdict::door_ready`), an open's the name the
    /// preview door was given (a page's with the verbatim prefix taken off).
    pub(crate) path: PathBuf,
    /// [`activity_key_on`] of `path`: what makes two spellings of one file one entry.
    key: OsString,
    pub(crate) mentioned: Option<Sighting>,
    pub(crate) opened: Option<Sighting>,
    /// A mention arrived after the person last opened it (or it was never opened).
    pub(crate) unread: bool,
    pub(crate) pinned: bool,
}

impl FileActivity {
    /// Each witness that has seen the file, with its latest sighting, the newer first.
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

/// **The identity of a file's name on `platform`, with no disk asked** — what two spellings of
/// one file that this model's writers produce have in common.
///
/// * **Windows.** The verbatim prefixes `std::fs::canonicalize` writes are taken off by the doors'
///   own [`bt_platform::handoff::strip_verbatim_prefix`] (the drive form and the `UNC` form), a
///   forward slash is read as the backslash it is to Win32, and the name is case-folded the way
///   NTFS compares names: each character to its one upper-case character, and a character whose
///   upper case is more than one character kept as it is (a volume's upcase table maps one unit
///   to one unit).
/// * **macOS and other Unix.** The name as written. Whether a volume folds case is the volume's
///   property, which only the disk answers, so two spellings there stay two entries rather than
///   one guessed.
pub(crate) fn activity_key_on(path: &Path, platform: HostPlatform) -> OsString {
    match platform {
        HostPlatform::Windows => {
            let plain = bt_platform::handoff::strip_verbatim_prefix(path);
            let folded: String = plain
                .to_string_lossy()
                .chars()
                .map(|character| {
                    if character == '/' {
                        return WINDOWS_SEPARATOR;
                    }
                    let mut upper = character.to_uppercase();
                    match (upper.next(), upper.next()) {
                        (Some(single), None) => single,
                        _ => character,
                    }
                })
                .collect();
            OsString::from(folded)
        }
        HostPlatform::MacOs | HostPlatform::OtherUnix => path.as_os_str().to_owned(),
    }
}

/// Win32's own separator, which a forward slash is read as.
const WINDOWS_SEPARATOR: char = '\\';

/// **One tab's activity**: at most [`TAB_ACTIVITY_CAPACITY`] files, the one touched most recently
/// first, its files matched by the spelling rules of the platform it runs on.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct TabActivity {
    entries: VecDeque<FileActivity>,
    platform: HostPlatform,
}

impl Default for TabActivity {
    fn default() -> Self {
        Self {
            entries: VecDeque::new(),
            platform: bt_platform::host_platform(),
        }
    }
}

impl TabActivity {
    /// An empty model that matches names by `platform`'s rules — a test's door to another
    /// platform's table.
    #[cfg(test)]
    pub(crate) fn on_platform(platform: HostPlatform) -> Self {
        Self {
            entries: VecDeque::new(),
            platform,
        }
    }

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

    /// **A preview surface of this tab admitted `path` at the person's open** (`pane` is `None`
    /// for a floating window). The entry comes to the front, its open is now, and it is read.
    pub(crate) fn note_person_open(&mut self, path: PathBuf, pane: Option<SeatId>, at: SystemTime) {
        let entry = self.touched(path);
        entry.opened = Some(Sighting { pane, at });
        entry.unread = false;
        self.evict_past_capacity();
    }

    /// **Pin or unpin the entry for `path`'s file.** `false` when there is no such entry, or when
    /// a pin would pass [`TAB_ACTIVITY_PINNED_CAPACITY`]; a pin does not move the entry.
    #[allow(
        dead_code,
        reason = "T-05-O3A-RECENT-VIEW until 2027-06-30: `recent_files` reads the pin; its writer is O3a's Recent view (0.5.5)"
    )]
    pub(crate) fn pin_activity(&mut self, path: &Path, pinned: bool) -> bool {
        let pinned_now = self.entries.iter().filter(|entry| entry.pinned).count();
        let key = activity_key_on(path, self.platform);
        let Some(entry) = self.entries.iter_mut().find(|entry| entry.key == key) else {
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
    pub(crate) fn activity_entries(&self) -> Vec<&FileActivity> {
        let (pinned, rest): (Vec<&FileActivity>, Vec<&FileActivity>) =
            self.entries.iter().partition(|entry| entry.pinned);
        pinned.into_iter().chain(rest).collect()
    }

    /// The entry for `path`'s file, brought to the front and spelled as `path` — a new one when
    /// the tab has not seen the file under any spelling.
    fn touched(&mut self, path: PathBuf) -> &mut FileActivity {
        let key = activity_key_on(&path, self.platform);
        let entry = match self.entries.iter().position(|entry| entry.key == key) {
            Some(index) => {
                let mut entry = self
                    .entries
                    .remove(index)
                    .unwrap_or_else(|| unreachable!("`position` found an entry at {index}"));
                entry.path = path;
                entry
            }
            None => FileActivity {
                path,
                key,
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

/// **A tab's activity as `recent_files` answers it** (MC1; 0.5.0 T-05-MCP-PANE-TOOLS): each file
/// in the model's own order — pinned first, then the latest touched — with when a pane mentioned it
/// and when the person opened it (seconds since 1970), and whether it is unread or pinned. The
/// model's bound ([`TAB_ACTIVITY_CAPACITY`]) is the answer's.
pub(crate) fn recent_files_of(activity: &TabActivity) -> Vec<bt_workbench::tool_face::RecentFile> {
    let seconds = |at: SystemTime| {
        at.duration_since(SystemTime::UNIX_EPOCH)
            .map_or(0, |since| since.as_secs())
    };
    activity
        .activity_entries()
        .into_iter()
        .map(|entry| {
            let mut file = bt_workbench::tool_face::RecentFile {
                path: entry.path.to_string_lossy().into_owned(),
                mentioned: None,
                opened: None,
                unread: entry.unread,
                pinned: entry.pinned,
            };
            for (witness, sighting) in entry.witnesses() {
                match witness {
                    ActivityWitness::Mentioned => file.mentioned = Some(seconds(sighting.at)),
                    ActivityWitness::Opened => file.opened = Some(seconds(sighting.at)),
                }
            }
            file
        })
        .collect()
}

#[cfg(test)]
#[path = "tab_activity_tests.rs"]
mod tests;
