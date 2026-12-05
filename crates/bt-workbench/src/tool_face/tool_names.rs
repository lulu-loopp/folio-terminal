//! **One namespace, collision-proof** (C6 finding 10; MCN §3, "one namespace"): every tool an
//! agent sees through Folio has one name in one list, by this grammar.
//!
//! - **Folio's own tools and a built-in connector's are plain** ([`is_plain_name`]): lowercase
//!   ASCII letters, digits and single underscores, starting with a letter — `pane_list`,
//!   `mail_search`. None ever contains two underscores in a row.
//! - **A hosted server's id** ([`ServerId`]) uses only lowercase ASCII letters, digits and single
//!   hyphens, starts with a letter, is at most [`SERVER_ID_LIMIT`] characters, and contains no
//!   underscore at all. Its tools are exported as `<server id>__<tool name>` ([`hosted_name`]).
//!   Because the id has no underscore, **the first `__` of an exported name always ends the id**
//!   ([`split_hosted`]), whatever the tool's own name holds: server `a` with tool `b__c` is
//!   `a__b__c`, and no server can be called `a__b`. Folio's names contain no `__`, so the sets
//!   never meet.
//! - **An exported name that fails the client-facing rules** ([`EXPORTED_NAME_LIMIT`], the
//!   character set) **or equals one already in the list without case is not exported** — a later
//!   entry never overwrites an earlier route ([`ToolNamespace::add_hosted`]).
//!
//! The list of routes is stored explicitly ([`ToolNamespace`]) and checked whole as it is built.

use super::{FolioVerb, ToolClass};
use crate::grant::Generation;

/// **The longest hosted server id**, in characters.
pub const SERVER_ID_LIMIT: usize = 32;

/// **The longest exported tool name**, in characters — pinned at this ticket against the clients
/// T6 registers with: both hand an MCP tool to a model API whose tool names are at most 64
/// characters of `[A-Za-z0-9_-]` (the Anthropic and `OpenAI` function-name bound), and Claude
/// Code prefixes each with `mcp__folio__` (12 characters) before it does. Stated from the vendors'
/// pages, not measured.
pub const EXPORTED_NAME_LIMIT: usize = 52;

/// **Whether `name` is a plain name** (Folio's own and a built-in connector's): lowercase ASCII
/// letters, digits and single underscores, starting with a letter, not ending in an underscore,
/// at most [`EXPORTED_NAME_LIMIT`] characters. A plain name never holds `__`.
#[must_use]
pub fn is_plain_name(name: &str) -> bool {
    name.len() <= EXPORTED_NAME_LIMIT
        && name.starts_with(|first: char| first.is_ascii_lowercase())
        && !name.ends_with('_')
        && !name.contains("__")
        && name
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
}

/// **A hosted server's id**, chosen when it is added in Settings: lowercase ASCII letters, digits
/// and single hyphens, starting with a letter, at most [`SERVER_ID_LIMIT`] characters, and never an
/// underscore. Renaming one is removing the server and adding another.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct ServerId(String);

impl ServerId {
    /// The id `text` spells, or nothing when it breaks the grammar.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        (text.len() <= SERVER_ID_LIMIT
            && text.starts_with(|first: char| first.is_ascii_lowercase())
            && !text.ends_with('-')
            && !text.contains("--")
            && text
                .bytes()
                .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-'))
        .then(|| Self(text.to_owned()))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// **Why a hosted tool is not exported** — Settings says which and why.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NotExported {
    /// The exported name holds a character the clients refuse.
    Characters,
    /// The exported name is longer than [`EXPORTED_NAME_LIMIT`].
    TooLong,
    /// The exported name equals one already in the list, compared without case.
    Duplicate,
    /// An act (*operate*) of a hosted server, while 0.5.0 offers hosted servers' reads only (the
    /// owner's packet Q8: the hosted click-and-type road is gone).
    ActsNotOffered,
}

/// **`<server>__<tool>`**, or why it cannot be exported on its own: its characters or its length.
/// (A duplicate is the list's to find, [`ToolNamespace::add_hosted`].)
pub fn hosted_name(server: &ServerId, tool: &str) -> Result<String, NotExported> {
    let name = format!("{}__{tool}", server.0);
    if !name
        .bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-')
    {
        return Err(NotExported::Characters);
    }
    if name.len() > EXPORTED_NAME_LIMIT {
        return Err(NotExported::TooLong);
    }
    Ok(name)
}

/// **An exported name split at its first `__`**: the server id and the tool's own name, or nothing
/// for a name that holds no `__` (one of Folio's) or whose part before it is no server id.
#[must_use]
pub fn split_hosted(name: &str) -> Option<(ServerId, &str)> {
    let (server, tool) = name.split_once("__")?;
    Some((ServerId::parse(server)?, tool))
}

/// **Where a call by an exported name goes.**
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ToolRoute {
    /// One of Folio's own verbs.
    Folio(FolioVerb),
    /// Tool `tool` of hosted server `server`, by the name the server gave it, with the class Folio
    /// gave it and the generation of what stood behind the server when it was published.
    Hosted {
        server: ServerId,
        tool: String,
        class: ToolClass,
        generation: Generation,
    },
}

/// **The exported name → route map**, built in order and checked as it grows: Folio's own verbs
/// first, then each hosted tool that passes the rules. A name is never routed twice.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ToolNamespace {
    routes: Vec<(String, ToolRoute)>,
}

impl Default for ToolNamespace {
    fn default() -> Self {
        Self::new()
    }
}

impl ToolNamespace {
    /// **Folio's own verbs**, each under its plain name.
    #[must_use]
    pub fn new() -> Self {
        Self {
            routes: FolioVerb::ALL
                .iter()
                .map(|verb| (verb.spec().name.to_owned(), ToolRoute::Folio(*verb)))
                .collect(),
        }
    }

    /// **Export tool `tool` of hosted server `server`**, of class `class`, or say why it is not
    /// exported: a later entry never overwrites an earlier route.
    pub fn add_hosted(
        &mut self,
        server: &ServerId,
        tool: &str,
        class: ToolClass,
        generation: Generation,
    ) -> Result<String, NotExported> {
        let name = hosted_name(server, tool)?;
        if self
            .routes
            .iter()
            .any(|(held, _)| held.eq_ignore_ascii_case(&name))
        {
            return Err(NotExported::Duplicate);
        }
        self.routes.push((
            name.clone(),
            ToolRoute::Hosted {
                server: server.clone(),
                tool: tool.to_owned(),
                class,
                generation,
            },
        ));
        Ok(name)
    }

    /// **The route of an exported name**, exactly as spelled, or nothing.
    #[must_use]
    pub fn route(&self, name: &str) -> Option<&ToolRoute> {
        self.routes
            .iter()
            .find(|(held, _)| held == name)
            .map(|(_, route)| route)
    }

    /// **Every routed name**, in the list's order — Folio's verbs, the ones `tools/list` leaves out
    /// included, then the hosted tools.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.routes.iter().map(|(name, _)| name.as_str())
    }
}

#[cfg(test)]
mod tests;
