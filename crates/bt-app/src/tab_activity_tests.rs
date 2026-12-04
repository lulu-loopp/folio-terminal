//! The per-tab activity model on its own (T-05-RECENT-MODEL): the bound, the pins, the two
//! witnesses and the read bit.

use super::*;
use std::time::Duration;

/// A moment `seconds` after an arbitrary origin, so the order of events is the order of moments.
fn at(seconds: u64) -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(1_800_000_000 + seconds)
}

/// The `n`th scratch name, spelled the host's way under a host-rooted base.
fn file(n: usize) -> PathBuf {
    std::env::temp_dir().join(format!("活动 activity {n}.md"))
}

fn paths(activity: &TabActivity) -> Vec<PathBuf> {
    activity
        .activity_entries()
        .into_iter()
        .map(|entry| entry.path.clone())
        .collect()
}

/// RED (T-05-RECENT-MODEL) — **the model is bounded per tab**: past [`TAB_ACTIVITY_CAPACITY`] the
/// file touched longest ago leaves, the newest stays first, and touching a file again brings it to
/// the front rather than adding a second entry.
#[test]
fn past_its_bound_the_file_touched_longest_ago_leaves() {
    let mut activity = TabActivity::default();
    let over = 5;
    for n in 0..TAB_ACTIVITY_CAPACITY + over {
        activity.note_mention(file(n), SeatId(1), at(n as u64));
    }
    let kept = paths(&activity);
    assert_eq!(kept.len(), TAB_ACTIVITY_CAPACITY, "the bound holds");
    assert_eq!(
        kept.first(),
        Some(&file(TAB_ACTIVITY_CAPACITY + over - 1)),
        "the newest first"
    );
    for n in 0..over {
        assert!(
            !kept.contains(&file(n)),
            "file {n}, touched longest ago, has left"
        );
    }
    // The oldest survivor, touched again, comes to the front and is not counted twice.
    activity.note_person_open(file(over), None, at(10_000));
    let again = paths(&activity);
    assert_eq!(again.len(), TAB_ACTIVITY_CAPACITY, "one entry per file");
    assert_eq!(again.first(), Some(&file(over)), "brought to the front");
}

/// RED (T-05-RECENT-MODEL) — **a pinned file does not leave by eviction, is listed first, and the
/// number of pins is bounded below the model's bound**, so the model's length stays bounded
/// whatever is pinned.
#[test]
fn a_pinned_file_outlives_eviction_and_pins_are_bounded() {
    let mut activity = TabActivity::default();
    activity.note_mention(file(0), SeatId(1), at(0));
    assert!(activity.pin_activity(&file(0), true), "a seen file pins");
    assert!(
        !activity.pin_activity(&file(999), true),
        "a file the tab never saw does not"
    );
    for n in 1..=TAB_ACTIVITY_CAPACITY * 2 {
        activity.note_mention(file(n), SeatId(1), at(n as u64));
    }
    let kept = paths(&activity);
    assert_eq!(
        kept.len(),
        TAB_ACTIVITY_CAPACITY,
        "the bound holds with a pin"
    );
    assert_eq!(kept.first(), Some(&file(0)), "the pinned file, first");

    for n in 1..TAB_ACTIVITY_PINNED_CAPACITY {
        let newest = TAB_ACTIVITY_CAPACITY * 2 + 1 - n;
        assert!(
            activity.pin_activity(&file(newest), true),
            "pin {n} is taken"
        );
    }
    // A file still in the model, and not pinned: the next newest after the pins.
    let refused = file(TAB_ACTIVITY_CAPACITY * 2 + 1 - TAB_ACTIVITY_PINNED_CAPACITY);
    assert!(
        paths(&activity).contains(&refused),
        "the fixture's own precondition"
    );
    assert!(
        !activity.pin_activity(&refused, true),
        "a pin past {TAB_ACTIVITY_PINNED_CAPACITY} is refused"
    );
    assert!(activity.pin_activity(&file(0), false), "an unpin is taken");
    assert!(
        activity.pin_activity(&refused, true),
        "and frees a place for the next pin"
    );
}

/// RED (T-05-RECENT-MODEL; PLANT `plant-05-08-P1.py`, a mention called "edited") — **a mention
/// is a mention and never an edit**: a name a terminal printed is the `mentioned` witness, the
/// person's own open is `opened`, and no word the model gives a reader claims a write.
#[test]
fn a_mentioned_file_is_never_called_edited() {
    let mut activity = TabActivity::default();
    activity.note_mention(file(1), SeatId(2), at(1));
    activity.note_person_open(file(2), Some(SeatId(3)), at(2));
    let words: Vec<(PathBuf, Vec<&str>)> = activity
        .activity_entries()
        .into_iter()
        .map(|entry| {
            let words = entry
                .witnesses()
                .into_iter()
                .map(|(witness, _)| witness.witness_word())
                .collect();
            (entry.path.clone(), words)
        })
        .collect();
    assert_eq!(
        words,
        [(file(2), vec!["opened"]), (file(1), vec!["mentioned"]),],
        "each file is named by the witness that saw it, in its own word"
    );
    for witness in [ActivityWitness::Mentioned, ActivityWitness::Opened] {
        let word = witness.witness_word();
        assert!(
            ![
                "edited", "written", "wrote", "created", "changed", "modified"
            ]
            .contains(&word),
            "{witness:?} is not presented as a write: {word}"
        );
    }
}

/// RED (T-05-RECENT-MODEL) — **read and unread are the model's**: a mention leaves the file
/// unread, the person's open reads it, and a mention after that open makes it unread again; each
/// witness keeps its own latest sighting, pane and moment, on the one entry.
#[test]
fn a_mention_is_unread_until_the_person_opens_the_file() {
    let mut activity = TabActivity::default();
    activity.note_mention(file(1), SeatId(2), at(1));
    let entry = |activity: &TabActivity| activity.activity_entries()[0].clone();
    assert!(
        entry(&activity).unread,
        "a mention nobody has opened is unread"
    );

    activity.note_person_open(file(1), Some(SeatId(4)), at(2));
    let opened = entry(&activity);
    assert!(!opened.unread, "the person's open reads it");
    assert_eq!(
        opened.witnesses(),
        [
            (
                ActivityWitness::Opened,
                Sighting {
                    pane: Some(SeatId(4)),
                    at: at(2)
                }
            ),
            (
                ActivityWitness::Mentioned,
                Sighting {
                    pane: Some(SeatId(2)),
                    at: at(1)
                }
            ),
        ],
        "both witnesses on one entry, the newer first"
    );

    activity.note_mention(file(1), SeatId(5), at(3));
    let again = entry(&activity);
    assert!(again.unread, "a mention after the open is unread again");
    assert_eq!(
        again.mentioned,
        Some(Sighting {
            pane: Some(SeatId(5)),
            at: at(3)
        }),
        "the latest mention, from the pane that printed it"
    );
    assert_eq!(activity.activity_entries().len(), 1, "still one entry");
}

/// RED (T-05-RECENT-MODEL fix round, review P2) — **on Windows the spellings the writers produce
/// of one file are one key**: the verbatim prefixes `canonicalize` writes (drive and `UNC`), a
/// forward slash, and letter case; a character whose upper case is two characters is kept, and
/// two different files stay two keys. Named by platform, so every host pins Windows' table.
#[test]
fn the_windows_spellings_of_one_file_are_one_key() {
    let key = |text: &str| activity_key_on(Path::new(text), HostPlatform::Windows);
    let door_ready = key(r"C:\Proj\Notes.md");
    for spelling in [
        r"\\?\C:\Proj\Notes.md",
        r"c:\proj\notes.md",
        r"C:/PROJ/NOTES.MD",
        r"\\?\c:\proj/NOTES.md",
    ] {
        assert_eq!(key(spelling), door_ready, "{spelling} is the same file");
    }
    assert_eq!(
        key(r"\\?\UNC\server\share\a.md"),
        key(r"\\SERVER\share\A.md"),
        "the UNC verbatim form is the share's"
    );
    assert_ne!(
        key(r"C:\Proj\straße.md"),
        key(r"C:\Proj\STRASSE.md"),
        "a fold NTFS's one-to-one table does not make is not made"
    );
    assert_ne!(
        key(r"C:\Proj\Notes.md"),
        key(r"C:\Proj\Notes.txt"),
        "two files are two keys"
    );
}

/// RED (T-05-RECENT-MODEL fix round) — **elsewhere a name is its own key**: whether a volume folds
/// case only the disk can say, so macOS and other Unix match names as written.
#[test]
fn a_unix_name_is_its_own_key() {
    for platform in [HostPlatform::MacOs, HostPlatform::OtherUnix] {
        let key = |text: &str| activity_key_on(Path::new(text), platform);
        assert_eq!(key("/proj/Notes.md"), key("/proj/Notes.md"), "{platform:?}");
        assert_ne!(
            key("/proj/Notes.md"),
            key("/proj/notes.md"),
            "{platform:?}: no case is guessed"
        );
    }
}

/// RED (T-05-RECENT-MODEL fix round, review P2) — **a file mentioned in the resolver's spelling and
/// opened in the disk's canonical one is one entry, and the open reads it**, spelled as the latest
/// witness had it.
#[test]
fn a_mention_and_an_open_of_one_file_in_two_spellings_are_one_entry() {
    let mut activity = TabActivity::on_platform(HostPlatform::Windows);
    activity.note_mention(PathBuf::from(r"C:\Proj\Page.html"), SeatId(1), at(1));
    activity.note_person_open(
        PathBuf::from(r"\\?\c:\proj\page.HTML"),
        Some(SeatId(2)),
        at(2),
    );
    let entries = activity.activity_entries();
    assert_eq!(entries.len(), 1, "one file, one entry: {entries:?}");
    let entry = entries[0];
    assert!(
        entry.mentioned.is_some() && entry.opened.is_some(),
        "both witnesses"
    );
    assert!(!entry.unread, "and the open read it");
    assert_eq!(
        entry.path,
        PathBuf::from(r"\\?\c:\proj\page.HTML"),
        "the latest spelling"
    );
    assert!(
        activity.pin_activity(Path::new(r"C:/PROJ/PAGE.html"), true),
        "and any spelling of it names it"
    );
}
