//! The keeper's Windows arm (0.5.0 ticket 6, contract C4): a process kept only when
//! it is the browser, the kill only through the kept handle, and the next start's
//! sweep on a real folder. The real engine's endpoint, close and kill are
//! `webview::webview2_runtime_probe`'s.

use super::*;
use bt_source::{ItemQuery, Needle, Pattern, Scope, View};

use crate::source_test;

/// Run `body` on a worker the thread door starts.
fn on_a_worker<T: Send + 'static>(body: impl FnOnce(&WorkerCtx) -> T + Send + 'static) -> T {
    crate::spawn_at_priority(
        "blank-keeper-test",
        crate::ThreadPriority::BelowNormal,
        body,
    )
    .expect("the door starts a thread")
    .join()
    .expect("the worker did not panic")
}

#[test]
fn this_instance_is_named_by_its_id_and_its_creation_time() {
    let me = this_instance().expect("this process's times");
    assert_eq!(me.pid, std::process::id());
    let opened = KeptBrowser::opened(me.pid).expect("this process opens");
    assert_eq!(opened.identity(), me);
    assert!(file_time_now() >= me.created);
    let alive = on_a_worker(move |worker| !opened.exited_within(worker, Duration::ZERO));
    assert!(alive);
}

/// A process the engine names by number is kept only if it is the runtime's
/// browser: this test's own process is not, so it is not kept — and what is not
/// kept is never ended.
#[test]
fn a_process_that_is_not_the_browser_is_not_kept() {
    let refused = on_a_worker(|worker| KeptBrowser::open(worker, std::process::id(), 0))
        .expect_err("not the browser");
    assert!(refused.contains("is not the browser"), "{refused}");
    assert!(
        on_a_worker(|worker| KeptBrowser::open(worker, 0, 0)).is_err(),
        "no process has id 0 to keep"
    );
}

/// RED (plant 2) — **the browser is ended only through the handle kept when it was
/// known to be the browser**, never through a process opened later by its number:
/// by then the number may be another program's (BMI §3; Codex finding 3).
/// `TerminateProcess` is called in one place, [`KeptBrowser::terminate`], on its
/// own handle; the keeper's close ends `self.browser`, the one it kept, and opens
/// nothing.
///
/// Windows only (there is no Blank keeper on macOS until ticket 14).
#[test]
fn the_browser_is_ended_only_through_the_handle_kept_when_it_was_known() {
    let terminations = source_test::found(
        Needle::new(Pattern::call("TerminateProcess")),
        View::Identifiers,
        Scope::Module("crate::blank_keeper".to_owned()),
    )
    .in_the_product(source_test::index());
    assert_eq!(terminations.len(), 1, "one termination, in one place");
    let terminate = source_test::body(
        &ItemQuery::method("KeptBrowser", "terminate").in_module("crate::blank_keeper"),
    );
    assert!(
        terminate.contains("TerminateProcess(self.raw()"),
        "the termination is of the kept handle"
    );
    let close =
        source_test::body(&ItemQuery::method("Keeper", "close").in_module("crate::blank_keeper"));
    for opened in ["OpenProcess", "KeptBrowser::open", "opened(", ".pid"] {
        assert!(
            !close.contains(opened),
            "the keeper's close looks the browser up again ({opened}) instead of ending the one it kept"
        );
    }
    assert!(
        close.contains("let Some(browser) = &self.browser")
            && close.contains("browser.terminate()"),
        "the keeper's close ends the browser it kept"
    );
}

/// The next start's sweep on a real folder: a record of a Folio that is not
/// running, whose browser never started, has its folder deleted and then the
/// record; a folder no record names is never touched.
#[test]
fn the_sweep_deletes_a_dead_instances_folder_and_then_its_record() {
    let root = bt_testpath::temp_path("bt-platform-blank-sweep");
    let orphan = root.join("orphan");
    let bystander = root.join("bystander");
    std::fs::create_dir_all(orphan.join("EBWebView")).expect("the orphan's folder");
    std::fs::create_dir_all(&bystander).expect("a folder no record names");
    std::fs::write(
        orphan.join("EBWebView").join("DevToolsActivePort"),
        "9333\n/x\n",
    )
    .expect("a stale port file");
    // A Folio that is not running: no process has id 0.
    let record = BlankRecord {
        id: "orphan".to_owned(),
        folder: orphan.clone(),
        folio: ProcessIdentity { pid: 0, created: 1 },
        browser: None,
    };
    let record_path = crate::blank_record_path(&root, "orphan");
    std::fs::write(&record_path, record.to_text().expect("writable")).expect("the record");
    let swept_root = root.clone();
    let report = on_a_worker(move |worker| sweep_blank_browsers(worker, &swept_root));
    assert_eq!(report.cleaned, vec![record_path.clone()], "{report:?}");
    assert!(!orphan.exists(), "the orphan's folder is gone");
    assert!(!record_path.exists(), "the record went last");
    assert!(
        bystander.exists(),
        "a folder no record names is never touched"
    );
    std::fs::remove_dir_all(&root).expect("the test's own root");
}

/// A record of this very Folio, still running, is another instance's to clean.
#[test]
fn the_sweep_leaves_a_running_instances_record() {
    let root = bt_testpath::temp_path("bt-platform-blank-sweep-running");
    let folder = root.join("mine");
    std::fs::create_dir_all(&folder).expect("the folder");
    let record = BlankRecord {
        id: "mine".to_owned(),
        folder: folder.clone(),
        folio: this_instance().expect("this process's times"),
        browser: None,
    };
    let record_path = crate::blank_record_path(&root, "mine");
    std::fs::write(&record_path, record.to_text().expect("writable")).expect("the record");
    let swept_root = root.clone();
    let report = on_a_worker(move |worker| sweep_blank_browsers(worker, &swept_root));
    assert_eq!(report.another_instance, vec![record_path.clone()]);
    assert!(folder.exists() && record_path.exists());
    std::fs::remove_dir_all(&root).expect("the test's own root");
}
