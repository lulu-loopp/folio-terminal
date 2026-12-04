//! The secret store's tests (0.5.0 ticket T-05-SECRET-STORE). The ones that store something run
//! against a throwaway store — a folder of the test's own on Windows, a keychain file of the
//! test's own on macOS — never the person's.

use super::*;
use std::path::PathBuf;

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
            let store = SecretStore::for_data_folder(&folder);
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
