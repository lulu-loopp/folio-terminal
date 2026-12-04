# Releasing

## Two release tiers: quick and full

**From 0.4.12 a release takes one of two tiers** (owner ruling, 2026-12-02:
fewer tests now and faster iteration, the full gates at key versions, and our
own copy updated first). Up to 0.4.11 every release ran the whole gate phase —
the 0.4.10 run-book's G1–G11, which 0.4.11 ran again — and that phase is days
of guest and Mac time for a release whose changes may be a handful of fixes.
What made it affordable to cut is that every landing already passes the Mac
gate and CI before it reaches `main`, so the tree a release is cut from is green
on both systems; the tiers differ only in what is run on the packaged candidate.

**The tier is decided at the version commit and written at the top of the
release's run-book, in one line with its reason**, for instance *Tier: quick —
no change to the updater, the install and uninstall roads, the release tooling
or the statement format since 0.4.11; macOS package: yes, the put-away fix
reaches the macOS build*. A release fix landed after the version commit that touches one of
the full tier's triggers makes the release full, and the line is rewritten.

### The full tier

**Taken by every key version** — 0.5.0, 0.6.0, every version whose minor or
major number moves — **and by any version that changed, since the last published
release**: the updater (the check, the Prepare, the applier, the trial and the
hand-over, on either system); the install and uninstall roads (`uninstall.cmd`,
`folio --uninstall`, the scoop hooks, the cask's marker and zap); the release
tooling (`scripts/release/` and the release workflows); or the format of the
release statement.

It runs the gate phase as 0.4.10 and 0.4.11 ran it, G1–G11: the smoke on both
clean guests; the update roads — the candidate's own updater into a rehearsal
successor with the statement's refusal rows, and the published releases into
the candidate; the release's checklist of what is new; the lockdown,
load and scoop rows; the once-per-release ignored probes on the build machine;
the Mac signing; the Mac rehearsal; the clean-user pass; and the gate report,
every row with its verdict and the evidence that decided it.

### The quick tier

**The default from 0.4.12.** Its rows have stable names, so that a run-book cites
them rather than describing them again:

| row | what | where | time |
| --- | --- | --- | --- |
| **Q1** archive smoke | `smoke.ps1 -ArchiveOnly` over the packaged candidate: the archive's entries against the release manifest its own `folio.exe` carries; nothing is started | the release machine | about 10 min |
| **Q2** update road | on one clean Windows guest, the previous published release installed from its published bytes (`install-candidate.ps1`); the candidate offered to it through a local feed carrying the candidate's signed statement (`--update-feed`); downloaded, the statement verified, applied, restarted, the trial committed and handed over (`run-row.ps1`, row `happy`); then the rollback road once (row `rollback`): the trial ended, the previous release back with its card | a clean guest | about 1 h |
| **Q3** publish | **Making the release page** and **the release order**, below, unchanged | the release machine | — |

**Q2 is never skipped.** A release whose updater cannot take the next one
cannot be repaired from outside: 0.4.8's copies, whose signing certificate was
revoked after publication, refuse every update, nothing published since can
change that, and their readers move only by downloading by hand. The full tier
runs the same road too, before publication.

Nothing else of G1–G11 runs in the quick tier: no release checklist, no second
guest, no lockdown, load or scoop rows, no Mac rehearsal.

**The Mac package is built, signed and notarised only when it is needed**: at a
key version, or when the changes since the last release that carried a Mac
package reach the macOS build — code only macOS compiles, or shared code whose
change a Mac copy would see. A change confined to Windows-only code does not.
Otherwise the release ships Windows only and the Mac stays on the last Mac
package: the page carries the Windows lane's four files and the statement pair,
six in all, with no `SHA256SUMS-macos.txt`; the statement lists the
`windows-x64` asset and its members alone, which its grammar accepts (it is what
`release-statement.ps1 -WindowsOnly` writes for a rehearsal feed today); and the
cask in the tap keeps naming the last Mac package.

**That is not yet what the shipped copies and the release tools do, so until
0.4.12's plan has settled the following, every release carries a Mac package**:

1. **The update check offers by tag alone.** It reads the newest `tag_name` from
   the releases list, and a Mac copy's eligibility asks nothing about the
   release's files. A Windows-only version would be offered to every Mac copy
   that updates itself: from 0.4.10 the Prepare stops on *The update is not
   vouched for.* (the statement lists no `macos-arm64` file), and earlier copies,
   which name the image and `SHA256SUMS-macos.txt` from the tag, stop at the
   download. The check has to offer only a release that carries this
   platform's file; and the Mac copies that predate that change will still be
   offered a Windows-only release and fail, which nothing published can change.
2. **`/releases/latest/download/Folio-macos-arm64.dmg` resolves on the release
   GitHub calls latest**, so a Windows-only latest answers 404 there, and the
   product page, which takes the newest release, loses its Mac download the
   same way.
3. **The tools assume both halves.** `release-statement.ps1` refuses a page
   without the image unless given `-WindowsOnly`, which is documented as a
   rehearsal switch; `update-manifests.ps1 -FromRelease` reads
   `SHA256SUMS-macos.txt` and renders the cask with the bucket, so it cannot run
   over a page without one; and **Release note shape** puts both assets on the
   download line.

Two more items are open for the same plan. **Q2's feed**: `make-feed.ps1`
refuses a successor whose patch number is below 1000, the mark of a rehearsal
version, so the candidate itself needs a road into a local feed — for instance
a feed made from the signed release directory, whose statement is the one the
page will carry. **What Q2 covers**: the previous release's Prepare, and the
candidate's trial, commit, hand-over and rollback; the candidate's own Prepare
is first used by the next release's Q2, after it has shipped, where the full
tier's G3 runs it before.

### Our own copy first, in both tiers

**Once the candidate is packaged and its statement signed, it is installed on
the owner's own machine and used for a day or two before it is published.** A
one-command script backs up the copy that is there and copies the archive's
members over it; the owner runs it after quitting Folio. The gates run
meanwhile, and publication waits for both: the gates' verdict, and the owner's
word after those days. A fault found in them is a release fix — a new candidate,
which runs its tier's rows again. The script is not in the repository yet; it
is owed by 0.4.12's plan.

## The tag

`v<version>` or `v<version>-preview`, and the version is the one in
`[workspace.package]`. The workflow refuses anything else, because the tag and
the manifest are one claim: the archive is `folio-<version>-windows-x64.zip`
(`folio-<version>-windows-x64-unsigned.zip` for a release packed without a
signature), the disk image is `Folio-<version>-macos-arm64.dmg`, the release
statement names the tag and the version, and `folio --version` answers
`<version>` out of either — so a tag naming a version the tree does not carry
would put three different numbers in front of the same reader.

**`-preview` is a release channel and not a second claim.** Every release so far
has been tagged that way over a manifest with no suffix — `v0.1.0-preview` over
`0.1.0`, `v0.1.1-preview` over `0.1.1` — and the suffix says who the build is
for, not what it is. The manifest does not carry it; nothing in the archive
carries it; only the tag and the release page do.

**No public document carries a versioned download link, and that is deliberate.**
`README.md`, `README.zh-CN.md` and the two `docs/install` documents send a
reader to `/releases` and name the assets as
`folio-<version>-windows-x64.zip` and `Folio-<version>-macos-arm64.dmg`, with
the angle brackets standing where a number used to. A link to
`/releases/download/v<version>-preview/<asset>` was a second copy of the claim
the tag and the manifest already make, it went stale the same way, and a stale
one is worse than none because it works and hands somebody an old build. So
there is nothing to bump at release-prep time — check instead that no document
has grown a versioned link back.

**The link that does not go stale is `/releases/latest/download/<asset>`, and
from the next release every page carries the two assets it needs.** GitHub
resolves that address by asset *name*, so it can only find a name that is the
same in every release: `package.ps1` writes `folio-windows-x64.zip` beside
`folio-<version>-windows-x64.zip`, and `dmg.sh` writes `Folio-macos-arm64.dmg`
beside the image the rename gives the long name to. Each pair is one set of
bytes copied by the packaging step itself and covered by the same checksum file,
so the two names on a page cannot come apart. A download link written anywhere
outside this repository takes this form:

```
https://github.com/lulu-loopp/folio-terminal/releases/latest/download/folio-windows-x64.zip
https://github.com/lulu-loopp/folio-terminal/releases/latest/download/Folio-macos-arm64.dmg
```

**`/releases/latest` is the release GitHub calls latest, which is never a
pre-release.** Every release up to and including v0.4.0-preview was published
with `--prerelease`, so on that repository the address answered 404. **From
v0.4.1 on, a release is published without `--prerelease`** (owner ruling,
2026-09-15): the tag keeps its `-preview` suffix and the release note still
says preview, but GitHub marks the release *Latest*, the two links above
answer, and the repository's front page shows the newest release. The
`-preview` suffix itself stays until 1.0. `README.md` and the two
`docs/install` documents keep sending readers to `/releases`, which always
answered. The product page does not depend on the flag either way: its script
asks the API for the list of releases and takes the newest, which is the same
endpoint the update check reads — what the stable names buy there is a download
address it does not have to rewrite each time.

## The workflow

The shipped Windows executable is now built by `build-release.yml`; follow
[Windows CI release and candidate builds](WINDOWS-CI-RELEASE.md) to dispatch,
fetch, verify, sign and package it. The workstation does no compilation in the
normal release path. The section below describes the separate rehearsal.

**A release is built with `FOLIO_UPDATER=on`, and nothing else is** (0.4.6
ticket U-8). `crates/bt-app/build.rs` compiles that variable into the binary as
whether the copy may update itself; `on` is the only value it takes, unset or
empty builds a copy that never will, and any other value stops the build. So it
is set at the build invocation and cannot be added later by packaging or
signing: `build-release.yml` sets it on a `v*` tag push, and on a dispatch only
when given `-f updater=true` (a release dispatched by ref, or the updater-test
candidate); the macOS release build below carries it on its `cargo build` line;
`release.yml`, `ci.yml` and every candidate leave it unset. `smoke.ps1` reads the
answer from the `diagnostics.log` header (`updater on` / `updater off`):
`-ExpectSigned` requires `on`, a signed candidate is smoked with
`-ExpectSigned -Updater off`, and CI's two smoke runs pass `-Updater off`. It is
a capability the bytes carry, not proof of where they came from, and it is only
half of the rule. **The other half is the release statement** (0.4.10 plan row
102): a copy takes an update only when the release's `RELEASE-STATEMENT.txt`
verifies with a release key the running copy embeds and every byte it downloads
is the statement's. A copy no longer has to be Authenticode-signed to update
itself, and a release no longer has to be signed to be taken as one: the
statement is what vouches for it (**The release statement**, below).

`.github/workflows/release.yml` has a Windows job, `archive`, and two ways in.
**Neither of them publishes anything**, and the job holds no permission that
would let it. It builds, runs the licensing gates against the tree it is
building, writes the bill of materials, packs the archive, starts the executable
it just packed, and keeps what it made as a **workflow artifact**.

**A tag push** is the one that matters: it says that this commit — the one
somebody named — builds green and packs a complete archive. What it leaves
behind is not the release. The release is signed and the artifact is not, and
both carry the same file names, so the artifact stays inside the run where
nobody arrives at it by following a download link.

It used to draft the release and attach that artifact to it. On 0.2.1 the draft
that appeared on the tag held the runner's unsigned files under the exact names
the signed ones carry, and it was one button away from being published as the
real thing; it was deleted, and the release was rebuilt by hand from the signed
files. The step is gone rather than repaired, because there is no version of
"attach the unsigned build to the release page" worth leaving in a file.

**A manual run** — Actions → Release → Run workflow, or
`gh workflow run release.yml --ref <branch>` — does the same thing on the branch
you point it at. It takes one optional input, `tag`: give it `v0.2.0-preview` and
the tag-versus-manifest check runs exactly as it would on the real tag, which is
how a tag that would be refused is found out about before it is pushed; leave it
empty and nothing is claimed, so the run is just a rehearsal of the archive.

Use it before every release, and after touching anything the job depends on.
This workflow ran red on `v0.1.0`, `v0.1.1` and `v0.2.0-preview` — three tags,
the same failure each time, seconds into the run — because several of its steps
exist nowhere else and the only way to exercise them was to tag something. The
failure itself was that this file installed the compiler its own way and that way
had stopped working; both files now call `.github/actions/toolchain`, which reads
the channel out of `rust-toolchain.toml`, so CI and the release build cannot
disagree about the compiler again. The release job passes it `cache: false`: what
this job produces is what people run, and a cache is a set of files from another
run that nothing here verifies.

## The three scripts

The release workflow runs three scripts in this order, and each of them can be
run by hand exactly as it runs there:

| script | what it produces |
| --- | --- |
| `scripts/release/sbom.ps1` | the bill of materials, written into the output directory |
| `scripts/release/package.ps1` | `folio-<version>-windows-x64.zip` — `folio-<version>-windows-x64-unsigned.zip` without `-Sign` — with `folio.msix` and the executable both in it, a copy of it called `folio-windows-x64.zip` (that name either way), and `SHA256SUMS.txt` over everything beside it — **after emptying the output directory**, apart from that bill of materials, and refusing to empty one that holds anything this lane did not write. It checks the two ConPTY files for Microsoft's signature with or without `-Sign` |
| `scripts/release/smoke.ps1` | starts the executable that was built and checks the seven things a green build can still be broken about, and refuses an output directory holding a file from another release |

**The archive's members are one list, and `folio.exe` carries their hashes**
(0.4.6 ticket U-9). `scripts/release/archive-members.txt` names the ten files and
where each comes from; `package.ps1` packs from it, and `crates/bt-app/build.rs`
reads it to embed the release manifest `FOLIO_RELEASE_MANIFEST` in every Windows
`folio.exe` — the name, SHA-256 and size of each member but `folio.exe` itself
and `folio.msix`, plus the version, archive root, update protocol and oldest
updater (`bt_winres::release_manifest`). The executable's signature therefore
signs the other eight files. `package.ps1` reads the manifest out of the file
(`scripts/release/release-manifest.ps1`, `LoadLibraryExW` as a data file; the
executable is never started) and refuses to pack a member that is missing,
unlisted or differs, naming it; `smoke.ps1` checks the packed archive's entries
against the manifest in the archive's own `folio.exe`, and `smoke.ps1
-ArchiveOnly` does only that and starts nothing. Adding a file to the archive is
one line in the list, and the next build carries it. On macOS the bundle's seal
already covers every file; the update protocol and oldest updater travel as the
`FolioUpdateProtocol` and `FolioMinUpdater` keys of `Info.plist`, filled by the
same renderer as the version. `scripts/release/package-tests.ps1` packs a real
archive from a development build and checks both refusals (it needs `cargo build
-p bt-app` and the Windows SDK's `makeappx`, and starts nothing).

## What gets published

**Every final asset on a release page comes off the machine that packed it.**
The Windows executable and SBOM originate in the verified CI build; local
signing and packaging produce the final archive. `target/release-package` on that machine is the whole of
it: what the three scripts leave there — after `package.ps1 -Sign` has signed the
executable and the package, when the signing service is there to sign — with the
macOS assets and the release statement added to it, is exactly what a reader
downloads. `gh release
create` is handed that directory and no list is written down anywhere, so there
is no second naming of assets to disagree with it, and nothing is hand-picked out
of `dist/`.

**Which is why `package.ps1` empties that directory before it writes into it.**
Handing `gh` a directory makes it impossible to leave an asset out, and exactly
as impossible to leave one behind: on the 0.4.0 run the directory still held
0.3.0's archive and 0.3.0's `SHA256SUMS.txt`, and the upload was one command
away from carrying two releases. Everything under `target/release-package` is
generated, so everything goes — the one exception is this version's
`folio-<version>.cdx.json`, which `sbom.ps1` wrote minutes earlier and which
`SHA256SUMS.txt` then covers. **The macOS assets are fetched into that directory
after `package.ps1` has run**, and `smoke.ps1` is the second net: it refuses to
run at all if the directory holds a file whose name carries a version other than
the one in `Cargo.toml`.

**And it empties what this lane writes, by name.** The archive (either
spelling), the copy of it under the stable name, `SHA256SUMS.txt`, a
`folio-<version>.cdx.json`, the three macOS assets, the release statement and
its signature, and the two directories the packing step works in: anything else in
that directory is refused with its own name rather than deleted, because
`-Output` is a parameter and the day somebody points it at a folder of their own
is the day "empty the previous release" would have meant "empty that folder".
Move the stranger out, or point `-Output` somewhere this lane owns.

The workflow builds the same directory on a runner and keeps it as a workflow
artifact. That copy is unsigned and its file names are identical, so it is never
uploaded anywhere a stranger can reach. It is there to be compared against — the
same file list, the same notices, the same version, from the same commit — and
then left where it is.

| asset | what it is |
| --- | --- |
| `folio-<version>-windows-x64.zip` | the ten files, in one folder; `folio-<version>-windows-x64-unsigned.zip` when packed without `-Sign` |
| `folio-windows-x64.zip` | the same bytes, under the name `/releases/latest/download/` resolves |
| `SHA256SUMS.txt` | one line for each of the other three, in the format `sha256sum -c` reads |
| `folio-<version>.cdx.json` | the CycloneDX bill of materials `sbom.ps1` writes |

**Four from the Windows lane, and `folio.msix` is not one of them.** It was an asset of its own up to
0.2.2, beside the copy of itself in the zip, and what that bought was people
downloading it on its own: a file called `folio.msix` on a release page reads as
an installer, and a package registered against the folder it was downloaded into
names a path with no `folio.exe` at it. It is in the archive, where the
executable it points at is, and `package.ps1` packs it in a working directory it
takes away again rather than leaving a second copy behind.

The MPL-2.0 crate archive is not an asset either. `option-ext` is reached
through `dirs` → `dirs-sys`, and section 3.2 asks that the Source Code Form be
available to recipients and that they be told how to get it, which
`THIRD-PARTY-NOTICES.md` does by naming the exact version, the crates.io address
it is served from, and the SHA-256 `Cargo.lock` records for those bytes.

`SHA256SUMS.txt` cannot carry its own hash, so it is three lines over the other
three files. **Two of those three lines carry the same hash**, because the
archive and the copy of it are the same bytes under two names: a reader who
fetched either can check what they have against the line that names it. A
`sha256sum -c` run in a folder holding one of them reports the rest as missing —
the bill of materials always was one of those — and says `OK` for the file that
is there.

**Two come last, and they are what an updater reads first**:
`RELEASE-STATEMENT.txt` and `RELEASE-STATEMENT.txt.sig`, written and checked by
`scripts/release/release-statement.ps1` once both halves are in the directory
(**The release statement**, below). Neither is in a checksum file: the
statement is the list of hashes, and its signature is what vouches for it.

Three more assets come from the Mac and are fetched into the same directory —
`Folio-<version>-macos-arm64.dmg`, the copy of it called
`Folio-macos-arm64.dmg`, and the `SHA256SUMS-macos.txt` beside them; see
**macOS** below. **Both checksum files carry bare file names**, the hash, two
spaces and the name of the file, so that `sha256sum -c` or `shasum -c` works in
the folder a reader downloaded into. That is what `package.ps1` writes and what
`scripts/release/macos/checksums.sh` writes; 0.4.0's macOS file was made by
`shasum` on a path instead, read `target/macos-package/Folio-…`, and had to be
rewritten by hand before the page went up.

`scripts/release/smoke-tests.ps1` is `smoke.ps1`'s own self-test, and it is
about the one part of that script a green release does not exercise: the paths
it is handed. It builds nothing, signs nothing and starts nothing — each case
runs `smoke.ps1` in a child shell that was started in the repository and then
walked into a scratch folder, which is the one arrangement under which a
relative path has two answers, and reads the path the refusal names. Six of its
cases are about the other question the door answers — which file the package is
— and they build a zip of each shape rather than describing one: a `-Msix`
naming the archive, one naming the package, one naming a zip that is neither,
and the three the default takes when no `-Msix` is given at all (a package
beside the executable, the archive in the package directory, and neither, where
the refusal has to name both places). Three more are check 6's reading of the
shell's answer about the tray icon (`tray-place.ps1`): S_OK is an icon shown,
S_FALSE an icon in the overflow (what Windows 10's default notification area
answers), and anything else no icon, while the run is put away and after it
exits. CI runs it in `release-script-tests`; run it after changing how
`smoke.ps1` reads its arguments or the shell's answers.

Everything below is about the one step that is not in that workflow, because it
needs a person: signing.

## What signs what, on both platforms

Two chains over the same source, operated in two places in this document — the
Windows one immediately below, the macOS one in the macOS section further down.

| | |
| --- | --- |
| **Windows** | `folio.exe` and `folio.msix`, signed through Microsoft's Artifact Signing service. The service holds the key, there is no `.pfx` in this project, and every signature carries a countersigned time stamp because the certificate is valid for three days. The subject is `CN=Weiyi Shi, O=Weiyi Shi, L=Ann Arbor, S=mi, C=US`, the same holder the executable's own `LegalCopyright` names. |
| **macOS** | `Folio.app` and the disk image around it, signed with a **Developer ID Application** certificate issued to the same holder, with the hardened runtime, a secure timestamp and the entitlements in `packaging/macos/entitlements.plist` — every key in that file `false`, no exceptions taken. Both are then **notarized** by Apple and the ticket **stapled** to each, so a reader's machine can check the signature with the network off. `Folio.app.dSYM` is built beside the bundle and archived with the tag; it is not published and never goes inside the application. |

**From 0.4.10 the release key, and not either identity, is what in-app updates
check** (0.4.10 plan row 102). A running Folio takes an update only when the
release's statement verifies with a release key it embeds (**The release
statement**, below); Authenticode is never a condition of it. What the Windows
identity still decides is what Windows does with the program — SmartScreen,
Smart App Control, and whether `folio.msix` can be registered — and two
sentences. The Ready card of an update whose staged `folio.exe` is not signed by
this subject through this certificate profile says *Windows may warn about this
update.* before **Restart** installs it; and Settings > About → Version of a
running copy that Windows reads as not so signed says *This copy is not signed
by Microsoft's signing service.* (nothing, when this machine cannot establish
the certificate's revocation). So renaming the subject, recreating the certificate
profile, or a suspended or revoked signing account no longer stops an update
anywhere. **Copies from 0.4.6 to 0.4.9 still check the identity**: they accept a
downloaded `folio.exe` or `folio.msix` only from the same subject and the same
certificate-profile EKU as their own signature (`bt_platform::trust` in those
releases), so for them an identity change, or a release packed without a
signature, is an update they refuse; their readers move by downloading the
release by hand, and the release notes say so.

### The release statement

`RELEASE-STATEMENT.txt` is ASCII, LF lines, one fact a line, in the grammar
`bt_winres::release_statement` owns: the version and the tag, the oldest
version that may update to it (`min_from`, the `min_updater` the archive's
`folio.exe` carries), whether the Windows files carry our service's signature
(`authenticode`), the key ids it retires, each asset's SHA-256, size, platform
and name, and every member of the Windows archive with its SHA-256 and size.
`RELEASE-STATEMENT.txt.sig` is the 64 raw bytes of an Ed25519 signature (RFC
8032, no pre-hash) over it, by one of the two release keys every build embeds:

| slot | public key (raw, hex) |
| --- | --- |
| `live` | `479ac1675798e54583a1163e610c86543b4d836bf09f407a52fa362f783d589a` — signs every release |
| `spare` | `5781dbbf901cb05345e98000e0b59bead96d1a2455b92973aefa2502b762df59` — kept off every signing machine; signs only the release that retires the live key |

The private halves are never in this repository, the trace folder or CI. A
statement is signed with OpenSSL by the key holder, at OpenSSL's own passphrase
prompt, and checked before anything is uploaded:

```powershell
# 1. Write the statement from the package directory (both halves in it). It prints
#    the signing command, with the key file left for the key holder to name.
./scripts/release/release-statement.ps1
# 2. The key holder signs (OpenSSL 3; -rawin because Ed25519 signs the message itself).
openssl pkeyutl -sign -inkey <the live key file> -rawin `
    -in target/release-package/RELEASE-STATEMENT.txt -out target/release-package/RELEASE-STATEMENT.txt.sig
# 3. Check the directory against the signed statement. Mandatory: nothing is uploaded until this passes.
./scripts/release/release-statement.ps1 -Signature target/release-package/RELEASE-STATEMENT.txt.sig
```

Step 3 runs `check-release-statement verify`, the product's own grammar and
embedded keys, built with the release from the same commit (`cargo build
--release --locked -p bt-winres --features release-key,inflate --bin
check-release-statement`; `-CheckBinary` names another path). After the page is
published, the `published` job of `release.yml` makes the same check over what
the page serves, compiled from the tag's source with no secret; red there is a
release to take down. Anyone can check by hand with stock OpenSSL: the public
key as DER is `302a300506032b6570032100` followed by the 32 bytes above, and

```
openssl pkeyutl -verify -pubin -inkey live.der -keyform DER -rawin -in RELEASE-STATEMENT.txt -sigfile RELEASE-STATEMENT.txt.sig
```

answers `Signature Verified Successfully`; the hashes in the statement are then
the `sha256sum` of each file.

**A release packed without a signature is still a release.** Its archive is
named `-unsigned` and its statement says `authenticode false`; 0.4.10 and later
take it as an update and say on the card that Windows may warn. It is smoked
with `-Updater on` and without `-ExpectSigned`. Its notes say what Windows will
show: a SmartScreen warning on first start; on a machine with Smart App Control
enforced, a blocked `folio.exe`, which an update turns into *Previous version
restored.*; and an Explorer menu row that cannot register, because an unsigned
`folio.msix` cannot be.

Neither chain puts a key, a password or a team identifier in this repository.
The Windows one holds the key in a service the owner signs in to; the macOS one
holds it in a keychain on the owner's machine, and `packaging/macos/.gitignore`
refuses a `.p12` and a `.p8` at the place they would land.

## Signing

**This section is the Windows chain.** Folio is signed by Microsoft's
**Artifact Signing** service — the service that
used to be called Trusted Signing. There is no `.pfx` anywhere in this project
and there is not going to be one. The service holds the key, issues a
certificate that is valid for **three days**, and signs on request for whoever
Azure says may use the certificate profile.

`scripts/release/sign.ps1` is the whole of the integration.
`scripts/release/package.ps1 -Sign` calls it.

### What signs, and what is only checked

`folio.exe` and `folio.msix` are signed, in one call to `sign.ps1` — `signtool`
signs a package with the command line it signs an executable with. `conpty.dll`
and `OpenConsole.exe` are Microsoft's, and they arrive from Microsoft's own
package already signed by Microsoft; putting our signature over theirs would
replace a statement Windows already trusts with a newer and weaker one.
`package.ps1` checks that the signature they came with is still valid and
still time stamped, with or without `-Sign` (from 0.4.10 the updater no longer
asks a downloaded release's sidecars for it, so packaging is where it is read),
and signs neither. The five text files in the archive — the
two licences, the notices, the trademark note and `folio-here.cmd` — carry no
signature because no text file can.

The package needs its signature more than the executable needs its own. An
unsigned `folio.exe` is a program Windows warns about and then runs; an unsigned
`folio.msix` **cannot be registered at all**, so a release that ships one has an
Explorer menu row that fails for everybody who turns it on.

### One-time preparation

1. **A Windows SDK**, for `signtool.exe`. Any install of the SDK that includes
   the signing tools will do, as long as it is **10.0.22621.755 or newer** —
   `sign.ps1` picks the newest x64 one under `Windows Kits\10\bin` and refuses an
   older one by name. An older `signtool` does not fail loudly: it ignores the
   signing library, looks in the machine's own certificate store instead, and
   reports that it found no certificate there.

   The same install is where `makeappx.exe` comes from, and `package.ps1` finds
   it the same way — so a machine that can sign a release can also pack one, and
   a machine with no SDK is refused by both with a sentence naming the SDK.

2. **The .NET 8 runtime, x64.** The signing library is a .NET 8 assembly hosted
   inside `signtool`'s native process. Missing, it is the failure Microsoft's own
   troubleshooting page describes as "signing fails with no error code";
   `sign.ps1` checks for it first and says so instead.

3. **The Azure CLI**, `winget install -e --id Microsoft.AzureCLI`. It is not the
   only way to be signed in — the library asks `DefaultAzureCredential`, which
   also reads a service principal out of `AZURE_TENANT_ID`, `AZURE_CLIENT_ID` and
   `AZURE_CLIENT_SECRET` — but it is the way a person at a laptop does it.

   **A shell opened before the CLI was installed does not have it on PATH**, and
   that is not an error you get to read: the library runs `az` by name from
   inside `signtool`, and a `signtool` that cannot find it stops on a prompt
   nobody is watching until somebody kills the run. It happened on the first
   signature this project made. `sign.ps1` now looks in the CLI's standard
   install location when the name does not resolve, puts that directory in front
   of this process's PATH, checks that the name resolves afterwards, and says so.
   With no CLI on the PATH and none in that location it refuses and names what to
   install, rather than starting a run that will hang.

4. **Sign in, as the account that holds the role.** Signing is authorised by the
   **Artifact Signing Certificate Profile Signer** role on the certificate
   profile, granted in the Azure portal to whoever is going to sign. That account,
   and no other:

   ```
   az login --scope "https://management.core.windows.net//.default"
   az account set --subscription <the subscription the signing account is in>
   ```

   That opens a browser and asks for the second factor. **`--use-device-code` is
   not an alternative here**: this tenant refuses the device code flow, and what
   comes back from it is a sign-in that `az account show` answers for and that
   cannot get a token — which is the failure below. The second line is only
   needed when the account can see more than one subscription. Nothing about this
   sign-in is written into the repository: no token, no subscription, no
   address.

   **A sign-in lasts hours, not days.** When it lapses, `sign.ps1` says so and
   prints the pair of lines to run, with this machine's tenant already in them;
   it asks for a token before it starts `signtool` precisely because `signtool`
   does not report an expired sign-in, it waits on one.

5. **Microsoft's signing library** is fetched by `sign.ps1` itself, from
   nuget.org, into `%LOCALAPPDATA%\Folio\artifact-signing\<version>\`. It is
   never committed — see `/tools/` in `.gitignore` — and the version it fetches
   is pinned in the script, so the tool that signed a release can be named later.

### Every release

```powershell
az login --scope "https://management.core.windows.net//.default"   # once per few hours
./scripts/release/fetch-ci-build.ps1 -Ref <full-commit-or-tag> -Out target/ci-unsigned -Account <login>
./scripts/release/fetch-ci-build.ps1 -Ref <full-commit-or-tag> -Out target/ci-unsigned -Account <login> -Apply
Copy-Item target/ci-unsigned target/ci-signing -Recurse
./scripts/release/package.ps1 -Binary target/ci-signing -Sign
./scripts/release/smoke.ps1 -Exe target/ci-signing/folio.exe -ExpectSigned
```

**Four lines, each run once, with nothing to fill in.** There is no version in
any of them: the one in `Cargo.toml` is read by every step that needs it, and a
recipe carrying a number is a recipe that is wrong from the day after it is
written.

`package.ps1 -Sign` signs `folio.exe` where the build left it and `folio.msix`
where it packed it, *before* the archive is built and before `SHA256SUMS.txt` is
written, so the hash published beside the archive is the hash of the signed bytes
and the executable `smoke.ps1` starts afterwards is the executable that ships.

**`package.ps1` empties `target/release-package` before it writes**, keeping only
the `folio-<version>.cdx.json` that `sbom.ps1` just wrote, and it names every
file it clears away. So run `sbom.ps1` first — the order above is the order —
and do not put anything in that directory before this line: it is emptied, and
the macOS assets belong there after it, not before.

**`-Msix` is not passed, because `smoke.ps1` looks in both places the package is
ever in.** Beside the executable is where it is for everybody who receives one —
the archive holds both files in one folder — and on the machine that packed the
release there is no loose copy at all: the package is in the zip and nowhere
else. So the default is the loose `folio.msix` beside `-Exe` when there is one,
and otherwise the release archive in `-PackageDirectory`, out of which the
package is taken into `-Artifacts` and those bytes checked. It settles which of
the two it was handed by opening the file rather than by reading its name,
because an msix is a zip as well. With neither there, `-ExpectSigned` refuses at
the door and names both places it looked.

That default is the repair for the 0.4.2 run, where the documented line was
typed without `-Msix` and refused with a path — `target/release/folio.msix` —
that cannot exist on a machine that has just packed a release. `-Msix` is still
read, and it is the way to check a package that is somewhere else: an extracted
download, a `dist/` build, an archive fetched from a workflow run.

A relative path there is read from the directory the shell is standing in, and
so are `-Exe` and `-Artifacts`: all three are made absolute before anything
reads them. They have to be, because a relative path has two answers on Windows
— PowerShell resolves one against `$PWD` and .NET resolves it against the
process's own directory, which `Set-Location` never moves — and a shell that
walked into a second checkout gets one answer from the check that the file is
there and the other from the reader two hundred lines later. That is how the
line above failed in a worktree on the 0.2.1 run, naming a folder nobody typed.
A `-Msix` naming a file that is not there is now refused at the door rather than
carried on.

`-ExpectSigned` makes `smoke.ps1` refuse an executable that is not signed, is
signed by somebody else, or is signed without a time stamp, and refuse a package
that is unsigned, untimestamped, signed by a different certificate than the
executable, or declaring a `Publisher` that is not that certificate's subject.
Leave it off for an ordinary build, which is unsigned and is meant to be.

To sign something without touching the original — a build in `dist/`, say —
`sign.ps1` takes `-OutDir` and signs copies placed there:

```powershell
./scripts/release/sign.ps1 -Files dist\folio-next31.exe -OutDir target\signed
```

### What the signature looks like

The certificate is issued to the same holder the two licence files and the
executable's own `LegalCopyright` name:

```
CN=Weiyi Shi, O=Weiyi Shi, L=Ann Arbor, S=mi, C=US
```

`sign.ps1` prints that subject after every signature, and `smoke.ps1
-ExpectSigned` reads the holder out of the executable's `LegalCopyright` and
refuses a certificate that does not name them — so there is no second copy of
the name for the two to drift apart on.

### The time stamp is not optional

An Artifact Signing certificate is **valid for three days**. A signature made
without a countersigned time stamp verifies for those three days and then stops
verifying, on machines nobody here is sitting at. `sign.ps1` always passes
`/tr http://timestamp.acs.microsoft.com`, and both it and `smoke.ps1
-ExpectSigned` refuse a signature with no time stamper on it rather than
believing a signature that happens to be young.

This is also why the short certificate lifetime is not a reason to re-sign
anything: a time-stamped signature outlives the certificate that made it, and an
archive already published never needs signing again.

### Naming a different account

Three names decide where the request goes, and none of them is a secret. They
default to this project's, and move by parameter or by environment variable —
the parameter wins:

| variable | parameter | default |
| --- | --- | --- |
| `FOLIO_SIGN_ENDPOINT` | `-Endpoint` | `https://eus.codesigning.azure.net` (East US) |
| `FOLIO_SIGN_ACCOUNT` | `-Account` | `folio-sign` |
| `FOLIO_SIGN_PROFILE` | `-CertificateProfile` | `folio-public` |

The endpoint's region has to be the account's region. A mismatch is answered with
a 403 and not with a redirect.

### When it will not sign

`sign.ps1 -DryRun` resolves every tool, says which credential the library is
going to find, asks that credential for the two tokens a real run needs, writes
the metadata, prints the exact `signtool` command it would run, and stops.
Everything that can be misconfigured before a signature is asked for is visible
in that output, and the signing service is never asked for one. A dry run reports
the token and does not refuse on it: it answers questions and decides nothing.

| what you see | what it is |
| --- | --- |
| `not signed in to Azure` | the CLI is here but nobody is signed in at all. The script prints the `az login` line to run. |
| `no Azure CLI and no service principal` | nothing here can authorise anything. Install the CLI and open a new shell. Refused rather than started, because the alternative is a run that hangs. |
| `the Azure sign-in cannot get a token` | the CLI still has a profile, but it has expired — `az account show` answers and a token request does not. `sign.ps1` asks for one before it starts `signtool`, because `signtool` does not report this and waits instead. The refusal prints the two lines to run, with this machine's tenant already in them. |
| a browser sign-in that is asked for and never arrives | this tenant **refuses the device code flow**, so `az login --use-device-code` produces a sign-in that cannot get a token. Use `az logout` and then `az login --tenant <the tenantId az account show prints> --scope "https://management.core.windows.net//.default"`, which opens a browser and asks for the second factor. |
| `the signing service did not respond` | `signtool` was still running `-TimeoutSeconds` after it started — 180 seconds by default — and was killed. Nothing was signed. A signature that is going to be made is made in seconds, so this is a run that was waiting for something it was never going to get. |
| a run that hangs with no output | this is what the rows above exist to prevent, and the timeout bounds what is left of it. If it still happens, `signtool` is waiting on a credential prompt: kill it, and check that `az` resolves by name in the same shell. |
| HTTP 401 | the sign-in expired between the token check and the request. Sign in again with the `az login` line above. |
| HTTP 403 | the account is signed in but may not use this profile: check the role assignment, the account and profile names, and that the endpoint's region matches the account's. |
| `no certificates were found that met all the given criteria` | `signtool` never loaded the signing library and fell back to the local certificate store — an SDK older than 10.0.22621.755, or the wrong architecture. |
| nothing at all, and a failure | the .NET 8 runtime is missing. `sign.ps1` checks for it, so this only happens if the check is bypassed with `-DlibDir`. |

### Testing the integration without signing anything

`scripts/release/sign-tests.ps1` runs twenty cases against `sign.ps1` — the
metadata it assembles, the flags it passes, that `-OutDir` never writes back over
what it was given, that verification passes a signed file and refuses a tampered
one, that an Azure CLI which is installed but not on the PATH is put there and
resolves by name afterwards, that a run with no sign-in refuses early and names
the command to run, that a sign-in which can no longer get a token is refused
with this machine's own tenant in the command it prints, and that a `signtool`
which never answers is killed and reported.

**It signs nothing.** Three of the cases hand it a `signtool` that is not one — a
few lines of C#, compiled by the compiler that ships with the .NET Framework,
which writes down the arguments it was given and sleeps when it is told to. That
is what lets a case say "signtool was never started" and mean it, and what lets
the timeout be tested without waiting three minutes for a real one.

It reads the sign-in state out of an `AZURE_CONFIG_DIR` it writes itself, so it
says the same thing on a machine somebody is signed in on. The token cases do
reach the sign-in service, because asking for a token is the thing under test;
they reach nothing else, and a machine with no network reads them as a refusal,
which is the same answer.

### Making the release page

Last, and only from the machine that just signed: the release is created by hand,
out of the directory the signed files are in.

The directory comes first, both platforms, with the four things 0.4.0 was
caught out by written into the steps they belong to:

1. **The Mac lane** — build, `bundle.sh`, `sign.sh --no-spctl`, `notarize.sh`,
   `dmg.sh`, the rename, `checksums.sh`. **The owner runs this half themselves,
   at the Mac, in Terminal** — not over ssh and not from an agent's session:
   `codesign` reaches into a keychain, and a session that has not unlocked one
   is answered `errSecInternalComponent` however many times it is retried (and
   `notarytool` with `keychainLocked`). Everything before `sign.sh` and the
   whole of the Windows lane can be driven from anywhere; from `sign.sh` to
   `checksums.sh` is a person at the machine. Gatekeeper is asked **once**, by
   `notarize.sh` after it staples, and that assessment is the one that must
   pass; `sign.sh`'s own is informational and never fatal. `bundle.sh` refuses a
   binary that is not this version at this commit, and a bundle missing any of
   the four documents. `dmg.sh` writes `Folio-macos-arm64.dmg` beside the image,
   and the rename moves both. `checksums.sh` writes `SHA256SUMS-macos.txt` with
   **bare file names**.
2. **The Windows lane** — fetch and verify the CI build as described above,
   then `package.ps1 -Binary target/ci-signing -Sign`, which copies the CI SBOM and
   **empties `target/release-package`** before it writes, then `smoke.ps1`.
   Without the signing service, `package.ps1 -Binary target/ci-signing` alone:
   the archive is then `-unsigned`, and `smoke.ps1` runs without
   `-ExpectSigned` and with `-Updater on`.
3. **Fetch the three macOS assets** — `Folio-<version>-macos-arm64.dmg`,
   `Folio-macos-arm64.dmg` and `SHA256SUMS-macos.txt` — from the Mac into
   `target/release-package`. After 2, never before it: step 2 empties that
   directory.
4. **Look at the directory.** Seven files — the four from the Windows lane and
   the three from the Mac — and every version in a name is this release's.
   Re-run `smoke.ps1` if anything was moved in or out since it last ran: it
   refuses a directory carrying another release's version.
5. **The release statement** — `release-statement.ps1`, the key holder's
   signature, and `release-statement.ps1 -Signature`, as **The release
   statement** above has them. Nine files then, and the last check passed;
   anything moved in or out after it means writing and signing the statement
   again.

Then **the release order** (0.4.7, U-41e0). **The tap and the bucket are
written and read back before the page is published, and every write that
landed is put back if the page does not go out.** Until 0.4.6 the page went up
first and the two manifests after it, so for as long as that took `brew
upgrade` and `scoop update` offered the previous version to a machine Folio had
already updated. In this order, the window between the manifests and the page
is one where the managers name a version whose download still answers 404 —
both download before they uninstall or relink anything, so an install stays as
it was — and steps 5 and 7 close it if the release does not go out.

1. **Draft.** `gh release create --draft`, below, over that directory. The body
   is **copied from the file in `docs/plans/release/`**, with its first line —
   the banner saying what the file is — dropped; see **Release note shape**.
   Then **verify the assets on the draft.** **A published release is immutable
   in every way that matters**: the tag is what `/releases/latest` and every
   link in the note resolve through, the checksum files and the two
   distribution manifests are all about these exact bytes, and an asset
   replaced afterwards is an asset some people already have under a hash that
   no longer matches. Deleting the release and making it again is not a repair
   either — the tag has been fetched, the download counters reset, and anyone
   who installed in between has a build nothing describes. So the draft is
   where the file list, the version in every name, the note's links and the
   checksums are read.
2. **Render.** `./scripts/release/update-manifests.ps1 -Version <version>
   -FromRelease` renders the cask and the bucket file from the **draft's**
   checksum files and release statement — the statement names each asset, so
   an `-unsigned` archive is the URL the bucket gets, and each name's hash must
   agree between the two (`gh release download` reads a draft for an account
   that may push to this repository). Read the difference it prints.
3. **Save.** `./scripts/release/update-manifests.ps1 -Version <version>
   -FromRelease -Apply -Account <login>`. Before either write it saves, for
   both repositories, the exact bytes each file holds now and its blob id, to
   `target/release-package/manifests-before.json`, and prints the path. That
   file is **the record**; keep it until the page is published.
4. **Apply and read back.** The same command writes both files, each over the
   blob id it saved, and reads both back and compares them with what it
   rendered. Exit 0 means both repositories hold this release's files.
5. **On any failure, it puts them back.** If a write or a read-back fails,
   every write that landed is written back from the record, over the blob id
   that write left, and both repositories are read back as the saved pair. Exit
   1 and *nothing published; both manifests are back to what they were*: fix
   what the output names and go again from step 2. **Exit 3 is a release
   incident** — a write-back failed or was refused, or the repositories do not
   read back as the saved pair: do not publish, and follow **Distribution
   manifests ▸ A release incident** below.
6. **Publish the page** — the button, on the draft. From here the releases
   list names the version, and the update check offers it. Then check the
   managers: `brew fetch --cask lulu-loopp/folio/folio` downloads the image
   and compares the hash, and `scoop install folio` from the bucket does the
   same for the archive, so each either agrees with the page or says which of
   the two is wrong. Publication starts `release.yml`'s `published` job, which
   reads the page back against its statement; it has to go green.
7. **If publication fails, or the release is abandoned** after step 4, put the
   manifests back — **the release is not left with a tap or a bucket naming a
   draft**:

   ```powershell
   ./scripts/release/update-manifests.ps1 -Revert target/release-package/manifests-before.json -Account <login>
   ```

   It writes the saved files back over the blob ids step 4 left and reads both
   back: exit 0 and *both manifests are back to what they were*, or exit 3, the
   same release incident. It leaves a repository that already holds its saved
   file alone, so running it again is harmless. `-Apply` run again is harmless
   too: over a pair it already wrote it says *already applied; the record is left
   as it is* and exits 0; over one file it already wrote it writes only the
   other, and keeps that file's saved bytes from the earlier record.
8. **winget.** Once the page is published: the version's folder under
   `packaging/winget/manifests/`, validated, and a pull request to
   `microsoft/winget-pkgs` — **winget ▸ What to change for a release**,
   **Validating before submitting** and **Submitting** below. The page is never
   held for winget, and a winget copy keeps the **Copy** row in 0.4.7.

```powershell
# The version is read and not typed. It is in [workspace.package], and the tag,
# the title and the note's file name are all built out of that one line — which
# is the same rule the scripts follow and the reason none of them takes a
# version on the command line.
$manifest = Get-Content -Raw Cargo.toml
$version = [regex]::Match($manifest, '(?ms)^\[workspace\.package\].*?^\s*version\s*=\s*"([^"]+)"').Groups[1].Value
$tag = "v$version-preview"

# The body, which is the repo file with its first line — the banner saying what
# the file is — and the blank line after it taken off. See **Release note
# shape** below.
$note = "docs/plans/release/release-note-$tag.md"
$body = Join-Path ([IO.Path]::GetTempPath()) 'folio-release-body.md'
[IO.File]::WriteAllText($body, (((Get-Content -LiteralPath $note) | Select-Object -Skip 2) -join "`n") + "`n")

$assets = @(Get-ChildItem target/release-package -File | ForEach-Object { $_.FullName })
$arguments = @('release', 'create', $tag) + $assets + @(
    '--draft',
    '--title', "Folio $version",
    '--notes-file', $body)
& gh @arguments
```

The list is built and splatted rather than written on one line: `gh` is a native
command, and an array interpolated into one takes its own view of quoting the day
a path has a space in it. `--draft` because a person reads the page and presses
the button, and because the manifests are written between the two (steps 2–5). No `--prerelease`: from v0.4.1 the release is the one GitHub calls
latest, so `/releases/latest` answers (see **The tag** above); the update check
reads the list endpoint and is unaffected either way.

**The assets are whatever is in that directory, and the directory is the
release machine's build.** Nothing is typed out, so nothing can be left out; nothing is fetched
from a workflow run, so an unsigned file cannot arrive under a signed file's
name. Compare the two if you like — the workflow artifact from the tag's run has
the same file list, the same notices and the same version — but upload the local
one.

## Release note shape

**From 0.4.1 the release body has a fixed shape, and the long prose lives in
`CHANGELOG.md`.** A release page is read on a phone, in a notification, and by
somebody deciding in four seconds whether this release is worth their afternoon;
0.4.0's body ran to several screens of paragraphs, and almost all of them were
the changelog entry again, one directory away. So the page carries the short
form and links to the long one, and nothing is written twice.

`docs/plans/release/TEMPLATE.md` is the skeleton, and
`docs/plans/release/release-note-v<version>-preview.md` is this release's copy of
it. **That file is the published body**, which is what its first line says:

```
> The body of the GitHub Release for this version, as published.
```

That line is the only thing in the file that is not published — it is dropped,
with the blank line after it, on the way to `--notes-file`. There is no draft
banner and no "not final yet" in the body, because the file is edited until it
is right and then published as it stands.

The shape, in order:

1. **`# Folio <version>`**, and nothing above it.
2. **The download line** — the zip, `(Windows 10 1809+ / 11, 64-bit)`, a middle
   dot, the dmg, `(macOS 14+, Apple silicon)`. **Both name this release's own
   assets at this release's tag, and not `/releases/latest/download/`**: the page
   is about one build, and a fixed-name link on it would hand a reader of an
   older page whatever shipped since. The fixed names are for pages that are
   about Folio rather than about a version. Then the Chinese download line,
   and a link to the Chinese note. Both Chinese lines are written by the
   translation lane; in `TEMPLATE.md` they are empty.
3. **`## Highlights`** — three to five bullets, one sentence each, about what a
   reader can now do. No file names, no flags, no crate names.
4. **`## Changes`** — `### Added`, `### Changed`, `### Fixed`, each a short list
   with one line per item. **No paragraphs.** An item that needs a paragraph to
   be honest has a paragraph in `CHANGELOG.md`, and the line here is the
   sentence that sends a reader there.
5. **One `<details>` block**, summarised
   `Install notes (SmartScreen, Gatekeeper, checksums, the release statement)`,
   holding what used to be the *Download and verify* section: the asset tables,
   the first-run warnings for each system, the commands that check a download
   against the checksum file, and how to check the release statement. Collapsed, because it is read once by the people who need it and
   scrolled past by everybody else.
6. **The last line**: `Full changelog:` with a link into `CHANGELOG.md` **pinned
   to this release's tag**, at the version's own anchor, and a compare link from
   the previous tag to this one. Pinned to the tag rather than `main` for the
   reason no public document carries a versioned download link: a link that
   moves is a link that tells a reader of 0.4.1 what 0.6 changed.

A `## Known issues` list, when there is one, goes between **Changes** and the
`<details>` block, under the same rule as everything above it: short bullets,
one line each.

## Distribution manifests

Two repositories describe this release's assets to a package manager, and both
are written **before** the page is published and read back, with the draft
already holding the assets they name (**Making the release page ▸ the release
order**, steps 2–7):

| | |
| --- | --- |
| `lulu-loopp/homebrew-folio` | `Casks/folio.rb`, read by `brew install --cask lulu-loopp/folio/folio`. `version` and `sha256` change; the URL is built out of `version`. |
| `lulu-loopp/scoop-folio` | `bucket/folio.json`, read by `scoop install folio`. `version`, the 64-bit `url`, `hash` and `extract_dir` change. |

**One command prints both, and nothing is written without `-Apply`:**

```powershell
./scripts/release/update-manifests.ps1 -Version <version>            # from target/release-package
./scripts/release/update-manifests.ps1 -Version <version> -FromRelease   # from the release page
```

**The two files are rendered from this repository**: `packaging/homebrew/folio.rb`
and `packaging/scoop/folio.json` are the cask and the bucket file as they should
be published, hooks included (below). It replaces only the values above, each of
which has to be there exactly once or nothing is printed, and prints the result
as a difference from the file each repository holds today — so a line somebody
changed in the tap or the bucket by hand shows as a line this run takes away.
Such a line belongs in `packaging/`; the tap and the bucket are outputs.
**Every hash is copied out of `SHA256SUMS.txt` and `SHA256SUMS-macos.txt`**,
which are the hashes over the bytes that were uploaded; nothing is recomputed
from a second download, for the reason winget's `InstallerSha256` follows the
same rule. The scoop URL and `extract_dir` are rendered from that file's own
`autoupdate` templates — which is what `checkver -u` would do, on a machine that
had scoop — and the rendered URL is checked against the tag, so a release tagged
some other way stops here instead of being described by a page that is not
there.

Run it with no `-Apply` and read what it prints. Then, from an account that may
push to both:

```powershell
./scripts/release/update-manifests.ps1 -Version <version> -FromRelease -Apply -Account <login>
```

`-Apply` refuses unless `gh` is signed in as an account with push permission on
both repositories, and each write is made over the blob this run read, so a file
edited in between is a refused write rather than a lost edit. No credential is
in this repository: the authorisation is whatever `gh auth status` already has.

What it does, in order, one line of output per outcome:

1. saves both files' bytes and blob ids to `manifests-before.json` in the
   package directory — the record — and prints its path;
2. writes the two files, each over its saved blob id, and adds the blob id each
   write leaves to the record as it lands;
3. reads both back and compares them with what it rendered;
4. on any failure in 2 or 3, puts back every write that landed: the saved bytes
   over the blob id the write left (or, if the write's answer was lost, the one
   a read finds holding this release's file), then reads both back and
   compares them with the saved pair.

Its exit code is the answer: **0** both repositories hold this release's files;
**1** refused, or failed and put back — nothing published, both as they were;
**3** a release incident. `-Revert <record>` is step 4 alone, for a release
whose page was not published after an `-Apply` that succeeded, with the same
exit codes.

A write-back is only ever made over the blob id this run's own write left, so
a file somebody else changed after it is a 409 and an incident, never an edit
written over. The tests, `scripts/release/update-manifests-tests.ps1`, run the
script against a stand-in for `gh` that keeps the two repositories in a folder
and fails where each case tells it to: the second write failing after the first
landed, a read-back that differs, a page that never goes out, and a write-back
answered 409.

### A release incident

Exit 3. The output ends with one line per repository — the file it held before,
this release's file, or a file that is neither, each with its blob id — and the
record's path. **The page is not published.** For each repository that does
not hold the file it held before:

1. Find out what moved it: `gh api "repos/<repo>/commits?path=<path>"` lists
   the commits to that file, newest first. A commit that is not this run's is
   somebody's edit, and whether it stays is a decision, not a step.
2. Write the saved file back by hand, over the blob id it holds now:

   ```powershell
   $record = Get-Content -Raw target/release-package/manifests-before.json | ConvertFrom-Json
   $entry = $record.Repositories | Where-Object Repository -eq '<repo>'
   $now = gh api "repos/$($entry.Repository)/contents/$($entry.Path)" --jq .sha
   gh api --method PUT "repos/$($entry.Repository)/contents/$($entry.Path)" `
       -f "message=Folio $($record.Version): put back by hand" `
       -f "content=$($entry.Before.Content)" -f "sha=$now"
   ```

3. Run `update-manifests.ps1 -Revert <record>`: with both files back it writes
   nothing, reads both, and exits 0 only when they are the saved pair.

Then start the release again from step 2 of the order, or abandon it.

`scripts/release/macos/cask.sh` remains the one-file route for the cask alone,
and is what **macOS ▸ The Homebrew tap** below describes; it is the answer to
"there is no tap yet" and to a cask being edited on the Mac. Without `--file` it
renders the same `packaging/homebrew/folio.rb`.

### The hooks: the install marker and the cleanup (0.4.6, U-2)

Both manifests write the **install channel marker** Folio reads at start
(`install_channel.rs`; `docs/RULES.md` §41), and both run Folio's cleanup door,
`folio --uninstall-cleanup`, which undoes everything Folio set up outside its
folder and keeps the reader's settings and data.

| | scoop (`bucket/folio.json`) | Homebrew (`Casks/folio.rb`) |
| --- | --- | --- |
| **marker** | `post_install` writes `folio-install.json` into `$dir`, the version folder: `{"v":1,"manager":"scoop","uninstall_hook":true}` | `postflight_steps` (a `run` step: `/usr/bin/xattr -w`, the bundle at `{{appdir}}/Folio.app`) writes the attribute `io.github.lulu-loopp.folio.install` on the installed `Folio.app`: `{"v":1,"manager":"homebrew","uninstall_hook":false}` |
| **written again** | at every install and every `scoop update` (into the new version folder) | at every install, `brew upgrade` and `brew reinstall` — a copy made without extended attributes loses it, and the next of these puts it back |
| **cleanup** | `pre_uninstall`, on `scoop uninstall` only | `zap`, on `brew uninstall --zap` only |
| **the door's exit 2** (a Folio is running; nothing changed) | the hook throws and scoop stops with the app intact | the zap stops with Homebrew's error (`must_succeed: true`): since Homebrew 7.0.10 before the app and the data are removed; earlier after the app is removed (moved back to the Caskroom) and before the data are; the cask stays installed to zap again |
| **exit 1** (a removal was refused) | the uninstall goes on; scoop's output has the door's lines, and the data folder — a refused connector secret's blob with it — stays, as on every scoop uninstall | the zap stops, as for exit 2: a connector secret the door could not remove is in the login keychain, which no later step reaches |

**Why the cleanup is not run on an update.** scoop runs `pre_uninstall` on
`scoop update` too, before the new version's `post_install`; the hook runs the
door only when scoop's own `$cmd` is `uninstall`. The cleanup has no form that
keeps the right-click menu, the agent hooks and the PowerShell profile line, and
an update must keep them.

**Why the cask has no uninstall hook (E-10).** Homebrew runs a cask's
`uninstall` steps — `quit:`, `launchctl:`, `script:` and the rest — on
`brew upgrade` and `brew reinstall` as well as on `brew uninstall`:
`Cask::Upgrade` calls `Installer#start_upgrade`, which calls
`#uninstall_artifacts` with the successor, and `Artifact::Uninstall#uninstall_phase`
skips only `signal:` there (`UPGRADE_REINSTALL_SKIP_DIRECTIVES`); a `script:` is
run with the arguments the cask wrote and nothing that says which command this
is (`AbstractUninstall#uninstall_script`). `zap` runs only from
`brew uninstall --zap` (and `brew reinstall --zap`). So the marker says
`uninstall_hook: false`, and a plain `brew uninstall` leaves Folio's marks
outside the app, as it did before; `brew uninstall --zap` removes them.

**When the zap's steps run (0.4.11 plan row 16).** Up to Homebrew 7.0.9 a zap
ran after `#uninstall_artifacts` had copied the app back into the Caskroom
(`Moved#move_back`), which is where the zap's relative
`Folio.app/Contents/MacOS/folio` points. Since 7.0.10 (Homebrew commit
463e924193, "cask: run zap and uninstall directives together") a zap's
directives up to `script:` run in the `uninstall` stanza's pass, before the
artifacts are removed, and the relative path is the Caskroom's link to the
installed app; `pkgutil:`, `delete:`, `trash:` and `rmdir:` are a zap's
`deferred_directives`, run after the app is removed. So on 7.0.10 and later the
cleanup finds the app still in place and leaves an update home beside it
(`.Folio.app.folio-update`) as the home of a copy that exists, and the zap then
trashes the data folder that recorded it. The cask therefore names that home in
its own `trash:` list, as `#{appdir}/.Folio.app.folio-update` (`appdir` is the
folder the installed cask's config put the app in), which runs after the app is
removed in both orders. It is `trash:`, not `delete:`: Homebrew runs a `delete:`
through `sudo`, and the home is this account's.

**Why the zap's cleanup must succeed (0.5.0 T-05-SECRET-STORE).** The
cleanup is the one step of a zap that removes the connector secrets, which
on macOS are items of the login keychain (`bt_platform::secret_store`): the
zap's `trash:` takes `~/Library/Application Support/Folio` and nothing of the
keychain. With `must_succeed: false` a zap while a Folio runs (exit 2) or with
a refused row (exit 1) went on to remove the app and the data and left the
secrets behind with nothing to say so. With `must_succeed: true` Homebrew's
`AbstractUninstall#uninstall_script` raises on any exit but 0 (`command.run`,
its `must_succeed`), which ends `Installer#zap` before `purge_caskroom_path`:
the cask stays installed, the door's lines say what stayed and why, and
`brew uninstall --zap folio` runs again once that is put right. The two roads
that run no code of Folio's — a plain `brew uninstall` and an app dragged to
the Trash — leave the items; the store's documentation names the recovery
(`security delete-generic-password -s io.github.lulu-loopp.folio.secrets "$HOME/Library/Keychains/login.keychain-db"`,
naming the login keychain because the search list may leave it out, run again
while it answers 0 until it answers 44, item not found — any other answer is an
error and the items may remain — or Keychain Access).

**The hooks run the door with `--uninstall-cleanup` and nothing else**: the
door's grammar answers any other word with its usage line and exit 1, which a
hook reads as "go on" — a copy uninstalled with nothing cleaned.
`install_channel::tests::the_cleanup_line_each_package_manager_runs_is_the_doors_own`
reads the words out of both manifests and hands them to that grammar.

**Checked here, with no installer**: `scripts/ci/check-manager-hooks.ps1`
(`ci.yml`, `release-script-tests`) — the manifest's fields, the cask's syntax,
the renderer keeping the hooks byte for byte, and
`exit_2_aborts_and_exit_1_continues`: the manifest's `pre_uninstall` run the way
scoop runs a hook, against a stub `folio.exe` that exits 2, 1 and 0, under
PowerShell 7 and 5.1. The stub is a window-subsystem program like Folio: a hook
that assigned the door's output to a variable instead of piping it would not
wait for it and would read no exit code, which is why the hook pipes.

**Checked installed, by hand, before the manifests are published with them:**

| script | where | who |
| --- | --- | --- |
| `scripts/release/check-scoop-hooks-in-vm.ps1 -Archive <folio-<version>-windows-x64.zip>` | a Windows test VM with scoop and no Folio | the coordinator |
| `scripts/release/check-cask-hooks.sh <Folio-<version>-macos-arm64.dmg>` | a Mac with Homebrew and no `folio` cask installed; everything runs under a scratch `HOME` and `--appdir` | the owner |

Each says what it checks at its top. The first changes the VM's account as a
real uninstall would; the second touches nothing of the account it runs in.

## The sparse MSIX package

`folio.msix` is packed by `package.ps1` out of `packaging/msix/`, and it ships
**inside the archive**, in the same folder as `folio.exe`.

### What it is, and what it is not

It is an identity. There is no program in it: no executable, no library, nothing
but `AppxManifest.xml` and three logos, which is what "sparse" means and why the
whole file is a few kilobytes. What that identity buys is one thing — a verb on
the **first** page of the Windows 11 right-click menu, which is a page only a
packaged application is allowed to put anything on.

The program the manifest names lives at an **external location**, and that
location is the folder the recipient extracted the archive into. This is the
reason the two files travel together: a package registered against a folder with
no `folio.exe` in it names a path with nothing at it.

Nothing happens when somebody extracts the archive. The package is inert until a
user sets `Settings ▸ General ▸ Explorer context menu` to `On the first page`,
and that registration is per-user and needs no elevation — no administrator, no installer,
no service. **Nothing in this repository registers a package on the machine that
built it.** A build that registered its own output would be a build that changed
the developer's Explorer menu and left it changed, and it would test the
registration on the one machine where it cannot fail interestingly.

The classic `HKCU\Software\Classes` verb — the one that reaches the "Show more
options" page and Windows 10 — is not replaced by this and stays where it is:
the answer above writes both. `docs/DESIGN.md` §7.4a is where that decision is
written down, and §7.4b is where the two rows became one.

### `Publisher` is the certificate subject, character for character

`<Identity Publisher="…">` in `packaging/msix/AppxManifest.xml` reads:

```
CN=Weiyi Shi, O=Weiyi Shi, L=Ann Arbor, S=mi, C=US
```

which is the subject of the certificate the release is signed with, spelled the
same way. Windows compares those two strings when the package is registered, and
**refuses a mismatch with a message that names neither of them**: the user is
told that a package could not be registered, and there is nothing in front of
them to compare. Nothing earlier fails — not the build, not the packing, not a
signature check, not a smoke test that only starts the executable.

That is the failure `smoke.ps1 -ExpectSigned` exists to catch, and it catches it
on the artefact: it opens the packed `folio.msix`, reads `Publisher` out of the
`AppxManifest.xml` inside it, and compares it with the subject of the certificate
that actually signed that package — as a distinguished name rather than as a
string, so that the space Windows puts after a comma and the one the manifest
does not are the same name and not a failure to go and edit a correct file. It
then checks that the same certificate signed `folio.exe`.

Change the certificate and this file changes with it. There is no way to derive
one from the other at packing time — the certificate does not exist until the
service issues one, three days at a time — so the two are written down once and
checked against each other on every signed release.

### The version in the manifest is `0.0.0.0` on purpose

The checked-in manifest carries `Version="0.0.0.0"`, and `package.ps1` replaces
it in a copy at packing time with the workspace version from `Cargo.toml`, in the
four-part form a package identity is spelled in: `0.1.1` becomes `0.1.1.0`, and a
pre-release suffix is cut off first, so `0.2.1-preview` also becomes `0.2.1.0`.
The manifest in the tree is never edited by the build.

A real version number in that file would be a second place this product's version
is written, free to disagree with the binary it ships beside — the exact failure
the single-source rule in `Cargo.toml` exists to prevent. `package.ps1` refuses
to pack a manifest whose `Version` is anything but `0.0.0.0`, so the placeholder
cannot quietly become a value.

The substitution is done on the parsed XML and not with a search over the text,
because `0.0.0.0` appears twice in that file: once as the attribute and once in
the comment explaining why the attribute is a placeholder.

### A registration is renewed at the next start after an update (0.4.6, U-25)

A registration records the version of the `folio.msix` it was made from, and an
update replaces `folio.exe` and `folio.msix` without touching the deployment
database. So every start of every copy compares the registration it reads with
this build's own four-part version — the same `major.minor.patch.0` this script
writes, read in `bt_app::explorer_menu::this_package_version` with the parser
`build.rs` uses for `VERSIONINFO`. When the registration names **this** folder
and is older, the start registers the `folio.msix` beside it again; equal or
newer, another folder's registration, or no registration at all, and it does
nothing. It runs on the Explorer probe's worker, under the same latch as the
switch, and during an update's trial it waits for the commit like the probe
does. A refusal shows on the Explorer row in the words a refused registration
has, and the next start tries again; `diagnostics.log` gets one
`BT_EXPLORER_PACKAGE renewal:` line per start naming the outcome and the two
versions. Nothing about when a registration exists changes: the setting still
decides that.

### `makeappx.exe`

`makeappx.exe` comes from the Windows SDK — the same install `signtool.exe` comes
from, at
`C:\Program Files (x86)\Windows Kits\10\bin\<sdk version>\x64\makeappx.exe`.
`package.ps1` takes the newest x64 one under `Windows Kits\10\bin`, prints the
full path of the one it chose, and refuses with a sentence naming the SDK when
there is none.

It is run as `makeappx pack /d <layout> /p <output>\folio.msix /o /nv`, and the
`/nv` is load-bearing rather than lax. Semantic validation checks that every file
a manifest names is in the package, and the point of a sparse package is that
`folio.exe` is not; without the flag makeappx refuses with

```
error: Manifest validation error: … The file name "folio.exe" declared for
element "…/Application" doesn't exist in the package.
```

which is a description of the design rather than a fault in it. Microsoft's own
instructions for granting identity with an external location pass it for this
reason. The manifest's structure is still validated: a misspelled element or an
undeclared namespace fails with the flag on.

## winget

`winget install WeiyiShi.Folio` is the same archive, fetched from the same
release page and checked against the same hash. Nothing new is built for it and
no new asset is published: what lives in this repository is three YAML files
under `packaging/winget/manifests/w/WeiyiShi/Folio/<version>/`, laid out in the
directory shape `microsoft/winget-pkgs` uses so that the folder can be copied
into a fork of that repository unchanged.

### The one field the whole thing rests on

`InstallerType: zip` with `NestedInstallerType: portable` would, by default,
extract the archive and put a **symlink** to `folio.exe` in
`%LOCALAPPDATA%\Microsoft\WinGet\Links`, with that folder on the user's `PATH`.
Every file that came with the program — `conpty.dll`, `OpenConsole.exe`,
`folio.msix` — stays in the package folder, and only `folio.exe` has a name in
`Links`.

`ArchiveBinariesDependOnPath: true` turns that off. With it, winget extracts the
whole archive into one real folder under
`%LOCALAPPDATA%\Microsoft\WinGet\Packages\` and puts **that folder** on the
user's `PATH`, so all ten files sit beside each other exactly as they do for
somebody who unzipped the release by hand. The field is in manifest schema 1.9.0
onward (it is not in 1.7.0's or 1.8.0's), so a client older than winget-cli 1.9
does not know it and makes the symlink anyway; `MinimumOSVersion` bounds the
Windows build, not the client, and nothing else in a manifest can ask for a newer
winget. Do not remove the field.

**An older winget is not rare.** Windows 11 25H2 installed from Microsoft's own
current evaluation media in September 2026 carries App Installer with winget
**1.6.10121**, and keeps it until the Store updates App Installer — which it
does by itself on a machine that reaches the Store with app updates on, and
never on one where the Store is blocked or offline. On that client (E2, 2026-09-27; the 0.4.7 post-publish row,
2026-10-08) `folio` resolves to `WinGet\Links\folio.exe`, a symbolic link to
`<package folder>\folio-<version>\folio.exe`.

What that costs depends on the release. **Up to 0.4.7** Folio looked for its
ConPTY pair beside `current_exe()`, and Windows reports the path a process was
started by: `GetModuleFileNameW` returns its path "in the same format that was
specified when the module was loaded", so a start through the link is told the
link. Such a start ran every pane on the Windows inbox ConPTY (no key records,
no host-side clear, the resize behaviour the shipped pair is pinned to absent)
and said so in `diagnostics.log`. **From 0.4.8** (T-EXE-SYMLINK-SIDECARS) the
program's own files are found beside its resolved image
(`bt_platform::running_image`: `GetFinalPathNameByHandleW` on the started path,
which follows every link to the file itself): the ConPTY pair, `folio.msix`, the
install-channel marker and the Explorer verb all come from the package folder,
and `diagnostics.log` says once that the started path and the file differ. A
start through the link and a start from the package folder then run the same
program with the same files; the PATH shape differs and nothing else does. How
Folio tells a winget copy (0.4.6, U-4) was never affected: it compares the
canonical path with winget's record.

`RelativeFilePath` names the folder **inside** the archive, which is
`folio-<version>\folio.exe` — `package.ps1` zips the staging folder rather than
its contents, and that folder is `folio-<version>`, while the archive itself is
`folio-<version>-windows-x64.zip`. The two names differ by four words and a
manifest that repeats the archive's name here points at a path that is not in
the archive.

### What to change for a release

**The version's folder is made at release time, out of the last one** — step 8
of the release order. A new version's three files are a copy of the newest
version folder under `packaging/winget/manifests/w/WeiyiShi/Folio/` under the
new number, with the values below changed in the
copy — and one of those values, `InstallerSha256`, does not exist until
`package.ps1` has signed and hashed the archive, so a folder created at
release-prep time is a folder with a hash from the previous release in it or a
hash somebody will have to remember to come back for. Copy it after the release
page is published, when all six values can be filled in at once.

Four values, and three of them are the version:

| field | file | where it comes from |
| --- | --- | --- |
| `PackageVersion` | all three | the workspace version, without the tag's `-preview` |
| `RelativeFilePath` | installer | `folio-<version>\folio.exe` |
| `InstallerUrl` | installer | the release page's zip asset, at its versioned name under this release's tag — the name the release statement gives it, `-unsigned` included — **never** `/releases/latest/download/`, which would make the manifest for one version hand out another |
| `InstallerSha256` | installer | the line of `SHA256SUMS.txt` for the archive the release statement names (`folio-<version>-windows-x64.zip`, or `-unsigned`), in upper case |
| `ReleaseDate` | installer | the day the release page was published |
| `PrivacyUrl`, `LicenseUrl`, `ReleaseNotesUrl` | locale | the same URLs at the new tag |

**The hash is copied out of `SHA256SUMS.txt`, never typed and never recomputed
from a second download.** That file is written by `package.ps1` over the signed
bytes, so it is the hash of what was uploaded; a hash that disagrees with the
asset is the most common reason a submission is refused, and it is the one
failure mode that a copy-paste cannot produce and a retype can.

The version number carries no channel. `-preview` lives in the tag and in the
URLs the manifest points at, and the `PackageVersion` is `0.2.2`; winget's own
precedent for a pre-release channel is a second `PackageIdentifier`
(`Microsoft.VisualStudioCode.Insiders`), not a suffixed version. That the build
is a preview is said in the locale manifest's `Description`, where a person
reads it.

### Validating before submitting

```powershell
winget validate --manifest packaging\winget\manifests\w\WeiyiShi\Folio\<version>
```

and then, on a machine that is **not** the one doing the work — the Windows 11
virtual machine of `docs/plans/release/clean-vm.md` (§4.5; it is the one with a
network, which the install needs to fetch `InstallerUrl`) — the install itself,
because `validate` only reads the YAML and the failure this manifest exists to
avoid is a runtime one:

```powershell
winget settings --enable LocalManifestFiles              # once, elevated
winget settings --enable LocalArchiveMalwareScanOverride # once, elevated
winget install --manifest <the version folder> --ignore-local-archive-malware-scan
```

The second setting and the flag are not a way around anything a user meets.
`winget install --manifest` runs a malware scan of the archive that installing
from the winget source does not — winget's own help says the scan is "performed
as part of installing an archive type package **from local manifest**" — and on
the clean Windows 10 machine that scan refuses this archive while Windows
Defender, asked directly about the same bytes on the same machine, finds nothing
in it. Without the override the local test cannot be run at all; nobody
installing the published package is asked the question.

**The install runs twice, once on each client**, both from the machine's
`clean` snapshot: first on the winget the image carries, as it is, then on the
current winget (App Installer updated in the guest, clean-vm.md §4.5 says how).
Users have both — the image's client is what a fresh Windows 11 has until the
Store updates it — and the two make different `PATH` shapes, so a release that
passes on one has said nothing about the other. Record `winget --version` for
each.

What both runs have to show, beyond exiting 0: `folio --version` prints the
version this release claims; `conpty.dll`, `OpenConsole.exe` and `folio.msix`
are in the package folder `<package folder>\folio-<version>\`; a started Folio
with one pane open has that folder's `conpty.dll` in its module list and no
`ConPTY: this pane runs on the Windows inbox ConPTY` line in `diagnostics.log`;
and `winget uninstall WeiyiShi.Folio` takes the folder and the `PATH` entry or
link away again. Each run then has its own shape:

| client | `PATH` gains | `folio` resolves to | `diagnostics.log` |
| --- | --- | --- | --- |
| **current** (1.9 or newer) | `<package folder>\folio-<version>` | that folder's `folio.exe`; nothing named `folio.exe` in `WinGet\Links` | no line about where Folio was started |
| **the image's** (older than 1.9, e.g. 1.6.10121) | `%LOCALAPPDATA%\Microsoft\WinGet\Links` | `WinGet\Links\folio.exe`, a symbolic link whose target is `<package folder>\folio-<version>\folio.exe` | `Folio was started as …\WinGet\Links\folio.exe and runs from …\folio-<version>\folio.exe; its own files are looked for there` |

On the current client the link shape **is** a failure: it means
`ArchiveBinariesDependOnPath` no longer takes effect, and the manifest has to be
looked at before it is submitted. On the image's client the folder shape is
what winget does when it cannot make a symbolic link on that machine (the
schema's own description of the default: a link "if supported", else the folder
on `PATH`); the row records which it met. On either client a pane on the inbox
ConPTY is a failure. When the image's own winget is already 1.9 or newer, the
link road cannot be reached through winget on that image; the row says so, and
the start through a link stays covered by `bt-platform`'s
`a_program_started_through_a_link_finds_its_files_beside_the_real_file`.

Two things both runs also show, and neither is a failure: winget's
`Archive scan detected malware. Proceeding due to
--ignore-local-archive-malware-scan` line (the local-manifest scan above), and a
`Zone.Identifier` stream with `ZoneId=3` on every extracted file (see
Troubleshooting).

### Submitting

The first submission is a pull request opened by hand, so that a new
publisher's first refusal is read by a person rather than by a workflow:

```powershell
gh repo fork microsoft/winget-pkgs --clone --remote
git -C winget-pkgs checkout -b WeiyiShi.Folio-<version>
# copy packaging/winget/manifests/w/WeiyiShi/Folio/<version>/ to the same path
git -C winget-pkgs add manifests/w/WeiyiShi/Folio/<version>
git -C winget-pkgs commit -m "New package: WeiyiShi.Folio version <version>"
git -C winget-pkgs push -u origin WeiyiShi.Folio-<version>
gh pr create --repo microsoft/winget-pkgs --head <account>:WeiyiShi.Folio-<version>
```

The subsequent-version equivalent is `wingetcreate update WeiyiShi.Folio
--version <version> --urls <the zip>|x64 --submit`, which downloads the asset to
compute the hash itself and adds a folder rather than replacing one. Versions
accumulate in `winget-pkgs` the same way they accumulate on the releases page.
`wingetcreate update` starts from the package as `winget-pkgs` already has it,
so it is for after a first submission has been merged.

**microsoft/winget-pkgs#431006 is still open, and it is the 0.4.0 submission.**
It is not edited into a later version: `winget-pkgs` takes one package version
per pull request, and a version's folder is added, never renamed. So each
release — 0.4.7 first — opens **a new pull request** by the hand route above,
with its own branch `WeiyiShi.Folio-<version>` and its own folder
`manifests/w/WeiyiShi/Folio/<version>`, and links #431006 in its description.
What happens to #431006 — merged as 0.4.0, or closed as superseded — is the
moderators' decision; nothing in this repository waits on it. Before opening
it, check: the folder path and the three files' `PackageIdentifier` and
`PackageVersion` agree; `InstallerSha256` is the zip's line of the published
`SHA256SUMS.txt`, upper case; the `InstallerUrl` answers now that the page is
published; `winget validate` passes; and the clean-machine install above shows
what it has to on both clients.

Before opening it, read the checklist in that repository's pull-request
template, and expect these to be what is asked about:

- the folder path matches the identifier, `manifests/w/WeiyiShi/Folio/<version>`,
  and every file in it repeats the same `PackageIdentifier` and `PackageVersion`;
- `InstallerSha256` matches the asset the URL serves;
- the installer is not a script — a `zip` of a portable is fine, a `.ps1` or a
  `.bat` is refused outright;
- the install is silent, which a portable archive is by having no installer at all;
- the manifests validate against the schema version they declare, and the
  automated pipeline runs `winget validate` again on the pull request;
- the binary passes an antivirus and security scan. This is the one that costs a
  new independent publisher time and is not in our gift beyond what is already
  true: `folio.exe` and `folio.msix` are Authenticode-signed by a real
  certificate rather than a self-signed one. Budget a review cycle for it.

Only after a submission has cleared moderation once is it worth automating the
rest with `vedantmgoyal9/winget-releaser` on `release: types: [released]`, with
an `installers-regex` narrow enough to match only the zip — the release page
also carries the bill of materials and `SHA256SUMS.txt`, and neither of those is
an installer. The trigger is the release
event and not a tag push, because a tag push here only builds an unsigned
rehearsal and the release page is made by a person from the signed machine.

### Troubleshooting

- **winget says *Archive scan detected malware* on a machine whose Defender
  cannot update.** Not a detection: E2 (2026-09-27) met it on a clean Windows 11
  machine whose Defender signatures were years old and would not update; the
  detection list was empty before and after, and a scan of the same archive
  found nothing. The scan failed on a stale engine and winget reported the
  failure as malware. Update Defender, or run
  `winget settings --enable LocalArchiveMalwareScanOverride` (elevated, once)
  and then install with `--ignore-local-archive-malware-scan`.
- **How Folio tells a winget copy** (0.4.6, U-4): by the record winget writes
  under `HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\<id>_<source>`
  (`WinGetPackageIdentifier` `WeiyiShi.Folio`, `WinGetInstallerType` `portable`,
  `InstallLocation` the package folder the executable sits inside). A copy that
  reads as unknown there is a record Folio could not read; its line in
  `diagnostics.log` says which.
- **Every file winget extracted carries `Zone.Identifier` `ZoneId=3`** (both
  clients, the 0.4.7 post-publish row). winget marks the downloaded archive as
  coming from the internet and the mark travels to what it extracts, as it does
  when Explorer extracts a zip downloaded by a browser. So a start through the
  shell's own open — an Explorer double-click on `folio.exe` in the package
  folder, `Start-Process` — meets the same first-run warning as a hand-unpacked
  copy, which `docs/install.md` already describes; typing `folio` in a shell
  starts the process directly and is not asked. Nothing to change: the mark is
  Windows' record of where the bytes came from, and removing it would be
  removing the check for a copy that came from the internet.

## macOS

A macOS release is a short sequence on the Mac and one step of it needs a
person: the Developer ID private key is in a keychain, and a keychain has to be
opened by somebody who knows the password. Notarization is the half that does work
headlessly, because it authenticates with a key file rather than a keychain.

`scripts/release/macos/` holds those steps, as POSIX `sh` scripts, and the
order of this list is the order they run in.

| | |
| --- | --- |
| `bundle.sh --out <dir>` | Assembles `Folio.app` from `target/release/folio` — the rendered plist, the icon built from `assets/app-icon/folio.ico`, `PkgInfo`, the two licences, the third-party notices and the trademark notice — asks the executable whether it is this version at this commit, reads the tree back and refuses a bundle that is not exactly those eight files, and runs `dsymutil` into `Folio.app.dSYM` **beside** the bundle, never inside it. |
| `sign.sh --app <bundle> --identity <id>` | Signs with the hardened runtime, a secure timestamp and `packaging/macos/entitlements.plist`, inside out, then reads the signature back. Its Gatekeeper verdict is informational and never fatal, and `--no-spctl` skips it, which is what the recipes and the workflow pass. `--identity` defaults to `-`, which is ad-hoc: that is how the script is exercised on a machine with no certificate. |
| `notarize.sh --path <bundle or image>` | Submits, waits, keeps the notarization log beside the artifact, staples the ticket to it, and asks Gatekeeper the one question that has to be answered `accepted`, `source=Notarized Developer ID`. |
| `dmg.sh --app <bundle> --out <dir> --identity <id>` | Stages the application beside a link to `/Applications`, writes the compressed read-only image, and signs, notarizes and staples that too. Then copies the stapled image to `Folio-macos-arm64.dmg` beside it — the same bytes, under the name `/releases/latest/download/` resolves — and hashes the two against each other. |
| `checksums.sh --dir <dir>` | Hashes every file in the directory the release page is made of, from inside it, into `SHA256SUMS-macos.txt`, and reads the file back with `shasum -c`. |
| `cask.sh <version> <sha256>` | Prints the Homebrew cask for this release, so the tap is a copy rather than two fields somebody retypes. |

`packaging/macos/README.md` carries the same sequence with every flag and what
each step's output should say; it is beside the scripts so that the two cannot
drift. What follows here is what that file does not decide: who unlocks the key,
what the lane needs, what is kept, and what the owner has to see before the tag
is published.

### The one-time preparation, and the part only the owner can do

1. **Point the developer tools at Xcode**, once per machine:
   `sudo xcode-select -s /Applications/Xcode.app/Contents/Developer` and
   `sudo xcodebuild -license accept`. `xcode-select -p` must then print the
   Xcode path.
2. **Create the Developer ID Application certificate** — Xcode ▸ Settings ▸
   Accounts ▸ the team ▸ Manage Certificates ▸ **+** ▸ Developer ID
   Application. `security find-identity -v -p codesigning` must name a
   `Developer ID Application: … (TEAMID)` line and end `1 valid identities
   found`. The team id is read from that line at release time and is not
   written into this repository.
3. **Create the App Store Connect key** for notarization, and put it at
   `~/.appstoreconnect/private_keys/AuthKey_<KEYID>.p8`, mode `600`, with the
   key id and the issuer id beside it in
   `~/.appstoreconnect/folio-notary.env`. Those two ids are identifiers rather
   than secrets; the `.p8` is the secret. Nothing of this goes in the
   repository, and `packaging/macos/.gitignore` refuses a `.p8` and a `.p12` at
   the place they would land.

**The signing session must have the keychain open, and an ssh session does not
have one.** Measured: `xcrun notarytool history --keychain-profile folio` over a
non-interactive ssh answers `keychainLocked`, and `codesign`'s reach for the
private key fails the same way, with `errSecInternalComponent`. So the signing
step is run at the machine, or from a session where the owner has unlocked a
keychain for the duration of the release:

```sh
security unlock-keychain ~/Library/Keychains/folio-signing.keychain-db   # asks for the password
security list-keychains -d user -s ~/Library/Keychains/folio-signing.keychain-db login.keychain-db
# … the release …
security lock-keychain ~/Library/Keychains/folio-signing.keychain-db
```

A dedicated signing keychain rather than the login one is what keeps the
unlocked window the length of a release instead of the length of a login.

### Every release

```sh
export RUSTUP_TOOLCHAIN=1.94.1-aarch64-apple-darwin     # docs/BUILDING.md says why
FOLIO_UPDATER=on cargo build --release -p bt-app        # a release may update itself; see "The workflow"
scripts/release/macos/bundle.sh --out target/macos
scripts/release/macos/sign.sh   --app target/macos/Folio.app \
    --identity "Developer ID Application: … (TEAMID)" --no-spctl
scripts/release/macos/notarize.sh --path target/macos/Folio.app
scripts/release/macos/dmg.sh    --app target/macos/Folio.app --out target/macos \
    --identity "Developer ID Application: … (TEAMID)"

mkdir -p target/macos-package
mv target/macos/Folio.dmg target/macos-package/Folio-<version>-macos-arm64.dmg
mv target/macos/Folio-macos-arm64.dmg target/macos-package/Folio-macos-arm64.dmg
scripts/release/macos/checksums.sh --dir target/macos-package
```

`notarize.sh` and `dmg.sh` both take `--dry-run`, which prints every command
with the real paths filled in and touches nothing.

**Gatekeeper is asked once, and after notarization.** `--no-spctl` on the
signing line is that decision, and it is the flag the workflow's macOS lane
already passes: asked between signing and notarization the answer is `rejected`
with `source=Unnotarized Developer ID`, which is true of everything that has not
been notarized yet and says nothing about this signature. The assessment that
decides is `notarize.sh`'s, made **after** the ticket is stapled, on the bundle
and again on the image; a refusal there — or an `accepted` whose source is not
`Notarized Developer ID` — stops the release.

Should you run `sign.sh` without `--no-spctl`, it prints that verdict and exits
**0** on it. It used to exit 1, and the 0.4.0 run took that for a failure and
stopped one step before the step that fixes it; a script that fails on the
expected answer is a script that cannot be put in a sequence.

**`bundle.sh` asks the executable what it is.** `--version` has to answer
`Folio <version> (<commit>)` with the version the plist was just rendered with
and the short hash of `HEAD`, or the bundle is refused: the plist is written
from this checkout and the binary is copied from wherever the build left it, and
nothing else in the lane compares the two. Build the tree you are bundling.

**`checksums.sh` runs from inside the directory, so the lines it writes are
bare file names.** `shasum -a 256 <dir>/<file>` writes the path it was given
back out, and a reader who has put the image and the checksum file in one folder
is then told there is no `target/macos-package/` there — which is how 0.4.0's
`SHA256SUMS-macos.txt` came to be rewritten by hand. The file covers everything
in the directory except itself, in the same format `package.ps1` writes on the
Windows side.

**The two licences, the notices and the trademark notice ship inside the
application.** `LICENSE-MIT`, `LICENSE-APACHE`, `THIRD-PARTY-NOTICES.md` and
`TRADEMARK.md` — the same four the Windows archive carries among its nine, for
the same reasons: MIT and Apache-2.0 both ask that the notice accompany the
distribution, and `THIRD-PARTY-NOTICES.md` is how `option-ext`'s MPL-2.0 §3.2
obligation is met. On macOS the only thing that survives the drag to
`/Applications` is the bundle, so `bundle.sh` copies all four into
`Contents/Resources/` — before signing, so the seal covers them — and refuses to
produce a bundle that does not hold them. That is why the disk image carries no
licence file of its own: the application carries them. **Through 0.4.0 neither
macOS download carried any of it**, which is the one thing in this section that
was a defect rather than a decision.

**The image is written as `Folio.dmg` and published as
`Folio-<version>-macos-arm64.dmg`.** The script writes the short name because a
script that built the long one would be a second reader of the version line;
the rename happens on the way to the release page, in the lane below or by the
person making the page. Both halves of the published name earn their place —
the version, because the tag and the asset are one claim, and the architecture,
because this preview is arm64 and an Intel Mac must be able to tell from the
name that this is not for it.

**A copy of it is published as `Folio-macos-arm64.dmg`, and `dmg.sh` makes that
one.** It is written after the ticket is stapled, out of the stapled image, and
hashed against it: a copy taken any earlier would be the file most people click
and the one Gatekeeper turns away offline. The rename moves it across under the
name it already has, because that name is the whole point —
`/releases/latest/download/` resolves an asset by name, and a name with a
version in it cannot be linked to from outside this repository without going
stale. `checksums.sh` hashes the directory, so both names land in
`SHA256SUMS-macos.txt` under one hash.

**Never sign anything again after it has been stapled.** The ticket lives inside
the signed artifact and a second `codesign` throws it away, so
`stapler validate` fails on a build that was notarized minutes earlier. That is
also why the image is built from the stapled application rather than the other
way round.

### What must be seen before the tag is published

In this order, on the Mac, against the artifacts that are actually going to be
uploaded:

```sh
codesign --verify --deep --strict --verbose=2 target/macos/Folio.app
spctl -a -vvv target/macos/Folio.app
dmg=target/macos-package/Folio-<version>-macos-arm64.dmg
spctl -a -vvv -t open --context context:primary-signature "$dmg"
xcrun stapler validate target/macos/Folio.app
xcrun stapler validate "$dmg"
```

The second must say `accepted` **and** `source=Notarized Developer ID` — an
`accepted` with any other source is a different claim. `stapler validate` passes
on **both** the application and the image, and not on one of the two: a stapled
image holding an unstapled application is a download that works until the reader
is offline.

`notarize.sh` reads that same `source=` line itself, on each of the two
artifacts, and stops the release on anything else. The list is asked again here
because here it is asked of the files that are actually about to be uploaded —
after the renaming and the moving, of the bytes that go up.

Then the clean-user pass: from a second macOS account, fetch the image over the
network rather than copying it, open it, drag Folio to Applications and launch
it. The ordinary identified-developer confirmation is expected. An
**unidentified developer** panel, a notarization failure, or **damaged and
can't be opened** is a release that does not go out. Disconnect the network and
launch once more, to see the stapled ticket used rather than a check that
happened to reach Apple.

### What is kept beside the artifact

Two files, archived with the tag and **not** published:

- **The notarization log**, `<artifact>.notarylog.json`, one per submission —
  the application's and the image's. It is the only record of what the notary
  service looked at, and Apple keeps it for a limited time.
- **`Folio.app.dSYM`**, from `bundle.sh`. The release profile carries
  line-tables-only debug information, which stays in the object files on Apple
  targets, so this is the only thing that turns a crash report from a shipped
  build back into file names and line numbers. It pairs with the binary by UUID
  and exists only on the machine that linked it — lose it and every crash report
  from that release is names without lines for ever.

They are kept beside the artifact rather than inside it: the `.dSYM` is several
times the download and would be signed for no reason, and a notarization log is
nobody's business but the project's.

### The Homebrew tap

`brew install --cask lulu-loopp/folio/folio` reads one file —
`Casks/folio.rb` in the **`lulu-loopp/homebrew-folio`** repository — and two
fields in it change at every release: `version`, which the download URL is built
out of, and `sha256`, which Homebrew checks the image against before it unpacks
anything. Until they are changed, `brew` installs the previous release.

**It is written while the release is still a draft, and read back before the
page is published** — steps 2–5 of the release order (**Making the release
page**) — so the hash is the hash of the file uploaded to the draft, and a write
that cannot be finished is put back.

**The ordinary way to do it is `update-manifests.ps1`** — see **Distribution
manifests** above, which does this file and the scoop bucket in one command from
the Windows machine. What follows is the same edit made on the Mac, one file at
a time, and it is what `update-manifests.ps1` is a copy of rather than the other
way round. **It keeps no record and puts nothing back**, so it is not the
release's route: it is for the tap alone, outside a release.

```sh
gh api repos/lulu-loopp/homebrew-folio/contents/Casks/folio.rb --jq .content \
    | base64 -d > /tmp/folio.rb
scripts/release/macos/cask.sh <version> <the dmg's sha256> --file /tmp/folio.rb --in-place
```

Then commit `/tmp/folio.rb` to the tap as `Casks/folio.rb`, and check it with
`brew fetch --cask lulu-loopp/folio/folio` — which downloads the image and
compares the hash, so it either agrees with the release page or says which of
the two is wrong.

**The hash is copied out of `SHA256SUMS-macos.txt`, never recomputed from a
second download** — the same rule winget's `InstallerSha256` follows, for the
same reason: a hash taken from a second download is a hash of that download.
`cask.sh` refuses anything that is not a version with no `v` and no `-preview`
on it, and anything that is not 64 lower-case hexadecimal digits.

With `--file` only those two lines are replaced and everything else in the cask
is left exactly as the tap has it. Run without `--file`, it renders
`packaging/homebrew/folio.rb` — the cask's source, hooks included (**Distribution
manifests ▸ The hooks**) — which is the answer to "there is no tap yet", and
since 0.4.6 the file the tap should match. The `-preview` in the URL is part of
the **tag**, not the version; a release tagged any other way needs that line
changed once, in `packaging/homebrew/folio.rb`.

Before committing the tap's cask:

- [ ] Render `Casks/folio.rb` with `scripts/release/macos/cask.sh` from
  `packaging/homebrew/folio.rb`; never hand-edit the rendered cask.
- [ ] Require CI's macOS `cask-audit` job — a throwaway local tap — to pass
  `brew style --cask` and `brew audit --cask --strict --online --new` cleanly.
- [ ] Require that job's `brew livecheck --cask` result to return the release's
  new version.

### The lane, and its four secrets

`.github/workflows/release.yml`'s macOS lane builds, bundles, signs, notarizes
and packs the image on a macOS runner, and — like the Windows job — **publishes
nothing**. It reads four repository secrets:

| secret | what it holds |
| --- | --- |
| `MACOS_CERTIFICATE_P12` | The Developer ID Application identity exported as a `.p12`, base64-encoded. |
| `MACOS_CERTIFICATE_PASSWORD` | The password that `.p12` was exported with. |
| `MACOS_KEYCHAIN_PASSWORD` | The password the lane creates its throwaway keychain with, so that the identity is imported into a keychain that exists for the length of the job and is deleted at the end of it. |
| `MACOS_NOTARY_KEY_P8` | The App Store Connect key file, base64-encoded. |

**These four names are fixed here, and the lane reads exactly them.** A secret
is the one kind of configuration nobody can read back to check, so a lane that
spells one differently fails with an empty value and a message about a
certificate rather than about a name — and the place that names are agreed on
has to be the place a person looks, which is this document.

The key id and the issuer id are **repository variables and not secrets**,
`MACOS_NOTARY_KEY_ID` and `MACOS_NOTARY_ISSUER_ID`: they identify a key rather
than open one, and a value that is not secret should not be stored as though it
were, where nobody can read it back to check it.

**Exporting the `.p12`.** On the machine that holds the identity:

```sh
security find-identity -v -p codesigning        # confirm there is exactly one
# Keychain Access ▸ My Certificates ▸ the Developer ID Application row ▸
# right-click ▸ Export… ▸ Personal Information Exchange (.p12), with a password
base64 -i Folio-DeveloperID.p12 | pbcopy        # paste into the secret
rm Folio-DeveloperID.p12                        # the keychain still has it
```

The export must be taken from **My Certificates** and not from Certificates: the
second exports the certificate without the private key, and a `.p12` with no key
imports without complaint and then fails at `codesign` with no certificate
found. Export the `.p8` the same way — `base64 -i AuthKey_<KEYID>.p8` — and keep
neither copy on disk afterwards.

A lane cannot do the clean-user pass, and the signature it makes is the same
signature the owner's machine makes. What it is for is the same thing the
Windows job is for: proving that this commit builds and packages on a machine
nobody has been working on.

### The version in the bundle

`packaging/macos/Info.plist.in` is a **template**, not a plist. Its
`CFBundleShortVersionString` and `CFBundleVersion` are both the literal
`@VERSION@`, and both are filled at bundle time from `[workspace.package]
version` in the workspace `Cargo.toml` — the same line
`bt_app::version::tests::the_version_is_the_manifests_and_nothing_elses` already
holds `folio --version`, the PE `VERSIONINFO` block and every diagnostic header
to. That is why the template is not on that test's list of places carrying a
version: it carries none, so there is nothing for the list to disagree with, and
the count stays at one. Writing a real number into either field by hand is
exactly the drift the gate exists to catch, and it would not be caught there
until the next release moved the other four. M5-5 closes that by extending the
gate over the *generated* plist's two fields, which is where a literal finally
appears.

One consequence for the tag: `CFBundleVersion` accepts only dotted integers, so
a `-preview` suffix could not go in it. It never has to — the suffix is a
release channel that lives on the tag and never reaches the manifest, as the
first section of this document says. The renderer below does not take one on
trust: a version that is not one to three dotted integers is refused rather than
truncated, so the day somebody puts a channel suffix in the manifest, the bundle
step stops instead of shipping a build the system cannot order against the one
before it.

### Rendering the plist

M5-5 closed the gate with a renderer, and the bundle step calls it:

```sh
cargo run -q -p bt-winres --bin render-info-plist > "$app/Contents/Info.plist"
```

Stdout is the finished plist and nothing else; a version the bundle cannot carry
and a placeholder nothing fills both go to stderr with a non-zero exit, which
under `set -e` stops the script before `codesign` sees the file. The version is
`bt-winres`'s `CARGO_PKG_VERSION` — the workspace line — so the release script
never reads `Cargo.toml` itself.

The renderer is `crates/bt-winres/src/plist.rs`, in the crate that already turns
that same line into the Windows `VERSIONINFO` numbers, and it has no
dependencies, so the bundle machine compiles one small crate to get the file.
The gate over it is
`bt_app::version::tests::the_plist_carries_the_workspace_version_twice_and_no_literal`,
beside the one named above: it renders `packaging/macos/Info.plist.in`, checks
both version fields against the manifest's line, and checks that the template
itself still carries no version at all.

### Assembling, signing, notarizing

`scripts/release/macos/` holds four POSIX `sh` scripts, and the order they run in
is the order of this list:

- **`bundle.sh --out <dir>`** assembles `Folio.app` — the rendered plist, the
  release executable as `Contents/MacOS/folio`, `Contents/Resources/Folio.icns`
  built from `assets/app-icon/folio.ico` with `sips` and `iconutil`, and
  `PkgInfo`. It then runs `dsymutil` into `Folio.app.dSYM` **beside** the bundle
  and prints the tree with sizes. The `.dSYM` is archived with the tag and never
  published: it is what turns a crash report from that build back into file names
  and line numbers, it pairs with the image by UUID, and it exists only on the
  machine that linked the binary.
- **`sign.sh --app <bundle> --identity <id>`** signs with `--options runtime`,
  `--timestamp` and `packaging/macos/entitlements.plist`, in nested-code order,
  then reads the signature back: `codesign --verify --deep --strict --verbose=2`,
  `codesign -dv --verbose=4`, the entitlements as signed, and `spctl -a -vvv`.
  `--identity` defaults to `-`, which is ad-hoc and which Gatekeeper correctly
  rejects; that is how the script is exercised without the owner's certificate,
  and on a real identity a Gatekeeper refusal is a non-zero exit.
- **`notarize.sh --path <bundle or image>`** submits, waits, keeps
  `notarytool log` beside the artifact as `<artifact>.notarylog.json`, and
  staples. A `.app` goes up inside a `ditto` zip because `notarytool` takes one
  file; the ticket comes back stapled to the bundle and the zip is thrown away.
- **`dmg.sh --app <bundle> --out <dir> --identity <id>`** stages the application
  beside a link to `/Applications`, writes a compressed read-only image with
  `hdiutil create`, signs it, notarizes it, staples it, and ends with
  `spctl -a -vvv -t open --context context:primary-signature`, which is the
  assessment a downloaded image actually gets. It leaves two files: `Folio.dmg`,
  which the rename gives the published versioned name to, and
  `Folio-macos-arm64.dmg`, the same bytes under the name that never changes.

Both of the last two take `--dry-run`, which prints every command with the real
paths filled in and touches nothing.

The exact sequence, with the flags and what each step's output should say, is in
`packaging/macos/README.md`. Two rules from it are worth repeating here because
they are the two ways a release goes wrong quietly:

- **The signing session must have the login keychain open.** Over ssh,
  `codesign` answers `errSecInternalComponent` and no amount of retrying changes
  it. Notarization is not affected — it authenticates with an App Store Connect
  API key file rather than a keychain.
- **Never re-sign after stapling.** The ticket lives inside the signed artifact,
  and a second `codesign` throws it away; `stapler validate` then fails on a
  build that was notarized minutes earlier.

The credentials are not in this repository and `packaging/macos/.gitignore`
refuses them at the place they would land: the `.p8` App Store Connect key and
any exported `.p12` identity. The key id and issuer id are identifiers rather
than secrets and live in `~/.appstoreconnect/folio-notary.env`, which is the one
home-directory path any of these scripts reads.

<!--
  M6-2. Written against this section as `main` has it. When `feature/macos-docs`
  (M5-6) lands, this subsection belongs between *What must be seen before the tag
  is published* — which ends on "the clean-user pass" — and *What is kept beside
  the artifact*, unchanged except that its first paragraph can then say "the pass
  above" instead of naming it.
-->

### Clean-machine coverage

The clean-user pass — a second macOS account, the image fetched over the network
— is what the release actually gets, and `docs/plans/port/m6-1-checklist.md` is
the walk. It is **not** a clean machine, and the difference is not a formality:
an account is the unit of the data directory, the Downloads folder and the
quarantine attribute, of the privacy grants, of the Services registration and of
the LaunchServices database, but it is **not** the unit of Gatekeeper. One
directory, `/var/db/SystemPolicyConfiguration`, belongs to the whole machine, and
two of the things in it are exactly what this pass is about: `ExecPolicy`, what
this machine has already assessed and approved, and `Tickets`, the notarization
tickets it has already fetched. So a second account can be shown the
identified-developer panel only for a build the machine as a whole has never
opened, and an offline launch tells a stapled ticket from a cached one only if
nothing on the machine went online with that build first. Both are orderings
rather than obstacles, and the checklist is written in that order — first open on
the clean account, first open offline — with the weaker claim spelled out for the
case where the second is not possible.

What no account on one Mac can cover: that Folio needs nothing the development
machine happens to have. Folio installs no kernel extension and no system
service, so that class is nearly empty, but "nearly" is not "empty", and the
release lane covers the rest of it on a machine that is genuinely clean and
genuinely not ours. `.github/workflows/release.yml`'s `macos-artifact` job
downloads the artifact the build job uploaded, on a second runner that did not
build it, checks it against the `SHA256SUMS.txt` the release page publishes, and
then asks the downloaded bytes the questions a download is asked: `spctl` on the
image with `-t open --context context:primary-signature`, the application inside
the mounted image through `codesign --verify --deep --strict`, `spctl` again on
that, and `xcrun stapler validate` on both. A runner has no screen, and
`download-artifact` restores bytes rather than extended attributes, so what it
cannot do is the quarantine attribute and every panel — which is the half the
account covers. Between the two, everything in § M6's acceptance is exercised
except one thing, named below.

**A virtual machine is not taken for 0.4, and these are the numbers.** Measured
on the release Mac, 2026-09-13, without installing anything:

| | |
| --- | --- |
| `Virtualization.framework` | present; the machine is Apple silicon on macOS 26.6.2, and `swiftc` (Swift 6.3.3) and Xcode are installed, so a guest could be written and run without a package manager |
| The restore image | 19,772,231,540 bytes — 18.4 GiB — for the matching build; the link measured at about 21 MB/s, so roughly a quarter of an hour to fetch |
| Free space | 47 GiB on the internal volume, against that image plus a guest disk which Apple's own sample sizes at 64 GB and a macOS install fills about half of. It does not fit with room to work; the external volume has the space and is the owner's media, out of bounds |
| Memory | 16 GiB in total, shared with a production service that runs on this machine full time, at half free with nothing else running. A guest sized for a graphical macOS takes half the machine |
| Tooling | no Tart, no UTM, no package manager. The plan's 2026-09-12 note assumed one of the first two; both are installations this machine does not take, so the route that installs nothing is a Swift program against the framework, ad-hoc signed with the virtualization entitlement — a day of work before the first guest boots |
| **The display** | **the point of order.** A guest's screen exists only inside an AppKit view in a windowed application in a logged-in graphical session. There is no remote console in the framework, and every single thing § M6 asks to *see* — the identified-developer panel, the drag to `/Applications`, the notification and Accessibility prompts, the Services menu — is drawn by the window server. A guest therefore still has to be driven by a person sitting at a Mac, which is precisely what the second account already costs, and it does not buy an unattended acceptance |

What that leaves uncovered, written down rather than closed: **a machine that has
never had this build, a Rust toolchain, or Xcode on it, driven by a person.** The
runner gives the first half without a person; the second account gives the person
without the machine. The one acceptance line that falls in the gap is the offline
launch, and only in the case where the network could not be pulled before the
first open. Nothing else in § M6 depends on it.

Revisit when the machine changes — more memory, or a second Mac — or when a
defect arrives that a development install would have masked. Until then the gap
is the accepted one, and it is this paragraph.

### Updater power-cut acceptance (0.4.6)

The self-updater's recovery contract is tested by hard-resetting the VM at each
durable boundary. The checklist is `docs/plans/release/clean-vm.md` §4.4; the
harness is `scripts/release/cleanvm/updater/` (`install-candidate.ps1`, then
`run-row.ps1 -Row <rows>`; the macOS rows are `updater/mac/row.sh`).
