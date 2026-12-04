//! `grants.json` — **the *Always allow* answers the person gave** (0.5.0 T-05-CARD; C5,
//! `docs/plans/design/folio-mcp-and-connectors-2026-11-30.md` §5).
//!
//! One row per answer, keyed as Q35 ruled (2026-11-30): the agent program as its hook recognised
//! it, its canonical configuration root, a typed resource id and the operation class; with them
//! the resource's **generation** the answer was given under and when it was given. No secret is in
//! it: the resource id is Folio's own (a tier's name, a UUID Folio minted, a server id), never an
//! address, a label, an ICS address or a password.
//!
//! **A record of a kind this build does not know refuses the file.** Every row is read strictly:
//! an unknown resource kind, an unknown operation class, a missing generation or a key of a row's
//! own the build has no name for fails the read, and the file is kept beside itself as every
//! refused document here is and stands for no grant at all — the card is asked again — until it is
//! fixed (the note's §5, *`grants.json` is written safely*). Only the document's own top level
//! carries keys it does not know, as every document here does, so a newer build's addition
//! survives a round trip through this one.
//!
//! **One row per key.** Two rows under one key — the same program, root, resource and class, of
//! the same generation or of two — are an ambiguity no reader may settle by picking one, so a file
//! holding them is refused whole as a damaged one is (0.5.0 T-05-CARD fix round, 2026-12-04). Every
//! table Folio holds therefore has at most one row per key: the lookup, the merge and the saved
//! state all meet that one row.
//!
//! One writer, `bt-app`'s grant records (`grant_records::GrantStore`), on the storage worker.

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Map, Value};

/// The schema version this build writes.
pub const GRANTS_SCHEMA_VERSION: u32 = 1;

/// `grants.json` —
/// `{ "schema_version": 1, "grants": [{ "program": "codex", "root": "…", "resource": { "kind":
/// "mail", "id": "…" }, "generation": 3, "operation": "write", "granted_at": 1764806400 }] }`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GrantsV1 {
    pub schema_version: u32,
    /// The answers, in the order they were given, one per key.
    #[serde(default, deserialize_with = "one_grant_per_key")]
    pub grants: Vec<GrantRecordV1>,
    /// Top-level keys this build has no name for, kept so that a file written by a newer build
    /// survives a round trip through this one.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Default for GrantsV1 {
    fn default() -> Self {
        Self {
            schema_version: GRANTS_SCHEMA_VERSION,
            grants: Vec::new(),
            extra: Map::new(),
        }
    }
}

/// **One *Always allow***: its key, the generation it was given under, and when.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GrantRecordV1 {
    /// The agent program, as its hook's line recognised it (the vendor family).
    pub program: String,
    /// Its configuration root, as the root resolver spelled it.
    pub root: String,
    pub resource: GrantResourceV1,
    /// The resource's generation the answer was given under: a row of another generation stands
    /// for nothing. Required: a row without one is a row of a kind this build does not know.
    pub generation: u64,
    pub operation: GrantOperationV1,
    /// When the answer was given, in seconds since 1970 (UTC).
    pub granted_at: u64,
}

/// **A typed resource id**: its kind and Folio's id for it.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GrantResourceV1 {
    pub kind: GrantResourceKindV1,
    pub id: String,
}

/// The kinds of resource a grant may name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GrantResourceKindV1 {
    Tier,
    Profile,
    Mail,
    Calendar,
    Server,
}

/// The operation class a grant covers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GrantOperationV1 {
    Read,
    Operate,
    Write,
}

/// **The rows, refused when two share a key** — see the module header's *One row per key*.
fn one_grant_per_key<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<GrantRecordV1>, D::Error> {
    let rows = Vec::<GrantRecordV1>::deserialize(deserializer)?;
    for (at, row) in rows.iter().enumerate() {
        if rows[..at].iter().any(|earlier| earlier.key() == row.key()) {
            return Err(serde::de::Error::custom(format!(
                "two grants share one key (program {}, resource {:?}:{}, {:?})",
                row.program, row.resource.kind, row.resource.id, row.operation
            )));
        }
    }
    Ok(rows)
}

impl GrantRecordV1 {
    /// **The row's key** — program, root, resource and class — the identity two rows are one
    /// answer by.
    #[must_use]
    pub fn key(&self) -> (&str, &str, &GrantResourceV1, GrantOperationV1) {
        (&self.program, &self.root, &self.resource, self.operation)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ReadReport, parse_grants, read_grants, write_grants_atomic};

    fn record(generation: u64) -> GrantRecordV1 {
        GrantRecordV1 {
            program: "codex".to_owned(),
            root: "C:/Users/someone/.codex".to_owned(),
            resource: GrantResourceV1 {
                kind: GrantResourceKindV1::Mail,
                id: "6f1c0d2e".to_owned(),
            },
            generation,
            operation: GrantOperationV1::Write,
            granted_at: 1_764_806_400,
        }
    }

    /// **What is written reads back whole**, a newer build's top-level key carried through, and no
    /// file is no grant.
    #[test]
    fn the_grants_survive_the_file() {
        let dir = bt_testpath::temp_path("bt-persist-grants");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("grants.json");
        let (missing, report) = read_grants(&path);
        assert_eq!(report, ReadReport::NotFound);
        assert_eq!(missing, GrantsV1::default());

        let mut grants = GrantsV1::default();
        grants.grants.push(record(3));
        grants
            .extra
            .insert("from_a_newer_build".to_owned(), Value::Bool(true));
        write_grants_atomic(&path, &grants).unwrap();
        let (read, report) = read_grants(&path);
        assert_eq!(report, ReadReport::Loaded);
        assert_eq!(read, grants);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// RED (plant 4) — **a grant is written with its generation, and a row without one is a row of
    /// a kind this build does not know**: the bytes carry `generation`, and a file whose row lacks
    /// it — or names an operation or a resource kind this build has no name for, or a key of the
    /// row's own — is refused whole rather than read as a grant of every generation.
    ///
    /// MUTATION: give `GrantRecordV1::generation` `#[serde(skip_serializing, default)]` (a grant
    /// written without its generation): the bytes lack it and the generation-less row parses.
    #[test]
    fn a_grant_carries_its_generation_and_an_unknown_record_refuses_the_file() {
        let mut grants = GrantsV1::default();
        grants.grants.push(record(7));
        let bytes = crate::serialize_grants(&grants).unwrap();
        let written: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(written["grants"][0]["generation"], Value::from(7));
        assert_eq!(parse_grants(&bytes).unwrap(), grants);

        let row = |inside: &str| {
            format!(
                r#"{{"schema_version": 1, "grants": [{{"program": "codex", "root": "r",
                "resource": {{"kind": "mail", "id": "6f1c"}}, {inside}}}]}}"#
            )
        };
        for unknown in [
            r#""operation": "write", "granted_at": 1"#,
            r#""generation": 1, "operation": "post", "granted_at": 1"#,
            r#""generation": 1, "operation": "write", "granted_at": 1, "label": "Work""#,
        ] {
            assert!(
                parse_grants(row(unknown).as_bytes()).is_err(),
                "refused: {unknown}"
            );
        }
        let other_kind = r#"{"schema_version": 1, "grants": [{"program": "codex", "root": "r",
            "resource": {"kind": "wallet", "id": "6f1c"}, "generation": 1, "operation": "read",
            "granted_at": 1}]}"#;
        assert!(parse_grants(other_kind.as_bytes()).is_err());
    }

    /// **Two rows under one key refuse the file** (the fix round's duplicate-key rule): the same
    /// key twice, of one generation or of two, is an ambiguity no reader settles by picking one;
    /// rows that differ in any part of the key are two grants and read.
    #[test]
    fn two_rows_under_one_key_refuse_the_file() {
        let file = |rows: Vec<GrantRecordV1>| {
            crate::serialize_grants(&GrantsV1 {
                grants: rows,
                ..GrantsV1::default()
            })
            .unwrap()
        };
        for twice in [vec![record(3), record(3)], vec![record(3), record(4)]] {
            assert!(
                parse_grants(&file(twice.clone())).is_err(),
                "refused: generations {:?}",
                twice.iter().map(|row| row.generation).collect::<Vec<_>>()
            );
        }
        let mut read = record(3);
        read.operation = GrantOperationV1::Read;
        let mut other_root = record(3);
        other_root.root = "C:/Users/someone/.codex-work".to_owned();
        let distinct = vec![record(3), read, other_root];
        assert_eq!(
            parse_grants(&file(distinct.clone())).unwrap().grants,
            distinct
        );
    }
}
