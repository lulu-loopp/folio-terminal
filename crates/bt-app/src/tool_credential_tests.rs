//! T2's adapter half: the tool credential minted per tool-enabled child, laid into its environment
//! as the reservation's own names, held by the registry as its verifier only, and refused once its
//! child is replaced; the attention capability is never one.

use std::ffi::OsString;

use bt_workbench::session::{
    AttentionCap, ChildLanding, ChildProgram, ChildPurpose, Reservation, SessionId, ToolCap,
};

use super::*;
use crate::test_support::fixture_registry;
use crate::{LeafId, SeatId, SessionRegistry, TabId};

const PIPE: &str = r"\\.\pipe\folio-tool-test";

fn tool_test_pane() -> LeafId {
    LeafId {
        tab: TabId(1),
        seat: SeatId(1),
    }
}

/// A session of `registry` with a child reserved from `credentials`.
fn reserve_tool_child(
    registry: &mut SessionRegistry,
    session: Option<SessionId>,
    credentials: &ChildCredentials,
) -> Reservation {
    let session = session.unwrap_or_else(|| {
        registry
            .create(bt_platform::attention_pipe::unguessable_bits())
            .expect("fresh")
    });
    registry
        .reserve_child(
            session,
            ChildPurpose::Spawn,
            credentials.fresh,
            ChildProgram::Shell,
            None,
        )
        .expect("reserved")
}

fn told_variable(variables: &bt_pty::PaneVariables, name: &str) -> Option<Option<OsString>> {
    variables
        .iter()
        .find(|(said, _)| said == name)
        .map(|(_, value)| value.clone())
}

/// **A tool-enabled child is told its credential and the pipe**, and the credential it is told
/// resolves — through its digest — to that child; the registry is never handed the raw value.
#[test]
fn a_tool_enabled_child_is_told_a_credential_its_registry_resolves() {
    let mut registry = fixture_registry();
    let credentials = mint_child_credentials(Some(PIPE));
    let token = reserve_tool_child(&mut registry, None, &credentials);
    let variables = crate::child_pane_environment(
        None,
        tool_test_pane(),
        &registry,
        &token,
        credentials.told_tool.as_ref(),
    );
    let said = told_variable(&variables, TOOL_CAP_VARIABLE)
        .flatten()
        .expect("the credential is said");
    assert_eq!(
        told_variable(&variables, TOOL_PIPE_VARIABLE),
        Some(Some(OsString::from(PIPE))),
        "the pipe beside it, whatever the attention endpoint is"
    );
    let credential = ToolCap::parse(said.to_str().expect("hex")).expect("its spelling");
    let resolved = registry
        .by_tool(verifier_of(credential))
        .expect("the told credential names its child");
    assert_eq!(resolved.incarnation, token.incarnation());
    assert_eq!(
        credentials.fresh.tool,
        Some(verifier_of(credential)),
        "the registry got the verifier, not the credential"
    );
    let _ = registry.abort_child(token);
}

/// **Without an endpoint both names are taken off** — never one without the other — so a copy a
/// profile or the account carries cannot reach the child; and no tool credential is minted.
#[test]
fn without_a_tool_endpoint_both_names_are_taken_off() {
    let mut registry = fixture_registry();
    let credentials = mint_child_credentials(None);
    assert_eq!(credentials.fresh.tool, None);
    let token = reserve_tool_child(&mut registry, None, &credentials);
    let variables = crate::child_pane_environment(
        None,
        tool_test_pane(),
        &registry,
        &token,
        credentials.told_tool.as_ref(),
    );
    assert_eq!(told_variable(&variables, TOOL_CAP_VARIABLE), Some(None));
    assert_eq!(told_variable(&variables, TOOL_PIPE_VARIABLE), Some(None));
    let _ = registry.abort_child(token);
}

/// **The attention capability is no tool credential** (plant T2-A's witness): the child's
/// `FOLIO_ATTENTION` bits, presented as a tool credential, name nothing.
#[test]
fn the_attention_capability_presented_as_a_tool_credential_names_nothing() {
    let mut registry = fixture_registry();
    let credentials = mint_child_credentials(Some(PIPE));
    let token = reserve_tool_child(&mut registry, None, &credentials);
    let attention: AttentionCap = registry.attention_of(&token).expect("minted");
    let as_tool = ToolCap::parse(&attention.to_string()).expect("same spelling");
    assert_eq!(registry.by_tool(verifier_of(as_tool)), None);
    let _ = registry.abort_child(token);
}

/// **A credential is not reused after a restart** (plant T2-B's witness): the successor is minted
/// its own, and once it lands the predecessor's names nothing.
#[test]
fn a_restart_mints_a_new_credential_and_refuses_the_old() {
    let mut registry = fixture_registry();
    let first = mint_child_credentials(Some(PIPE));
    let token = reserve_tool_child(&mut registry, None, &first);
    let session = token.session();
    registry
        .commit_child(token, ChildLanding::Running)
        .expect("committed");
    let second = mint_child_credentials(Some(PIPE));
    assert_ne!(first.fresh.tool, second.fresh.tool);
    let token = reserve_tool_child(&mut registry, Some(session), &second);
    registry
        .commit_child(token, ChildLanding::Running)
        .expect("committed");
    assert_eq!(
        registry.by_tool(first.fresh.tool.expect("minted")),
        None,
        "the predecessor's"
    );
    assert!(
        registry
            .by_tool(second.fresh.tool.expect("minted"))
            .is_some()
    );
}

/// **No secret in a log line**: a credential's `Debug`, and its holder's, name no bit of it.
#[test]
fn a_credential_debug_names_none_of_its_bits() {
    let credentials = mint_child_credentials(Some(PIPE));
    let told = credentials.told_tool.as_ref().expect("minted");
    let spelled = told.credential.to_string();
    let shown = format!("{credentials:?}");
    assert!(!shown.contains(&spelled), "{shown}");
    assert!(shown.contains("ToolCap(..)"));
}
