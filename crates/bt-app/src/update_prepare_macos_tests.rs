//! **The macOS Prepare, over real folders, real disk images and real signed
//! synthetic bundles** (macOS), and its pure parts everywhere.
//!
//! Every bundle is built here: an `arm64` executable compiled from one line of
//! C (`/usr/bin/cc`), an `Info.plist`, one resource, ad-hoc signed with
//! `codesign -s -`. Every image is made here with `hdiutil create`, every
//! attach lands under the test's own temporary folder, and every test's
//! [`fixture::Scratch`] detaches whatever the mount table still lists under it
//! before it removes it. The download is a stand-in transport that writes the
//! file it is asked for ([`Release`]); nothing leaves this machine. An ad-hoc
//! signature satisfies no Developer ID requirement, so the stand-in tools
//! ([`TestTools`]) hold a bundle to the requirement a test states — the
//! synthetic bundles' identifier — through the same `codesign --verify
//! --strict --deep --all-architectures -R` the product's check runs.

use super::*;

#[cfg(target_os = "macos")]
use std::ffi::OsStr;
#[cfg(target_os = "macos")]
use std::sync::Mutex;

#[cfg(target_os = "macos")]
use bt_persist::UpdateCheckV1;
#[cfg(target_os = "macos")]
use bt_platform::HostPlatform;

#[cfg(target_os = "macos")]
use crate::update_job::{
    Bytes, Failure, Fetching, Gathered, Job, Offer, Presenters, Request, State, Verb,
};
use crate::update_txn::{Actor, Effect, PhaseKind, may};
#[cfg(target_os = "macos")]
use crate::update_txn::{HeaderOutcome, Phase};

#[cfg(target_os = "macos")]
use crate::update_prepare::{AtLaunch, at_launch};

/// The test's own ways to make a driver (macOS only: their only users are the
/// tests that press one).
#[cfg(target_os = "macos")]
impl MacPrepare {
    /// A driver for `bundle`, with `tools` and `channel` — a test's: the
    /// release statement verified with the test keys
    /// (`Vouching::under_test_keys`), what it retires remembered beside the
    /// bundle.
    pub(crate) fn with(bundle: PathBuf, tools: Arc<dyn Tools>, channel: Option<Channel>) -> Self {
        Self {
            vouching: Vouching::under_test_keys(bundle.with_extension("release-keys.json")),
            bundle,
            tools,
            channel,
            layouts: own_layouts(),
            record: None,
        }
    }

    /// This driver with `ours` in place of the road's own layout — a test's
    /// fake layout, which records or refuses (U-41a1).
    pub(crate) fn laid_out(self, ours: Arc<dyn PreparePoint>) -> Self {
        Self {
            layouts: Layouts::of(ours),
            ..self
        }
    }
}

/// Real images, bundles and mounts, shared with `update_startup`'s tests.
pub(crate) mod fixture {
    use std::ffi::OsStr;
    use std::path::{Path, PathBuf};
    use std::process::Output;

    /// The synthetic bundles' identifier.
    #[cfg(target_os = "macos")]
    pub(crate) const IDENTIFIER: &str = "io.github.lulu-loopp.folio.u27-test";

    /// The requirement a test holds a synthetic bundle to, standing for the
    /// running bundle's designated requirement.
    #[cfg(target_os = "macos")]
    pub(crate) const REQUIREMENT: &str = "identifier \"io.github.lulu-loopp.folio.u27-test\"";

    /// Whether this is the platform these tests run their real half on.
    pub(crate) fn on_macos() -> bool {
        bt_platform::host_platform() == bt_platform::HostPlatform::MacOs
    }

    /// Run `program` with `arguments` and answer what it did.
    pub(crate) fn answer(program: &str, arguments: &[&OsStr]) -> Output {
        bt_platform::quiet_command(program)
            .args(arguments)
            .output()
            .unwrap_or_else(|error| panic!("{program} did not start: {error}"))
    }

    /// Run `program`, which must succeed.
    #[cfg(target_os = "macos")]
    pub(crate) fn run(program: &str, arguments: &[&OsStr]) -> Output {
        let output = answer(program, arguments);
        assert!(
            output.status.success(),
            "{program} {arguments:?}: {}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        output
    }

    /// **A folder of the test's own under the temporary directory** that, when
    /// dropped, detaches every image the mount table lists under it (forced,
    /// by its mount point) and then removes it.
    pub(crate) struct Scratch {
        pub(crate) root: PathBuf,
    }

    impl Scratch {
        pub(crate) fn new(tag: &str) -> Self {
            let root = bt_testpath::temp_path(&format!("bt-u27-{tag}"));
            std::fs::create_dir_all(&root).unwrap();
            // The real path: `/var` is `/private/var`, and a mount point is
            // reported by its real path.
            Self {
                root: std::fs::canonicalize(&root).unwrap(),
            }
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            detach_all(&self.root);
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    /// **Detaches every image mounted under its folder when dropped** — for a
    /// test whose folder another guard removes.
    #[cfg(target_os = "macos")]
    pub(crate) struct Detach(pub(crate) PathBuf);

    #[cfg(target_os = "macos")]
    impl Drop for Detach {
        fn drop(&mut self) {
            detach_all(&self.0);
        }
    }

    /// Every mount under `root`, detached by its mount point, forced.
    fn detach_all(root: &Path) {
        for point in mounted(root) {
            let _ = answer(
                "/usr/bin/hdiutil",
                &[
                    OsStr::new("detach"),
                    OsStr::new("-force"),
                    point.as_os_str(),
                ],
            );
        }
    }

    /// Every mount point under `root`, from the mount table.
    pub(crate) fn mounted(root: &Path) -> Vec<PathBuf> {
        bt_platform::macos_update::mounts_under(root).unwrap_or_default()
    }

    /// **A signed synthetic bundle** `<parent>/<name>` of `version`, whose one
    /// resource says `notice`.
    #[cfg(target_os = "macos")]
    pub(crate) fn bundle(parent: &Path, name: &str, version: &str, notice: &str) -> PathBuf {
        bundle_needing(
            parent,
            name,
            version,
            notice,
            bt_winres::release_manifest::MIN_UPDATER,
        )
    }

    /// [`bundle`], whose sealed `FolioMinUpdater` is `needs` (U-42c).
    #[cfg(target_os = "macos")]
    pub(crate) fn bundle_needing(
        parent: &Path,
        name: &str,
        version: &str,
        notice: &str,
        needs: &str,
    ) -> PathBuf {
        let protocol = bt_winres::release_manifest::PROTOCOL.to_string();
        bundle_sealing(parent, name, version, notice, needs, Some(&protocol))
    }

    /// [`bundle_needing`], whose sealed `FolioUpdateProtocol` is `protocol`,
    /// or which seals none (E1-a2).
    #[cfg(target_os = "macos")]
    pub(crate) fn bundle_sealing(
        parent: &Path,
        name: &str,
        version: &str,
        notice: &str,
        needs: &str,
        protocol: Option<&str>,
    ) -> PathBuf {
        let protocol = protocol.map_or_else(String::new, |protocol| {
            format!("<key>FolioUpdateProtocol</key><integer>{protocol}</integer>")
        });
        let bundle = parent.join(name);
        let macos = bundle.join("Contents").join("MacOS");
        std::fs::create_dir_all(&macos).unwrap();
        std::fs::create_dir_all(bundle.join("Contents").join("Resources")).unwrap();
        let source = parent.join(format!(".{name}.c"));
        std::fs::write(&source, b"int main(void) { return 0; }\n").unwrap();
        run(
            "/usr/bin/cc",
            &[
                OsStr::new("-arch"),
                OsStr::new("arm64"),
                OsStr::new("-o"),
                macos.join("folio").as_os_str(),
                source.as_os_str(),
            ],
        );
        std::fs::remove_file(&source).unwrap();
        std::fs::write(
            bundle.join("Contents").join("Info.plist"),
            format!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
                 <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \
                 \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
                 <plist version=\"1.0\"><dict>\
                 <key>CFBundleExecutable</key><string>folio</string>\
                 <key>CFBundleIdentifier</key><string>{IDENTIFIER}</string>\
                 <key>CFBundlePackageType</key><string>APPL</string>\
                 <key>CFBundleShortVersionString</key><string>{version}</string>\
                 <key>FolioMinUpdater</key><string>{needs}</string>\
                 {protocol}\
                 </dict></plist>\n"
            ),
        )
        .unwrap();
        std::fs::write(
            bundle.join("Contents").join("Resources").join("notice.txt"),
            notice,
        )
        .unwrap();
        sign(&bundle);
        bundle
    }

    /// Ad-hoc sign `bundle` again.
    #[cfg(target_os = "macos")]
    pub(crate) fn sign(bundle: &Path) {
        run(
            "/usr/bin/codesign",
            &[
                OsStr::new("--force"),
                OsStr::new("--sign"),
                OsStr::new("-"),
                bundle.as_os_str(),
            ],
        );
    }

    /// `CFBundleShortVersionString` of `bundle`.
    #[cfg(target_os = "macos")]
    pub(crate) fn version_of(bundle: &Path) -> String {
        let plist = bundle.join("Contents").join("Info.plist");
        let output = run(
            "/usr/bin/plutil",
            &[
                OsStr::new("-extract"),
                OsStr::new("CFBundleShortVersionString"),
                OsStr::new("raw"),
                OsStr::new("-o"),
                OsStr::new("-"),
                plist.as_os_str(),
            ],
        );
        String::from_utf8_lossy(&output.stdout).trim().to_owned()
    }

    /// **A compressed read-only image of `folder`** at `image`.
    #[cfg(target_os = "macos")]
    pub(crate) fn image_of(folder: &Path, image: &Path) -> PathBuf {
        run(
            "/usr/bin/hdiutil",
            &[
                OsStr::new("create"),
                OsStr::new("-quiet"),
                OsStr::new("-volname"),
                OsStr::new("U27"),
                OsStr::new("-srcfolder"),
                folder.as_os_str(),
                OsStr::new("-fs"),
                OsStr::new("HFS+"),
                OsStr::new("-format"),
                OsStr::new("UDZO"),
                image.as_os_str(),
            ],
        );
        image.to_path_buf()
    }

    /// **A small empty image** at `image`.
    #[cfg(target_os = "macos")]
    pub(crate) fn blank_image(image: &Path) -> PathBuf {
        run(
            "/usr/bin/hdiutil",
            &[
                OsStr::new("create"),
                OsStr::new("-quiet"),
                OsStr::new("-size"),
                OsStr::new("2m"),
                OsStr::new("-fs"),
                OsStr::new("HFS+"),
                OsStr::new("-volname"),
                OsStr::new("U27"),
                image.as_os_str(),
            ],
        );
        image.to_path_buf()
    }

    /// **Attach `image` read-only at a fresh mount point inside `mount_dir`**
    /// (made if missing) with no record kept — the way a dead Prepare leaves
    /// one — and answer the mount point.
    #[cfg(target_os = "macos")]
    pub(crate) fn attach(image: &Path, mount_dir: &Path) -> PathBuf {
        std::fs::create_dir_all(mount_dir).unwrap();
        run(
            "/usr/bin/hdiutil",
            &[
                OsStr::new("attach"),
                OsStr::new("-nobrowse"),
                OsStr::new("-readonly"),
                OsStr::new("-noautoopen"),
                OsStr::new("-mountrandom"),
                mount_dir.as_os_str(),
                image.as_os_str(),
            ],
        );
        let points = mounted(mount_dir);
        assert_eq!(points.len(), 1, "one mount under {}", mount_dir.display());
        points[0].clone()
    }

    /// Every file under `root`, with its bytes, sorted by path.
    #[cfg(target_os = "macos")]
    pub(crate) fn listing(root: &Path) -> Vec<(PathBuf, Vec<u8>)> {
        fn walk(base: &Path, at: &Path, out: &mut Vec<(PathBuf, Vec<u8>)>) {
            for entry in std::fs::read_dir(at).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    walk(base, &path, out);
                } else {
                    out.push((
                        path.strip_prefix(base).unwrap().to_path_buf(),
                        std::fs::read(&path).unwrap(),
                    ));
                }
            }
        }
        let mut out = Vec::new();
        walk(root, root, &mut out);
        out.sort();
        out
    }

    /// The marker the cask's `postflight_steps` write (`packaging/homebrew/folio.rb`).
    #[cfg(target_os = "macos")]
    pub(crate) const HOMEBREW_MARKER: &str =
        r#"{"v":1,"manager":"homebrew","uninstall_hook":false}"#;

    /// **What `brew install --cask --appdir=<app's folder>` leaves for `app`**
    /// (Homebrew 7.0.6–7.0.8; 0.4.8 D1): under `<prefix>/Caskroom/folio`, the
    /// installed caskfile `.metadata/<version>/<timestamp>/Casks/folio.json`,
    /// `.metadata/config.json` naming the app folder, and `<version>/Folio.app`
    /// linking to the app (`Moved#post_move`); and the cask's two marks on
    /// `app`. Answers the Caskroom.
    #[cfg(target_os = "macos")]
    pub(crate) fn homebrew_install(prefix: &Path, version: &str, app: &Path) -> PathBuf {
        let caskroom = prefix.join("Caskroom").join("folio");
        let metadata = caskroom.join(".metadata");
        record_version(&caskroom, version, "20261009120000.000", app);
        std::fs::write(
            metadata.join("config.json"),
            format!(
                r#"{{"default":{{"appdir":"/Applications"}},"env":{{}},"explicit":{{"appdir":"{}"}}}}"#,
                app.parent().unwrap().display()
            ),
        )
        .unwrap();
        mark(app, &caskroom);
        caskroom
    }

    /// One installed version in the Caskroom `caskroom`: its caskfile under
    /// the timestamp `stamp`, and its link to `app`.
    #[cfg(target_os = "macos")]
    pub(crate) fn record_version(caskroom: &Path, version: &str, stamp: &str, app: &Path) {
        let casks = caskroom
            .join(".metadata")
            .join(version)
            .join(stamp)
            .join("Casks");
        std::fs::create_dir_all(&casks).unwrap();
        std::fs::write(casks.join("folio.json"), br#"{"token":"folio"}"#).unwrap();
        std::fs::create_dir_all(caskroom.join(version)).unwrap();
        run(
            "/bin/ln",
            &[
                OsStr::new("-s"),
                app.as_os_str(),
                caskroom.join(version).join("Folio.app").as_os_str(),
            ],
        );
    }

    /// The cask's two marks on `bundle`, the second naming `caskroom`.
    #[cfg(target_os = "macos")]
    pub(crate) fn mark(bundle: &Path, caskroom: &Path) {
        for (name, value) in [
            (
                crate::install_channel::MARKER_ATTRIBUTE,
                OsStr::new(HOMEBREW_MARKER),
            ),
            (
                crate::install_channel::CASKROOM_ATTRIBUTE,
                caskroom.as_os_str(),
            ),
        ] {
            run(
                "/usr/bin/xattr",
                &[
                    OsStr::new("-w"),
                    OsStr::new(name),
                    value,
                    bundle.as_os_str(),
                ],
            );
        }
    }

    /// **A stand-in `brew` where Homebrew keeps it, `<prefix>/bin/brew`**,
    /// scripted to refuse (exit 1) after recording each argument line in
    /// `<prefix>/brew-calls` — the manager Folio's road never runs
    /// (managed-update R3, §3.1). Answers the record's path, which a road
    /// that ran it would have made.
    #[cfg(target_os = "macos")]
    pub(crate) fn fake_brew(prefix: &Path) -> PathBuf {
        let calls = prefix.join("brew-calls");
        let bin = prefix.join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        let brew = bin.join("brew");
        std::fs::write(
            &brew,
            format!(
                "#!/bin/sh\nprintf '%s\\n' \"$*\" >> '{}'\nexit 1\n",
                calls.display()
            ),
        )
        .unwrap();
        run("/bin/chmod", &[OsStr::new("+x"), brew.as_os_str()]);
        calls
    }
}

#[cfg(target_os = "macos")]
use fixture::{
    HOMEBREW_MARKER, Scratch, answer, attach, blank_image, bundle, bundle_needing, bundle_sealing,
    fake_brew, homebrew_install, image_of, listing, mark, mounted, record_version,
};

/// The offer every test presses: `v0.4.7`, for macOS.
#[cfg(target_os = "macos")]
fn offer(txn: u8) -> Offer {
    Offer::mint(TxnId::new([txn; 16]), "v0.4.7", HostPlatform::MacOs).expect("a release tag")
}

/// Run `body` on a worker the thread door started, and wait for it.
#[cfg(target_os = "macos")]
fn on_a_worker<T: Send + 'static>(body: impl FnOnce(&WorkerCtx) -> T + Send + 'static) -> T {
    let worker = bt_platform::spawn_at_priority(
        "bt-u27-test",
        bt_platform::ThreadPriority::BelowNormal,
        body,
    )
    .expect("the thread door starts a thread");
    match worker.join() {
        Ok(answer) => answer,
        Err(panic) => std::panic::resume_unwind(panic),
    }
}

// ── the stand-ins ───────────────────────────────────────────────────────────

/// **The tools a test holds a Prepare to**: `codesign --verify --strict
/// --deep --all-architectures -R=<requirement>`, the real `ditto` and the real
/// rescue clone, and download folders under the test's own folder — each
/// able to be told to fail, or (the copy) to alter what it made.
#[cfg(target_os = "macos")]
struct TestTools {
    requirement: String,
    downloads: PathBuf,
    made: Mutex<Vec<PathBuf>>,
    fail_copy: bool,
    alter_copy: bool,
    fail_rescue: bool,
    /// Between `Allocated` and the carry: the running bundle's marker is
    /// written over with other bytes (managed-update M2).
    remark: bool,
    /// The journal whose phase each flush is recorded against.
    journal: Option<PathBuf>,
    /// Each bundle made durable: its path, the journal's phase at that
    /// moment, and whether the bundle stood there.
    durable: Mutex<Vec<(PathBuf, Option<PhaseKind>, bool)>>,
    /// While the staged bundle is made durable, one of its folders cannot be
    /// listed (`Contents/Resources`, its permissions taken away).
    unlistable: bool,
    /// Each line a stop said, and the phase of the journal (`journal`) on disk
    /// when it said it: `None` where there was none.
    said: Mutex<Vec<(String, Option<PhaseKind>)>>,
}

#[cfg(target_os = "macos")]
impl TestTools {
    fn new(scratch: &Scratch) -> Self {
        Self {
            requirement: fixture::REQUIREMENT.to_owned(),
            downloads: scratch.root.join("downloads"),
            made: Mutex::new(Vec::new()),
            fail_copy: false,
            alter_copy: false,
            fail_rescue: false,
            remark: false,
            journal: None,
            durable: Mutex::new(Vec::new()),
            unlistable: false,
            said: Mutex::new(Vec::new()),
        }
    }

    /// The phase of the journal at `journal`, read now.
    fn phase(&self) -> Option<PhaseKind> {
        self.journal.as_ref().and_then(|journal| {
            Journal::parse(&std::fs::read(journal).ok()?)
                .ok()
                .map(|journal| journal.body.phase.kind())
        })
    }

    /// The download folders it made.
    fn folders(&self) -> Vec<PathBuf> {
        self.made.lock().unwrap().clone()
    }
}

#[cfg(target_os = "macos")]
impl Tools for TestTools {
    fn verify(&self, _worker: &WorkerCtx, bundle: &Path) -> Result<(), String> {
        let requirement = format!("-R={}", self.requirement);
        let output = answer(
            "/usr/bin/codesign",
            &[
                OsStr::new("--verify"),
                OsStr::new("--strict"),
                OsStr::new("--deep"),
                OsStr::new("--all-architectures"),
                OsStr::new(&requirement),
                bundle.as_os_str(),
            ],
        );
        if output.status.success() {
            Ok(())
        } else {
            Err(String::from_utf8_lossy(&output.stderr).into_owned())
        }
    }

    fn copy(&self, worker: &WorkerCtx, from: &Path, to: &Path) -> Result<(), String> {
        if self.fail_copy {
            return Err("the stand-in copy refuses".to_owned());
        }
        System.copy(worker, from, to)?;
        if self.alter_copy {
            // Between the copy and its second check: one sealed file changed.
            let notice = to.join("Contents").join("Resources").join("notice.txt");
            std::fs::write(&notice, b"changed after the copy").map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    fn rescue(&self, worker: &WorkerCtx, old: &Path, clone: &Path) -> Result<(), String> {
        if self.fail_rescue {
            return Err("the stand-in clone refuses".to_owned());
        }
        if self.remark {
            let other = HOMEBREW_MARKER.replace("false", "true");
            fixture::run(
                "/usr/bin/xattr",
                &[
                    OsStr::new("-w"),
                    OsStr::new(crate::install_channel::MARKER_ATTRIBUTE),
                    OsStr::new(&other),
                    old.as_os_str(),
                ],
            );
        }
        System.rescue(worker, old, clone)
    }

    fn download_folder(&self, _near: &Path) -> Result<PathBuf, String> {
        let mut made = self.made.lock().unwrap();
        let folder = self.downloads.join(made.len().to_string());
        std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
        made.push(folder.clone());
        Ok(folder)
    }

    fn make_durable(&self, worker: &WorkerCtx, bundle: &Path) -> Result<(), String> {
        let phase = self.phase();
        self.durable
            .lock()
            .unwrap()
            .push((bundle.to_path_buf(), phase, bundle.is_dir()));
        let folder = bundle.join("Contents").join("Resources");
        let hide = self.unlistable
            && bundle
                .parent()
                .is_some_and(|parent| parent.ends_with("stage"));
        let mode = |bits: &str| {
            fixture::run("/bin/chmod", &[OsStr::new(bits), folder.as_os_str()]);
        };
        if hide {
            mode("000");
        }
        let made = System.make_durable(worker, bundle);
        if hide {
            mode("755");
        }
        made
    }

    fn say(&self, line: &str) {
        let phase = self.phase();
        self.said.lock().unwrap().push((line.to_owned(), phase));
    }
}

/// **The release, as a stand-in transport**: the image's bytes, and the
/// release statement and its signature (0.4.10 plan row 102), written under
/// the name each request asks for.
#[cfg(target_os = "macos")]
struct Release {
    image: PathBuf,
    statement: (Vec<u8>, Vec<u8>),
    /// The file name whose fetch fails.
    refuse: Option<String>,
    fetched: Mutex<Vec<String>>,
}

#[cfg(target_os = "macos")]
impl Transport for Release {
    fn fetch(
        &self,
        request: &Request,
        into: &Path,
        fetching: &Fetching,
    ) -> Result<PathBuf, String> {
        self.fetched.lock().unwrap().push(request.file_name.clone());
        if self.refuse.as_deref() == Some(request.file_name.as_str()) {
            return Err("the stand-in server said no".to_owned());
        }
        let target = into.join(&request.file_name);
        if request.file_name.ends_with(".dmg") {
            let bytes = std::fs::read(&self.image).map_err(|e| e.to_string())?;
            std::fs::write(&target, &bytes).map_err(|e| e.to_string())?;
            let length = bytes.len() as u64;
            (fetching.report)(Bytes {
                received: length,
                total: Some(length),
            });
        } else if request.file_name == bt_winres::release_statement::SIGNATURE_FILE {
            std::fs::write(&target, &self.statement.1).map_err(|e| e.to_string())?;
        } else {
            std::fs::write(&target, &self.statement.0).map_err(|e| e.to_string())?;
        }
        Ok(target)
    }
}

/// The image's name on the release page, as the statement lists it.
#[cfg(target_os = "macos")]
const IMAGE: &str = "Folio-0.4.7-macos-arm64.dmg";

/// **The release statement of `v0.4.7` listing `bytes` as the macOS image**,
/// and its signature by the live test key.
#[cfg(target_os = "macos")]
fn statement_listing(bytes: &[u8]) -> (Vec<u8>, Vec<u8>) {
    use crate::update_prepare::test_statements::{Signer, signed_statement, statement_of};
    let statement = statement_of(
        "v0.4.7",
        (bt_winres::release_statement::MACOS_ARM64, IMAGE, bytes),
        Vec::new(),
    );
    signed_statement(&statement, Signer::Live)
}

/// [`statement_listing`] the image at `image`.
#[cfg(target_os = "macos")]
fn statement_for(image: &Path) -> (Vec<u8>, Vec<u8>) {
    statement_listing(&std::fs::read(image).unwrap())
}

/// **A running bundle and a release**: `<scratch>/apps/<running>` at 0.4.6,
/// and an image whose `Folio.app` is 0.4.7 (`dress` may change it, re-signed
/// after), with its release statement.
#[cfg(target_os = "macos")]
struct Scene {
    scratch: Scratch,
    apps: PathBuf,
    running: PathBuf,
    image: PathBuf,
}

#[cfg(target_os = "macos")]
impl Scene {
    fn new(tag: &str, running: &str, dress: impl FnOnce(&Path)) -> Self {
        let scratch = Scratch::new(tag);
        let apps = scratch.root.join("apps");
        std::fs::create_dir_all(&apps).unwrap();
        let running = bundle(&apps, running, "0.4.6", "the running build");
        let source = scratch.root.join("source");
        std::fs::create_dir_all(&source).unwrap();
        let new = bundle(&source, IMAGE_BUNDLE, "0.4.7", "the new build");
        dress(&new);
        let image = image_of(&source, &scratch.root.join("release.dmg"));
        Self {
            scratch,
            apps,
            running,
            image,
        }
    }

    fn release(&self) -> Arc<Release> {
        Arc::new(Release {
            image: self.image.clone(),
            statement: statement_for(&self.image),
            refuse: None,
            fetched: Mutex::new(Vec::new()),
        })
    }

    fn home(&self) -> Home {
        Home::for_bundle(&self.running).expect("an .app with a parent")
    }
}

/// **Press Update on a job offering `v0.4.7` with `driver`**, and wait for
/// the job to reach `Verified` or `Failed` — reading the reports the way the
/// window thread does (`Job::drain_progress`).
#[cfg(target_os = "macos")]
fn press(driver: &MacPrepare, transport: SharedTransport, txn: u8) -> Job<u32> {
    press_as(driver, transport, txn, Channel::Ours, false)
}

/// [`press`] for a copy installed as `channel`, whose manager's record names
/// it or not (`recorded`) — the evidence the card was offered on.
#[cfg(target_os = "macos")]
fn press_as(
    driver: &MacPrepare,
    transport: SharedTransport,
    txn: u8,
    channel: Channel,
    recorded: bool,
) -> Job<u32> {
    let mut job = pressed(driver, transport, txn, channel, recorded);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(300);
    loop {
        job.drain_progress();
        if matches!(job.state(), State::Verified(_) | State::Failed(..)) {
            return job;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "the Prepare did not finish: {:?}",
            job.state()
        );
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
}

/// [`press`], waiting on the job's inbox (`Job::await_reports`) rather than on
/// the clock: a report, or the end of every poster, wakes it.
#[cfg(target_os = "macos")]
fn press_awaited(driver: &MacPrepare, transport: SharedTransport, txn: u8) -> Job<u32> {
    let mut job = pressed(driver, transport, txn, Channel::Ours, false);
    loop {
        assert!(
            job.await_reports(),
            "the Prepare ended without a last word: {:?}",
            job.state()
        );
        job.drain_progress();
        if matches!(job.state(), State::Verified(_) | State::Failed(..)) {
            return job;
        }
    }
}

/// **A job offering `v0.4.7` to a copy installed as `channel`, whose
/// manager's record names it or not (`recorded`), with Update pressed on
/// `driver`.**
#[cfg(target_os = "macos")]
fn pressed(
    driver: &MacPrepare,
    transport: SharedTransport,
    txn: u8,
    channel: Channel,
    recorded: bool,
) -> Job<u32> {
    let mut job = Job::with_offers(true);
    job.consider(
        Gathered {
            check: Some(UpdateCheckV1 {
                latest_tag: Some("v0.4.7".to_owned()),
                ..UpdateCheckV1::default()
            }),
            channel: Some(channel),
            running: "0.4.6",
            capable: true,
            recorded,
            trial: false,
            rescue_copy: false,
            platform: HostPlatform::MacOs,
        },
        &Presenters {
            visited: &[1],
            open: &[1],
            quake: None,
        },
        || TxnId::new([txn; 16]),
    );
    assert!(
        matches!(job.state(), State::Available(_)),
        "{:?}",
        job.state()
    );
    job.answer_verb(Verb::Press, driver, &transport)
        .expect("the press is taken");
    job
}

#[cfg(target_os = "macos")]
fn driver(scene: &Scene, tools: &Arc<TestTools>) -> MacPrepare {
    MacPrepare::with(
        scene.running.clone(),
        Arc::clone(tools) as Arc<dyn Tools>,
        Some(Channel::Ours),
    )
}

/// What the Prepare left behind for the job, read off the disk.
#[cfg(target_os = "macos")]
fn journal_on_disk(home: &Home) -> Journal {
    Journal::parse(&std::fs::read(home.journal()).expect("a journal")).expect("a whole journal")
}

// ── the pure parts ──────────────────────────────────────────────────────────

/// RED (U-27) — **O clears a transaction it gave up — the image detached
/// first — and an ordinary start detaches before it deletes** (the
/// coordinator's ruling, U-17's debt 7).
///
/// MUTATION: drop the `START_DELETES` `DetachMount` row from `EFFECT_RIGHTS`.
#[test]
fn the_detach_is_granted_where_a_transaction_is_deleted() {
    for phase in [PhaseKind::Allocated, PhaseKind::Abandoned] {
        for effect in [
            Effect::DetachMount,
            Effect::DeleteTxnDir,
            Effect::DeleteJournal,
        ] {
            assert!(may(Actor::Old, effect, phase), "O {effect:?} in {phase:?}");
        }
    }
    for phase in [
        PhaseKind::Allocated,
        PhaseKind::Prepared,
        PhaseKind::Abandoned,
        PhaseKind::Retired,
    ] {
        assert!(may(Actor::Start, Effect::DetachMount, phase), "{phase:?}");
    }
    assert!(!may(Actor::Old, Effect::DeleteTxnDir, PhaseKind::Prepared));
    for action in [
        crate::update_txn::StartAction::Retire,
        crate::update_txn::StartAction::Discard,
    ] {
        let effects = action.effects();
        let detach = effects.iter().position(|e| *e == Effect::DetachMount);
        let delete = effects.iter().position(|e| *e == Effect::DeleteTxnDir);
        assert!(
            detach.is_some() && detach < delete,
            "{action:?}: {effects:?}"
        );
    }
}

// ── the road, for real ──────────────────────────────────────────────────────

/// RED (U-27) — **a bundle named `Folio Beta.app` updates only itself**: its
/// home, its stage and its rescue carry its own name, and a sibling
/// `Folio.app` is never touched.
///
/// C.1: "on macOS every path is derived from the actual bundle basename, so a
/// `Folio Test.app` updates itself and not `/Applications/Folio.app`". The
/// image's bundle is `Folio.app`; the transaction must not take its name from
/// there. The whole road runs: download (stand-in), hash, a real attach under
/// the home, the check, `ditto`, the check again, the real clone, `Prepared`.
///
/// MUTATION: in `eligible`, find the home from the image's bundle name
/// (`Home::for_bundle(&bundle.with_file_name(IMAGE_BUNDLE))`).
#[cfg(target_os = "macos")]
#[test]
fn renamed_bundle_updates_only_itself() {
    let scene = Scene::new("renamed", "Folio Beta.app", |_| {});
    let sibling = bundle(&scene.apps, "Folio.app", "0.4.6", "a sibling");
    let sibling_before = listing(&sibling);
    let tools = Arc::new(TestTools::new(&scene.scratch));
    let job = press(&driver(&scene, &tools), scene.release(), 0x27);
    assert!(
        matches!(job.state(), State::Verified(_)),
        "{:?}",
        job.state()
    );

    let home = scene.home();
    let txn = TxnId::new([0x27; 16]);
    assert_eq!(home.root(), scene.apps.join(".Folio Beta.app.folio-update"));
    let stage = home.stage_bundle(txn).unwrap();
    let rescue = home.rescue_bundle(txn).unwrap();
    assert!(stage.ends_with("stage/Folio Beta.app") && stage.is_dir());
    assert!(rescue.ends_with("rescue/Folio Beta.app") && rescue.is_dir());
    assert_eq!(fixture::version_of(&stage), "0.4.7");
    assert_eq!(fixture::version_of(&rescue), "0.4.6");
    assert!(!scene.apps.join(".Folio.app.folio-update").exists());
    assert_eq!(
        listing(&sibling),
        sibling_before,
        "the sibling is untouched"
    );
    assert_eq!(fixture::version_of(&scene.running), "0.4.6");

    let journal = journal_on_disk(&home);
    assert_eq!(journal.txn, txn);
    assert_eq!(
        journal.body.phase,
        Phase::Prepared {
            deferred_launches: 0,
            restart_missed: false
        }
    );
    assert_eq!(journal.header().outcome, HeaderOutcome::None);
    assert_eq!(journal.rescue, rescue.to_str().unwrap());
    let Layout::Bundle { old, new } = &journal.body.layout else {
        panic!("Prepared records both bundles: {:?}", journal.body.layout);
    };
    assert_eq!(
        (old.version.as_str(), new.version.as_str()),
        ("0.4.6", "0.4.7")
    );
    assert_eq!(job.staged().expect("the job holds it").journal, journal);
    assert!(mounted(home.root()).is_empty(), "the image is detached");
    assert!(tools.folders().iter().all(|folder| !folder.exists()));
}

/// RED (U-27) — **a bundle whose folder is a read-only mount — as a
/// translocated bundle's is — is refused as not writable, and nothing is
/// written or fetched.**
///
/// C7: "a translocated bundle (run from a quarantined download without being
/// moved) sits on a read-only randomized mount: Not writable, releases page".
/// The mount here is a small read-only image attached under the test's
/// folder, which is the property translocation has.
///
/// MUTATION: in `eligible`, drop the `may_write_into` answer (take every
/// folder as writable).
#[cfg(target_os = "macos")]
#[test]
fn a_translocated_bundle_is_not_writable() {
    let scratch = Scratch::new("translocated");
    let source = scratch.root.join("source");
    std::fs::create_dir_all(&source).unwrap();
    bundle(&source, "Folio.app", "0.4.6", "a translocated build");
    let image = image_of(&source, &scratch.root.join("translocated.dmg"));
    let point = attach(&image, &scratch.root.join("randomized"));
    let running = point.join("Folio.app");
    let before = listing(&point);

    assert_eq!(
        eligible(&running, Some(Channel::Ours)),
        Err(NotEligible::NotWritable)
    );
    let writable = bundle(&scratch.root, "Folio.app", "0.4.6", "a writable build");
    assert!(eligible(&writable, Some(Channel::Ours)).is_ok());
    assert_eq!(
        eligible(&writable, Some(Channel::NotOurs)),
        Err(NotEligible::NotOurs)
    );

    let tools = Arc::new(TestTools::new(&scratch));
    let release = Arc::new(Release {
        image: image.clone(),
        statement: statement_for(&image),
        refuse: None,
        fetched: Mutex::new(Vec::new()),
    });
    let driver = MacPrepare::with(
        running.clone(),
        Arc::clone(&tools) as Arc<dyn Tools>,
        Some(Channel::Ours),
    );
    let job = press(&driver, Arc::clone(&release) as SharedTransport, 0x28);
    assert!(
        matches!(
            job.state(),
            State::Failed(_, Failure::Stopped(Stop::NotWritable))
        ),
        "{:?}",
        job.state()
    );
    assert!(
        release.fetched.lock().unwrap().is_empty(),
        "nothing fetched"
    );
    assert!(tools.folders().is_empty(), "no download folder");
    assert_eq!(listing(&point), before, "nothing written beside it");
    assert!(!point.join(".Folio.app.folio-update").exists());
}

/// RED (U-27) — **the quarantine a bundle carries on the image is on its copy
/// in `stage/`** (§H: quarantine through the whole path).
///
/// C7: "the updater … must change nothing inside or on the copied bundle — no
/// plist edit, no attribute stripped"; `ditto` carries the attribute, and the
/// check holds the bundle's seal with it on.
///
/// Measured on macOS 26: `ditto --noextattr` and `--noqtn` both keep the
/// quarantine (the system's copy keeps it), so the mutation strips it
/// explicitly.
///
/// MUTATION: in `macos_update::copy_bundle`, after `ditto`, remove the
/// attribute from the copy (`/usr/bin/xattr -d com.apple.quarantine <to>`).
#[cfg(target_os = "macos")]
#[test]
fn quarantine_is_preserved_end_to_end() {
    // No space: `xattr -p` prints one as `\x20`.
    const QUARANTINE: &str = "0081;66f5a1b2;FolioTest;";
    let scene = Scene::new("quarantine", "Folio.app", |new| {
        fixture::run(
            "/usr/bin/xattr",
            &[
                OsStr::new("-w"),
                OsStr::new("com.apple.quarantine"),
                OsStr::new(QUARANTINE),
                new.as_os_str(),
            ],
        );
    });
    let tools = Arc::new(TestTools::new(&scene.scratch));
    let job = press(&driver(&scene, &tools), scene.release(), 0x29);
    assert!(
        matches!(job.state(), State::Verified(_)),
        "{:?}",
        job.state()
    );
    let stage = scene.home().stage_bundle(TxnId::new([0x29; 16])).unwrap();
    let read = fixture::run(
        "/usr/bin/xattr",
        &[
            OsStr::new("-p"),
            OsStr::new("com.apple.quarantine"),
            stage.as_os_str(),
        ],
    );
    assert_eq!(String::from_utf8_lossy(&read.stdout).trim(), QUARANTINE);
}

/// RED (U-42c) — **a bundle whose sealed `FolioMinUpdater` is newer than
/// this build fails as "too old to update itself", not as "not verified",
/// and leaves nothing.**
///
/// Codex, U-SMALL-047 finding 2: the macOS Prepare checked the signature,
/// the version and the architecture and never read the minimum, so a release
/// that needs a newer updater was staged and swapped in. The bundle here is
/// the scene's, signed after its `Info.plist` says it needs 99.0.0.
///
/// MUTATION: in `check`, drop the `this < needed` refusal: the job verifies.
#[cfg(target_os = "macos")]
#[test]
fn a_bundle_that_needs_a_newer_updater_says_this_version_is_too_old() {
    let scene = Scene::new("too-old", "Folio.app", |new| {
        let parent = new.parent().expect("the source folder");
        std::fs::remove_dir_all(new).unwrap();
        bundle_needing(parent, IMAGE_BUNDLE, "0.4.7", "the new build", "99.0.0");
    });
    let tools = Arc::new(TestTools::new(&scene.scratch));
    let job = press(&driver(&scene, &tools), scene.release(), 0x2c);
    assert!(
        matches!(
            job.state(),
            State::Failed(_, Failure::Stopped(Stop::TooOld))
        ),
        "{:?}",
        job.state()
    );
    let home = scene.home();
    assert!(!home.transaction(TxnId::new([0x2c; 16])).exists());
    assert!(!home.journal().exists());
    assert!(mounted(home.root()).is_empty());
}

/// RED (E1-a2) — **a bundle that seals another update protocol, or none, is
/// refused as not verified, and leaves nothing.**
///
/// The Windows Prepare refuses a release whose manifest speaks another
/// protocol, and one whose manifest has no `protocol` line (a malformed
/// manifest), both as *not verified*; the macOS Prepare read only
/// `FolioMinUpdater` and never the `FolioUpdateProtocol` beside it. Each
/// bundle here is the scene's, signed after its `Info.plist` says protocol 2
/// or names no protocol.
///
/// MUTATION: in `check`, drop the `spoken(..)` line: both jobs verify.
#[cfg(target_os = "macos")]
#[test]
fn a_bundle_that_speaks_another_update_protocol_or_none_is_refused() {
    for (case, protocol, seed) in [("protocol 2", Some("2"), 0x2d), ("no protocol", None, 0x2e)] {
        let scene = Scene::new("protocol", "Folio.app", |new| {
            let parent = new.parent().expect("the source folder");
            std::fs::remove_dir_all(new).unwrap();
            bundle_sealing(
                parent,
                IMAGE_BUNDLE,
                "0.4.7",
                "the new build",
                bt_winres::release_manifest::MIN_UPDATER,
                protocol,
            );
        });
        let tools = Arc::new(TestTools::new(&scene.scratch));
        let job = press(&driver(&scene, &tools), scene.release(), seed);
        assert!(
            matches!(
                job.state(),
                State::Failed(_, Failure::Stopped(Stop::Identity))
            ),
            "{case}: {:?}",
            job.state()
        );
        let home = scene.home();
        assert!(!home.transaction(TxnId::new([seed; 16])).exists(), "{case}");
        assert!(!home.journal().exists(), "{case}");
        assert!(mounted(home.root()).is_empty(), "{case}");
    }
}

/// RED (E1-a2) — **the protocol a bundle seals is held to this build's by the
/// Windows archive reader's rule and words, and every refusal says why in one
/// line**: this build's protocol passes and says nothing; another one is
/// *not verified* with the archive reader's own words
/// (`update_archive::Reason::Protocol`); a key that is missing or unreadable,
/// or a value that is no number, is *not verified* in the words of a
/// malformed manifest (`update_archive::Reason::Manifest`), as every archive
/// refusal is a line on Windows. Pure, so it runs everywhere.
///
/// MUTATION: make `spoken` answer `Ok(())` for every number: protocol 2
/// passes. Drop its `note(..)`: no refusal leaves a line.
#[test]
fn the_sealed_protocol_is_held_to_this_builds_as_the_archive_reader_holds_it() {
    let this = bt_winres::release_manifest::PROTOCOL;
    let said = |sealed: Result<String, String>| {
        let mut lines = Vec::new();
        let answer = spoken(sealed, &mut |line| lines.push(line.to_owned()));
        (answer, lines)
    };
    assert_eq!(said(Ok(this.to_string())), (Ok(()), Vec::new()));
    let refused = |line: String| (Err(Stop::Identity), vec![line]);
    assert_eq!(
        said(Ok((this + 1).to_string())),
        refused(format!(
            "Folio: update job — the new bundle is refused: the release speaks update protocol {}, \
             this build {this}",
            this + 1
        ))
    );
    assert_eq!(
        said(Ok("one".to_owned())),
        refused(
            "Folio: update job — the new bundle is refused: the release manifest: its \
             FolioUpdateProtocol `one` is not a number"
                .to_owned()
        )
    );
    assert_eq!(
        said(Err("plutil: no such key (中文 Ω)".to_owned())),
        refused(
            "Folio: update job — the new bundle is refused: the release manifest: its \
             FolioUpdateProtocol could not be read: plutil: no such key (中文 Ω)"
                .to_owned()
        )
    );
}

/// RED (U-27) — **the copy is verified again where it lies**: a copy altered
/// between the two checks is refused, and the transaction leaves nothing.
///
/// §C.2 step 6: "re-verify the staged copy in place … because what gets
/// installed must be what was checked". The stand-in copy changes one sealed
/// file after `ditto`; only the second check can see it.
///
/// MUTATION: in `copy_verified`, drop the second `check` (answer `on_image`).
#[cfg(target_os = "macos")]
#[test]
fn the_copy_is_verified_twice() {
    let scene = Scene::new("twice", "Folio.app", |_| {});
    let tools = Arc::new(TestTools {
        alter_copy: true,
        ..TestTools::new(&scene.scratch)
    });
    let job = press(&driver(&scene, &tools), scene.release(), 0x2a);
    assert!(
        matches!(
            job.state(),
            State::Failed(_, Failure::Stopped(Stop::Identity))
        ),
        "{:?}",
        job.state()
    );
    let home = scene.home();
    assert!(!home.transaction(TxnId::new([0x2a; 16])).exists());
    assert!(!home.journal().exists());
    assert!(mounted(home.root()).is_empty());
}

/// RED (0.4.8 E6, the release read's F6) — **what `Prepared` vouches for is
/// on the medium before `Prepared` is written**: the Prepare makes the staged
/// bundle and the rescue clone durable after the copy and the clone stand in
/// their places and while the journal still says `Allocated`, and only then
/// records `Prepared`.
///
/// MUTATION: in `prepare_on`, drop the `make_durable` loop before the
/// `Prepared` write — nothing is recorded.
#[cfg(target_os = "macos")]
#[test]
fn the_staged_set_is_made_durable_before_prepared_vouches_for_it() {
    let scene = Scene::new("durable", "Folio.app", |_| {});
    let home = scene.home();
    let tools = Arc::new(TestTools {
        journal: Some(home.journal()),
        ..TestTools::new(&scene.scratch)
    });
    let job = press(&driver(&scene, &tools), scene.release(), 0x2e);
    assert!(
        matches!(job.state(), State::Verified(_)),
        "{:?}",
        job.state()
    );
    let txn = TxnId::new([0x2e; 16]);
    let (stage, rescue) = (
        home.stage_bundle(txn).expect("the staged bundle's place"),
        home.rescue_bundle(txn).expect("the rescue clone's place"),
    );
    assert_eq!(
        *tools.durable.lock().unwrap(),
        vec![
            (stage, Some(PhaseKind::Allocated), true),
            (rescue, Some(PhaseKind::Allocated), true),
        ]
    );
    assert!(matches!(
        journal_on_disk(&home).body.phase,
        Phase::Prepared { .. }
    ));
}

/// RED (0.4.8 E6 round 2, plant (i)) — **a staged bundle that cannot be made
/// durable whole is the Prepare's refusal**: one folder of the staged bundle
/// cannot be listed while it is flushed, and the press fails with
/// `Stop::Copy`; `Prepared` is never written — the transaction is abandoned
/// and cleared as a failed copy is.
///
/// MUTATION: in `macos_update::flush_tree_with`, treat a folder `read_dir`
/// refuses as empty — the press reaches `Verified`.
#[cfg(target_os = "macos")]
#[test]
fn a_staged_bundle_that_cannot_be_flushed_whole_is_refused() {
    let scene = Scene::new("unflushable", "Folio.app", |_| {});
    let tools = Arc::new(TestTools {
        unlistable: true,
        ..TestTools::new(&scene.scratch)
    });
    let job = press(&driver(&scene, &tools), scene.release(), 0x2f);
    assert!(
        matches!(job.state(), State::Failed(_, Failure::Stopped(Stop::Copy))),
        "{:?}",
        job.state()
    );
    let home = scene.home();
    assert!(!home.journal().exists(), "no Prepared, no journal left");
    assert!(!home.transaction(TxnId::new([0x2f; 16])).exists());
}

/// RED (U-27) — **every refusal after the journal exists detaches the image
/// and removes the transaction**: a download, an image that is not the one
/// the release statement lists, an attach, an identity, a copy and a clone
/// that fail each leave no mount, no `H/<txn>`, no journal and no download.
/// The identity road is a bundle the statement vouches for that codesign
/// still refuses: the statement is checked in addition, never instead
/// (0.4.10 plan row 102).
///
/// The brief's M1 row, taken by O at once: "detach any mount under `H`,
/// delete `H/<txn>` and the journal". The identity and the copy fail with the
/// image attached; the clone fails after it came off.
///
/// MUTATION: in `abandon`, record `Abandoned` and return without `clear`.
#[cfg(target_os = "macos")]
#[test]
fn every_failure_road_detaches_and_removes_the_txn() {
    let scene = Scene::new("roads", "Folio.app", |_| {});
    let home = scene.home();
    let garbage = scene.scratch.root.join("garbage.dmg");
    std::fs::write(&garbage, b"not a disk image").unwrap();
    let roads: [(Stop, u8); 6] = [
        (Stop::Download, 0x31),
        (Stop::Sums, 0x32),
        (Stop::Mount, 0x33),
        (Stop::Identity, 0x34),
        (Stop::Copy, 0x35),
        (Stop::Clone, 0x36),
    ];
    for (stop, txn) in roads {
        let mut release = Release {
            image: scene.image.clone(),
            statement: statement_for(&scene.image),
            refuse: None,
            fetched: Mutex::new(Vec::new()),
        };
        let mut tools = TestTools::new(&scene.scratch);
        tools.downloads = scene.scratch.root.join(format!("downloads-{txn}"));
        match stop {
            Stop::Download => release.refuse = Some(IMAGE.to_owned()),
            Stop::Sums => release.statement = statement_listing(b"another image"),
            Stop::Mount => {
                release.image = garbage.clone();
                release.statement = statement_for(&garbage);
            }
            Stop::Identity => tools.requirement = "identifier \"another.publisher\"".to_owned(),
            Stop::Copy => tools.fail_copy = true,
            _ => tools.fail_rescue = true,
        }
        let tools = Arc::new(tools);
        let job = press(&driver(&scene, &tools), Arc::new(release), txn);
        assert_eq!(
            job.state(),
            &State::Failed(Some(offer(txn)), Failure::Stopped(stop)),
            "{stop:?}"
        );
        assert!(mounted(home.root()).is_empty(), "{stop:?}: a mount is left");
        assert!(
            !home.transaction(TxnId::new([txn; 16])).exists(),
            "{stop:?}: H/<txn> is left"
        );
        assert!(!home.journal().exists(), "{stop:?}: the journal is left");
        assert!(
            tools.folders().iter().all(|folder| !folder.exists()),
            "{stop:?}: a download is left"
        );
    }
}

/// RED (0.4.11 plan row 11, T-PREPARE-STOP-SAYS-WHY) — **every stop of the
/// macOS Prepare says why in `diagnostics.log`, once, and a stop after the
/// journal exists says it before `Abandoned` is recorded**: a refused
/// download, an image that is not the one the statement lists, an image that
/// will not attach, a mounted bundle whose code signature is refused (the
/// 0.4.10 gate G9's row: before, only its card said anything), a refused copy,
/// a refused rescue clone, a statement no embedded key signed, a layout's own
/// refusal that no check said, and a copy whose channel the road does not take
/// (before anything is written).
///
/// The line is the stop's own words (`update_prepare::stop_line`), said
/// through the road's tools; the journal is read when it is said, and still
/// reads `Allocated`.
///
/// MUTATION: in `prepare_on`, say nothing when the layout's road stops
/// (`let stop = road.stopped(stop);` dropped; plant `plants/plant-k11-P1.py`).
#[cfg(target_os = "macos")]
#[test]
fn every_stop_of_the_prepare_says_why_before_it_gives_the_transaction_up() {
    let scene = Scene::new("says-why", "Folio.app", |_| {});
    let home = scene.home();
    let garbage = scene.scratch.root.join("garbage.dmg");
    std::fs::write(&garbage, b"not a disk image").unwrap();
    let roads: [(Stop, bool, u8); 8] = [
        (Stop::Download, false, 0x51),
        (Stop::Sums, false, 0x52),
        (Stop::Mount, false, 0x53),
        (Stop::Identity, false, 0x54),
        (Stop::Copy, false, 0x55),
        (Stop::Clone, false, 0x56),
        (Stop::StatementRefused, false, 0x57),
        (Stop::Copy, true, 0x58),
    ];
    for (stop, by_the_layout, txn) in roads {
        let mut release = Release {
            image: scene.image.clone(),
            statement: statement_for(&scene.image),
            refuse: None,
            fetched: Mutex::new(Vec::new()),
        };
        let mut tools = TestTools::new(&scene.scratch);
        tools.downloads = scene.scratch.root.join(format!("downloads-{txn}"));
        tools.journal = Some(home.journal());
        match stop {
            _ if by_the_layout => {}
            Stop::Download => release.refuse = Some(IMAGE.to_owned()),
            Stop::Sums => release.statement = statement_listing(b"another image"),
            Stop::Mount => {
                release.image = garbage.clone();
                release.statement = statement_for(&garbage);
            }
            Stop::Identity => tools.requirement = "identifier \"another.publisher\"".to_owned(),
            Stop::Copy => tools.fail_copy = true,
            Stop::StatementRefused => {
                use crate::update_prepare::test_statements::{
                    Signer, signed_statement, statement_of,
                };
                let bytes = std::fs::read(&scene.image).unwrap();
                release.statement = signed_statement(
                    &statement_of(
                        "v0.4.7",
                        (
                            bt_winres::release_statement::MACOS_ARM64,
                            IMAGE,
                            bytes.as_slice(),
                        ),
                        Vec::new(),
                    ),
                    Signer::Foreign,
                );
            }
            _ => tools.fail_rescue = true,
        }
        let tools = Arc::new(tools);
        let driver = if by_the_layout {
            driver(&scene, &tools).laid_out(Arc::new(PrepareRecorder {
                refuse: Some(stop),
                ..PrepareRecorder::default()
            }))
        } else {
            driver(&scene, &tools)
        };
        let job = press_awaited(&driver, Arc::new(release), txn);
        assert_eq!(
            job.state(),
            &State::Failed(Some(offer(txn)), Failure::Stopped(stop)),
            "{stop:?}"
        );
        assert!(!home.journal().exists(), "{stop:?}: the journal is left");
        assert_eq!(
            *tools.said.lock().unwrap(),
            vec![(
                crate::update_prepare::stop_line("v0.4.7", stop),
                Some(PhaseKind::Allocated)
            )],
            "{stop:?}: one line, said before the transaction was given up"
        );
    }

    // Before anything is written: the line, and no journal.
    let tools = Arc::new(TestTools {
        journal: Some(home.journal()),
        ..TestTools::new(&scene.scratch)
    });
    let driver = MacPrepare::with(
        scene.running.clone(),
        Arc::clone(&tools) as Arc<dyn Tools>,
        Some(Channel::Unknown),
    );
    let job = press_awaited(&driver, scene.release(), 0x59);
    assert_eq!(
        job.state(),
        &State::Failed(Some(offer(0x59)), Failure::Stopped(Stop::NotOurs))
    );
    assert!(!home.journal().exists(), "nothing was written");
    assert_eq!(
        *tools.said.lock().unwrap(),
        vec![(
            crate::update_prepare::stop_line("v0.4.7", Stop::NotOurs),
            None
        )],
        "a stop before the journal says why too"
    );
}

// ── a later launch ──────────────────────────────────────────────────────────

/// RED (U-27) — **a prepared transaction is counted at the first launch that
/// does not resume it and discarded at the second — its image detached before
/// its folder goes — and a dead Prepare's `Allocated` one is swept.**
///
/// (b).1 F-17: "It increments `deferred_launches` at each launch that does not
/// resume, discards at 2"; M1: "detach any mount whose mount point is under
/// `H`; delete `H/<txn>` and the journal". A mount left under the
/// transaction's folder — the way a Prepare that died after its attach leaves
/// one — must not stop the deletion.
///
/// MUTATION: in `at_launch`, answer `Counted` without clearing when the count
/// reaches `Abandoned`.
#[cfg(target_os = "macos")]
#[test]
fn a_deferred_transaction_is_discarded_at_two_launches() {
    let scene = Scene::new("deferred", "Folio.app", |_| {});
    let tools = Arc::new(TestTools::new(&scene.scratch));
    let job = press(&driver(&scene, &tools), scene.release(), 0x41);
    assert!(
        matches!(job.state(), State::Verified(_)),
        "{:?}",
        job.state()
    );
    drop(job);
    let home = scene.home();
    let txn = TxnId::new([0x41; 16]);

    let first = on_a_worker({
        let home = home.clone();
        move |worker| match at_launch(worker, &home, crate::update_txn::PreviousRun::Orderly)
            .unwrap()
        {
            AtLaunch::Kept(staged) => staged.journal.body.phase,
            _ => panic!("the first launch counts"),
        }
    });
    assert_eq!(
        first,
        Phase::Prepared {
            deferred_launches: 1,
            restart_missed: false
        }
    );
    assert_eq!(journal_on_disk(&home).body.phase, first);

    let blank = blank_image(&scene.scratch.root.join("left.dmg"));
    attach(&blank, &home.mount_point(txn).unwrap());
    let second = on_a_worker({
        let home = home.clone();
        move |worker| {
            matches!(
                at_launch(worker, &home, crate::update_txn::PreviousRun::Orderly).unwrap(),
                AtLaunch::Discarded
            )
        }
    });
    assert!(second, "the second launch discards");
    assert!(mounted(home.root()).is_empty(), "the image is detached");
    assert!(!home.transaction(txn).exists());
    assert!(!home.journal().exists());

    // M1: a Prepare that died at `Allocated`, with its image still attached.
    let dead = TxnId::new([0x42; 16]);
    let allocated = Journal::allocate(
        dead,
        home.rescue_bundle(dead)
            .unwrap()
            .to_string_lossy()
            .into_owned(),
        Layout::BundleIntent {
            old: BundleIdentity {
                cdhash: Cdhash::new([7; 20]),
                version: "0.4.6".to_owned(),
            },
            to_version: "0.4.7".to_owned(),
        },
    );
    std::fs::write(home.journal(), allocated.encode()).unwrap();
    attach(&blank, &home.mount_point(dead).unwrap());
    let swept = on_a_worker({
        let home = home.clone();
        move |worker| {
            matches!(
                at_launch(worker, &home, crate::update_txn::PreviousRun::Orderly).unwrap(),
                AtLaunch::Swept
            )
        }
    });
    assert!(swept);
    assert!(mounted(home.root()).is_empty());
    assert!(!home.transaction(dead).exists());
    assert!(!home.journal().exists());
}

/// The start's world for a later launch of a waiting transaction: nothing is
/// started, no entrance is removed and nothing is mounted (U-33's `Quiet`).
#[cfg(target_os = "macos")]
#[derive(Default)]
struct Quiet(Vec<String>);

#[cfg(target_os = "macos")]
impl crate::update_startup::World for Quiet {
    fn say(&mut self, line: &str) {
        self.0.push(line.to_owned());
    }

    fn spawn_detached(&mut self, program: &Path, _: &[std::ffi::OsString]) -> std::io::Result<()> {
        panic!("a later launch started {}", program.display())
    }

    fn retire_entrance(&mut self, _: TxnId) -> Result<(), String> {
        panic!("a later launch of a waiting transaction removed an entrance")
    }

    fn mounts_under(&mut self, _: &Path) -> Result<Vec<PathBuf>, String> {
        Ok(Vec::new())
    }

    fn on_a_worker(&mut self, _: crate::update_startup::OffThread) -> std::io::Result<()> {
        panic!("a later launch handed a retirement to a worker")
    }

    fn wait_clock(&self) -> std::sync::Arc<dyn crate::update_apply::WaitClock> {
        panic!("a later launch handed a retirement to a worker")
    }
}

/// RED (U-32) — **with offers on, a macOS launch after "download, Later,
/// close" shows the verified card again from the staged bundle, without any
/// download: `Verified` with the staged version, in the last active window,
/// the staged transaction held — and it does not start the day's check.**
///
/// U-33 wired the job owner's pass into every launch, but on macOS its
/// `Counted` answer only recorded the count while the gate was shut. With the
/// gate on (U-32) a counted set goes through `update_prepare_macos::resume`
/// — the revalidation of U-27, then the version the journal recorded at
/// `Prepared` — for the first time in the product, and M2's "resume
/// (revalidating) or discard after 2 launches" is the Mac's road too. Here the
/// real Prepare stages a signed bundle, the process ends, and a later launch
/// goes down the product's road — the start's pass, `Job::after_start`,
/// `Job::consider` — with no transport at all.
///
/// MUTATION: in `update_prepare_macos::resume`, answer the running bundle's
/// version (`old.version`) instead of the staged one.
#[cfg(target_os = "macos")]
#[test]
fn a_later_macos_launch_shows_the_verified_card_from_the_staged_bundle() {
    let scene = Scene::new("resume-at-launch", "Folio.app", |_| {});
    let tools = Arc::new(TestTools::new(&scene.scratch));
    let pressed = press(&driver(&scene, &tools), scene.release(), 1);
    assert!(
        matches!(pressed.state(), State::Verified(_)),
        "{:?}",
        pressed.state()
    );
    drop(pressed);

    let exe = scene.running.join("Contents").join("MacOS").join("folio");
    let home = Home::of(HostPlatform::MacOs, &exe).expect("a bundle's home");
    assert_eq!(home, scene.home());
    let mut quiet = Quiet::default();
    let crate::update_startup::Verdict::Continue { waiting, .. } = crate::update_startup::run(
        &crate::update_startup::Start {
            own_exe: &exe,
            home: &home,
            argv: &[],
            trial: None,
            failed: None,
            journal_held: None,
        },
        &mut quiet,
    ) else {
        panic!("a start with a waiting transaction continues");
    };
    assert!(quiet.0.is_empty(), "the start said {:?}", quiet.0);
    assert_eq!(waiting.as_deref(), Some(&home), "left for the job owner");

    let checked = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let bundle = scene.running.clone();
    let resumer_tools = Arc::clone(&tools);
    let mut job: Job<u32> = Job::with_offers(true).after_start(
        waiting.map(|home| *home),
        crate::update_txn::PreviousRun::Orderly,
        Box::new(move |worker, staged, channel| {
            resume(worker, staged, &bundle, &*resumer_tools, channel)
        }),
        {
            let checked = Arc::clone(&checked);
            move || checked.store(true, std::sync::atomic::Ordering::SeqCst)
        },
    );
    let presenters = Presenters {
        visited: &[1],
        open: &[1],
        quake: None,
    };
    let gathered = Gathered {
        check: None,
        channel: Some(Channel::Ours),
        running: "0.4.6",
        capable: true,
        recorded: false,
        trial: false,
        rescue_copy: false,
        platform: HostPlatform::MacOs,
    };
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(300);
    let mut said = None;
    loop {
        if let Some(line) = job.consider(gathered.clone(), &presenters, || TxnId::new([0xAA; 16])) {
            said = Some(line);
        }
        if job.state() != &State::Pending(crate::update_job::Pending::AwaitingTransaction) {
            break;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "the launch pass never landed"
        );
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let State::Verified(offer) = job.state() else {
        panic!("the verified card comes back: {:?}", job.state());
    };
    assert_eq!(offer.txn(), TxnId::new([1; 16]), "the transaction's own");
    assert_eq!(offer.to_version(), "0.4.7", "the staged bundle's version");
    assert_eq!(job.card_window(), Some(1), "in the last active window");
    assert_eq!(
        crate::update_card::paint(job.state()).map(|paint| paint.verbs),
        Some(vec![
            crate::update_card::CardVerb::Restart,
            crate::update_card::CardVerb::Later
        ]),
        "the Restart to update card"
    );
    assert!(
        job.staged().is_some(),
        "the staged transaction is the job's"
    );
    assert!(
        install_txn::try_hold(&home.lock(), install_txn::Hold::Exclusive)
            .unwrap()
            .is_none(),
        "the job holds the transaction lock"
    );
    assert_eq!(
        journal_on_disk(&home).body.phase,
        Phase::Prepared {
            deferred_launches: 1,
            restart_missed: false
        },
        "the launch is counted"
    );
    assert!(
        !checked.load(std::sync::atomic::Ordering::SeqCst),
        "a launch that resumed a staged set starts no check (the 24-hour rule)"
    );
    assert!(
        said.as_deref()
            .is_some_and(|line| line.contains("verified again")),
        "{said:?}"
    );
    assert_eq!(
        fixture::version_of(&scene.running),
        "0.4.6",
        "nothing installed changed"
    );
}

/// RED (U-27) — **a staged transaction is revalidated before it is resumed,
/// and a staged bundle changed since it was verified is refused and the
/// transaction discarded.**
///
/// (b).1 F-17: "revalidates (hash, signature, manifest, classification) before
/// any resume". An unchanged stage passes; one resource of the staged bundle
/// changed — its seal broken — does not, and nothing of the transaction is
/// left.
///
/// MUTATION: in `still_valid`, drop the staged bundle's `check`.
#[cfg(target_os = "macos")]
#[test]
fn revalidation_before_resume_refuses_a_changed_image() {
    let scene = Scene::new("revalidate", "Folio.app", |_| {});
    let tools = Arc::new(TestTools::new(&scene.scratch));
    let job = press(&driver(&scene, &tools), scene.release(), 0x43);
    assert!(
        matches!(job.state(), State::Verified(_)),
        "{:?}",
        job.state()
    );
    drop(job);
    let home = scene.home();
    let txn = TxnId::new([0x43; 16]);
    let running = scene.running.clone();
    let stage = home.stage_bundle(txn).unwrap();
    let answers = on_a_worker({
        let (home, tools) = (home.clone(), Arc::clone(&tools));
        move |worker| {
            let AtLaunch::Kept(staged) =
                at_launch(worker, &home, crate::update_txn::PreviousRun::Orderly).unwrap()
            else {
                panic!("the launch counts the prepared transaction");
            };
            let unchanged = revalidate(
                worker,
                *staged,
                &running,
                tools.as_ref(),
                Some(Channel::Ours),
            );
            let Ok(staged) = unchanged else {
                return (false, None);
            };
            std::fs::write(
                stage.join("Contents").join("Resources").join("notice.txt"),
                b"changed while it waited",
            )
            .unwrap();
            let changed = revalidate(
                worker,
                staged,
                &running,
                tools.as_ref(),
                Some(Channel::Ours),
            );
            (true, changed.err())
        }
    });
    assert_eq!(answers, (true, Some(Stop::Identity)));
    assert!(!home.transaction(txn).exists());
    assert!(!home.journal().exists());
    assert!(mounted(home.root()).is_empty());
}

// ── the layout's Prepare (U-41a1) ───────────────────────────────────────────

/// What the road asked of a layout's Prepare, and the journal on disk when
/// it asked: `None` where there was none yet.
#[cfg(target_os = "macos")]
type PrepareCall = (
    &'static str,
    Option<(PhaseKind, crate::update_txn::Adapter)>,
);

/// **A fake layout's Prepare on the macOS road** — the harness U-41b builds
/// Homebrew's on (managed-update §6): every call recorded with the journal on
/// disk, delegated to Folio's own layout unless it is told to refuse with
/// `refuse`.
#[cfg(target_os = "macos")]
#[derive(Clone, Default)]
struct PrepareRecorder {
    calls: Arc<Mutex<Vec<PrepareCall>>>,
    refuse: Option<Stop>,
}

#[cfg(target_os = "macos")]
impl PrepareRecorder {
    fn calls(&self) -> Vec<PrepareCall> {
        self.calls.lock().unwrap().clone()
    }
}

#[cfg(target_os = "macos")]
impl PreparePoint for PrepareRecorder {
    fn carried(&self, road: &Road<'_>) -> Result<Option<crate::update_txn::Carried>, Stop> {
        Ours.carried(road)
    }

    fn allocated(&self, road: &Road<'_>, old: &BundleIdentity) -> Layout {
        self.calls.lock().unwrap().push(("allocated", None));
        Ours.allocated(road, old)
    }

    fn prepare(
        &self,
        worker: &WorkerCtx,
        road: &Road<'_>,
        home: &Home,
        places: [&Path; 3],
        old: BundleIdentity,
        carried: Option<&crate::update_txn::Carried>,
    ) -> Result<Layout, Stop> {
        let on_disk = std::fs::read(home.journal()).ok().map(|bytes| {
            let journal = Journal::parse(&bytes).unwrap();
            (journal.body.phase.kind(), journal.body.adapter)
        });
        self.calls.lock().unwrap().push(("prepare", on_disk));
        match &self.refuse {
            Some(stop) => Err(*stop),
            None => Ours.prepare(worker, road, home, places, old, carried),
        }
    }
}

/// RED (U-41a1, managed-update §1.1 R1–R2, §1.3) — **the press calls the
/// Prepare of the layout its channel names once, with the journal at
/// `Allocated` on disk and naming that adapter, and records its answer at
/// `Prepared`; a layout that refuses abandons the transaction and leaves no
/// mount, no `H/<txn>` and no journal.**
///
/// The fake delegates to Folio's own layout, so the road is the real U-27
/// Prepare over a real image; the refusal's abandonment is the road's,
/// common to every layout (`update_prepare::abandon`).
///
/// MUTATION: in `prepare_on`, acquire through `Ours` in place of the layout
/// the adapter names (`layout.prepare` → `Ours.prepare`) — the recorder hears
/// no `prepare`, and the refusing layout's press is `Verified`.
#[cfg(target_os = "macos")]
#[test]
fn the_press_calls_the_prepare_of_the_layout_its_adapter_names_and_a_refusal_abandons() {
    let scene = Scene::new("layout-prepare", "Folio.app", |_| {});
    let tools = Arc::new(TestTools::new(&scene.scratch));
    let recorder = PrepareRecorder::default();
    let job = press(
        &driver(&scene, &tools).laid_out(Arc::new(recorder.clone())),
        scene.release(),
        0x41,
    );
    assert!(
        matches!(job.state(), State::Verified(_)),
        "{:?}",
        job.state()
    );
    assert_eq!(
        recorder.calls(),
        vec![
            ("allocated", None),
            (
                "prepare",
                Some((PhaseKind::Allocated, crate::update_txn::Adapter::Ours))
            ),
        ]
    );
    let journal = journal_on_disk(&scene.home());
    assert_eq!(
        journal.body.phase,
        Phase::Prepared {
            deferred_launches: 0,
            restart_missed: false
        }
    );
    assert_eq!(journal.body.adapter, crate::update_txn::Adapter::Ours);
    assert!(matches!(journal.body.layout, Layout::Bundle { .. }));
    drop(job);

    let scene = Scene::new("layout-refuses", "Folio.app", |_| {});
    let tools = Arc::new(TestTools::new(&scene.scratch));
    let recorder = PrepareRecorder {
        refuse: Some(Stop::Copy),
        ..PrepareRecorder::default()
    };
    let job = press(
        &driver(&scene, &tools).laid_out(Arc::new(recorder.clone())),
        scene.release(),
        0x42,
    );
    assert_eq!(
        job.state(),
        &State::Failed(Some(offer(0x42)), Failure::Stopped(Stop::Copy))
    );
    let home = scene.home();
    assert!(mounted(home.root()).is_empty(), "no mount is left");
    assert!(!home.transaction(TxnId::new([0x42; 16])).exists());
    assert!(!home.journal().exists(), "the journal is removed");
    assert_eq!(
        recorder.calls().last(),
        Some(&(
            "prepare",
            Some((PhaseKind::Allocated, crate::update_txn::Adapter::Ours))
        ))
    );
}

// ── Homebrew's layout (0.4.8 D1, U-41b) ─────────────────────────────────────

/// A copy the cask's marker says Homebrew installed, with no uninstall hook.
#[cfg(target_os = "macos")]
fn homebrew() -> Channel {
    Channel::Managed {
        manager: crate::install_channel::Manager::Homebrew,
        uninstall_hook: false,
    }
}

/// The marks a Homebrew copy whose Caskroom is `caskroom` carries.
#[cfg(target_os = "macos")]
fn marks(caskroom: &Path) -> crate::update_txn::Carried {
    crate::update_txn::Carried {
        install: Some(HOMEBREW_MARKER.as_bytes().to_vec()),
        caskroom: Some(caskroom.to_str().unwrap().as_bytes().to_vec()),
    }
}

/// RED (D1, managed-update M1, §2.2 `Prepare`, R3) — **a Homebrew copy at
/// the app target its Caskroom records takes the road: its press records
/// the adapter and the cask's two marks byte for byte at `Allocated`, and
/// carries them onto the staged bundle, which still passes its signature
/// check — and Homebrew is never run.**
///
/// The marks belong to the bundle directory, which the exchange replaces:
/// carried, they make the new bundle the copy Homebrew installed for the
/// next start's channel, the next update's R-H2 and the uninstall row. The
/// stand-in `brew` sits where Homebrew keeps it beside the Caskroom, refusing
/// whatever it is asked; the road leaves no call of it.
///
/// MUTATION: in `Homebrew::prepare`, drop `carry(stage, carried)?` — the
/// staged bundle has no marks.
#[cfg(target_os = "macos")]
#[test]
fn a_homebrew_copys_press_records_its_marks_and_carries_them_onto_the_staged_bundle() {
    let scene = Scene::new("hb-carry", "Folio.app", |_| {});
    let prefix = scene.scratch.root.join("homebrew 前缀");
    let caskroom = homebrew_install(&prefix, "0.4.6", &scene.running);
    let calls = fake_brew(&prefix);
    let tools = Arc::new(TestTools::new(&scene.scratch));
    let driver = MacPrepare::with(
        scene.running.clone(),
        Arc::clone(&tools) as Arc<dyn Tools>,
        Some(homebrew()),
    );
    let job = press_as(&driver, scene.release(), 0x41, homebrew(), true);
    assert!(
        matches!(job.state(), State::Verified(_)),
        "{:?}",
        job.state()
    );
    let home = scene.home();
    let journal = journal_on_disk(&home);
    assert_eq!(journal.body.adapter, Adapter::Homebrew);
    assert_eq!(journal.body.marker, Some(marks(&caskroom)), "M1: recorded");
    let stage = home.stage_bundle(TxnId::new([0x41; 16])).unwrap();
    let carried = crate::install_channel::homebrew_marks(&stage).expect("the staged marks");
    assert_eq!(
        (carried.marker.as_deref(), carried.caskroom.as_deref()),
        (
            Some(HOMEBREW_MARKER.as_bytes()),
            Some(caskroom.to_str().unwrap().as_bytes())
        ),
        "M1: carried byte for byte"
    );
    let Layout::Bundle { new, .. } = &journal.body.layout else {
        panic!("{:?}", journal.body.layout);
    };
    let (verifier, staged, recorded) = (Arc::clone(&tools), stage.clone(), new.clone());
    on_a_worker(move |worker| {
        assert_eq!(
            verifier.verify(worker, &staged),
            Ok(()),
            "the marks are outside the seal"
        );
        assert_eq!(identity(worker, &staged).unwrap(), recorded);
    });
    assert!(!calls.exists(), "Homebrew is never run");
}

/// RED (D2, managed-update revision (f)) — **the carry writes only the
/// attributes that the old bundle actually had.** A marker-only copy stays
/// marker-only and a Caskroom-only copy stays Caskroom-only; Folio does not
/// compose the missing mark.
///
/// MUTATION: in `carry`, skip the install-marker arm — the marker-only staged
/// bundle is missing the one mark it was meant to carry.
#[cfg(target_os = "macos")]
#[test]
fn a_homebrew_carry_writes_each_existing_attribute_and_no_missing_one() {
    let scratch = Scratch::new("hb-one-mark");
    for (tag, carried) in [
        (
            "marker",
            crate::update_txn::Carried {
                install: Some(HOMEBREW_MARKER.as_bytes().to_vec()),
                caskroom: None,
            },
        ),
        (
            "caskroom",
            crate::update_txn::Carried {
                install: None,
                caskroom: Some(b"/opt/homebrew/Caskroom/folio".to_vec()),
            },
        ),
    ] {
        let bundle = scratch.root.join(tag).join("Folio.app");
        std::fs::create_dir_all(&bundle).unwrap();
        carry(&bundle, &carried).unwrap();
        let marks = crate::install_channel::homebrew_marks(&bundle).unwrap();
        assert_eq!(marks.marker, carried.install, "{tag}: marker");
        assert_eq!(marks.caskroom, carried.caskroom, "{tag}: Caskroom");
    }
}

/// RED (D1, managed-update M2, §3.2 F12) — **a marker that changed on the
/// running bundle after `Allocated` abandons the Prepare before anything is
/// armed: *Nothing changed.*, no journal, no `H/<txn>`, no mount.**
///
/// The journal recorded the bytes the manager wrote; carrying other bytes
/// would make Folio the composer of the marker (`docs/RULES.md` §41). The
/// stand-in rescue clone, which runs after `Allocated`, writes the running
/// bundle's marker over.
///
/// MUTATION: in `Homebrew::prepare`, drop the `still != *carried` refusal —
/// the press reaches `Verified`.
#[cfg(target_os = "macos")]
#[test]
fn a_marker_that_changed_since_allocation_abandons_before_armed() {
    let scene = Scene::new("hb-remark", "Folio.app", |_| {});
    let prefix = scene.scratch.root.join("homebrew 前缀");
    homebrew_install(&prefix, "0.4.6", &scene.running);
    let tools = Arc::new(TestTools {
        remark: true,
        ..TestTools::new(&scene.scratch)
    });
    let driver = MacPrepare::with(
        scene.running.clone(),
        Arc::clone(&tools) as Arc<dyn Tools>,
        Some(homebrew()),
    );
    let job = press_as(&driver, scene.release(), 0x43, homebrew(), true);
    assert_eq!(
        job.state(),
        &State::Failed(Some(offer(0x43)), Failure::Stopped(Stop::Copy))
    );
    let home = scene.home();
    assert!(!home.journal().exists(), "abandoned and cleared");
    assert!(!home.transaction(TxnId::new([0x43; 16])).exists());
    assert!(mounted(home.root()).is_empty());
    assert_eq!(fixture::version_of(&scene.running), "0.4.6");
}

/// RED (D1, managed-update §2.2 R-H2, §3.2 F11, E-M6) — **a marked bundle
/// that is not the app Homebrew's Caskroom records — a copy moved elsewhere
/// — is refused before anything is written, and each copy has a home of its
/// own: the recorded one takes the road in its own home, the other's stays
/// absent.**
///
/// The marker travels with a copy made by hand; the Caskroom's link is what
/// says which path is Homebrew's live app. A road run at the copy would
/// replace a bundle Homebrew does not track while its own app stays old.
///
/// MUTATION: in `install_channel::recorded_target`, answer `Ok(())` without
/// comparing the link's target with the bundle — the copy's press is taken.
#[cfg(target_os = "macos")]
#[test]
fn a_moved_or_second_marked_bundle_keeps_the_command() {
    let scene = Scene::new("hb-moved", "Folio.app", |_| {});
    let prefix = scene.scratch.root.join("homebrew 前缀");
    let caskroom = homebrew_install(&prefix, "0.4.6", &scene.running);
    let elsewhere = scene.scratch.root.join("搬走 moved");
    std::fs::create_dir_all(&elsewhere).unwrap();
    let copy = elsewhere.join("Folio.app");
    fixture::run(
        "/usr/bin/ditto",
        &[scene.running.as_os_str(), copy.as_os_str()],
    );
    mark(&copy, &caskroom);
    assert!(crate::install_channel::homebrew_record(&scene.running).is_ok());
    assert_eq!(
        crate::install_channel::homebrew_record(&copy).map(drop),
        Err("the Caskroom records another app")
    );

    let tools = Arc::new(TestTools::new(&scene.scratch));
    let at_copy = MacPrepare::with(
        copy.clone(),
        Arc::clone(&tools) as Arc<dyn Tools>,
        Some(homebrew()),
    );
    let job = press_as(&at_copy, scene.release(), 0x44, homebrew(), true);
    assert_eq!(
        job.state(),
        &State::Failed(Some(offer(0x44)), Failure::Stopped(Stop::NotOurs))
    );
    let copy_home = Home::for_bundle(&copy).unwrap();
    assert_ne!(copy_home, scene.home(), "each copy its own home");
    assert!(!copy_home.root().exists(), "nothing written for the copy");

    let at_target = MacPrepare::with(
        scene.running.clone(),
        Arc::clone(&tools) as Arc<dyn Tools>,
        Some(homebrew()),
    );
    let job = press_as(&at_target, scene.release(), 0x45, homebrew(), true);
    assert!(
        matches!(job.state(), State::Verified(_)),
        "{:?}",
        job.state()
    );
    assert!(scene.home().journal().exists());
    assert!(!copy_home.root().exists());
}

/// RED (D1, managed-update §2.2 R-H2, HB7) — **Homebrew's record is read as
/// Homebrew reads it**: the installed version is the one whose
/// `.metadata/<version>/<timestamp>` has the greatest timestamp and holds
/// the caskfile; its `Folio.app` link — relative or absolute — names the
/// app; a custom app folder is honoured because the link records it; and a
/// missing Caskroom attribute, a version with no caskfile or a link to
/// another app is no record of this one.
///
/// MUTATION: in `install_channel::installed_version`, keep the *least*
/// timestamp (`stamp.name < *name`) — the older version's link is read.
#[cfg(target_os = "macos")]
#[test]
fn homebrews_record_is_read_as_homebrew_reads_it() {
    let scratch = Scratch::new("hb-record");
    let apps = scratch.root.join("自定义 Apps");
    std::fs::create_dir_all(&apps).unwrap();
    let app = bundle(&apps, "Folio.app", "0.4.6", "the installed build");
    let other = bundle(&scratch.root, "Folio.app", "0.4.5", "another app");
    let prefix = scratch.root.join("prefix");
    let caskroom = homebrew_install(&prefix, "0.4.6", &app);
    let record = crate::install_channel::homebrew_record(&app).unwrap();
    assert_eq!(
        record.evidence,
        crate::install_channel::HomebrewRecordEvidence::Attribute
    );
    assert_eq!(
        record.marks.marker.as_deref(),
        Some(HOMEBREW_MARKER.as_bytes())
    );
    assert_eq!(
        record.marks.caskroom.as_deref(),
        Some(caskroom.to_str().unwrap().as_bytes())
    );

    // An older version whose timestamp is earlier does not count, and one
    // whose timestamp is later does.
    record_version(&caskroom, "0.4.5", "20260901120000.000", &other);
    assert!(crate::install_channel::homebrew_record(&app).is_ok());
    record_version(&caskroom, "0.4.4", "20261010120000.000", &other);
    assert_eq!(
        crate::install_channel::homebrew_record(&app).map(drop),
        Err("the Caskroom records another app")
    );
    std::fs::remove_file(caskroom.join(".metadata/0.4.4/20261010120000.000/Casks/folio.json"))
        .unwrap();
    assert_eq!(
        crate::install_channel::homebrew_record(&app).map(drop),
        Err("the Caskroom records no installed version"),
        "the greatest timestamp holds no caskfile: Homebrew counts nothing installed"
    );
    std::fs::remove_dir_all(caskroom.join(".metadata/0.4.4")).unwrap();

    // A relative link is joined to its folder, as `Moved#move_back` joins it.
    let link = caskroom.join("0.4.6").join("Folio.app");
    std::fs::remove_file(&link).unwrap();
    fixture::run(
        "/bin/ln",
        &[
            OsStr::new("-s"),
            OsStr::new("../../../../自定义 Apps/Folio.app"),
            link.as_os_str(),
        ],
    );
    assert!(crate::install_channel::homebrew_record(&app).is_ok());

    fixture::run(
        "/usr/bin/xattr",
        &[
            OsStr::new("-d"),
            OsStr::new(crate::install_channel::CASKROOM_ATTRIBUTE),
            app.as_os_str(),
        ],
    );
    // The default prefixes are injected, never the host's own Caskrooms: on a Mac where Folio is
    // installed with Homebrew the real defaults would record an app and the answer would depend on
    // the machine the test runs on.
    let absent_arm = scratch
        .root
        .join("opt")
        .join("homebrew")
        .join("Caskroom")
        .join("folio");
    let absent_intel = scratch
        .root
        .join("usr")
        .join("local")
        .join("Caskroom")
        .join("folio");
    assert_eq!(
        crate::install_channel::homebrew_record_in(&app, [&absent_arm, &absent_intel]).map(drop),
        Err("the default Caskrooms record no app"),
        "a custom prefix without its attribute is not discovered"
    );
}
