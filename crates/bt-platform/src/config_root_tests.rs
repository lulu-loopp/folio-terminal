//! The configuration root's resolver (0.5.0 T-05-GRANT-DOOR): aliases of one folder share a root,
//! two folders never do, case is folded only where the file system folds it, and what cannot be
//! resolved is no root.

use std::path::{Path, PathBuf};

use super::*;

/// The file system's answer, as the tool host gives it: the folder's final path, or `None` for
/// what is not a folder.
fn final_folder(spelled: &Path) -> Option<PathBuf> {
    let real = std::fs::canonicalize(spelled).ok()?;
    std::fs::metadata(&real).ok()?.is_dir().then_some(real)
}

/// The roots `spellings` resolve to, in order.
fn resolved(spellings: Vec<PathBuf>) -> Vec<Option<String>> {
    spellings
        .iter()
        .map(|spelled| resolve_config_root(spelled, final_folder))
        .collect()
}

/// A fresh folder for `case`, with nothing in it.
fn scratch(case: &str) -> PathBuf {
    let base = bt_testpath::temp_path(case);
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).expect("a scratch folder");
    base
}

/// `link`, a link to the folder `target`: a directory junction on Windows (no privilege needed), a
/// symbolic link elsewhere.
fn link_folder(link: &Path, target: &Path) {
    #[cfg(windows)]
    {
        let made = bt_pty::test_shell::Hygiene::new()
            .command(r"C:\Windows\System32\cmd.exe", crate::quiet_command)
            .args(["/C", "mklink", "/J"])
            .arg(link)
            .arg(target)
            .output()
            .expect("cmd runs");
        assert!(
            made.status.success(),
            "a junction needs no privilege: {}",
            String::from_utf8_lossy(&made.stderr)
        );
    }
    #[cfg(unix)]
    std::os::unix::fs::symlink(target, link).expect("a symbolic link");
}

/// **A link to a folder is the folder's root**, and so is the folder spelled with a trailing
/// separator; a second folder beside it is another root.
#[test]
fn a_link_and_a_trailing_separator_resolve_to_the_folders_root_and_two_folders_stay_two() {
    let base = scratch("bt-platform-config-root-alias");
    let folder = base.join("claude");
    let other = base.join("codex");
    std::fs::create_dir_all(&folder).expect("the root");
    std::fs::create_dir_all(&other).expect("another root");
    let link = base.join("link");
    link_folder(&link, &folder);
    let mut trailing = folder.clone().into_os_string();
    trailing.push(std::path::MAIN_SEPARATOR_STR);
    let roots = resolved(vec![
        folder.clone(),
        link.clone(),
        PathBuf::from(trailing),
        other,
    ]);
    let root = roots[0].clone().expect("the folder resolves");
    assert!(Path::new(&root).is_absolute(), "{root}");
    assert!(!root.starts_with(r"\?\"), "the plain spelling: {root}");
    assert_eq!(
        roots[1].as_deref(),
        Some(root.as_str()),
        "the link is the folder"
    );
    assert_eq!(
        roots[2].as_deref(),
        Some(root.as_str()),
        "the separator folds"
    );
    let second = roots[3].clone().expect("the other folder resolves");
    assert_ne!(second, root, "two folders are two roots");
    #[cfg(windows)]
    std::fs::remove_dir(&link).expect("the junction itself");
    #[cfg(unix)]
    std::fs::remove_file(&link).expect("the link itself");
    let _ = std::fs::remove_dir_all(&base);
}

/// **Case is folded where the file system folds it, and only there**: when the folder answers to
/// its name in other letters, both spellings resolve to the one root, spelled as the folder is
/// stored; where it does not, the other spelling names nothing and is no root.
#[test]
fn case_is_folded_only_where_the_file_system_folds_it() {
    let base = scratch("bt-platform-config-root-case");
    let folder = base.join("DotClaude");
    std::fs::create_dir_all(&folder).expect("the root");
    let lower = base.join("dotclaude");
    let folds = std::fs::metadata(&lower).is_ok();
    let roots = resolved(vec![folder, lower]);
    let root = roots[0].clone().expect("the folder resolves");
    assert!(root.ends_with("DotClaude"), "spelled as stored: {root}");
    if folds {
        assert_eq!(
            roots[1].as_deref(),
            Some(root.as_str()),
            "one folder, one root"
        );
    } else {
        assert_eq!(roots[1], None, "a case-sensitive folder: no such folder");
    }
    let _ = std::fs::remove_dir_all(&base);
}

/// **What cannot be resolved is no root**: a missing folder, a file, a relative spelling, and an
/// empty one — nothing is put back lexically.
#[test]
fn a_missing_folder_a_file_or_a_relative_spelling_is_no_root() {
    let base = scratch("bt-platform-config-root-none");
    let file = base.join("settings.json");
    std::fs::write(&file, b"{}").expect("a file");
    let roots = resolved(vec![
        base.join("missing"),
        base.join("missing").join("below"),
        file,
        PathBuf::from("relative-root"),
        PathBuf::new(),
    ]);
    assert_eq!(roots, vec![None; 5]);
    let _ = std::fs::remove_dir_all(&base);
}

/// **The verbatim spelling of a folder is the folder's root** (Windows: `\?\C:\…` and `C:\…`
/// fold to one form).
#[cfg(windows)]
#[test]
fn a_verbatim_spelling_resolves_to_the_plain_root() {
    let base = scratch("bt-platform-config-root-verbatim");
    let root = resolved(vec![base.clone()])[0]
        .clone()
        .expect("the folder resolves");
    // Verbatim spellings are taken literally (no `/` or `.` folded), so the verbatim twin is built
    // on the plain root, as the system itself would spell it.
    let verbatim = PathBuf::from(format!(r"\\?\{root}"));
    let roots = resolved(vec![verbatim]);
    assert_eq!(roots[0].as_deref(), Some(root.as_str()));
    let _ = std::fs::remove_dir_all(&base);
}

/// **A root nested in another is its own root** (exact equality, never an ancestor's): the folder
/// and a folder inside it resolve to two roots, neither a prefix that stands for the other.
#[test]
fn a_root_nested_in_another_is_another_root() {
    let base = scratch("bt-platform-config-root-nested");
    let outer = base.join("agent");
    let inner = outer.join("profiles").join("work");
    std::fs::create_dir_all(&inner).expect("the nested root");
    let roots = resolved(vec![outer, inner]);
    let outer = roots[0].clone().expect("the outer root");
    let inner = roots[1].clone().expect("the inner root");
    assert_ne!(outer, inner);
    assert!(inner.starts_with(&outer), "{inner} lies in {outer}");
    let _ = std::fs::remove_dir_all(&base);
}

/// **A link retargeted is resolved to its new target**: the root a link names is what it points
/// at when it is resolved, so the spelling that named one folder's root names the other's after
/// the link moved — and the two roots stay two.
#[test]
fn a_link_retargeted_resolves_to_its_new_target() {
    let base = scratch("bt-platform-config-root-retarget");
    let first = base.join("first");
    let second = base.join("second");
    std::fs::create_dir_all(&first).expect("one folder");
    std::fs::create_dir_all(&second).expect("another folder");
    let link = base.join("link");
    link_folder(&link, &first);
    let before = resolved(vec![link.clone(), first.clone()]);
    assert_eq!(before[0], before[1], "the link names the first folder");
    #[cfg(windows)]
    std::fs::remove_dir(&link).expect("the junction itself");
    #[cfg(unix)]
    std::fs::remove_file(&link).expect("the link itself");
    link_folder(&link, &second);
    let after = resolved(vec![link.clone(), second]);
    assert_eq!(after[0], after[1], "the link names the second folder now");
    assert_ne!(after[0], before[0], "two folders, two roots");
    #[cfg(windows)]
    std::fs::remove_dir(&link).expect("the junction itself");
    #[cfg(unix)]
    std::fs::remove_file(&link).expect("the link itself");
    let _ = std::fs::remove_dir_all(&base);
}

/// **A final path that is not Unicode is no root** (Windows: an unpaired UTF-16 surrogate), and
/// never the root of the folder whose name holds U+FFFD where the surrogate stood — read before
/// the verbatim prefix is taken off, so no lossy reading can merge the two. No file system: the
/// answer is the file system's as the host would hand it.
#[cfg(windows)]
#[test]
fn a_final_path_that_is_not_unicode_is_no_root() {
    use std::os::windows::ffi::OsStringExt;
    let wide = |tail: u16| -> PathBuf {
        let mut units: Vec<u16> = r"\\?\C:\Users\someone\agent-".encode_utf16().collect();
        units.push(tail);
        PathBuf::from(std::ffi::OsString::from_wide(&units))
    };
    let spelled = Path::new(r"C:\Users\someone\agent");
    assert_eq!(resolve_config_root(spelled, |_| Some(wide(0xD800))), None);
    assert_eq!(
        resolve_config_root(spelled, |_| Some(wide(0xFFFD))).as_deref(),
        Some("C:\\Users\\someone\\agent-\u{FFFD}"),
        "a folder really named with U+FFFD keeps its own root"
    );
}
