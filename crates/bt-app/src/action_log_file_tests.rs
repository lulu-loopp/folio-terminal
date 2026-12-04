//! The action log's store, run for real on its own worker over a scratch folder: a line reserved
//! before and completed once, its duration after it, a slot let go uncompleted released, the bound
//! and the oldest evicted first, a file that cannot be written refusing the reservation, and a
//! lost line said by the next one.

use std::path::PathBuf;
use std::sync::mpsc::channel;

use bt_workbench::tool_face::action_log::ACTION_RECORD_BOUND;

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

/// Every line of the folder's current file.
fn lines_in(folder: &Path, name: &str) -> Vec<String> {
    std::fs::read_to_string(folder.join(name))
        .unwrap_or_default()
        .lines()
        .map(str::to_owned)
        .collect()
}

fn record(n: u64) -> String {
    format!(
        "1764800000 boot=b session=s child=1 run=1 program=claude op={n} tool=pane_list class=read outcome=ok"
    )
}

/// **A line is reserved, then completed once**: the file holds nothing for a reservation, the
/// record with its duration after it once completed through its slot, and nothing more for a
/// second completion order of the same slot number or one never reserved (plant 4's witness: the
/// writer, not only the slot's type, keeps the once).
#[test]
fn a_line_is_reserved_then_completed_once() {
    let folder = scratch("once");
    let log = ActionLogFile::start(folder.to_path_buf()).expect("the writer");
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
}

/// **The bound holds, and the oldest go first**: past a file's budget the file becomes the older
/// one, replacing the older one before it; the two together hold the newest lines in order, and
/// neither is past its budget.
#[test]
fn the_log_keeps_its_bound_and_evicts_the_oldest_first() {
    let folder = scratch("bound");
    let budget = 4 * ACTION_RECORD_BOUND as u64;
    let log = ActionLogFile::start_with_budget(folder.to_path_buf(), budget).expect("the writer");
    for n in 1..=40 {
        reserved(&log).expect("a slot").complete(record(n));
    }
    let _ = reserved(&log).expect("a fence");
    let older = lines_in(&folder, ACTION_LOG_OLDER_NAME);
    let current = lines_in(&folder, ACTION_LOG_FILE_NAME);
    assert!(!older.is_empty() && !current.is_empty());
    for name in [ACTION_LOG_FILE_NAME, ACTION_LOG_OLDER_NAME] {
        let size = std::fs::metadata(folder.join(name)).expect("a file").len();
        assert!(size <= budget, "{name}: {size}");
    }
    let kept: Vec<u64> = older
        .iter()
        .chain(&current)
        .map(|line| {
            let op = line.split(" op=").nth(1).expect("an op");
            op.split(' ')
                .next()
                .expect("a number")
                .parse()
                .expect("a number")
        })
        .collect();
    let newest = *kept.last().expect("lines");
    assert_eq!(newest, 40);
    let first = kept[0];
    assert!(first > 1, "the oldest were evicted");
    assert_eq!(
        kept,
        (first..=40).collect::<Vec<_>>(),
        "in order, none lost"
    );
}

/// **A file that cannot be written refuses the reservation** (Q11's default): the log's name taken
/// by a folder, and the data folder's name taken by a file — each refused, said once; and once the
/// file can be written again, reservations are answered again.
#[test]
fn a_log_that_cannot_be_written_refuses_the_reservation() {
    let folder = scratch("unwritable");
    std::fs::create_dir_all(folder.join(ACTION_LOG_FILE_NAME)).expect("a folder in its place");
    let log = ActionLogFile::start(folder.to_path_buf()).expect("the writer");
    assert_eq!(reserved(&log).err(), Some(LogUnavailable));
    assert_eq!(reserved(&log).err(), Some(LogUnavailable));
    std::fs::remove_dir(folder.join(ACTION_LOG_FILE_NAME)).expect("the folder taken away");
    assert!(reserved(&log).is_ok(), "writable again");

    let blocked = scratch("not-a-folder");
    let data = blocked.join("data");
    std::fs::write(&data, b"a file where the data folder goes").expect("a file");
    let log = ActionLogFile::start(data).expect("the writer");
    assert_eq!(reserved(&log).err(), Some(LogUnavailable));
}

/// **A line that could not be written is said by the next one** (MCN §3): the file taken away
/// between a call's reservation and its completion, then given back — the next line written says
/// how many were lost before it.
#[test]
fn a_line_that_could_not_be_written_is_said_by_the_next() {
    let folder = scratch("lost");
    let log = ActionLogFile::start(folder.to_path_buf()).expect("the writer");
    let lost = reserved(&log).expect("a slot");
    let _ = std::fs::remove_file(folder.join(ACTION_LOG_FILE_NAME));
    std::fs::create_dir_all(folder.join(ACTION_LOG_FILE_NAME)).expect("a folder in its place");
    lost.complete(record(1));
    let _ = reserved(&log);
    std::fs::remove_dir(folder.join(ACTION_LOG_FILE_NAME)).expect("the folder taken away");
    reserved(&log).expect("a slot").complete(record(2));
    let _ = reserved(&log).expect("a fence");
    let lines = lines_in(&folder, ACTION_LOG_FILE_NAME);
    assert_eq!(lines.len(), 2, "{lines:?}");
    assert!(lines[0].ends_with(" lost=1"), "{lines:?}");
    assert!(lines[1].starts_with(&record(2)), "{lines:?}");
}

/// **Too many lines reserved and not completed refuse the next** — the bound reached with nothing
/// evictable — until one completes, or one is let go uncompleted: a slot whose call never reached
/// the face gives its room back and writes nothing.
#[test]
fn too_many_open_lines_refuse_the_next_reservation() {
    let folder = scratch("pending");
    let log = ActionLogFile::start(folder.to_path_buf()).expect("the writer");
    let mut open = Vec::new();
    for _ in 0..PENDING_LINES_LIMIT {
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
}
