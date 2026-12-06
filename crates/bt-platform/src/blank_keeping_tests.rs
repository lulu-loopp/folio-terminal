//! The keeper's rule with stand-ins for every effect and a clock of its own (0.5.0
//! ticket 6; the Codex review of the branch, 2026-12-04, items 2, 4, 5, 6, 8, 9;
//! its second review, item 5): each order of events is a list of commands, and
//! what the keeper and its ender did is a log.

use super::*;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::mpsc;

/// What the stand-ins saw the keeper do, in order.
#[derive(Clone, Debug, Eq, PartialEq)]
enum Did {
    Reserved,
    Rewrote(Option<ProcessIdentity>),
    StartedOpening,
    Connected,
    Sent(String),
    Disconnected,
    RemovedDownload(PathBuf),
    Deleted(PathBuf),
    Paused,
    RemovedRecord,
    /// Waited for this browser's exit until this deadline (since the start).
    WaitedFor(u32, Duration),
    /// Ended this browser, at this time on the clock (since the start).
    Terminated(u32, Duration),
    /// Asked this browser's handle whether it is ending or has ended.
    AskedTheHandle(u32),
}

/// The stand-ins' shared clock and log.
struct World {
    start: Instant,
    at: Duration,
    log: Vec<Did>,
}

type Shared = Arc<Mutex<World>>;

fn world() -> Shared {
    Arc::new(Mutex::new(World {
        start: Instant::now(),
        at: Duration::ZERO,
        log: Vec::new(),
    }))
}

fn did(world: &Shared, what: Did) {
    world.lock().expect("the log").log.push(what);
}

fn pass(world: &Shared, time: Duration) {
    world.lock().expect("the clock").at += time;
}

fn since_start(world: &Shared, instant: Instant) -> Duration {
    instant.saturating_duration_since(world.lock().expect("the clock").start)
}

fn at(world: &Shared, offset: Duration) -> Instant {
    world.lock().expect("the clock").start + offset
}

/// A browser that exits at `exits_at` (since the start), or never; its
/// termination is refused with `refused` when there is one, and its handle says
/// `ending` when asked.
struct Browser {
    pid: u32,
    exits_at: Option<Duration>,
    refused: Option<TerminationRefused>,
    ending: bool,
    world: Shared,
}

impl KeptProcess for Browser {
    fn identity(&self) -> ProcessIdentity {
        ProcessIdentity {
            pid: self.pid,
            created: 100,
        }
    }
    fn exited_by(&self, _: &WorkerCtx, deadline: Instant) -> bool {
        let deadline = since_start(&self.world, deadline);
        did(&self.world, Did::WaitedFor(self.pid, deadline));
        let mut world = self.world.lock().expect("the clock");
        match self.exits_at {
            Some(exit) if exit <= deadline => {
                world.at = world.at.max(exit);
                true
            }
            _ => {
                world.at = world.at.max(deadline);
                false
            }
        }
    }
    fn terminate(&self) -> Result<(), TerminationRefused> {
        let now = self.world.lock().expect("the clock").at;
        did(&self.world, Did::Terminated(self.pid, now));
        self.refused.clone().map_or(Ok(()), Err)
    }
    fn ending_or_ended(&self, _: &WorkerCtx) -> bool {
        did(&self.world, Did::AskedTheHandle(self.pid));
        self.ending
    }
}

/// The effects, each as long as it is told to take.
struct Effects {
    world: Shared,
    rewrite_takes: Duration,
    /// The rewrite does not return until this is let go of.
    rewrite_waits: Option<Receiver<()>>,
    send_takes: Duration,
    reserve_fails: Option<String>,
}

impl KeeperEffects for Effects {
    fn now(&self) -> Instant {
        let world = self.world.lock().expect("the clock");
        world.start + world.at
    }
    fn next(
        &mut self,
        _: &WorkerCtx,
        inbox: &Receiver<KeeperCommand>,
        deadline: Option<Instant>,
    ) -> KeeperNext {
        match (inbox.try_recv(), deadline) {
            (Ok(command), _) => KeeperNext::Command(command),
            (Err(_), Some(deadline)) => {
                let deadline = since_start(&self.world, deadline);
                let mut world = self.world.lock().expect("the clock");
                world.at = world.at.max(deadline);
                KeeperNext::TimedOut
            }
            (Err(_), None) => KeeperNext::NobodyLeft,
        }
    }
    fn reserve(
        &mut self,
        _: &WorkerCtx,
        _: &Path,
        _: &BlankRecord,
        _: &[PathBuf],
    ) -> Result<(), String> {
        did(&self.world, Did::Reserved);
        self.reserve_fails.clone().map_or(Ok(()), Err)
    }
    fn rewrite_record(
        &mut self,
        _: &WorkerCtx,
        _: &Path,
        record: &BlankRecord,
    ) -> Result<(), String> {
        if let Some(gate) = &self.rewrite_waits {
            let _ = gate.recv();
        }
        pass(&self.world, self.rewrite_takes);
        did(&self.world, Did::Rewrote(record.browser));
        Ok(())
    }
    fn start_opening(&mut self, _: &WorkerCtx, _: &Path) -> Result<(), String> {
        did(&self.world, Did::StartedOpening);
        Ok(())
    }
    fn connect(&mut self, _: &WorkerCtx) -> Result<(), String> {
        did(&self.world, Did::Connected);
        Ok(())
    }
    fn send(&mut self, text: String) {
        pass(&self.world, self.send_takes);
        let method = JsonMethod::of(&text);
        did(&self.world, Did::Sent(method));
    }
    fn disconnect(&mut self, _: &WorkerCtx) {
        did(&self.world, Did::Disconnected);
    }
    fn remove_download(&mut self, _: &WorkerCtx, path: &Path) -> Result<(), String> {
        did(&self.world, Did::RemovedDownload(path.to_path_buf()));
        Ok(())
    }
    fn delete_folder(&mut self, _: &WorkerCtx, folder: &Path) -> Result<(), String> {
        did(&self.world, Did::Deleted(folder.to_path_buf()));
        Ok(())
    }
    fn pause(&mut self, _: &WorkerCtx, _: Duration) {
        did(&self.world, Did::Paused);
    }
    fn remove_record(&mut self, _: &WorkerCtx, _: &Path) -> Result<(), String> {
        did(&self.world, Did::RemovedRecord);
        Ok(())
    }
}

/// A sent command's method, which is all the log keeps of it.
struct JsonMethod;

impl JsonMethod {
    fn of(text: &str) -> String {
        crate::JsonValue::parse(text)
            .expect("JSON")
            .field("method")
            .and_then(crate::JsonValue::as_str)
            .expect("a method")
            .to_owned()
    }
}

fn root() -> PathBuf {
    std::env::temp_dir().join("bt-keeping").join("Blank")
}

fn job(endpoint: bool) -> KeeperJob {
    KeeperJob {
        record: BlankRecord {
            id: "b1".to_owned(),
            folder: root().join("b1"),
            folio: ProcessIdentity { pid: 1, created: 1 },
            browser: None,
        },
        record_path: blank_record_path(&root(), "b1"),
        endpoint,
        beside: Vec::new(),
    }
}

fn effects(world: &Shared) -> Effects {
    Effects {
        world: Arc::clone(world),
        rewrite_takes: Duration::ZERO,
        rewrite_waits: None,
        send_takes: Duration::ZERO,
        reserve_fails: None,
    }
}

/// Who the ender holds, as the keeper is told.
const fn who(pid: u32) -> ProcessIdentity {
    ProcessIdentity { pid, created: 100 }
}

fn browser(world: &Shared, pid: u32, exits_at: Option<Duration>) -> Browser {
    Browser {
        pid,
        exits_at,
        refused: None,
        ending: false,
        world: Arc::clone(world),
    }
}

/// A browser that does not exit by the deadline, whose termination is refused
/// with `refused`, and whose handle says `ending` when asked.
fn refusing(world: &Shared, pid: u32, refused: TerminationRefused, ending: bool) -> Browser {
    Browser {
        refused: Some(refused),
        ending,
        ..browser(world, pid, None)
    }
}

/// Run a keeper for `job` over `commands` on a worker the thread door starts, as
/// the product does; answer its reports, its log, and the commands it never read.
fn kept(
    world: &Shared,
    job: KeeperJob,
    effects: Effects,
    commands: Vec<KeeperCommand>,
) -> (Vec<KeeperReport>, Vec<Did>, usize) {
    let (reports_to, reports) = mpsc::channel();
    let (commands_to, inbox) = mpsc::channel();
    for command in commands {
        commands_to.send(command).expect("the inbox is open");
    }
    let unread = crate::spawn_at_priority(
        "blank-keeping-test",
        crate::ThreadPriority::BelowNormal,
        move |worker| {
            let _effects =
                Keeper::new(job, effects, reports_to, Arc::new(|| {})).run(worker, &inbox);
            inbox.try_iter().count()
        },
    )
    .expect("the door starts a thread")
    .join()
    .expect("the keeper did not panic");
    drop(commands_to);
    let log = world.lock().expect("the log").log.clone();
    (reports.try_iter().collect(), log, unread)
}

const OPEN_ANSWER: &str = r#"{"id":1,"result":{}}"#;

/// RED (plants 9 and 14) — Codex second review of the branch, item 5:
/// **the browser is ended at the close's deadline whatever the keeper is doing.**
/// The keeper is held inside its record's rewrite (a stalled disk: it does not
/// return until the test lets it, and then it has taken 10 s more of the clock),
/// with the close queued behind it; the ender, told by the window thread straight,
/// waits for the exit until the deadline and ends the browser there — at 1.5 s
/// on the shared clock, while the keeper has not yet even read the close.
#[test]
fn the_browser_is_ended_at_its_deadline_whatever_the_keeper_is_doing() {
    let world = world();
    let deadline = at(&world, BROWSER_CLOSE_BOUND);
    let (release, gate) = mpsc::channel::<()>();
    let mut effects = effects(&world);
    effects.rewrite_takes = Duration::from_secs(10);
    effects.rewrite_waits = Some(gate);
    let (keeper_reports_to, keeper_reports) = mpsc::channel();
    let (commands_to, inbox) = mpsc::channel();
    for command in [
        KeeperCommand::Identify { browser: who(7) },
        KeeperCommand::Close { deadline },
        KeeperCommand::Abandon,
    ] {
        commands_to.send(command).expect("the inbox is open");
    }
    let job = job(true);
    let keeper = crate::spawn_at_priority(
        "blank-keeping-test",
        crate::ThreadPriority::BelowNormal,
        move |worker| {
            let _effects =
                Keeper::new(job, effects, keeper_reports_to, Arc::new(|| {})).run(worker, &inbox);
        },
    )
    .expect("the door starts a thread");
    let (ender_reports_to, ender_reports) = mpsc::channel();
    let (ender_to, ender_inbox) = mpsc::channel();
    ender_to
        .send(EnderCommand::Keep(browser(&world, 7, None)))
        .expect("the ender's inbox is open");
    ender_to
        .send(EnderCommand::Close { deadline })
        .expect("the ender's inbox is open");
    let ender = crate::spawn_at_priority(
        "blank-ender-test",
        crate::ThreadPriority::BelowNormal,
        move |worker| end_by_deadline(worker, &ender_inbox, &ender_reports_to, &|| {}),
    )
    .expect("the door starts a thread");
    // Nothing more for the ender: with both told it ends the browser; told less, it
    // lets go with nothing done and its report channel closes. Either way this
    // receive answers, and the keeper is still held inside its rewrite.
    drop(ender_to);
    let ended = ender_reports
        .recv()
        .expect("the ender ended the browser while the keeper was still held");
    let log = world.lock().expect("the log").log.clone();
    assert_eq!(ended, KeeperReport::BrowserEnded { terminated: true });
    assert!(
        log.contains(&Did::Terminated(7, BROWSER_CLOSE_BOUND)),
        "ended at the deadline on the shared clock, not after the keeper's work: {log:?}"
    );
    assert!(
        !log.iter().any(|what| matches!(what, Did::Rewrote(_))),
        "the keeper is still inside its rewrite: {log:?}"
    );
    drop(release);
    keeper.join().expect("the keeper did not panic");
    ender.join().expect("the ender did not panic");
    assert!(
        !keeper_reports
            .try_iter()
            .any(|report| matches!(report, KeeperReport::BrowserEnded { .. })),
        "the keeper ends nothing itself"
    );
}

/// Run an ender over `commands`, then let it go; answer its reports and the log.
fn ended(world: &Shared, commands: Vec<EnderCommand<Browser>>) -> (Vec<KeeperReport>, Vec<Did>) {
    let (reports_to, reports) = mpsc::channel();
    let (commands_to, inbox) = mpsc::channel();
    for command in commands {
        commands_to.send(command).expect("the inbox is open");
    }
    drop(commands_to);
    crate::spawn_at_priority(
        "blank-ender-test",
        crate::ThreadPriority::BelowNormal,
        move |worker| end_by_deadline(worker, &inbox, &reports_to, &|| {}),
    )
    .expect("the door starts a thread")
    .join()
    .expect("the ender did not panic");
    let log = world.lock().expect("the log").log.clone();
    (reports.try_iter().collect(), log)
}

/// Codex review of the branch, item 2: **the browser is ended through the handle
/// the window thread kept**, and one that starts after its pane closed — kept when
/// its controller arrives — is ended by the close's own deadline; one that exits
/// in time is not ended; one no close was asked for is never ended.
#[test]
fn a_browser_kept_after_its_close_is_ended_by_the_closes_deadline() {
    let world = world();
    let deadline = at(&world, BROWSER_CLOSE_BOUND);
    let (reports, log) = ended(
        &world,
        vec![
            EnderCommand::Close { deadline },
            EnderCommand::Keep(browser(&world, 9, None)),
        ],
    );
    assert!(log.contains(&Did::WaitedFor(9, BROWSER_CLOSE_BOUND)));
    assert!(log.contains(&Did::Terminated(9, BROWSER_CLOSE_BOUND)));
    assert_eq!(
        reports,
        vec![KeeperReport::BrowserEnded { terminated: true }]
    );

    let world = self::world();
    let deadline = at(&world, BROWSER_CLOSE_BOUND);
    let (reports, log) = ended(
        &world,
        vec![
            EnderCommand::Keep(browser(&world, 3, Some(Duration::from_millis(200)))),
            EnderCommand::Close { deadline },
        ],
    );
    assert!(!log.iter().any(|what| matches!(what, Did::Terminated(3, _))));
    assert_eq!(
        reports,
        vec![KeeperReport::BrowserEnded { terminated: false }]
    );

    let world = self::world();
    let (reports, log) = ended(&world, vec![EnderCommand::Keep(browser(&world, 4, None))]);
    assert!(
        log.is_empty() && reports.is_empty(),
        "no close, no end: {log:?}"
    );

    // The keeper, told of a browser after its close, opens no endpoint for it.
    let world = self::world();
    let deadline = at(&world, BROWSER_CLOSE_BOUND);
    let (_, log, _) = kept(
        &world,
        job(true),
        effects(&world),
        vec![
            KeeperCommand::Close { deadline },
            KeeperCommand::Identify { browser: who(9) },
        ],
    );
    assert!(
        !log.contains(&Did::StartedOpening),
        "no endpoint for a closing pane"
    );
}

/// RED (plant `plant-05-06c-P1.py`) — 0.5.0 ticket 6c (the coordinator's ruling
/// of 2026-12-05, on ticket 6b's guest run 7): **a termination refused with
/// `ERROR_ACCESS_DENIED` is decided from the kept handle, never from the error
/// alone.** A browser already ending (its handle signalled, or its exit code set)
/// has ended, and was not ended by Folio; one the handle shows still active was
/// refused, and is left running, with the system's words.
#[test]
fn an_access_denied_termination_is_decided_by_the_handle() {
    const DENIED: &str = "TerminateProcess: Access is denied. (0x80070005)";
    let world = world();
    let deadline = at(&world, BROWSER_CLOSE_BOUND);
    let (reports, log) = ended(
        &world,
        vec![
            EnderCommand::Keep(refusing(
                &world,
                6,
                TerminationRefused::AccessDenied(DENIED.to_owned()),
                false,
            )),
            EnderCommand::Close { deadline },
        ],
    );
    assert_eq!(
        reports,
        vec![KeeperReport::BrowserLeftRunning(DENIED.to_owned())],
        "a refusal on a live browser stands: {log:?}"
    );
    assert!(log.contains(&Did::AskedTheHandle(6)), "{log:?}");

    let world = self::world();
    let deadline = at(&world, BROWSER_CLOSE_BOUND);
    let (reports, log) = ended(
        &world,
        vec![
            EnderCommand::Keep(refusing(
                &world,
                5,
                TerminationRefused::AccessDenied(DENIED.to_owned()),
                true,
            )),
            EnderCommand::Close { deadline },
        ],
    );
    assert_eq!(
        reports,
        vec![KeeperReport::BrowserEnded { terminated: false }],
        "a browser already ending has ended: {log:?}"
    );
    assert_eq!(
        log,
        vec![
            Did::WaitedFor(5, BROWSER_CLOSE_BOUND),
            Did::Terminated(5, BROWSER_CLOSE_BOUND),
            Did::AskedTheHandle(5),
        ]
    );
}

/// Ticket 6c: **any other refusal stands as it did**, whatever the handle would
/// say — only `ERROR_ACCESS_DENIED` is the answer an ending process gets.
#[test]
fn any_other_refused_termination_leaves_the_browser_running() {
    const INVALID: &str = "TerminateProcess: The handle is invalid. (0x80070006)";
    let world = world();
    let deadline = at(&world, BROWSER_CLOSE_BOUND);
    let (reports, log) = ended(
        &world,
        vec![
            EnderCommand::Close { deadline },
            EnderCommand::Keep(refusing(
                &world,
                8,
                TerminationRefused::Other(INVALID.to_owned()),
                true,
            )),
        ],
    );
    assert_eq!(
        reports,
        vec![KeeperReport::BrowserLeftRunning(INVALID.to_owned())]
    );
    assert!(
        !log.contains(&Did::AskedTheHandle(8)),
        "the handle decides only an access-denied refusal: {log:?}"
    );
}

/// RED (plant 7) — Codex review of the branch, item 4: **a record whose folder is
/// not the one its id is given under the Blank root is never written, and its
/// folder never reserved or deleted.**
#[test]
fn a_record_whose_folder_is_not_its_own_is_refused_before_anything_is_written() {
    for (folder, record_path) in [
        (
            std::env::temp_dir().join("elsewhere"),
            blank_record_path(&root(), "b1"),
        ),
        (
            root().join("b1").join(".."),
            blank_record_path(&root(), "b1"),
        ),
        (root().join("b2"), blank_record_path(&root(), "b1")),
        (root().join("b1"), root().join("other.record")),
    ] {
        let world = world();
        let mut job = job(false);
        job.record.folder = folder.clone();
        job.record_path = record_path;
        let (reports, log, _) = kept(&world, job, effects(&world), vec![KeeperCommand::Exited]);
        assert!(
            matches!(reports.as_slice(), [KeeperReport::RecordRefused(_)]),
            "{folder:?}: {reports:?}"
        );
        assert!(
            log.is_empty(),
            "{folder:?}: nothing reserved or deleted: {log:?}"
        );
    }
    // Its own folder under another spelling is its own.
    let world = world();
    let mut spelled = job(false);
    spelled.record.folder = root().join("x").join("..").join("B1");
    let (reports, _, _) = kept(
        &world,
        spelled,
        effects(&world),
        vec![KeeperCommand::Exited],
    );
    assert_eq!(reports.first(), Some(&KeeperReport::RecordWritten));
}

/// A folder that already exists is not reserved: the environment is not created.
#[test]
fn a_folder_that_cannot_be_reserved_refuses_the_environment() {
    let world = world();
    let mut effects = effects(&world);
    effects.reserve_fails = Some("the folder already exists".to_owned());
    let (reports, log, unread) = kept(&world, job(true), effects, vec![KeeperCommand::Exited]);
    assert_eq!(
        reports,
        vec![KeeperReport::RecordRefused(
            "the folder already exists".to_owned()
        )]
    );
    assert_eq!(log, vec![Did::Reserved], "and nothing deleted");
    assert_eq!(unread, 1, "the keeper ended at the refusal");
}

/// RED (brief plant: read the port before the controller) — **no port is read
/// before the browser is kept**: the opener starts only after the browser arrives,
/// which is after the first controller exists.
#[test]
fn no_port_is_read_before_the_browser_is_kept() {
    let world = world();
    let (_, log, _) = kept(
        &world,
        job(true),
        effects(&world),
        vec![
            KeeperCommand::Identify { browser: who(5) },
            KeeperCommand::Abandon,
        ],
    );
    let identified = log
        .iter()
        .position(|what| matches!(what, Did::Rewrote(Some(_))))
        .expect("the record names the browser");
    let opening = log
        .iter()
        .position(|what| *what == Did::StartedOpening)
        .expect("the endpoint is opened");
    assert!(identified < opening, "{log:?}");
}

/// **The endpoint is reported only once the download rule is answered**, and an
/// opening that is not answered in time is refused.
#[test]
fn the_endpoint_is_ready_only_once_the_rule_is_answered() {
    let world = world();
    let (reports, log, _) = kept(
        &world,
        job(true),
        effects(&world),
        vec![
            KeeperCommand::Identify { browser: who(5) },
            KeeperCommand::Opened(Ok(9333)),
            KeeperCommand::Message(OPEN_ANSWER.to_owned()),
            KeeperCommand::Abandon,
        ],
    );
    assert!(log.contains(&Did::Sent("Browser.setDownloadBehavior".to_owned())));
    assert!(reports.contains(&KeeperReport::EndpointReady {
        browser: ProcessIdentity {
            pid: 5,
            created: 100
        },
        port: 9333
    }));
    let world = self::world();
    let (reports, _, _) = kept(
        &world,
        job(true),
        effects(&world),
        vec![
            KeeperCommand::Identify { browser: who(5) },
            KeeperCommand::Opened(Ok(9333)),
        ],
    );
    assert!(
        reports.iter().any(
            |report| matches!(report, KeeperReport::EndpointRefused(why) if why.contains("in time"))
        ),
        "{reports:?}"
    );
    assert!(
        !reports
            .iter()
            .any(|report| matches!(report, KeeperReport::EndpointReady { .. }))
    );
}

/// Codex review of the branch, item 8: **the window thread letting go ends the
/// keeper** — the connection let go of, and nothing deleted: the record is the
/// next start's.
#[test]
fn the_window_thread_letting_go_ends_the_keeper_and_deletes_nothing() {
    let world = world();
    let (reports, log, unread) = kept(
        &world,
        job(true),
        effects(&world),
        vec![
            KeeperCommand::Identify { browser: who(5) },
            KeeperCommand::Abandon,
            KeeperCommand::Exited,
        ],
    );
    assert_eq!(log.last(), Some(&Did::Disconnected));
    assert!(
        !log.iter()
            .any(|what| matches!(what, Did::Deleted(_) | Did::RemovedRecord))
    );
    assert!(!reports.contains(&KeeperReport::Cleaned));
    assert_eq!(unread, 1, "nothing is read after the abandon");
}

/// Codex review of the branch, item 8: **an exit during the endpoint's opening
/// cleans once and ends the keeper**; the opener's late answer is never read.
#[test]
fn an_exit_during_the_opening_cleans_once_and_ends_the_keeper() {
    let world = world();
    let (reports, log, unread) = kept(
        &world,
        job(true),
        effects(&world),
        vec![
            KeeperCommand::Identify { browser: who(5) },
            KeeperCommand::Exited,
            KeeperCommand::Opened(Ok(9222)),
        ],
    );
    let disconnected = log
        .iter()
        .position(|what| *what == Did::Disconnected)
        .expect("the opening let go of");
    let deleted = log
        .iter()
        .position(|what| matches!(what, Did::Deleted(_)))
        .expect("the folder deleted");
    assert!(
        disconnected < deleted,
        "the connection goes before the folder"
    );
    assert_eq!(
        log.last(),
        Some(&Did::RemovedRecord),
        "the record goes last"
    );
    assert_eq!(reports.last(), Some(&KeeperReport::Cleaned));
    assert_eq!(unread, 1, "the keeper ended at the exit");
}

/// Codex review of the branch, item 6 (the keeper's half): **a pane closed before
/// any browser started is cleaned on the window thread's word** — no browser to
/// end, nothing terminated.
#[test]
fn a_close_with_no_browser_is_cleaned_on_the_exit_it_is_told() {
    let world = world();
    let deadline = at(&world, BROWSER_CLOSE_BOUND);
    let (reports, log, _) = kept(
        &world,
        job(true),
        effects(&world),
        vec![KeeperCommand::Close { deadline }, KeeperCommand::Exited],
    );
    assert!(
        !log.iter()
            .any(|what| matches!(what, Did::Terminated(..) | Did::WaitedFor(..)))
    );
    assert_eq!(reports.last(), Some(&KeeperReport::Cleaned));
}

/// Codex review of the branch, items 1 and 9: **each download's outcome is
/// reported**, and one no context cancelled is reported as such for the window
/// thread to close the browser on; a file that got through is deleted and
/// reported.
#[test]
fn every_download_outcome_is_reported() {
    let world = world();
    let refusal =
        r#""error":{"code":-32602,"message":"No download item found for the given GUID"}"#;
    let (reports, log, _) = kept(
        &world,
        job(true),
        effects(&world),
        vec![
            KeeperCommand::Identify { browser: who(5) },
            KeeperCommand::Opened(Ok(9333)),
            KeeperCommand::Message(OPEN_ANSWER.to_owned()),
            KeeperCommand::Message(
                r#"{"method":"Browser.downloadWillBegin","params":{"guid":"g"}}"#.to_owned(),
            ),
            // The cancel in the default context (id 2) and the contexts (id 3).
            KeeperCommand::Message(format!(r#"{{"id":2,{refusal}}}"#)),
            KeeperCommand::Message(r#"{"id":3,"result":{"browserContextIds":[]}}"#.to_owned()),
            KeeperCommand::Message(
                r#"{"method":"Browser.downloadProgress","params":{"guid":"h","state":"completed","filePath":"/tmp/h.bin"}}"#
                    .to_owned(),
            ),
            KeeperCommand::Abandon,
        ],
    );
    assert!(log.contains(&Did::Sent("Browser.cancelDownload".to_owned())));
    assert!(log.contains(&Did::Sent("Target.getBrowserContexts".to_owned())));
    assert!(log.contains(&Did::RemovedDownload(PathBuf::from("/tmp/h.bin"))));
    assert!(reports.iter().any(|report| matches!(
        report,
        KeeperReport::Download(BlankDownload::NotCancelled { guid, .. }) if guid == "g"
    )));
    assert!(
        reports.contains(&KeeperReport::Download(BlankDownload::Landed {
            guid: "h".to_owned(),
            path: Some(PathBuf::from("/tmp/h.bin")),
            deleted: Ok(()),
        }))
    );
}

/// Codex review of the branch, item 9: **a connection lost while the rule held is
/// reported as such**; one lost before it held refuses the endpoint instead.
#[test]
fn a_lost_connection_is_reported_by_what_it_cost() {
    let world = world();
    let (reports, _, _) = kept(
        &world,
        job(true),
        effects(&world),
        vec![
            KeeperCommand::Identify { browser: who(5) },
            KeeperCommand::Opened(Ok(9333)),
            KeeperCommand::Message(OPEN_ANSWER.to_owned()),
            KeeperCommand::ConnectionLost("reset".to_owned()),
            KeeperCommand::Abandon,
        ],
    );
    assert!(reports.contains(&KeeperReport::ConnectionLost("reset".to_owned())));
    let world = self::world();
    let (reports, _, _) = kept(
        &world,
        job(true),
        effects(&world),
        vec![
            KeeperCommand::Identify { browser: who(5) },
            KeeperCommand::Opened(Ok(9333)),
            KeeperCommand::ConnectionLost("reset".to_owned()),
            KeeperCommand::Abandon,
        ],
    );
    assert!(reports.contains(&KeeperReport::EndpointRefused("reset".to_owned())));
    assert!(
        !reports
            .iter()
            .any(|report| matches!(report, KeeperReport::ConnectionLost(_)))
    );
}

/// RED (0.5.0 ticket 20, the coordinator's rulings of 2026-12-05 on Codex's reviews) — **a
/// download whose cancel the lost connection left unanswered has an outcome unknown to Folio**:
/// under the browser's default behaviour, its cancel sent and Folio's connection gone before any
/// answer, the keeper says the outcome is unknown before it says the loss, names no owner (a
/// client's redirect is not told to Folio's session), deletes no file for it, and deletes the
/// Blank's own folder — where a default download lands — and only that, once the browser has
/// exited.
///
/// MUTATION: drop the unsettled downloads' report in `Keeper::lost` — no `OutcomeUnknown` is said.
#[test]
fn a_download_the_lost_connection_left_unanswered_has_an_unknown_outcome() {
    let world = world();
    let (reports, log, _) = kept(
        &world,
        job(true),
        effects(&world),
        vec![
            KeeperCommand::Identify { browser: who(5) },
            KeeperCommand::Opened(Ok(9333)),
            KeeperCommand::Message(OPEN_ANSWER.to_owned()),
            // A download begins under the default behaviour and Folio sends the cancels — and
            // its connection is gone before any answer.
            KeeperCommand::Message(
                r#"{"method":"Browser.downloadWillBegin","params":{"guid":"g"}}"#.to_owned(),
            ),
            KeeperCommand::ConnectionLost("a message over the ceiling".to_owned()),
            KeeperCommand::Exited,
        ],
    );
    let unknown = reports
        .iter()
        .position(|report| {
            *report
                == KeeperReport::Download(BlankDownload::OutcomeUnknown {
                    guid: "g".to_owned(),
                })
        })
        .expect("the download's outcome is said to be unknown");
    let lost = reports
        .iter()
        .position(|report| matches!(report, KeeperReport::ConnectionLost(_)))
        .expect("the loss is said");
    assert!(
        unknown < lost,
        "said before the loss, which closes the browser"
    );
    assert!(
        !log.iter()
            .any(|what| matches!(what, Did::RemovedDownload(_))),
        "no file is deleted for a download whose outcome Folio does not know: {log:?}"
    );
    let deleted: Vec<&Did> = log
        .iter()
        .filter(|what| matches!(what, Did::Deleted(_)))
        .collect();
    assert_eq!(
        deleted,
        [&Did::Deleted(job(true).record.folder)],
        "the Blank's own folder, where a default download lands, and nothing else, is deleted"
    );
    assert_eq!(reports.last(), Some(&KeeperReport::Cleaned));
}

/// The keeper's own part of the close: **`Browser.close` handed to its writer**,
/// and nothing ended by the keeper itself — the end is the ender's.
#[test]
fn the_keepers_close_sends_browser_close_and_ends_nothing() {
    let world = world();
    let deadline = at(&world, BROWSER_CLOSE_BOUND);
    let (reports, log, _) = kept(
        &world,
        job(true),
        effects(&world),
        vec![
            KeeperCommand::Identify { browser: who(7) },
            KeeperCommand::Opened(Ok(9222)),
            KeeperCommand::Message(OPEN_ANSWER.to_owned()),
            KeeperCommand::Close { deadline },
            KeeperCommand::Abandon,
        ],
    );
    assert!(
        log.contains(&Did::Sent("Browser.close".to_owned())),
        "{log:?}"
    );
    assert!(
        !log.iter()
            .any(|what| matches!(what, Did::Terminated(..) | Did::WaitedFor(..))),
        "{log:?}"
    );
    assert!(
        !reports
            .iter()
            .any(|report| matches!(report, KeeperReport::BrowserEnded { .. }))
    );
}
