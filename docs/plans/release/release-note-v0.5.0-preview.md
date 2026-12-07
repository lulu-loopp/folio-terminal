> The body of the GitHub Release for this version, as published.

# Folio 0.5.0

**Download:** [zip](https://github.com/lulu-loopp/folio-terminal/releases/download/v0.5.0-preview/folio-0.5.0-windows-x64-unsigned.zip) (Windows 10 1809+ / 11, 64-bit) · [dmg](https://github.com/lulu-loopp/folio-terminal/releases/download/v0.5.0-preview/Folio-0.5.0-macos-arm64.dmg) (macOS 14+, Apple silicon)

**下载：** 上方 zip 与 dmg 即为完整下载，其余为校验和、发布声明、物料清单与源码。[中文版发布说明](https://github.com/lulu-loopp/folio-terminal/blob/v0.5.0-preview/docs/plans/release/release-note-v0.5.0-preview.zh-CN.md)

In Folio 0.5.0 agents get browsers of their own: an agent working in a Folio
pane can open browser panes beside it, kept apart from your own pages. One
`folio mcp` entry gives agents Folio's pane and browser tools, whatever needs
your permission is asked on a card in the agent's own pane, and Settings ▸
Agents shows what you allowed and revokes it. Mail and calendar accounts can
be added under Settings ▸ Connectors now; agents can use them in a later 0.5
release.

**Folio 0.4.10 and 0.4.11 update themselves to this version from About.** Both
check it with Folio's own release key.

The Windows version is not signed, as 0.4.10 and 0.4.11 were not. Under Known
issues, the items on the unsigned version say what that means for a first
start, for Folio 0.4.7 and 0.4.6, for Smart App Control, for Explorer's menu
and for antivirus programs.

## Highlights

- An agent in a Folio pane can open browser panes of its own beside its pane,
  each on a fresh profile that is deleted when the pane closes.
- One `folio mcp` entry, which Folio offers to add to Claude Code and Codex,
  gives agents Folio's pane and browser tools.
- Whatever an agent asks that needs your permission appears on a card at the
  top of its own pane, and the card never takes the keyboard.
- A web page can open in a browser profile of its own, with its own sign-ins
  and cookies.
- Settings ▸ Agents lists what you always allowed, and Revoke ends it at once.

## Changes

### Added

- A web page can now open in a browser profile of its own. The ⌄ menu of a web pane has Open in profile ▸, which shows the profile the page is on and lists Folio, Blank, each named profile and New profile…. A named profile keeps its own sign-ins and cookies, apart from Folio's pages and from every other profile, and two pages on one named profile share them. A Blank starts signed out, and its folder is deleted when its pane closes.
- Settings > Connectors > Browser profiles lists the named profiles, each with Rename…, Delete and two switches, Ask before acting and Social sites; turning Social sites on turns Ask before acting on with it. A profile is not deleted while a page or browser of it is still open, and its line says so; once nothing uses it, Delete removes the profile and its folder.
- An agent running in a Folio pane can open a browser pane of its own with `folio browser open`, and list and close its own browser panes with `folio browser list` and `folio browser close`. The pane opens on a fresh Blank profile beside the agent's pane, and the keyboard stays where it was. On Windows the agent is also told a local debugging address for that pane, so a tool such as Playwright can drive it; the address is written to no log. On macOS there is no such address, and the agent drives the pane through Folio's browser tools. Only a limited number of Blank browsers may be open at once; past it the open is refused with the reason, and no other pane is closed.
- Closing an agent's browser pane ends its whole browser, windows the agent opened through it included, and deletes its folder within a second or two. Downloads in such a pane are cancelled, and a file that lands first is deleted. The pane is not saved: after a restart its place comes back as an empty preview pane. When the agent's run ends, the pane stays as an ordinary Blank page with no debugging address, and no agent reaches it again.
- `folio mcp` is an MCP server that connects an agent started in a Folio pane to the Folio running it, so the agent can use Folio's tools. An agent started outside Folio sees the server connected with no tools.
- When Claude Code or Codex starts in a pane and its configuration has no Folio entry, the pane's band asks "Add Folio to Claude Code's MCP servers?" with Add and Not now. Add writes Folio's entry into `.claude.json` or `config.toml` and leaves everything else in the file as it was; Not now is not asked again for that configuration folder. Uninstalling removes only Folio's entry, listed as Claude Code MCP entry and Codex MCP entry.
- Agents get Folio's pane tools. `pane_list` lists the panes of the agent's tab: each pane's kind, title and folder, whether an agent runs in it, and which one is the agent's own. `pane_read` reads a terminal pane's text, and `recent_files` lists the files the tab has mentioned or opened. `pane_open` opens a shell, agent or preview pane beside the agent's own, without moving the keyboard and without typing anything into it; a preview an agent opens is not added to your recent files. Panes of other tabs are reached only after you allow it.
- `pane_focus` lets an agent bring one of the panes into view, and asks you every time. Nothing else an agent does through Folio's tools moves the keyboard or raises the window.
- An agent can ask you a question with `card_ask`. It appears at the top of the agent's own pane, with up to four choices as buttons, or a line to type into once you click it, sent with Enter or Answer. The question never takes the keyboard by itself; Esc puts it away and Show brings it back, and a question whose agent has ended goes.
- When an agent asks for something that needs your permission, a strip at the top of its own pane says what it asks, such as "Claude Code asks to read Work mail", with Allow, Deny and Always allow. For a write, ⌄ opens the whole record of what would run: its target, each of its values, and the agent's reason in the agent's own words. The strip never takes the keyboard: Esc puts it away, and "n more" counts the agent's other questions waiting. A question whose agent has ended reads No longer asked and answers nothing.
- Always allow is recorded in `grants.json` for that agent program, its configuration folder, what it reaches and the kind of access, so the same request is not asked again. Social sites, and requests asked every time such as focusing a pane, offer only Allow and Deny. When the agent's configuration folder is missing, or is removed while its card waits, the request is refused and nothing is recorded.
- Agents get Folio's browser tools for the browser panes they opened, and for no other: `browser_open` opens one on a Blank or on a named profile of yours; `browser_list` and `browser_close` list and close them; `browser_navigate` goes to a web address and answers when the page has loaded, with the browser's own words when it could not; `browser_read` reads the page's text or an outline of its elements; `browser_screenshot` takes a picture of the page; `browser_act` clicks, types or selects an element the last read named; and `browser_propose` asks you before an action. Your own web pages are never reachable by any tool.
- A named profile opens for an agent only after you allow it on the agent's card, and it is never given a debugging address: the agent works in it only through Folio's browser tools, signed in as you. Settings > Agents > Signed-in profiles are always allowed, off until you turn it on, lets every agent open named profiles without a card.
- On a profile marked Ask before acting or Social sites, and on any named profile whose page is on a social site, `browser_act` is refused and the agent must use `browser_propose`. Folio comes with a list of common social and video sites that you can edit in settings.json. A proposal raises a card on the agent's pane that shows the action, the agent's description, and a picture of the page with the element outlined; it is asked every time, on every profile. On Allow Folio performs exactly what the card showed; if the page has changed since, nothing is done and the agent proposes again.
- A browser action acts on the element the agent's last read named, once, while that element is still in its page, visible, and the same kind of element with the same name, link and form; what the page then does with the click is the page's own. Otherwise nothing is done, and the agent is told why: the page changed, the element is not visible, something else covers it, or the element is of a kind Folio does not act on, such as a button asked to submit as a field would or an element inside a turned or tilted frame. Each pane takes one navigation from its agent at a time: another is refused while the first is on its way, and a navigation you start in the pane meanwhile ends the agent's as interrupted.
- Settings > Agents has new rows. Claude Code MCP entry and Codex MCP entry add or remove Folio's entry in that agent's file, and list the configuration folders answered Not now, each with Add. Agent approval says that adding Folio asks nothing in the agent, and that the agent's own approval setting decides when it asks; Codex's mode is shown under it. Authorized lists each Always allow as the agent and what it reaches, with Revoke. Accounts opens Settings > Connectors.
- Revoke under Settings > Agents > Authorized ends what that grant allowed at once: the named-profile panes it opened for that agent close, its calls not yet carried out are cancelled, and a call already sent is reported to the agent as cancelled with its effect possibly done.
- Settings > Connectors > Mail accounts adds a mail account with Add account…: its name, address, user name, incoming (IMAP) and outgoing (SMTP) host:port, each with TLS or STARTTLS, and an app password. The password shows as bullets, cannot be copied, and is kept only in the system's secret store, never in settings.json. Test says Connected, Refused, No TLS or Unreachable, and Remove deletes the account and its password. Agents cannot reach these accounts yet; that comes in a later 0.5 release.
- Settings > Connectors > Calendars adds a calendar by its private ICS address, such as Google's secret address in iCal format or an Outlook published calendar. The address is kept only in the system's secret store; the list and the logs show only its host. Test says Reachable, Refused, Not a calendar or Unreachable. Agents cannot reach these calendars yet; that comes in a later 0.5 release.
- Uninstalling Folio removes the connectors' passwords and calendar addresses from the system's secret store every time, listed as Connector secrets, and says that a removed app password still works at the mail provider until you revoke it there.
- Each call an agent makes to Folio's tools leaves one line in `agent-actions.log` in Folio's data folder, naming the agent, the tool and its outcome but never its arguments; `diagnostics.log` names the file once. When the line cannot be written, the call is refused rather than run unrecorded. The log keeps its newest 1 to 2 MiB in two files, and only an uninstall with `--purge` removes it.

### Changed

- When Folio saves settings.json, keybindings.json, profiles.json or pins.json and finds that the file has been changed into one it cannot read, it now shows the same card it shows when it reads such a file, instead of waiting until it next reads the file.
- An agent typed into PowerShell, zsh or bash is now matched to the command it was typed as by the number Folio's shell integration gives each command, so what the agent says is filed under the right command even when it arrives before or after the shell's own marks. A fork of a conversation no longer replaces the conversation the pane brings back; `/clear` and `/resume` still do.
- On Windows, Folio now takes the `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS` variable out of its own environment when it starts, so a value set where Folio is started no longer reaches Folio's web and preview pages, and never opens a debugging port on them.

### Fixed

- On Windows, closing one web or preview pane no longer stops the other pages on the same browser from hearing that their browser crashed or that a WebView2 update is ready, so they still recover as they should; before, the first pane to close took that news away from every other.

## Known issues

- **Folio 0.4.8 on Windows cannot update itself to this version.** The
  certificate that signed 0.4.8 was revoked after its release, and 0.4.8 checks
  its own signature before an update, so its card says *The update is not
  verified.* and nothing is changed. Download the zip from this page and unpack
  it over your Folio folder; your settings stay. A copy installed with Scoop
  takes it with `scoop update folio`. From 0.4.10 on, updates are checked
  with Folio's own release key, so later versions arrive through About again.
- **This Windows version is not signed**, which the `-unsigned` in the
  archive's name says. Before the first start Windows warns: SmartScreen shows
  *Windows protected your PC* with an unknown publisher; choose **More info** ▸
  **Run anyway**. About ▸ Version says the copy is not signed. The release
  statement on this page vouches that the files are the ones published (see
  the install notes).
- Folio 0.4.7 and 0.4.6 on Windows cannot update themselves to this version
  either: they take only a signed archive, and their card says *Download
  stopped.* Nothing is changed; install by hand as above.
- With Smart App Control on, Windows does not start this version; keep the
  version you have.
- On Windows 11, Folio cannot be put on the first page of Explorer's menu with
  this version, because Windows registers only a signed package; an entry an
  earlier version added keeps working.
- Some antivirus programs hold or remove a new program that is not signed; if
  yours does, allow Folio's folder.
- Updating from 0.4.6 still uses 0.4.6's updater: on macOS, do not open Folio
  while the update is finishing, or 0.4.6 may come back although 0.5.0 works.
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
- macOS: while Folio's window is closed and Folio keeps running, Folio still
  uses CPU: a check that starts with Folio keeps running every 10 ms, and the
  hidden window keeps redrawing. With one idle pane this came to about 11 % of
  one core when 0.4.10 was measured. A fix is planned for a later version.
- An agent's browser action acts once on the element its last read named,
  while that element is still in its page, visible and unchanged; what the
  page then does with the action is the page's own, and outside what Folio
  promises.
- macOS: an agent's browser has no debugging address, so a tool such as
  Playwright cannot drive it; the agent works in it through Folio's browser
  tools.
- Agents cannot reach the mail accounts and calendars added under Settings ▸
  Connectors yet; that comes in a later 0.5 release.

<details>
<summary>Install notes (SmartScreen, Gatekeeper, checksums, the release statement)</summary>

### Windows

| asset | what it is |
| --- | --- |
| `folio-0.5.0-windows-x64-unsigned.zip` | the ten files that belong together, in one folder — `sha256:<ZIP_SHA256>` |
| `folio-windows-x64.zip` | the same archive under a name that does not change from one release to the next — the same `sha256` |
| `SHA256SUMS.txt` | the hash of the archive under each of its two names and of the bill of materials, in the format `sha256sum -c` reads |
| `folio-0.5.0.cdx.json` | the CycloneDX bill of materials for what is in the build |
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

`folio.exe` and `folio.msix` in this version are **not signed**. On the first
run SmartScreen raises **"Windows protected your PC"** and names no publisher:
**More info** ▸ **Run anyway** is the way through.

What shows that the files are the ones published is the release statement. It
is signed with Folio's own release key, the key every Folio from 0.4.10 on
checks an update against, and it lists the hash of every other asset and of every
file in the zip. How to check it with stock OpenSSL, and the public key, are in
[RELEASING.md](https://github.com/lulu-loopp/folio-terminal/blob/v0.5.0-preview/docs/RELEASING.md#the-release-statement).

To check the download, with the zip and `SHA256SUMS.txt` in the same folder:

```powershell
Get-FileHash folio-0.5.0-windows-x64-unsigned.zip -Algorithm SHA256
```

or, where `sha256sum` is available — Git Bash, WSL, Linux:

```sh
sha256sum -c SHA256SUMS.txt
```

### macOS

| asset | what it is |
| --- | --- |
| `Folio-0.5.0-macos-arm64.dmg` | the application, signed and notarized — `sha256:<DMG_SHA256>` |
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

**Folio has no telemetry, no analytics and no crash reporting.** Three things
reach the network: a page opened in a web or browser pane, by you or by an
agent; the update check with the updates it downloads; and Test on a
Connectors account, which connects to the mail servers or the calendar address
you entered. Settings ▸ About ▸ **Automatic check** switches off the daily
check; **Check** on the Version row above it still asks.

</details>

Full changelog: [CHANGELOG.md](https://github.com/lulu-loopp/folio-terminal/blob/v0.5.0-preview/CHANGELOG.md#050-preview--2026-12-07) · [v0.4.11-preview…v0.5.0-preview](https://github.com/lulu-loopp/folio-terminal/compare/v0.4.11-preview...v0.5.0-preview)
