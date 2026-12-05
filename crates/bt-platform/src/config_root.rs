//! **An agent's configuration root, resolved through the file system** (0.5.0 T-05-GRANT-DOOR;
//! the Folio-MCP note's §5, *the canonical root*, C5 finding 7): the second half of a grant's key.
//!
//! The folder the run's hook named is opened and asked for its final path — on Windows the
//! system's final path for the opened handle (`std::fs::canonicalize`: `GetFinalPathNameByHandleW`),
//! on macOS `realpath` — so links, junctions and a `subst` drive resolve to their target, and the
//! `\\?\` and `\\?\UNC\` spellings and trailing separators fold to one form. Case is folded only
//! where the folder's own file system folds it, and by that file system: the final path spells
//! each component as it is stored, so two spellings the file system takes for one folder resolve
//! to one root, and on a case-sensitive folder or volume they stay two. Aliases of one resolved
//! root share a key; two resolved roots never do.
//!
//! **Fallible, never a guess**: a spelling that is not absolute, a folder that is missing or not
//! a folder, one that cannot be opened, or a final path that is not Unicode is no root — it
//! matches no grant and creates none. Unlike [`crate::instance::canonical_path`], nothing is put
//! back lexically on a failure. The root is resolved again at admission, so a folder retargeted
//! while a card waits refuses the call.

use std::path::{Path, PathBuf};

/// **The configuration root `spelled` resolves to**, as the grant's key spells it; `None` when it
/// cannot be resolved (the module's note). `final_folder` is the file system's answer for an
/// absolute spelling: the folder's final path — `std::fs::canonicalize` — or `None` when it is
/// missing, not a folder (`std::fs::metadata(..).is_dir()` on the final path), or cannot be
/// opened. It touches the file system, so its caller asks it on a worker (the tool host, ticket
/// 24, which gives it its door); what is decided here touches nothing.
#[must_use]
pub fn resolve_config_root(
    spelled: &Path,
    final_folder: impl FnOnce(&Path) -> Option<PathBuf>,
) -> Option<String> {
    if !spelled.is_absolute() {
        return None;
    }
    // Unicode first: the prefix is taken off a string, and a lossy reading of a final path (an
    // unpaired surrogate read as U+FFFD) would name another folder's root.
    let real = final_folder(spelled)?.into_os_string().into_string().ok()?;
    crate::handoff::strip_verbatim_prefix(Path::new(&real))
        .into_os_string()
        .into_string()
        .ok()
}

#[cfg(test)]
#[path = "config_root_tests.rs"]
mod config_root_tests;
