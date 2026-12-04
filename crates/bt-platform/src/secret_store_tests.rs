//! The secret store's tests (0.5.0 ticket T-05-SECRET-STORE). The ones that store something run
//! against a throwaway store — a folder of the test's own on Windows, a keychain file of the
//! test's own on macOS — never the person's.

use super::*;
use std::path::{Path, PathBuf};

/// Run `body` on a worker the thread door started, as every caller of the store does.
fn on_a_worker<T: Send + 'static>(body: impl FnOnce(&WorkerCtx) -> T + Send + 'static) -> T {
    let worker = crate::spawn_at_priority("secret-store-test", crate::ThreadPriority::Normal, body)
        .expect("the thread door starts a thread");
    match worker.join() {
        Ok(answer) => answer,
        Err(panic) => std::panic::resume_unwind(panic),
    }
}

/// A new folder of the test's own.
fn scratch(tag: &str) -> PathBuf {
    let folder = bt_testpath::temp_path(&format!("bt-platform-secret-store-{tag}"));
    std::fs::create_dir_all(&folder).unwrap();
    folder
}

fn key(kind: SecretKind, id: &str) -> SecretKey {
    SecretKey::new(kind, id).unwrap()
}

/// The value every test stores: recognisable in any text it might leak into.
const VALUE: &[u8] = b"App Password 7f3a never in a log";

fn value() -> SecretValue {
    SecretValue::new(VALUE.to_vec())
}

/// Whether `text` carries the value, whole or as its distinctive middle.
fn carries_the_value(text: &str) -> bool {
    text.contains(std::str::from_utf8(VALUE).unwrap()) || text.contains("7f3a never")
}

#[test]
fn a_key_is_its_kind_and_an_id_folio_minted() {
    let mail = key(SecretKind::Mail, "0b6f3c2e-9d41-4f7a-8c55-2a1e9b7d6f10");
    assert_eq!(
        mail.to_string(),
        "mail:0b6f3c2e-9d41-4f7a-8c55-2a1e9b7d6f10"
    );
    assert_eq!(SecretKey::parse_written(&mail.to_string()).unwrap(), mail);
    assert_eq!(
        SecretKey::of_file_name(&mail.file_name()),
        Some(mail.clone())
    );
    for (kind, word) in [
        (SecretKind::Mail, "mail"),
        (SecretKind::Calendar, "calendar"),
        (SecretKind::Server, "server"),
    ] {
        let key = key(kind, "github_1");
        assert_eq!(key.to_string(), format!("{word}:github_1"));
        assert_eq!(key.file_name(), format!("{word}.github_1.secret"));
    }
    let longest = "a".repeat(64);
    assert!(SecretKey::new(SecretKind::Server, &longest).is_ok());
    for refused in [
        "",
        "Upper",
        "a.b",
        "a:b",
        "a/b",
        "a\\b",
        "a b",
        "é",
        &"a".repeat(65),
    ] {
        assert_eq!(
            SecretKey::new(SecretKind::Mail, refused),
            Err(SecretError::MalformedKey),
            "{refused:?}"
        );
    }
    for refused in ["mail", "mail:", "inbox:abc", ":abc", "mail:abc:def"] {
        assert_eq!(
            SecretKey::parse_written(refused),
            Err(SecretError::MalformedKey),
            "{refused:?}"
        );
    }
    for not_a_blob in [
        "mail.abc",
        "mail.abc.secret.bak",
        "inbox.abc.secret",
        "abc.secret",
    ] {
        assert_eq!(SecretKey::of_file_name(not_a_blob), None, "{not_a_blob}");
    }
    assert!(SecretKey::is_staging_name(
        "mail.abc.secret.staging-1f-2c-0"
    ));
    assert!(!SecretKey::is_staging_name("notes.secret.staging-1f-2c-0"));
    assert!(!SecretKey::is_staging_name("mail.abc.secret"));
}

/// A refused key does not repeat what it was handed: a password passed where an id belongs is
/// not written into the error, nor any log line made of it.
#[test]
fn a_refused_key_does_not_repeat_what_it_was_handed() {
    let refused =
        SecretKey::new(SecretKind::Mail, std::str::from_utf8(VALUE).unwrap()).unwrap_err();
    assert!(!carries_the_value(&refused.to_string()), "{refused}");
    assert!(!carries_the_value(&format!("{refused:?}")), "{refused:?}");
}

#[test]
fn a_value_is_never_printed() {
    let value = value();
    assert_eq!(
        format!("{value:?}"),
        format!("SecretValue({} bytes)", VALUE.len())
    );
    assert_eq!(value.bytes(), VALUE);
    let too_large = SecretError::TooLarge {
        key: key(SecretKind::Mail, "m1"),
        bytes: SECRET_VALUE_LIMIT + 1,
    };
    assert!(too_large.to_string().contains("mail:m1"), "{too_large}");
}

/// RED (T-05-SECRET-STORE): **a value goes in and comes back, a missing one is `None`, a delete
/// takes it, and a second store replaces the first.**
#[test]
fn a_secret_round_trips_and_a_missing_one_is_none() {
    let folder = scratch("round-trip");
    let answer = on_a_worker({
        let folder = folder.clone();
        move |worker| {
            let store = SecretStore::throwaway(&folder);
            let answer = (|| {
                let mail = key(SecretKind::Mail, "round-trip");
                let calendar = key(SecretKind::Calendar, "round-trip");
                store.store_secret(worker, &mail, &value())?;
                let back = store
                    .fetch_secret(worker, &mail)?
                    .map(|value| value.bytes().to_vec());
                let missing = store.fetch_secret(worker, &calendar)?.is_none();
                store.store_secret(worker, &mail, &SecretValue::new(b"the second one".to_vec()))?;
                let replaced = store
                    .fetch_secret(worker, &mail)?
                    .map(|value| value.bytes().to_vec());
                let keys = store.secret_keys(worker)?;
                let deleted = store.delete_secret(worker, &mail)?;
                let deleted_again = store.delete_secret(worker, &mail)?;
                let after = store.fetch_secret(worker, &mail)?.is_none();
                Ok::<_, SecretError>((back, missing, replaced, keys, deleted, deleted_again, after))
            })();
            store.discard().unwrap();
            answer
        }
    });
    #[cfg(any(windows, target_os = "macos"))]
    {
        let (back, missing, replaced, keys, deleted, deleted_again, after) =
            answer.expect("the store answers on this system");
        assert_eq!(back.as_deref(), Some(VALUE));
        assert!(missing, "a key never stored is None");
        assert_eq!(replaced.as_deref(), Some(&b"the second one"[..]));
        assert_eq!(keys, [key(SecretKind::Mail, "round-trip")]);
        assert!(deleted, "the delete found the value");
        assert!(!deleted_again, "and a second delete finds nothing");
        assert!(after, "a deleted key is None");
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    assert_eq!(answer.unwrap_err(), SecretError::Unsupported);
    let _ = std::fs::remove_dir_all(folder);
}

/// RED (T-05-SECRET-STORE): **the store's every key, sorted, and `clear_secrets` takes every one
/// of them** — the uninstall's step.
#[cfg(any(windows, target_os = "macos"))]
#[test]
fn clearing_takes_every_secret() {
    let folder = scratch("clear");
    let (listed, cleared, after) = on_a_worker({
        let folder = folder.clone();
        move |worker| {
            let store = SecretStore::throwaway(&folder);
            for key in [
                key(SecretKind::Server, "github"),
                key(SecretKind::Mail, "m2"),
                key(SecretKind::Calendar, "c1"),
                key(SecretKind::Mail, "m1"),
            ] {
                store.store_secret(worker, &key, &value()).unwrap();
            }
            let listed = store.secret_keys(worker).unwrap();
            let cleared = store.clear_secrets(worker).unwrap();
            let after = store.secret_keys(worker).unwrap();
            store.discard().unwrap();
            (listed, cleared, after)
        }
    });
    let written: Vec<String> = listed.iter().map(ToString::to_string).collect();
    assert_eq!(
        written,
        ["mail:m1", "mail:m2", "calendar:c1", "server:github"]
    );
    let mut items: Vec<&str> = cleared
        .items
        .iter()
        .map(|(name, removed)| {
            assert!(removed.is_ok(), "{name}: {removed:?}");
            name.as_str()
        })
        .collect();
    items.sort_unstable();
    assert_eq!(
        items,
        ["calendar:c1", "mail:m1", "mail:m2", "server:github"]
    );
    assert!(cleared.left.is_empty(), "{:?}", cleared.left);
    assert!(after.is_empty(), "{after:?}");
    #[cfg(windows)]
    assert!(
        !folder.join(SECRETS_FOLDER).exists(),
        "and the emptied folder goes with them"
    );
    let _ = std::fs::remove_dir_all(folder);
}

/// RED (T-05-SECRET-STORE): **no line the store makes carries a value** — not an answer's `Debug`,
/// not a refusal's words, not what the uninstall's clearing names. Every road a value travels,
/// refused ones included, is formatted and read.
#[test]
fn no_line_the_store_makes_carries_a_value() {
    let folder = scratch("no-value-in-a-line");
    let lines = on_a_worker({
        let folder = folder.clone();
        move |worker| {
            let store = SecretStore::throwaway(&folder);
            let mail = key(SecretKind::Mail, "logged");
            let mut lines = vec![
                format!("{:?}", store.store_secret(worker, &mail, &value())),
                format!("{:?}", store.fetch_secret(worker, &mail)),
                format!("{:?}", store.secret_keys(worker)),
            ];
            if let Err(error) = store.store_secret(
                worker,
                &mail,
                &SecretValue::new(VALUE.repeat(SECRET_VALUE_LIMIT / VALUE.len() + 1)),
            ) {
                lines.push(error.to_string());
            }
            // A blob under another key's name does not decrypt (Windows), and the refusal names
            // the key, not the value.
            #[cfg(windows)]
            {
                let other = key(SecretKind::Mail, "renamed");
                let secrets = folder.join(SECRETS_FOLDER);
                std::fs::copy(
                    secrets.join(mail.file_name()),
                    secrets.join(other.file_name()),
                )
                .unwrap();
                let refused = store.fetch_secret(worker, &other);
                assert!(
                    matches!(refused, Err(SecretError::Refused { .. })),
                    "a blob copied under another key decrypts: {refused:?}"
                );
                if let Err(error) = refused {
                    lines.push(error.to_string());
                }
                // And the blob on the disk is not the value in the clear.
                let blob = std::fs::read(secrets.join(mail.file_name())).unwrap();
                assert!(
                    !blob.windows(VALUE.len()).any(|window| window == VALUE),
                    "the blob holds the value in the clear"
                );
            }
            let cleared = store.clear_secrets(worker);
            lines.push(format!("{cleared:?}"));
            if let Ok(cleared) = cleared {
                for (name, removed) in cleared.items {
                    lines.push(name);
                    lines.push(format!("{removed:?}"));
                }
            }
            store.discard().unwrap();
            lines
        }
    });
    assert!(lines.len() >= 5, "{lines:?}");
    for line in &lines {
        assert!(!carries_the_value(line), "a line carries the value: {line}");
    }
    #[cfg(any(windows, target_os = "macos"))]
    assert!(
        lines.iter().any(|line| line.contains("mail:logged")),
        "the clearing names the key: {lines:?}"
    );
    let _ = std::fs::remove_dir_all(folder);
}

/// Off Windows and macOS there is no store: every call is refused by name, and clearing finds
/// nothing to remove.
#[cfg(not(any(windows, target_os = "macos")))]
#[test]
fn a_system_without_a_store_refuses_by_name() {
    let folder = scratch("unsupported");
    let (fetched, cleared) = on_a_worker({
        let folder = folder.clone();
        move |worker| {
            let store = SecretStore::for_account(&folder, &folder);
            (
                store
                    .fetch_secret(worker, &key(SecretKind::Mail, "m"))
                    .map(|_| ()),
                store
                    .clear_secrets(worker)
                    .map(|cleared| cleared.items.len()),
            )
        }
    });
    assert_eq!(fetched, Err(SecretError::Unsupported));
    assert_eq!(cleared, Ok(0));
    let _ = std::fs::remove_dir_all(folder);
}

/// Windows: what stands in the folder and is not the store's is left, and the folder with it; an
/// unfinished write's staging file is the store's and goes; a `secrets` that is not a folder is
/// refused rather than followed.
#[cfg(windows)]
#[test]
fn clearing_leaves_what_is_not_the_stores() {
    let folder = scratch("clear-leaves");
    let secrets = folder.join(SECRETS_FOLDER);
    let (cleared, after) = on_a_worker({
        let folder = folder.clone();
        move |worker| {
            let store = SecretStore::throwaway(&folder);
            store
                .store_secret(worker, &key(SecretKind::Mail, "m1"), &value())
                .unwrap();
            let secrets = folder.join(SECRETS_FOLDER);
            std::fs::write(secrets.join("notes.txt"), b"the person's").unwrap();
            std::fs::create_dir(secrets.join("mail.m9.secret")).unwrap();
            std::fs::write(secrets.join("mail.m2.secret.staging-1f-2c-0"), b"half").unwrap();
            let cleared = store.clear_secrets(worker).unwrap();
            let after = store.secret_keys(worker).unwrap();
            (cleared, after)
        }
    });
    let mut items: Vec<&str> = cleared
        .items
        .iter()
        .map(|(name, _)| name.as_str())
        .collect();
    items.sort_unstable();
    assert_eq!(items, ["mail.m2.secret.staging-1f-2c-0", "mail:m1"]);
    let mut left = cleared.left.clone();
    left.sort();
    assert_eq!(
        left,
        [secrets.join("mail.m9.secret"), secrets.join("notes.txt")]
    );
    assert!(after.is_empty(), "{after:?}");
    assert_eq!(
        std::fs::read(secrets.join("notes.txt")).unwrap(),
        b"the person's"
    );

    std::fs::remove_dir_all(&secrets).unwrap();
    std::fs::write(&secrets, b"a file where the folder belongs").unwrap();
    let refused = on_a_worker({
        let folder = folder.clone();
        move |worker| {
            SecretStore::throwaway(&folder)
                .clear_secrets(worker)
                .map(|_| ())
        }
    });
    assert!(
        matches!(
            &refused,
            Err(SecretError::Refused {
                step: SecretStep::Clear,
                ..
            })
        ),
        "{refused:?}"
    );
    let _ = std::fs::remove_dir_all(folder);
}

/// **What a blob that is not one comes to**: on Windows a corrupted, a truncated and an empty
/// blob are each refused by the key and the step, never `None` and never a panic, and the
/// refusal carries no value; the wrong-entropy case is `no_line_the_store_makes_carries_a_value`'s.
#[cfg(windows)]
#[test]
fn a_blob_that_is_not_one_is_refused_by_its_key() {
    let folder = scratch("broken-blobs");
    let answers = on_a_worker({
        let folder = folder.clone();
        move |worker| {
            let store = SecretStore::throwaway(&folder);
            let mail = key(SecretKind::Mail, "broken");
            store.store_secret(worker, &mail, &value()).unwrap();
            let blob_path = folder.join(SECRETS_FOLDER).join(mail.file_name());
            let blob = std::fs::read(&blob_path).unwrap();
            let mut corrupted = blob.clone();
            let middle = corrupted.len() / 2;
            corrupted[middle] ^= 0x5a;
            let mut answers = Vec::new();
            for (case, bytes) in [
                ("corrupted", corrupted),
                ("truncated", blob[..blob.len() / 2].to_vec()),
                ("empty", Vec::new()),
            ] {
                std::fs::write(&blob_path, bytes).unwrap();
                answers.push((case, store.fetch_secret(worker, &mail)));
            }
            answers
        }
    });
    for (case, answer) in answers {
        match answer {
            Err(SecretError::Refused {
                key: Some(key),
                step: SecretStep::Fetch,
                reason,
            }) => {
                assert_eq!(key.to_string(), "mail:broken", "{case}");
                assert!(!carries_the_value(&reason), "{case}: {reason}");
            }
            other => panic!("a {case} blob: {other:?}"),
        }
    }
    let _ = std::fs::remove_dir_all(folder);
}

/// **A fetch reads at most [`BLOB_LIMIT`] bytes**: a value of [`SECRET_VALUE_LIMIT`] bytes makes a
/// blob under the ceiling and comes back whole, and a file past the ceiling is refused by name.
#[cfg(windows)]
#[test]
fn a_file_past_any_blob_is_refused_and_the_largest_value_fits() {
    let folder = scratch("blob-limit");
    let (largest_back, blob_len, past) = on_a_worker({
        let folder = folder.clone();
        move |worker| {
            let store = SecretStore::throwaway(&folder);
            let largest = key(SecretKind::Server, "largest");
            let bytes: Vec<u8> = (0..SECRET_VALUE_LIMIT).map(|index| index as u8).collect();
            store
                .store_secret(worker, &largest, &SecretValue::new(bytes.clone()))
                .unwrap();
            let blob_len = std::fs::metadata(folder.join(SECRETS_FOLDER).join(largest.file_name()))
                .unwrap()
                .len();
            let back = store
                .fetch_secret(worker, &largest)
                .unwrap()
                .map(|value| value.bytes() == bytes.as_slice());
            let grown = key(SecretKind::Server, "grown");
            std::fs::write(
                folder.join(SECRETS_FOLDER).join(grown.file_name()),
                vec![7u8; BLOB_LIMIT + 10],
            )
            .unwrap();
            (back, blob_len, store.fetch_secret(worker, &grown))
        }
    });
    assert_eq!(largest_back, Some(true), "the largest value round-trips");
    assert!(
        blob_len <= BLOB_LIMIT as u64,
        "its blob is {blob_len} bytes, past the ceiling of {BLOB_LIMIT}"
    );
    match past {
        Err(SecretError::Refused { reason, .. }) => {
            assert!(reason.contains("larger than"), "{reason}");
        }
        other => panic!("a file past the ceiling: {other:?}"),
    }
    let _ = std::fs::remove_dir_all(folder);
}

/// **A `secrets` that is not a folder refuses every call**, a fetch and a delete with the others.
#[cfg(windows)]
#[test]
fn a_secrets_that_is_not_a_folder_refuses_every_call() {
    let folder = scratch("not-a-folder");
    std::fs::write(
        folder.join(SECRETS_FOLDER),
        b"a file where the folder belongs",
    )
    .unwrap();
    let answers = on_a_worker({
        let folder = folder.clone();
        move |worker| {
            let store = SecretStore::throwaway(&folder);
            let mail = key(SecretKind::Mail, "m1");
            vec![
                format!("{:?}", store.store_secret(worker, &mail, &value())),
                format!("{:?}", store.fetch_secret(worker, &mail)),
                format!("{:?}", store.delete_secret(worker, &mail)),
                format!("{:?}", store.secret_keys(worker)),
                format!("{:?}", store.clear_secrets(worker)),
            ]
        }
    });
    for answer in &answers {
        assert!(
            answer.starts_with("Err(Refused") && answer.contains("not a folder Folio made"),
            "{answer}"
        );
    }
    let _ = std::fs::remove_dir_all(folder);
}

/// **The store names its keychain, and no other**: a test's keychain is neither the account's
/// default (the login keychain) nor in the account's search list, and every step still finds
/// what it stored there and only that — a second keychain holding an item of the same key keeps
/// its own, and the login keychain gets none of the test's.
#[cfg(target_os = "macos")]
#[test]
fn the_store_names_its_keychain_and_no_other() {
    let folder = scratch("bound");
    let test_key = key(SecretKind::Mail, &format!("bound-{}", std::process::id()));
    let (first_path, second_path, listed, first_back, second_back, cleared, second_after) =
        on_a_worker({
            let folder = folder.clone();
            let test_key = test_key.clone();
            move |worker| {
                let first = SecretStore::throwaway(&folder.join("first"));
                let second = SecretStore::throwaway(&folder.join("second"));
                first.store_secret(worker, &test_key, &value()).unwrap();
                second
                    .store_secret(
                        worker,
                        &test_key,
                        &SecretValue::new(b"the second's".to_vec()),
                    )
                    .unwrap();
                let listed = first.secret_keys(worker).unwrap();
                let first_back = first.fetch_secret(worker, &test_key).unwrap();
                let second_back = second.fetch_secret(worker, &test_key).unwrap();
                let cleared = first.clear_secrets(worker).unwrap().items.len();
                let second_after = second.secret_keys(worker).unwrap();
                let paths = (
                    first.place.keychain_path().unwrap(),
                    second.place.keychain_path().unwrap(),
                );
                first.discard().unwrap();
                second.discard().unwrap();
                (
                    paths.0,
                    paths.1,
                    listed,
                    first_back.map(|value| value.bytes().to_vec()),
                    second_back.map(|value| value.bytes().to_vec()),
                    cleared,
                    second_after,
                )
            }
        });
    let default = arm::default_path();
    let search_list = arm::search_list_paths();
    for path in [&first_path, &second_path] {
        assert_ne!(
            default.as_ref(),
            Some(path),
            "the test's keychain is the default"
        );
        assert!(
            !search_list.contains(path),
            "the test's keychain is in the search list: {search_list:?}"
        );
    }
    assert_eq!(listed, std::slice::from_ref(&test_key));
    assert_eq!(first_back.as_deref(), Some(VALUE));
    assert_eq!(second_back.as_deref(), Some(&b"the second's"[..]));
    assert_eq!(cleared, 1, "the first's clear takes its one item");
    assert_eq!(
        second_after,
        std::slice::from_ref(&test_key),
        "and leaves the second's"
    );
    // The account's own store — the login keychain of this home — got nothing of the test's: a
    // listing of its Folio items' accounts, read without a value.
    let home = std::path::PathBuf::from(std::env::var_os("HOME").expect("an account"));
    let theirs = on_a_worker(move |worker| {
        SecretStore::for_account(&home, &home)
            .secret_keys(worker)
            .unwrap()
    });
    assert!(!theirs.contains(&test_key), "{theirs:?}");
    let _ = std::fs::remove_dir_all(folder);
}

/// **A keychain that is not there holds nothing**: the account's store for a home with no login
/// keychain finds no value, lists and clears nothing, and refuses a store by the system's words.
/// The home is a folder of the test's own, so the answer does not depend on the machine's own
/// keychains: a hosted CI runner answered an item add naming the missing file with success
/// (2026-12-04), which is why the store asks whether the file is there before any item call.
///
/// MUTATION: hand the missing keychain to `SecItemAdd` (as first built) — on the runner the store
/// answers `Ok(())`.
#[cfg(target_os = "macos")]
#[test]
fn a_home_without_a_login_keychain_holds_nothing() {
    let home = scratch("no-keychain-home");
    assert_eq!(
        arm::login_keychain(&home),
        home.join("Library/Keychains/login.keychain-db")
    );
    let (fetched, listed, cleared, stored) = on_a_worker({
        let home = home.clone();
        move |worker| {
            let store = SecretStore::for_account(&home, &home);
            let mail = key(SecretKind::Mail, "m1");
            (
                store.fetch_secret(worker, &mail),
                store.secret_keys(worker),
                store
                    .clear_secrets(worker)
                    .map(|cleared| cleared.items.len()),
                store.store_secret(worker, &mail, &value()),
            )
        }
    });
    assert!(matches!(fetched, Ok(None)), "{fetched:?}");
    assert_eq!(listed, Ok(Vec::new()));
    assert_eq!(cleared, Ok(0));
    assert!(
        matches!(
            &stored,
            Err(SecretError::Refused {
                step: SecretStep::Store,
                ..
            })
        ),
        "{stored:?}"
    );
    assert!(
        !home.join("Library").exists(),
        "a refused store makes no keychain"
    );
    let _ = std::fs::remove_dir_all(home);
}

/// The variables a copy of this test binary is started with: the store's place and the written
/// key it reads (`a_copy_elsewhere_reads_what_another_copy_stored`, its copy's half).
#[cfg(any(windows, target_os = "macos"))]
const COPY_PLACE: &str = "BT_SECRET_STORE_COPY_PLACE";
#[cfg(any(windows, target_os = "macos"))]
const COPY_KEY: &str = "BT_SECRET_STORE_COPY_KEY";

/// **The copy's half**: reads the one secret it is told of and says what came back.
#[cfg(any(windows, target_os = "macos"))]
fn read_as_the_copy(place: PathBuf, written: String) {
    #[cfg(target_os = "macos")]
    arm::forbid_prompts();
    let said = on_a_worker(move |worker| {
        #[cfg(target_os = "macos")]
        let store = SecretStore {
            place: arm::Place::made_elsewhere(&place),
        };
        #[cfg(not(target_os = "macos"))]
        let store = SecretStore::for_account(&place, &place);
        match store.fetch_secret(worker, &SecretKey::parse_written(&written).unwrap()) {
            Ok(Some(value)) if value.bytes() == VALUE => "same".to_owned(),
            Ok(Some(_)) => "other".to_owned(),
            Ok(None) => "none".to_owned(),
            Err(error) => format!("refused: {error}"),
        }
    });
    println!("COPY-READ {said}");
}

/// A copy of this test binary, named as it is, in a folder of its own.
#[cfg(any(windows, target_os = "macos"))]
fn copy_of_this_binary(folder: &Path) -> PathBuf {
    let exe = std::env::current_exe().unwrap();
    std::fs::create_dir_all(folder).unwrap();
    let copy = folder.join(exe.file_name().unwrap());
    std::fs::copy(&exe, &copy).unwrap();
    copy
}

/// What `program`, a copy of this test binary, said it read of `written` in the store at `place`
/// (`COPY-READ …`). The copy cannot wait on anybody: on macOS it forbids prompts, so a read the
/// keychain would have asked about is refused at once.
#[cfg(any(windows, target_os = "macos"))]
fn what_the_copy_read(program: &Path, place: &Path, written: &str) -> String {
    let output = crate::quiet_command(program)
        .args([
            "--exact",
            "secret_store::tests::a_copy_elsewhere_reads_what_another_copy_stored",
            "--nocapture",
            "--test-threads=1",
        ])
        .env(COPY_PLACE, place)
        .env(COPY_KEY, written)
        .output()
        .unwrap();
    let out = String::from_utf8_lossy(&output.stdout).into_owned();
    // libtest prints the test's name first, on the same line as what the test prints.
    out.lines()
        .find_map(|line| {
            line.split_once("COPY-READ ")
                .map(|(_, said)| said.to_owned())
        })
        .unwrap_or_else(|| {
            panic!(
                "the copy said nothing of its read: {out}
{}",
                String::from_utf8_lossy(&output.stderr)
            )
        })
}

/// **A copy elsewhere reads what another copy stored** — observed, not assumed: a copy of this
/// test binary in another folder, in a process of its own, reads the secret this one stored (on
/// Windows DPAPI binds the account; on macOS the copy has the same code hash, which is what an
/// ad-hoc signed program is matched by). On macOS a copy re-signed under another identifier —
/// another code hash, as a rebuilt ad-hoc binary has — does not read it: with nobody to answer
/// the prompt (the copy forbids prompts), it is refused.
#[cfg(any(windows, target_os = "macos"))]
#[test]
fn a_copy_elsewhere_reads_what_another_copy_stored() {
    if let Some(place) = std::env::var_os(COPY_PLACE) {
        let written = std::env::var(COPY_KEY).expect("the key the copy reads");
        read_as_the_copy(PathBuf::from(place), written);
        return;
    }
    let folder = scratch("copies");
    let written = "mail:copied";
    let (store_place, store) = on_a_worker({
        let folder = folder.clone();
        move |worker| {
            let store = SecretStore::throwaway(&folder.join("store"));
            store
                .store_secret(
                    worker,
                    &SecretKey::parse_written(written).unwrap(),
                    &value(),
                )
                .unwrap();
            #[cfg(target_os = "macos")]
            let place = store.place.keychain_path().unwrap();
            #[cfg(not(target_os = "macos"))]
            let place = folder.join("store");
            (place, store)
        }
    });
    let moved = copy_of_this_binary(&folder.join("moved"));
    let read = what_the_copy_read(&moved, &store_place, written);
    println!("observed: a moved copy read {read}");
    #[cfg(target_os = "macos")]
    let rebuilt_read = {
        let rebuilt = copy_of_this_binary(&folder.join("rebuilt"));
        let signed = crate::quiet_command("/usr/bin/codesign")
            .args(["--force", "--sign", "-", "--identifier"])
            .arg("io.github.lulu-loopp.folio.secret-store-test.rebuilt")
            .arg(&rebuilt)
            .output()
            .unwrap();
        assert!(signed.status.success(), "{signed:?}");
        let read = what_the_copy_read(&rebuilt, &store_place, written);
        println!("observed: a re-identified copy read {read}");
        read
    };
    store.discard().unwrap();
    assert_eq!(read, "same", "a moved copy");
    #[cfg(target_os = "macos")]
    assert!(
        rebuilt_read.starts_with("refused: "),
        "a copy of another code hash read: {rebuilt_read}"
    );
    let _ = std::fs::remove_dir_all(folder);
}

/// **The recovery after a road that runs no code of Folio's** (a plain `brew uninstall`, the app
/// dragged to the Trash): `security delete-generic-password -s <the service> <the keychain>`, run
/// again while it answers 0 until it answers 44 (item not found), removes every item — the
/// command the store's documentation publishes, in its shape, with a test's keychain where the
/// published one names the login keychain. Any other answer fails the test.
#[cfg(target_os = "macos")]
#[test]
fn the_recovery_command_removes_every_item() {
    let folder = scratch("recovery");
    let (store, path) = on_a_worker({
        let folder = folder.clone();
        move |worker| {
            let store = SecretStore::throwaway(&folder);
            for id in ["m1", "m2"] {
                store
                    .store_secret(worker, &key(SecretKind::Mail, id), &value())
                    .unwrap();
            }
            let path = store.place.keychain_path().unwrap();
            (store, path)
        }
    });
    // Each run deletes one item and answers 0, then answers 44, item not found. The keychain is
    // unlocked and the command names it, so nothing asks.
    const ITEM_NOT_FOUND: i32 = 44;
    let mut runs = 0;
    loop {
        let output = crate::quiet_command("/usr/bin/security")
            .args(["delete-generic-password", "-s", KEYCHAIN_SERVICE])
            .arg(&path)
            .output()
            .unwrap();
        runs += 1;
        match output.status.code() {
            Some(0) if runs <= 10 => {}
            Some(ITEM_NOT_FOUND) => break,
            _ => panic!("run {runs} of the recovery answered other than 0 or 44: {output:?}"),
        }
    }
    let left = on_a_worker({
        move |worker| {
            let left = store.secret_keys(worker).unwrap();
            store.discard().unwrap();
            left
        }
    });
    assert_eq!(runs, 3, "two items, then the answer that none is left");
    assert!(left.is_empty(), "{left:?}");
    let _ = std::fs::remove_dir_all(folder);
}
