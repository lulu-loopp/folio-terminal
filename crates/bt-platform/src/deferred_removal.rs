//! **The uninstall remover** — a native copy of the running executable which
//! outlives every process using the installed image, checks each named file
//! again immediately before trying to delete it, and reports a truthful final
//! result.
//!
//! `schedule` creates an unpredictable directory below the caller's per-user
//! Folio directory, copies the running executable there, keeps a handle open
//! through the child's readiness acknowledgement, and starts it through the
//! internal, undocumented `--uninstall-remove` door. That handle denies name
//! replacement on Windows; it is an ordinary read handle on Unix. The exact
//! word routes the copy; it does not authenticate the caller or its plan. No
//! script or command interpreter is involved.
//! The child waits by `(pid, start time)`, for at most five minutes, and then
//! retries held removals with bounded backoff. A file is removed only when its
//! current length and SHA-256 still equal the expected identity. The checks and
//! deletion are path based; a same-account process deliberately swapping a
//! path in that instant is outside Folio's guarantees. Any failure is written
//! beside the remover as `result.txt` and shown through `standalone_alert`; the
//! alert names the remaining path, any last I/O error, and that file.

use std::ffi::OsString;
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use crate::admission::WorkerCtx;
use crate::install_flip::Running;
use crate::launch_clock::{LaunchClock, RealClock};

/// The internal, undocumented argv door served by the copied executable.
/// Exact spelling is routing, not caller or plan authentication.
pub const REMOVE_FLAG: &str = "--uninstall-remove";

/// Every process wait, including a persistent parent shell, ends here.
pub const REMOVAL_TIMEOUT: Duration = Duration::from_secs(5 * 60);

const WAIT_POLL: Duration = Duration::from_millis(100);
const DELETE_ATTEMPTS: usize = 10;
const FIRST_DELETE_BACKOFF: Duration = Duration::from_millis(50);
const MAX_DELETE_BACKOFF: Duration = Duration::from_secs(2);
const READY_LINE: &str = "ready";
const RESULT_NAME: &str = "result.txt";
const COPY_NAME_WINDOWS: &str = "folio-remover.exe";
const COPY_NAME_UNIX: &str = "folio-remover";
const ENV_PREFIX: &str = "FOLIO_NATIVE_REMOVAL_";

/// SHA-256 and length expected of one regular file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileIdentity {
    pub size: u64,
    pub sha256: String,
}

impl FileIdentity {
    /// Read a regular, single-link file and identify its bytes.
    ///
    /// # Errors
    /// The path is not a regular file, is shared by hard links, or could not be
    /// read. The opened file, rather than a second path lookup, supplies all
    /// three facts.
    pub fn of(path: &Path) -> io::Result<Self> {
        let metadata = fs::symlink_metadata(path)?;
        if crate::cleanup::is_link(&metadata) {
            return Err(io::Error::other(format!(
                "{} is not a regular unlinked file",
                path.display()
            )));
        }
        let file = File::open(path)?;
        let metadata = file.metadata()?;
        if !metadata.is_file() {
            return Err(io::Error::other(format!(
                "{} is not a regular unlinked file",
                path.display()
            )));
        }
        if crate::file_replace::file_link_count(&file)? != 1 {
            return Err(io::Error::other(format!(
                "{} has more than one hard link",
                path.display()
            )));
        }
        let size = metadata.len();
        Ok(Self {
            size,
            sha256: digest(file)?,
        })
    }
}

/// One thing the native remover may remove.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Item {
    /// A regular, single-link file with the identity established by the plan.
    File {
        path: PathBuf,
        expected: FileIdentity,
    },
    /// A directory removed only when empty, after its separately identified
    /// files and deeper directories. There is no recursive deletion here.
    Directory(PathBuf),
}

impl Item {
    #[must_use]
    pub fn path(&self) -> &Path {
        match self {
            Self::File { path, .. } | Self::Directory(path) => path,
        }
    }

    #[must_use]
    fn kind(&self) -> &'static str {
        match self {
            Self::File { .. } => "file",
            Self::Directory(_) => "directory",
        }
    }
}

/// A process identity and the name used if the five-minute bound finds it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WaitFor {
    pub process: Running,
    pub name: OsString,
}

/// Localized words which the windowless remover can use without reopening the
/// settings after the cleanup has removed them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FailureWords {
    pub title: String,
    pub still_running: String,
    pub files_left: String,
    pub result_at: String,
}

/// The complete removal plan handed to the copied executable.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Removal {
    /// The running executable copied to become the remover.
    pub program: PathBuf,
    /// The identity the copied bytes must have before they may be executed.
    pub program_identity: FileIdentity,
    pub after: Vec<WaitFor>,
    pub items: Vec<Item>,
    /// Removed after the items, and only when empty.
    pub folder: Option<PathBuf>,
    pub words: FailureWords,
}

/// One readiness answer the reader of the remover's stdout hands over: the line
/// it stopped at (`ready`, a `refused:` line, or an empty line at end of file),
/// or its read error.
type ReadyAnswer = io::Result<String>;

/// **Where a remover this process starts can outlive the processes it waits for** (0.4.11 plan
/// row 12). On Windows a process can be held in a job object, and its children are born in the
/// same job. A remover born there is ended with the job when the job ends its processes, and a
/// remover that asks to leave it (`CREATE_BREAKAWAY_FROM_JOB`) is refused its start when the job
/// lets no child leave (`ERROR_ACCESS_DENIED`). Windows PowerShell's `Start-Process -Wait` holds
/// what it starts in such a job, with no limit set, so that it can wait for the whole tree: the
/// 0.4.10 rehearsal ran `uninstall.cmd` that way (G4, C7), and the remover's start was refused
/// after the cleanup had removed the hooks and the sign-in entry.
///
/// What is read is this process's immediate job: a child that may leave it leaves it and every
/// job above it that lets it go (Windows' nested jobs), which is as far as any start can take it.
/// Off Windows there are no jobs: the remover is started in a process group of its own.
///
/// A remover kept inside the job must also be able to outlive what it waits for: `Start-Process
/// -Wait` puts only the process it starts in its job and waits, from outside it, until the job is
/// empty. Started that way, the door's parent is that waiting PowerShell; a remover inside the job
/// would wait for the PowerShell while the PowerShell waits for the remover (the review of 0.4.11
/// plan row 12, M1). So every process the remover waits for that is still running must be a
/// member of the job ([`Job::holds_every_waited_process`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Room {
    /// No job holds this process, or its job lets a child leave: the remover is started out of
    /// it ([`RemoverStart::OutOfTheJob`]).
    OutOfTheJob,
    /// The job lets no child leave, does not end its processes when it closes, sets no limit on
    /// how many it holds, and every process the remover waits for is in it: the remover is
    /// started inside it ([`RemoverStart::InsideTheJob`]) and outlives its starters there as it
    /// would outside it. `uninstall.cmd` under `Start-Process -Wait` is one: its `cmd.exe` is in
    /// the job, and the waiter outside waits for the remover too.
    InsideTheJob,
    /// The job lets no child leave, and no remover started in it can promise to finish: none is
    /// started.
    Nowhere(NoRoom),
}

/// **Why a job that lets no child leave leaves a remover no room** ([`Room::Nowhere`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoRoom {
    /// `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`: every process in the job ends when its last handle
    /// closes, which its owner does on its own schedule.
    EndsItsProcessesAtItsClose,
    /// `JOB_OBJECT_LIMIT_ACTIVE_PROCESS`: the job holds at most so many processes, and the
    /// remover's start can be refused by the limit after the cleanup has run.
    CountsItsProcesses,
    /// A process the remover waits for runs outside the job, and may be the job's own waiter:
    /// the remover would wait for it while it waits for the job to empty.
    WaitedForFromOutside,
}

/// **The limits of a job that decide [`Room`]**, read from the job's extended limit information.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct JobLimits {
    /// `JOB_OBJECT_LIMIT_BREAKAWAY_OK`: a child started with `CREATE_BREAKAWAY_FROM_JOB` leaves.
    pub breakaway: bool,
    /// `JOB_OBJECT_LIMIT_SILENT_BREAKAWAY_OK`: every child leaves, asked or not.
    pub silent_breakaway: bool,
    /// `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`: the job's processes end when its last handle closes.
    pub kill_on_close: bool,
    /// `JOB_OBJECT_LIMIT_ACTIVE_PROCESS`: the job holds at most so many processes at once; a
    /// child that leaves the job is not counted.
    pub active_processes: bool,
}

/// **The job that holds a remover's starter**: its limits, and whether every process the remover
/// will wait for that is still running is one of its members.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Job {
    pub limits: JobLimits,
    pub holds_every_waited_process: bool,
}

/// **The room a job leaves a remover** — `None` when no job holds the starter.
#[must_use]
pub const fn room_for(job: Option<Job>) -> Room {
    match job {
        None => Room::OutOfTheJob,
        Some(job) if job.limits.breakaway || job.limits.silent_breakaway => Room::OutOfTheJob,
        Some(job) if job.limits.kill_on_close => Room::Nowhere(NoRoom::EndsItsProcessesAtItsClose),
        Some(job) if job.limits.active_processes => Room::Nowhere(NoRoom::CountsItsProcesses),
        Some(job) if !job.holds_every_waited_process => Room::Nowhere(NoRoom::WaitedForFromOutside),
        Some(_) => Room::InsideTheJob,
    }
}

/// **How the remover is started**, as [`Room`] decided.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RemoverStart {
    /// `quiet_breakaway_command`: out of the starter's job.
    OutOfTheJob,
    /// `quiet_command`: in the starter's job, which keeps its processes past its close.
    InsideTheJob,
}

/// **The room this process's job leaves a remover that will wait for `waited`** ([`room_for`]
/// over the job this process is in): its limits, and whether each process of `waited` that is
/// still running (this process aside) is one of the job's members.
///
/// # Errors
/// Windows would not say whether a job holds this process, what its limits are, or which
/// processes it holds.
pub fn room_here(waited: &[Running]) -> io::Result<Room> {
    #[cfg(windows)]
    {
        use windows::Win32::System::JobObjects::{
            IsProcessInJob, JOB_OBJECT_LIMIT_ACTIVE_PROCESS, JOB_OBJECT_LIMIT_BREAKAWAY_OK,
            JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOB_OBJECT_LIMIT_SILENT_BREAKAWAY_OK,
            JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
            QueryInformationJobObject,
        };
        use windows::Win32::System::Threading::GetCurrentProcess;
        use windows::core::BOOL;

        let mut inside = BOOL(0);
        // SAFETY: the pseudo-handle of this process and no job (`None`: any job); the call only
        // writes the answer into `inside`.
        unsafe { IsProcessInJob(GetCurrentProcess(), None, &raw mut inside) }?;
        if !inside.as_bool() {
            return Ok(room_for(None));
        }
        let mut information = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        // SAFETY: no handle names the job this process is in (its immediate job); the buffer is
        // the information class's own structure and its size is what the call is told.
        unsafe {
            QueryInformationJobObject(
                None,
                JobObjectExtendedLimitInformation,
                std::ptr::from_mut(&mut information).cast(),
                u32::try_from(std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>())
                    .expect("job information size fits u32"),
                None,
            )
        }?;
        let flags = information.BasicLimitInformation.LimitFlags;
        let members = members_of_this_job()?;
        let me = std::process::id();
        // A member is read before a liveness: a waited process that ends between the two reads
        // has ended either way, and one outside the job that is still running is caught.
        let holds_every_waited_process = waited.iter().all(|process| {
            process.pid == me
                || members.contains(&process.pid)
                || !crate::install_flip::still_running(*process)
        });
        Ok(room_for(Some(Job {
            limits: JobLimits {
                breakaway: flags.contains(JOB_OBJECT_LIMIT_BREAKAWAY_OK),
                silent_breakaway: flags.contains(JOB_OBJECT_LIMIT_SILENT_BREAKAWAY_OK),
                kill_on_close: flags.contains(JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE),
                active_processes: flags.contains(JOB_OBJECT_LIMIT_ACTIVE_PROCESS),
            },
            holds_every_waited_process,
        })))
    }
    #[cfg(not(windows))]
    {
        let _ = waited;
        Ok(room_for(None))
    }
}

/// **The process ids this process's immediate job holds** (`JobObjectBasicProcessIdList`, asked
/// with no handle), the list grown until every member fits.
#[cfg(windows)]
fn members_of_this_job() -> io::Result<Vec<u32>> {
    use windows::Win32::Foundation::ERROR_MORE_DATA;
    use windows::Win32::System::JobObjects::{
        JOBOBJECT_BASIC_PROCESS_ID_LIST, JobObjectBasicProcessIdList, QueryInformationJobObject,
    };

    const WORD: usize = std::mem::size_of::<usize>();
    // The two counts before the list; the list is `usize`-aligned, so this is whole words.
    let header = std::mem::offset_of!(JOBOBJECT_BASIC_PROCESS_ID_LIST, ProcessIdList) / WORD;
    let mut room = 64_usize;
    loop {
        let mut buffer = vec![0_usize; header + room];
        // SAFETY: no handle names this process's immediate job; the buffer is `usize`-aligned,
        // as the list's structure is, and its size in bytes is what the call is told.
        let asked = unsafe {
            QueryInformationJobObject(
                None,
                JobObjectBasicProcessIdList,
                buffer.as_mut_ptr().cast(),
                u32::try_from(buffer.len() * WORD).expect("the member list's size fits u32"),
                None,
            )
        };
        // SAFETY: the buffer holds the structure's two counts at its start, whatever the answer.
        let counts =
            unsafe { std::ptr::read(buffer.as_ptr().cast::<JOBOBJECT_BASIC_PROCESS_ID_LIST>()) };
        let assigned = counts.NumberOfAssignedProcesses as usize;
        let listed = counts.NumberOfProcessIdsInList as usize;
        match asked {
            Ok(()) if listed >= assigned => {
                // A process id is a 32-bit value carried in a pointer-sized slot.
                return Ok(buffer[header..header + listed]
                    .iter()
                    .filter_map(|&id| u32::try_from(id).ok())
                    .collect());
            }
            Ok(()) => room = assigned + 16,
            Err(error) if error.code() == ERROR_MORE_DATA.to_hresult() => {
                room = assigned.max(room * 2) + 16;
            }
            Err(error) => return Err(error.into()),
        }
    }
}

/// **Run `command` in a job of its own with `limits`, and its output** — test support for a
/// dependent's tests of what a process reads of its job (0.4.11 plan row 12). The child is
/// started with its standard input piped and is put in a fresh, unnamed job with `limits` (with
/// `active_processes` set, it holds at most that many processes) before the line `go` is written
/// to it: a child waits for that line before it reads its job. The job is closed only after the
/// child has ended.
///
/// # Panics
/// The child cannot be started, the job cannot be made or limited, or the child cannot be put in
/// it.
#[cfg(all(windows, any(test, feature = "trust-harness")))]
#[must_use]
pub fn run_in_a_job(
    command: &mut std::process::Command,
    limits: JobLimits,
    active_processes: u32,
) -> std::process::Output {
    use std::os::windows::io::{AsRawHandle as _, FromRawHandle as _, OwnedHandle};
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT,
        JOB_OBJECT_LIMIT_ACTIVE_PROCESS, JOB_OBJECT_LIMIT_BREAKAWAY_OK,
        JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOB_OBJECT_LIMIT_SILENT_BREAKAWAY_OK,
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
        SetInformationJobObject,
    };

    let flags = [
        (limits.breakaway, JOB_OBJECT_LIMIT_BREAKAWAY_OK),
        (
            limits.silent_breakaway,
            JOB_OBJECT_LIMIT_SILENT_BREAKAWAY_OK,
        ),
        (limits.kill_on_close, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE),
        (limits.active_processes, JOB_OBJECT_LIMIT_ACTIVE_PROCESS),
    ]
    .into_iter()
    .filter(|(set, _)| *set)
    .fold(JOB_OBJECT_LIMIT(0), |flags, (_, flag)| flags | flag);

    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("start the child to put in a job");
    // SAFETY: an unnamed job owned here; the handle moves to `OwnedHandle` at once, the
    // information class matches `information`, and the child's handle is live until it is reaped
    // below. The job is closed only after the child has ended.
    let job = unsafe {
        let job = CreateJobObjectW(None, None).expect("create the child's job");
        let job = OwnedHandle::from_raw_handle(job.0);
        let mut information = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        information.BasicLimitInformation.LimitFlags = flags;
        information.BasicLimitInformation.ActiveProcessLimit = active_processes;
        SetInformationJobObject(
            HANDLE(job.as_raw_handle()),
            JobObjectExtendedLimitInformation,
            std::ptr::from_ref(&information).cast(),
            u32::try_from(std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>())
                .expect("job information size fits u32"),
        )
        .expect("limit the child's job");
        AssignProcessToJobObject(HANDLE(job.as_raw_handle()), HANDLE(child.as_raw_handle()))
            .expect("put the child in its job");
        job
    };
    child
        .stdin
        .take()
        .expect("the child's stdin")
        .write_all(b"go\n")
        .expect("let the child go");
    let output = child.wait_with_output().expect("the child ends");
    drop(job);
    output
}

/// **The remover's command, started as `start` says**: the door for a child that leaves this
/// process's job, or the plain quiet door for one that stays in it. The remover names all three
/// of its streams itself ([`schedule_by`]).
fn remover_command(copy: &Path, start: RemoverStart) -> std::process::Command {
    match start {
        RemoverStart::OutOfTheJob => crate::quiet_breakaway_command(copy),
        RemoverStart::InsideTheJob => crate::quiet_command(copy),
    }
}

/// Create the native remover under `private_root`, start it as `start` says
/// (out of this process's job, or inside a job that keeps its processes past
/// its close: [`Room`]), and return only after it has parsed its inherited
/// environment and acknowledged readiness. This is a hand-off protocol, not authentication
/// against another process running as the same account.
///
/// **How long the acknowledgement may take is the caller's** (0.4.10 plan row
/// 14): `ready_within` bounds the one wait, the product's door passes its own
/// bound and a test chooses its own. A child that has not answered by then is
/// stopped and its copy discarded, retried on the delete backoff while the
/// stopped image still holds it (Windows, plan row 65); only a copy held past
/// that is left for the next purge's "Uninstaller staging" row. Nothing has
/// been removed.
///
/// # Errors
/// The private directory/copy could not be made, the copy differed from the
/// running executable, the job object refused breakaway, or the child did not
/// reach its readiness handshake within `ready_within`. Nothing has been
/// removed in those cases.
pub fn schedule(
    worker: &WorkerCtx,
    removal: &Removal,
    private_root: &Path,
    ready_within: Duration,
    start: RemoverStart,
) -> io::Result<()> {
    schedule_by(
        worker,
        removal,
        private_root,
        ready_within,
        start,
        &RealClock,
    )
}

/// [`schedule`], with its one wait — for the reader's answer, up to `ready_within` — made on
/// `clock` (0.4.10 plan row 66): [`RealClock`] in the product, which makes the one `recv_timeout`
/// of the whole bound; in a test, a counted clock that writes down the bound it was asked for and
/// spends it without waiting, so "the bound ran out" is a fact of the test, never a race against
/// a real child's start.
fn schedule_by(
    worker: &WorkerCtx,
    removal: &Removal,
    private_root: &Path,
    ready_within: Duration,
    start: RemoverStart,
    clock: &dyn LaunchClock,
) -> io::Result<()> {
    validate(removal, private_root)?;
    fs::create_dir_all(private_root)?;
    validate_private_root(private_root)?;
    let private = private_directory(private_root)?;
    let copy = private.join(if cfg!(windows) {
        COPY_NAME_WINDOWS
    } else {
        COPY_NAME_UNIX
    });
    if let Err(error) = copy_new(worker, &removal.program, &copy) {
        discard_copy(worker, &copy, &private);
        return Err(error);
    }
    match FileIdentity::of(&copy) {
        Ok(identity) if identity == removal.program_identity => {}
        Ok(_) => {
            discard_copy(worker, &copy, &private);
            return Err(io::Error::other(
                "the private remover copy differs from the running executable",
            ));
        }
        Err(error) => {
            discard_copy(worker, &copy, &private);
            return Err(error);
        }
    }

    // On Windows this handle denies write and delete sharing until the child
    // says it is running from the copy. After that the image section holds the
    // executable. It closes the create-to-execute replacement window.
    let copy_guard = match guard_copy(&copy) {
        Ok(guard) => guard,
        Err(error) => {
            discard_copy(worker, &copy, &private);
            return Err(error);
        }
    };
    // libtest on Windows is commonly placed in a job which deliberately
    // forbids breakaway, and a test's start chooses none: this harness arm
    // starts the copy inside the test's job, so the native-copy exercise runs
    // under every runner. The product starts it as its door decided.
    #[cfg(test)]
    let start = {
        let _ = start;
        RemoverStart::InsideTheJob
    };
    let mut command = remover_command(&copy, start);
    command
        // The copied process removes `private` and, when empty, its Folio
        // parent before it exits. Its current directory must therefore live
        // outside both of them.
        .current_dir(private_root.parent().unwrap_or(private_root))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        // Not the terminal's foreground process group: closing the terminal
        // must not hang up the native remover before it reports its result.
        command.process_group(0);
    }
    put_environment(&mut command, removal, &private);
    #[cfg(not(test))]
    command.arg(REMOVE_FLAG);
    #[cfg(test)]
    command.args([
        "--exact",
        "deferred_removal::tests::a_native_remover_copy_runs_the_plan",
        "--nocapture",
    ]);

    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(error) => {
            drop(copy_guard);
            discard_copy(worker, &copy, &private);
            return Err(error);
        }
    };
    let Some(ready) = child.stdout.take() else {
        drop(copy_guard);
        return stop_child(
            worker,
            child,
            &copy,
            &private,
            io::Error::other("the remover has no readiness pipe"),
        );
    };
    let Some(mut release) = child.stdin.take() else {
        drop(copy_guard);
        return stop_child(
            worker,
            child,
            &copy,
            &private,
            io::Error::other("the remover has no release pipe"),
        );
    };
    let (sent, received) = mpsc::sync_channel::<ReadyAnswer>(1);
    if let Err(error) = crate::spawn_at_priority(
        "folio-remover-ready",
        crate::ThreadPriority::BelowNormal,
        move |_| {
            let mut reader = BufReader::new(ready);
            let answer = loop {
                let mut line = String::new();
                match reader.read_line(&mut line) {
                    Ok(0) => break Ok(line),
                    Ok(_) if line.trim_end() == READY_LINE => break Ok(line),
                    Ok(_) if line.starts_with("refused:") => break Ok(line),
                    Ok(_) => {}
                    Err(error) => break Err(error),
                }
            };
            let _ = sent.send(answer);
        },
    ) {
        drop(copy_guard);
        return stop_child(worker, child, &copy, &private, error);
    }
    let mut answer = None;
    clock.wait(
        ready_within,
        &mut |within| match received.recv_timeout(within) {
            Err(mpsc::RecvTimeoutError::Timeout) => false,
            heard => {
                answer = Some(heard);
                true
            }
        },
    );
    match answer {
        Some(Ok(Ok(line))) if line.trim_end() == READY_LINE => {
            match child.try_wait() {
                Ok(Some(status)) => {
                    drop(copy_guard);
                    return stop_child(
                        worker,
                        child,
                        &copy,
                        &private,
                        io::Error::other(format!(
                            "the remover exited after readiness with {status}"
                        )),
                    );
                }
                Ok(None) => {}
                Err(error) => {
                    drop(copy_guard);
                    return stop_child(worker, child, &copy, &private, error);
                }
            }
            // The child has parsed the inherited plan but cannot touch it until
            // this byte arrives. This makes readiness a real hand-off: the
            // scheduler observes a live remover while the executable copy is
            // still held on platforms whose file semantics provide that hold.
            if let Err(error) = release.write_all(b"go\n").and_then(|()| release.flush()) {
                drop(copy_guard);
                return stop_child(worker, child, &copy, &private, error);
            }
            drop(release);
            drop(copy_guard);
            Ok(())
        }
        Some(Ok(Ok(line))) => {
            drop(copy_guard);
            stop_child(
                worker,
                child,
                &copy,
                &private,
                io::Error::other(format!("unexpected remover readiness: {line:?}")),
            )
        }
        Some(Ok(Err(error))) => {
            drop(copy_guard);
            stop_child(worker, child, &copy, &private, error)
        }
        None | Some(Err(mpsc::RecvTimeoutError::Timeout)) => {
            drop(copy_guard);
            stop_child(
                worker,
                child,
                &copy,
                &private,
                io::Error::new(io::ErrorKind::TimedOut, "the remover did not become ready"),
            )
        }
        Some(Err(mpsc::RecvTimeoutError::Disconnected)) => {
            drop(copy_guard);
            stop_child(
                worker,
                child,
                &copy,
                &private,
                io::Error::other("the remover readiness pipe closed"),
            )
        }
    }
}

fn validate_private_root(path: &Path) -> io::Result<()> {
    let metadata = fs::symlink_metadata(path)?;
    if crate::cleanup::is_link(&metadata) || !metadata.is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "the private remover root is not an ordinary directory",
        ));
    }
    let account = crate::install_evidence::current_account()?;
    let owner = crate::install_evidence::owner_of(path)?;
    if !account.owns(&owner) {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "the private remover root is not owned by this account",
        ));
    }
    Ok(())
}

fn stop_child(
    worker: &WorkerCtx,
    mut child: Child,
    copy: &Path,
    private: &Path,
    error: io::Error,
) -> io::Result<()> {
    let _ = child.kill();
    let _ = child.wait();
    // The process handle goes before the discard, so nothing of this process
    // holds the stopped child. Whether an open process handle prolongs the
    // killed image's hold on its file is not measured (plan row 65's review,
    // Q1); closing it first costs nothing.
    drop(child);
    discard_copy(worker, copy, private);
    Err(error)
}

/// **A refused schedule's copy and private folder go** (0.4.10 plan row 65):
/// every road of `schedule_by` that gives up after the private folder was made
/// ends here, a stopped child's and a refused copy's alike. On Windows a killed
/// image still holds its file for a moment after `wait` returns, so one delete
/// would nearly always fail and leave the copy for the next purge. Each try
/// deletes the copy and then the private folder, on the remover's own delete
/// backoff — `DELETE_ATTEMPTS` tries, pausing `FIRST_DELETE_BACKOFF` doubled up
/// to `MAX_DELETE_BACKOFF` — until the private folder is gone; the per-user
/// folder is retired after. A road where the first try succeeds pauses not at
/// all; a copy still held after the last try is left for the next purge's
/// "Uninstaller staging" row.
fn discard_copy(worker: &WorkerCtx, copy: &Path, private: &Path) {
    let mut backoff = FIRST_DELETE_BACKOFF;
    for attempt in 0..DELETE_ATTEMPTS {
        if absent_after(fs::remove_file(copy)) && absent_after(fs::remove_dir(private)) {
            break;
        }
        if attempt + 1 < DELETE_ATTEMPTS {
            crate::wait::sleep_within(worker, backoff);
            backoff = next_delete_backoff(backoff);
        }
    }
    retire_private(private);
}

/// Whether a removal left its path absent: it removed it, or found nothing.
fn absent_after(removal: io::Result<()>) -> bool {
    match removal {
        Ok(()) => true,
        Err(error) => error.kind() == io::ErrorKind::NotFound,
    }
}

/// The pause after `backoff` on the remover's delete backoff: doubled, up to
/// `MAX_DELETE_BACKOFF`.
fn next_delete_backoff(backoff: Duration) -> Duration {
    (backoff * 2).min(MAX_DELETE_BACKOFF)
}

/// **The remover's folders go when nothing of them remains**: the private
/// folder, then the per-user folder the door made for removers once no other
/// remover's private folder is left in it. The one owner for both roads — a
/// remover that finished and a schedule that was refused.
fn retire_private(private: &Path) {
    let _ = fs::remove_dir(private);
    if let Some(removers) = private.parent() {
        let _ = fs::remove_dir(removers);
    }
}

fn validate(removal: &Removal, private_root: &Path) -> io::Result<()> {
    if !private_root.is_absolute() || !removal.program.is_absolute() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "the remover and its private root must be absolute",
        ));
    }
    if removal.items.iter().any(|item| !item.path().is_absolute())
        || removal
            .folder
            .as_ref()
            .is_some_and(|path| !path.is_absolute())
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "every removal path must be absolute",
        ));
    }
    Ok(())
}

fn private_directory(root: &Path) -> io::Result<PathBuf> {
    for _ in 0..32 {
        let nonce = crate::attention_pipe::unguessable_bits();
        let path = root.join(format!("uninstall-{nonce:032x}"));
        #[cfg(unix)]
        let made = {
            use std::os::unix::fs::DirBuilderExt;
            let mut builder = fs::DirBuilder::new();
            builder.mode(0o700);
            builder.create(&path)
        };
        #[cfg(not(unix))]
        let made = fs::create_dir(&path);
        match made {
            Ok(()) => {
                let account = crate::install_evidence::current_account()?;
                let owner = crate::install_evidence::owner_of(&path)?;
                if !account.owns(&owner) {
                    let _ = fs::remove_dir(&path);
                    return Err(io::Error::new(
                        io::ErrorKind::PermissionDenied,
                        "the private remover directory is not owned by this account",
                    ));
                }
                return Ok(path);
            }
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "could not create a fresh private remover directory",
    ))
}

fn copy_new(_worker: &WorkerCtx, from: &Path, to: &Path) -> io::Result<()> {
    let mut source = File::open(from)?;
    let mut target = OpenOptions::new().write(true).create_new(true).open(to)?;
    io::copy(&mut source, &mut target)?;
    target.sync_all()?;
    fs::set_permissions(to, source.metadata()?.permissions())?;
    Ok(())
}

#[cfg(windows)]
fn guard_copy(path: &Path) -> io::Result<File> {
    use std::os::windows::fs::OpenOptionsExt;
    const FILE_SHARE_READ: u32 = 1;
    OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .open(path)
}

#[cfg(not(windows))]
fn guard_copy(path: &Path) -> io::Result<File> {
    File::open(path)
}

fn key(name: &str) -> String {
    format!("{ENV_PREFIX}{name}")
}

fn indexed(name: &str, index: usize) -> String {
    key(&format!("{name}_{index}"))
}

fn put_environment(command: &mut std::process::Command, removal: &Removal, private: &Path) {
    command
        .env(key("PRIVATE"), private)
        .env(key("PROGRAM"), &removal.program)
        .env(
            key("PROGRAM_SIZE"),
            removal.program_identity.size.to_string(),
        )
        .env(key("PROGRAM_SHA256"), &removal.program_identity.sha256)
        .env(key("WAIT_COUNT"), removal.after.len().to_string())
        .env(key("ITEM_COUNT"), removal.items.len().to_string())
        .env(key("TITLE"), &removal.words.title)
        .env(key("STILL_RUNNING"), &removal.words.still_running)
        .env(key("FILES_LEFT"), &removal.words.files_left)
        .env(key("RESULT_AT"), &removal.words.result_at);
    if let Some(folder) = &removal.folder {
        command.env(key("FOLDER"), folder);
    }
    for (index, waited) in removal.after.iter().enumerate() {
        command
            .env(indexed("WAIT_PID", index), waited.process.pid.to_string())
            .env(
                indexed("WAIT_STARTED", index),
                waited.process.started.to_string(),
            )
            .env(indexed("WAIT_NAME", index), &waited.name);
    }
    for (index, item) in removal.items.iter().enumerate() {
        command
            .env(indexed("ITEM_KIND", index), item.kind())
            .env(indexed("ITEM_PATH", index), item.path());
        if let Item::File { expected, .. } = item {
            command
                .env(indexed("ITEM_SIZE", index), expected.size.to_string())
                .env(indexed("ITEM_SHA256", index), &expected.sha256);
        }
    }
}

/// Run the internal remover described by the inherited environment. This is
/// the entire body of `folio.exe --uninstall-remove`; the undocumented word is
/// not an authentication boundary.
pub fn run_from_environment(worker: &WorkerCtx) -> i32 {
    let parsed = removal_from_environment(worker);
    let (removal, private) = match parsed {
        Ok(value) => value,
        Err(error) => {
            return failure_without_plan(worker, error);
        }
    };
    if writeln!(io::stdout(), "{READY_LINE}")
        .and_then(|_| io::stdout().flush())
        .is_err()
    {
        return 1;
    }
    let mut release = String::new();
    if io::stdin().read_line(&mut release).is_err() || release.trim_end() != "go" {
        return 1;
    }
    let result = perform(worker, &removal, REMOVAL_TIMEOUT);
    finish(
        worker,
        &removal.words,
        &private,
        &removal.program_identity,
        result,
    )
}

fn failure_without_plan(_worker: &WorkerCtx, error: io::Error) -> i32 {
    let _ = writeln!(io::stdout(), "refused: {error}");
    let _ = io::stdout().flush();
    1
}

fn removal_from_environment(_worker: &WorkerCtx) -> io::Result<(Removal, PathBuf)> {
    let private = required_path("PRIVATE")?;
    if !private
        .file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.starts_with("uninstall-") && name.len() > "uninstall-".len())
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "the remover directory has an invalid name",
        ));
    }
    let program = required_path("PROGRAM")?;
    let program_identity = FileIdentity {
        size: required_number("PROGRAM_SIZE")?,
        sha256: required_string("PROGRAM_SHA256")?,
    };
    let wait_count: usize = required_number("WAIT_COUNT")?;
    let item_count: usize = required_number("ITEM_COUNT")?;
    if wait_count > 1024 || item_count > 1024 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "the removal plan is too large",
        ));
    }
    let mut after = Vec::with_capacity(wait_count);
    for index in 0..wait_count {
        after.push(WaitFor {
            process: Running {
                pid: required_indexed_number("WAIT_PID", index)?,
                started: required_indexed_number("WAIT_STARTED", index)?,
            },
            name: required_indexed("WAIT_NAME", index)?,
        });
    }
    let mut items = Vec::with_capacity(item_count);
    for index in 0..item_count {
        let kind = required_indexed("ITEM_KIND", index)?;
        let path = PathBuf::from(required_indexed("ITEM_PATH", index)?);
        match kind.to_str() {
            Some("file") => items.push(Item::File {
                path,
                expected: FileIdentity {
                    size: required_indexed_number("ITEM_SIZE", index)?,
                    sha256: required_indexed("ITEM_SHA256", index)?
                        .into_string()
                        .map_err(|_| io::Error::other("a digest is not Unicode"))?,
                },
            }),
            Some("directory") => items.push(Item::Directory(path)),
            _ => return Err(io::Error::other("an item has an unknown kind")),
        }
    }
    let removal = Removal {
        program,
        program_identity,
        after,
        items,
        folder: std::env::var_os(key("FOLDER")).map(PathBuf::from),
        words: FailureWords {
            title: required_string("TITLE")?,
            still_running: required_string("STILL_RUNNING")?,
            files_left: required_string("FILES_LEFT")?,
            result_at: required_string("RESULT_AT")?,
        },
    };
    validate(&removal, &private)?;
    let current = std::env::current_exe()?;
    let current_parent = current
        .parent()
        .ok_or_else(|| io::Error::other("the remover executable has no parent"))?;
    if fs::canonicalize(current_parent)? != fs::canonicalize(&private)? {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "the remover is not running from its private directory",
        ));
    }
    if FileIdentity::of(&current)? != removal.program_identity {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "the remover copy no longer matches the planned program",
        ));
    }
    Ok((removal, private))
}

fn required(name: &str) -> io::Result<OsString> {
    std::env::var_os(key(name))
        .ok_or_else(|| io::Error::other(format!("missing remover field {name}")))
}

fn required_string(name: &str) -> io::Result<String> {
    required(name)?
        .into_string()
        .map_err(|_| io::Error::other(format!("remover field {name} is not Unicode")))
}

fn required_path(name: &str) -> io::Result<PathBuf> {
    Ok(PathBuf::from(required(name)?))
}

fn required_number<T: std::str::FromStr>(name: &str) -> io::Result<T> {
    required_string(name)?
        .parse()
        .map_err(|_| io::Error::other(format!("remover field {name} is not a number")))
}

fn required_indexed(name: &str, index: usize) -> io::Result<OsString> {
    std::env::var_os(indexed(name, index))
        .ok_or_else(|| io::Error::other(format!("missing remover field {name}_{index}")))
}

fn required_indexed_number<T: std::str::FromStr>(name: &str, index: usize) -> io::Result<T> {
    required_indexed(name, index)?
        .into_string()
        .map_err(|_| io::Error::other(format!("remover field {name}_{index} is not Unicode")))?
        .parse()
        .map_err(|_| io::Error::other(format!("remover field {name}_{index} is not a number")))
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct LeftItem {
    path: PathBuf,
    error: Option<String>,
}

impl LeftItem {
    fn at(path: &Path, error: Option<io::Error>) -> Self {
        Self {
            path: path.to_path_buf(),
            error: error.map(|error| error.to_string()),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Outcome {
    Removed,
    TimedOut(Vec<OsString>),
    Left(Vec<LeftItem>),
}

fn perform(worker: &WorkerCtx, removal: &Removal, within: Duration) -> Outcome {
    perform_with(
        worker,
        removal,
        within,
        DELETE_ATTEMPTS,
        FIRST_DELETE_BACKOFF,
    )
}

fn perform_with(
    worker: &WorkerCtx,
    removal: &Removal,
    within: Duration,
    attempts: usize,
    first_backoff: Duration,
) -> Outcome {
    let until = Instant::now() + within;
    loop {
        let mut running: Vec<OsString> = removal
            .after
            .iter()
            .filter(|waited| crate::install_flip::still_running(waited.process))
            .map(|waited| waited.name.clone())
            .collect();
        let images = match crate::install_flip::running_from(&removal.program) {
            Ok(images) => images,
            Err(error) if error.kind() == io::ErrorKind::Unsupported => Vec::new(),
            Err(error) => {
                return Outcome::Left(vec![LeftItem::at(&removal.program, Some(error))]);
            }
        };
        for process in images {
            let name = crate::install_flip::image_name(process).unwrap_or_else(|| {
                removal
                    .program
                    .file_name()
                    .unwrap_or_else(|| std::ffi::OsStr::new("folio"))
                    .to_os_string()
            });
            if !running.contains(&name) {
                running.push(name);
            }
        }
        if running.is_empty() {
            break;
        }
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Outcome::TimedOut(running);
        }
        crate::wait::sleep_within(worker, WAIT_POLL.min(left));
    }

    remove_with(
        worker,
        removal,
        attempts,
        first_backoff,
        remove_item,
        remove_empty_folder,
        |path| fs::exists(path),
    )
}

fn remove_with(
    worker: &WorkerCtx,
    removal: &Removal,
    attempts: usize,
    first_backoff: Duration,
    mut remove: impl FnMut(&Item) -> io::Result<bool>,
    mut remove_folder: impl FnMut(&Path) -> io::Result<bool>,
    mut exists: impl FnMut(&Path) -> io::Result<bool>,
) -> Outcome {
    struct Pending<'a> {
        item: &'a Item,
        removed: bool,
        last_error: Option<io::Error>,
    }

    let mut pending: Vec<Pending<'_>> = removal
        .items
        .iter()
        .map(|item| Pending {
            item,
            removed: false,
            last_error: None,
        })
        .collect();
    let mut folder_removed = removal.folder.is_none();
    let mut folder_error = None;
    let mut backoff = first_backoff;
    for attempt in 0..attempts {
        for state in pending.iter_mut().filter(|state| !state.removed) {
            match remove(state.item) {
                Ok(removed) => state.removed = removed,
                Err(error) => state.last_error = Some(error),
            }
        }
        if pending.iter().all(|state| state.removed)
            && let Some(folder) = removal.folder.as_deref()
            && !folder_removed
        {
            match remove_folder(folder) {
                Ok(removed) => folder_removed = removed,
                Err(error) => folder_error = Some(error),
            }
        }
        if pending.iter().all(|state| state.removed) && folder_removed {
            break;
        }
        if attempt + 1 < attempts {
            crate::wait::sleep_within(worker, backoff);
            backoff = next_delete_backoff(backoff);
        }
    }

    let mut left = Vec::new();
    for state in pending {
        match exists(state.item.path()) {
            Ok(false) => {}
            Ok(true) => left.push(LeftItem::at(state.item.path(), state.last_error)),
            Err(error) => left.push(LeftItem::at(state.item.path(), Some(error))),
        }
    }
    if let Some(folder) = removal.folder.as_deref() {
        match exists(folder) {
            Ok(false) => {}
            Ok(true) => left.push(LeftItem::at(folder, folder_error)),
            Err(error) => left.push(LeftItem::at(folder, Some(error))),
        }
    }
    if left.is_empty() {
        Outcome::Removed
    } else {
        Outcome::Left(left)
    }
}

fn remove_item(item: &Item) -> io::Result<bool> {
    match item {
        Item::File { path, expected } => remove_verified_file(path, expected),
        Item::Directory(path) => remove_empty_folder(path),
    }
}

fn remove_verified_file(path: &Path, expected: &FileIdentity) -> io::Result<bool> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(true),
        Err(error) => return Err(error),
    };
    if crate::cleanup::is_link(&metadata) || !metadata.is_file() {
        return Ok(false);
    }
    let file = File::open(path)?;
    if crate::file_replace::file_link_count(&file)? != 1 {
        return Ok(false);
    }
    if file.metadata()?.len() != expected.size || digest(file)? != expected.sha256 {
        return Ok(false);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const READ_ONLY: u32 = 1;
        if metadata.file_attributes() & READ_ONLY != 0 {
            crate::file_replace::set_file_attributes(
                path,
                metadata.file_attributes() & !READ_ONLY,
            )?;
        }
    }
    fs::remove_file(path)?;
    fs::exists(path).map(|exists| !exists)
}

fn remove_empty_folder(path: &Path) -> io::Result<bool> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(true),
        Err(error) => return Err(error),
    };
    if crate::cleanup::is_link(&metadata) || !metadata.is_dir() {
        return Ok(false);
    }
    match fs::remove_dir(path) {
        Ok(()) => Ok(true),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(true),
        Err(error) => Err(error),
    }
}

fn digest(mut file: File) -> io::Result<String> {
    let mut hasher = bt_winres::digest::Sha256::new();
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(bt_winres::digest::hex(&hasher.finish()))
}

fn finish(
    worker: &WorkerCtx,
    words: &FailureWords,
    private: &Path,
    remover_identity: &FileIdentity,
    outcome: Outcome,
) -> i32 {
    finish_with(worker, words, private, outcome, || {
        retire_self(private, remover_identity)
    })
}

fn finish_with(
    _worker: &WorkerCtx,
    words: &FailureWords,
    private: &Path,
    outcome: Outcome,
    retire: impl FnOnce() -> io::Result<()>,
) -> i32 {
    let result = private.join(RESULT_NAME);
    let failure = failure_summary(words, outcome);
    if let Some(failure) = failure {
        let text = format!("{failure}\n{}\n{}", words.result_at, result.display());
        let written = fs::write(&result, format!("{text}\n"));
        let self_result = retire();
        let mut shown = match written {
            Ok(()) => text,
            Err(error) => format!("{failure}\n{error}"),
        };
        if let Err(error) = self_result {
            shown = format!("{shown}\n{}\n{error}", words.files_left);
        };
        show_failure(&words.title, &shown);
        1
    } else {
        match retire() {
            Ok(()) => 0,
            Err(error) => {
                let executable = std::env::current_exe()
                    .map(|path| path.display().to_string())
                    .unwrap_or_else(|_| "folio-remover".to_owned());
                let text = format!(
                    "{}\n{}\n{}\n{}\n{error}",
                    words.files_left,
                    executable,
                    words.result_at,
                    result.display()
                );
                let _ = fs::write(&result, format!("{text}\n"));
                show_failure(&words.title, &text);
                1
            }
        }
    }
}

#[cfg(not(test))]
fn show_failure(title: &str, text: &str) {
    crate::standalone_alert(title, text);
}

// A failing remover test must never open an ownerless native window. The text
// and result-file contract are exercised through `failure_text` instead.
#[cfg(test)]
fn show_failure(_title: &str, _text: &str) {}

fn failure_summary(words: &FailureWords, outcome: Outcome) -> Option<String> {
    match outcome {
        Outcome::Removed => None,
        Outcome::TimedOut(names) => Some(format!(
            "{}\n{}",
            words.still_running,
            names
                .iter()
                .map(|name| name.to_string_lossy())
                .collect::<Vec<_>>()
                .join("\n")
        )),
        Outcome::Left(paths) => Some(format!(
            "{}\n{}",
            words.files_left,
            paths
                .iter()
                .map(|left| match &left.error {
                    Some(error) => format!("{}: {error}", left.path.display()),
                    None => left.path.display().to_string(),
                })
                .collect::<Vec<_>>()
                .join("\n")
        )),
    }
}

#[cfg(test)]
fn failure_text(words: &FailureWords, result: &Path, outcome: Outcome) -> Option<String> {
    failure_summary(words, outcome)
        .map(|failure| format!("{failure}\n{}\n{}", words.result_at, result.display()))
}

fn retire_self(private: &Path, expected: &FileIdentity) -> io::Result<()> {
    let executable = std::env::current_exe()?;
    if FileIdentity::of(&executable)? != *expected {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "the remover executable was replaced",
        ));
    }
    self_delete(&executable)?;
    retire_private(private);
    Ok(())
}

#[cfg(unix)]
fn self_delete(path: &Path) -> io::Result<()> {
    fs::remove_file(path)
}

#[cfg(windows)]
fn self_delete(path: &Path) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::Storage::FileSystem::{
        CreateFileW, DELETE, FILE_ATTRIBUTE_NORMAL, FILE_DISPOSITION_FLAG_DELETE,
        FILE_DISPOSITION_FLAG_POSIX_SEMANTICS, FILE_DISPOSITION_INFO_EX,
        FILE_DISPOSITION_INFO_EX_FLAGS, FILE_RENAME_INFO, FILE_SHARE_DELETE, FILE_SHARE_READ,
        FILE_SHARE_WRITE, FileDispositionInfoEx, FileRenameInfo, OPEN_EXISTING,
        SetFileInformationByHandle,
    };
    use windows::core::PCWSTR;

    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    let open = || {
        // SAFETY: the terminated path lives across the call; the returned
        // handle is immediately placed in `OwnedHandle`.
        let opened = unsafe {
            CreateFileW(
                PCWSTR(wide.as_ptr()),
                DELETE.0,
                FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                None,
                OPEN_EXISTING,
                FILE_ATTRIBUTE_NORMAL,
                None,
            )
        }
        .map_err(|_| io::Error::last_os_error())?;
        // SAFETY: `opened` is owned by this call alone.
        Ok::<_, io::Error>(unsafe { OwnedHandle::from_raw_handle(opened.0) })
    };
    // A mapped Windows image cannot be given POSIX delete disposition at its
    // ordinary stream. Renaming that stream first detaches the mapped image
    // from the file's deletable name without introducing another filesystem
    // entry. The containing directory is unpredictable and account-owned, so
    // this fixed stream name belongs to this fresh copy alone.
    let owned = open()?;
    let stream: Vec<u16> = std::ffi::OsStr::new(":folio-remover")
        .encode_wide()
        .collect();
    let header = std::mem::offset_of!(FILE_RENAME_INFO, FileName);
    let length = header + stream.len() * std::mem::size_of::<u16>();
    let mut buffer = vec![0u64; length.div_ceil(std::mem::size_of::<u64>()) + 1];
    let rename = buffer.as_mut_ptr().cast::<FILE_RENAME_INFO>();
    // SAFETY: `buffer` is aligned for `FILE_RENAME_INFO`, has `length` bytes,
    // and `FileNameLength` describes the copied UTF-16 stream name.
    unsafe {
        (*rename).Anonymous.ReplaceIfExists = false;
        (*rename).RootDirectory = HANDLE::default();
        (*rename).FileNameLength = u32::try_from(stream.len() * 2)
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "a stream name too long"))?;
        std::ptr::copy_nonoverlapping(
            stream.as_ptr(),
            buffer.as_mut_ptr().cast::<u8>().add(header).cast::<u16>(),
            stream.len(),
        );
        SetFileInformationByHandle(
            HANDLE(owned.as_raw_handle()),
            FileRenameInfo,
            rename.cast(),
            u32::try_from(length)
                .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "rename data too long"))?,
        )
    }
    .map_err(|_| io::Error::last_os_error())?;
    drop(owned);

    let owned = open()?;
    let disposition = FILE_DISPOSITION_INFO_EX {
        Flags: FILE_DISPOSITION_INFO_EX_FLAGS(
            FILE_DISPOSITION_FLAG_DELETE.0 | FILE_DISPOSITION_FLAG_POSIX_SEMANTICS.0,
        ),
    };
    // SAFETY: the handle and fixed-size structure are live for the call.
    unsafe {
        SetFileInformationByHandle(
            HANDLE(owned.as_raw_handle()),
            FileDispositionInfoEx,
            &raw const disposition as *const _,
            u32::try_from(std::mem::size_of::<FILE_DISPOSITION_INFO_EX>())
                .expect("FILE_DISPOSITION_INFO_EX fits u32"),
        )
    }
    .map_err(|_| io::Error::last_os_error())?;
    drop(owned);
    Ok(())
}

#[cfg(not(any(windows, unix)))]
fn self_delete(_path: &Path) -> io::Result<()> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "native self-removal is unsupported on this platform",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::launch_clock::{CountedClock, Turn};

    fn sandbox(tag: &str) -> PathBuf {
        let root = bt_testpath::temp_path(&format!("folio-native-removal-{tag}"));
        fs::create_dir_all(&root).unwrap();
        root
    }

    fn identity(path: &Path) -> FileIdentity {
        FileIdentity::of(path).unwrap()
    }

    fn words() -> FailureWords {
        FailureWords {
            title: "Folio".to_owned(),
            still_running: "Still running:".to_owned(),
            files_left: "Folio could not remove:".to_owned(),
            result_at: "Details were saved to:".to_owned(),
        }
    }

    fn removal(program: &Path, item: Item, folder: Option<PathBuf>) -> Removal {
        Removal {
            program: program.to_path_buf(),
            program_identity: identity(program),
            after: Vec::new(),
            items: vec![item],
            folder,
            words: words(),
        }
    }

    fn on_worker<T: Send + 'static>(body: impl FnOnce(&WorkerCtx) -> T + Send + 'static) -> T {
        match crate::spawn_at_priority(
            "folio-native-removal-test",
            crate::ThreadPriority::BelowNormal,
            body,
        )
        .unwrap()
        .join()
        {
            Ok(answer) => answer,
            Err(panic) => std::panic::resume_unwind(panic),
        }
    }

    /// RED (T-UNINSTALL-SELFHOLD round 3) — **a refused schedule leaves nothing of the remover's
    /// folders**: the copy, its private folder and the per-user folder made for it are gone when
    /// the copy turns out to differ from the program it was copied from.
    ///
    /// MUTATION: in `retire_private`, leave the per-user folder — an empty `Folio-uninstall`
    /// stays behind.
    ///
    /// A refused schedule also waits for nothing (0.4.10 plan row 14): the clock it is handed is
    /// never asked (plan row 66).
    #[test]
    fn a_refused_schedule_leaves_no_remover_folder() {
        let root = sandbox("refused-schedule");
        let program = root.join("folio.exe");
        let other = root.join("other.exe");
        fs::write(&program, b"the installed program").unwrap();
        fs::write(&other, b"another program").unwrap();
        let removers = root.join("Folio-uninstall");
        let removal = Removal {
            program_identity: identity(&other),
            ..removal(
                &program,
                Item::File {
                    path: program.clone(),
                    expected: identity(&program),
                },
                None,
            )
        };
        let private_root = removers.clone();
        let (answer, clock) = on_worker(move |worker| {
            let clock = CountedClock::new(|_, _| Turn::Spend);
            let answer = schedule_by(
                worker,
                &removal,
                &private_root,
                crate::door_skipped::PATIENCE,
                RemoverStart::InsideTheJob,
                &clock,
            );
            (answer, clock)
        });
        let error = answer.unwrap_err().to_string();
        assert!(error.contains("differs"), "{error}");
        assert_eq!(
            clock.asked(),
            Vec::<Duration>::new(),
            "a refused schedule waited for a readiness answer"
        );
        assert!(!removers.exists(), "the remover's folder stayed");
        assert_eq!(fs::read(&program).unwrap(), b"the installed program");
        fs::remove_dir_all(root).unwrap();
    }

    /// RED (T-UNINSTALL-UX round 2, mutation `skip_boundary_digest`) — a file
    /// replaced after planning is not deleted and is named by the outcome.
    #[test]
    fn a_post_plan_replacement_is_not_deleted() {
        let root = sandbox("replacement");
        let file = root.join("folio.exe");
        fs::write(&file, b"planned").unwrap();
        let expected = identity(&file);
        fs::write(&file, b"personal replacement").unwrap();
        let item = Item::File {
            path: file.clone(),
            expected,
        };
        assert!(!remove_item(&item).unwrap());
        assert_eq!(fs::read(&file).unwrap(), b"personal replacement");
        fs::remove_dir_all(root).unwrap();
    }

    /// RED (T-UNINSTALL-UX round 2, mutation `accept_multiple_links`) — the
    /// identity reader refuses a hard-linked file before it can enter a plan.
    #[test]
    fn a_hard_link_is_not_an_owned_file() {
        let root = sandbox("hard-link");
        let file = root.join("folio.exe");
        let twin = root.join("mine.exe");
        fs::write(&file, b"same object").unwrap();
        fs::hard_link(&file, &twin).unwrap();
        let error = FileIdentity::of(&file).unwrap_err().to_string();
        assert!(error.contains("hard link"), "{error}");
        assert_eq!(fs::read(&twin).unwrap(), b"same object");
        fs::remove_dir_all(root).unwrap();
    }

    /// RED (T-UNINSTALL-UX round 2, mutation `drop_copy_guard`) — while the
    /// scheduler holds the copy through the readiness hand-off, a replacement
    /// attempt is refused. The barrier is the attempt's handshake; the timeout
    /// is only an outer deadlock cap.
    #[cfg(windows)]
    #[test]
    fn the_private_remover_cannot_be_replaced_before_readiness() {
        use std::sync::{Arc, Barrier};

        let root = sandbox("guard");
        let copy = root.join(COPY_NAME_WINDOWS);
        fs::write(&copy, b"remover").unwrap();
        let guard = guard_copy(&copy).unwrap();
        let barrier = Arc::new(Barrier::new(2));
        let entered = Arc::clone(&barrier);
        let target = copy.clone();
        let attempt = crate::spawn_at_priority(
            "folio-remover-replacement-test",
            crate::ThreadPriority::BelowNormal,
            move |_| {
                entered.wait();
                let replacement = target.with_extension("replacement");
                fs::write(&replacement, b"attacker").unwrap();
                let answer =
                    fs::remove_file(&target).and_then(|()| fs::rename(&replacement, &target));
                let _ = fs::remove_file(replacement);
                answer
            },
        )
        .unwrap();
        barrier.wait();
        let answer = attempt.join().unwrap();
        assert!(
            answer.is_err(),
            "the held executable name cannot be replaced"
        );
        drop(guard);
        fs::remove_dir_all(root).unwrap();
    }

    /// RED (T-UNINSTALL-UX round 2, mutation `one_shot_held_delete`) — a
    /// Windows image/file held without delete sharing is left for the bounded
    /// retry loop; it is deleted only after that handle closes.
    #[cfg(windows)]
    #[test]
    fn a_held_folio_file_is_not_reported_removed() {
        use std::os::windows::fs::OpenOptionsExt;

        let root = sandbox("held-image");
        let file = root.join("folio.exe");
        fs::write(&file, b"owned image").unwrap();
        let expected = identity(&file);
        let held = OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(&file)
            .unwrap();
        let plan = removal(
            &file,
            Item::File {
                path: file.clone(),
                expected: expected.clone(),
            },
            None,
        );
        let outcome =
            on_worker(move |worker| perform_with(worker, &plan, Duration::ZERO, 1, Duration::ZERO));
        let Outcome::Left(left) = outcome else {
            panic!("a held file is a final failure")
        };
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].path, file);
        assert!(left[0].error.is_some(), "the removal error is preserved");
        assert!(file.exists());
        drop(held);
        assert!(remove_verified_file(&file, &expected).unwrap());
        fs::remove_dir_all(root).unwrap();
    }

    /// RED (T-UNINSTALL-UX round 2, mutation `trust_planned_identity`) — the
    /// destructive boundary checks both length and digest, not either alone.
    #[test]
    fn equal_length_changed_bytes_are_left() {
        let root = sandbox("equal-length");
        let file = root.join("conpty.dll");
        fs::write(&file, b"owned").unwrap();
        let expected = identity(&file);
        fs::write(&file, b"mine!").unwrap();
        let item = Item::File {
            path: file.clone(),
            expected,
        };
        assert!(!remove_item(&item).unwrap());
        assert_eq!(fs::read(&file).unwrap(), b"mine!");
        fs::remove_dir_all(root).unwrap();
    }

    /// RED (T-UNINSTALL-UX round 2, mutation `restore_recursive_directory_delete`) —
    /// a file inserted into a planned tree is not in the byte-identity plan,
    /// so the directory remains non-empty and the personal file survives.
    #[test]
    fn a_post_plan_file_keeps_its_directory() {
        let root = sandbox("late-tree-file");
        let tree = root.join("Folio.app");
        fs::create_dir(&tree).unwrap();
        let personal = tree.join("mine.txt");
        fs::write(&personal, b"mine").unwrap();
        assert!(remove_item(&Item::Directory(tree.clone())).is_err());
        assert_eq!(fs::read(&personal).unwrap(), b"mine");
        fs::remove_dir_all(root).unwrap();
    }

    /// RED (T-UNINSTALL-UX round 2, mutation `wait_by_pid_only`) — a reused
    /// pid/start pair is not waited for. `still_running` is the one identity
    /// authority; changing the recorded instant makes it false.
    #[test]
    fn a_pid_with_another_start_instant_is_not_the_waited_process() {
        let pid = std::process::id();
        let started = crate::install_flip::started_of(pid).unwrap();
        assert!(crate::install_flip::still_running(Running { pid, started }));
        assert!(!crate::install_flip::still_running(Running {
            pid,
            started: started.wrapping_add(1),
        }));
    }

    /// RED (T-UNINSTALL-UX round 2, mutation `omit_result_path_from_failure`) —
    /// a final failure names the live process or remaining path and the result
    /// file where the same answer can be found.
    #[test]
    fn a_final_failure_names_what_remains_and_the_result_file() {
        let result = Path::new("private/result.txt");
        let running = failure_text(
            &words(),
            result,
            Outcome::TimedOut(vec![OsString::from("folio.exe")]),
        )
        .unwrap();
        assert!(running.contains("Still running:\nfolio.exe"), "{running}");
        assert!(
            running.contains(&format!("Details were saved to:\n{}", result.display())),
            "{running}"
        );

        let path = PathBuf::from("install/folio.exe");
        let left = failure_text(
            &words(),
            result,
            Outcome::Left(vec![LeftItem::at(&path, None)]),
        )
        .unwrap();
        assert!(left.contains("Folio could not remove:"), "{left}");
        assert!(left.contains(&path.display().to_string()), "{left}");
        assert!(left.contains(&result.display().to_string()), "{left}");
    }

    /// RED (T-UNINSTALL-UX round 6, mutation `restore_lossy_exists`) — when
    /// removal and the final metadata read are both refused, the final read's
    /// error is attached to the path, the outcome is failure, and `result.txt`
    /// keeps that answer.
    #[test]
    fn a_refused_removal_and_final_read_are_reported_not_removed() {
        let root = sandbox("refused-final-read");
        let program = root.join("source.exe");
        fs::write(&program, b"program").unwrap();
        let path = root.join("install/folio.exe");
        let plan = removal(
            &program,
            Item::File {
                path: path.clone(),
                expected: FileIdentity {
                    size: 7,
                    sha256: "expected".to_owned(),
                },
            },
            None,
        );
        let outcome = on_worker(move |worker| {
            remove_with(
                worker,
                &plan,
                1,
                Duration::ZERO,
                |_| {
                    Err(io::Error::new(
                        io::ErrorKind::PermissionDenied,
                        "removal refused",
                    ))
                },
                |_| Ok(false),
                |_| {
                    Err(io::Error::new(
                        io::ErrorKind::PermissionDenied,
                        "metadata read refused",
                    ))
                },
            )
        });
        let expected = Outcome::Left(vec![LeftItem {
            path: path.clone(),
            error: Some("metadata read refused".to_owned()),
        }]);
        assert_eq!(outcome, expected);

        let private = root.join("private");
        fs::create_dir(&private).unwrap();
        let cleanup_target = private.clone();
        let finished_in = private.clone();
        assert_eq!(
            on_worker(move |worker| {
                finish_with(worker, &words(), &finished_in, outcome, move || {
                    let _ = fs::remove_dir(cleanup_target);
                    Ok(())
                })
            }),
            1
        );
        let result = private.join(RESULT_NAME);
        let text = fs::read_to_string(&result).unwrap();
        assert!(text.contains(&path.display().to_string()), "{text}");
        assert!(text.contains("metadata read refused"), "{text}");
        assert!(result.exists(), "a failed remover keeps its result");
        fs::remove_dir_all(root).unwrap();
    }

    /// RED (T-UNINSTALL-UX round 2, mutation `do_not_release_ready_remover`) —
    /// the test helper's native copy uses the same product handshake and then
    /// removes the sandbox file and the empty folder. Two real bounds stand
    /// over it: the readiness wait, which this test hands the door suites'
    /// patience (0.4.10 plan row 14), and the outer deadlock ceiling around
    /// observing the already-produced result.
    #[test]
    fn a_native_remover_copy_runs_the_plan() {
        if std::env::var_os(key("PRIVATE")).is_some() {
            crate::admission::enter_standalone_main("folio-uninstall-remove-test", |worker| {
                assert_eq!(run_from_environment(worker), 0);
            })
            .unwrap();
            return;
        }
        if cfg!(not(any(windows, unix))) {
            return;
        }
        let root = sandbox("native");
        let install = root.join("install");
        let private = root.join("local/Folio");
        fs::create_dir_all(&install).unwrap();
        let file = install.join("sidecar.bin");
        fs::write(&file, b"owned").unwrap();
        let program = root.join("source-test-program.exe");
        fs::copy(std::env::current_exe().unwrap(), &program).unwrap();
        let plan = removal(
            &program,
            Item::File {
                path: file.clone(),
                expected: identity(&file),
            },
            Some(install.clone()),
        );
        let private_after = private.clone();
        on_worker(move |worker| {
            schedule(
                worker,
                &plan,
                &private,
                crate::door_skipped::PATIENCE,
                RemoverStart::InsideTheJob,
            )
        })
        .unwrap();
        let until = Instant::now() + Duration::from_secs(30);
        while (install.exists() || private_after.exists()) && Instant::now() < until {
            std::thread::yield_now();
        }
        assert!(!install.exists(), "the native remover completed its plan");
        assert!(
            !private_after.exists(),
            "the native remover removed its private copy last"
        );
        let _ = fs::remove_dir_all(root);
    }

    /// RED (0.4.10 plan row 14, T-DEFERRED-REMOVAL-READY-WITHIN-PARAMETER) — **a remover that is
    /// not ready within the caller's bound is stopped at that bound, and nothing is removed**.
    ///
    /// The real copy is started (the copied test executable, as in
    /// `a_native_remover_copy_runs_the_plan`), and the counted clock `schedule_by` is handed spends
    /// the bound without looking at the child (0.4.10 plan row 66), so the child's own speed never
    /// enters the verdict and the readiness wait waits no real time. The one wait is asked for the
    /// caller's bound. The stopped copy's discard may pause on the real delete backoff (at most
    /// 9.15 s) while Windows still holds the killed image (row 65); the timing scan ends at
    /// `schedule_by` and does not see it (noted in `docs/plans/TIMING-BOUND-TESTS.tsv`).
    ///
    /// MUTATION: in `schedule_by`, ask the clock for a constant ten seconds instead of
    /// `ready_within` — the wait is asked for 10 s, not 1.234 s. MUTATION: wait with
    /// `received.recv_timeout` directly instead of on the clock — the clock is never asked.
    ///
    /// RED (0.4.10 plan row 65, T-STOPPED-REMOVER-COPY-DELETED-WITH-A-RETRY) — **the stopped
    /// remover's private folder is gone when `schedule_by` returns**. MUTATION: `discard_copy`
    /// tries once — on Windows the killed image still holds the copy and the folder stays.
    /// MUTATION: `stop_child` discards nothing — the folder stays on every platform.
    #[cfg(any(windows, unix))]
    #[test]
    fn a_remover_not_ready_within_the_callers_bound_is_stopped_at_that_bound() {
        const BOUND: Duration = Duration::from_millis(1_234);
        let root = sandbox("not-ready");
        let install = root.join("install");
        let private_root = root.join("local/Folio");
        fs::create_dir_all(&install).unwrap();
        let file = install.join("sidecar.bin");
        fs::write(&file, b"owned").unwrap();
        let program = root.join("source-test-program.exe");
        fs::copy(std::env::current_exe().unwrap(), &program).unwrap();
        let plan = removal(
            &program,
            Item::File {
                path: file.clone(),
                expected: identity(&file),
            },
            Some(install),
        );
        let private_after = private_root.clone();
        let (answer, clock) = on_worker(move |worker| {
            let clock = CountedClock::new(|_, _| Turn::Spend);
            let answer = schedule_by(
                worker,
                &plan,
                &private_root,
                BOUND,
                RemoverStart::InsideTheJob,
                &clock,
            );
            (answer, clock)
        });
        assert_eq!(
            clock.asked(),
            vec![BOUND],
            "the readiness wait is asked for the caller's bound"
        );
        assert_eq!(
            clock.moved(),
            BOUND,
            "the whole bound is spent, on the count"
        );
        let error = answer.unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::TimedOut, "{error}");
        assert!(
            error.to_string().contains("did not become ready"),
            "{error}"
        );
        assert_eq!(
            fs::read(&file).unwrap(),
            b"owned",
            "a stopped remover removed nothing"
        );
        // On Windows the killed image still holds the copy right after `wait` (a single delete
        // lost in 19 of 20 runs on 2026-11-04); `discard_copy` retries it on the delete backoff
        // (0.4.10 plan row 65), so the folder is gone here on every platform.
        assert!(
            !private_after.exists(),
            "a stopped remover's private folder is discarded"
        );
        let _ = fs::remove_dir_all(root);
    }

    /// RED (0.4.11 plan row 12; its review's M1 and S1) — **the room a job leaves a remover is
    /// read from four of its limits and from who it holds**: no job, or a job that lets a child
    /// leave (asked or silently), is left; a job that lets none leave keeps the remover inside it
    /// only when it does not end its processes at its close, sets no limit on how many it holds,
    /// and holds every process the remover waits for. `uninstall.cmd` under `Start-Process
    /// -Wait` is that case; the door started directly under it, whose parent is the waiter
    /// outside the job, is not.
    ///
    /// MUTATIONS: `room_for` answers a job that lets no child leave as left
    /// (`plant-k12-P2.py`: the 0.4.10 start, refused `ERROR_ACCESS_DENIED` after the cleanup
    /// ran); a job that ends its processes at its close as one the remover may stay in
    /// (`plant-k12-P3.py`); a job whose waiter is outside it as one the remover may stay in
    /// (`plant-k12-P4.py`: the hang the review measured).
    #[test]
    fn the_room_a_job_leaves_a_remover_is_read_from_its_limits() {
        let job = |breakaway, silent_breakaway, kill_on_close, active_processes, holds| {
            Some(Job {
                limits: JobLimits {
                    breakaway,
                    silent_breakaway,
                    kill_on_close,
                    active_processes,
                },
                holds_every_waited_process: holds,
            })
        };
        assert_eq!(room_for(None), Room::OutOfTheJob);
        // Let go: whatever else the job says, the remover leaves it.
        for (kill, active, holds) in [
            (false, false, true),
            (true, false, true),
            (false, true, false),
            (true, true, false),
        ] {
            assert_eq!(
                room_for(job(true, false, kill, active, holds)),
                Room::OutOfTheJob
            );
            assert_eq!(
                room_for(job(false, true, kill, active, holds)),
                Room::OutOfTheJob
            );
        }
        // Kept: inside only when nothing else stands in the way.
        assert_eq!(
            room_for(job(false, false, false, false, true)),
            Room::InsideTheJob
        );
        assert_eq!(
            room_for(job(false, false, true, false, true)),
            Room::Nowhere(NoRoom::EndsItsProcessesAtItsClose)
        );
        assert_eq!(
            room_for(job(false, false, false, true, true)),
            Room::Nowhere(NoRoom::CountsItsProcesses)
        );
        assert_eq!(
            room_for(job(false, false, false, false, false)),
            Room::Nowhere(NoRoom::WaitedForFromOutside)
        );
    }

    /// The helper both job tests below run: a copy of this test binary that waits for the word
    /// `go` on its standard input — said once its parent has put it in a job — then answers on
    /// standard output.
    #[cfg(windows)]
    const JOB_HELPER: &str = "BT_DEFERRED_REMOVAL_JOB_HELPER";

    /// **A copy of this test binary running `test` as a [`JOB_HELPER`] in a fresh job with
    /// `limits`**; its answer line (`ANSWER …`).
    #[cfg(windows)]
    fn answer_from_a_helper_in_a_job(
        test: &str,
        limits: JobLimits,
        active_processes: u32,
    ) -> String {
        let mut helper = crate::quiet_command(std::env::current_exe().expect("test executable"));
        helper
            .args(["--exact", test, "--nocapture"])
            .env(JOB_HELPER, "1");
        let output = run_in_a_job(&mut helper, limits, active_processes);
        let said = String::from_utf8_lossy(&output.stdout);
        let answer = said
            .lines()
            .find_map(|line| line.strip_prefix("ANSWER "))
            .unwrap_or_default()
            .to_owned();
        assert!(
            output.status.success(),
            "the helper failed ({}): {said}\n{}",
            output.status,
            String::from_utf8_lossy(&output.stderr)
        );
        answer
    }

    /// A copy of this test binary a [`JOB_HELPER`] starts as a member of its job: it waits for its
    /// standard input to end, and asserts nothing.
    #[cfg(windows)]
    const JOB_MEMBER: &str = "BT_DEFERRED_REMOVAL_JOB_MEMBER";

    /// **A [`JOB_HELPER`] waits for its parent's `go`**, written once the parent has put it in
    /// its job.
    #[cfg(windows)]
    fn the_parents_go() {
        let mut go = String::new();
        io::stdin().read_line(&mut go).expect("the parent's go");
        assert_eq!(go.trim_end(), "go");
    }

    /// RED (0.4.11 plan row 12; its review's M1 and S1) — **a process reads the room its own job
    /// leaves a remover, and who that job holds**: a helper put in a job with no limit (the job
    /// `Start-Process -Wait` holds what it starts in), in one that ends its processes at its
    /// close, in one that counts its processes, and in one that lets a child leave, reads the room
    /// of the job it is in. In the job with no limit it reads three rooms for three waits: none
    /// (inside), a child it started itself, a member of the job (inside), and its own parent —
    /// this test, outside the job and waiting for it, as `Start-Process -Wait` waits — (none).
    ///
    /// MUTATION: `room_here` reads no job (answers `room_for(None)` whatever holds it); the
    /// first answers are `OutOfTheJob`. Or it reads no member (`holds_every_waited_process`
    /// always true); the parent's wait reads `InsideTheJob`.
    #[cfg(windows)]
    #[test]
    fn a_process_reads_the_room_its_own_job_leaves_a_remover() {
        const TEST: &str =
            "deferred_removal::tests::a_process_reads_the_room_its_own_job_leaves_a_remover";
        let identity = |pid: u32| Running {
            pid,
            started: crate::install_flip::started_of(pid).expect("a running process's start"),
        };
        if std::env::var_os(JOB_MEMBER).is_some() {
            let mut end = String::new();
            let _ = io::stdin().read_line(&mut end);
            return;
        }
        if std::env::var_os(JOB_HELPER).is_some() {
            the_parents_go();
            // A member of this job that is still running while the room is read: a copy of this
            // test binary that waits for its standard input to end.
            let mut member =
                crate::quiet_command(std::env::current_exe().expect("test executable"))
                    .args(["--exact", TEST, "--nocapture"])
                    .env_remove(JOB_HELPER)
                    .env(JOB_MEMBER, "1")
                    .stdin(Stdio::piped())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn()
                    .expect("start a member of this job");
            let parent =
                crate::install_flip::parent_of_this_process().expect("this helper's parent");
            let rooms = [
                room_here(&[]),
                room_here(&[identity(member.id())]),
                room_here(&[identity(std::process::id()), parent]),
            ]
            .map(|room| format!("{:?}", room.expect("read this process's job")));
            drop(member.stdin.take());
            member.wait().expect("the member ends");
            println!("ANSWER {}", rooms.join(", "));
            return;
        }
        let kill_on_close = JobLimits {
            kill_on_close: true,
            ..JobLimits::default()
        };
        for (limits, active, rooms) in [
            (
                JobLimits::default(),
                0,
                "InsideTheJob, InsideTheJob, Nowhere(WaitedForFromOutside)",
            ),
            (
                kill_on_close,
                0,
                "Nowhere(EndsItsProcessesAtItsClose), Nowhere(EndsItsProcessesAtItsClose), \
                 Nowhere(EndsItsProcessesAtItsClose)",
            ),
            (
                JobLimits {
                    active_processes: true,
                    ..JobLimits::default()
                },
                8,
                "Nowhere(CountsItsProcesses), Nowhere(CountsItsProcesses), \
                 Nowhere(CountsItsProcesses)",
            ),
            (
                JobLimits {
                    breakaway: true,
                    ..kill_on_close
                },
                0,
                "OutOfTheJob, OutOfTheJob, OutOfTheJob",
            ),
        ] {
            assert_eq!(
                answer_from_a_helper_in_a_job(TEST, limits, active),
                rooms,
                "the rooms of a job with {limits:?}"
            );
        }
    }

    /// RED (0.4.11 plan row 12; the 0.4.10 rehearsal's G4, C7) — **in a job that lets no child
    /// leave, the start out of it is refused and the start inside it is not**: the two commands
    /// `remover_command` builds, each started from a helper held in a job with no limit — the job
    /// `Start-Process -Wait` holds what it starts in. The start out of the job is the one the
    /// 0.4.10 door made whatever held it, refused `ERROR_ACCESS_DENIED` after the cleanup ran.
    ///
    /// MUTATION: `remover_command` starts `InsideTheJob` through `quiet_breakaway_command`; the
    /// inside start is refused too.
    #[cfg(windows)]
    #[test]
    fn a_job_that_lets_no_child_leave_refuses_the_start_out_of_it_only() {
        const TEST: &str = "deferred_removal::tests::a_job_that_lets_no_child_leave_refuses_the_start_out_of_it_only";
        if std::env::var_os(JOB_HELPER).is_some() {
            the_parents_go();
            let exe = std::env::current_exe().expect("test executable");
            let started = |start| {
                remover_command(&exe, start)
                    // A filter that names no test: the child runs nothing and ends.
                    .args(["--exact", "deferred_removal::tests::no_test_is_named_this"])
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status()
                    .map_or_else(
                        |error| format!("refused {}", error.raw_os_error().unwrap_or(-1)),
                        |status| format!("started {}", status.success()),
                    )
            };
            println!(
                "ANSWER out: {}; inside: {}",
                started(RemoverStart::OutOfTheJob),
                started(RemoverStart::InsideTheJob)
            );
            return;
        }
        assert_eq!(
            answer_from_a_helper_in_a_job(TEST, JobLimits::default(), 0),
            "out: refused 5; inside: started true"
        );
    }
}
