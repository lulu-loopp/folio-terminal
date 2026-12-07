# What Folio stores, and where

Both languages are in this file: English first, 中文 below.

`SECURITY.md` describes the boundaries these sit inside, and how to report a
vulnerability privately.

## English

Folio has no telemetry, no analytics and no crash reporting. Three things reach
the network: a page opened in a web or browser pane, by you or by an agent,
fetched by the web engine your operating system provides — WebView2 on Windows,
WebKit on macOS; the update check below, which can lead to downloading the newer
release, and only when you press it (see *Updating* below); and **Test** on a
mail account or calendar you added in Settings > Connectors, which connects to
the mail servers or the calendar address you entered (a calendar also to a
server its own server redirects the request to; see *Connectors* below).

Everything Folio remembers is on your machine, in two directories. Where those
two are is the one thing in this document that depends on which machine you are
reading it on, and every row below that has two answers gives both.

### The update check

Folio asks GitHub whether a newer release exists. The check itself does nothing
else with the answer: it draws a mark on the settings gear and a line on the
**Version** row in Settings > About. The answer can also bring up a card offering
the newer release; nothing is downloaded until you press **Update** on it.

| | |
| --- | --- |
| **Address** | `https://api.github.com/repos/lulu-loopp/folio-terminal/releases` |
| **Method** | `GET`. No query string, no request body. |
| **What is sent** | One header: `User-Agent: Folio`. No version, no build, no operating system, no identifier, no cookie. GitHub refuses a request with no user agent at all, which is why the header is not empty. |
| **How often** | Automatically, at most once every 24 hours, across every Folio window on the machine — at launch, and again each day while Folio stays open. A failure — no network, a proxy, a rate limit — counts as the attempt for that day and is not retried until the day has passed. And once each time you press **Check** on the Version row, whether or not the automatic check is on. |
| **Where the answer goes** | `update-check.json` in the settings directory below: when the page last answered, when a request last got no answer, the tag it named, the tag you have already been shown, and the tag you chose to skip. A start with `--update-feed` (below) also marks the stamp and the tag as the local feed's, so a start without it asks the page again. While one request is under way, `update-check.lock` beside it holds the time it started, so a second window does not ask too; it is removed when the request ends. |
| **How to switch it off** | Settings > About > **Automatic check**, or `"update_check": false` in `settings.json`. On a machine that has never run Folio it is also the first row of the first-run card, where it arrives on and can be switched off before it has ever run. Off, Folio makes no request on its own: nothing at launch and nothing each day. Pressing **Check** still asks once and writes `update-check.json`, and an offer already found, and a download already under way, stay. |

GitHub receives the request the way it receives any request: your IP address and
the time. Folio adds nothing to that. The request goes through the operating
system's own HTTP stack on both platforms — WinHTTP on Windows, `NSURLSession`
on macOS — so it follows the proxy settings, the certificate store and the
revocation checking your machine already has, and Folio carries no HTTP client
and no certificates of its own. On macOS the session is an ephemeral one that is
cancelled after each check, so nothing of the request is cached between them.

A command-line flag can point the update check at a local folder instead
(`--update-feed <file-URL>`, for rehearsing an update before a release); that
start asks GitHub nothing, and what the folder delivers must still be vouched
for by a release statement signed with a release key built into the Folio you
are running.

### Updating (Windows)

On Windows, when a newer release is published and this copy is one you
unpacked yourself, a card offers it: **Update**, **Later**, **Skip**. Nothing is
fetched until you press **Update**. Once the new version is ready, **Restart**
on the card restarts Folio into it (the **Version** row in Settings > About
brings the card back); if the new version does not start, the previous
one is put back. A copy that scoop
or winget installed gets no card: its row names the manager's own command, with
a **Copy** button, and the manager does the updating.

| | |
| --- | --- |
| **What a press downloads** | Three files of the offered release, nothing else: its release statement (`RELEASE-STATEMENT.txt`), the statement's signature (`RELEASE-STATEMENT.txt.sig`), and the Windows archive the statement names (`folio-<version>-windows-x64.zip`, or `folio-<version>-windows-x64-unsigned.zip` for a release packed without a Windows signature). |
| **From where** | `https://github.com/lulu-loopp/folio-terminal/releases/download/<tag>/<file>`, named by the offered version and never by "latest"; GitHub redirects to its own download host. The same WinHTTP stack and the same one header, `User-Agent: Folio`, as the check. |
| **What is checked** | The statement's signature against the release keys built into the Folio you are running, and the archive and every file in it against the statement's SHA-256 and size. Anything else is refused and nothing is changed. |
| **The Windows signature** | Folio also has Windows read the signature of a `folio.exe`, only to say whether Windows may warn: the new one's once it is ready, and again at each launch that finds it ready, and the running one's each time you open Settings > About. The launch and About readings check revocation against what this machine already holds and ask no server; only the reading right after **Update** may have Windows ask the certificate's issuer whether it is revoked, as it does for any signed program. |
| **Where it goes** | A `.folio-update` folder inside Folio's own folder, beside `folio.exe`: the download, the new files, a copy of the running version to fall back on, the update's journal and its log. It goes with the folder. |
| **What is written outside Folio's folder** | While the new files are being swapped in, one value, `FolioUpdate-<id>`, under `HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Run`: it finishes or reverses, at your next logon, an update cut off by a power loss. The update removes it when it ends, and `folio.exe --uninstall-cleanup` removes one left behind for this copy. If the Explorer menu's package is registered, it is registered again at the new version (the Explorer row's own undo, below, covers it). |
| **How to switch it off** | Switch the automatic check off (above): Folio then asks nothing on its own, so no new card comes unless you press **Check**. |

### Updating (macOS)

On a Mac the card and the row are the same, and so is what a press does until
the restart; what differs is what is replaced and where the pieces live. A copy
Homebrew installed gets the same card when Homebrew's own record names that
bundle, and Folio keeps Homebrew's existing install attributes on the new
bundle. A copy macOS runs from a read-only place (an application
opened where it was downloaded, without being moved, runs from a randomized
copy), or from a folder your account may not write, cannot replace itself:
**Update** says so before anything is written, and the card offers the
releases page.

| | |
| --- | --- |
| **What a press downloads** | Two files of the offered release, nothing else: the disk image (`Folio-<version>-macos-arm64.dmg`) and its checksum list (`SHA256SUMS-macos.txt`). |
| **From where** | The same address as on Windows, `https://github.com/lulu-loopp/folio-terminal/releases/download/<tag>/<file>`, never "latest". The same `NSURLSession` stack and the same one header, `User-Agent: Folio`, as the check. |
| **What is checked** | The image against its checksum; the `Folio.app` inside it against the signature of the Folio you are running (the same Developer ID), its version against the offer and its architecture against this Mac — once on the image and again after it is copied. Anything else is refused and nothing is changed. |
| **Where it goes** | A hidden folder beside the application, `.Folio.app.folio-update` (in `/Applications` for a copy installed there): the new `Folio.app`, a copy of the running one to fall back on, the update's journal and its log. The image is attached there while it is read and detached after; the download itself is removed once it is read. |
| **What is written outside that folder** | The application itself, replaced whole in one step with the new one. While that happens, one file, `~/Library/LaunchAgents/io.github.lulu-loopp.folio.update-<id>.plist`: it finishes or reverses, at your next login, an update cut off by a crash or a power loss. While it exists, macOS may tell you that software from Folio's developer can run in the background. The update removes it when it ends, and `Folio.app/Contents/MacOS/folio --uninstall-cleanup` removes one left behind, together with the hidden folder. |
| **How to switch it off** | Switch the automatic check off (above): Folio then asks nothing on its own, so no new card comes unless you press **Check**. |

### Connectors

Settings > Connectors holds the mail accounts and calendars you add. Nothing is
added for you, and an account you have not added is never contacted.

A mail account connects directly to the two servers you typed, through the
operating system's own TLS (Schannel on Windows, Network.framework on macOS),
with the certificate store and revocation checking your machine already has. It
never goes through a proxy: it does not follow the machine's proxy settings, so a
machine that reaches mail only through a proxy cannot use it.

A calendar is fetched through the operating system's own HTTP stack, the same as
the update check's (WinHTTP on Windows, `NSURLSession` on macOS), so it follows
the proxy settings, certificate store and revocation checking your machine
already has.

| | Mail account | Calendar |
| --- | --- | --- |
| **Which servers** | The incoming (IMAP) and outgoing (SMTP) servers you typed, on the ports you typed: TLS from the first byte (IMAP 993, SMTP 465) or `STARTTLS` (IMAP 143, SMTP 587). A server that offers no TLS on the `STARTTLS` road is refused before credentials are sent. | The host the ICS address you pasted names, over HTTPS on port 443 (a `webcal://` address is read as `https://`). Plain `http://`, another port, or a user name in the address is refused when you add it. If that server answers with a redirect, the fetch follows it to the server the redirect names, which the calendar's publisher chooses: over HTTPS only, and at most ten redirects in a row (a redirect to plain `http://` is not followed). |
| **What is sent** | Your login and the app password you pasted, under TLS, to log in (`AUTHENTICATE PLAIN` or `LOGIN` for IMAP, `AUTH PLAIN` or `AUTH LOGIN` for SMTP, whichever the server offers under TLS); then `LOGOUT` and `QUIT`. | One `GET` of the address, which carries its private token (Google's "secret address", Outlook's published link): anyone holding the address can read the calendar. One header, `User-Agent: Folio`; no cookie (cookies are turned off for the request, so not even one a redirect sets is sent back), no conditional request. |
| **When** | Only when you press **Test** on the account's line, which logs in to both servers and leaves. Adding an account does not contact it. | When you press **Test** on the calendar's line, and when the calendar's events are read and the copy held in memory is older than its refresh time (30 minutes unless `refresh_minutes` in `settings.json` says otherwise) or was read before its address changed. Adding a calendar does not fetch it, and nothing fetches in the background. In this version nothing but **Test** reads a calendar: agents cannot reach calendars yet. |
| **What is kept** | In `settings.json` (`connectors.mail`): the name, the address, the login, the two servers, ports and TLS choices. The app password is not in that file: it is in the secret store (below). | In `settings.json` (`connectors.calendar`): the name, the host and the refresh time. The address is not in that file: it is in the secret store (below). A read feed is held in memory only and is never written to disk. The refresh time decides when the copy held is used again instead of fetching; the copy stays in memory until a newer fetch replaces it, the calendar is given a new address or removed, or Folio quits. |
| **What is logged** | One line per errand in `diagnostics.log`: what was done, the server's host and how it ended in Folio's own words. Never the password, the login or what a server said in reply. | One line per errand in `diagnostics.log`: what was done, the host and how it ended (a count of events, or Folio's word for the failure). Never the address, an event's text, or what a server said in reply. |

**The secret store.** On Windows each secret is a file in the `secrets` folder of
the settings directory below, encrypted with DPAPI for your Windows account (it
does not decrypt on another machine or under another account; a roaming profile
carries the account's keys with it). On macOS each is an item in your login
keychain, filed under the service `io.github.lulu-loopp.folio.secrets` and named by
Folio's own id for the account (`mail:m1`, `calendar:c2`), never by the address.
Either way, a program running as your account could ask for it, as it could for
any secret of yours that your account can read.

**Removing.** **Remove** on an account's or calendar's line deletes its secret
from the store first and then its entry in `settings.json`; a calendar's copy in
memory is dropped at once. Uninstalling with Folio's own uninstall lists every
secret Folio kept and deletes it. Deleting the settings directory by hand
removes the Windows `secrets` folder with it; on macOS the keychain items stay
until you delete them in Keychain Access (search for `Folio:`).

### Settings and session

| | |
| --- | --- |
| **Windows** | `%APPDATA%\Folio`, roaming configuration. |
| **macOS** | `~/Library/Application Support/Folio`. Nothing is migrated into it from anywhere: Folio has never shipped on a Mac under another name, so a directory there under one is somebody else's. |

One directory, the same file names in it, and the same keys inside those files.
Delete it and Folio starts as it did the first time.

| File | What it holds |
| --- | --- |
| `settings.json` | Your settings. |
| `keybindings.json` | Shortcuts you changed. Written only once you change one. |
| `profiles.json` | Shell profiles, including any command line and environment you set. |
| `schemes` | Colour schemes you added. |
| `session.json`, `session.lock` | The windows, tabs and panes to restore. See below. |
| `pins.json` | Pinned folders, files and addresses. |
| `update-check.json` | When the releases page was last asked, the two version tags that answer whether the gear wears a mark, and the version you chose to skip. Written by the automatic check and by **Check**; `update-check.lock` stands beside it while a request is under way. |
| `shell-integration` | The scripts Folio writes for the PowerShell, bash and zsh integrations. On Windows the PowerShell one is referenced from a line added to your own `$PROFILE`; the bash and zsh ones are handed to the shell as Folio starts it and touch no file of yours. |
| `diagnostics.log`, `diagnostics.prev.log` | Program output for a run started without a console. Checked once at startup: at 4 MiB the current log becomes `.prev.log`, replacing the older one. |
| `hang-reports` | Written only when the window stops answering. Module names and offsets, not stack contents — and on macOS not even those: the entry says that a stack capture is a Windows facility and records the times instead. |
| `grants.json` | Each **Always allow** you gave an agent. See *Agents* below. |
| `mcp-entries.json` | The configuration folders Folio wrote its MCP entry in, and the ones you answered **Not now** for. See *Agents* below. |
| `agent-actions.log`, `agent-actions.1.log` | One line per call an agent makes to Folio's tools. See *Agents* below. |

```powershell
# Windows: everything Folio remembers about your settings and session
Remove-Item -Recurse -Force "$env:APPDATA\Folio"

# Just the diagnostics
Remove-Item -Force "$env:APPDATA\Folio\diagnostics*.log", "$env:APPDATA\Folio\hang-reports" -Recurse -ErrorAction SilentlyContinue
```

```sh
# macOS: the same two. Quit Folio first.
rm -rf ~/Library/Application\ Support/Folio
rm -rf ~/Library/Application\ Support/Folio/diagnostics*.log \
       ~/Library/Application\ Support/Folio/hang-reports
```

The local diagnostics log can also contain file-read totals by lane and up to
three repeatedly read file **basenames**. The file-read ledger never writes
parent directories or file contents; it clears its bounded name table each
minute. Basenames may still be meaningful, so review them before attaching a
log to an issue. These diagnostics are not sent anywhere automatically.

When a step of an update fails to start a program, `diagnostics.log` records the
full path of the program, where Folio is installed, and the folder the failing
process was started in (its working directory), so that the failure can be
diagnosed from the log alone. These paths can contain your account name or the
names of your folders. They stay on this computer; review the log before you
share it.

When a settings, shortcuts, profiles or pins file edited outside Folio replaces a
value set in Folio, `diagnostics.log` names each such value: a setting or a
shortcut by its name, a profile by the title you gave it, a pin by its target —
a full path or URL. These lines stay on this computer; review the log before you
share it.

Each paste into a terminal writes one line about what it read from the
clipboard: the clipboard's change number, what kind of thing it held (text,
files and how many, a picture and its format), and — when it held nothing Folio
pastes, or files another program promised — the names of the formats it offered,
such as `FileGroupDescriptorW` or `PNG`. A paste Folio refuses writes one more
line naming the kind of refusal. A file another program promised and Folio saved
writes one line with how many files, how many bytes and how long it took. None of
these lines contains what was copied, a file name or a path.

### The web preview's profile

A separate place from the directory above, and where it is depends on the
engine. The preview keeps what any browser keeps — cookies, local storage and
the disk cache — and Folio does not delete it.

| | |
| --- | --- |
| **Windows** | `%LOCALAPPDATA%\Folio\WebView2`: the WebView2 engine's own profile directory for the preview, including the one autofill would use. It is local rather than roaming so that a cache and a cookie jar do not travel between machines. |
| **macOS** | `~/Library/WebKit/<Folio's bundle identifier>` and `~/Library/Caches/<Folio's bundle identifier>`: the application's own website data, which is where WebKit puts it for every application. Folio's compiled page rules live separately, in `~/Library/Application Support/Folio/WebKit`, and are not browsing data. |

A form you fill in a previewed page is **not** saved. On Windows the engine's
autofill and password saving are switched off rather than left at their
defaults; on macOS the engine has neither feature to switch off — form autofill
and the keychain belong to Safari and not to the view Folio hosts. Cookies and
cache still are kept, as they are in any browser.

```powershell
# Windows: clear the preview's cookies, storage and cache. Close Folio first.
Remove-Item -Recurse -Force "$env:LOCALAPPDATA\Folio\WebView2"
```

```sh
# macOS: the same. Quit Folio first.
rm -rf ~/Library/WebKit/<Folio's bundle identifier> ~/Library/Caches/<Folio's bundle identifier>
```

### Browser profiles

A page can also open in a browser profile of its own instead of the preview's
profile above: a named profile, or a Blank.

| | |
| --- | --- |
| **A named profile** | Keeps its own cookies, sign-ins, storage and cache, apart from the preview's profile and from every other profile. On Windows they are in a folder of its own, `%LOCALAPPDATA%\Folio\BrowserProfiles\Named\<id>`; on macOS in a WebKit data store of its own, under `~/Library/WebKit/<Folio's bundle identifier>/WebsiteDataStore`. Its name and its two switches are in `settings.json`. **Delete** in Settings > Connectors > Browser profiles removes the profile and its folder or store, once no page or browser uses it. |
| **A Blank** | Starts signed out. Its folder on Windows, under `%LOCALAPPDATA%\Folio\BrowserProfiles\Blank`, or its WebKit data store on macOS, with a record of it under `~/Library/Application Support/Folio/BrowserProfiles/Blank`, is deleted when its pane closes. One that a Folio which ended suddenly left behind is deleted at the next start. |
| **The social sites** | The list of sites Folio treats as social is in `settings.json`, as `browser.social_sites`. Folio fills it with common social and video sites, and you can edit it there. |

An agent's own browser pane opens on a Blank. On Windows the agent that opened
it is told a local debugging address for it, `http://127.0.0.1:<port>`: it
answers on this machine only, and any program on this machine that has the
address can drive that pane. Folio writes the address to no log; the browser
keeps it in a file inside the Blank's folder, which is deleted with the folder.
On macOS there is no such address, and a named profile is never given one on
either platform.

### Agents

- **Folio's MCP entry.** When you press **Add** on a pane's band or in
  Settings > Agents, Folio writes one entry named `folio` into the agent's own
  configuration file: for Claude Code, `mcpServers.folio` in `.claude.json`, in
  the folder `CLAUDE_CONFIG_DIR` names or else your home folder; for Codex,
  `[mcp_servers.folio]` in `config.toml`, in the folder `CODEX_HOME` names or
  else `~/.codex`. The entry holds the path of this copy of Folio and the
  argument `mcp`, and for Codex the names of the two variables it passes on.
  Everything else in the file stays as it was. `mcp-entries.json` in the
  settings directory records the folders Folio wrote its entry in, and the ones
  you answered **Not now** for. Settings > Agents removes the entry, and
  uninstalling removes it from every folder that record names.
- **Always allow.** `grants.json` in the settings directory holds each
  **Always allow**: the agent program, its configuration folder, what it reaches
  and the kind of access. **Revoke** in Settings > Agents > Authorized takes it
  out of the file.
- **The action log.** Each call an agent makes to Folio's tools leaves one line
  in `agent-actions.log` in the settings directory: the time, the agent program,
  the tool, its outcome and, for a call you allowed, what allowed it. A line never holds the call's
  arguments, its result or a secret. The log keeps its newest 1 to 2 MiB in two
  files, `agent-actions.log` and `agent-actions.1.log`, and only an uninstall
  with `--purge` removes it.

### What is in `session.json` and `pins.json`

Both are plain text, unencrypted, and readable by anything running as you. That
is the same footing as your shell history, and worth knowing because of what is
in them:

- **Addresses in full**, including query strings and fragments. If you preview a
  URL with a token in it, that token is in the file.
- **Working directories** of every pane.
- **File and folder paths** — the root of each files column, which entries were
  open, which one was selected, and the path of every file the preview held.
- **Names you typed for panes.**
- **Page titles** of previewed pages.
- **Timestamps** on recently closed tabs.
- **The last five folders you pointed a files column at**, and when you last
  opened each of them.
- **The last command a pinned tab of the summoned terminal ran** — the line
  itself, so a command with a token in it puts that token in the file. Only that
  kind of tab, and only where shell integration is installed to say which line
  was a command. Settings > Summoned terminal > **What comes back** decides
  whether it is kept; the other two answers keep no command at all. What is
  restored is typed at the prompt and never run.
- **Git branch names** you filtered a commit graph by.
- **Window geometry, per-monitor DPI, and a monitor identifier.**

`profiles.json` holds any command line and environment variables you put in a
profile. Do not put a secret in one.

### Elsewhere

- **Pasted pictures and files**: `folio/clipboard` in the system's temporary
  directory (`%TEMP%` on Windows). A picture pasted into a terminal is saved
  there as a PNG, and on Windows a file pasted from inside another program (an
  attachment, a photo, a file in a zip folder) is saved there under its own
  name, in a folder of its own, so that what is pasted is a path. The newest 20
  are kept; older ones are deleted as new ones arrive. One still being written is
  never deleted; a program that sends nothing of it for 30 seconds is given up on,
  and what it had written is deleted, at once or, while that program still holds
  a file of it open, as soon as it lets go.
- `%TEMP%\bt-app-panic.log` — appended to if Folio panics on Windows. On macOS
  the same report goes to the temporary directory of that run as
  `folio-panic.log`, and the failure itself is in `diagnostics.log` above.
- **macOS: `~/Library/Logs/DiagnosticReports`.** When a run ends in a crash the
  system writes the report there, for every program on the machine and not only
  this one — it is macOS's file, not Folio's. Folio neither writes nor copies
  it: the next launch finds the newest one belonging to this application and
  prints its path in `diagnostics.log`, once. Delete them as you would any
  other program's.
- **macOS: a runtime directory under `$TMPDIR`.** One lock file and one socket,
  in `folio-<your uid>/`, created readable only by you and used by a second
  Folio to hand its arguments to the first. They hold no content — a path, at
  the moment you open one — and the next Folio to take the lock clears what a
  dead one left. `$TMPDIR` is already per-account on macOS; the check that
  refuses a directory somebody else owns is there because the same code runs
  where it is not.
- **macOS: the notification permission.** The first notification Folio has to
  send is where macOS asks. The answer is recorded by macOS against the
  application, not by Folio, and it is changed in System Settings ▸
  Notifications like any other program's. Refused, Folio stops asking and says
  so on the Agent page.
- **macOS: the Finder Services entry.** **Open in Folio** is declared inside the
  application itself and registered with the system when Folio runs. Nothing is
  written into your account for it and there is nothing to undo: remove the
  application and the entry goes with it.
- The Explorer context-menu row, when you switch it on. It writes two keys under
  `HKEY_CURRENT_USER\Software\Classes`, and on a Windows 11 that has
  `folio.msix` beside `folio.exe` it also registers that package for your
  account — that is a Windows package registration, not a file of ours, and it is
  what `Settings > Apps > Installed apps` then lists. Both are per-user, need no
  elevation, and are undone by switching the row off.
- The Start at sign-in row (Settings > General, on Windows), when you switch it
  on. It writes one value named `Folio` under your account's `Run` key
  (`HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Run`), holding
  the quoted path of this copy's `folio.exe` and nothing else, and Windows starts
  that program when you sign in. When the copy moves, its next start points the
  value at the new place. Switching the row off, or uninstalling, removes the
  value, and the value of the same name that Windows' Startup apps keeps for it
  (`HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run`).
  Switching it on also removes that value, so Startup apps shows the entry on.
  Per-user, no elevation.
- The three agent installers, when you switch them on, write one file each into
  Claude Code's, Codex's and Copilot CLI's own configuration directories. A dated
  copy of the file as it stood is kept beside it first. `SECURITY.md` has the
  details.
- Folio's MCP entry, when you press **Add** for it: one entry in Claude Code's
  `.claude.json` or Codex's `config.toml` — *Agents* above.
- **An update in progress, on Windows**: one `FolioUpdate-<id>` value under your
  account's `Run` key, removed when the update ends — *Updating* above.
- **An update in progress, on macOS**: one LaunchAgent file,
  `~/Library/LaunchAgents/io.github.lulu-loopp.folio.update-<id>.plist`,
  removed when the update ends, and the hidden `.Folio.app.folio-update`
  folder beside the application, which holds a staged update and keeps two
  small lock files after it — *Updating (macOS)* above.
- The PowerShell integration, when you ask for it, appends one line to the
  `$PROFILE` a PowerShell names for itself, after copying that file as it stood
  to a dated backup beside it. Delete the line to undo it.
- **Those, and the update check, are what the first-run card can ask about.** It
  offers only the rows this machine can honour, so a machine with no agent
  installed sees fewer. It is shown once, on a machine that has never run Folio,
  and it writes nothing on its own: pressing **Done** presses the same Settings rows listed
  above, and **Not now** presses none of them. The only thing the card itself
  records is that it has been shown.
- **The install channel is read locally at start.** A scoop copy carries
  `folio-install.json` in its version folder. A Homebrew copy may carry the
  extended attributes `io.github.lulu-loopp.folio.install` (the manager and
  whether uninstall runs Folio's cleanup) and
  `io.github.lulu-loopp.folio.caskroom` (the Caskroom to inspect). When the
  second attribute is absent, Folio checks only
  `/opt/homebrew/Caskroom/folio` and `/usr/local/Caskroom/folio`, then lists
  the selected Caskroom's `.metadata` folders and reads its `Folio.app` link
  to see whether it names this bundle. These are read-only directory and
  attribute reads: Folio does not read `HOMEBREW_PREFIX`, start `brew`, send
  anything, or change Homebrew's files. The package manager composes every
  attribute; an update by Folio carries only the exact attributes that exist.
- **A copy installed with winget is told by winget's own record of it.** winget
  writes no note into the folder; at start Folio reads, without changing
  anything, the uninstall entries of your account in the Windows registry
  (`HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Uninstall`)
  and looks for the one winget wrote for Folio, to see whether it names this
  copy's folder. Other programs' entries are passed over. What it found is one
  line of `diagnostics.log`, naming winget's entry and no folder.
- **Program-search folders are watched locally.** On Windows and macOS, each
  program walk reads the `PATH` it searches (on Windows the current account's,
  with `PATHEXT`; on macOS the one Folio was started with), then keeps a shallow
  filesystem watch on each existing local directory named by `PATH` so a newly
  installed program can appear without another menu opening. It reads entry
  names only when the system reports a change; it does not read file contents,
  contact remote `PATH` entries, or watch removable-volume entries.
- **Your region, on macOS.** Folio asks the system for your region setting
  (`defaults read -g AppleLocale`) and the list of installed locales
  (`locale -a`) when it starts, again when the system says your region
  changed, and again when a pane is born after the last reading failed, to
  tell each new pane its `LANG`. Nothing is written, and the
  answer stays in memory.
- Several `BT_*` environment variables make Folio write terminal content to a
  file you name — `BT_PTY_DUMP` writes every byte of every pane. None is set
  unless you set it. `docs/BT-ENVIRONMENT.md` lists all of them.
- **Uninstalling** (Settings ▸ About ▸ Uninstall Folio, `uninstall.cmd` or
  `folio --uninstall`) removes everything on this list that Folio wrote, and
  Folio's own files; it keeps the settings and session directory above unless
  you ask it to remove that too.

**And what is not stored anywhere.** There is no telemetry, no analytics and no
crash reporting on either platform: nothing above is sent, and nothing above is
written by anything but the program running as you. The update check is the only
request Folio makes on its own, and the sections at the top of this file are
the whole of it; the download it can lead to happens only when you press
**Update**.

---

## 中文

Folio 没有遥测、没有统计、没有崩溃上报。联网的只有三件事：在网页窗格或浏览器窗格中打开的页面，
无论由你还是由 agent 打开，由操作系统自带的网页引擎抓取——Windows 上是 WebView2，macOS 上是
WebKit；下面的更新检查，它还可引出下载较新的版本（见下文「更新」一节），只在你主动按下时发生；
以及对你在设置 > 连接器中添加的邮件账户或日历按下**测试**，它会连接你填写的邮件服务器或日历地址
（日历还会连接其服务器重定向到的服务器；见下文「连接器」一节）。

Folio 记住的一切都在本机，分在两个目录里。

### 更新检查

Folio 向 GitHub 询问是否存在更新的版本。检查本身对答案只做一件事：在设置齿轮上画一个标
记，并在设置 > 关于中的**版本**行显示一行。答案还可能弹出一张卡片提供较新的版本；在你
按下 **Update** 之前不会下载任何内容。

| | |
| --- | --- |
| **地址** | `https://api.github.com/repos/lulu-loopp/folio-terminal/releases` |
| **方法** | `GET`。无 query，无请求体。 |
| **发送的内容** | 一个请求头：`User-Agent: Folio`。不含版本号、构建号、操作系统、任何标识符或 cookie。GitHub 拒绝不带 user agent 的请求，这是该请求头不为空的原因。 |
| **频率** | 自动检查每 24 小时至多一次，本机所有 Folio 窗口合计——启动时，以及 Folio 保持打开时每天一次。失败——无网络、代理、限流——计入当天的那一次，过一天才重试。此外，每次按下版本行的**检查**都会询问一次，不论自动检查是否开启。 |
| **答案存放位置** | 下文那个设置目录里的 `update-check.json`：上次收到答案的时间、上次请求未得到答案的时间、返回的 tag、你已看到过的 tag，以及你选择跳过的 tag。使用 `--update-feed`（见下文）启动时，时间戳和 tag 会标记为来自本地源，之后不带该参数启动时重新询问发布页。请求进行期间，旁边的 `update-check.lock` 记录请求开始的时间，防止第二个窗口重复询问；请求结束时删除。 |
| **如何关闭** | 设置 > 关于 > **自动检查**，或在 `settings.json` 中写 `"update_check": false`。在从未运行过 Folio 的机器上，它也是初次设置卡的第一行，在那里它默认开启，且可在第一次请求之前关掉。关闭后 Folio 不再主动请求：启动时不查，每天也不查。按下**检查**仍会询问一次并写入 `update-check.json`，已找到的版本和正在进行的下载保持不变。 |

GitHub 收到的信息与任何请求一样：你的 IP 地址和时间。Folio 不额外附加任何内容。请求通过操作系统自身的 HTTP 栈发出——Windows 上是 WinHTTP，macOS 上是 `NSURLSession`——因此遵循本机已有的代理设置、证书存储和吊销检查，Folio 不携带自己的 HTTP 客户端和证书。macOS 上使用临时会话，每次检查后即销毁，请求之间不缓存任何内容。

命令行参数 `--update-feed <file-URL>` 可将更新检查指向本地文件夹，用于发版前的演练；该次启动不向 GitHub 发出任何请求，文件夹提供的内容仍须由一份发布声明担保，该声明须用当前 Folio 内置的发布密钥签名。

### 更新（Windows）

在 Windows 上，当有较新版本发布且当前副本是你自行解压的，会弹出一张卡片：**Update**、**Later**、**Skip**。在你按下 **Update** 之前不会下载任何内容。新版本就绪后，卡片上的 **Restart** 将 Folio 重启到新版本（设置 > 关于中的**版本**行可重新调出卡片）；若新版本未能启动，自动恢复到前一版本。通过 scoop 或 winget 安装的副本不会看到卡片：对应行显示包管理器自己的命令和一个 **Copy** 按钮，由包管理器负责更新。

| | |
| --- | --- |
| **按下后下载的内容** | 所选版本的三个文件：发布声明（`RELEASE-STATEMENT.txt`）、声明的签名（`RELEASE-STATEMENT.txt.sig`），以及声明中列出的 Windows 压缩包（`folio-<version>-windows-x64.zip`；未做 Windows 签名的版本为 `folio-<version>-windows-x64-unsigned.zip`）。 |
| **来源** | `https://github.com/lulu-loopp/folio-terminal/releases/download/<tag>/<file>`，按所选版本命名，不使用 "latest"；GitHub 重定向到自己的下载主机。HTTP 栈和请求头与更新检查相同：WinHTTP、`User-Agent: Folio`。 |
| **验证内容** | 用当前 Folio 内置的发布密钥验证声明的签名，再将压缩包及其中每个文件与声明中的 SHA-256 和大小比对。不符则拒绝，不改动任何文件。 |
| **Windows 签名** | Folio 还会让 Windows 读取 `folio.exe` 的签名，只用于说明 Windows 是否可能发出警告：新版就绪时读取新版的签名，此后每次启动时若新版仍处于就绪状态，再读一次；每次打开设置 > 关于时，读取正在运行的那个 `folio.exe` 的签名。启动时和关于页的读取只用本机已有的信息检查吊销，不询问任何服务器；只有按下 **Update** 之后的那次读取，可能让 Windows 向证书颁发者查询证书是否已吊销，与 Windows 对待任何已签名程序一样。 |
| **存放位置** | Folio 自身目录内的 `.folio-update` 文件夹，与 `folio.exe` 同级：下载文件、新版文件、用于回退的旧版副本、更新日志与记录。随目录一起走。 |
| **目录外写入** | 替换文件期间，在 `HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Run` 下写入一个 `FolioUpdate-<id>` 值：若更新被断电中断，下次登录时由它完成或回滚。更新结束时删除；`folio.exe --uninstall-cleanup` 可清理残留值。若已注册资源管理器菜单的包，则以新版本重新注册（撤销方式见下文资源管理器行）。 |
| **如何关闭** | 关闭自动检查（上文）：Folio 不再主动询问，因此不会弹出新卡片，除非你按下**检查**。 |

### 更新（macOS）

在 Mac 上，卡片、设置行以及按下后到重启之前的流程与 Windows 相同；不同的是替换对象和文件所在位置。Homebrew 安装的副本，只要 Homebrew 自己的记录指向该应用包，也会得到同样的卡片；Folio 在新的应用包上保留 Homebrew 已有的安装属性。若 macOS 从只读位置运行该副本（下载后未移动就打开的应用会从一个随机副本运行），或该副本所在文件夹不允许当前账户写入，则无法自行替换：**Update** 会先告知，不写入任何内容，卡片转而提供发布页。

| | |
| --- | --- |
| **按下后下载的内容** | 所选版本的两个文件：磁盘映像（`Folio-<version>-macos-arm64.dmg`）和校验列表（`SHA256SUMS-macos.txt`）。 |
| **来源** | 与 Windows 相同的地址：`https://github.com/lulu-loopp/folio-terminal/releases/download/<tag>/<file>`，不使用 "latest"。HTTP 栈和请求头与更新检查相同：`NSURLSession`、`User-Agent: Folio`。 |
| **验证内容** | 映像与校验值比对；映像内的 `Folio.app` 与当前 Folio 的签名者比对（同一 Developer ID），版本与 offer 比对，架构与本机比对——在映像上验一次，拷贝后再验一次。不符则拒绝，不改动任何文件。 |
| **存放位置** | 应用旁边的隐藏文件夹 `.Folio.app.folio-update`（安装在 `/Applications` 的副本即在该目录下）：新的 `Folio.app`、用于回退的当前版本副本、更新日志与记录。映像在读取期间挂载于此，读完即卸载；下载文件读完即删除。 |
| **目录外写入** | 应用本身，以新版本一步整体替换。替换期间写入一个文件：`~/Library/LaunchAgents/io.github.lulu-loopp.folio.update-<id>.plist`——若更新被崩溃或断电中断，下次登录时由它完成或回滚。该文件存在期间，macOS 可能提示你 Folio 开发者的软件可在后台运行。更新结束时删除；`Folio.app/Contents/MacOS/folio --uninstall-cleanup` 可清理残留文件及隐藏文件夹。 |
| **如何关闭** | 关闭自动检查（上文）：Folio 不再主动询问，因此不会弹出新卡片，除非你按下**检查**。 |

### 连接器

设置 > 连接器中是你添加的邮件账户和日历。Folio 不会自行添加任何账户或日历，你没有添加的
账户从不连接。

邮件账户直接连接你填写的两台服务器，使用操作系统自带的 TLS（Windows 上是 Schannel，
macOS 上是 Network.framework）以及本机已有的证书存储和吊销检查。连接从不经过代理，也不遵
循本机的代理设置，因此只能通过代理访问邮件服务器的机器无法使用邮件账户。

日历通过操作系统自带的 HTTP 栈获取，与更新检查所用的相同（Windows 上是 WinHTTP，macOS 上
是 `NSURLSession`），因此遵循本机已有的代理设置、证书存储和吊销检查。

| | 邮件账户 | 日历 |
| --- | --- | --- |
| **连接哪些服务器** | 你填写的收信（IMAP）和发信（SMTP）服务器，使用你填写的端口：连接一开始即加密的 TLS（IMAP 993，SMTP 465），或 `STARTTLS`（IMAP 143，SMTP 587）。选择 `STARTTLS` 时，服务器若不提供 TLS，Folio 在发送凭据之前即拒绝连接。 | 你粘贴的 ICS 地址中的主机，使用 HTTPS 和 443 端口（`webcal://` 地址按 `https://` 处理）。地址为明文 `http://`、使用其他端口或带有用户名时，Folio 在添加时拒绝。该服务器若返回重定向，Folio 会跟随到重定向指向的服务器，这台服务器由日历的发布方决定：只走 HTTPS，连续最多十次重定向（不跟随指向明文 `http://` 的重定向）。 |
| **发送什么** | 你的登录名和你粘贴的应用密码，经 TLS 发送，用于登录（IMAP 用 `AUTHENTICATE PLAIN` 或 `LOGIN`，SMTP 用 `AUTH PLAIN` 或 `AUTH LOGIN`，取服务器在 TLS 下提供的那一种）；随后发送 `LOGOUT` 和 `QUIT`。 | 对该地址发送一次 `GET`。地址本身带有私密令牌（Google 的「私密地址」、Outlook 发布的链接）：任何持有该地址的人都能读取这份日历。带一个请求头 `User-Agent: Folio`；不带 cookie（该请求关闭了 cookie，重定向设置的 cookie 也不会发回），也不发条件请求。 |
| **何时连接** | 只在你按下该账户所在行的**测试**时：登录两台服务器后即退出。添加账户时不连接。 | 你按下该日历所在行的**测试**时；以及读取日历事件时，内存中的副本已超过刷新时间（默认 30 分钟，`settings.json` 中的 `refresh_minutes` 可另行设定），或读取于地址更换之前。添加日历时不获取，也不在后台获取。这一版中只有**测试**会读取日历：agent 暂时还无法访问日历。 |
| **保存什么** | `settings.json`（`connectors.mail`）中：名称、地址、登录名、两台服务器及其端口和 TLS 选择。应用密码不在这个文件里，而在凭据存储中（见下文）。 | `settings.json`（`connectors.calendar`）中：名称、主机和刷新时间。地址不在这个文件里，而在凭据存储中（见下文）。获取到的日历只保存在内存中，从不写入磁盘。刷新时间决定何时直接使用内存中的副本而不重新获取；副本留在内存中，直到较新的一次获取取代它、日历更换地址或移除，或 Folio 退出。 |
| **日志记录什么** | 每次操作在 `diagnostics.log` 中记一行：做了什么、服务器的主机名，以及用 Folio 自己的措辞写的结果。从不记录密码、登录名或服务器的回复。 | 每次操作在 `diagnostics.log` 中记一行：做了什么、主机名和结果（事件数，或用 Folio 自己的措辞写的失败原因）。从不记录地址、事件内容或服务器的回复。 |

**凭据存储。** 在 Windows 上，每条凭据是下文设置目录中 `secrets` 文件夹里的一个文件，用
DPAPI 按你的 Windows 账户加密（换一台机器或换一个账户都无法解密；漫游配置文件会随账户带
上该账户的密钥）。在 macOS 上，每条凭据是你登录钥匙串中的一个项目，归在服务
`io.github.lulu-loopp.folio.secrets` 下，以 Folio 自己给账户的编号命名（`mail:m1`、
`calendar:c2`），从不以地址命名。无论哪个平台，以你的账户运行的程序都可以请求读取这些
凭据，就像它可以请求你的账户能读取的其他任何凭据一样。

**移除。** 在账户或日历所在行按下**移除**，Folio 先从凭据存储中删除它的凭据，再删除
`settings.json` 中的条目；日历在内存中的副本随即丢弃。用 Folio 自带的卸载功能卸载时，会
列出 Folio 保存过的每一条凭据并全部删除。手动删除设置目录时，Windows 上的 `secrets`
文件夹一并删除；macOS 上钥匙串中的项目会保留，直到你在「钥匙串访问」中删除（搜索
`Folio:`）。

### 设置与会话

| | |
| --- | --- |
| **Windows** | `%APPDATA%\Folio`，漫游配置。 |
| **macOS** | `~/Library/Application Support/Folio`。不从任何位置迁入数据：Folio 从未在 Mac 上以其他名称发布过，因此该目录下其他名称的文件夹不属于 Folio。 |

两个平台各一个目录，目录里文件名相同，文件里的键名也相同。删除该目录后 Folio 恢复为初次启动的状态。

| 文件 | 内容 |
| --- | --- |
| `settings.json` | 你的设置。 |
| `keybindings.json` | 你改过的快捷键。改过才会写。 |
| `profiles.json` | Shell 配置文件，含你填的命令行与环境变量。 |
| `schemes\` | 你添加的配色。 |
| `session.json`、`session.lock` | 待恢复的窗口、标签与窗格。见下。 |
| `pins.json` | 收藏的文件夹、文件与地址。 |
| `update-check.json` | 上次询问发布页的时间、决定齿轮是否带标记的两个版本 tag，以及你选择跳过的版本。由自动检查和**检查**写入；请求进行期间，旁边有一个 `update-check.lock`。 |
| `shell-integration\` | Folio 为 PowerShell 与 bash 整合写出的脚本。 |
| `diagnostics.log`、`diagnostics.prev.log` | 无控制台启动时的程序输出。只在启动时查一次：到 4 MiB 就把当前这份转成 `.prev.log`，顶掉上一代。 |
| `hang-reports\` | 只在窗口失去响应时写。记模块名与偏移，不记栈内容。 |
| `grants.json` | 你给 agent 的每一项「始终允许」。见下文「Agent」一节。 |
| `mcp-entries.json` | Folio 写入过 MCP 条目的配置文件夹，以及你选过「暂不」的配置文件夹。见下文「Agent」一节。 |
| `agent-actions.log`、`agent-actions.1.log` | agent 每次调用 Folio 的工具记一行。见下文「Agent」一节。 |

```powershell
# Windows：Folio 记住的全部设置与会话
Remove-Item -Recurse -Force "$env:APPDATA\Folio"

# 只清诊断
Remove-Item -Force "$env:APPDATA\Folio\diagnostics*.log", "$env:APPDATA\Folio\hang-reports" -Recurse -ErrorAction SilentlyContinue
```

```sh
# macOS：同样这两件。先退出 Folio。
rm -rf ~/Library/Application\ Support/Folio
rm -rf ~/Library/Application\ Support/Folio/diagnostics*.log \
       ~/Library/Application\ Support/Folio/hang-reports
```

更新的某一步未能启动程序时，`diagnostics.log` 会记录该程序的完整路径、Folio 的安装位置，以及启动失败的进程所在的文件夹（它的工作目录），以便仅凭日志就能定位故障。这些路径里可能带有你的账户名或文件夹名称。它们留在本机；分享日志前先看一遍。

在 Folio 之外编辑的设置、快捷键、配置文件或钉住条目文件替换了在 Folio 中设定的值时，`diagnostics.log` 会逐一记下这些值：设置或快捷键记名称，配置文件记你起的标题，钉住条目记目标——完整路径或 URL。这些记录留在本机；分享日志前先看一遍。

每次向终端粘贴，都会记一行它从剪贴板读到了什么：剪贴板的变更序号、内容的类型（文本、文件及其数量、图片及其格式）；剪贴板上没有 Folio 能粘贴的内容，或是另一个程序承诺提供的文件时，还会记下剪贴板提供的格式名称，例如 `FileGroupDescriptorW` 或 `PNG`。Folio 拒绝一次粘贴时，再记一行拒绝的类别。另一个程序承诺提供的文件由 Folio 保存后，记一行文件个数、字节数和用时。这些记录都不含复制的内容、文件名或路径。

### 网页预览的 profile

跟上面那个目录不是一处，具体在哪里取决于引擎。预览保存的东西和任何浏览器一样——cookie、
本地存储、磁盘缓存——Folio 不会删它。

| | |
| --- | --- |
| **Windows** | `%LOCALAPPDATA%\Folio\WebView2`：WebView2 引擎给预览用的 profile 目录，也包括自动填充会用的那个。放在 local 而不是 roaming，是为了让缓存和 cookie 不跟着账户在机器之间跑。 |
| **macOS** | `~/Library/WebKit/<Folio 的 bundle identifier>` 与 `~/Library/Caches/<Folio 的 bundle identifier>`：这个应用自己的网站数据，WebKit 给每个应用都放在这里。Folio 编译出来的页面规则另放在 `~/Library/Application Support/Folio/WebKit`，那不是浏览数据。 |

你在预览页面里填的表单**不会**被保存。Windows 上是把引擎的自动填充与密码保存关掉，而不
是留给它们的默认值；macOS 上引擎根本没有这两样东西可关——表单自动填充和钥匙串是 Safari
的，不属于 Folio 承载的这个视图。cookie 和缓存照常存，和任何浏览器一样。

```powershell
# Windows：清掉预览的 cookie、存储与缓存。先关掉 Folio。
Remove-Item -Recurse -Force "$env:LOCALAPPDATA\Folio\WebView2"
```

```sh
# macOS：同样一件事。先退出 Folio。
rm -rf ~/Library/WebKit/<Folio 的 bundle identifier> ~/Library/Caches/<Folio 的 bundle identifier>
```

### 浏览器档案

页面也可以不用上面预览的 profile，而在单独的浏览器档案中打开：命名档案，或 Blank。

| | |
| --- | --- |
| **命名档案** | 有自己的 cookie、登录状态、存储和缓存，与预览的 profile 和其他档案都分开。在 Windows 上，它们在档案自己的文件夹 `%LOCALAPPDATA%\Folio\BrowserProfiles\Named\<id>` 中；在 macOS 上，在档案自己的 WebKit 数据存储中，位于 `~/Library/WebKit/<Folio 的 bundle identifier>/WebsiteDataStore` 下。档案的名称和两个开关在 `settings.json` 中。设置 > 连接器 >「浏览器档案」中的「删除」会移除档案及其文件夹或数据存储，前提是已没有页面或浏览器在使用它。 |
| **Blank** | 打开时未登录任何网站。它在 Windows 上的文件夹（位于 `%LOCALAPPDATA%\Folio\BrowserProfiles\Blank` 下），或在 macOS 上的 WebKit 数据存储（其记录位于 `~/Library/Application Support/Folio/BrowserProfiles/Blank` 下），在窗格关闭时删除。Folio 意外结束时遗留的，在下次启动时删除。 |
| **社交网站** | Folio 视为社交网站的列表在 `settings.json` 中，即 `browser.social_sites`。Folio 预先填入常见的社交和视频网站，你可以在那里编辑。 |

agent 自己的浏览器窗格用 Blank 打开。在 Windows 上，打开它的 agent 会得到它的本地调试地址 `http://127.0.0.1:<port>`：这个地址只在本机可用，本机任何拿到该地址的程序都可以操控那个窗格。Folio 不把这个地址写入任何日志；浏览器把它保存在 Blank 文件夹中的一个文件里，随文件夹一起删除。macOS 上没有这种地址；两个平台上，命名档案都从不提供调试地址。

### Agent

- **Folio 的 MCP 条目。** 你在窗格的横条上或在设置 > Agent 中按下「添加」时，Folio 在 agent
  自己的配置文件中写入一个名为 `folio` 的条目：Claude Code 是 `.claude.json` 中的
  `mcpServers.folio`，位于 `CLAUDE_CONFIG_DIR` 指定的文件夹，未指定时位于你的主文件夹；Codex
  是 `config.toml` 中的 `[mcp_servers.folio]`，位于 `CODEX_HOME` 指定的文件夹，未指定时位于
  `~/.codex`。条目中是这份 Folio 的路径和参数 `mcp`，Codex 的条目还有它要传递的两个变量的名称。
  文件中的其他内容保持原样。设置目录中的 `mcp-entries.json` 记录 Folio 写入过条目的文件夹，以及
  你选过「暂不」的文件夹。设置 > Agent 可以移除这个条目；卸载时，从该记录列出的每个文件夹中移除。
- **始终允许。** 设置目录中的 `grants.json` 保存每一项「始终允许」：agent 程序、它的配置文件夹、
  访问的对象和访问的类型。在设置 > Agent >「已授权」中按「撤销」，会把它从文件中删除。
- **操作日志。** agent 每次调用 Folio 的工具，都会在设置目录的 `agent-actions.log` 中留下一行：
  时间、agent 程序、工具、结果，以及经你允许的调用是由什么允许的。一行中从不记录调用的参数、
  结果或任何凭据。日志分 `agent-actions.log` 和 `agent-actions.1.log` 两个文件，保留最新的 1 到
  2 MiB；只有带 `--purge` 的卸载才会移除它。

### `session.json` 与 `pins.json` 里有什么

两份都是明文，不加密，任何以你的身份运行的程序都能读。这跟你的 shell 历史是一个待遇；
之所以值得说，是因为里面有这些：

- **完整地址**，含 query 与 fragment。你预览过一个带 token 的 URL，那个 token 就在文件里。
- 每个终端窗格的**工作目录**。
- **文件与目录路径**——每个文件列的根、展开过哪些、选中的是哪个，以及预览过的每个文件的
  路径。
- **你手动给窗格起的名字。**
- 预览过的**页面标题**。
- 最近关闭标签的**时间戳**。
- **你最近用文件列打开过的五个目录**，以及每个目录最后一次打开的时间。
- **快捷终端中被钉住的标签最后运行过的命令**——存的是那一行本身，命令里带 token，token
  就在文件里。只有这一种标签会写，且只在装了 shell 整合、有东西说明哪一行是命令时才有。
  是否保留由 设置 > 快捷终端 > **恢复内容** 决定，另外两个选项一条命令也不
  存。恢复出来的内容只填在提示符处，不执行。
- 你在提交图里筛选用的 **git 分支名**。
- **窗口几何、每显示器 DPI，以及一个显示器标识。**

`profiles.json` 里有你写进配置文件的命令行与环境变量。不要往里面放密钥。

### 其它位置

- **粘贴的图片和文件**：系统临时目录下的 `folio/clipboard`（Windows 上即 `%TEMP%`）。粘贴到终端的图片以 PNG 格式保存在这里；在 Windows 上，从另一个程序内部粘贴的文件（附件、照片、zip 文件夹里的文件）以原名保存在这里，每个文件单独放在一个文件夹中，粘贴进去的是它的路径。只保留最新的 20 个，新的到来时删除旧的。正在写入的不会被删除；提供文件的程序 30 秒都没有送来任何内容时，Folio 放弃这次粘贴，已写入的内容随即删除；若该程序仍打开着其中的文件，则在它关闭该文件后立即删除。
- `%TEMP%\bt-app-panic.log`——Folio 在 Windows 上发生 panic 时追加写入。macOS 上同样的报告写入当次运行的临时目录，文件名为 `folio-panic.log`，错误本身记录在上文提到的 `diagnostics.log` 中。
- **macOS：`~/Library/Logs/DiagnosticReports`。** 崩溃退出时系统将崩溃报告写在这里——所有程序都是如此，不只是 Folio。这是 macOS 的文件，Folio 不写入也不复制。下次启动时 Folio 找到属于自己的最新一份，将其路径记入 `diagnostics.log`。
- **macOS：`$TMPDIR` 下的运行时目录。** 一个锁文件和一个 socket，在 `folio-<你的 uid>/` 下，仅当前用户可读，用于第二个 Folio 将启动参数交给第一个。不含任何内容，下一个取得锁的 Folio 会清除前一个遗留的文件。
- **macOS：通知权限。** Folio 首次需要发送通知时 macOS 会询问。答案由 macOS 记录在应用标识下，不由 Folio 管理，在系统设置 ▸ 通知中修改，与其他程序相同。
- **macOS：Finder 服务条目。** **Open in Folio** 声明在应用内部，Folio 运行时向系统注册。不向账户写入任何内容：移除应用，条目随之消失。
- 打开资源管理器菜单行时，写入两个注册表键到 `HKEY_CURRENT_USER\Software\Classes`；若
  Windows 11 的文件夹里有 `folio.msix`，则注册该包到当前账户（这是 Windows 包注册，不是
  Folio 的文件；该注册会出现在「设置 > 应用 > 已安装的应用」中）。这些都只针对当前账户，
  无需管理员，关闭时移除。
- 打开「登录时启动」行（设置 > 常规，仅 Windows）时，在当前账户的 `Run` 键（`HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Run`）下写入一个名为 `Folio` 的值，内容仅为这份 Folio 的 `folio.exe` 路径（带引号），别无其他；登录时 Windows 启动该程序。这份 Folio 换了位置后，下次启动时把该值改为指向新位置。关闭该行或卸载 Folio 时，移除该值，连同 Windows「启动应用」为它保存的同名值（位于 `HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run`）。打开时也会删除该同名值，「启动应用」中随之显示为开启。只针对当前账户，无需管理员。
- 三个 agent 安装行打开时，各写一个文件到 Claude Code、Codex、Copilot CLI 自己的配置
  目录里；写之前先在旁边留一份带日期的原件副本。细节见 `SECURITY.md`。
- 你为 Folio 的 MCP 条目按下「添加」时，在 Claude Code 的 `.claude.json` 或 Codex 的
  `config.toml` 中写入一个条目——见上文「Agent」一节。
- **更新进行中（Windows）**：在当前账户的 `Run` 键下写入一个 `FolioUpdate-<id>` 值，更新
  结束时删除——见上文「更新」一节。
- **更新进行中（macOS）**：一个 LaunchAgent 文件 `~/Library/LaunchAgents/io.github.lulu-loopp.folio.update-<id>.plist`，更新结束时删除；应用旁边的隐藏文件夹 `.Folio.app.folio-update`，存放暂存的更新并在完成后保留两个小锁文件——见上文「更新（macOS）」一节。
- PowerShell 整合被要求时，在 PowerShell 自己报出的 `$PROFILE` 末尾追加一行，追加前先
  在旁边留一份带日期的原件副本。删除该行可撤销。
- **以上各项加上更新检查，就是初次设置卡可能问到的全部。** 它只列出本机适用的行，
  所以没装 agent 的机器看到的更少。它在从未运行过 Folio 的机器上出现一次，自己什么也
  不写：按下**完成**按的就是上面列举的那几行设置，而**暂不**一行也不按。卡本身记下的
  只有一件事：它已经出现过。
- **安装渠道在启动时于本机读取。** scoop 安装的副本在其版本文件夹中带有
  `folio-install.json`。Homebrew 安装的副本可能带有扩展属性
  `io.github.lulu-loopp.folio.install`（包管理器，以及卸载时是否运行 Folio 的清理）和
  `io.github.lulu-loopp.folio.caskroom`（要检查的 Caskroom）。没有第二个属性时，Folio
  只检查 `/opt/homebrew/Caskroom/folio` 和 `/usr/local/Caskroom/folio`，再列出所选
  Caskroom 的 `.metadata` 文件夹，读取其中的 `Folio.app` 链接，看它是否指向这个应用包。
  这些都是只读的目录与属性读取：Folio 不读取 `HOMEBREW_PREFIX`，不启动 `brew`，不发送
  任何内容，也不改动 Homebrew 的文件。所有属性都由包管理器写入；Folio 更新时只沿用已经
  存在的那些属性。
- **用 winget 安装的副本，依据 winget 自己的记录识别。** winget 不在文件夹中写任何标记；
  Folio 启动时只读不改地读取 Windows 注册表中当前账户的卸载条目
  （`HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Uninstall`），找到 winget
  为 Folio 写的那一条，看它是否指向这个副本的文件夹。其他程序的条目一概略过。查到的结果
  在 `diagnostics.log` 中记为一行，只写 winget 的条目，不写文件夹。
- **程序搜索文件夹只在本机受到监视。** 在 Windows 和 macOS 上，每次程序扫描都会读取所
  搜索的 `PATH`（Windows 上是当前账户的，连同 `PATHEXT`；macOS 上是 Folio 启动时得到的），
  并浅层监视 `PATH` 中现有的每个本地文件夹，让新安装的程序不必等到再次打开菜单就能出现。
  只有系统报告变化时才读取条目名称；不读取文件内容，不连接远程 `PATH` 条目，也不监视
  可移除卷上的条目。
- **macOS 上的地区设置。** Folio 启动时、系统通知地区已更改时，以及上次读取失败后又有
  新窗格创建时，会向系统询问你的地区设置（`defaults read -g AppleLocale`）和已安装的
  locale 列表（`locale -a`），以告诉每个新窗格它的 `LANG`。不写入任何内容，结果只保存在
  内存中。
- 若干 `BT_*` 环境变量会让 Folio 把终端内容写到你指定的文件——`BT_PTY_DUMP` 写的是每个
  窗格的每一个字节。你不设，它们就都不生效。全部列在 `docs/BT-ENVIRONMENT.md`。
- **卸载**（设置 ▸ 关于 ▸ 卸载 Folio、`uninstall.cmd` 或 `folio --uninstall`）移除上述 Folio 写入的全部内容以及 Folio 自身的文件；设置和会话目录保留，除非你要求一并移除。

**不存于任何位置的。** 两个平台上没有遥测、没有统计、没有崩溃上报：上述内容不会被发送，写入它们的也只有以你身份运行的程序。更新检查是 Folio 唯一主动发出的请求，本文开头几节就是它的全部；检查可能引出的下载只在你按下 **Update** 时发生。

### Input recordings (2026-09-20)

`BT_PTY_INPUT_DUMP=<path>` is the send-side companion to `BT_PTY_DUMP`. It is off
unless you explicitly set a nonempty path, including in release builds. It writes raw
queued input and a timed, per-pane manifest with the caller's reason label to
`<path>.in` and `<path>.in.chunks` (later panes add `.2`, `.3`, etc. to the raw path).
It **records your keystrokes, including anything typed at a password prompt; for a
diagnosis you run yourself, never to be shared unread**. See [BT-ENVIRONMENT.md](BT-ENVIRONMENT.md).
