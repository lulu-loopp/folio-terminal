//! **A Blank browser's debugging endpoint: where its port is read, when it is
//! told, and Folio's own connection to it** (0.5.0 ticket 6, contract C4;
//! `docs/plans/design/browser-multi-instance-2026-11-30.md`, BMI, §3, §8; spikes
//! S-1 and S-8).
//!
//! The portable half — what a file, an answer and a protocol message mean — kept
//! apart from the Windows arm that reads, asks and sends, so every rule here is
//! tested with plain text.
//!
//! - **Where the port is.** WebView2 starts its browser with
//!   `--user-data-dir="<folder>\EBWebView"`, so Chromium's `DevToolsActivePort`
//!   is `<folder>\EBWebView\DevToolsActivePort`: its first line the port, its
//!   second the browser's WebSocket path. It appears only while the first
//!   controller is being made and **stays behind with a dead port** after the
//!   browser exits (S-1), so it is read only after the pane's controller exists,
//!   and a port is told only once `/json/version` answers with the browser path
//!   the file names ([`version_answer_matches`]).
//! - **Told only for the current environment** (Codex finding 5): the read and
//!   the check are made for one claim — the profile's entry, the environment's
//!   lifetime, the browser identity Folio keeps — and the result is published only
//!   if all three are still current, the pane's controller live and the pane not
//!   closing ([`EndpointClaim::still_current`]). A start never makes an endpoint
//!   from a file it finds.
//! - **Folio's own connection** (rule A, the coordinator's ruling of 2026-12-03 on
//!   S-8; BMI revision (m)): before the endpoint is told to anyone, Folio opens its
//!   own CDP connection with `Browser.setDownloadBehavior { behavior: "default",
//!   eventsEnabled: true }`, holds it until the browser exits, and cancels every
//!   download it is told of; a download that completed anyway is deleted. It never
//!   sends `allow` or `allowAndName`. The same connection sends `Browser.close`
//!   at the pane's close ([`CdpSession`]).
//!
//! Protocol messages are JSON; this crate carries no JSON package, and 0.5.0 adds
//! none (BMI §8), so [`JsonValue`] is a small, bounded reader of RFC 8259 text.

use std::fmt;
use std::path::{Path, PathBuf};

use crate::{BrowserProfile, ProcessIdentity};

// ── The port file ───────────────────────────────────────────────────────────

/// **Where the runtime's browser writes its port**: `<folder>\EBWebView\DevToolsActivePort`
/// (spike S-1), never `<folder>\DevToolsActivePort`.
#[must_use]
pub fn devtools_port_file(folder: &Path) -> PathBuf {
    folder.join("EBWebView").join("DevToolsActivePort")
}

/// The most a port file may hold before it is refused unread: two short lines.
pub const PORT_FILE_CEILING: usize = 256;

/// **What a `DevToolsActivePort` says** — a port and the browser's WebSocket
/// path. What the file says is not yet an endpoint: the port may be dead.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PortFile {
    /// The port the browser listened on.
    pub port: u16,
    /// `/devtools/browser/<id>`.
    pub browser_path: String,
}

/// **The browser path's shape**: `/devtools/browser/` and an id of letters,
/// digits and hyphens, at most 64 of them.
#[must_use]
pub fn is_browser_path(path: &str) -> bool {
    path.strip_prefix("/devtools/browser/").is_some_and(|id| {
        !id.is_empty()
            && id.len() <= 64
            && id
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
    })
}

impl PortFile {
    /// **Read a port file's text**, bounded: a malformed port or path is no
    /// endpoint (BMI §3).
    ///
    /// # Errors
    ///
    /// Why the text is not a port file.
    pub fn parse(text: &str) -> Result<Self, String> {
        if text.len() > PORT_FILE_CEILING {
            return Err(format!("{} bytes is no port file", text.len()));
        }
        let mut lines = text.lines();
        let port = lines.next().unwrap_or_default().trim();
        let path = lines.next().unwrap_or_default().trim();
        if lines.any(|line| !line.trim().is_empty()) {
            return Err("a port file has two lines".to_owned());
        }
        if port.is_empty() || port.len() > 5 || !port.bytes().all(|byte| byte.is_ascii_digit()) {
            return Err(format!("not a port: {port:?}"));
        }
        let port: u16 = port
            .parse()
            .ok()
            .filter(|port| *port != 0)
            .ok_or_else(|| format!("not a port: {port:?}"))?;
        if !is_browser_path(path) {
            return Err(format!("not a browser path: {path:?}"));
        }
        Ok(Self {
            port,
            browser_path: path.to_owned(),
        })
    }
}

/// The most an answer to `/json/version` may hold before it is refused.
pub const VERSION_ANSWER_CEILING: usize = 16 * 1024;

/// **Whether `/json/version`'s answer names the browser the port file named** —
/// its `webSocketDebuggerUrl` is `ws://` to loopback on that port, with exactly
/// the file's browser path. A port reused by another browser, or a stale file
/// whose port now belongs to something else, answers otherwise.
///
/// # Errors
///
/// Why the answer is not the file's browser, in words that repeat nothing of the
/// answer: its address names a port and the browser's own path (0.5.0 ticket 20:
/// the port is told in one reply and nowhere else).
pub fn version_answer_matches(body: &str, file: &PortFile) -> Result<(), String> {
    if body.len() > VERSION_ANSWER_CEILING {
        return Err(format!("an answer of {} bytes", body.len()));
    }
    let answer = JsonValue::parse(body)?;
    let url = answer
        .field("webSocketDebuggerUrl")
        .and_then(JsonValue::as_str)
        .ok_or("the answer names no webSocketDebuggerUrl")?;
    let rest = url
        .strip_prefix("ws://")
        .ok_or("the answer names no WebSocket address")?;
    let (authority, path) = rest
        .find('/')
        .map(|at| rest.split_at(at))
        .ok_or("the answer's address has no path")?;
    let (host, port) = authority
        .rsplit_once(':')
        .ok_or("the answer's address has no port")?;
    if !matches!(host, "127.0.0.1" | "localhost") {
        return Err("the answer's address is not loopback".to_owned());
    }
    if port.parse::<u16>().ok() != Some(file.port) {
        return Err("the answer names another port".to_owned());
    }
    if path != file.browser_path {
        return Err("the answer names another browser".to_owned());
    }
    Ok(())
}

// ── The endpoint, and when it may be told ───────────────────────────────────

/// **A Blank browser's debugging endpoint** — the value handed only to the agent
/// that opened the pane (Q34; the reply is ticket 20's). Loopback only: the
/// browser listens on `127.0.0.1` alone (S-1).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DebuggingEndpoint {
    port: u16,
}

impl DebuggingEndpoint {
    /// The endpoint on `port`.
    #[must_use]
    pub const fn on_port(port: u16) -> Self {
        Self { port }
    }

    /// The port.
    #[must_use]
    pub const fn port(self) -> u16 {
        self.port
    }

    /// `http://127.0.0.1:<port>`, what Playwright's `connectOverCDP` takes.
    #[must_use]
    pub fn http_url(self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }
}

/// **What a port read and its check were made for** (Codex finding 5): one
/// profile entry, one environment lifetime, one kept browser identity.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EndpointClaim {
    /// The profile.
    pub profile: BrowserProfile,
    /// The profile's entry.
    pub entry: u64,
    /// The environment's lifetime.
    pub lifetime: u64,
    /// The browser Folio kept a handle to.
    pub browser: ProcessIdentity,
}

/// What is true now, when a check's result comes back.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EndpointNow {
    /// The profile's entry now, if it has one.
    pub entry: Option<u64>,
    /// The environment's lifetime now, if it has one.
    pub lifetime: Option<u64>,
    /// The browser kept now, if any.
    pub browser: Option<ProcessIdentity>,
    /// Whether the pane's controller is live.
    pub controller_live: bool,
    /// Whether the pane or its environment is closing.
    pub closing: bool,
    /// Whether the browser's downloads land inside its own Blank folder: its
    /// profile's `DefaultDownloadFolderPath` set there (0.5.0 ticket 20, the
    /// coordinator's ruling of 2026-12-05), so a download that completes after
    /// Folio's own connection is lost is deleted with the folder and the account's
    /// Downloads folder is never written.
    pub downloads_inside: bool,
}

impl EndpointClaim {
    /// **Whether a result for this claim may be published now**: the entry, the
    /// lifetime and the browser are the same, the controller is live, nothing
    /// is closing, and the browser's downloads land inside its own folder.
    /// Otherwise the result is dropped.
    #[must_use]
    pub fn still_current(&self, now: &EndpointNow) -> bool {
        now.entry == Some(self.entry)
            && now.lifetime == Some(self.lifetime)
            && now.browser == Some(self.browser)
            && now.controller_live
            && !now.closing
            && now.downloads_inside
    }
}

// ── Folio's own CDP connection ──────────────────────────────────────────────

/// The id of the one command the connection opens with.
const OPEN_ID: u64 = 1;

/// **What became of one download in an agent's Blank browser** under rule A (BMI
/// revision (m)) — the typed outcome the host seam carries to ticket 20's reply
/// and action log.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum BlankDownload {
    /// A browser context's download manager cancelled it.
    Cancelled {
        /// The download's guid.
        guid: String,
    },
    /// No browser context cancelled it — not the default one, and not any the
    /// browser listed: the rule no longer holds, so the Blank browser is closed.
    NotCancelled {
        /// The download's guid.
        guid: String,
        /// Every refusal, in the order they came.
        why: String,
    },
    /// **Its outcome is unknown to Folio** (0.5.0 ticket 20, the coordinator's
    /// rulings of 2026-12-05 on Codex's reviews): Folio's own connection went after
    /// its cancel was sent and before any answer. Folio cannot tell whether a client
    /// redirected it — another session's `Browser.setDownloadBehavior` is not told to
    /// this one — so it names no owner and deletes nothing for it. Under the
    /// browser's default behaviour the file lands in the Blank's own folder and goes
    /// with the folder; one a client redirected stays where the client sent it (the
    /// reply's "A download you redirect yourself through this endpoint is yours.").
    OutcomeUnknown {
        /// The download's guid.
        guid: String,
    },
    /// It completed before its cancel: the file got through. Recovery, not a
    /// cancel — the file and the downloads bubble may already have been seen.
    Landed {
        /// The download's guid.
        guid: String,
        /// The file the browser named; `None` when it named none (the field is
        /// optional in the protocol), so there is nothing Folio can delete.
        path: Option<PathBuf>,
        /// `Ok` once the file is gone; otherwise why it is not.
        deleted: Result<(), String>,
    },
}

/// **What became of an agent's Blank browser, told to the panes on it** (Codex
/// review of the branch, item 9): the typed outcome ticket 20's reply and action
/// log read, carried as `WebEvent::BlankBrowser`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum BlankBrowserEvent {
    /// One download's outcome under rule A.
    Download(BlankDownload),
    /// Folio's own connection ended while the browser ran: the rule no longer held,
    /// so the browser is being closed. Why it ended.
    ConnectionLost(String),
    /// The browser's endpoint is checked and published: the host's one reader,
    /// `debugging_endpoint`, answers it from now on (0.5.0 ticket 20). The event
    /// carries no port: the port is told only in the reply to the agent that
    /// opened the pane, never in an event, a trace line or a log line.
    EndpointTold,
    /// The browser will have no endpoint: it was refused, dropped as no longer
    /// current, or the browser could not be kept. Why, in words that name no port.
    NoEndpoint(String),
}

/// A command whose answer the connection waits for.
#[derive(Debug)]
enum Awaited {
    /// `Browser.cancelDownload` for this guid, in one browser context.
    Cancel(String),
    /// `Target.getBrowserContexts`, asked for this guid's cancel.
    Contexts(String),
}

/// One download's cancel, until a context cancels it or every one has refused.
#[derive(Debug, Default)]
struct PendingCancel {
    /// Cancels sent and not answered.
    outstanding: usize,
    /// Whether the browser has said which contexts it has.
    contexts_answered: bool,
    /// The refusals so far.
    refusals: Vec<String>,
}

/// **Folio's own CDP connection to a Blank browser**, as messages: what it sends,
/// and what it does with what it is told (rule A, BMI §3 revision (m)).
///
/// A download's `Browser.downloadWillBegin` names no browser context, and
/// `Browser.cancelDownload` without one looks only in the default context's
/// download manager (Chromium's `BrowserHandler::CancelDownload`); a download in
/// a context an agent made with `newContext` answers "No download item found"
/// there. So each download is cancelled in the default context **and**, once the
/// browser has listed its contexts (`Target.getBrowserContexts`, asked at the same
/// moment), in every other; one acceptance cancels it, and a download no context
/// cancels is [`BlankDownload::NotCancelled`], on which the browser is closed.
#[derive(Debug, Default)]
pub struct CdpSession {
    next_id: u64,
    opened: bool,
    awaited: std::collections::BTreeMap<u64, Awaited>,
    cancels: std::collections::BTreeMap<String, PendingCancel>,
}

/// What the connection owes after a message it was told.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum CdpAction {
    /// Send this text.
    Send(String),
    /// The opening command was answered: the rule is in force, and the endpoint
    /// may be told.
    Opened,
    /// The opening command was refused: the endpoint is never told.
    OpenRefused(String),
    /// A download completed before its cancel: delete this file, then report it
    /// as [`BlankDownload::Landed`].
    RemoveCompleted {
        /// The download's guid.
        guid: String,
        /// Its file.
        path: PathBuf,
    },
    /// A download's outcome, to report as it is.
    Download(BlankDownload),
}

impl CdpSession {
    /// A connection that has sent nothing.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            next_id: OPEN_ID + 1,
            opened: false,
            awaited: std::collections::BTreeMap::new(),
            cancels: std::collections::BTreeMap::new(),
        }
    }

    /// **The opening command**: told of every download, the handler left in charge
    /// whenever no client has set anything. Never `allow` or `allowAndName` (S-8:
    /// either switches the handler off and brings the downloads bubble back).
    #[must_use]
    pub fn open_message() -> String {
        format!(
            r#"{{"id":{OPEN_ID},"method":"Browser.setDownloadBehavior","params":{{"behavior":"default","eventsEnabled":true}}}}"#
        )
    }

    /// Whether the opening command has been answered.
    #[must_use]
    pub const fn is_open(&self) -> bool {
        self.opened
    }

    fn command(&mut self, method: &str, params: &str) -> (u64, String) {
        let id = self.next_id;
        self.next_id += 1;
        (
            id,
            format!(r#"{{"id":{id},"method":"{method}","params":{params}}}"#),
        )
    }

    /// **`Browser.close`**: the whole browser, windows the agent opened through the
    /// endpoint included (S-1).
    pub fn close_message(&mut self) -> String {
        self.command("Browser.close", "{}").1
    }

    /// `Browser.cancelDownload` for `guid`, in `context` (the default one when
    /// `None`), awaited.
    fn cancel(&mut self, guid: &str, context: Option<&str>) -> CdpAction {
        let guid_text = JsonValue::String(guid.to_owned());
        let params = match context {
            None => format!(r#"{{"guid":{guid_text}}}"#),
            Some(context) => format!(
                r#"{{"guid":{guid_text},"browserContextId":{}}}"#,
                JsonValue::String(context.to_owned())
            ),
        };
        let (id, text) = self.command("Browser.cancelDownload", &params);
        self.awaited.insert(id, Awaited::Cancel(guid.to_owned()));
        if let Some(pending) = self.cancels.get_mut(guid) {
            pending.outstanding += 1;
        }
        CdpAction::Send(text)
    }

    /// A download's cancel has no answer left to wait for and none accepted it.
    fn settle(&mut self, guid: &str) -> Option<CdpAction> {
        let pending = self.cancels.get(guid)?;
        if pending.outstanding > 0 || !pending.contexts_answered {
            return None;
        }
        let pending = self.cancels.remove(guid)?;
        Some(CdpAction::Download(BlankDownload::NotCancelled {
            guid: guid.to_owned(),
            why: pending.refusals.join("; "),
        }))
    }

    /// The answer to command `id`, `Ok(result)` or `Err(error)`.
    fn answered(&mut self, id: u64, answer: Result<&JsonValue, String>) -> Vec<CdpAction> {
        let Some(awaited) = self.awaited.remove(&id) else {
            return Vec::new();
        };
        match awaited {
            Awaited::Cancel(guid) => {
                let Some(pending) = self.cancels.get_mut(&guid) else {
                    // Already cancelled in another context, or already settled.
                    return Vec::new();
                };
                pending.outstanding -= 1;
                match answer {
                    Ok(_) => {
                        self.cancels.remove(&guid);
                        vec![CdpAction::Download(BlankDownload::Cancelled { guid })]
                    }
                    Err(why) => {
                        pending.refusals.push(why);
                        self.settle(&guid).into_iter().collect()
                    }
                }
            }
            Awaited::Contexts(guid) => {
                let Some(pending) = self.cancels.get_mut(&guid) else {
                    return Vec::new();
                };
                pending.contexts_answered = true;
                let contexts: Vec<String> = match answer {
                    Ok(result) => match result.field("browserContextIds") {
                        Some(JsonValue::Array(ids)) => ids
                            .iter()
                            .filter_map(JsonValue::as_str)
                            .map(str::to_owned)
                            .collect(),
                        _ => {
                            pending
                                .refusals
                                .push("the browser listed no contexts".to_owned());
                            Vec::new()
                        }
                    },
                    Err(why) => {
                        pending.refusals.push(why);
                        Vec::new()
                    }
                };
                let mut actions: Vec<CdpAction> = contexts
                    .iter()
                    .map(|context| self.cancel(&guid, Some(context)))
                    .collect();
                actions.extend(self.settle(&guid));
                actions
            }
        }
    }

    /// **The downloads begun and not yet settled, given up** — the connection is
    /// gone, so no answer will come for them: the outcome of each is unknown to
    /// Folio ([`BlankDownload::OutcomeUnknown`]), in the order of their guids.
    pub fn unsettled_downloads(&mut self) -> Vec<String> {
        self.awaited.clear();
        std::mem::take(&mut self.cancels).into_keys().collect()
    }

    /// **What one message the browser sent asks of the connection.**
    ///
    /// A `Browser.downloadWillBegin` is cancelled by its guid in every browser
    /// context, whoever set the download behaviour since; each cancel's answer is
    /// read, and a download no context cancelled is said
    /// ([`BlankDownload::NotCancelled`]). A `Browser.downloadProgress` that says
    /// `completed` got through before its cancel: its file, when the browser names
    /// one, is removed; when it names none, that is said too. Anything else asks
    /// nothing.
    ///
    /// # Errors
    ///
    /// A message that is not JSON: the caller treats the connection as lost,
    /// because a connection it cannot read no longer holds the rule.
    pub fn on_message(&mut self, text: &str) -> Result<Vec<CdpAction>, String> {
        let message = JsonValue::parse(text)?;
        if let Some(id) = message.field("id").and_then(JsonValue::as_u64) {
            let answer = match (message.field("error"), message.field("result")) {
                (Some(error), _) => Err(error.to_string()),
                (None, Some(result)) => Ok(result),
                (None, None) => Err("an answer with neither a result nor an error".to_owned()),
            };
            if id == OPEN_ID && !self.opened {
                return Ok(vec![match answer {
                    Ok(_) => {
                        self.opened = true;
                        CdpAction::Opened
                    }
                    Err(why) => CdpAction::OpenRefused(why),
                }]);
            }
            return Ok(self.answered(id, answer));
        }
        let method = message.field("method").and_then(JsonValue::as_str);
        let params = message.field("params");
        let guid = params
            .and_then(|params| params.field("guid"))
            .and_then(JsonValue::as_str);
        match (method, guid, params) {
            (Some("Browser.downloadWillBegin"), Some(guid), _) => {
                if self.cancels.contains_key(guid) {
                    return Ok(Vec::new());
                }
                self.cancels
                    .insert(guid.to_owned(), PendingCancel::default());
                // The default context's cancel first, then the question that
                // names the others: two commands sent at once, answered in any order.
                let cancel = self.cancel(guid, None);
                let (id, contexts) = self.command("Target.getBrowserContexts", "{}");
                self.awaited.insert(id, Awaited::Contexts(guid.to_owned()));
                Ok(vec![cancel, CdpAction::Send(contexts)])
            }
            (Some("Browser.downloadProgress"), Some(guid), Some(params))
                if params.field("state").and_then(JsonValue::as_str) == Some("completed") =>
            {
                let path = params
                    .field("filePath")
                    .and_then(JsonValue::as_str)
                    .filter(|path| !path.is_empty());
                Ok(vec![match path {
                    Some(path) => CdpAction::RemoveCompleted {
                        guid: guid.to_owned(),
                        path: PathBuf::from(path),
                    },
                    None => CdpAction::Download(BlankDownload::Landed {
                        guid: guid.to_owned(),
                        path: None,
                        deleted: Err("the browser named no file".to_owned()),
                    }),
                }])
            }
            _ => Ok(Vec::new()),
        }
    }
}

// ── A small JSON reader ─────────────────────────────────────────────────────

/// **A JSON value** (RFC 8259), as much as a protocol message needs: read
/// whole, bounded in depth, every number kept as `f64` beside its text.
#[derive(Clone, Debug, PartialEq)]
pub enum JsonValue {
    /// `null`.
    Null,
    /// `true` or `false`.
    Bool(bool),
    /// A number, and the text it was written as.
    Number(f64, String),
    /// A string.
    String(String),
    /// An array.
    Array(Vec<JsonValue>),
    /// An object, its members in order.
    Object(Vec<(String, JsonValue)>),
}

/// How many objects and arrays a message may nest, one inside another, before it
/// is refused.
pub const JSON_DEPTH: usize = 32;

impl JsonValue {
    /// Read `text` as one JSON value, with nothing after it but white space.
    ///
    /// # Errors
    ///
    /// Where and why it is not JSON.
    pub fn parse(text: &str) -> Result<Self, String> {
        let mut reader = JsonReader {
            bytes: text.as_bytes(),
            at: 0,
        };
        let value = reader.next_value(0)?;
        reader.space();
        if reader.at != reader.bytes.len() {
            return Err(format!("text after the value at byte {}", reader.at));
        }
        Ok(value)
    }

    /// An object's member.
    #[must_use]
    pub fn field(&self, name: &str) -> Option<&Self> {
        match self {
            Self::Object(members) => members
                .iter()
                .find(|(key, _)| key == name)
                .map(|(_, value)| value),
            _ => None,
        }
    }

    /// A string's text.
    #[must_use]
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::String(text) => Some(text),
            _ => None,
        }
    }

    /// A number written as a non-negative integer.
    #[must_use]
    pub fn as_u64(&self) -> Option<u64> {
        match self {
            Self::Number(_, text) => text.parse().ok(),
            _ => None,
        }
    }
}

impl fmt::Display for JsonValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Null => f.write_str("null"),
            Self::Bool(value) => write!(f, "{value}"),
            Self::Number(_, text) => f.write_str(text),
            Self::String(text) => {
                f.write_str("\"")?;
                for c in text.chars() {
                    match c {
                        '"' => f.write_str("\\\"")?,
                        '\\' => f.write_str("\\\\")?,
                        '\n' => f.write_str("\\n")?,
                        '\r' => f.write_str("\\r")?,
                        '\t' => f.write_str("\\t")?,
                        c if u32::from(c) < 0x20 => write!(f, "\\u{:04x}", u32::from(c))?,
                        c => write!(f, "{c}")?,
                    }
                }
                f.write_str("\"")
            }
            Self::Array(items) => {
                f.write_str("[")?;
                for (index, item) in items.iter().enumerate() {
                    if index > 0 {
                        f.write_str(",")?;
                    }
                    write!(f, "{item}")?;
                }
                f.write_str("]")
            }
            Self::Object(members) => {
                f.write_str("{")?;
                for (index, (key, value)) in members.iter().enumerate() {
                    if index > 0 {
                        f.write_str(",")?;
                    }
                    write!(f, "{}:{value}", Self::String(key.clone()))?;
                }
                f.write_str("}")
            }
        }
    }
}

struct JsonReader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl JsonReader<'_> {
    fn space(&mut self) {
        while self
            .bytes
            .get(self.at)
            .is_some_and(|byte| matches!(byte, b' ' | b'\t' | b'\n' | b'\r'))
        {
            self.at += 1;
        }
    }

    fn fail<T>(&self, what: &str) -> Result<T, String> {
        Err(format!("{what} at byte {}", self.at))
    }

    fn take(&mut self, byte: u8) -> Result<(), String> {
        if self.bytes.get(self.at) == Some(&byte) {
            self.at += 1;
            Ok(())
        } else {
            Err(format!(
                "expected '{}' at byte {}",
                char::from(byte),
                self.at
            ))
        }
    }

    fn word(&mut self, word: &str, value: JsonValue) -> Result<JsonValue, String> {
        if self.bytes[self.at..].starts_with(word.as_bytes()) {
            self.at += word.len();
            Ok(value)
        } else {
            self.fail("an unknown word")
        }
    }

    /// A value inside `depth` objects and arrays.
    fn next_value(&mut self, depth: usize) -> Result<JsonValue, String> {
        self.space();
        match self.bytes.get(self.at) {
            Some(b'{' | b'[') if depth >= JSON_DEPTH => self.fail("nested too deep"),
            Some(b'{') => self.object(depth),
            Some(b'[') => self.array(depth),
            Some(b'"') => self.string().map(JsonValue::String),
            Some(b't') => self.word("true", JsonValue::Bool(true)),
            Some(b'f') => self.word("false", JsonValue::Bool(false)),
            Some(b'n') => self.word("null", JsonValue::Null),
            Some(b'-' | b'0'..=b'9') => self.number(),
            Some(_) => self.fail("not a value"),
            None => self.fail("the end of the text"),
        }
    }

    fn object(&mut self, depth: usize) -> Result<JsonValue, String> {
        self.take(b'{')?;
        let mut members = Vec::new();
        self.space();
        if self.bytes.get(self.at) == Some(&b'}') {
            self.at += 1;
            return Ok(JsonValue::Object(members));
        }
        loop {
            self.space();
            let key = self.string()?;
            self.space();
            self.take(b':')?;
            let value = self.next_value(depth + 1)?;
            members.push((key, value));
            self.space();
            match self.bytes.get(self.at) {
                Some(b',') => self.at += 1,
                Some(b'}') => {
                    self.at += 1;
                    return Ok(JsonValue::Object(members));
                }
                _ => return self.fail("expected ',' or '}'"),
            }
        }
    }

    fn array(&mut self, depth: usize) -> Result<JsonValue, String> {
        self.take(b'[')?;
        let mut items = Vec::new();
        self.space();
        if self.bytes.get(self.at) == Some(&b']') {
            self.at += 1;
            return Ok(JsonValue::Array(items));
        }
        loop {
            items.push(self.next_value(depth + 1)?);
            self.space();
            match self.bytes.get(self.at) {
                Some(b',') => self.at += 1,
                Some(b']') => {
                    self.at += 1;
                    return Ok(JsonValue::Array(items));
                }
                _ => return self.fail("expected ',' or ']'"),
            }
        }
    }

    fn hex4(&mut self) -> Result<u16, String> {
        let digits = self
            .bytes
            .get(self.at..self.at + 4)
            .and_then(|digits| std::str::from_utf8(digits).ok())
            .and_then(|digits| u16::from_str_radix(digits, 16).ok());
        match digits {
            Some(unit) => {
                self.at += 4;
                Ok(unit)
            }
            None => self.fail("a bad \\u escape"),
        }
    }

    fn string(&mut self) -> Result<String, String> {
        self.take(b'"')?;
        let mut text = String::new();
        loop {
            let start = self.at;
            while self
                .bytes
                .get(self.at)
                .is_some_and(|byte| *byte != b'"' && *byte != b'\\' && *byte >= 0x20)
            {
                self.at += 1;
            }
            text.push_str(
                std::str::from_utf8(&self.bytes[start..self.at])
                    .map_err(|_| format!("not UTF-8 at byte {start}"))?,
            );
            match self.bytes.get(self.at) {
                Some(b'"') => {
                    self.at += 1;
                    return Ok(text);
                }
                Some(b'\\') => {
                    self.at += 1;
                    let escape = self.bytes.get(self.at).copied();
                    self.at += 1;
                    match escape {
                        Some(b'"') => text.push('"'),
                        Some(b'\\') => text.push('\\'),
                        Some(b'/') => text.push('/'),
                        Some(b'b') => text.push('\u{8}'),
                        Some(b'f') => text.push('\u{c}'),
                        Some(b'n') => text.push('\n'),
                        Some(b'r') => text.push('\r'),
                        Some(b't') => text.push('\t'),
                        Some(b'u') => {
                            let unit = self.hex4()?;
                            let c = if (0xD800..0xDC00).contains(&unit) {
                                self.take(b'\\')?;
                                self.take(b'u')?;
                                let low = self.hex4()?;
                                if !(0xDC00..0xE000).contains(&low) {
                                    return self.fail("an unpaired surrogate");
                                }
                                let code = 0x10000
                                    + ((u32::from(unit) - 0xD800) << 10)
                                    + (u32::from(low) - 0xDC00);
                                char::from_u32(code)
                            } else {
                                char::from_u32(u32::from(unit))
                            };
                            match c {
                                Some(c) => text.push(c),
                                None => return self.fail("an unpaired surrogate"),
                            }
                        }
                        _ => return self.fail("a bad escape"),
                    }
                }
                _ => return self.fail("an unterminated string"),
            }
        }
    }

    fn number(&mut self) -> Result<JsonValue, String> {
        let start = self.at;
        if self.bytes.get(self.at) == Some(&b'-') {
            self.at += 1;
        }
        let digits = |reader: &mut Self| {
            let from = reader.at;
            while reader.bytes.get(reader.at).is_some_and(u8::is_ascii_digit) {
                reader.at += 1;
            }
            reader.at - from
        };
        match self.bytes.get(self.at) {
            Some(b'0') => self.at += 1,
            Some(b'1'..=b'9') => {
                digits(self);
            }
            _ => return self.fail("a number without digits"),
        }
        if self.bytes.get(self.at) == Some(&b'.') {
            self.at += 1;
            if digits(self) == 0 {
                return self.fail("a fraction without digits");
            }
        }
        if matches!(self.bytes.get(self.at), Some(b'e' | b'E')) {
            self.at += 1;
            if matches!(self.bytes.get(self.at), Some(b'+' | b'-')) {
                self.at += 1;
            }
            if digits(self) == 0 {
                return self.fail("an exponent without digits");
            }
        }
        let text = std::str::from_utf8(&self.bytes[start..self.at])
            .map_err(|_| format!("not UTF-8 at byte {start}"))?;
        let value: f64 = text
            .parse()
            .map_err(|_| format!("not a number at byte {start}"))?;
        Ok(JsonValue::Number(value, text.to_owned()))
    }
}

#[cfg(test)]
#[path = "devtools_endpoint_tests.rs"]
mod tests;
