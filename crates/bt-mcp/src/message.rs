//! **JSON-RPC 2.0 as MCP speaks it** (2025-06-18, <https://modelcontextprotocol.io/specification/2025-06-18/basic>):
//! a request has an id and a method, a notification has a method and no id, a response has the
//! request's id and either a result or an error. Each is one line of compact JSON — which never
//! holds a raw line break, since JSON escapes every one inside a string.
//!
//! **An id is kept as it came** (MCN §2): a number stays the number it was written as, a string
//! stays a string, so the reply a client matches carries exactly its own id. MCP forbids a `null`
//! id on a request; the only `null` id this crate writes is the one JSON-RPC prescribes for a reply
//! to a line that could not be read far enough to find one.
//!
//! **Batches are refused**: MCP 2025-06-18 removed JSON-RPC batching, so an array is an invalid
//! request.

use serde_json::{Map, Number, Value};

/// JSON-RPC's version word, the only one MCP speaks.
pub const JSONRPC_VERSION: &str = "2.0";

/// JSON-RPC: the line is not JSON.
pub const PARSE_ERROR: i64 = -32_700;
/// JSON-RPC: the JSON is not a request this protocol knows the shape of.
pub const INVALID_REQUEST: i64 = -32_600;
/// JSON-RPC: no such method.
pub const METHOD_NOT_FOUND: i64 = -32_601;
/// JSON-RPC: the method's parameters are not its shape.
pub const INVALID_PARAMS: i64 = -32_602;
/// JSON-RPC: the server failed to answer a request it took.
pub const INTERNAL_ERROR: i64 = -32_603;

/// **A request's id**, as the client wrote it.
#[derive(Clone, Debug, PartialEq)]
pub enum McpId {
    Number(Number),
    Text(String),
}

impl McpId {
    /// The id read from a JSON value: a number or a string, nothing else.
    #[must_use]
    pub fn from_value(value: &Value) -> Option<Self> {
        match value {
            Value::Number(number) => Some(Self::Number(number.clone())),
            Value::String(text) => Some(Self::Text(text.clone())),
            _ => None,
        }
    }

    /// The id as a JSON value, the same type and spelling it came in.
    #[must_use]
    pub fn to_value(&self) -> Value {
        match self {
            Self::Number(number) => Value::Number(number.clone()),
            Self::Text(text) => Value::String(text.clone()),
        }
    }

    /// **One spelling per id, type included**, for a set of the ids a session has used: the number
    /// `1` and the string `"1"` are two ids.
    #[must_use]
    pub fn key(&self) -> String {
        match self {
            Self::Number(number) => format!("n:{number}"),
            Self::Text(text) => format!("s:{text}"),
        }
    }
}

/// **A JSON-RPC error object**: a code, a sentence, and — for every error Folio writes — a word
/// from a closed list under `data.reason`, so a client can branch on a word rather than on prose.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct McpError {
    pub code: i64,
    pub message: String,
    /// `data.reason`, when the error carries one.
    pub reason: Option<String>,
}

impl McpError {
    /// An error with its reason word.
    #[must_use]
    pub fn new(code: i64, message: &str, reason: &str) -> Self {
        Self {
            code,
            message: message.to_owned(),
            reason: Some(reason.to_owned()),
        }
    }

    /// The error object, as JSON.
    #[must_use]
    pub fn to_value(&self) -> Value {
        let mut object = Map::new();
        object.insert("code".to_owned(), Value::from(self.code));
        object.insert("message".to_owned(), Value::String(self.message.clone()));
        if let Some(reason) = &self.reason {
            let mut data = Map::new();
            data.insert("reason".to_owned(), Value::String(reason.clone()));
            object.insert("data".to_owned(), Value::Object(data));
        }
        Value::Object(object)
    }

    /// An error object read back: its code and message, and `data.reason` when it is a string.
    #[must_use]
    pub fn from_value(value: &Value) -> Option<Self> {
        let code = value.get("code")?.as_i64()?;
        let message = value.get("message")?.as_str()?.to_owned();
        let reason = value
            .get("data")
            .and_then(|data| data.get("reason"))
            .and_then(Value::as_str)
            .map(str::to_owned);
        Some(Self {
            code,
            message,
            reason,
        })
    }
}

/// **One line read**: a request, a notification, or a response.
#[derive(Clone, Debug, PartialEq)]
pub enum McpIncoming {
    Request {
        id: McpId,
        method: String,
        params: Option<Value>,
    },
    Notification {
        method: String,
        params: Option<Value>,
    },
    Response {
        id: Option<McpId>,
        outcome: Result<Value, McpError>,
    },
}

/// **Why a line is not a message.**
#[derive(Clone, Debug, PartialEq)]
pub enum McpLineFault {
    /// Not JSON at all: answered with a `null` id.
    Parse,
    /// JSON, but not a JSON-RPC message MCP allows; `id` when one could be read.
    Invalid { id: Option<McpId> },
}

/// **Read one line** (without its line break) as a message.
///
/// # Errors
///
/// [`McpLineFault::Parse`] for a line that is not JSON; [`McpLineFault::Invalid`] for an array (a
/// batch), a value that is not an object, a version that is not `"2.0"`, an id that is neither a
/// number nor a string, or an object that is neither a request, a notification nor a response.
pub fn parse_mcp_line(line: &str) -> Result<McpIncoming, McpLineFault> {
    let value: Value = serde_json::from_str(line).map_err(|_| McpLineFault::Parse)?;
    let Value::Object(object) = value else {
        return Err(McpLineFault::Invalid { id: None });
    };
    let id = match object.get("id") {
        None => None,
        Some(raw) => match McpId::from_value(raw) {
            Some(id) => Some(id),
            None => return Err(McpLineFault::Invalid { id: None }),
        },
    };
    if object.get("jsonrpc").and_then(Value::as_str) != Some(JSONRPC_VERSION) {
        return Err(McpLineFault::Invalid { id });
    }
    let params = object.get("params").cloned();
    if let Some(params) = &params
        && !params.is_object()
        && !params.is_array()
    {
        return Err(McpLineFault::Invalid { id });
    }
    match object.get("method") {
        Some(Value::String(method)) => Ok(match id {
            Some(id) => McpIncoming::Request {
                id,
                method: method.clone(),
                params,
            },
            None => McpIncoming::Notification {
                method: method.clone(),
                params,
            },
        }),
        Some(_) => Err(McpLineFault::Invalid { id }),
        None => {
            let outcome = match (object.get("result"), object.get("error")) {
                (Some(result), None) => Ok(result.clone()),
                (None, Some(error)) => match McpError::from_value(error) {
                    Some(error) => Err(error),
                    None => return Err(McpLineFault::Invalid { id }),
                },
                _ => return Err(McpLineFault::Invalid { id }),
            };
            Ok(McpIncoming::Response { id, outcome })
        }
    }
}

/// The envelope every message shares.
fn message(id: Option<Option<&McpId>>) -> Map<String, Value> {
    let mut object = Map::new();
    object.insert(
        "jsonrpc".to_owned(),
        Value::String(JSONRPC_VERSION.to_owned()),
    );
    match id {
        Some(Some(id)) => {
            object.insert("id".to_owned(), id.to_value());
        }
        Some(None) => {
            object.insert("id".to_owned(), Value::Null);
        }
        None => {}
    }
    object
}

/// **A request, one line** (the client's side; ticket 28).
#[must_use]
pub fn mcp_request_line(id: &McpId, method: &str, params: Option<Value>) -> String {
    let mut object = message(Some(Some(id)));
    object.insert("method".to_owned(), Value::String(method.to_owned()));
    if let Some(params) = params {
        object.insert("params".to_owned(), params);
    }
    Value::Object(object).to_string()
}

/// **A notification, one line.**
#[must_use]
pub fn mcp_notification_line(method: &str, params: Option<Value>) -> String {
    let mut object = message(None);
    object.insert("method".to_owned(), Value::String(method.to_owned()));
    if let Some(params) = params {
        object.insert("params".to_owned(), params);
    }
    Value::Object(object).to_string()
}

/// **A result, one line**, under the request's own id.
#[must_use]
pub fn mcp_result_line(id: &McpId, result: Value) -> String {
    let mut object = message(Some(Some(id)));
    object.insert("result".to_owned(), result);
    Value::Object(object).to_string()
}

/// **An error, one line**, under the request's id — or `null` when none could be read.
#[must_use]
pub fn mcp_error_line(id: Option<&McpId>, error: &McpError) -> String {
    let mut object = message(Some(id));
    object.insert("error".to_owned(), error.to_value());
    Value::Object(object).to_string()
}

#[cfg(test)]
#[path = "message_tests.rs"]
mod tests;
