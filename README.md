<picture>
  <source media="(prefers-color-scheme: dark)"
          srcset="assets/readme/hero-dark.svg">
  <img src="assets/readme/hero-light.svg" width="100%"
       alt="Folio, a terminal for Windows and macOS that typesets LaTeX and
       marks the tab of an agent waiting for you. Beside the name, a terminal
       pane shows a display formula typeset in a command's output, above the
       next prompt.">
</picture>

[![License: MIT or Apache-2.0](https://img.shields.io/badge/license-MIT%20or%20Apache--2.0-green)](#licence)
[![Build](https://github.com/lulu-loopp/folio-terminal/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/lulu-loopp/folio-terminal/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/lulu-loopp/folio-terminal?include_prereleases&label=release&color=blue)](https://github.com/lulu-loopp/folio-terminal/releases/latest)
[![Downloads](https://img.shields.io/github/downloads/lulu-loopp/folio-terminal/total?label=downloads&color=pink)](https://github.com/lulu-loopp/folio-terminal/releases)
[![Platforms](https://img.shields.io/badge/platform-Windows%20%7C%20macOS-8a2be2)](#install)

Folio is an open-source terminal for Windows and macOS. It typesets LaTeX where
a command prints it, previews files beside the prompt, lets panes and windows
move freely, and marks the tab of an agent that is waiting for you.

[中文说明](README.zh-CN.md) · [Shortcuts](docs/shortcuts.md) ·
[Security](SECURITY.md) · [Changes](CHANGELOG.md)

## Install

**Windows** — take the zip from the
[releases page](https://github.com/lulu-loopp/folio-terminal/releases), unpack it,
and run `folio.exe`. No installer; the files in it belong together, so keep the
folder as it came. Windows 10 1809 or newer, 64-bit.

**macOS** — take the DMG from the [releases page](https://github.com/lulu-loopp/folio-terminal/releases) and drag **Folio** to Applications.
Needs an Apple silicon Mac running macOS 14 or newer. Or, with Homebrew:

```sh
brew trust lulu-loopp/folio
brew install --cask lulu-loopp/folio/folio
```

(The first line is for Homebrew 7 and later, which load a third-party tap only
once it is trusted; an older Homebrew does not know the command and does not
need it.)

On Windows, winget has it too:

```sh
winget install --id WeiyiShi.Folio --exact
```

Or with Scoop, which adds a bucket only with git (on a Scoop without it,
`scoop install git` first):

```powershell
scoop bucket add folio https://github.com/lulu-loopp/scoop-folio
scoop install folio
```

[`docs/install.md`](docs/install.md) has the rest: what is in the archive, what
the first run asks, and what to do if the system puts a panel in front of you.

## Uninstall

Take Folio out the way it came in:

- **Windows zip** — open **Settings ▸ About ▸ Uninstall Folio**, or quit Folio
  and double-click `uninstall.cmd` in its folder.
- **scoop** — quit Folio, then `scoop uninstall folio`; it runs the same
  cleanup for you.
- **winget** — quit Folio, then
  `cmd /c "folio --uninstall-cleanup && winget uninstall --id WeiyiShi.Folio --exact"`:
  the cleanup first, winget only once it succeeded, since winget runs nothing of
  Folio's. Settings ▸ About shows this line for a winget copy.
- **macOS DMG** — open **Settings ▸ About ▸ Uninstall Folio**, or quit Folio and
  run `/Applications/Folio.app/Contents/MacOS/folio --uninstall`. Either one
  removes Folio completely, the app included.
- **Homebrew** — quit Folio, then `brew uninstall --zap folio`.

Only the files Folio installed are removed, and its folder only if nothing else
is left in it; a file of your own in the folder stays, and the uninstall names it.

If something Folio set up cannot be removed — a file another program holds, for
example — the uninstall says which, keeps the program so you can run it again,
and keeps your settings and data even if you asked for them to go. If the
computer loses power while the files are being removed, run the uninstall again
from the same folder: it removes what is left.

The uninstall removes what Folio set up outside its folder — the Explorer or
Finder menu, the line it added to your PowerShell profile (with the profile file
itself and the one copy it kept, when Folio made them), agent hooks — and keeps
your settings and data. To remove those too, turn on **Also remove settings and
data** in Settings, answer `n` in `uninstall.cmd`, or add `--remove-data`;
Homebrew's `--zap` already removes the settings folder. Its lines are in the
language Folio is set to. [`docs/install.md`](docs/install.md#uninstalling) says
what its exit codes mean.

## What it does

<picture>
  <source media="(prefers-color-scheme: dark)"
          srcset="docs/screenshots/terminal-math-dark.png">
  <img src="docs/screenshots/terminal-math-light.png" width="100%"
       alt="One terminal pane, the output of a single command typeset where it
       was printed: prose carrying inline formulas, and three display ones.">
</picture>

*The LaTeX a command prints is typeset where it was printed.*

<picture>
  <source media="(prefers-color-scheme: dark)"
          srcset="docs/screenshots/preview-markdown-dark.png">
  <img src="docs/screenshots/preview-markdown-light.png" width="100%"
       alt="A markdown document typeset in a preview pane beside a terminal: a
       heading, a table, a code block and a display formula, readable at once.">
</picture>

*A file is read beside the prompt, and a markdown one typed into where you read it.*

<picture>
  <source media="(prefers-color-scheme: dark)"
          srcset="docs/screenshots/settings-agents-dark.png">
  <img src="docs/screenshots/settings-agents-light.png" width="100%"
       alt="The Agent page in Settings: a row each for Claude Code, Codex and
       GitHub Copilot CLI, each saying which file its switch writes to, all
       three off, and a fourth row for the end of a turn.">
</picture>

*[The agent waiting for you](docs/features.md#made-for-agents) is marked on its tab.*

- [LaTeX in the terminal](docs/features.md#latex-rendering-in-the-terminal) — `$…$` and `$$…$$` in command output, typeset in the line they were printed on.
- [Preview beside the prompt](docs/features.md#preview-beside-the-prompt-files-pdf-video-web) — PDF page by page, video playing, a web page with an address field.
- [Markdown you edit where you read it](docs/features.md#markdown-you-can-edit-where-you-read-it) — in the reading typeface, saving every other byte of the file untouched.
- [Panes, tabs and windows that move](docs/features.md#panes-tabs-and-windows-that-move) — split, tear off, float, and the sessions inside keep running.
- [A terminal on a hotkey](docs/features.md#a-terminal-on-a-hotkey) — ``Win+` ``, or ``⌃` `` on a Mac, brings one down over whatever is on the screen.
- [Search everything](docs/features.md#search-everything) — actions, panes, commands, files and settings in one box.
- [System integration](docs/features.md#windows-integration) — the Explorer and Finder right-click menus, and VS Code's external terminal.
- [English and Chinese](docs/features.md#english-and-chinese) — every string in Folio's own interface in both, switched from one row in Settings.

Every feature is described in full, with the rules it follows, in [docs/features.md](docs/features.md).

## Privacy

Folio collects nothing: no telemetry, no analytics, no crash reporting. Three
things reach the network: a page opened in a web or browser pane, by you or by
an agent; the update check, one `GET` of `https://api.github.com/repos/lulu-loopp/folio-terminal/releases`
carrying no version and no identifier — once a day on its own, which
**Settings > About > Automatic check** (or `"update_check": false`) turns off,
and once each time you press **Check** on the Version row; and Test on a
Connectors account, which connects to the mail servers or the calendar address
you entered. Settings, profiles and sessions live on your own machine and go nowhere;
[`docs/PRIVACY.md`](docs/PRIVACY.md) says what is in each file.

## Feedback

Something broken goes in an [issue](https://github.com/lulu-loopp/folio-terminal/issues). An idea, a feature you would like, or a question goes in [Discussions](https://github.com/lulu-loopp/folio-terminal/discussions), where the next person can find the answer.

## Licence

MIT or Apache-2.0, at your option; [`THIRD-PARTY-NOTICES.md`](THIRD-PARTY-NOTICES.md) carries every dependency's and [`TRADEMARK.md`](TRADEMARK.md) the name and the marks.

## Building and contributing

[`docs/BUILDING.md`](docs/BUILDING.md) builds it from source and points on to [`CONTRIBUTING.md`](CONTRIBUTING.md) and [`SECURITY.md`](SECURITY.md).
