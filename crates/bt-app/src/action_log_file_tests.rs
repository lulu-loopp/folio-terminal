//! The action log's store, run for real on its own worker over a scratch folder: a line reserved
//! before and completed once, its duration after it, its room held on the disk and given back, a
//! slot let go uncompleted giving its room back, the bound and the oldest evicted first, a log
//! that cannot be written — or a disk that will not hold a line's room — refusing the
//! reservation, a write that fails part way leaving a line boundary and its record counted, and
//! one writer per folder.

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
/// answers orders in the order they were handed over, so an answer is also a fence: every order
/// before it has been carried out.
fn reserved(log: &ActionLogFile) -> Result<LogSlot, LogUnavailable> {
    let (answer, answered) = channel();
    log.reserve_line(move |slot| {
        let _ = answer.send(slot);
    })?;
    answered
        .recv()
        .expect("the writer answers every reservation")
}

/// Every line of the folder's file `name`.
fn lines_in(folder: &Path, name: &str) -> Vec<String> {
    std::fs::read_to_string(folder.join(name))
        .unwrap_or_default()
        .lines()
        .map(str::to_owned)
        .collect()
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

/// **What the test disk does wrong**, by file name: writes it refuses as a full disk would, the
/// one write it lets only `n` bytes through before the next fails, and files it will not cut.
#[derive(Default)]
struct DiskPlan {
    full: HashSet<&'static str>,
    short_once: Option<(&'static str, usize)>,
    short_taken: bool,
    uncuttable: HashSet<&'static str>,
}

/// **The disk, with a plan of its failures** shared with the test that sets it.
#[derive(Clone, Default)]
struct FaultyDisk(Arc<Mutex<DiskPlan>>);

impl FaultyDisk {
    fn plan(&self) -> std::sync::MutexGuard<'_, DiskPlan> {
        self.0.lock().expect("the plan")
    }
}

/// A file of the faulty disk: the real file, its name, and the plan.
struct FaultyFile {
    file: File,
    name: &'static str,
    plan: FaultyDisk,
}

impl ActionLogDisk for FaultyDisk {
    type File = FaultyFile;

    fn open_log_file(&mut self, path: &Path) -> io::Result<FaultyFile> {
        let name = [
            ACTION_LOG_FILE_NAME,
            ACTION_LOG_OLDER_NAME,
            ACTION_LOG_LOCK_NAME,
            ACTION_LOG_ROOM_NAME,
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
}

impl ActionLogFileOps for FaultyFile {
    fn bytes_now(&mut self) -> io::Result<u64> {
        self.file.bytes_now()
    }

    fn write_at_end(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let mut plan = self.plan.plan();
        if plan.full.contains(self.name) {
            return Err(io::Error::from(io::ErrorKind::StorageFull));
        }
        if let Some((name, through)) = plan.short_once
            && name == self.name
        {
            if plan.short_taken {
                plan.short_once = None;
                plan.short_taken = false;
                return Err(io::Error::from(io::ErrorKind::StorageFull));
            }
            plan.short_taken = true;
            return self.file.write_at_end(&bytes[..through.min(bytes.len())]);
        }
        drop(plan);
        self.file.write_at_end(bytes)
    }

    fn cut_back_to(&mut self, length: u64) -> io::Result<()> {
        if self.plan.plan().uncuttable.contains(self.name) {
            return Err(io::Error::from(io::ErrorKind::PermissionDenied));
        }
        self.file.cut_back_to(length)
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

/// **A reserved line's room is on the disk before its slot is issued** (Q11; the review's P1):
/// each slot out holds [`ROOM_PER_LINE`] bytes of the room file, written; a completion gives its
/// room back; and a disk that opens the files but will not take the room's bytes — a full volume
/// — refuses the reservation and writes nothing, until it takes them again (plant 8's witness).
#[test]
fn a_reservation_holds_its_room_on_the_disk_or_is_refused() {
    let folder = scratch("room");
    let disk = FaultyDisk::default();
    let (log, writer) = started_on(&folder, PRODUCT_BOUNDS, &disk);
    let first = reserved(&log).expect("a slot");
    let second = reserved(&log).expect("a slot");
    assert_eq!(bytes_of(&folder, ACTION_LOG_ROOM_NAME), 2 * ROOM_PER_LINE);
    first.complete(record(1));

    disk.plan().full.insert(ACTION_LOG_ROOM_NAME);
    assert_eq!(reserved(&log).err(), Some(LogUnavailable), "a full disk");
    assert_eq!(
        bytes_of(&folder, ACTION_LOG_ROOM_NAME),
        ROOM_PER_LINE,
        "the second's"
    );
    assert_eq!(reserved(&log).err(), Some(LogUnavailable), "still full");
    assert_eq!(ops(&lines_in(&folder, ACTION_LOG_FILE_NAME)), [1]);

    disk.plan().full.clear();
    second.complete(record(2));
    let third = reserved(&log).expect("room again");
    assert_eq!(
        bytes_of(&folder, ACTION_LOG_ROOM_NAME),
        ROOM_PER_LINE,
        "the third's"
    );
    third.complete(record(3));
    let _ = reserved(&log).expect("a fence");
    assert_eq!(ops(&lines_in(&folder, ACTION_LOG_FILE_NAME)), [1, 2, 3]);
    assert_eq!(
        bytes_of(&folder, ACTION_LOG_ROOM_NAME),
        ROOM_PER_LINE,
        "only the fence's own"
    );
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

/// **A line that could not be written is said by the next one** (MCN §3), once: the log refused
/// for three completions in a row, then given back — the next line says three were lost, and the
/// one after it says nothing of them.
#[test]
fn lines_that_could_not_be_written_are_said_once_by_the_next() {
    let folder = scratch("lost");
    let disk = FaultyDisk::default();
    let (log, writer) = started_on(&folder, PRODUCT_BOUNDS, &disk);
    let slots: Vec<LogSlot> = (0..3).map(|_| reserved(&log).expect("a slot")).collect();
    disk.plan().full.insert(ACTION_LOG_FILE_NAME);
    for (n, slot) in (1..).zip(slots) {
        slot.complete(record(n));
    }
    let _ = reserved(&log).expect("a fence: the room is not the log");
    disk.plan().full.clear();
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

/// **A completion that never reached the writer is counted, not dropped** (the review's P2): a
/// slot whose writer has ended counts its line unsent, and a writer finding lines counted unsent
/// says so with its next line.
#[test]
fn a_completion_that_cannot_reach_the_writer_is_counted_lost() {
    let (orders, gone) = channel();
    drop(gone);
    let unsent = Arc::new(AtomicU64::new(0));
    line_slot(orders, Arc::clone(&unsent), 1, SlotLife::default()).complete(record(1));
    assert_eq!(unsent.load(Ordering::Acquire), 1);

    let folder = scratch("unsent");
    let (log, writer) = started(&folder, PRODUCT_BOUNDS);
    log.unsent_lines.fetch_add(2, Ordering::AcqRel);
    reserved(&log).expect("a slot").complete(record(2));
    let _ = reserved(&log).expect("a fence");
    reserved(&log).expect("a slot").complete(record(3));
    let _ = reserved(&log).expect("a fence");
    let lines = lines_in(&folder, ACTION_LOG_FILE_NAME);
    assert_eq!(lines.len(), 3, "{lines:?}");
    assert!(lines[0].ends_with(" lost=2"), "{lines:?}");
    assert!(lines[1].starts_with(&record(2)), "{lines:?}");
    assert!(lines[2].starts_with(&record(3)), "{lines:?}");
    finished(log, writer);
}

/// **A write that fails part way leaves no fragment** (the review's P2): the record's first bytes
/// go down, the rest is refused — the file is cut back to the line before it, the record is
/// counted lost, and the next line says so on a line of its own.
#[test]
fn a_write_that_fails_part_way_is_cut_back_to_its_line_boundary() {
    let folder = scratch("short");
    let disk = FaultyDisk::default();
    let (log, writer) = started_on(&folder, PRODUCT_BOUNDS, &disk);
    reserved(&log).expect("a slot").complete(record(1));
    let _ = reserved(&log).expect("a fence");
    let before = bytes_of(&folder, ACTION_LOG_FILE_NAME);
    disk.plan().short_once = Some((ACTION_LOG_FILE_NAME, 20));
    reserved(&log).expect("a slot").complete(record(2));
    let _ = reserved(&log).expect("a fence");
    assert_eq!(bytes_of(&folder, ACTION_LOG_FILE_NAME), before, "cut back");
    reserved(&log).expect("a slot").complete(record(3));
    let _ = reserved(&log).expect("a fence");
    let lines = lines_in(&folder, ACTION_LOG_FILE_NAME);
    assert_eq!(lines.len(), 3, "{lines:?}");
    assert!(lines[0].starts_with(&record(1)));
    assert!(lines[1].ends_with(" lost=1"), "{lines:?}");
    assert!(lines[2].starts_with(&record(3)), "{lines:?}");
    finished(log, writer);
}

/// **A fragment that cannot be cut back is closed off**: the cut refused too, the next line begins
/// on a line of its own after the fragment, and says the record that was lost.
#[test]
fn a_fragment_that_cannot_be_cut_is_closed_by_the_next_line() {
    let folder = scratch("torn");
    let disk = FaultyDisk::default();
    let (log, writer) = started_on(&folder, PRODUCT_BOUNDS, &disk);
    let slot = reserved(&log).expect("a slot");
    {
        let mut plan = disk.plan();
        plan.short_once = Some((ACTION_LOG_FILE_NAME, 20));
        plan.uncuttable.insert(ACTION_LOG_FILE_NAME);
    }
    slot.complete(record(1));
    let _ = reserved(&log).expect("a fence");
    disk.plan().uncuttable.clear();
    reserved(&log).expect("a slot").complete(record(2));
    let _ = reserved(&log).expect("a fence");
    let lines = lines_in(&folder, ACTION_LOG_FILE_NAME);
    assert_eq!(lines.len(), 3, "{lines:?}");
    assert_eq!(lines[0], record(1)[..20], "the fragment, alone on its line");
    assert!(lines[1].ends_with(" lost=1"), "{lines:?}");
    assert!(lines[2].starts_with(&record(2)), "{lines:?}");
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
            disk.plan().short_once = Some((ACTION_LOG_FILE_NAME, 30));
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
