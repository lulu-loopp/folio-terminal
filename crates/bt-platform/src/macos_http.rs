//! **One `GET`, over the operating system's own HTTP stack — the macOS arm**
//! (M4-10).
//!
//! The Windows arm ([`crate::http`]'s other file) says why this is a platform
//! door at all rather than a Rust HTTP client, and every word of it is true
//! here: what the operating system's stack buys is its TLS, its certificate
//! store, its revocation and the proxy configuration a managed laptop is handed
//! — including the PAC file — rather than forty packages and a trust store of
//! our own. `NSURLSession` is that stack on a Mac, it is in Foundation, and it
//! adds not one line to `Cargo.lock`.
//!
//! # Why an ephemeral configuration and not `+[NSURLSession sharedSession]`
//!
//! The shared session is the obvious call and it is the wrong one, for two
//! reasons that are both about state this request must not have.
//!
//! 1. **It is three process-wide stores.** The shared session uses the shared
//!    `NSURLCache`, the shared `NSHTTPCookieStorage` and the shared
//!    `NSURLCredentialStorage`, each of which persists under the container — so
//!    one update check would both read from and write to them.
//!    `bt_app::update`'s whole contract is that the request carries nothing
//!    about the machine and leaves nothing behind; a cookie jar that survives
//!    the process is the opposite of that.
//!    `+[NSURLSessionConfiguration ephemeralSessionConfiguration]` is Apple's
//!    own name for "no persistent storage for caches, cookies, or credentials",
//!    and the session is invalidated before this function returns, so the
//!    in-memory ones go with it.
//! 2. **Its configuration is read-only.** `-[NSURLSession configuration]`
//!    answers a copy, so the shared session cannot be given the two timeouts
//!    this call is bounded by. A door whose deadline cannot be set is not this
//!    door.
//!
//! # Why the delegate and not `dataTaskWithRequest:completionHandler:`
//!
//! The convenience method hands back the whole body at once, and **two of the
//! things this contract promises are decisions that have to be taken while the
//! transfer is still running**:
//!
//! * **The size cap.** [`HttpsGet::cap`] is not a truncation, it is a refusal —
//!   and a refusal that arrives after a gigabyte has already been read is a
//!   refusal that did not do its job. The Windows arm checks before each
//!   `WinHttpReadData`; this checks in `URLSession:dataTask:didReceiveData:`
//!   and cancels the task, which is the same moment.
//! * **The redirect policy.** WinHTTP follows redirects by default and refuses
//!   exactly one kind — `https://` to `http://`
//!   (`WINHTTP_OPTION_REDIRECT_POLICY_DISALLOW_HTTPS_TO_HTTP`), up to
//!   `WINHTTP_OPTION_MAX_HTTP_AUTOMATIC_REDIRECTS`, which is ten.
//!   `NSURLSession` follows them too, and follows the downgrade as well unless
//!   a delegate says otherwise.
//!   `URLSession:task:willPerformHTTPRedirection:newRequest:` is where it says
//!   otherwise, and refusing there hands the `30x` back to this caller as the
//!   final response — which is exactly what WinHTTP does with a redirect it
//!   will not follow, and why both arms then answer `the server answered 302`.
//!
//! Handing the same `NSURLSession` a completion handler *and* a data delegate
//! is not an option: Apple documents that the response and data delegate
//! methods are not called when a completion handler is supplied. So the whole
//! exchange is the delegate's.
//!
//! # The wait, and what bounds it
//!
//! The call is synchronous on the caller's own thread — `bt_app::update::begin`
//! runs it on a thread it started at the background band, and that thread is
//! the one that must block. The delegate runs on a serial queue `NSURLSession`
//! makes for it, so the two never share a thread and there is nothing to
//! deadlock.
//!
//! **A `Mutex` and a `Condvar` rather than a `dispatch_semaphore`**, and the
//! reason is that the body, the status and the refusal have to cross the same
//! boundary as the signal: the delegate is accumulating a `Vec<u8>` that this
//! thread reads, so a lock is there whatever else is. A semaphore beside it
//! would be a second primitive saying the same thing, and
//! `Condvar::wait_timeout` already carries the deadline this call needs.
//!
//! **The deadline is the Windows arm's, restated.**
//! `timeoutIntervalForRequest` is the per-response idle timeout and takes
//! [`HttpsGet::phase_timeout`], which is what WinHTTP's four phase timeouts
//! are; `timeoutIntervalForResource` takes [`HttpsGet::budget`], which is what
//! the read loop's own deadline is over there. This thread then waits
//! `budget + phase_timeout`, because the Windows loop checks its budget
//! *before* a read and so may overshoot by one phase — "nothing here outlives
//! it by more than one phase timeout" is the sentence both arms keep.
//!
//! # The refusals, and which of them are word for word the Windows arm's
//!
//! Three sentences are shared verbatim, because they are statements about the
//! answer rather than about the stack that fetched it, and
//! `update_check_transport_tests` in `lib.rs` pins each of them in both files
//! (the status as its kind, `HttpsRefusal::Status`, whose one `Display` says it
//! for both):
//!
//! | Sentence | When |
//! |---|---|
//! | `the server answered {status}` | any status that is not `200` |
//! | `the body is longer than {cap} bytes` | the cap |
//! | `the body did not arrive inside its budget` | the deadline |
//!
//! A body that is not UTF-8 is not a refusal here since 0.5.0 T-05-ICS-READER:
//! the door hands back bytes, and the update check refuses one that is not
//! text in its own words (`the body is not text`).
//!
//! The rest name this stack the way the Windows arm names its own: a transport
//! failure is `NSURLSession: {what Foundation called it}` where the twin is
//! `WinHttpSendRequest: {error}`. Neither is anything a caller matches on —
//! `bt_app::update` turns every `Err` into the same silence.
//!
//! # Where the answers this module is asked about come from
//!
//! **A server on this machine's own loopback, and never `api.github.com`**
//! (T-CI-PORTABLE). Three of the cases below used to put their questions to the
//! real releases API, which made them a statement about somebody else's rate
//! limit: a shared CI runner is one of a great many machines behind one address,
//! GitHub's unauthenticated limit is per address, and the three answered `403`
//! there and `200` on a developer's Mac for two days. Each now binds a
//! `TcpListener` on `127.0.0.1`, serves one canned HTTP/1.1 response and points
//! the transport at it.
//!
//! The door itself cannot be pointed anywhere but `https://{host}{path}` — that
//! is `address`'s whole job and two cases below pin it — so the exchange is
//! split at the seam it already had: `address` answers *where to send it* and
//! `fetch` does the sending, and it is `fetch` that the loopback cases drive.
//! App Transport Security has nothing to say about a plaintext request to an IP
//! literal, which is what makes that possible at all; `ask_this_machine` in this
//! file's own tests carries what was measured, and what would name itself if it
//! ever changed.

use std::{
    ptr,
    sync::{Arc, Condvar, Mutex, MutexGuard},
    time::{Duration, Instant},
};

use block2::DynBlock;
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2::{AnyThread, DefinedClass, define_class, msg_send};
use objc2_foundation::{
    NSData, NSError, NSHTTPURLResponse, NSInteger, NSMutableURLRequest, NSObject, NSObjectProtocol,
    NSString, NSURL, NSURLRequest, NSURLRequestCachePolicy, NSURLResponse, NSURLSession,
    NSURLSessionConfiguration, NSURLSessionDataDelegate, NSURLSessionDataTask,
    NSURLSessionDelegate, NSURLSessionResponseDisposition, NSURLSessionTask,
    NSURLSessionTaskDelegate, ns_string,
};

use crate::https_download::{Deadlines, Destination, Partial, admit_length};
use crate::launch_clock::{LaunchClock, RealClock};

/// The one request this module knows how to make.
///
/// **The same six fields as the Windows arm, in the same order, with the same
/// names and the same types** — `update_check_transport_tests` compares the two
/// declarations as text. A struct rather than six positional arguments because
/// four of the six are strings and numbers of the same shape, and a caller that
/// transposed `host` and `path` would get a compiling program that asks the
/// wrong server.
#[derive(Clone, Copy, Debug)]
pub struct HttpsGet<'a> {
    /// The host, with no scheme and no slash: `api.github.com`.
    pub host: &'a str,
    /// The path with its leading slash, query string included.
    pub path: &'a str,
    /// The `User-Agent` this request travels under.
    ///
    /// Not optional, and not defaulted: what a request says about the program
    /// making it is exactly the kind of decision that must be visible at the
    /// call site rather than buried here. `docs/PRIVACY.md` names the string the
    /// product actually sends.
    pub user_agent: &'a str,
    /// The per-response idle timeout — WinHTTP's four phase timeouts, and
    /// `timeoutIntervalForRequest` here.
    pub phase_timeout: Duration,
    /// The whole call's own deadline — `timeoutIntervalForResource`, and this
    /// thread's own wait.
    pub budget: Duration,
    /// The most body this will read. A response longer than this is an error
    /// and not a truncation: half a JSON document is not a smaller answer, it is
    /// a different one.
    pub cap: usize,
}

/// How many redirects are followed before the answer is the redirect itself.
///
/// Ten, because ten is `WINHTTP_OPTION_MAX_HTTP_AUTOMATIC_REDIRECTS`'s default
/// and this arm's job is to be the other arm. `NSURLSession`'s own internal
/// limit is twenty, which is why this is counted here rather than left to it.
const MAX_REDIRECTS: u32 = 10;

/// **What the delegate is filling in and the caller is waiting for.**
///
/// One allocation shared by two threads: the caller holds an [`Arc`] of it
/// across the wait and the delegate object holds the other as its ivar, so the
/// state outlives whichever of the two lets go first — including a delegate
/// callback that arrives after this call has already timed out and returned.
struct Exchange {
    /// [`HttpsGet::cap`], copied in so the delegate needs no other reference.
    cap: usize,
    progress: Mutex<Progress>,
    /// Raised once, by `didCompleteWithError:`.
    finished: Condvar,
}

/// The part of the exchange two threads touch.
#[derive(Default)]
struct Progress {
    /// What `didReceiveData:` has appended, and what the caller takes.
    body: Vec<u8>,
    /// The HTTP status, once there is a response. `None` for a task that ended
    /// without one.
    status: Option<NSInteger>,
    /// The first thing that went wrong, and only the first — a task this code
    /// cancelled reports a cancellation afterwards, and the reason it was
    /// cancelled is the one worth carrying.
    refusal: Option<HttpsRefusal>,
    /// How many redirects have been followed.
    redirects: u32,
    /// Whether `didCompleteWithError:` has run.
    done: bool,
}

impl Exchange {
    fn new(cap: usize) -> Self {
        Self {
            cap,
            progress: Mutex::new(Progress::default()),
            finished: Condvar::new(),
        }
    }

    /// The lock, with this crate's standing sentence about a poisoned one.
    fn locked(&self) -> MutexGuard<'_, Progress> {
        self.progress
            .lock()
            .expect("the update check's exchange is not held across a panic")
    }

    /// Record the first thing that went wrong.
    fn refuse(&self, why: HttpsRefusal) {
        let mut progress = self.locked();
        if progress.refusal.is_none() {
            progress.refusal = Some(why);
        }
    }

    /// The task is over, whatever happened to it.
    fn finish(&self) {
        self.locked().done = true;
        self.finished.notify_all();
    }

    /// **Block this thread until the delegate is done, or until the deadline.**
    ///
    /// The deadline is the one failure this side owns: every other outcome is
    /// something the delegate wrote down.
    ///
    /// The deadline is read on `clock` (0.4.9 plan row 150): the product hands
    /// [`RealClock`], whose one wait is this condvar loop for the whole
    /// deadline, so the update check waits as long on the same signal as it
    /// always did; a test hands a counted clock, so "the delegate finished in
    /// time" and "the budget ran out" are facts of the test rather than a race
    /// with a real window. **The clock is the sole judge**: `done` is read only
    /// inside its wait, and a wait it says ran out is the budget's refusal
    /// whatever the delegate has written since.
    fn wait(&self, deadline: Duration, clock: &dyn LaunchClock) -> Result<Vec<u8>, HttpsRefusal> {
        let mut answer = None;
        let answered = clock.wait(deadline, &mut |bound: Duration| {
            let started = Instant::now();
            let mut progress = self.locked();
            while !progress.done {
                let left = bound.saturating_sub(started.elapsed());
                if left.is_zero() {
                    return false;
                }
                let (next, _) = self
                    .finished
                    .wait_timeout(progress, left)
                    .expect("the update check's exchange is not held across a panic");
                progress = next;
            }
            answer = Some(outcome(&mut progress));
            true
        });
        match (answered, answer) {
            (true, Some(answer)) => answer,
            _ => Err(HttpsRefusal::NoAnswer(
                "the body did not arrive inside its budget".to_owned(),
            )),
        }
    }
}

/// **Which of the things that happened is the answer**, as one total function.
///
/// The order is the whole of it, and only one line of it is not obvious: **a
/// status that is not `200` outranks a refusal**, because the refusal in that
/// case is this code's own cancellation coming back as `NSURLErrorCancelled` —
/// the server's number is the fact worth carrying, and it is the fact the
/// Windows arm carries.
fn outcome(progress: &mut Progress) -> Result<Vec<u8>, HttpsRefusal> {
    match (progress.status, progress.refusal.take()) {
        (Some(status), _) if status != 200 => Err(HttpsRefusal::Status(
            u32::try_from(status).unwrap_or(u32::MAX),
        )),
        (_, Some(why)) => Err(why),
        (Some(_), None) => Ok(std::mem::take(&mut progress.body)),
        (None, None) => Err(HttpsRefusal::NoAnswer(
            "the request ended without an answer".to_owned(),
        )),
    }
}

define_class!(
    // SAFETY:
    // - `NSObject` has no subclassing requirements.
    // - This class does not implement `Drop`; its one ivar does, and the
    //   macro's generated `dealloc` runs it.
    #[unsafe(super(NSObject))]
    #[name = "FolioUpdateCheckTransport"]
    #[ivars = Arc<Exchange>]
    struct Transport;

    unsafe impl NSObjectProtocol for Transport {}

    unsafe impl NSURLSessionDelegate for Transport {}

    unsafe impl NSURLSessionTaskDelegate for Transport {
        /// **The one kind of redirect this door will not follow, and the count
        /// that bounds the ones it will.**
        ///
        /// Passing the request back follows it; passing null stops, and the
        /// `30x` becomes the response this task completes with — which is how
        /// a refused redirect turns into `the server answered 301` on both
        /// platforms rather than into two different silences.
        #[unsafe(method(URLSession:task:willPerformHTTPRedirection:newRequest:completionHandler:))]
        fn will_perform_redirection(
            &self,
            _session: &NSURLSession,
            _task: &NSURLSessionTask,
            _response: &NSHTTPURLResponse,
            request: &NSURLRequest,
            handler: &DynBlock<dyn Fn(*mut NSURLRequest)>,
        ) {
            let _callback = crate::admission::enter_callback("http-session");
            let follow = follows(request, &mut self.ivars().locked().redirects);
            // The pointer is the argument's own, unretained, for the length of
            // this call — which is what `completionHandler(request)` is in
            // Objective-C, and what the loading system expects: it retains the
            // request itself if it goes on to use it.
            let next = if follow {
                ptr::from_ref(request).cast_mut()
            } else {
                ptr::null_mut()
            };
            handler.call((next,));
        }

        /// The task is over. Every path through this module ends here, which is
        /// why this is the only place that wakes the caller.
        #[unsafe(method(URLSession:task:didCompleteWithError:))]
        fn did_complete_with_error(
            &self,
            _session: &NSURLSession,
            _task: &NSURLSessionTask,
            error: Option<&NSError>,
        ) {
            let _callback = crate::admission::enter_callback("http-session");
            let exchange = self.ivars();
            if let Some(error) = error {
                exchange.refuse(HttpsRefusal::NoAnswer(format!(
                    "NSURLSession: {}",
                    error.localizedDescription()
                )));
            }
            exchange.finish();
        }
    }

    unsafe impl NSURLSessionDataDelegate for Transport {
        /// The status, and the decision about whether there is any point
        /// reading the body that follows it.
        ///
        /// `Cancel` for anything that is not a `200`, because the Windows arm
        /// returns the moment `WinHttpQueryHeaders` answers and never reads the
        /// body of a refusal either. The number is recorded first, so the
        /// cancellation this causes cannot become the sentence the caller
        /// sees — see [`outcome`].
        #[unsafe(method(URLSession:dataTask:didReceiveResponse:completionHandler:))]
        fn did_receive_response(
            &self,
            _session: &NSURLSession,
            _task: &NSURLSessionDataTask,
            response: &NSURLResponse,
            handler: &DynBlock<dyn Fn(NSURLSessionResponseDisposition)>,
        ) {
            let _callback = crate::admission::enter_callback("http-session");
            let status = response
                .downcast_ref::<NSHTTPURLResponse>()
                .map(NSHTTPURLResponse::statusCode);
            self.ivars().locked().status = status;
            let verdict = if status == Some(200) {
                NSURLSessionResponseDisposition::Allow
            } else {
                NSURLSessionResponseDisposition::Cancel
            };
            handler.call((verdict,));
        }

        /// One chunk, against the cap.
        ///
        /// The cap is checked **before** the bytes are kept, so the buffer
        /// never exceeds it — the Windows arm's `body.len() + want >
        /// request.cap` in this platform's spelling.
        #[unsafe(method(URLSession:dataTask:didReceiveData:))]
        fn did_receive_data(
            &self,
            _session: &NSURLSession,
            task: &NSURLSessionDataTask,
            data: &NSData,
        ) {
            let _callback = crate::admission::enter_callback("http-session");
            let exchange = self.ivars();
            let chunk = data.to_vec();
            let mut progress = exchange.locked();
            if progress.refusal.is_some() {
                return;
            }
            if progress.body.len().saturating_add(chunk.len()) > exchange.cap {
                progress.refusal = Some(HttpsRefusal::Body(format!(
                    "the body is longer than {} bytes",
                    exchange.cap
                )));
                drop(progress);
                task.cancel();
                return;
            }
            progress.body.extend_from_slice(&chunk);
        }
    }
);

// SAFETY: the class has exactly one ivar, an `Arc<Exchange>`, and every
// mutation of what it points at goes through `Exchange`'s own `Mutex`. The
// object itself is only ever retained, released and sent the four messages
// above, all of which `NSURLSession` is entitled to send from the delegate
// queue it made — which is the thread this type exists to be used from.
unsafe impl Send for Transport {}
// SAFETY: as above; `&Transport` gives access to nothing that is not behind
// that `Mutex`.
unsafe impl Sync for Transport {}

impl Transport {
    fn new(exchange: Arc<Exchange>) -> Retained<Self> {
        let this = Self::alloc().set_ivars(exchange);
        // SAFETY: `NSObject`'s designated initializer, called on a fresh
        // allocation whose ivars are set.
        unsafe { msg_send![super(this), init] }
    }
}

/// **The redirect policy, for both delegates**: follow an `https` target, up to
/// [`MAX_REDIRECTS`]; refuse anything else, which hands the `30x` back as the
/// response. `redirects` is the count so far, and is counted here.
fn follows(request: &NSURLRequest, redirects: &mut u32) -> bool {
    let secure = request
        .URL()
        .and_then(|url| url.scheme())
        .is_some_and(|scheme| scheme.to_string().eq_ignore_ascii_case("https"));
    *redirects += 1;
    secure && *redirects <= MAX_REDIRECTS
}

/// **The address, built here and then made to prove it is the one that was
/// asked for.**
///
/// The Windows arm cannot be given a scheme: `host` goes to `WinHttpConnect`,
/// `path` goes to `WinHttpOpenRequest`, and `WINHTTP_FLAG_SECURE` is the whole
/// of the TLS decision. This arm has to *compose* a URL, and composition is
/// where a caller could smuggle one in — a `host` of `http://elsewhere` would
/// otherwise become `https://http://elsewhere…`, which is a string the parser
/// may well read as a host of `http`.
///
/// So the URL is parsed back and asked two questions: **is its scheme `https`**,
/// and **is its host the host that was asked for**. That is one general rule
/// rather than a list of forbidden characters, and it refuses a scheme, a
/// credential, a port and a second authority with the same line.
fn address(host: &str, path: &str) -> Result<Retained<NSURL>, String> {
    if host.contains('\0') || path.contains('\0') {
        return Err("the address contains an embedded NUL".to_owned());
    }
    if !path.starts_with('/') {
        return Err(format!("{path} is not a path on a host"));
    }
    let composed = format!("https://{host}{path}");
    let url = NSURL::URLWithString(&NSString::from_str(&composed))
        .ok_or_else(|| format!("{composed} is not an address this system can read"))?;
    let scheme = url.scheme().map(|scheme| scheme.to_string());
    if scheme.as_deref() != Some("https") {
        return Err(format!("{composed} is not an https address"));
    }
    let parsed = url.host().map(|parsed| parsed.to_string());
    if !parsed
        .as_deref()
        .is_some_and(|parsed| parsed.eq_ignore_ascii_case(host))
    {
        return Err(format!("{composed} does not name the host {host}"));
    }
    Ok(url)
}

/// Fetch one `https://{host}{path}` and return its body's bytes.
///
/// `Ok` only for a `200` whose body arrived whole within [`HttpsGet::cap`].
/// Every other outcome — no network, DNS failure, a proxy that refuses, an
/// expired certificate, a `403`, a `502`, a body that is too long — is an
/// `Err`: its kind ([`HttpsRefusal`]), which the calendar reader's *Test*
/// matches on, and a sentence for a log, which nothing does.
///
/// **Bytes, not text** (0.5.0 T-05-ICS-READER): what the body is, is the
/// caller's question. The update check reads JSON and refuses a body that is
/// not UTF-8 itself; a calendar's body is only UTF-8 once its folded lines are
/// joined, because a publisher may fold a line in the middle of a character
/// (RFC 5545 §3.1).
///
/// # Errors
///
/// [`HttpsRefusal`] whenever the body of a `200` response did not arrive
/// whole: its kind (the server's status, a body not taken, no answer) and a
/// sentence for a log.
pub fn https_get(request: &HttpsGet<'_>) -> Result<Vec<u8>, HttpsRefusal> {
    let url = address(request.host, request.path).map_err(HttpsRefusal::NoAnswer)?;
    fetch(&url, request, &RealClock)
}

/// **The whole of the exchange, once the address is settled** — the session,
/// the delegate, the task, the wait and the answer.
///
/// Split from [`https_get`] at exactly the seam the two halves already were:
/// *where to send it* is [`address`]'s question and is asked of the caller's
/// strings, and *sending it* is this, which is asked of a URL. Nothing is
/// relaxed by the split — `https_get` is still the only door out of this module
/// and it still composes the only address it will build — and what the seam buys
/// is that this half can be put to a server on this machine's own loopback,
/// which is how the delegate's three decisions are proved without the public
/// internet answering for them. See this module's own tests.
///
/// `clock` is what this thread's own wait, `budget + phase_timeout`, is read
/// on: [`https_get`] hands [`RealClock`], and the tests a counted clock (see
/// [`Exchange::wait`]). The session's own two timeouts are Foundation's timers
/// on real time either way.
fn fetch(
    url: &NSURL,
    request: &HttpsGet<'_>,
    clock: &dyn LaunchClock,
) -> Result<Vec<u8>, HttpsRefusal> {
    let exchange = Arc::new(Exchange::new(request.cap));
    let transport = Transport::new(Arc::clone(&exchange));

    let configuration = NSURLSessionConfiguration::ephemeralSessionConfiguration();
    configuration.setTimeoutIntervalForRequest(request.phase_timeout.as_secs_f64());
    configuration.setTimeoutIntervalForResource(request.budget.as_secs_f64());
    // Belt for the ephemeral session's braces: an in-memory cookie jar that
    // dies with the session is already nothing anybody keeps, and this says the
    // request does not fill one in the first place.
    configuration.setHTTPShouldSetCookies(false);
    configuration.setRequestCachePolicy(NSURLRequestCachePolicy::ReloadIgnoringLocalCacheData);
    // One request, one connection. Nothing here reuses anything.
    configuration.setHTTPMaximumConnectionsPerHost(1);

    // SAFETY: the delegate is this file's own class; the queue is `None`, which
    // is documented as "the session creates a serial operation queue", and that
    // is the thread every callback above is written for.
    let session = unsafe {
        NSURLSession::sessionWithConfiguration_delegate_delegateQueue(
            &configuration,
            Some(ProtocolObject::from_ref(&*transport)),
            None,
        )
    };

    let http = NSMutableURLRequest::requestWithURL_cachePolicy_timeoutInterval(
        url,
        NSURLRequestCachePolicy::ReloadIgnoringLocalCacheData,
        request.phase_timeout.as_secs_f64(),
    );
    http.setHTTPMethod(ns_string!("GET"));
    // The one header this request carries, and the only thing it says about the
    // program making it.
    http.setValue_forHTTPHeaderField(
        Some(&NSString::from_str(request.user_agent)),
        ns_string!("User-Agent"),
    );

    let task = session.dataTaskWithRequest(&http);
    task.resume();

    let answer = exchange.wait(request.budget + request.phase_timeout, clock);
    // **Unconditional, on every path.** A session with a delegate retains that
    // delegate until it is invalidated, and a task this thread gave up waiting
    // for is a task that must stop. `invalidateAndCancel` is both.
    session.invalidateAndCancel();

    answer
}

pub use crate::https_refusal::HttpsRefusal;

pub use crate::https_download::{
    DownloadError, DownloadMonitor, DownloadProgress, DownloadStage, Downloaded, HttpsDownload,
};

/// **What the download's delegate is filling in and the caller is waiting
/// for** — [`Exchange`]'s twin for a body that goes to a file.
///
/// The partial file lives here, not on the caller's stack: the delegate writes
/// each chunk into it on the session's queue, as it arrives, so the body is
/// never held in memory. When the caller gives up (a cancel, a deadline) it
/// marks the transfer abandoned and drops the partial under the lock, which
/// removes the temporary file; a callback that arrives afterwards finds no
/// partial and writes nothing.
struct Download {
    destination: Destination,
    transfer: Mutex<Transfer>,
    /// Raised by every callback.
    stirred: Condvar,
}

/// The part of a download two threads touch.
#[derive(Default)]
struct Transfer {
    /// The HTTP status, once there is a response.
    status: Option<NSInteger>,
    /// What the response announced, if it announced a length. A negative
    /// `expectedContentLength` is Foundation's "unknown" and becomes `None`
    /// here, never a number.
    announced: Option<u64>,
    /// The body on its way to the file, between an admitted response and the
    /// end of the task.
    partial: Option<Partial>,
    /// The first thing that went wrong.
    refusal: Option<DownloadError>,
    /// How many redirects have been followed.
    redirects: u32,
    /// Whether a callback ran since the caller last looked — the idle clock's
    /// input.
    heard: bool,
    /// Whether `didCompleteWithError:` has run.
    done: bool,
    /// Whether the caller has stopped waiting.
    abandoned: bool,
}

impl Download {
    fn locked(&self) -> MutexGuard<'_, Transfer> {
        self.transfer
            .lock()
            .expect("the download's transfer is not held across a panic")
    }

    /// Record the first thing that went wrong, and drop the partial with it —
    /// which removes the temporary file.
    fn refuse(transfer: &mut Transfer, why: DownloadError) {
        if transfer.refusal.is_none() {
            transfer.refusal = Some(why);
        }
        transfer.partial = None;
    }

    /// The stage the transfer is in, for a failure the caller observes.
    fn stage(transfer: &Transfer) -> DownloadStage {
        match (transfer.status, &transfer.partial) {
            (None, _) => DownloadStage::Connect,
            (Some(_), None) => DownloadStage::Headers,
            (Some(_), Some(_)) => DownloadStage::Body,
        }
    }

    /// **Block this thread until the task is over, a deadline passes or the
    /// caller cancels** — in slices of at most `DOWNLOAD_CANCEL_LATENCY`.
    fn wait(
        &self,
        deadlines: &mut Deadlines,
        task: &NSURLSessionDataTask,
    ) -> Result<(Partial, Option<u64>), DownloadError> {
        let mut transfer = self.locked();
        while !transfer.done {
            if std::mem::take(&mut transfer.heard) {
                deadlines.heard();
            }
            if let Err(why) = deadlines.check(Self::stage(&transfer), self.destination.monitor()) {
                transfer.abandoned = true;
                transfer.partial = None;
                drop(transfer);
                task.cancel();
                return Err(why);
            }
            let (next, _) = self
                .stirred
                .wait_timeout(transfer, deadlines.slice())
                .expect("the download's transfer is not held across a panic");
            transfer = next;
        }
        match (transfer.status, transfer.refusal.take()) {
            (Some(status), _) if status != 200 => Err(DownloadError::at(
                DownloadStage::Status,
                format!("the server answered {status}"),
            )),
            (_, Some(why)) => Err(why),
            (Some(_), None) => match transfer.partial.take() {
                Some(partial) => Ok((partial, transfer.announced)),
                None => Err(DownloadError::at(
                    DownloadStage::Body,
                    "the body ended before a file was made".to_owned(),
                )),
            },
            (None, None) => Err(DownloadError::at(
                DownloadStage::Connect,
                "the request ended without an answer".to_owned(),
            )),
        }
    }
}

define_class!(
    // SAFETY:
    // - `NSObject` has no subclassing requirements.
    // - This class does not implement `Drop`; its one ivar does, and the
    //   macro's generated `dealloc` runs it.
    #[unsafe(super(NSObject))]
    #[name = "FolioUpdateDownloadTransport"]
    #[ivars = Arc<Download>]
    struct DownloadTransport;

    unsafe impl NSObjectProtocol for DownloadTransport {}

    unsafe impl NSURLSessionDelegate for DownloadTransport {}

    unsafe impl NSURLSessionTaskDelegate for DownloadTransport {
        /// The check's redirect policy, word for word: `https` only, ten hops.
        #[unsafe(method(URLSession:task:willPerformHTTPRedirection:newRequest:completionHandler:))]
        fn will_perform_redirection(
            &self,
            _session: &NSURLSession,
            _task: &NSURLSessionTask,
            _response: &NSHTTPURLResponse,
            request: &NSURLRequest,
            handler: &DynBlock<dyn Fn(*mut NSURLRequest)>,
        ) {
            let _callback = crate::admission::enter_callback("http-download-session");
            let follow = {
                let mut transfer = self.ivars().locked();
                transfer.heard = true;
                follows(request, &mut transfer.redirects)
            };
            let next = if follow {
                ptr::from_ref(request).cast_mut()
            } else {
                ptr::null_mut()
            };
            handler.call((next,));
        }

        /// The task is over. The one place that marks it done.
        #[unsafe(method(URLSession:task:didCompleteWithError:))]
        fn did_complete_with_error(
            &self,
            _session: &NSURLSession,
            _task: &NSURLSessionTask,
            error: Option<&NSError>,
        ) {
            let _callback = crate::admission::enter_callback("http-download-session");
            let download = self.ivars();
            let mut transfer = download.locked();
            if let Some(error) = error {
                let stage = Download::stage(&transfer);
                Download::refuse(
                    &mut transfer,
                    DownloadError::at(
                        stage,
                        format!("NSURLSession: {}", error.localizedDescription()),
                    ),
                );
            }
            transfer.done = true;
            transfer.heard = true;
            drop(transfer);
            download.stirred.notify_all();
        }
    }

    unsafe impl NSURLSessionDataDelegate for DownloadTransport {
        /// The status, the announced length against the ceiling, and — only
        /// for an admitted `200` — the temporary file.
        #[unsafe(method(URLSession:dataTask:didReceiveResponse:completionHandler:))]
        fn did_receive_response(
            &self,
            _session: &NSURLSession,
            _task: &NSURLSessionDataTask,
            response: &NSURLResponse,
            handler: &DynBlock<dyn Fn(NSURLSessionResponseDisposition)>,
        ) {
            let _callback = crate::admission::enter_callback("http-download-session");
            let download = self.ivars();
            let mut transfer = download.locked();
            transfer.heard = true;
            let status = response
                .downcast_ref::<NSHTTPURLResponse>()
                .map(NSHTTPURLResponse::statusCode);
            transfer.status = status;
            let announced = u64::try_from(response.expectedContentLength()).ok();
            transfer.announced = announced;
            let admitted = !transfer.abandoned
                && status == Some(200)
                && match admit_length(announced, download.destination.ceiling())
                    .and_then(|()| Partial::create(&download.destination, announced))
                {
                    Ok(partial) => {
                        transfer.partial = Some(partial);
                        true
                    }
                    Err(why) => {
                        Download::refuse(&mut transfer, why);
                        false
                    }
                };
            drop(transfer);
            download.stirred.notify_all();
            handler.call((if admitted {
                NSURLSessionResponseDisposition::Allow
            } else {
                NSURLSessionResponseDisposition::Cancel
            },));
        }

        /// One chunk, counted against the ceiling before it is written.
        #[unsafe(method(URLSession:dataTask:didReceiveData:))]
        fn did_receive_data(
            &self,
            _session: &NSURLSession,
            task: &NSURLSessionDataTask,
            data: &NSData,
        ) {
            let _callback = crate::admission::enter_callback("http-download-session");
            let download = self.ivars();
            let mut transfer = download.locked();
            transfer.heard = true;
            let Some(partial) = transfer.partial.as_mut() else {
                return;
            };
            let refused = partial.accept(&data.to_vec()).err();
            if let Some(why) = refused {
                Download::refuse(&mut transfer, why);
                drop(transfer);
                task.cancel();
            }
            download.stirred.notify_all();
        }
    }
);

// SAFETY: the class has exactly one ivar, an `Arc<Download>`, and every
// mutation of what it points at goes through `Download`'s own `Mutex`.
unsafe impl Send for DownloadTransport {}
// SAFETY: as above.
unsafe impl Sync for DownloadTransport {}

impl DownloadTransport {
    fn new(download: Arc<Download>) -> Retained<Self> {
        let this = Self::alloc().set_ivars(download);
        // SAFETY: `NSObject`'s designated initializer, called on a fresh
        // allocation whose ivars are set.
        unsafe { msg_send![super(this), init] }
    }
}

/// **Stream `https://{host}{path}` to `directory/file_name`, bounded** (U-7).
///
/// The Windows arm's contract, on `NSURLSession`: `Ok` only for a `200` whose
/// body arrived whole, within the ceiling, flushed and renamed; every other
/// outcome an `Err` naming its stage, with nothing left in the directory. No
/// retries and no resumption: see [`crate::https_download`].
///
/// Blocks for as long as the transfer keeps moving (`HttpsDownload::longest` at
/// most): a worker's call, never the window thread's.
///
/// **Where a stage begins, on this stack.** `NSURLSession` reports nothing
/// between starting the task and handing over the response, and it hands the
/// response over only once the first bytes of the body have arrived. So a
/// wait before the response is named `connect` here, and the ceiling's
/// refusal of an announced length comes after up to a few hundred bytes have
/// been read into Foundation's buffer — never into the file.
///
/// # Errors
///
/// A [`DownloadError`] whenever the file is not whole under its name.
pub fn https_download(request: &HttpsDownload<'_>) -> Result<Downloaded, DownloadError> {
    let url = address(request.host, request.path)
        .map_err(|why| DownloadError::at(DownloadStage::Connect, why))?;
    download_from(&url, request)
}

/// **The whole download, once the address is settled** — split from
/// [`https_download`] at [`fetch`]'s seam, for [`fetch`]'s reason.
///
/// The session's own two timeouts are set **past** this module's deadlines,
/// as backstops: the wait below checks the silence and the floor every
/// `DOWNLOAD_CANCEL_LATENCY`, and it is its sentence a caller reads, not
/// Foundation's `The request timed out.`
fn download_from(url: &NSURL, request: &HttpsDownload<'_>) -> Result<Downloaded, DownloadError> {
    let download = Arc::new(Download {
        destination: Destination::of(request),
        transfer: Mutex::new(Transfer::default()),
        stirred: Condvar::new(),
    });
    let transport = DownloadTransport::new(Arc::clone(&download));
    let mut deadlines = Deadlines::start(request.idle_timeout, request.floor);

    let configuration = NSURLSessionConfiguration::ephemeralSessionConfiguration();
    configuration.setTimeoutIntervalForRequest(
        (request.idle_timeout + Duration::from_secs(1)).as_secs_f64(),
    );
    configuration
        .setTimeoutIntervalForResource((request.longest() + request.idle_timeout).as_secs_f64());
    configuration.setHTTPShouldSetCookies(false);
    configuration.setRequestCachePolicy(NSURLRequestCachePolicy::ReloadIgnoringLocalCacheData);
    configuration.setHTTPMaximumConnectionsPerHost(1);

    // SAFETY: as in `fetch`: the delegate is this file's own class and the
    // queue is the session's own serial one.
    let session = unsafe {
        NSURLSession::sessionWithConfiguration_delegate_delegateQueue(
            &configuration,
            Some(ProtocolObject::from_ref(&*transport)),
            None,
        )
    };
    let http = NSMutableURLRequest::requestWithURL_cachePolicy_timeoutInterval(
        url,
        NSURLRequestCachePolicy::ReloadIgnoringLocalCacheData,
        (request.idle_timeout + Duration::from_secs(1)).as_secs_f64(),
    );
    http.setHTTPMethod(ns_string!("GET"));
    http.setValue_forHTTPHeaderField(
        Some(&NSString::from_str(request.user_agent)),
        ns_string!("User-Agent"),
    );

    let task = session.dataTaskWithRequest(&http);
    task.resume();
    let answer = download.wait(&mut deadlines, &task);
    // Unconditional, on every path, for `fetch`'s reason.
    session.invalidateAndCancel();
    let (partial, announced) = answer?;
    partial.finish(announced)
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use objc2_foundation::{NSString, NSURL};

    use super::{HttpsGet, address, fetch, https_get};
    use crate::https_download::loopback::{Entry, Served, Step, serve};
    use crate::launch_clock::{CountedClock, Turn};

    /// The product's own numbers, so that what these cases exercise is what
    /// `bt_app::update` exercises.
    const PHASE: Duration = Duration::from_secs(5);
    const BUDGET: Duration = Duration::from_secs(15);
    const CAP: usize = 1_024 * 1_024;

    fn ask(host: &str, path: &str) -> Result<String, String> {
        https_get(&HttpsGet {
            host,
            path,
            user_agent: "Folio",
            phase_timeout: PHASE,
            budget: BUDGET,
            cap: CAP,
        })
        .map_err(|refusal| refusal.to_string())
        .and_then(|body| String::from_utf8(body).map_err(|_| "the body is not text".to_owned()))
    }

    /// **One canned HTTP/1.1 response, from a server on this machine** — bound
    /// on a loopback port of the kernel's choosing, answering every request
    /// that arrives with it until the test is done (0.4.9 plan row 127: it
    /// answered the first and closed, so a client that connected again met a
    /// closed port).
    ///
    /// **The three cases below used to ask `api.github.com`, and that is why CI
    /// was red for two days**: a shared runner is one of a great many machines
    /// behind one address, and GitHub's unauthenticated rate limit is per
    /// address — so the three came back `403` there and `200` on a developer's
    /// Mac. A test that passes or fails according to how busy somebody else's
    /// service is has stopped being a statement about this code.
    ///
    /// The head is read before the answer is written (the download tests'
    /// [`serve`] does), because a server that answers and closes while the
    /// client is still writing hands some stacks a reset in place of a
    /// response. The client of a body longer than its cap cancels
    /// mid-transfer, so the far end going away is one of the outcomes rather
    /// than a failure of the server.
    fn answering(response: Vec<u8>) -> Served {
        serve(move |_| vec![Step::Send(response.clone())])
    }

    /// The least HTTP/1.1 the client needs: a status line, a length, and a
    /// connection that closes so the end of the body is not a guess.
    fn response(status: u16, reason: &str, body: &str) -> Vec<u8> {
        let mut out = format!(
            "HTTP/1.1 {status} {reason}\r\n\
             Content-Type: application/json\r\n\
             Content-Length: {}\r\n\
             Connection: close\r\n\r\n",
            body.len()
        )
        .into_bytes();
        out.extend_from_slice(body.as_bytes());
        out
    }

    /// **The product's own transport, put to that server.**
    ///
    /// [`super::fetch`] and not [`https_get`], because the door composes
    /// `https://{host}{path}` and refuses anything else — a port is not part of
    /// a host and a scheme cannot be smuggled through one, which is what
    /// `a_port_in_the_host_is_refused_before_the_network` and
    /// `a_plain_http_address_is_refused_without_a_round_trip` below pin, and
    /// what makes a loopback port unreachable *through* the door. So the two
    /// halves are asked separately: those two cases are about the address, and
    /// the loopback cases that call this are about everything the session and
    /// its delegate do once there is one.
    ///
    /// **App Transport Security does not stand in the way, and the reason is
    /// worth writing down rather than discovering twice.** ATS reads
    /// `NSAppTransportSecurity` out of the *main bundle's* `Info.plist`, and a
    /// `cargo test` binary has no bundle at all — so no exception could be
    /// declared from here even if one were wanted. It is not wanted: ATS's rules
    /// are about connections to a **domain name**, and it does not apply to a
    /// host that is an IP literal (which is the gap `NSAllowsLocalNetworking`
    /// exists to cover for names like `localhost` and `*.local`). The address
    /// below is `127.0.0.1`, so a plaintext request to it is not a request ATS
    /// has anything to say about. If that ever stops being true, every loopback
    /// case fails together with `NSURLSession: … App Transport Security policy
    /// requires the use of a secure connection`, which names itself.
    ///
    /// The wait is read on `clock` (0.4.9 plan row 150): a counted clock, so
    /// whether the answer came inside the budget is the clock's count and not
    /// a race with 20 s of real time.
    fn ask_this_machine(
        port: u16,
        path: &str,
        cap: usize,
        clock: &CountedClock,
    ) -> Result<String, String> {
        let composed = format!("http://127.0.0.1:{port}{path}");
        let url = NSURL::URLWithString(&NSString::from_str(&composed))
            .expect("a loopback address this system can read");
        fetch(
            &url,
            &HttpsGet {
                host: "127.0.0.1",
                path,
                user_agent: "Folio",
                phase_timeout: PHASE,
                budget: BUDGET,
                cap,
            },
            clock,
        )
        .map_err(|refusal| refusal.to_string())
        .and_then(|body| String::from_utf8(body).map_err(|_| "the body is not text".to_owned()))
    }

    /// **The answer ended every wait, and the budget ended none** — the
    /// counted clock was asked `asks` times for the product's own
    /// `budget + phase_timeout`, and none of those waits ran out.
    ///
    /// Under [`Turn::Await`] each of those waits is awaited within the suite's
    /// patience (`door_skipped::PATIENCE`, 10 s), not the product's 20 s, so a
    /// case is called "the budget ran out" after 10 s of real time where it
    /// used to be 20 s. That cannot bite: Foundation's own timers
    /// (`phase_timeout`, 5 s idle, and `budget`, 15 s whole) end a stalled
    /// request first, with its own sentence, and this wait only ever sees the
    /// delegate's completion after them.
    fn the_answer_ended_the_wait(clock: &CountedClock, asks: usize) {
        assert_eq!(
            clock.asked(),
            vec![BUDGET + PHASE; asks],
            "the wait is read on the clock it was handed, for the whole budget"
        );
        assert_eq!(
            clock.moved(),
            Duration::ZERO,
            "the answer ended the wait, not the budget"
        );
    }

    /// **A releases list, fetched and handed back whole** — the `Ok` path, and
    /// the only case here that runs the delegate all the way to a body.
    ///
    /// The response is the shape `bt_app::update::GitHubReleases` parses: a JSON
    /// array, served with a length and a close. What it proves is that a `200`
    /// is allowed to proceed, that every chunk the delegate is handed reaches
    /// the caller in order, and that the bytes become a `String` — which is the
    /// whole of what this transport owes the update check.
    ///
    /// MUTATION: cancel on a `200` in `didReceiveResponse:`, or drop a chunk in
    /// `didReceiveData:`, and this stops being a JSON array.
    #[test]
    fn the_releases_list_comes_back_as_json() {
        const RELEASES: &str = r#"[{"tag_name":"v0.3.0","name":"Folio 0.3.0","draft":false}]"#;
        let server = answering(response(200, "OK", RELEASES));
        let port = server.port();
        let clock = CountedClock::answering();
        let body = ask_this_machine(
            port,
            "/repos/lulu-loopp/folio-terminal/releases",
            CAP,
            &clock,
        )
        .expect("the releases list");
        the_answer_ended_the_wait(&clock, 1);
        assert_eq!(body, RELEASES, "the body arrived whole and in order");
        assert!(
            body.trim_start().starts_with('['),
            "the release list is a JSON array: {}",
            &body[..body.len().min(120)]
        );
        assert!(body.len() < CAP, "and it fits inside the cap");
    }

    /// **A port is not part of a host**, and the refusal comes before a socket.
    ///
    /// `127.0.0.1:1` is the shape somebody reaches for when they want to point
    /// this door at a closed port, and [`super::address`] answers it without
    /// asking the network anything — which is the same answer it gives a
    /// smuggled scheme, and for the same reason.
    #[test]
    fn a_port_in_the_host_is_refused_before_the_network() {
        let started = Instant::now();
        let refusal = ask("127.0.0.1:1", "/").expect_err("a port is not part of a host");
        assert!(
            refusal.contains("does not name the host"),
            "a port in the host is not a host: {refusal}"
        );
        assert!(started.elapsed() < Duration::from_secs(1), "{refusal}");
    }

    /// **The `Err` path a machine with no answer takes**, against a host that is
    /// certainly there and a port that is certainly closed.
    ///
    /// Nothing listens on `127.0.0.1:443` on a stock macOS, so this is a
    /// connection refusal rather than a timeout — the failure an offline machine
    /// actually has, and the one the settings row's *could not check* state is
    /// for. The assertion on the clock is the important half: a door that
    /// answered only after the whole budget would carry the same `Err` and be a
    /// very different feature.
    ///
    /// The clock is a counted one (0.4.9 plan row 150), so "inside the
    /// deadline" is the count's: the refusal ended the one wait for the
    /// product's `budget + phase_timeout`, and the budget moved the clock by
    /// nothing. That is why this asks [`super::fetch`] with the address the
    /// door itself composes, rather than the door, which reads the real clock:
    /// `https://127.0.0.1/`, port 443.
    #[test]
    fn a_closed_port_is_refused_inside_the_deadline() {
        let clock = CountedClock::answering();
        let url = address("127.0.0.1", "/").expect("a host and a path");
        let refusal = fetch(
            &url,
            &HttpsGet {
                host: "127.0.0.1",
                path: "/",
                user_agent: "Folio",
                phase_timeout: PHASE,
                budget: BUDGET,
                cap: CAP,
            },
            &clock,
        )
        .expect_err("nothing is listening on 443 here")
        .to_string();
        assert!(
            refusal.starts_with("NSURLSession: "),
            "the transport is what refused: {refusal}"
        );
        the_answer_ended_the_wait(&clock, 1);
    }

    /// **`http://` never leaves this function**, and it is refused without a
    /// round trip.
    ///
    /// [`HttpsGet`] has no scheme to set, so the way a plain `http://` address
    /// could reach the wire is through the one string this arm composes: a
    /// `host` carrying a scheme of its own. The parse-back in
    /// [`super::address`] is what stops it, and it stops it before a socket
    /// exists — which is the point, because a request refused *after* it has
    /// been sent has already put the agent and the path on a plaintext channel.
    ///
    /// MUTATION: delete either check in `address` and one of these comes back
    /// `Ok` or waits on a real server.
    #[test]
    fn a_plain_http_address_is_refused_without_a_round_trip() {
        let started = Instant::now();
        for host in [
            "http://example.com",
            "example.com:80",
            "user@example.com",
            "example.com/../elsewhere.test",
            "",
        ] {
            let refusal = ask(host, "/anything").expect_err(host);
            assert!(
                refusal.contains("is not an https address")
                    || refusal.contains("does not name the host")
                    || refusal.contains("is not an address this system can read"),
                "{host}: {refusal}"
            );
        }
        // A path that is not one is the same refusal from the other side.
        assert!(
            ask("example.com", "http://elsewhere.test/")
                .expect_err("a path starts with a slash")
                .contains("is not a path on a host")
        );
        assert!(
            started.elapsed() < Duration::from_secs(1),
            "none of those touched the network: {:?}",
            started.elapsed()
        );
    }

    /// **The cap is a refusal and not a truncation**, against a body served
    /// with a cap small enough that the first chunk passes it.
    ///
    /// The `200` is the point: the server allows the transfer, the delegate
    /// starts it, and the decision is taken **while it is still running** —
    /// which is why the cap is checked in `didReceiveData:` and not after the
    /// body has arrived. The sentence is the Windows arm's word for word.
    ///
    /// MUTATION: turn the cap check in `didReceiveData:` into a truncation and
    /// this comes back `Ok` with a short body.
    #[test]
    fn a_body_longer_than_the_cap_is_an_error() {
        let long = format!("[{}]", "\"v0.3.0\",".repeat(40));
        assert!(long.len() > 64, "the body has to be longer than the cap");
        let server = answering(response(200, "OK", &long));
        let port = server.port();
        let clock = CountedClock::answering();
        let refusal = ask_this_machine(
            port,
            "/repos/lulu-loopp/folio-terminal/releases",
            64,
            &clock,
        )
        .expect_err("64 bytes is not a release list");
        assert_eq!(refusal, "the body is longer than 64 bytes");
        the_answer_ended_the_wait(&clock, 1);
    }

    /// **A status that is not `200` is carried as the number**, in the sentence
    /// the Windows arm uses.
    ///
    /// `404` is what a repository that is not there answers with, and the two
    /// things worth having proved are both about what happens *after* the
    /// number: the delegate cancels rather than reading a body it has no use
    /// for, and the cancellation that causes does not become the sentence the
    /// caller sees — the server's number outranks it (see [`super::outcome`]).
    ///
    /// MUTATION: let `outcome` prefer the refusal and this comes back
    /// `NSURLSession: cancelled`.
    #[test]
    fn a_status_that_is_not_200_comes_back_as_the_number() {
        let server = answering(response(404, "Not Found", r#"{"message":"Not Found"}"#));
        let port = server.port();
        let clock = CountedClock::answering();
        let refusal = ask_this_machine(
            port,
            "/repos/lulu-loopp/folio-terminal-not-a-repo/releases",
            CAP,
            &clock,
        )
        .expect_err("there is no such repository");
        assert_eq!(refusal, "the server answered 404");
        the_answer_ended_the_wait(&clock, 1);
    }

    /// RED (row 127) — **one canned response is given to every ask**, one
    /// after another, until the test is done, and each ask is recorded.
    ///
    /// MUTATION: end the server's loop after its first connection (the
    /// answer-once server this replaces) and the second ask fails to connect.
    #[test]
    fn a_canned_response_answers_every_ask() {
        const RELEASES: &str = r#"[{"tag_name":"v0.3.0"}]"#;
        let server = answering(response(200, "OK", RELEASES));
        let clock = CountedClock::answering();
        for _ in 0..2 {
            let body = ask_this_machine(
                server.port(),
                "/repos/lulu-loopp/folio-terminal/releases",
                CAP,
                &clock,
            )
            .expect("every ask is answered");
            assert_eq!(body, RELEASES);
        }
        the_answer_ended_the_wait(&clock, 2);
        let paths = server.stop();
        assert_eq!(
            paths,
            vec![Entry::Served(Some("/repos/lulu-loopp/folio-terminal/releases".to_owned())); 2]
        );
    }

    /// RED (row 150) — **an answer that comes after the budget is the
    /// budget's refusal**, in this side's own sentence.
    ///
    /// The server answers a whole `200` at once; the clock spends the whole
    /// `budget + phase_timeout` of its one wait before anything is looked at,
    /// so on the count every answer the delegate writes down is late. The
    /// verdict cannot race the server: a spent wait never makes the
    /// transport's own wait, so whether the real answer has already arrived
    /// changes nothing. The session is cancelled on the way out, and whatever
    /// the delegate still says lands on the exchange its own reference keeps.
    ///
    /// MUTATION: let the wait read the real clock in place of the one it was
    /// handed, or answer with what the delegate wrote when the clock said the
    /// budget ran out, and this comes back `Ok` or with another sentence;
    /// wait for `budget` alone and the bound asked for is 15 s, not 20 s.
    /// Reading `done` before asking the clock is red only when the answer
    /// happens to arrive first, which is why the wait's doc says the clock is
    /// the sole judge.
    #[test]
    fn a_late_answer_is_the_budget_refusal() {
        const RELEASES: &str = r#"[{"tag_name":"v0.3.0"}]"#;
        let server = answering(response(200, "OK", RELEASES));
        let clock = CountedClock::new(|_, _| Turn::Spend);
        let refusal = ask_this_machine(
            server.port(),
            "/repos/lulu-loopp/folio-terminal/releases",
            CAP,
            &clock,
        )
        .expect_err("an answer after the budget is not an answer");
        assert_eq!(refusal, "the body did not arrive inside its budget");
        assert_eq!(
            clock.asked(),
            vec![BUDGET + PHASE],
            "one wait, for the product's whole budget"
        );
        assert_eq!(
            clock.moved(),
            BUDGET + PHASE,
            "the budget, not the answer, ended the wait"
        );
    }

    /// **The download's cases, on `NSURLSession`** — the Windows arm's list,
    /// against the same loopback server, through [`super::download_from`] for
    /// the reason `ask_this_machine` uses `fetch`.
    mod downloads {
        use std::{
            path::{Path, PathBuf},
            sync::Arc,
            time::{Duration, Instant},
        };

        use objc2_foundation::{NSString, NSURL};

        use super::super::{
            DownloadError, DownloadMonitor, DownloadStage, Downloaded, HttpsDownload, download_from,
        };
        use crate::https_download::{
            DOWNLOAD_FLOOR_BYTES, DOWNLOAD_IDLE_TIMEOUT,
            loopback::{Entry, Step, begun, body, head, ok, serve},
        };

        /// The idle bound every download here that must get an answer is handed:
        /// the suite's patience, not a 5 s race with the loopback server's thread
        /// (plan row 163). It is both the session's request and resource timeouts
        /// and the silence deadline. Running out of it is still a real bound, the
        /// suite's convention: the test's red, by name, not a 5 s race. The tests
        /// that are about a deadline hand their own (`stretch`,
        /// `DOWNLOAD_IDLE_TIMEOUT`).
        const IDLE: Duration = crate::door_skipped::PATIENCE;

        fn scratch(name: &str) -> PathBuf {
            let directory = std::env::temp_dir()
                .join("bt-platform-http-download")
                .join(bt_testpath::unique_name(name));
            let _ = std::fs::remove_dir_all(&directory);
            std::fs::create_dir_all(&directory).expect("a scratch directory");
            directory
        }

        fn entries(directory: &Path) -> Vec<String> {
            let mut names: Vec<String> = std::fs::read_dir(directory)
                .expect("the scratch directory")
                .map(|entry| {
                    entry
                        .expect("an entry")
                        .file_name()
                        .to_string_lossy()
                        .into_owned()
                })
                .collect();
            names.sort();
            names
        }

        fn fetch(
            port: u16,
            directory: &Path,
            ceiling: u64,
            deadlines: (Duration, u64),
            monitor: &Arc<DownloadMonitor>,
        ) -> Result<Downloaded, DownloadError> {
            let composed = format!("http://127.0.0.1:{port}/folio-0.4.6-aarch64.dmg");
            let url = NSURL::URLWithString(&NSString::from_str(&composed))
                .expect("a loopback address this system can read");
            download_from(
                &url,
                &HttpsDownload {
                    host: "127.0.0.1",
                    path: "/folio-0.4.6-aarch64.dmg",
                    user_agent: "Folio",
                    directory,
                    file_name: "folio.dmg",
                    ceiling,
                    idle_timeout: deadlines.0,
                    floor: deadlines.1,
                    monitor,
                },
            )
        }

        fn quiet() -> Arc<DownloadMonitor> {
            Arc::new(DownloadMonitor::new(|| {}))
        }

        /// RED (U-7) — **a body with its length lands under its name byte for
        /// byte, and nothing else is left.**
        ///
        /// MUTATION: skip `partial.accept` in `didReceiveData:` and the
        /// length check refuses the body.
        #[test]
        fn a_whole_body_lands_under_its_name_byte_for_byte() {
            let directory = scratch("whole");
            let bytes = body(300_000);
            let served = bytes.clone();
            let server = serve(move |_| vec![Step::Send(ok(&served, Some(served.len())))]);
            let port = server.port();
            let monitor = quiet();
            let done = fetch(
                port,
                &directory,
                1 << 20,
                (IDLE, DOWNLOAD_FLOOR_BYTES),
                &monitor,
            )
            .expect("the body");
            assert_eq!(done.bytes, 300_000);
            assert_eq!(std::fs::read(&done.path).expect("the file"), bytes);
            assert_eq!(entries(&directory), vec!["folio.dmg".to_owned()]);
            let seen = monitor.take();
            assert_eq!(seen.received, 300_000);
            assert_eq!(seen.expected, Some(300_000));
        }

        /// RED (U-7) — **a body exactly at the ceiling is accepted.**
        ///
        /// MUTATION: make the ceiling test `>=` in `Partial::accept`.
        #[test]
        fn a_body_exactly_at_the_ceiling_is_accepted() {
            let directory = scratch("at-ceiling");
            let bytes = body(70_000);
            let served = bytes.clone();
            let server = serve(move |_| vec![Step::Send(ok(&served, Some(served.len())))]);
            let port = server.port();
            let done = fetch(
                port,
                &directory,
                70_000,
                (IDLE, DOWNLOAD_FLOOR_BYTES),
                &quiet(),
            )
            .expect("at the ceiling");
            assert_eq!(std::fs::read(&done.path).expect("the file"), bytes);
        }

        /// RED (U-7) — **a stream with no length is bounded: one byte over is
        /// refused mid-stream, and neither name is left.**
        ///
        /// §F Transport: `unknown_length_stream_is_bounded`. Foundation
        /// reports the absent length as `-1`; it must reach the card as
        /// `None`, never as a number.
        ///
        /// MUTATION: cast `expectedContentLength` with `as u64`, and
        /// `expected` is 18446744073709551615.
        #[test]
        fn unknown_length_stream_is_bounded() {
            let directory = scratch("over-unknown");
            let served = body(70_001);
            let server = serve(move |_| vec![Step::Send(ok(&served, None))]);
            let port = server.port();
            let monitor = quiet();
            let error = fetch(
                port,
                &directory,
                70_000,
                (IDLE, DOWNLOAD_FLOOR_BYTES),
                &monitor,
            )
            .expect_err("one byte over");
            assert_eq!(error.stage, DownloadStage::Body, "{error}");
            assert_eq!(error.reason, "the body passed the ceiling of 70000 bytes");
            assert!(entries(&directory).is_empty(), "{:?}", entries(&directory));
            assert_eq!(monitor.peek().expected, None, "no length was announced");
        }

        /// RED (U-7) — **a `Content-Length` over the ceiling is refused at the
        /// headers, before any body or file.**
        ///
        /// MUTATION: drop `admit_length` from `didReceiveResponse:`, and this
        /// waits for the idle timeout instead. The
        /// server's pause is twice the idle bound, so it is the idle deadline
        /// that ends the wait, never the server's close.
        #[test]
        fn an_announced_length_over_the_ceiling_is_refused_before_the_body() {
            let directory = scratch("announced-over");
            let server = serve(|_| {
                vec![
                    Step::Send(begun(&["Content-Length: 1073741824".to_owned()])),
                    Step::Pause(IDLE * 2),
                ]
            });
            let port = server.port();
            let started = Instant::now();
            let error = fetch(
                port,
                &directory,
                70_000,
                (IDLE, DOWNLOAD_FLOOR_BYTES),
                &quiet(),
            )
            .expect_err("too long");
            assert_eq!(error.stage, DownloadStage::Headers, "{error}");
            assert_eq!(
                error.reason,
                "the server announced 1073741824 bytes, more than the ceiling of 70000"
            );
            assert!(
                started.elapsed() < Duration::from_secs(3),
                "{:?}",
                started.elapsed()
            );
            assert!(entries(&directory).is_empty());
        }

        /// RED (U-7) — **a body cut short of its announced length is refused,
        /// and no file stands under the final name.**
        ///
        /// MUTATION: pass `None` to `Partial::finish` and ignore the task's
        /// error, and a 40,000-byte `folio.dmg` appears.
        #[test]
        fn a_truncated_body_never_takes_the_name() {
            let directory = scratch("truncated");
            let server = serve(|_| {
                let mut bytes = head(200, "OK", &["Content-Length: 100000".to_owned()]);
                bytes.extend_from_slice(&body(40_000));
                vec![Step::Send(bytes)]
            });
            let port = server.port();
            let error = fetch(
                port,
                &directory,
                1 << 20,
                (IDLE, DOWNLOAD_FLOOR_BYTES),
                &quiet(),
            )
            .expect_err("cut short");
            assert_eq!(error.stage, DownloadStage::Body, "{error}");
            assert!(entries(&directory).is_empty(), "{:?}", entries(&directory));
        }

        /// RED (U-7) — **a status that is not `200` is the status stage and
        /// makes no file.**
        ///
        /// MUTATION: let the `refusal` outrank the status in
        /// `Download::wait`, and this answers `NSURLSession: cancelled`.
        #[test]
        fn a_status_that_is_not_200_makes_no_file() {
            let directory = scratch("status");
            let server = serve(|_| {
                let page = b"<h1>Not Found</h1>";
                let mut bytes = head(
                    404,
                    "Not Found",
                    &[format!("Content-Length: {}", page.len())],
                );
                bytes.extend_from_slice(page);
                vec![Step::Send(bytes)]
            });
            let port = server.port();
            let error = fetch(
                port,
                &directory,
                1 << 20,
                (IDLE, DOWNLOAD_FLOOR_BYTES),
                &quiet(),
            )
            .expect_err("404");
            assert_eq!(error.stage, DownloadStage::Status);
            assert_eq!(error.reason, "the server answered 404");
            assert!(entries(&directory).is_empty());
        }

        /// RED (U-7) — **a redirect to a plain `http` address is refused, and
        /// the `302` is the answer.**
        ///
        /// §F Transport: the refusing half of
        /// `https_redirects_work_and_http_redirects_refuse`. This arm's policy
        /// is `follows`: an `https` target only. A loopback server can only
        /// redirect to `http`, which is exactly the case to refuse; the
        /// following half needs TLS on this machine and is `follows`'s scheme
        /// test, shared with the check.
        ///
        /// MUTATION: return `true` from `follows` whatever the scheme, and the
        /// file is saved from `http`.
        #[test]
        fn a_redirect_to_plain_http_is_refused_with_its_status() {
            let directory = scratch("redirect");
            let served = body(5_000);
            let server = serve(move |path| {
                if path == "/folio-0.4.6-aarch64.dmg" {
                    vec![Step::Send(head(
                        302,
                        "Found",
                        &[
                            "Location: /objects/asset".to_owned(),
                            "Content-Length: 0".to_owned(),
                        ],
                    ))]
                } else {
                    vec![Step::Send(ok(&served, Some(served.len())))]
                }
            });
            let port = server.port();
            let error = fetch(
                port,
                &directory,
                1 << 20,
                (IDLE, DOWNLOAD_FLOOR_BYTES),
                &quiet(),
            )
            .expect_err("refused");
            assert_eq!(error.stage, DownloadStage::Status, "{error}");
            assert_eq!(error.reason, "the server answered 302");
            assert!(entries(&directory).is_empty());
        }

        /// RED (U-7; 047-EXPERIENCE) — **a trickling body ends at the floor —
        /// fewer than `DOWNLOAD_FLOOR_BYTES` in a stretch of the idle length —
        /// and leaves no file.**
        ///
        /// §F Transport: `redirect_loop_and_trickle_body_hit_deadlines` (the
        /// loop half is `follows`'s count, which the check already carries).
        ///
        /// MUTATION: drop the floor's refusal from `Deadlines::check_at`.
        #[test]
        fn redirect_loop_and_trickle_body_hit_deadlines() {
            let directory = scratch("trickle");
            let server = serve(|_| {
                vec![
                    Step::Send(begun(&[])),
                    Step::Trickle(Duration::from_millis(50), Duration::from_secs(8)),
                ]
            });
            let port = server.port();
            let started = Instant::now();
            let stretch = Duration::from_millis(1_500);
            let error = fetch(
                port,
                &directory,
                1 << 20,
                (stretch, DOWNLOAD_FLOOR_BYTES),
                &quiet(),
            )
            .expect_err("the floor");
            let took = started.elapsed();
            assert_eq!(error.stage, DownloadStage::Body, "{error}");
            assert!(error.reason.contains("stalled"), "{error}");
            assert!(took < stretch * 2 + Duration::from_secs(1), "{took:?}");
            assert!(entries(&directory).is_empty(), "{:?}", entries(&directory));
        }

        /// RED (U-7) — **a cancel interrupts a wait the server is not ending,
        /// within the stated latency.**
        ///
        /// §F Transport: `cancel_interrupts_idle_wait`, with the product's
        /// deadlines. `NSURLSession` does not say when the request was sent,
        /// so a wait before the response is named `connect` on this arm.
        ///
        /// MUTATION: drop the cancel test from `Deadlines::check`.
        #[test]
        fn cancel_interrupts_idle_wait() {
            let directory = scratch("cancel");
            let server = serve(|_| vec![Step::Pause(Duration::from_secs(40))]);
            let port = server.port();
            let monitor = quiet();
            let canceller = Arc::clone(&monitor);
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(300));
                canceller.cancel();
            });
            let started = Instant::now();
            let error = fetch(
                port,
                &directory,
                1 << 20,
                (DOWNLOAD_IDLE_TIMEOUT, DOWNLOAD_FLOOR_BYTES),
                &monitor,
            )
            .expect_err("cancelled");
            assert!(error.cancelled, "{error}");
            assert_eq!(error.stage, DownloadStage::Connect, "{error}");
            assert!(
                started.elapsed() < Duration::from_secs(2),
                "{:?}",
                started.elapsed()
            );
            assert!(entries(&directory).is_empty());
        }

        /// RED (row 127) — **one server answers one download after another**,
        /// as the Windows arm's twin says.
        ///
        /// MUTATION: end the server's loop after its first connection and the
        /// second download fails to connect.
        #[test]
        fn one_server_answers_one_download_after_another() {
            let bytes = body(10_000);
            let served = bytes.clone();
            let server = serve(move |_| vec![Step::Send(ok(&served, Some(served.len())))]);
            for name in ["first", "second"] {
                let directory = scratch(name);
                let done = fetch(
                    server.port(),
                    &directory,
                    1 << 20,
                    (IDLE, DOWNLOAD_FLOOR_BYTES),
                    &quiet(),
                )
                .unwrap_or_else(|error| panic!("the {name} download: {error}"));
                assert_eq!(std::fs::read(&done.path).expect("the file"), bytes);
            }
            let paths = server.stop();
            assert_eq!(
                paths,
                vec![Entry::Served(Some("/folio-0.4.6-aarch64.dmg".to_owned())); 2]
            );
        }
    }
}
