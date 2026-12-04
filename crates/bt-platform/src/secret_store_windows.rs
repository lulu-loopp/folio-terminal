//! The secret store's Windows arm: one DPAPI blob per key in `<data folder>\secrets\`.
//!
//! `CryptProtectData` for the signed-in account, never the machine (`CRYPTPROTECT_LOCAL_MACHINE`
//! is not passed), with no prompt (`CRYPTPROTECT_UI_FORBIDDEN`), no description (DPAPI keeps a
//! description in the clear inside the blob) and the key's written form as the optional
//! entropy: a blob renamed to another key's file does not decrypt. The account binds the blob,
//! not the program — see the store's documentation. The plaintext DPAPI answers with is held by
//! [`LocalBlock`], which wipes and frees it on every road out; a fetch reads at most
//! [`BLOB_LIMIT`] bytes of a file.

use super::{
    BLOB_LIMIT, SECRETS_FOLDER, STAGING_KIND, SecretError, SecretKey, SecretStep, SecretValue,
    SecretsCleared, wipe,
};
use crate::admission::WorkerCtx;
use std::{
    fs, io,
    io::{Read, Write},
    path::{Path, PathBuf},
};
use windows::{
    Win32::{
        Foundation::{HLOCAL, LocalFree},
        Security::Cryptography::{
            CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
        },
    },
    core::PCWSTR,
};

pub(super) struct Place {
    folder: PathBuf,
}

impl Place {
    pub(super) fn for_account(data: &Path, _home: &Path) -> Self {
        Self {
            folder: data.join(SECRETS_FOLDER),
        }
    }

    fn blob_path(&self, key: &SecretKey) -> PathBuf {
        self.folder.join(key.file_name())
    }

    pub(super) fn store(
        &self,
        worker: &WorkerCtx,
        key: &SecretKey,
        value: &SecretValue,
    ) -> Result<(), SecretError> {
        let refused = |reason: &dyn std::fmt::Display| {
            SecretError::refused(Some(key), SecretStep::Store, reason)
        };
        let blob = protect(key, value.bytes()).map_err(|reason| refused(&reason))?;
        self.refuse_a_linked_folder(Some(key), SecretStep::Store)?;
        fs::create_dir_all(&self.folder).map_err(|error| refused(&on(&self.folder, &error)))?;
        let target = self.blob_path(key);
        let staging = crate::file_replace::sibling_path(&target, STAGING_KIND)
            .map_err(|error| refused(&on(&target, &error)))?;
        let written =
            write_new(worker, &staging, &blob).and_then(|()| fs::rename(&staging, &target));
        if let Err(error) = written {
            let _ = fs::remove_file(&staging);
            return Err(refused(&on(&target, &error)));
        }
        Ok(())
    }

    pub(super) fn fetch(
        &self,
        _worker: &WorkerCtx,
        key: &SecretKey,
    ) -> Result<Option<SecretValue>, SecretError> {
        if !self.refuse_a_linked_folder(Some(key), SecretStep::Fetch)? {
            return Ok(None);
        }
        let path = self.blob_path(key);
        let refused = |reason: String| SecretError::refused(Some(key), SecretStep::Fetch, reason);
        let blob = match read_bounded(&path) {
            Ok(Some(blob)) => blob,
            Ok(None) => return Ok(None),
            Err(error) => return Err(refused(on(&path, &error))),
        };
        unprotect(key, &blob).map(Some).map_err(refused)
    }

    pub(super) fn delete(&self, _worker: &WorkerCtx, key: &SecretKey) -> Result<bool, SecretError> {
        if !self.refuse_a_linked_folder(Some(key), SecretStep::Delete)? {
            return Ok(false);
        }
        let path = self.blob_path(key);
        match fs::remove_file(&path) {
            Ok(()) => Ok(true),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
            Err(error) => Err(SecretError::refused(
                Some(key),
                SecretStep::Delete,
                on(&path, &error),
            )),
        }
    }

    pub(super) fn stored_keys(&self, worker: &WorkerCtx) -> Result<Vec<SecretKey>, SecretError> {
        Ok(self
            .entries(worker, SecretStep::List)?
            .into_iter()
            .filter(|(_, _, file)| *file)
            .filter_map(|(name, _, _)| SecretKey::of_file_name(&name))
            .collect())
    }

    pub(super) fn clear(&self, worker: &WorkerCtx) -> Result<SecretsCleared, SecretError> {
        let mut cleared = SecretsCleared::default();
        for (name, path, file) in self.entries(worker, SecretStep::Clear)? {
            let key = SecretKey::of_file_name(&name);
            if !file || (key.is_none() && !SecretKey::is_staging_name(&name)) {
                cleared.left.push(path);
                continue;
            }
            let removed = fs::remove_file(&path).map_err(|error| {
                SecretError::refused(key.as_ref(), SecretStep::Clear, on(&path, &error))
            });
            let named = key.map_or(name, |key| key.to_string());
            cleared.items.push((named, removed));
        }
        let all_went = cleared.left.is_empty() && cleared.items.iter().all(|(_, r)| r.is_ok());
        if all_went {
            match fs::remove_dir(&self.folder) {
                Ok(()) => {}
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => cleared.items.push((
                    self.folder.display().to_string(),
                    Err(SecretError::refused(
                        None,
                        SecretStep::Clear,
                        on(&self.folder, &error),
                    )),
                )),
            }
        }
        Ok(cleared)
    }

    /// The folder's entries — name, path, and whether it is a plain file (not a folder, not a
    /// link) — or none when the folder is not there.
    fn entries(
        &self,
        _worker: &WorkerCtx,
        step: SecretStep,
    ) -> Result<Vec<(String, PathBuf, bool)>, SecretError> {
        let refused =
            |error: &io::Error, path: &Path| SecretError::refused(None, step, on(path, error));
        if !self.refuse_a_linked_folder(None, step)? {
            return Ok(Vec::new());
        }
        let mut entries = Vec::new();
        for entry in fs::read_dir(&self.folder).map_err(|error| refused(&error, &self.folder))? {
            let entry = entry.map_err(|error| refused(&error, &self.folder))?;
            let path = entry.path();
            let metadata: fs::Metadata =
                fs::symlink_metadata(&path).map_err(|error| refused(&error, &path))?;
            let file = metadata.is_file() && !crate::cleanup::is_link(&metadata);
            entries.push((entry.file_name().to_string_lossy().into_owned(), path, file));
        }
        entries.sort();
        Ok(entries)
    }

    /// Whether the folder is there (`Ok(false)`: it is not); a `secrets` that is a link or not a
    /// folder is refused rather than followed.
    fn refuse_a_linked_folder(
        &self,
        key: Option<&SecretKey>,
        step: SecretStep,
    ) -> Result<bool, SecretError> {
        match fs::symlink_metadata(&self.folder) {
            Ok(metadata) if metadata.is_dir() && !crate::cleanup::is_link(&metadata) => Ok(true),
            Ok(_) => Err(SecretError::refused(
                key,
                step,
                format!("{} is not a folder Folio made", self.folder.display()),
            )),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
            Err(error) => Err(SecretError::refused(key, step, on(&self.folder, &error))),
        }
    }
}

/// An I/O error's words with the path it was about.
fn on(path: &Path, error: &io::Error) -> String {
    format!("{}: {error}", path.display())
}

/// **A blob's bytes, at most [`BLOB_LIMIT`] of them read**: `None` when there is no file; a file
/// longer than the limit is refused by name after the limit and one byte more are read, so
/// a file grown past any blob the store writes is never read whole.
fn read_bounded(path: &Path) -> io::Result<Option<Vec<u8>>> {
    let file = match fs::File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    let mut blob = Vec::new();
    file.take(BLOB_LIMIT as u64 + 1).read_to_end(&mut blob)?;
    if blob.len() > BLOB_LIMIT {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("larger than the {BLOB_LIMIT} bytes of any blob the store writes"),
        ));
    }
    Ok(Some(blob))
}

/// Write `bytes` to a new file at `path`, flushed to the disk before the rename that puts it in
/// place.
fn write_new(_worker: &WorkerCtx, path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)?;
    file.write_all(bytes)?;
    file.sync_all()
}

/// The optional entropy a key's blob is made with: the key's written form.
fn entropy(key: &SecretKey) -> Vec<u8> {
    format!("Folio secret {key}").into_bytes()
}

/// A DPAPI blob over `bytes`, which stay borrowed for the call.
fn blob_over(bytes: &[u8]) -> Result<CRYPT_INTEGER_BLOB, String> {
    Ok(CRYPT_INTEGER_BLOB {
        cbData: u32::try_from(bytes.len()).map_err(|_| "the value is too large for DPAPI")?,
        pbData: bytes.as_ptr().cast_mut(),
    })
}

/// **The block DPAPI answered with**, owned from the moment the call returns: its bytes wiped
/// ([`wipe`]) and the block handed back to `LocalFree` when it is dropped, on every road out —
/// the copy's, a refusal's, an unwinding panic's.
struct LocalBlock(CRYPT_INTEGER_BLOB);

impl LocalBlock {
    /// The block's bytes.
    fn bytes(&self) -> &[u8] {
        if self.0.pbData.is_null() {
            return &[];
        }
        // SAFETY: DPAPI answered `cbData` bytes at `pbData`, which live until this owner drops.
        unsafe { std::slice::from_raw_parts(self.0.pbData, self.0.cbData as usize) }
    }
}

impl Drop for LocalBlock {
    fn drop(&mut self) {
        if self.0.pbData.is_null() {
            return;
        }
        // SAFETY: the `LocalAlloc` block of `cbData` bytes DPAPI handed this owner alone: wiped,
        // then freed once.
        unsafe {
            wipe(std::slice::from_raw_parts_mut(
                self.0.pbData,
                self.0.cbData as usize,
            ));
            let _ = LocalFree(Some(HLOCAL(self.0.pbData.cast())));
        }
    }
}

fn protect(key: &SecretKey, plain: &[u8]) -> Result<Vec<u8>, String> {
    let entropy = entropy(key);
    let input = blob_over(plain)?;
    let extra = blob_over(&entropy)?;
    let mut answer = CRYPT_INTEGER_BLOB::default();
    // SAFETY: `input` and `extra` point at live slices for the call; no description, no prompt
    // structure; `answer` receives a `LocalAlloc` block that `LocalBlock` owns from here.
    let protected = unsafe {
        CryptProtectData(
            &input,
            PCWSTR::null(),
            Some(&extra),
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut answer,
        )
    };
    let block = LocalBlock(answer);
    protected.map_err(|error| format!("DPAPI refused to protect it: {error}"))?;
    Ok(block.bytes().to_vec())
}

/// The value a blob holds, copied from DPAPI's block straight into the [`SecretValue`] that
/// wipes it; the block is wiped and freed by its owner.
fn unprotect(key: &SecretKey, blob: &[u8]) -> Result<SecretValue, String> {
    let entropy = entropy(key);
    let input = blob_over(blob)?;
    let extra = blob_over(&entropy)?;
    let mut answer = CRYPT_INTEGER_BLOB::default();
    // SAFETY: as in `protect`; the description is not asked for.
    let unprotected = unsafe {
        CryptUnprotectData(
            &input,
            None,
            Some(&extra),
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut answer,
        )
    };
    let block = LocalBlock(answer);
    unprotected.map_err(|error| {
        format!("DPAPI refused to decrypt it for this account under this key: {error}")
    })?;
    Ok(SecretValue::new(block.bytes().to_vec()))
}
