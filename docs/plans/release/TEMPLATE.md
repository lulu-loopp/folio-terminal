> The body of the GitHub Release for this version, as published.

<!-- Two variants, by whether the Windows files carry a signature. A block that
     starts with the U marker (an HTML comment holding the letter U) belongs to an
     unsigned release only (the archive is folio-<version>-windows-x64-unsigned.zip
     and the release statement says `authenticode false`), a block that starts
     with the S marker to a signed release only; a block with neither belongs to
     both. The marker opens a paragraph, a list item or a table row, or, on a line
     of its own, the code block after it. Delete the other variant's blocks and
     every marker before publishing. -->

# Folio <version>

<!--U-->**Download:** [zip](https://github.com/lulu-loopp/folio-terminal/releases/download/v<version>-preview/folio-<version>-windows-x64-unsigned.zip) (Windows 10 1809+ / 11, 64-bit) · [dmg](https://github.com/lulu-loopp/folio-terminal/releases/download/v<version>-preview/Folio-<version>-macos-arm64.dmg) (macOS 14+, Apple silicon)

<!--S-->**Download:** [zip](https://github.com/lulu-loopp/folio-terminal/releases/download/v<version>-preview/folio-<version>-windows-x64.zip) (Windows 10 1809+ / 11, 64-bit) · [dmg](https://github.com/lulu-loopp/folio-terminal/releases/download/v<version>-preview/Folio-<version>-macos-arm64.dmg) (macOS 14+, Apple silicon)

**下载：**
[中文版发布说明](https://github.com/lulu-loopp/folio-terminal/blob/v<version>-preview/docs/plans/release/release-note-v<version>-preview.zh-CN.md)

## Highlights

<!-- Three to five. One sentence each, about what a reader can now do. No file
     names, no flags, no crate names. -->

-
-
-

## Changes

<!-- One line per item. Anything that needs a paragraph gets the paragraph in
     CHANGELOG.md, and one line here. Drop a heading that has no items. -->

### Added

-

### Changed

-

### Fixed

-

## Known issues

<!-- Only if there are any. Short bullets, one line each. Items that hold for
     every release while older copies are about (a copy that can never update
     itself, an old updater's habit) are carried from the previous note. -->

-
- <!--U-->**This Windows version is not signed**, which the `-unsigned` in the
  archive's name says. Before the first start Windows warns: SmartScreen shows
  *Windows protected your PC* with an unknown publisher; choose **More info** ▸
  **Run anyway**. About ▸ Version says the copy is not signed. The release
  statement on this page vouches that the files are the ones published (see
  the install notes).
- <!--U-->Folio 0.4.7 and 0.4.6 on Windows cannot update themselves to this version:
  they take only a signed archive, and their card says *Download stopped.*
  Nothing is changed; download the zip from this page and unpack it over your
  Folio folder.
- <!--U-->With Smart App Control on, Windows does not start this version; keep the
  version you have.
- <!--U-->On Windows 11, Folio cannot be put on the first page of Explorer's menu with
  this version, because Windows registers only a signed package; an entry an
  earlier version added keeps working.
- <!--U-->Some antivirus programs hold or remove a new program that is not signed; if
  yours does, allow Folio's folder.

<details>
<summary>Install notes (SmartScreen, Gatekeeper, checksums, the release statement)</summary>

### Windows

| asset | what it is |
| --- | --- |
| <!--U-->`folio-<version>-windows-x64-unsigned.zip` | the ten files that belong together, in one folder — `sha256:<hash>` |
| <!--S-->`folio-<version>-windows-x64.zip` | the ten files that belong together, in one folder — `sha256:<hash>` |
| `folio-windows-x64.zip` | the same archive under a name that does not change from one release to the next — the same `sha256` |
| `SHA256SUMS.txt` | the hash of the archive under each of its two names and of the bill of materials, in the format `sha256sum -c` reads |
| `folio-<version>.cdx.json` | the CycloneDX bill of materials for what is in the build |
| `RELEASE-STATEMENT.txt` | the release statement: the SHA-256 and size of every other asset and of every file in the zip |
| `RELEASE-STATEMENT.txt.sig` | the statement's Ed25519 signature, made with Folio's own release key |

Unpack the zip wherever you keep programs and run `folio.exe`. There is no
installer; keep the extracted files together in one folder, and unpacking over an
older folder keeps your settings. Needs **Windows 10 1809 or newer, or Windows
11, 64-bit**. The web preview needs the **WebView2 Runtime**, which Windows 11
has and Windows 10 usually does.

Or, with [Scoop](https://scoop.sh). Scoop adds a bucket only with git, so on a
Scoop without it run `scoop install git` first; the first line otherwise answers
"Git is required for buckets".

```powershell
scoop bucket add folio https://github.com/lulu-loopp/scoop-folio
scoop install folio
```

<!--U-->`folio.exe` and `folio.msix` in this version are **not signed**. On the first
run SmartScreen raises **"Windows protected your PC"** and names no publisher:
**More info** ▸ **Run anyway** is the way through.

<!--S-->`folio.exe` and `folio.msix` are signed by **<signer>**, but a signature is
not a reputation, so SmartScreen can still raise **"Windows protected your PC"**
on the first run: **More info** names **<signer>** as the publisher, and **Run
anyway** is the way through.

What shows that the files are the ones published is the release statement. It
is signed with Folio's own release key, the key every Folio from 0.4.10 on
checks an update against, and it lists the hash of every other asset and of every
file in the zip. How to check it with stock OpenSSL, and the public key, are in
[RELEASING.md](https://github.com/lulu-loopp/folio-terminal/blob/v<version>-preview/docs/RELEASING.md#the-release-statement):
with the public key saved as `live.der` (the DER prefix there followed by the
live key's 32 bytes),

```sh
openssl pkeyutl -verify -pubin -inkey live.der -keyform DER -rawin -in RELEASE-STATEMENT.txt -sigfile RELEASE-STATEMENT.txt.sig
```

answers `Signature Verified Successfully`, and the hashes in the statement are
then the `sha256sum` of each file.

To check the download, with the zip and `SHA256SUMS.txt` in the same folder:

<!--U-->
```powershell
Get-FileHash folio-<version>-windows-x64-unsigned.zip -Algorithm SHA256
```

<!--S-->
```powershell
Get-FileHash folio-<version>-windows-x64.zip -Algorithm SHA256
```

or, where `sha256sum` is available — Git Bash, WSL, Linux:

```sh
sha256sum -c SHA256SUMS.txt
```

### macOS

| asset | what it is |
| --- | --- |
| `Folio-<version>-macos-arm64.dmg` | the application, signed and notarized — `sha256:<hash>` |
| `Folio-macos-arm64.dmg` | the same image under a name that does not change from one release to the next — the same `sha256` |
| `SHA256SUMS-macos.txt` | the hash of the image under each of its two names, in the format `shasum -c` reads |

Open the image and drag **Folio** to Applications. Needs an **Apple silicon Mac
running macOS 14 or newer**; there is no Intel build in this preview. Or, with
[Homebrew](https://brew.sh):

```sh
brew trust lulu-loopp/folio
brew install --cask lulu-loopp/folio/folio
```

(The first line is for Homebrew 7 and later, which load a third-party tap only
once it is trusted; an older Homebrew does not know the command and does not
need it.)

The image and the application in it are signed with a Developer ID and notarized
by Apple. The first open puts up one panel naming the developer, with **Open** in
it; if it opens without offering **Open**, right-click the application and choose
**Open** instead, and it asks once and not again. A panel saying the developer
**cannot be verified**, or that Folio is **damaged and can't be opened**, means
what you have is not what was published — check it against the checksum file and
take it from the releases page again.

To check the download, with the image and `SHA256SUMS-macos.txt` in the same
folder:

```sh
shasum -c SHA256SUMS-macos.txt
```

**Folio has no telemetry, no analytics and no crash reporting.** Two things reach
the network: a page you open in the web preview, and the update check with the
updates it downloads. Settings ▸ About ▸ **Automatic check** switches off the
daily check; **Check** on the Version row above it still asks.

</details>

Full changelog: [CHANGELOG.md](https://github.com/lulu-loopp/folio-terminal/blob/v<version>-preview/CHANGELOG.md#<version anchor>) · [<previous tag>…v<version>-preview](https://github.com/lulu-loopp/folio-terminal/compare/<previous tag>...v<version>-preview)
