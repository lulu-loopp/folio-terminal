> The body of the GitHub Release for this version, as published.

# Folio 0.4.11

<!--U-->**Download:** [zip](https://github.com/lulu-loopp/folio-terminal/releases/download/v0.4.11-preview/folio-0.4.11-windows-x64-unsigned.zip) (Windows 10 1809+ / 11, 64-bit) · [dmg](https://github.com/lulu-loopp/folio-terminal/releases/download/v0.4.11-preview/Folio-0.4.11-macos-arm64.dmg) (macOS 14+, Apple silicon)

<!--S-->**Download:** [zip](https://github.com/lulu-loopp/folio-terminal/releases/download/v0.4.11-preview/folio-0.4.11-windows-x64.zip) (Windows 10 1809+ / 11, 64-bit) · [dmg](https://github.com/lulu-loopp/folio-terminal/releases/download/v0.4.11-preview/Folio-0.4.11-macos-arm64.dmg) (macOS 14+, Apple silicon)

**下载：** 上方 zip 与 dmg 即为完整下载，其余为校验和、发布声明、物料清单与源码。[中文版发布说明](https://github.com/lulu-loopp/folio-terminal/blob/v0.4.11-preview/docs/plans/release/release-note-v0.4.11-preview.zh-CN.md)

**Folio 0.4.10 updates itself to this version from About.** It is the first
update a Folio checks with Folio's own release key, on Windows and on macOS.

<!--U-->The Windows version is not signed, as 0.4.10 was not; the first two Known
issues say what that means for a copy older than 0.4.10 and for a first start.

## Highlights

- Folio 0.4.10 updates itself to this version from About, checking it with
  Folio's own release key.
- An agent started by hand, or taken into another conversation by hand, comes
  back after a restart even before its first turn ends.
- On macOS, Cmd+H hides Folio, and a full-screen window closed while Folio keeps
  running no longer leaves an empty space behind.
- On macOS, Homebrew's zap uninstall removes the folder an update left beside
  the app.
- On Windows, the uninstaller finishes when the program that started it waits
  for it, or changes nothing and says how to run it.

## Changes

### Changed

- The install notes now say that Scoop needs git to add Folio's bucket, so on a Scoop without it `scoop install git` comes first.
- The speed button on a video's control bar opens a list of six speeds, 0.5× to 2×, with the current one marked. The mouse wheel over the button and Shift+, / Shift+. step one speed slower or faster, and Shift+0 returns to 1×.

### Fixed

- On macOS, Cmd+H hides Folio and Option+Cmd+H hides the other applications, as the Hide Folio and Hide Others items of the Folio menu now show.
- In Settings, the update mark beside About in the list of pages now sits near the item's right end instead of on the rounded corner of its highlight. Under Settings > About > Version, the What's new link is underlined when the pointer is over it, and the keyboard's focus ring round it is a small box that fits the words.
- On macOS with Homebrew 7.0.10 or later, `brew uninstall --zap folio` now also removes the hidden `.Folio.app.folio-update` folder an update left beside the app; before, it stayed where the app had been.
- When an update stops before it is ready, `diagnostics.log` now says why in one line, naming the check that stopped it, such as the new build's code signature; before, for most reasons only the card said that the update had stopped.
- Once the update to this version is kept, agents started by hand or re-entered with `/resume` are recorded at once, so a restart brings them back even before their first turn ends; Codex asks once to allow Folio's new hook.
- On Windows, `uninstall.cmd` run by another program that holds what it starts and does not let it go (PowerShell's `Start-Process -Wait`, for one) now removes Folio's program files too; before, it removed the agent hooks, the PowerShell profile line and the sign-in entry, then stopped with the files left. Where the program files could not be removed after that program, the uninstaller now changes nothing and says to run `uninstall.cmd` from File Explorer, or from a console window opened from the Start menu.
- On macOS, closing a window that is in full screen while Keep running when closed is on now takes it out of full screen first and then hides it; before, an empty black full-screen space was left behind.
- On macOS, while Folio's window is closed and Folio keeps running, macOS can now slow Folio down with App Nap once its shells and agents have written nothing for 10 seconds; before, any command left running, even one that printed nothing, kept Folio at full speed.
- On macOS, when an agent finishes a turn while Folio's window is closed and Folio keeps running, the Dock icon now bounces once you are in another app, as Settings > Agents > Turn finished says, instead of a desktop notification appearing; clicking the Dock icon brings the window back on that agent's pane. While Folio is still the app in front, a notification appears as before.

## Known issues

- **Folio 0.4.8 on Windows cannot update itself to this version.** The
  certificate that signed 0.4.8 was revoked after its release, and 0.4.8 checks
  its own signature before an update, so its card says *The update is not
  verified.* and nothing is changed. Download the zip from this page and unpack
  it over your Folio folder; your settings stay. A copy installed with Scoop
  takes it with `scoop update folio`. From 0.4.10 on, updates are checked
  with Folio's own release key, so later versions arrive through About again.
- <!--U-->**This Windows version is not signed**, which the `-unsigned` in the
  archive's name says. Before the first start Windows warns: SmartScreen shows
  *Windows protected your PC* with an unknown publisher; choose **More info** ▸
  **Run anyway**. About ▸ Version says the copy is not signed. The release
  statement on this page vouches that the files are the ones published (see
  the install notes).
- <!--U-->Folio 0.4.7 and 0.4.6 on Windows cannot update themselves to this version
  either: they take only a signed archive, and their card says *Download
  stopped.* Nothing is changed; install by hand as above.
- <!--S-->Folio 0.4.7 and 0.4.6 on Windows cannot update themselves to this version
  either: they take only an archive signed the way they were. Nothing is
  changed; install by hand as above.
- <!--U-->With Smart App Control on, Windows does not start this version; keep the
  version you have.
- <!--S-->With Smart App Control on, Windows checks every program Folio's updater
  installs; if it stops the new version from starting, Folio puts the previous
  version back and says *Previous version restored.*
- <!--U-->On Windows 11, Folio cannot be put on the first page of Explorer's menu with
  this version, because Windows registers only a signed package; an entry an
  earlier version added keeps working.
- <!--U-->Some antivirus programs hold or remove a new program that is not signed; if
  yours does, allow Folio's folder.
- Updating from 0.4.6 still uses 0.4.6's updater: on macOS, do not open Folio
  while the update is finishing, or 0.4.6 may come back although 0.4.11 works.
- macOS: the first self-update makes macOS show its "…software was added that
  can run in the background" notice for Folio's login item; it is the
  updater's recovery entry and is removed once the update finishes.
- A copy installed with Homebrew before 0.4.8 takes this update with
  `brew upgrade`; from then on it updates itself from About.
- Windows, with PowerShell 7 installed from the Microsoft Store: if Folio is
  ended from outside or crashes at the moment it starts that PowerShell to
  learn about it, the PowerShell can stay behind, paused, until it is ended in
  Task Manager. macOS: after a force quit or a crash, a command Folio had
  started to learn about the machine finishes on its own instead of being
  stopped.

<details>
<summary>Install notes (SmartScreen, Gatekeeper, checksums, the release statement)</summary>

### Windows

| asset | what it is |
| --- | --- |
| <!--U-->`folio-0.4.11-windows-x64-unsigned.zip` | the ten files that belong together, in one folder — `sha256:<ZIP_SHA256>` |
| <!--S-->`folio-0.4.11-windows-x64.zip` | the ten files that belong together, in one folder — `sha256:<ZIP_SHA256>` |
| `folio-windows-x64.zip` | the same archive under a name that does not change from one release to the next — the same `sha256` |
| `SHA256SUMS.txt` | the hash of the archive under each of its two names and of the bill of materials, in the format `sha256sum -c` reads |
| `folio-0.4.11.cdx.json` | the CycloneDX bill of materials for what is in the build |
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

<!--S-->`folio.exe` and `folio.msix` are signed by **<SIGNER>**, but a signature is
not a reputation, so SmartScreen can still raise **"Windows protected your PC"**
on the first run: **More info** names **<SIGNER>** as the publisher, and **Run
anyway** is the way through.

What shows that the files are the ones published is the release statement. It
is signed with Folio's own release key, the key every Folio from 0.4.10 on
checks an update against, and it lists the hash of every other asset and of every
file in the zip. How to check it with stock OpenSSL, and the public key, are in
[RELEASING.md](https://github.com/lulu-loopp/folio-terminal/blob/v0.4.11-preview/docs/RELEASING.md#the-release-statement).

To check the download, with the zip and `SHA256SUMS.txt` in the same folder:

<!--U-->
```powershell
Get-FileHash folio-0.4.11-windows-x64-unsigned.zip -Algorithm SHA256
```

<!--S-->
```powershell
Get-FileHash folio-0.4.11-windows-x64.zip -Algorithm SHA256
```

or, where `sha256sum` is available — Git Bash, WSL, Linux:

```sh
sha256sum -c SHA256SUMS.txt
```

### macOS

| asset | what it is |
| --- | --- |
| `Folio-0.4.11-macos-arm64.dmg` | the application, signed and notarized — `sha256:<DMG_SHA256>` |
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

Full changelog: [CHANGELOG.md](https://github.com/lulu-loopp/folio-terminal/blob/v0.4.11-preview/CHANGELOG.md#0411-preview--<DATE>) · [v0.4.10-preview…v0.4.11-preview](https://github.com/lulu-loopp/folio-terminal/compare/v0.4.10-preview...v0.4.11-preview)
