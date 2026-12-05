//! The action log's store, run for real on its own worker over a scratch folder: a line reserved
//! before and completed once, its duration after it, its room held in the log itself — whatever
//! the disk's allocation unit — and given back, a slot let go uncompleted giving its room back, the
//! bound and the oldest evicted first, a log that cannot be written refusing the reservation, a
//! write that fails part way put back to room and its record counted once, a log taken over after
//! a writer that ended without its lines or in a fragment, and one writer per folder — the faults
//! injected through a disk that fails on cue.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::mpsc::channel;

use super::*;

/// A scratch folder of this test's own, removed when it lets go.
fn scratch(name: &str) -> crate::test_support::ScratchFolder {
    crate::test_support::ScratchFolder::create(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/tb-tests")
            .join(bt_testpath::unique_name(&format!(
                "folio-action-log-{name}"
            ))),
    )
}

/// The product's bounds.
const PRODUCT_BOUNDS: LogBounds = LogBounds {
    file_bytes: ACTION_LOG_FILE_BYTES,
    pending_lines: PENDING_LINES_LIMIT,
};

/// The log of `folder` on the disk itself, and its writer's thread.
fn started(folder: &Path, bounds: LogBounds) -> (ActionLogFile, JoinHandle<()>) {
    ActionLogFile::start_on_disk(folder.to_path_buf(), bounds, SystemDisk).expect("the writer")
}

/// **The log let go and its writer ended** — every slot must already be let go, or the writer
/// waits for it — so the folder's files are closed.
fn finished(log: ActionLogFile, writer: JoinHandle<()>) {
    drop(log);
    writer.join().expect("the writer ends");
}

/// The reservation's answer, as the transport would wait for it on its own thread. The writer
/// answers orders in the order they were handed over, so an answer — a refusal too — is also a
/// fence: every order before it has been carried out.
fn reserved(log: &ActionLogFile) -> Result<LogSlot, LogUnavailable> {
    let (answer, answered) = channel();
    log.reserve_line(move |slot| {
        let _ = answer.send(slot);
    })?;
    answered
        .recv()
        .expect("the writer answers every reservation")
}

/// Every line of the folder's file `name` as the reader's contract reads it: lines that are empty
/// or only spaces — the room of the lines out, and slack — skipped.
fn lines_in(folder: &Path, name: &str) -> Vec<String> {
    std::fs::read_to_string(folder.join(name))
        .unwrap_or_default()
        .lines()
        .filter(|line| !line.trim_matches(' ').is_empty())
        .map(str::to_owned)
        .collect()
}

/// The lines of the current file and the older one together, oldest first.
fn all_lines(folder: &Path) -> Vec<String> {
    let mut lines = lines_in(folder, ACTION_LOG_OLDER_NAME);
    lines.extend(lines_in(folder, ACTION_LOG_FILE_NAME));
    lines
}

/// A log as a writer that ended with `out` lines out left it: `lines` whole, then their room.
fn left_with_room(lines: &str, out: u64) -> Vec<u8> {
    let mut text = lines.as_bytes().to_vec();
    text.extend(std::iter::repeat_n(
        ROOM_FILLER,
        usize::try_from(out * ROOM_PER_LINE).expect("room"),
    ));
    text
}

/// The length of the folder's file `name`, `0` when it is not there.
fn bytes_of(folder: &Path, name: &str) -> u64 {
    std::fs::metadata(folder.join(name)).map_or(0, |meta| meta.len())
}

fn record(n: u64) -> String {
    format!(
        "1764800000 boot=b session=s child=1 run=1 program=claude op={n} tool=pane_list class=read outcome=ok"
    )
}

/// The operation numbers of the lines of `lines` that are records.
fn ops(lines: &[String]) -> Vec<u64> {
    lines
        .iter()
        .filter_map(|line| line.split(" op=").nth(1))
        .map(|op| {
            op.split(' ')
                .next()
                .expect("a number")
                .parse()
                .expect("a number")
        })
        .collect()
}

// ---------------------------------------------------------------------------
// A disk that fails on cue
// ---------------------------------------------------------------------------

/// The allocation unit of the test disk's block model.
const BLOCK: u64 = 4096;

/// **What the test disk does wrong**: files whose writes it refuses; the one write it lets only
/// `through` bytes of go down, refusing the `then` writes of that file after it; a write that
/// panics, as a writer's thread can; files it will not shrink; names a rename may not give; and,
/// when counted, how many free blocks the volume has left — a write is granted while it stays
/// inside the blocks its file already has, and refused at the first new block it would need past
/// the free ones.
#[derive(Default)]
struct DiskPlan {
    refused: HashSet<&'static str>,
    unshrinkable: HashSet<&'static str>,
    rename_refused_to: HashSet<&'static str>,
    short_once: Option<(&'static str, usize, usize)>,
    refusing: Option<(&'static str, usize)>,
    panic_next_write: bool,
    free_blocks: Option<u64>,
}

/// **The disk, with a plan of its failures** shared with the test that sets it.
#[derive(Clone, Default)]
struct FaultyDisk(Arc<Mutex<DiskPlan>>);

impl FaultyDisk {
    fn plan(&self) -> std::sync::MutexGuard<'_, DiskPlan> {
        self.0.lock().expect("the plan")
    }
}

/// A file of the faulty disk: the real file, the name it was opened by, and the plan.
struct FaultyFile {
    file: File,
    name: &'static str,
    plan: FaultyDisk,
}

impl FaultyFile {
    /// **The file the plan knows it as**: a next file is the log to be — the writer keeps writing
    /// through the handle it made the room with once the rename has made it the log — so the
    /// plan's faults of the log are its faults too.
    fn role(&self) -> &'static str {
        if self.name == ACTION_LOG_NEXT_NAME {
            ACTION_LOG_FILE_NAME
        } else {
            self.name
        }
    }
}

impl ActionLogDisk for FaultyDisk {
    type File = FaultyFile;

    fn open_log_file(&mut self, path: &Path) -> io::Result<FaultyFile> {
        let name = [
            ACTION_LOG_FILE_NAME,
            ACTION_LOG_OLDER_NAME,
            ACTION_LOG_LOCK_NAME,
            ACTION_LOG_NEXT_NAME,
        ]
        .into_iter()
        .find(|name| path.ends_with(name))
        .expect("one of the log's files");
        Ok(FaultyFile {
            file: SystemDisk.open_log_file(path)?,
            name,
            plan: self.clone(),
        })
    }

    fn rename_file(&mut self, worker: &WorkerCtx, from: &Path, to: &Path) -> io::Result<()> {
        let refused = self
            .plan()
            .rename_refused_to
            .iter()
            .any(|name| to.ends_with(name));
        if refused {
            return Err(io::Error::from(io::ErrorKind::PermissionDenied));
        }
        SystemDisk.rename_file(worker, from, to)
    }
}

impl ActionLogFileOps for FaultyFile {
    fn bytes_now(&mut self) -> io::Result<u64> {
        self.file.bytes_now()
    }

    fn write_at(&mut self, offset: u64, bytes: &[u8]) -> io::Result<usize> {
        let role = self.role();
        let mut plan = self.plan.plan();
        if plan.panic_next_write && role == ACTION_LOG_FILE_NAME {
            plan.panic_next_write = false;
            drop(plan);
            panic!("the disk's write unwinds the writer");
        }
        let full = || io::Error::from(io::ErrorKind::StorageFull);
        if plan.refused.contains(role) {
            return Err(full());
        }
        if let Some((name, left)) = plan.refusing
            && name == role
        {
            plan.refusing = (left > 1).then_some((name, left - 1));
            return Err(full());
        }
        let mut take = bytes.len();
        if let Some((name, through, then)) = plan.short_once
            && name == role
        {
            plan.short_once = None;
            plan.refusing = (then > 0).then_some((name, then));
            take = take.min(through);
        }
        if let Some(free) = plan.free_blocks {
            let length = self.file.bytes_now()?;
            let had = length.div_ceil(BLOCK);
            let wants = length.max(offset + take as u64).div_ceil(BLOCK);
            if wants - had > free {
                let granted = had * BLOCK;
                if offset >= granted {
                    return Err(full());
                }
                take = take.min(usize::try_from(granted - offset).expect("a block"));
            } else {
                plan.free_blocks = Some(free - (wants - had));
            }
        }
        drop(plan);
        self.file.write_at(offset, &bytes[..take])
    }

    fn read_at(&mut self, offset: u64, into: &mut [u8]) -> io::Result<usize> {
        self.file.read_at(offset, into)
    }

    fn cut_back_to(&mut self, length: u64) -> io::Result<()> {
        if self.plan.plan().unshrinkable.contains(self.role()) {
            return Err(io::Error::from(io::ErrorKind::PermissionDenied));
        }
        let before = self.file.bytes_now()?;
        self.file.cut_back_to(length)?;
        let mut plan = self.plan.plan();
        if let Some(free) = plan.free_blocks
            && length < before
        {
            plan.free_blocks = Some(free + before.div_ceil(BLOCK) - length.div_ceil(BLOCK));
        }
        Ok(())
    }

    fn sync_to_disk(&mut self, worker: &WorkerCtx) -> io::Result<()> {
        self.file.sync_to_disk(worker)
    }

    fn hold_exclusively(&mut self) -> io::Result<bool> {
        self.file.hold_exclusively()
    }
}

/// The log of `folder` on the faulty disk `disk`.
fn started_on(
    folder: &Path,
    bounds: LogBounds,
    disk: &FaultyDisk,
) -> (ActionLogFile, JoinHandle<()>) {
    ActionLogFile::start_on_disk(folder.to_path_buf(), bounds, disk.clone()).expect("the writer")
}

// ---------------------------------------------------------------------------
// The tests
// ---------------------------------------------------------------------------

/// **A reserved line's room is in the log before its slot is issued** (Q11; the review's P1):
/// each slot out lengthens the log by [`ROOM_PER_LINE`] bytes after its last line; a completion
/// takes the first of it and gives the rest back; and a disk that opens the log but will not take
/// the room's bytes refuses the reservation and leaves the file as it was, until it takes them
/// again.
#[test]
fn a_reservation_holds_its_room_in_the_log_or_is_refused() {
    let folder = scratch("room");
    let disk = FaultyDisk::default();
    let (log, writer) = started_on(&folder, PRODUCT_BOUNDS, &disk);
    let first = reserved(&log).expect("a slot");
    let second = reserved(&log).expect("a slot");
    assert_eq!(bytes_of(&folder, ACTION_LOG_FILE_NAME), 2 * ROOM_PER_LINE);
    first.complete(record(1));
    let fence = reserved(&log).expect("a fence: the first line is down");
    disk.plan().refused.insert(ACTION_LOG_FILE_NAME);
    assert_eq!(reserved(&log).err(), Some(LogUnavailable), "a full disk");
    let lines_end = std::fs::read(folder.join(ACTION_LOG_FILE_NAME))
        .expect("the log")
        .iter()
        .position(|byte| *byte == b'\n')
        .expect("a line") as u64
        + 1;
    assert_eq!(
        bytes_of(&folder, ACTION_LOG_FILE_NAME),
        lines_end + 2 * ROOM_PER_LINE,
        "the first line, then the second's room and the fence's: none made for the refused"
    );
    assert_eq!(reserved(&log).err(), Some(LogUnavailable), "still full");
    drop(fence);

    disk.plan().refused.clear();
    second.complete(record(2));
    let third = reserved(&log).expect("room again");
    third.complete(record(3));
    let _ = reserved(&log).expect("a fence");
    assert_eq!(ops(&lines_in(&folder, ACTION_LOG_FILE_NAME)), [1, 2, 3]);
    drop(log);
    writer.join().expect("the writer ends");
    let text = std::fs::read_to_string(folder.join(ACTION_LOG_FILE_NAME)).expect("the log");
    assert!(
        !text.ends_with("\n\n"),
        "a writer that ends gives every room back: {text:?}"
    );
}

/// **The room is the log's own, whatever the disk's allocation unit** (the review's P1, round 2;
/// plant 8's witness): on a volume with no free block left, a reservation is granted only while
/// its room fits the blocks the log already has, and refused at the first that would need a new
/// one — and every line granted is then written whole into its room, none lost after its effect.
#[test]
fn the_room_a_reservation_holds_is_the_logs_whatever_the_allocation_unit() {
    let folder = scratch("blocks");
    let disk = FaultyDisk::default();
    let (log, writer) = started_on(&folder, PRODUCT_BOUNDS, &disk);
    reserved(&log).expect("a slot").complete(record(1));
    let _ = reserved(&log).expect("a fence");
    disk.plan().free_blocks = Some(0);
    let mut granted = Vec::new();
    let mut refused = false;
    for _ in 0..2 * BLOCK / ROOM_PER_LINE {
        match reserved(&log) {
            Ok(slot) => granted.push(slot),
            Err(LogUnavailable) => {
                refused = true;
                break;
            }
        }
    }
    assert!(refused, "the first new block is refused");
    assert!(!granted.is_empty(), "the log's own block holds some rooms");
    let count = granted.len() as u64;
    for (n, slot) in (2..).zip(granted) {
        slot.complete(record(n));
    }
    let _ = reserved(&log);
    let lines = lines_in(&folder, ACTION_LOG_FILE_NAME);
    assert_eq!(
        ops(&lines),
        (1..=count + 1).collect::<Vec<_>>(),
        "every line granted is written: {lines:?}"
    );
    assert!(
        lines.iter().all(|line| !line.contains(" lost=")),
        "{lines:?}"
    );
    finished(log, writer);
}

/// **A line that could not be written is said by the next one** (MCN §3), once: the log refused
/// for three completions in a row, then given back — the next line says three were lost, and the
/// one after it says nothing of them.
#[test]
fn lines_that_could_not_be_written_are_said_once_by_the_next() {
    let folder = scratch("lost");
    let disk = FaultyDisk::default();
    let (log, writer) = started_on(&folder, PRODUCT_BOUNDS, &disk);
    let slots: Vec<LogSlot> = (0..3).map(|_| reserved(&log).expect("a slot")).collect();
    disk.plan().refused.insert(ACTION_LOG_FILE_NAME);
    for (n, slot) in (1..).zip(slots) {
        slot.complete(record(n));
    }
    assert_eq!(reserved(&log).err(), Some(LogUnavailable), "a fence");
    disk.plan().refused.clear();
    reserved(&log).expect("a slot").complete(record(4));
    reserved(&log).expect("a slot").complete(record(5));
    let _ = reserved(&log).expect("a fence");
    let lines = lines_in(&folder, ACTION_LOG_FILE_NAME);
    assert_eq!(lines.len(), 3, "{lines:?}");
    assert!(lines[0].ends_with(" lost=3"), "{lines:?}");
    assert!(lines[1].starts_with(&record(4)), "{lines:?}");
    assert!(lines[2].starts_with(&record(5)), "{lines:?}");
    finished(log, writer);
}

/// **A writer that ends without its lines leaves them to the next** (the review's P2, round 2;
/// plant 11's witness): the writer's thread unwinds in the middle of one line's write while
/// another slot is out, whose completion then has no writer to reach; the next writer of the
/// folder finds the two lines' room at the end of the file, gives it back, and its first line
/// says both were lost.
#[test]
fn a_writer_that_ended_without_its_lines_leaves_them_counted_to_the_next() {
    let folder = scratch("ended");
    let disk = FaultyDisk::default();
    let (log, writer) = started_on(&folder, PRODUCT_BOUNDS, &disk);
    reserved(&log).expect("a slot").complete(record(1));
    let first = reserved(&log).expect("a slot");
    let second = reserved(&log).expect("a slot");
    disk.plan().panic_next_write = true;
    first.complete(record(2));
    assert!(writer.join().is_err(), "the writer unwound");
    second.complete(record(3));
    drop(log);

    let (log, writer) = started(&folder, PRODUCT_BOUNDS);
    reserved(&log)
        .expect("the folder taken over")
        .complete(record(4));
    let _ = reserved(&log).expect("a fence");
    let lines = lines_in(&folder, ACTION_LOG_FILE_NAME);
    assert_eq!(lines.len(), 3, "{lines:?}");
    assert!(lines[0].starts_with(&record(1)), "{lines:?}");
    assert!(lines[1].ends_with(" lost=2"), "{lines:?}");
    assert!(lines[2].starts_with(&record(4)), "{lines:?}");
    finished(log, writer);
}

/// **A log taken over never glues a line onto a fragment** (the review's P2, round 2; plant 9's
/// witness): a log that ends in the fragment a crash left — alone, or with the room of the lines
/// that were out after it — begins the next writer's first line on a line of its own, and the room
/// is counted lost.
#[test]
fn a_log_taken_over_after_a_fragment_begins_its_next_line_on_its_own() {
    let whole = format!("{} ms=1\n", record(1));
    let fragment = &record(2)[..20];
    for room_after in [0, 2 * ROOM_PER_LINE - 20] {
        let folder = scratch("taken-over");
        let mut text = format!("{whole}{fragment}").into_bytes();
        text.extend(std::iter::repeat_n(
            ROOM_FILLER,
            usize::try_from(room_after).expect("room"),
        ));
        std::fs::write(folder.join(ACTION_LOG_FILE_NAME), text).expect("a crashed log");
        let (log, writer) = started(&folder, PRODUCT_BOUNDS);
        reserved(&log).expect("a slot").complete(record(3));
        let _ = reserved(&log).expect("a fence");
        let lines = lines_in(&folder, ACTION_LOG_FILE_NAME);
        let mut expected = vec![whole.trim_end().to_owned(), fragment.to_owned()];
        if room_after > 0 {
            assert!(lines[2].ends_with(" lost=2"), "{lines:?}");
            expected.push(lines[2].clone());
        }
        assert_eq!(lines[..expected.len()], expected[..], "{lines:?}");
        assert_eq!(lines.len(), expected.len() + 1, "{lines:?}");
        assert!(lines[expected.len()].starts_with(&record(3)), "{lines:?}");
        finished(log, writer);
    }
}

/// **A rotation left part way is finished or undone by the next writer** (the review's P2, round
/// 3; plant 12's witness): a writer gone with two lines out at each point of a rotation — the next
/// file's room made, the current file not yet moved; the current file moved to the older name,
/// the next not yet named; both moved, the older file's room not yet given back — and the next
/// writer finds exactly one file's room and says the two lines once: the next file removed when
/// the current one is there, named the current one when it is not; the older file's room given
/// back and never counted.
#[test]
fn a_rotation_left_part_way_is_finished_or_undone_by_the_next_writer() {
    let whole = format!("{} ms=1\n", record(1));
    let older_before = format!("{} ms=1\n", record(0));
    /// The current, next and older files as the writer that ended left them; `None`: no such file.
    type LeftFiles = (Option<Vec<u8>>, Option<Vec<u8>>, Vec<u8>);
    let states: [LeftFiles; 3] = [
        (
            Some(left_with_room(&whole, 2)),
            Some(left_with_room("", 2)),
            older_before.clone().into_bytes(),
        ),
        (None, Some(left_with_room("", 2)), left_with_room(&whole, 2)),
        (Some(left_with_room("", 2)), None, left_with_room(&whole, 2)),
    ];
    for (current, next, older) in states {
        let folder = scratch("rotation-left");
        for (name, text) in [
            (ACTION_LOG_FILE_NAME, &current),
            (ACTION_LOG_NEXT_NAME, &next),
            (ACTION_LOG_OLDER_NAME, &Some(older.clone())),
        ] {
            if let Some(text) = text {
                std::fs::write(folder.join(name), text).expect("a file left");
            }
        }
        let (log, writer) = started(&folder, PRODUCT_BOUNDS);
        reserved(&log)
            .expect("the folder taken over")
            .complete(record(2));
        let _ = reserved(&log).expect("a fence");
        finished(log, writer);
        let lines = all_lines(&folder);
        let lost: Vec<&String> = lines
            .iter()
            .filter(|line| line.contains(" lost="))
            .collect();
        assert_eq!(lost.len(), 1, "said once: {lines:?}");
        assert!(lost[0].ends_with(" lost=2"), "{lines:?}");
        assert!(ops(&lines).ends_with(&[1, 2]), "{lines:?}");
        assert!(!folder.join(ACTION_LOG_NEXT_NAME).exists(), "{lines:?}");
        let older = std::fs::read(folder.join(ACTION_LOG_OLDER_NAME)).expect("the older file");
        assert!(
            !older.ends_with(b"\n\n"),
            "the older file's room given back"
        );
    }
}

/// **A rotation whose last rename is refused goes on in the next file** (the review's P2, round
/// 3): the current file moved to the older name, the next one cannot take the current name — the
/// writer keeps writing its lines into the next file, refuses reservations until the name is
/// taken, and then goes on; or, ended in that state, leaves the next file to its successor, which
/// names it the log. No line is lost or counted lost.
#[test]
fn a_rotation_whose_last_rename_is_refused_goes_on_in_the_next_file() {
    for ended_there in [false, true] {
        let folder = scratch("rename-refused");
        let disk = FaultyDisk::default();
        let bounds = LogBounds {
            file_bytes: 3 * ROOM_PER_LINE,
            pending_lines: PENDING_LINES_LIMIT,
        };
        let (log, writer) = started_on(&folder, bounds, &disk);
        disk.plan().rename_refused_to.insert(ACTION_LOG_FILE_NAME);
        let mut n = 1;
        loop {
            match reserved(&log) {
                Ok(slot) => slot.complete(record(n)),
                Err(LogUnavailable) => break,
            }
            n += 1;
            assert!(n < 20, "a rotation came and its rename was refused");
        }
        assert!(folder.join(ACTION_LOG_NEXT_NAME).exists());
        assert!(!folder.join(ACTION_LOG_FILE_NAME).exists());
        let (log, writer) = if ended_there {
            finished(log, writer);
            started(&folder, bounds)
        } else {
            disk.plan().rename_refused_to.clear();
            (log, writer)
        };
        reserved(&log).expect("named now").complete(record(n));
        let _ = reserved(&log).expect("a fence");
        finished(log, writer);
        let lines = all_lines(&folder);
        assert!(
            lines.iter().all(|line| !line.contains(" lost=")),
            "{lines:?}"
        );
        let kept = ops(&lines);
        let first = kept[0];
        assert_eq!(kept, (first..=n).collect::<Vec<_>>(), "{lines:?}");
        assert!(!folder.join(ACTION_LOG_NEXT_NAME).exists());
    }
}

/// **Room a line did not use is never counted lost** (the review's P2, round 3; plant 14's
/// witness): a log that will not shrink, six lines reserved and written whole — each leaves the
/// room it did not use, made slack; the writer ends, the room of its fence made slack too; the
/// next writer counts nothing, and the slack is skipped by the reader.
#[test]
fn room_a_line_did_not_use_is_slack_and_never_counted() {
    let folder = scratch("slack");
    let disk = FaultyDisk::default();
    let (log, writer) = started_on(&folder, PRODUCT_BOUNDS, &disk);
    let slots: Vec<LogSlot> = (0..6).map(|_| reserved(&log).expect("a slot")).collect();
    disk.plan().unshrinkable.insert(ACTION_LOG_FILE_NAME);
    for (n, slot) in (1..).zip(slots) {
        slot.complete(record(n));
    }
    let _ = reserved(&log).expect("a fence");
    finished(log, writer);
    let left = std::fs::read(folder.join(ACTION_LOG_FILE_NAME)).expect("the log");
    assert!(left.ends_with(&[ROOM_SLACK]), "slack, not room, at the end");

    let (log, writer) = started(&folder, PRODUCT_BOUNDS);
    reserved(&log)
        .expect("the folder taken over")
        .complete(record(7));
    let _ = reserved(&log).expect("a fence");
    finished(log, writer);
    let lines = lines_in(&folder, ACTION_LOG_FILE_NAME);
    assert_eq!(ops(&lines), (1..=7).collect::<Vec<_>>(), "{lines:?}");
    assert!(
        lines.iter().all(|line| !line.contains(" lost=")),
        "{lines:?}"
    );
}

/// **The count a takeover finds stands in the log before anything else** (the review's P2, round
/// 3; plant 13's witness): a writer that left two lines out; the next writer takes the folder over
/// and writes no line — its one slot let go, or its reservation refused by a disk that takes no
/// write — and ends; the writer after it still finds the two said, once.
#[test]
fn a_takeovers_count_stands_though_its_writer_writes_no_line() {
    let whole = format!("{} ms=1\n", record(1));
    for refused in [false, true] {
        let folder = scratch("count-stands");
        std::fs::write(folder.join(ACTION_LOG_FILE_NAME), left_with_room(&whole, 2))
            .expect("a log left with two lines out");
        let disk = FaultyDisk::default();
        if refused {
            disk.plan().refused.insert(ACTION_LOG_FILE_NAME);
        }
        let (log, writer) = started_on(&folder, PRODUCT_BOUNDS, &disk);
        let answer = reserved(&log);
        assert_eq!(answer.is_err(), refused);
        drop(answer);
        finished(log, writer);

        let (log, writer) = started(&folder, PRODUCT_BOUNDS);
        reserved(&log).expect("a slot").complete(record(3));
        let _ = reserved(&log).expect("a fence");
        finished(log, writer);
        let lines = lines_in(&folder, ACTION_LOG_FILE_NAME);
        assert_eq!(lines.len(), 3, "{lines:?}");
        assert_eq!(lines[0], whole.trim_end(), "{lines:?}");
        assert!(lines[1].ends_with(" lost=2"), "{lines:?}");
        assert!(lines[2].starts_with(&record(3)), "{lines:?}");
    }
}

/// **The room of the lines out is bounded by one file's budget too** (the review's doc item): at
/// a budget with room for three lines, a fourth reservation is refused though fewer than
/// [`PENDING_LINES_LIMIT`] are out, and granted once one is let go; at the product's budget the
/// lower bound is 2,335 lines.
#[test]
fn the_lines_out_are_bounded_by_one_files_budget() {
    assert_eq!(
        (ACTION_LOG_FILE_BYTES / ROOM_PER_LINE).min(PENDING_LINES_LIMIT as u64),
        2_335
    );
    let folder = scratch("budget-bound");
    let bounds = LogBounds {
        file_bytes: 3 * ROOM_PER_LINE,
        pending_lines: PENDING_LINES_LIMIT,
    };
    let (log, writer) = started(&folder, bounds);
    let mut open: Vec<LogSlot> = (0..3).map(|_| reserved(&log).expect("a slot")).collect();
    assert_eq!(
        reserved(&log).err(),
        Some(LogUnavailable),
        "a fourth's room"
    );
    drop(open.pop());
    open.push(reserved(&log).expect("room again"));
    drop(open);
    finished(log, writer);
}

/// **A write that fails part way leaves no fragment** (the review's P2): the record's first bytes
/// go down, the rest is refused — the bytes are put back to room, the record is counted lost, and
/// the next line says so.
#[test]
fn a_write_that_fails_part_way_is_put_back_to_its_line_boundary() {
    let folder = scratch("short");
    let disk = FaultyDisk::default();
    let (log, writer) = started_on(&folder, PRODUCT_BOUNDS, &disk);
    reserved(&log).expect("a slot").complete(record(1));
    let slot = reserved(&log).expect("a slot");
    disk.plan().short_once = Some((ACTION_LOG_FILE_NAME, 20, 1));
    slot.complete(record(2));
    reserved(&log).expect("a slot").complete(record(3));
    let _ = reserved(&log).expect("a fence");
    let lines = lines_in(&folder, ACTION_LOG_FILE_NAME);
    assert_eq!(lines.len(), 3, "{lines:?}");
    assert!(lines[0].starts_with(&record(1)));
    assert!(lines[1].ends_with(" lost=1"), "{lines:?}");
    assert!(lines[2].starts_with(&record(3)), "{lines:?}");
    finished(log, writer);
}

/// **A fragment that cannot be put back is closed off**: the putting back refused too, the next
/// line begins on a line of its own after the fragment, and says the record that was lost.
#[test]
fn a_fragment_that_cannot_be_put_back_is_closed_by_the_next_line() {
    let folder = scratch("torn");
    let disk = FaultyDisk::default();
    let (log, writer) = started_on(&folder, PRODUCT_BOUNDS, &disk);
    let slot = reserved(&log).expect("a slot");
    disk.plan().short_once = Some((ACTION_LOG_FILE_NAME, 20, 2));
    slot.complete(record(1));
    reserved(&log).expect("a slot").complete(record(2));
    let _ = reserved(&log).expect("a fence");
    let lines = lines_in(&folder, ACTION_LOG_FILE_NAME);
    assert_eq!(lines.len(), 3, "{lines:?}");
    assert_eq!(lines[0], record(1)[..20], "the fragment, alone on its line");
    assert!(lines[1].ends_with(" lost=1"), "{lines:?}");
    assert!(lines[2].starts_with(&record(2)), "{lines:?}");
    finished(log, writer);
}

/// **A notice that went down whole has said its lines** (the review's P2, round 2; plant 10's
/// witness): three records lost, the next write fails past the notice's line break and cannot be
/// put back — the notice stands, so the line after says only the one record that failed with it,
/// not the three again.
#[test]
fn a_notice_that_stands_after_a_failed_write_is_not_said_again() {
    let folder = scratch("said");
    let disk = FaultyDisk::default();
    let (log, writer) = started_on(&folder, PRODUCT_BOUNDS, &disk);
    let slots: Vec<LogSlot> = (0..3).map(|_| reserved(&log).expect("a slot")).collect();
    disk.plan().refused.insert(ACTION_LOG_FILE_NAME);
    for (n, slot) in (1..).zip(slots) {
        slot.complete(record(n));
    }
    assert_eq!(reserved(&log).err(), Some(LogUnavailable), "a fence");
    disk.plan().refused.clear();
    let slot = reserved(&log).expect("a slot");
    let notice = lost_records_line(3).len() + 1;
    disk.plan().short_once = Some((ACTION_LOG_FILE_NAME, notice + 12, 2));
    slot.complete(record(4));
    reserved(&log).expect("a slot").complete(record(5));
    let _ = reserved(&log).expect("a fence");
    let lines = lines_in(&folder, ACTION_LOG_FILE_NAME);
    assert_eq!(lines.len(), 4, "{lines:?}");
    assert!(lines[0].ends_with(" lost=3"), "{lines:?}");
    assert_eq!(lines[1], record(4)[..12], "{lines:?}");
    assert!(lines[2].ends_with(" lost=1"), "{lines:?}");
    assert!(lines[3].starts_with(&record(5)), "{lines:?}");
    finished(log, writer);
}

/// **A line is reserved, then completed once**: the file holds nothing for a reservation, the
/// record with its duration after it once completed through its slot, and nothing more for a
/// second completion order of the same slot number or one never reserved (plant 4's witness: the
/// writer, not only the slot's type, keeps the once).
#[test]
fn a_line_is_reserved_then_completed_once() {
    let folder = scratch("once");
    let (log, writer) = started(&folder, PRODUCT_BOUNDS);
    let slot = reserved(&log).expect("a slot");
    let number = slot.number();
    let _ = reserved(&log).expect("a fence");
    assert!(
        lines_in(&folder, ACTION_LOG_FILE_NAME).is_empty(),
        "nothing yet"
    );
    slot.complete(record(1));
    for (again, line) in [(number, record(2)), (number + 100, record(3))] {
        log.orders
            .send(LogOrder::Settle {
                slot: again,
                line,
                life: SlotLife::default(),
            })
            .expect("the writer");
    }
    let _ = reserved(&log).expect("a fence");
    let lines = lines_in(&folder, ACTION_LOG_FILE_NAME);
    assert_eq!(lines.len(), 1, "{lines:?}");
    let (head, took) = lines[0].rsplit_once(" ms=").expect("its duration");
    assert_eq!(head, record(1));
    assert!(took.parse::<u64>().is_ok(), "{took}");
    finished(log, writer);
}

/// **The bound holds, and the oldest go first**: past a file's budget the file becomes the older
/// one, replacing the older one before it; the two together hold the newest lines in order, and
/// neither is past its budget.
#[test]
fn the_log_keeps_its_bound_and_evicts_the_oldest_first() {
    let folder = scratch("bound");
    let budget = 4 * ROOM_PER_LINE;
    let bounds = LogBounds {
        file_bytes: budget,
        pending_lines: PENDING_LINES_LIMIT,
    };
    let (log, writer) = started(&folder, bounds);
    for n in 1..=40 {
        reserved(&log).expect("a slot").complete(record(n));
    }
    let _ = reserved(&log).expect("a fence");
    let older = lines_in(&folder, ACTION_LOG_OLDER_NAME);
    let current = lines_in(&folder, ACTION_LOG_FILE_NAME);
    assert!(!older.is_empty() && !current.is_empty());
    for name in [ACTION_LOG_FILE_NAME, ACTION_LOG_OLDER_NAME] {
        let size = bytes_of(&folder, name);
        assert!(size <= budget, "{name}: {size}");
    }
    let kept: Vec<u64> = ops(&older).into_iter().chain(ops(&current)).collect();
    let first = kept[0];
    assert!(first > 1, "the oldest were evicted");
    assert_eq!(
        kept,
        (first..=40).collect::<Vec<_>>(),
        "in order, none lost"
    );
    finished(log, writer);
}

/// **A log that cannot be written refuses the reservation** (Q11's default): the log's name taken
/// by a folder, and the data folder's name taken by a file — each refused; and once the log can be
/// written again, reservations are answered again.
#[test]
fn a_log_that_cannot_be_written_refuses_the_reservation() {
    let folder = scratch("unwritable");
    std::fs::create_dir_all(folder.join(ACTION_LOG_FILE_NAME)).expect("a folder in its place");
    let (log, writer) = started(&folder, PRODUCT_BOUNDS);
    assert_eq!(reserved(&log).err(), Some(LogUnavailable));
    assert_eq!(reserved(&log).err(), Some(LogUnavailable));
    std::fs::remove_dir(folder.join(ACTION_LOG_FILE_NAME)).expect("the folder taken away");
    assert!(reserved(&log).is_ok(), "writable again");
    finished(log, writer);

    let blocked = scratch("not-a-folder");
    let data = blocked.join("data");
    std::fs::write(&data, b"a file where the data folder goes").expect("a file");
    let (log, writer) = started(&data, PRODUCT_BOUNDS);
    assert_eq!(reserved(&log).err(), Some(LogUnavailable));
    finished(log, writer);
}

/// **At the rotation boundary the budget counts every byte a write puts down**: lost lines said
/// by a line that also needs the notice before it still keep each file within its budget, and the
/// records kept after the failure are whole and in order.
#[test]
fn the_budget_counts_the_lost_notice_at_the_rotation_boundary() {
    let folder = scratch("boundary");
    let disk = FaultyDisk::default();
    let budget = 3 * ROOM_PER_LINE;
    let bounds = LogBounds {
        file_bytes: budget,
        pending_lines: PENDING_LINES_LIMIT,
    };
    let (log, writer) = started_on(&folder, bounds, &disk);
    for n in 1..=30 {
        // The answer is a fence: the line before this one is down before the plan changes.
        let slot = reserved(&log).expect("a slot");
        if n % 4 == 0 {
            disk.plan().short_once = Some((ACTION_LOG_FILE_NAME, 30, 1));
        }
        slot.complete(record(n));
    }
    let _ = reserved(&log).expect("a fence");
    for name in [ACTION_LOG_FILE_NAME, ACTION_LOG_OLDER_NAME] {
        let size = bytes_of(&folder, name);
        assert!(size <= budget, "{name}: {size}");
        for line in lines_in(&folder, name) {
            assert!(
                line.ends_with(" lost=1") || line.contains(" ms="),
                "a whole line: {line}"
            );
        }
    }
    let kept: Vec<u64> = ops(&lines_in(&folder, ACTION_LOG_OLDER_NAME))
        .into_iter()
        .chain(ops(&lines_in(&folder, ACTION_LOG_FILE_NAME)))
        .collect();
    assert!(kept.iter().all(|n| n % 4 != 0), "{kept:?}");
    assert!(kept.windows(2).all(|pair| pair[0] < pair[1]), "{kept:?}");
    assert_eq!(kept.last(), Some(&30));
    finished(log, writer);
}

/// **One writer per data folder** (the review's P2): a second log of the same folder refuses every
/// reservation while the first writer holds it, and takes the folder over once that writer has
/// ended; the lines of both stay whole and in order across their rotations.
#[test]
fn a_second_writer_of_a_folder_is_refused_until_the_first_has_ended() {
    let folder = scratch("one-writer");
    let bounds = LogBounds {
        file_bytes: 4 * ROOM_PER_LINE,
        pending_lines: PENDING_LINES_LIMIT,
    };
    let (first, first_writer) = started(&folder, bounds);
    let (second, second_writer) = started(&folder, bounds);
    for n in 1..=10 {
        reserved(&first)
            .expect("the first holds it")
            .complete(record(n));
        assert_eq!(reserved(&second).err(), Some(LogUnavailable), "held");
    }
    let _ = reserved(&first).expect("a fence");
    finished(first, first_writer);
    for n in 11..=20 {
        reserved(&second)
            .expect("the folder taken over")
            .complete(record(n));
    }
    let _ = reserved(&second).expect("a fence");
    let kept: Vec<u64> = ops(&lines_in(&folder, ACTION_LOG_OLDER_NAME))
        .into_iter()
        .chain(ops(&lines_in(&folder, ACTION_LOG_FILE_NAME)))
        .collect();
    let first_kept = kept[0];
    assert_eq!(kept, (first_kept..=20).collect::<Vec<_>>(), "none lost");
    finished(second, second_writer);
}

/// **Too many lines reserved and not completed refuse the next** — the bound reached with nothing
/// evictable — until one completes, or one is let go uncompleted: a slot whose call never reached
/// the face gives its room back and writes nothing.
#[test]
fn too_many_open_lines_refuse_the_next_reservation() {
    let folder = scratch("pending");
    let bounds = LogBounds {
        file_bytes: ACTION_LOG_FILE_BYTES,
        pending_lines: 8,
    };
    let (log, writer) = started(&folder, bounds);
    let mut open = Vec::new();
    for _ in 0..8 {
        open.push(reserved(&log).expect("a slot"));
    }
    assert_eq!(reserved(&log).err(), Some(LogUnavailable));
    open.pop().expect("one").complete(record(1));
    let again = reserved(&log).expect("room for one");
    assert_eq!(reserved(&log).err(), Some(LogUnavailable));
    drop(again);
    drop(open.pop().expect("one"));
    let _ = reserved(&log).expect("released room");
    let _ = reserved(&log).expect("released room");
    assert_eq!(
        lines_in(&folder, ACTION_LOG_FILE_NAME).len(),
        1,
        "a release writes nothing"
    );
    drop(open);
    finished(log, writer);
}
