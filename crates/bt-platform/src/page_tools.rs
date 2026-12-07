//! **The page tools' script, the request it is handed and the answer it gives** (0.5.0
//! T-05-BROWSER-TOOLS; `docs/plans/design/browser-multi-instance-2026-11-30.md` §5, §9: "the page
//! tools' platform calls").
//!
//! One script, [`PAGE_TOOLS_SCRIPT`], runs in every engine Folio hosts: WebView2 evaluates it in
//! an isolated world of Folio's own (`Page.createIsolatedWorld` through the host's own
//! `CallDevToolsProtocolMethod` — never through a debugging endpoint), WebKit in a
//! `WKContentWorld` of Folio's own. Either way the page's own scripts share its document but not
//! its globals, so a page that redefines `HTMLElement.prototype.click` does not reach it.
//!
//! - **It keeps the elements it named, in its own world, never in the page.** A read numbers the
//!   page's interactive elements `e1`, `e2`, … in one walk whose order does not depend on what is
//!   shown, answers each shown one with its **fingerprint** — its frame, tag, role and accessible
//!   name — and keeps, on its world's own global under the read's token
//!   ([`PageToolAnswer::Read`]'s `read`), the nodes themselves with what an act on each depends on
//!   (where a link goes, its form and where that sends, an input's type) and each frame's document
//!   and address. A proposal's element is kept the same way under its own token
//!   ([`PageToolAnswer::Located`]'s `pin`). An act finds **that node** — never one in its place —
//!   and acts only if, in the same task, it is still in its document, shown, looking and going as
//!   it did, every frame up to the top still holding the document it held at the address it had,
//!   and the top document still at the read's address; otherwise it answers
//!   [`PageToolAnswer::Refused`] and does nothing. A new document — a reload of the same address
//!   included — has a world of its own with nothing kept, so nothing read before it acts on it.
//! - **The request is data**: one JSON string handed to the script as its argument, never spliced
//!   into its source ([`expression`]).
//! - **Bounded as it is collected**: the script bounds what it walks and what it says
//!   ([`PageToolLimits`]) — every value charged its size before it is added, every cut said — so
//!   its answer stays under [`PAGE_TOOL_ANSWER_CEILING`]; one past it is refused here unread.

use crate::JsonValue;

/// **The script** (`page_tools.js`): a function of one argument, the request as JSON text, that
/// answers JSON text.
pub const PAGE_TOOLS_SCRIPT: &str = include_str!("page_tools.js");

/// **The longest answer read**, in bytes; a longer one is refused unread.
pub const PAGE_TOOL_ANSWER_CEILING: usize = 1024 * 1024;

/// **What a page tool's picture is encoded as**: JPEG for a screenshot an agent is handed — a
/// full pane travels within a size bound — and PNG for a proposal's, which the card decodes and
/// draws, losslessly.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PictureFormat {
    Jpeg,
    Png,
}

/// **The name of Folio's own world** in a page: WebView2's isolated world and WebKit's content
/// world.
pub const PAGE_TOOLS_WORLD: &str = "folio-browser-tools";

/// **What the script says at most**, in characters and in counts.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PageToolLimits {
    /// The page's text.
    pub text: usize,
    /// A role, a name or a value.
    pub label: usize,
    /// Elements answered by a read.
    pub elements: usize,
    /// Outline lines.
    pub outline: usize,
    /// One outline line.
    pub line: usize,
    /// Nodes walked.
    pub nodes: usize,
    /// An address said.
    pub address: usize,
    /// The whole answer, in bytes of its JSON text.
    pub bytes: usize,
}

/// **The limits Folio's tools ask** — the tool face's bounds, a walk of at most 20 000 nodes, and
/// an answer 64 KiB short of [`PAGE_TOOL_ANSWER_CEILING`], the room the few fixed words of its
/// JSON take.
pub const PAGE_TOOL_LIMITS: PageToolLimits = PageToolLimits {
    text: 32_768,
    label: 200,
    elements: 500,
    outline: 2_000,
    line: 400,
    nodes: 20_000,
    address: 2_048,
    bytes: PAGE_TOOL_ANSWER_CEILING - 64 * 1024,
};

/// **What the script is asked.**
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PageToolRequest {
    /// The page's text, or its outline, and its shown elements.
    Read { outline: bool },
    /// Say where the element is in the page's viewport — scrolled into view first when `scroll` —
    /// for a proposal's picture; a read's element is kept under a token of its own.
    /// `submit`: the proposal would have Folio submit the element's form — refused for a submit
    /// control before any card (BMI §6, the narrowed contract).
    Locate {
        at: ElementRef,
        scroll: bool,
        submit: bool,
    },
    /// Act on the element.
    Act {
        at: ElementRef,
        action: &'static str,
        text: Option<String>,
        submit: bool,
    },
}

/// **The element an act or a proposal is on**, as the script kept it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ElementRef {
    /// The element a read named: the read's token, the element's name and its fingerprint.
    Read {
        read: String,
        element: String,
        fingerprint: String,
    },
    /// A proposal's element, by the token its locate answered.
    Pin(String),
}

fn string(text: &str) -> JsonValue {
    JsonValue::String(text.to_owned())
}

fn number(count: usize) -> JsonValue {
    JsonValue::Number(count as f64, count.to_string())
}

impl PageToolRequest {
    /// **The request as JSON text**, under `limits`.
    #[must_use]
    pub fn to_json(&self, limits: PageToolLimits) -> String {
        let mut members = vec![(
            "limits".to_owned(),
            JsonValue::Object(vec![
                ("text".to_owned(), number(limits.text)),
                ("label".to_owned(), number(limits.label)),
                ("elements".to_owned(), number(limits.elements)),
                ("outline".to_owned(), number(limits.outline)),
                ("line".to_owned(), number(limits.line)),
                ("nodes".to_owned(), number(limits.nodes)),
                ("address".to_owned(), number(limits.address)),
                ("bytes".to_owned(), number(limits.bytes)),
            ]),
        )];
        let at = |at: &ElementRef, members: &mut Vec<(String, JsonValue)>| match at {
            ElementRef::Read {
                read,
                element,
                fingerprint,
            } => {
                members.push(("read".to_owned(), string(read)));
                members.push(("element".to_owned(), string(element)));
                members.push(("fingerprint".to_owned(), string(fingerprint)));
            }
            ElementRef::Pin(pin) => members.push(("pin".to_owned(), string(pin))),
        };
        match self {
            Self::Read { outline } => {
                members.push(("kind".to_owned(), string("read")));
                members.push((
                    "mode".to_owned(),
                    string(if *outline { "outline" } else { "text" }),
                ));
            }
            Self::Locate {
                at: element,
                scroll,
                submit,
            } => {
                members.push(("kind".to_owned(), string("locate")));
                at(element, &mut members);
                members.push(("scroll".to_owned(), JsonValue::Bool(*scroll)));
                members.push(("submit".to_owned(), JsonValue::Bool(*submit)));
            }
            Self::Act {
                at: element,
                action,
                text,
                submit,
            } => {
                members.push(("kind".to_owned(), string("act")));
                at(element, &mut members);
                members.push(("action".to_owned(), string(action)));
                members.push((
                    "text".to_owned(),
                    text.as_deref().map_or(JsonValue::Null, string),
                ));
                members.push(("submit".to_owned(), JsonValue::Bool(*submit)));
            }
        }
        JsonValue::Object(members).to_string()
    }
}

/// **The script applied to `request`** — one expression, its argument a JSON string literal of
/// the request's text, so nothing in a request is ever read as code.
#[must_use]
pub fn expression(request: &str) -> String {
    format!(
        "({PAGE_TOOLS_SCRIPT})({})",
        JsonValue::String(request.to_owned())
    )
}

/// **One element a read answered.**
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReadElement {
    pub element: String,
    pub role: String,
    pub name: String,
    pub value: Option<String>,
    pub frame: String,
    pub fingerprint: String,
}

/// **What the script answered.**
#[derive(Clone, Debug, PartialEq)]
pub enum PageToolAnswer {
    /// A read: the page's address and title, its text or outline, its shown elements, whether
    /// the script's own bounds cut anything, and the token its elements are kept under.
    Read {
        read: String,
        url: String,
        title: String,
        text: Option<String>,
        outline: Vec<String>,
        elements: Vec<ReadElement>,
        truncated: bool,
    },
    /// Where the element is now, in the page's viewport (CSS pixels): its rectangle and the
    /// viewport's size; its role and name; the token it is kept under for the proposal.
    Located {
        pin: String,
        url: String,
        role: String,
        name: String,
        rect: [f64; 4],
        viewport: [f64; 2],
    },
    /// The act ran; where the page is now.
    Acted { url: String },
    /// Nothing was done: `page_changed` or `no_such_element`.
    Refused { why: String },
}

fn text_of(value: &JsonValue, name: &str) -> Result<String, String> {
    value
        .field(name)
        .and_then(JsonValue::as_str)
        .map(str::to_owned)
        .ok_or_else(|| format!("the page tool's answer has no {name}"))
}

fn numbers<const N: usize>(value: &JsonValue, name: &str) -> Result<[f64; N], String> {
    let Some(JsonValue::Array(items)) = value.field(name) else {
        return Err(format!("the page tool's answer has no {name}"));
    };
    let mut out = [0.0; N];
    if items.len() != N {
        return Err(format!("the page tool's {name} is not {N} numbers"));
    }
    for (slot, item) in out.iter_mut().zip(items) {
        let JsonValue::Number(number, _) = item else {
            return Err(format!("the page tool's {name} is not {N} numbers"));
        };
        *slot = *number;
    }
    Ok(out)
}

impl PageToolAnswer {
    /// **Read the script's answer** — refused unread past [`PAGE_TOOL_ANSWER_CEILING`].
    ///
    /// # Errors
    ///
    /// Why it is not an answer the script gives.
    pub fn parse(text: &str) -> Result<Self, String> {
        if text.len() > PAGE_TOOL_ANSWER_CEILING {
            return Err(format!(
                "the page tool's answer is {} bytes, past {PAGE_TOOL_ANSWER_CEILING}",
                text.len()
            ));
        }
        let value = JsonValue::parse(text)?;
        let kind = text_of(&value, "kind")?;
        let url = text_of(&value, "url")?;
        match kind.as_str() {
            "read" => {
                let Some(JsonValue::Array(listed)) = value.field("elements") else {
                    return Err("the page tool's read has no elements".to_owned());
                };
                let elements = listed
                    .iter()
                    .map(|element| {
                        Ok(ReadElement {
                            element: text_of(element, "element")?,
                            role: text_of(element, "role")?,
                            name: text_of(element, "name")?,
                            value: element
                                .field("value")
                                .and_then(JsonValue::as_str)
                                .map(str::to_owned),
                            frame: text_of(element, "frame")?,
                            fingerprint: text_of(element, "fingerprint")?,
                        })
                    })
                    .collect::<Result<Vec<_>, String>>()?;
                let outline = match value.field("outline") {
                    Some(JsonValue::Array(lines)) => lines
                        .iter()
                        .filter_map(JsonValue::as_str)
                        .map(str::to_owned)
                        .collect(),
                    _ => Vec::new(),
                };
                Ok(Self::Read {
                    read: text_of(&value, "read")?,
                    url,
                    title: text_of(&value, "title")?,
                    text: value
                        .field("text")
                        .and_then(JsonValue::as_str)
                        .map(str::to_owned),
                    outline,
                    elements,
                    truncated: value.field("truncated") == Some(&JsonValue::Bool(true)),
                })
            }
            "located" => Ok(Self::Located {
                pin: text_of(&value, "pin")?,
                url,
                role: text_of(&value, "role")?,
                name: text_of(&value, "name")?,
                rect: numbers(&value, "rect")?,
                viewport: numbers(&value, "viewport")?,
            }),
            "acted" => Ok(Self::Acted { url }),
            "refused" => Ok(Self::Refused {
                why: text_of(&value, "why")?,
            }),
            other => Err(format!("the page tool answered a kind it has not: {other}")),
        }
    }
}

/// **The main frame's id and its document's loader in a `Page.getFrameTree` answer** (WebView2's
/// road to Folio's isolated world): the loader names the document, so the world made for it is
/// asked again while the same document stands — what a read kept there is there for its act —
/// and a new document, a reload of the same address included, has another.
///
/// # Errors
///
/// Why the answer names none.
#[cfg(any(windows, test))]
pub fn main_frame_of(answer: &str) -> Result<(String, String), String> {
    let value = JsonValue::parse(answer)?;
    let frame = value
        .field("frameTree")
        .and_then(|tree| tree.field("frame"))
        .ok_or_else(|| "the page's frame tree names no main frame".to_owned())?;
    let text = |name: &str| {
        frame
            .field(name)
            .and_then(JsonValue::as_str)
            .map(str::to_owned)
            .ok_or_else(|| format!("the page's main frame names no {name}"))
    };
    Ok((text("id")?, text("loaderId")?))
}

/// **`Page.createIsolatedWorld`'s parameters** for `frame`: Folio's world, no universal access.
#[must_use]
#[cfg(any(windows, test))]
pub fn isolated_world_parameters(frame: &str) -> String {
    JsonValue::Object(vec![
        ("frameId".to_owned(), string(frame)),
        ("worldName".to_owned(), string(PAGE_TOOLS_WORLD)),
        ("grantUniveralAccess".to_owned(), JsonValue::Bool(false)),
    ])
    .to_string()
}

/// **The execution context `Page.createIsolatedWorld` answered.**
///
/// # Errors
///
/// Why the answer names none.
#[cfg(any(windows, test))]
pub fn isolated_context_of(answer: &str) -> Result<u64, String> {
    JsonValue::parse(answer)?
        .field("executionContextId")
        .and_then(JsonValue::as_u64)
        .ok_or_else(|| "the isolated world was not made".to_owned())
}

/// **`Runtime.evaluate`'s parameters**: `expression` in context `context`, its value returned.
#[must_use]
#[cfg(any(windows, test))]
pub fn evaluate_parameters(expression: &str, context: u64) -> String {
    JsonValue::Object(vec![
        ("expression".to_owned(), string(expression)),
        (
            "contextId".to_owned(),
            JsonValue::Number(context as f64, context.to_string()),
        ),
        ("returnByValue".to_owned(), JsonValue::Bool(true)),
        ("awaitPromise".to_owned(), JsonValue::Bool(false)),
    ])
    .to_string()
}

/// **The string `Runtime.evaluate` answered**, or that the script threw.
///
/// # Errors
///
/// That it threw, or why the answer holds no string.
#[cfg(any(windows, test))]
pub fn evaluated_string(answer: &str) -> Result<String, String> {
    // The script's answer is a JSON string inside this one, each of its quotes and backslashes
    // escaped again: twice the ceiling, and a little, is the most a lawful answer takes here; the
    // ceiling itself is [`PageToolAnswer::parse`]'s, on the string within.
    if answer.len() > 2 * PAGE_TOOL_ANSWER_CEILING + 4096 {
        return Err(format!(
            "the page tool's answer is {} bytes, past {PAGE_TOOL_ANSWER_CEILING}",
            answer.len()
        ));
    }
    let value = JsonValue::parse(answer)?;
    // What the exception says is not repeated: it may carry the page's own text, and this
    // sentence reaches an agent outside the untrusted envelope.
    if value.field("exceptionDetails").is_some() {
        return Err("the page tool's script threw an exception".to_owned());
    }
    value
        .field("result")
        .and_then(|result| result.field("value"))
        .and_then(JsonValue::as_str)
        .map(str::to_owned)
        .ok_or_else(|| "the page tool's script answered no string".to_owned())
}

#[cfg(test)]
#[path = "page_tools_tests.rs"]
mod tests;
