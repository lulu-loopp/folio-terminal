//! **`mcp-servers.json`, read: the hosted servers Settings ▸ Agents lists** (0.5.0
//! T-05-AGENTS-PAGE, V9b; `docs/plans/design/folio-mcp-and-connectors-2026-11-30.md` §6.3, §5).
//!
//! The list of the third-party MCP servers Folio hosts is ticket 28's (T-05-HOSTED-SERVERS): it
//! writes the file and starts the servers. This module holds the file's v1 shape — the one the
//! coordinator ruled 28 writes (2026-12-05, ticket 26's §1 Q3) — and its reader, which the
//! carry pass's MCP member runs on its worker whenever Settings ▸ Agents is visited. Nothing here
//! writes; a server is trusted or not as the file says.
//!
//! Per server: its id (§3's grammar), the name the page lists, the generation a grant is given
//! under (§5), the command, its arguments, working folder and plain environment values, the
//! **names** of its secret values (the values are in the system's secret store), whether one
//! instance is shared, which agent programs see it, whether the person trusts it (its tools'
//! `readOnlyHint` counts only then) and whether it is marked as a social site's (every tool asked
//! every time).

use std::collections::BTreeMap;
use std::io;
use std::path::Path;

use serde::Deserialize;

/// The name the list wears in the data folder.
pub(crate) const HOSTED_SERVERS_FILE: &str = "mcp-servers.json";

/// The one version this build reads.
const HOSTED_SERVERS_VERSION: u32 = 1;

/// **`mcp-servers.json` at version 1**, read strictly: a key this build does not know refuses the
/// file whole.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub(crate) struct HostedServersRecord {
    pub(crate) version: u32,
    pub(crate) servers: Vec<HostedServerRecord>,
}

/// **One hosted server.**
#[allow(
    dead_code,
    reason = "T-05-HOSTED-SERVERS until 2027-01-31: the host (ticket 28) starts a server from its command, arguments, folder, values and secret names; the page reads its id, name and trust"
)]
#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub(crate) struct HostedServerRecord {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) generation: u64,
    pub(crate) command: String,
    #[serde(default)]
    pub(crate) args: Vec<String>,
    #[serde(default)]
    pub(crate) cwd: Option<String>,
    #[serde(default)]
    pub(crate) env: BTreeMap<String, String>,
    #[serde(default)]
    pub(crate) secret_names: Vec<String>,
    #[serde(default)]
    pub(crate) shared: bool,
    #[serde(default)]
    pub(crate) agents: Vec<String>,
    #[serde(default)]
    pub(crate) trusted: bool,
    #[serde(default)]
    pub(crate) social: bool,
}

/// **One server as Settings ▸ Agents lists it**: its id (what a grant's `server:` names), its name
/// and whether it is trusted. No command, value or secret name leaves the reader.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct HostedServerLine {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) trusted: bool,
}

/// **What a read of the list found.**
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum HostedServersRead {
    /// The servers, in the file's order; none when there is no file.
    Listed(Vec<HostedServerLine>),
    /// A file that would not read at this version: the page says so and lists nothing.
    Unreadable,
}

impl Default for HostedServersRead {
    fn default() -> Self {
        Self::Listed(Vec::new())
    }
}

/// **Read `mcp-servers.json` in `data`**: no file is no server; a file that does not read as v1,
/// or of another version, is [`HostedServersRead::Unreadable`].
pub(crate) fn read_hosted_servers(data: &Path) -> HostedServersRead {
    let path = data.join(HOSTED_SERVERS_FILE);
    match bt_platform::file_reads::read(bt_platform::file_reads::Lane::Settings, &path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => HostedServersRead::default(),
        Err(_) => HostedServersRead::Unreadable,
        Ok(bytes) => match serde_json::from_slice::<HostedServersRecord>(&bytes) {
            Ok(record) if record.version == HOSTED_SERVERS_VERSION => HostedServersRead::Listed(
                record
                    .servers
                    .into_iter()
                    .map(|server| HostedServerLine {
                        id: server.id,
                        name: server.name,
                        trusted: server.trusted,
                    })
                    .collect(),
            ),
            Ok(_) | Err(_) => HostedServersRead::Unreadable,
        },
    }
}
