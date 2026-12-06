//! **`folio browser`: an agent's browser panes, from its own shell** (0.5.0
//! T-05-AGENT-BLANK-ENDPOINT, ticket 20).
//!
//! `folio browser open [--json]` asks the running Folio for a Blank browser pane of the caller's
//! own, in its tab; `list [--json]` names the browser panes of that tab; `close <pane> [--json]`
//! closes one of the caller's own. The caller is the pane whose tool credential this process was
//! given (`FOLIO_TOOL_CAP` and `FOLIO_TOOL_PIPE`, read as `folio mcp` reads them,
//! [`crate::tool_credential::tool_variables_of_this_process`]): nothing on the command line names
//! an opener.
//!
//! One link to the tool endpoint ([`bt_platform::tool_pipe::ToolLink`], the peer vetted before the
//! hello, as `folio mcp`'s), one `call` frame, its answer printed: with `--json`, Folio's own object
//! on one line; otherwise lines for a person — for `open` the pane, its endpoint and the sentence
//! about it. **The endpoint goes to standard output and nowhere else**: no file, no log line.
//! Refusals and faults are one line on standard error, in `folio mcp`'s words. It never starts
//! Folio, opens no window and claims no instance. Exit 0 when Folio did what was asked, 1 when it
//! refused or could not be reached, 2 for a line outside the grammar.

use std::io::Write;

use bt_mcp::ToolsAsk;
use bt_platform::admission::WorkerCtx;
use bt_platform::tool_frame::{ToolFrame, ToolFrameKind, ToolHeard, ToolSendFault};
use serde_json::{Map, Value};

use crate::cli::{BrowserAsk, BrowserCall, BrowserUsage};
use crate::mcp_server::{ToolsEnvironment, ToolsFault, ToolsWorld};

/// **The one line a malformed `folio browser` line is refused with** — constant: it never says back
/// what it was given.
pub(crate) const USAGE_LINE: &str =
    "usage: folio browser open [--json] | list [--json] | close <pane> [--json]\n";

/// The request id the one call goes under.
const THE_CALL: u64 = 1;

/// **The tool and its arguments** for what is asked.
fn tool_of(ask: &BrowserAsk) -> ToolsAsk {
    let (name, arguments) = match ask {
        BrowserAsk::Open => ("browser_open", Map::new()),
        BrowserAsk::List => ("browser_list", Map::new()),
        BrowserAsk::Close(pane) => {
            let mut arguments = Map::new();
            arguments.insert("pane".to_owned(), Value::String(pane.clone()));
            ("browser_close", arguments)
        }
    };
    ToolsAsk::Call {
        name: name.to_owned(),
        arguments: Value::Object(arguments),
    }
}

/// **Ask Folio once, and print what it said** — to `out` what was asked for, to `err` a refusal or
/// a fault. Answers the exit code.
pub(crate) fn ask_folio(
    worker: &WorkerCtx,
    environment: ToolsEnvironment,
    call: &BrowserCall,
    world: &dyn ToolsWorld,
    out: &mut impl Write,
    err: &mut impl Write,
) -> i32 {
    let answer = match answer_from_folio(worker, environment, call, world) {
        Ok(answer) => answer,
        Err(fault) => return said(err, &fault.sentence()),
    };
    let result = match answer {
        Ok(result) => result,
        Err(error) => return said(err, &error.message),
    };
    print_result(call, &result, out, err)
}

/// The answer to the one call, or why there is none.
fn answer_from_folio(
    worker: &WorkerCtx,
    environment: ToolsEnvironment,
    call: &BrowserCall,
    world: &dyn ToolsWorld,
) -> Result<Result<Value, bt_mcp::McpError>, ToolsFault> {
    let (credential, endpoint) = match environment {
        ToolsEnvironment::Outside => return Err(ToolsFault::OutsidePane),
        ToolsEnvironment::Missing(variable) => return Err(ToolsFault::VariableMissing(variable)),
        ToolsEnvironment::Present {
            credential,
            endpoint,
        } => (credential, endpoint),
    };
    let link = world
        .connect(worker, &endpoint, &crate::mcp_server::hello_of(&credential))
        .map_err(ToolsFault::of_link)?;
    let (kind, body) = crate::mcp_server::frame_of(tool_of(&call.ask));
    let answered = match link.send(worker, &ToolFrame::new(kind, THE_CALL, body)) {
        Err(ToolSendFault::TooLong) => Err(ToolsFault::FrameTooLong),
        Err(ToolSendFault::Broken(error)) => Err(ToolsFault::of_broken_send(&error)),
        Ok(()) => loop {
            match link.receive(worker) {
                Ok(ToolHeard::Frame(frame))
                    if frame.kind == ToolFrameKind::Answered && frame.request == THE_CALL =>
                {
                    break Ok(crate::mcp_server::answer_of(&frame.body));
                }
                Ok(ToolHeard::TooLong { request, .. }) if request == THE_CALL => {
                    break Err(ToolsFault::FrameTooLong);
                }
                Ok(_) => {}
                Err(_) => break Err(ToolsFault::FolioGone),
            }
        },
    };
    link.close(worker);
    answered
}

/// One line on standard error; exit 1.
fn said(err: &mut impl Write, line: &str) -> i32 {
    let _ = err.write_all(format!("{line}\n").as_bytes());
    1
}

/// **Folio's answer, printed.** A tool result's one text block is Folio's line: a `folio_browser`
/// statement is what was asked for; a `folio_status` line, or a result marked as an error, is a
/// refusal, said with its word and its sentence.
fn print_result(
    call: &BrowserCall,
    result: &Value,
    out: &mut impl Write,
    err: &mut impl Write,
) -> i32 {
    let line = result
        .get("content")
        .and_then(Value::as_array)
        .and_then(|blocks| blocks.first())
        .and_then(|block| block.get("text"))
        .and_then(Value::as_str);
    let Some(line) = line else {
        return said(err, &ToolsFault::UnreadableAnswer.sentence());
    };
    let Ok(Value::Object(said_by_folio)) = serde_json::from_str::<Value>(line) else {
        return said(err, &ToolsFault::UnreadableAnswer.sentence());
    };
    let is_error = result.get("isError").and_then(Value::as_bool) == Some(true);
    if is_error || !said_by_folio.contains_key("folio_browser") {
        let reason = said_by_folio
            .get("reason")
            .and_then(Value::as_str)
            .unwrap_or("refused");
        return said(
            err,
            &match said_by_folio.get("detail").and_then(Value::as_str) {
                Some(detail) => format!("{reason}: {detail}"),
                None => reason.to_owned(),
            },
        );
    }
    let text = if call.json {
        format!("{line}\n")
    } else {
        lines_for_a_person(&call.ask, &said_by_folio)
    };
    if out.write_all(text.as_bytes()).is_err() {
        return 1;
    }
    0
}

/// **The answer as lines for a person**: `open`'s pane, its endpoint and the sentence about it;
/// one line per pane for `list` — its id, its profile's kind, its endpoint where it is the
/// caller's; `close`'s pane.
fn lines_for_a_person(ask: &BrowserAsk, said: &Map<String, Value>) -> String {
    let text = |key: &str| said.get(key).and_then(Value::as_str);
    let mut lines = String::new();
    match ask {
        BrowserAsk::Open => {
            for key in ["pane", "endpoint", "note"] {
                if let Some(value) = text(key) {
                    lines.push_str(value);
                    lines.push('\n');
                }
            }
        }
        BrowserAsk::List => {
            for pane in said
                .get("panes")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                let words: Vec<&str> = ["pane", "profile", "endpoint"]
                    .into_iter()
                    .filter_map(|key| pane.get(key).and_then(Value::as_str))
                    .collect();
                lines.push_str(&words.join(" "));
                lines.push('\n');
            }
        }
        BrowserAsk::Close(_) => {
            if let Some(pane) = text("closed") {
                lines.push_str(pane);
                lines.push('\n');
            }
        }
    }
    lines
}

/// **`folio browser`'s whole run**: a malformed line refused with [`USAGE_LINE`], exit 2;
/// otherwise the one call, its answer on standard output and its refusal on standard error.
pub(crate) fn run_verb(call: Result<BrowserCall, BrowserUsage>) -> i32 {
    let Ok(call) = call else {
        bt_platform::write_std_error(USAGE_LINE.as_bytes());
        return 2;
    };
    let (cap, pipe) = crate::tool_credential::tool_variables_of_this_process();
    let environment = crate::mcp_server::environment_of(cap, pipe);
    let mut out = Vec::new();
    let mut err = Vec::new();
    let code = bt_platform::admission::enter_standalone_main("folio-browser", |worker| {
        ask_folio(
            worker,
            environment,
            &call,
            &crate::mcp_server::Machine,
            &mut out,
            &mut err,
        )
    })
    .unwrap_or(1);
    let _ = std::io::stdout().write_all(&out);
    let _ = std::io::stdout().flush();
    bt_platform::write_std_error(&err);
    code
}

#[cfg(test)]
#[path = "browser_verb_tests.rs"]
mod tests;
