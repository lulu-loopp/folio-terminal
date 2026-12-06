# Folio — the rules in force

This file is the current rules. `DESIGN.md` is the history of how they were
decided. When a dated entry overrides a rule, this file changes in the same
commit; the dated entry is not the rule.

`docs/ARCHITECTURE.md` holds the shape — processes, crates, ownership, lanes,
doors, chains. This file holds one row per subsystem: what is true now, and
where it was decided.

**How to read a row.** `folded` means the rule below was written from the entries
after every later correction, and is the rule. `not yet folded` means nobody has
read the entries end to end yet; the addresses are listed and **the entries
themselves are still the only authority for that subsystem.** A `not yet folded`
row is a promise of where to look, not a summary.

**How to fold a row.** Read every entry listed, in order, including the trailing
undated ones at the end of `DESIGN.md`, which are the most recent and are usually
the correction. Write the rule as it stands after all of them. Change the state
to `folded` in the same commit. Never cite a line number.

The subsystem list is the one the 2026-09-21 breadth survey opened: its
fifty-one rows, plus two cross-cutting rows (doors, threads and lanes) that are
not a subsystem but are a rule. Row 54, the look of the window, was added on
2026-09-22 with the written UI spec. Row 55, tickets, was added on 2026-09-23:
it is not a subsystem either, but a ruling about how every change is drafted.
Row 56, the preview's load, watch and formulas, was added on 2026-10-17
(T-CHAINS-72): the contract of a cross-crate chain that no row held.

---

## The history's own defects, recorded as facts

These are properties of `DESIGN.md` that a reader will hit, listed so that
hitting one is not a discovery:

- **Duplicated section numbers.** §7.14, §7.19, §7.45 and §7.46 each appear
  twice, under different titles and different dates. A citation of one of these
  numbers alone does not identify an entry; cite the title with it.
- **About twenty-five trailing entries carry no section number at all.** They
  are the most recent entries and they are frequently the correction to a
  numbered one above. A fold that stops at the numbered sections is wrong.
- **`## 8` was overwritten.** Commit `3d46a3e7` replaced the `## 8. 依赖策略`
  heading with a §7 sub-entry. Its one-paragraph body still dangles at the end
  of §7 and is about the vendored terminal seam, not about dependencies. Sixteen
  comment lines in four manifests cite "`docs/DESIGN.md` §8's bar" for a rule
  that never had that body. **The dependency policy now lives in
  `docs/ARCHITECTURE.md` §3.3**, restated from what those manifests practise.
- **Superseded rules stay inline**, marked in place rather than removed, so
  currency is recoverable only by reading an entry plus every later correction.
  That is the cost this file exists to remove.

---

## The index

### 1. Terminal grid and scrollback — `not yet folded`
Entries: §3.1 *the content lifecycle event table (v3.7, single-ownership
revision)*; §3.3 *documents and viewport projections*; the `lifecycle.rs` module
doc in `bt-term`. Owner: `TerminalAdapter` / `TranscriptStore` /
`DualPlaneSession`.

### 2. The resize transaction — `not yet folded`
Entries: §3.1; §7.53a *a resize transaction is opened by a reflow and can only be
closed by one*; the M1.7 and M1.8 plan documents. Owner: `ResizePlan`,
`DualPlaneSession::resize_at`, and roughly ten free functions in `main.rs`.
The rule is spread across four places and that is itself the finding.
Also: trailing entry 2026-09-23 *Decoration never covers text* — a pane's first
shell-integration mark causes at most one extra grid change in its lifetime (the
rail's reserve); the alternate screen and later marks cause none.
**The order a resize runs in** (T-CHAINS-72, 2026-10-17; read off the code and its
doc comments, and the contract of `docs/ARCHITECTURE.md` §7.2.2 — the entries above
are still unfolded). This is the ordering `Runtime::flush_pending_pty_resize`
represents, and a ticket that moves a hop keeps it:
1. **The solve comes before the carry.** A new rectangle is solved into seat
   rectangles, the rectangles into each pane's columns and rows, and only then
   does a pane's grid or its shell hear anything; the solver takes no part in the
   debounce (`Runtime::resize`; red line L10).
2. **The picture follows the hand; the shell hears once per gesture** (owner's
   ruling 2026-08-06). A shown pane's actor reflows in the solve's own turn
   (`ShellSession::propose_size`); what waits is only the notification to the
   pseudoconsole, until the pane's 200 ms quiet window has passed *and* no hand is
   on the geometry (a held divider, the OS's size-move loop): one gesture, one
   `ResizePseudoConsole`. A pane behind another tab defers its reflow to the same
   release, and a tab brought forward re-solves.
3. **At the release, four steps in this order, for every pane**
   (`commit_leaf_resize`): the actor reflows if it is still behind the released
   grid; the input-region phase is sampled; the pseudoconsole is told, only if the
   grid is one the child has not got; and the request is reconciled
   (`mark_pty_resize_requested_at`), or, when the child was told nothing, the
   transaction is settled unchanged. The reconcile is not optional: without it the
   resize epoch never quiesces, the PSReadLine repair is never paid and the pane's
   decorations stay withheld.
4. **A queued release always carries the last grid the pane was solved to.** A
   solve that moved either grid queues a release and never cancels one, because
   only a release closes the transaction `resize_at` opened; a solve that moved
   neither schedules nothing. A shell still being born is owed the size it missed
   and is told it when it lands (`ShellSession::apply_owed_resize`).
The release runs once per window turn, after every other task that can change a
session (`Runtime::turn`), and the transaction closes in a later turn
(`Runtime::finish_resize_if_quiescent`). All of it is on the window thread today
(`docs/ARCHITECTURE.md` §5.3 row 12); the move to a session lane must keep it.

### 3. PTY and ConPTY — `not yet folded`
Entries: §1.3 *the thread and resource model*; the `bt-pty` crate doc. Owner:
`PtySession` plus the `Retirements` reaper.

### 4. Shell integration marks — `folded`
**Rule.** The `OSC 133 A/B/C/D` plus `OSC 7` marks are the authoritative
prompt/input/output boundary for each screen that emits them: scanned before
`vte` swallows them by `bt_term::inline_image::Osc1337Scanner`, kept in
`bt_term::command_marks::CommandMarkLedger`, surfaced as
`AdapterEvent::ShellIntegration`. PowerShell integration is process-scoped and on
by default: for an actual `powershell` or `pwsh` executable whose row contains
only documented non-terminal host switches, the single spawn seam appends exactly
`-NoExit -Command <guarded text loader>`. It classifies each edition with that
host parser's ordered switch spellings, aliases and minimum prefixes. A terminal
`Command` tail is joined with one space and an `EncodedCommand` is decoded as
strict base64 UTF-16LE; only when that exact resolved executable and argv have
parsed successfully in the target host does Folio append `CRLF` and the loader
inside the same command. Existing `NoExit` is preserved and a terminal command
never gains it. `File`, `CommandWithArgs`, stdin, `NonInteractive`, invalid or
unknown argv, an unknown/failed/invalid parse answer, and a composed Windows
command line above 32,766 UTF-16 code units are left byte-for-byte unchanged;
Settings projects that same current answer. A probe failure is unknown, not
invalid: the next birth may schedule another question on the background worker,
but no birth waits for it, and one exact executable and argv may start at most
three parser probes from births in a process; a visit to the Profiles page asks a
failed question once more, and the row says "could not be determined" while the
last answer is a failure. Startup and every profile-table change ask all
command-bearing PowerShell rows on the existing background preparation worker;
a birth with no answer yet still starts as written and never waits. The loader
reads Folio's own `shell-integration/folio.ps1`. Restart, split, duplicate,
restore and Recent all use that same seam. A row which cannot be composed may
offer one Settings action which writes the guarded managed line to that edition's
`$PROFILE.CurrentUserCurrentHost`; rows with `NoProfile` do not, and neither does
any row unless both an ordinary session of the edition (the scopes without a row's
arguments, its Process scope the account's fresh environment's) and the row
itself (its own `-ExecutionPolicy`) would load that file — the file every session
of the edition reads (release read B1). A present line is "loaded via $PROFILE"
under the same two conditions only. The installed fact and policy are observed per
edition, once on each Profiles-page visit; a question that got no answer is said as
undetermined and asked again on the next visit. Before writing, Folio records in
`integration-profile-files.json`, under the marks lock, the edition, whether it is
creating the file and its folders, and the one copy it takes of a file that was
there before its first write; Undo, the Settings remover, `--remove-shell-integration`
and both uninstall verbs remove the managed line, then the copy, then — only when
Folio created it and nothing but whitespace is left — the file and each empty
folder it created. A removal takes no copy. **A one-click edit is made against one
revision** (0.4.8 G7): Enable against the profile's bytes as the check its row is drawn
from read them, its Undo against the bytes that Enable wrote; the writer reads the file
again under the marks lock immediately before the edit and, when the bytes differ,
writes nothing and refuses with "changed elsewhere, reload". Undo puts the file back to
the bytes it held before that Enable — Folio's line and the separator it added, byte for
byte — so it never takes out a line the person wrote or edited; an Enable that finds a
line in a form Folio owns already there writes nothing and offers no Undo. A PowerShell that does not say where
its `$PROFILE` is, and that the record does not locate, is reported with what is
left there and refuses nothing. The Settings remover is offered only for a line in
a form Folio owns. The PowerShell script returns outside `TERM_PROGRAM=Folio`, so
that line is inert in other terminals; a nested PowerShell is integrated only where
its `$PROFILE` carries the line, by inheriting the declaration.
The bash and zsh scripts act wherever they are sourced.
No path changes execution policy.
Every writer of that
record takes the advisory lock with an explicit asker: `Asker::InApp` waits
behind Folio's own writers with no deadline, and up to `OUR_TURN` for a holder
in another process, reporting only that second wait running out; `Asker::Door`
refuses at once with the same error. Which holder is ours is known by
construction — every writer in this process stands in `profile_marks`'s
in-process queue before it takes the OS lock — never by asking the OS. `cmd.exe` carries `A` and `D` through its
prompt string; `B` is still refused where there is no `C`.
**From.** T-INTEGRATION-INJECT-1 (owner ruling 2026-10-04); §7.6 *terminal notifications* (the single scanner seam, no vendor
patch); §7.57 *`cmd.exe` finally has a scale on its command rail*; superseded
§7.1.6j (the old opt-in `$PROFILE` offer and backup; only its shell-owned
profile-path discovery remains); `docs/shell-integration.md`, which states it is the authority for the
protocol; trailing entry 2026-10-09 *Enable and Undo of the `$PROFILE` line are made against one
revision of the file*; trailing entry 2026-09-21 *Folio's own writers wait their turn for the
marks record*; trailing entry 2026-09-21 *a removal that found nothing says
nothing in the window*; trailing entry 2026-09-23 *a writer of Folio's waits
behind another of Folio's writers for as long as that one takes; the two-second
bound is only for a holder in another process*.
**Overrides.** The 2026-09-21 lock entry replaces a bare `try_lock` whose busy
case surfaced as a red toast. The 2026-09-23 entry replaces that entry's
"`Asker::InApp` … waits its turn up to `OUR_TURN`" for a holder in this process,
which gave a false `WouldBlock` whenever our own writer's I/O outlasted two
seconds. T-INTEGRATION-INJECT-1 replaces §7.1.6j's broad automatic profile
writer with process-scoped injection and an explicit legacy-line remover.
T-INTEGRATION-INJECT-4 restores a narrow, one-click per-edition fallback only
beside rows whose argv cannot be safely composed, subject to the `NoProfile` and
execution-policy gates.
There is no §7.1.5c; the marks rules live in the
sections above.

### 5. The printed-path chain — `folded`
**Rule.** A pane recognises a bare printed path **in its own shell's namespace
only** — `bt_transcript::paths` with the pane's namespace read from the profile's
directory-namespace and integration pair, never guessed from the text — across
every file type and directories, off the projection layer's whole logical line,
and underlines it only once the disk says the name exists (`bt_term::verify_path`,
which is an existence question: the trailing-dot rule, then
`may_read_unasked_through_links`, then one metadata call). A candidate touching
the last visual cell of a row is suppressed, because it may be truncated. **A
relative name is read against the pane's own folder and nowhere else** — the
last `OSC 7` if one arrived, else the spawn place (`reference_directory()`); a
pane that has neither marks nothing, and no parent, sibling, workspace root or
recently printed absolute path is tried. A seam is one character-class
transition, not a list of stops: a mark a path is never spelled with ends the
name in whichever width it was typed (`is_seam_separator` reads its class off
`is_path_tail_char`). An ASCII separator needs a witness — a non-ASCII character
glued behind it — because it may be part of a name (`a.md,b`); a non-ASCII
separator is prose and needs none, so `…md。18` ends at the `。`. Every reading is
still offered longest first, so a name that really holds a `、` is asked about
whole before the shorter one. **The separator that admits a bare relative name is one
that divides two segments**, so that test is asked of the name with its trailing
separators taken off: `docs/` is `docs` with a slash after it and is refused,
while `docs/plans/` is a directory somebody named and is a link whose span
carries the slash as printed.
Freshness is asymmetric: **a "yes" is never re-asked** and expires only at the
command boundary; **a "no" is re-asked** whenever the program prints the name
onto a freshly changed row (a repaint is not a printing); and **the press puts
the question again** as its own re-check. The gesture is plain click = open it
in this window, `Ctrl`/`⌘`+click = hand it to this machine's registered handler,
reveal for a folder. **A share on another machine (`\\server\share\…`) is never
asked about** — not on a hover, a press or the modifier going down; a plain click
raises the preview's network card, and `Ctrl`/`⌘`+click hands it to the system
through the files column's door on the OS hand-off lane, where it meets the same
program list a local file meets. A device path, a verbatim spelling and a WSL
distribution the pane is not standing in are not another machine's share and keep
their answers. **A link written in a previewed document answers the same row**
(`preview::link_action` feeds the one table, `reference_activation`).
**All verification runs on a lane of its own, never the
window thread**, and the worker produces the door's input with the door's own
function (`bt_platform::resolved_for_a_door`), arriving as `VerifiedTarget`.
**From.** §7.1.5j *bare printed paths are recognised, underlined and clickable,
for every file type*; §7.1.5k *systematic hardening: the end-of-row truncation
gate and the five gates rewired*; §7.30 *a half-width punctuation mark followed
by a Chinese character ends the name — a candidate's several readings, asked
longest-first*; §7.1.5g *link activation, Ctrl+click and the five-arm routing
table*; trailing entries 2026-09-20 *the window thread never asks the disk about
a path a program printed*, *a name printed again is asked about again*, *a press
asks what a pointer move asks*; trailing entries 2026-09-21 *correction: what a
reveal must still know*, *correction: the component-by-component link walk is
withdrawn*, *correction: the worker produces the door's input with the door's own
function*, *a printed path may hold spaces; the disk still says which reading is
real*; trailing entry 2026-09-22 *a seam sits on the mark that ended the name,
whichever keyboard wrote it; and a relative name is read against the pane's own
folder or not at all*; trailing entry 2026-09-22 *a trailing slash is not the
evidence a bare reference is admitted on; it is the person naming a directory*;
trailing entry 2026-09-22 *a full-width stop needs no witness*;
the project owner's ruling of 2026-09-21 that Ctrl+click on a printed path opens
it, as before; the owner's ruling of 2026-09-21 that a relative name's folder
is never guessed; trailing entry 2026-09-23 *Ctrl+click hands a share on another
machine and a link of any scheme to the system; a plain click and a hover are
unchanged, and a document's links answer the same row*.
**Overrides.** The owner's 2026-09-21 ruling withdrew the 2026-09-20 reveal-only
rule and removed the volume question it had introduced. The owner's 2026-09-21
ruling (「UNC 与任意协议链接 Ctrl+点击交给系统、悬停不碰 UNC、普通点击不变」) and
2026-09-23 ruling (document links follow the terminal's rule) replaced "a share is
the card under either modifier" for `Ctrl` only, landed with ticket 14 once
hand-offs were off the window thread. The per-component link
walk, its hop limit and its locality type were withdrawn the same day. The
denial-permanence rule was reversed twice: on 2026-08-25 (denials expire) and
again on 2026-09-20 (re-ask on reprint).

### 6. `OSC 8` hyperlinks — `folded`
**Rule.** An HTTP(S) link whose visible text starts with its target, with or
without the scheme, ends before the first post-prefix byte in the terminator
class used by bare addresses; its trailing text loses the link and resting
dots. ASCII sentence punctuation is outside that class and stays linked. The
protected prefix ends where the declared target itself stops being
address-shaped, at its first Unicode punctuation or whitespace character, so
an IRI target's ideographs stay linked while a target that runs on into
Chinese is cut there like its label. A program-chosen label and a non-HTTP(S)
target stay whole, and the target is unchanged. **A declared HTTP(S) target whose host does
not parse is no declaration** (owner ruling 2026-10-06): the span is plain text and the bare
address recogniser reads it, so `http://www.glancepc.com：` declared by an autolinker becomes a link
to `http://www.glancepc.com` and the full-width colon stays prose. The host check is one function,
`bt_transcript::web_host_parses` (the WHATWG host parser, IDNA included), and it is the check the
address door refuses with (`webnav::Refusal::InvalidHost`), so a link Folio draws is never one its
own door would refuse as malformed. The scope is one captured row: a soft-wrapped continuation fragment
that does not begin with the target stays linked (T-71B;
`bt-transcript::CapturedRow`, invoked by `bt-term::cell_capture` before
transcript or viewport clipping; trailing DESIGN entry 2026-09-30). An `OSC 8`
target and a recognised bare path are the same object: the
bare path is written into the cell as an implicit `CellHyperlink` carrying a
`file:` target, so both travel one routing table with one gesture policy, and an
`OSC 8` target is asked of the same verdict ledger on the pointer event that
meets it. `OSC 8` is exempt from the end-of-row truncation gate alone, because
the application declared the whole target itself. The gesture: plain click = this
window's answer (the seat for a page or a file, the files column for a folder,
the network card for a share, nothing for `mailto:` or any other scheme);
`Ctrl`/`⌘`+click = the system's — the browser for `http`/`https`, the registered
handler for a file, Explorer for a folder, **the system for a share on another
machine, and whatever the machine has registered for any other scheme**
(`mailto:`, `vscode:`, `ssh:` …), with no list of schemes. A refused press is said on
the hover line with why, and only what is true (owner ruling 2026-10-06): `address invalid`
for text that is not an address (a host that does not parse, no host, a control character, a
target that names nothing this machine can name), `blocked` for an address the door will not go
to (a scheme, userinfo), `no program to open it` for one the system took and had nothing for; a
page's foot and a refused link in a document use the same three. A single letter before a
colon is a drive, not a scheme, and a path never leaves as a URI. **A link in a
previewed document follows this row**, both halves. **An `[Image #k]`
placeholder in an agent's input area is the same object again**: a pane learns
`k → target` only from an `OSC 8` link whose whole label is `[Image #k]` (the most
recent per number, at most 64, emptied when the shell starts a command), and on
the live rows at and after the start of the shell's open region — the whole grid
without integration or on the alternate screen, no row between regions — the
placeholder becomes an implicit `file:` link once the verdict ledger says the
file exists. A number with no learned target, in a pane that has learned one, is
looked for in `<folder of the most recently learned target>` as `<k>.<that
target's extension>` and then `<k>.png`, `.jpg`, `.gif`, `.webp` (the names
Claude Code gives a stored picture), and is a link to the first of them the
verdict ledger says exists; a learned target wins, and nothing is inferred from
an empty table. A candidate's "no" is asked again whenever the program draws the
placeholder's row again, and a placeholder the program's own word wrap split at
its inner blank (`…[Image` over `#k]…` on the next line) is one link over both
halves. Claude Code's number is its own counter, shared with pasted text, so it
is never mapped to the pictures Folio itself saved for a paste.
**From.** §7.1.5g *link activation and the five-arm routing table*; §7.1.5j ①
(a hit folds into a `file:` target and feeds the existing table); §7.1.5k ①;
trailing entry 2026-09-23 *Ctrl+click hands a share on another machine and a link
of any scheme to the system; a plain click and a hover are unchanged, and a
document's links answer the same row*; trailing entry 2026-09-29 *in an agent's
input line, `[Image #N]` is a link to the picture the pane saw that agent link the
same label to*, and the owner's ruling of 2026-09-29 that a number not yet
linked is inferred beside the newest learned picture, bounded by the disk;
trailing entry 2026-10-08 *every pasted picture's `[Image #N]` on an agent's
input line can be opened, not only the last one*; trailing entry 2026-10-09 *a declared link
whose host does not parse is read by the recogniser, and a refused link says why*.
**Overrides.** §7.1.5g's original "plain click does nothing, Ctrl hands it over"
was reversed by the 2026-08-20 ruling *plain click stays in the window, Ctrl+click
hands it over*, aligning hyperlinks with image references. The owner's rulings of
2026-09-21 (share and any-scheme links to the system on `Ctrl`) and 2026-09-23
(document links follow the same rule) replaced the refusal of every scheme but
`http`, `https` and `file` under `Ctrl`.

### 7. Math and table detection (`bt-detect`) — `not yet folded`
Entries: §4.6b *a window may begin in the middle of a block without needing
history first*; §4.6d *two formulas on one line do not suppress each other, and a
row separator need not be an ampersand to be read*; the `bt-detect` crate doc;
trailing entry 2026-09-29 *A formula inside a multiplexer's pane is detected in
that pane's own rectangle and drawn inside it* (T-PANE-COLUMNS, with the design
note `docs/plans/design/pane-columns-2026-09-29.md` and the `bt_detect::frame`
module doc). Math identity and stability are per `(screen row, pane rectangle)`;
the whole-row freshness tier remains the owner for printed paths and image
placeholders (T-PANE-IDENTITY, 2026-10-01).

### 8. Selection — three models, by ruling — `folded`
**Rule.** This window keeps three selection models on purpose, each in its own
coordinate system, and that is a ruling and not a debt: the terminal grid's is a
pair of `bt_doc::ContentAnchor`s over cells, owned by `DualPlaneSession`; the
source and editing face's is `preview_edit::EditCaret`, two byte offsets into one
flat string on a monospace grid; the rendered-markdown face's is
`preview_select::Place`, a block/piece/offset triple ordered by document order so
a place survives a scroll. §7.31 rules that the source face's arithmetic cannot
be carried onto proportional reflowed text. **They converge at the clipboard
door, not in a selection type** — `main::recoverable_clipboard_write` over
`bt_platform::set_clipboard_text` — which the terminal reaches through
`write_selection_text` and the rendered page through `preview_select::copy_text`.
**From.** §7.31 *the words a page renders can be taken away: the selection lands
on the layout layer and what copies is what was read*; §7.1.3q; §7.1.3w. The grid
model's own rule is `nowhere written` as an entry; it lives in
`bt_doc::anchor::Selection` and `DualPlaneSession::selection_text`.
**Overrides.** §7.1.3w (owner's ruling 2026-09-11) reverses §7.1.3q's face rule:
the caret's prose block now stays in the body face and only code, tables and
formulas turn monospace.
**Correction to an earlier claim.** The three do **not** converge at
`write_selection_text`; that function serves `DualPlaneSession` only.

### 9. Copy and paste, and `OSC 52` — `folded`
**Rule.** This terminal acts on `OSC 52` in **neither direction**:
`TerminalAdapter::new` configures it disabled, so a program can neither put text
on the reader's clipboard nor read it back, and no store is decoded. Clipboard
reads and writes happen at one door (`bt_platform::set_clipboard_text` and its
read twin), today on the window thread.
**From.** The rule is `nowhere written` in `DESIGN.md`; it lives in
`crates/bt-term/src/adapter.rs` with its pin in `bt-term`'s bounded-bytes test,
adopted from the 2026-09-08 adversarial review finding R1-27, where an `OSC 52`
store was decoded in full and then discarded. §7.1.5e and the `input.rs` header
carry the paste rules.
**Overrides.** none found.

**A multi-line paste into a shell that would run it line by line asks first**
(owner's rulings 2026-09-22 and 2026-09-23; `DESIGN.md` trailing entry
2026-09-23 *A multi-line paste into a shell that would run it line by line waits
on a card in the middle of the window*). One rule, `paste_road`, asked once per
paste by `stage_paste` from `Runtime::deliver_paste`, where every paste gesture
converges — the clipboard's road and the road of paths in hand (`docs/ARCHITECTURE.md`
§7.2.3): the card is raised when the `multiline_paste_ask` setting is on, the
payload was the clipboard's own text, the pane has not set `?2004`, and
`input::pasted_line_count` is more than one (a single trailing separator does not
count). **PowerShell asks nothing** (ruling 2026-09-22; `DESIGN.md` trailing
entry 2026-09-23 *A multi-line paste into PowerShell lands whole on the input
line and runs on one Enter*, 0.4.4 ticket 03): a pane whose paste grammar is
PowerShell at a prompt the shell opened in order, on Windows, is never shown the
card, whatever the setting; the block lands on PSReadLine's input line and runs
on one Enter. One write: the byte `0x16` (`bt_pty::PSREADLINE_PASTE_INPUT`, and
PSReadLine pastes the clipboard itself) when `input::psreadline_pastes_it_unchanged`,
otherwise Folio's cleaned bytes with each break a Shift+Enter record
(`input::input_line_bytes`). Only the clipboard's own text takes it; a paste the
clipboard is rewritten under within ~20 ms is an accepted limit. A PowerShell
pane missing any fact (no marks, a program running, macOS) gets the card. The card, centred on the
window, says `N lines → <shell>` and offers *Run line by line* (today's bytes)
and *Join into one line* (`input::join_lines`: one space per run of breaks, no
`\r`, no invented separator; for a block wrapped with the shell's continuation
mark, `input::join_continued_lines` also drops the marks). **It is a standard
two-button dialog (ruling 2026-09-23, superseding 2026-09-22's "`Tab` = Join";
`DESIGN.md` trailing entry 2026-09-23 *The paste card is a standard two-button
dialog*)**: the focus opens on the default — *Join* when every line but the last
ends with the shell's continuation mark, else *Run line by line* — `Tab` and
`Shift+Tab` move it between the two words, `Enter` activates the focused word,
`Esc` or `×` = nothing sent, clipboard untouched. **It is modal (2026-09-23)**:
it answers only those keys, every other key reaches nothing, and a drop under it
is refused. The pending paste is
`ShellSession::pending_paste` and dies with its shell; the answer is re-checked
with `live_paste_target` before a byte is sent. Nothing is remembered but the
setting.

### 10. Drag and drop — `not yet folded`
Entries: §2.12 *a tab and a pane dragged out of this window: an application-level
drag broker*; §7.1.1; §7.14d *a replay is neither a join nor a leave*.

### 11. Clipboard pictures — `not yet folded`
Entries: §7.61 *`T-CLIPBOARD-IMAGE-PASTES-PATH`: a picture on the clipboard is
not an argument, so Folio writes it one*; the 2026-09-20 entry *a clipboard
picture shows its shape before it is decoded*; the 2026-09-26 entry *a clipboard
bitmap is read by Windows, not by Folio*; the `clipboard_picture` module doc.

### 12. The layout solver — `not yet folded`
Entries: the standalone specification under `docs/plans/` (rules L1–L13,
decisions D1–D5). `bt-layout` is a pure function with no state and no
dependencies; it is the one subsystem whose rule already has a single address.

### 13. Panes, tabs, windows — `not yet folded`
Entries: §2.4 *the runtime's two layers: application and window*; §2.5 *one
process, many windows: routing and lifecycle*; the pinned layer-shape tests.
Owner: `FolioApp` / `WindowRuntime` / `TabState` / `Seats`.

### 14. The persistence schema — `not yet folded`
Entries: the M2 persistence schema document, which is the authority; §2.7 *one
file, many windows*. Owner: `SessionV1` and the settings migration list.
The one rule worth stating before the fold: migrations are forward-only and
structural, and unknown keys are kept, not dropped.

### 15. Session restore — `not yet folded`
Entries: §2.7; §7.1.4; §7.54 *a window nobody can see is the one that needs a key
that lives in no window* (the quick terminal's interaction with restore).

Entry added 2026-09-24 (0.4.5 ticket 57; owner's ruling 2026-09-25 "the restore
card is a full-window gate, not keyboard-only"): **the restore card holds keys,
pastes and pointer while it is up** — `Enter` and its two buttons answer it, and
every other key, paste, press and wheel notch reaches nothing beneath it. §7.1.4's
「非模态」 now holds for the picture only (no scrim, nothing dimmed). Row 27 has
the key rung; row 28's press and wheel stations read `a_modal_covers_the_window`,
which the card is on. **Enter restores, Esc declines for now** (coordinator's
decision 2026-09-25): Esc closes the card without an answer, so its tabs fold
back into `lastSession` and the next launch asks again; *No thanks* puts them in
Recent.

### 16. The quick terminal — `not yet folded`
Entries: §7.54 and its lettered continuations §7.54a–§7.54e, of which §7.54e
*behaviour model reorganised* is the latest and rules.

### 17. The files column — `not yet folded`
Entries: §7.5 *"go in" and "pin" in the files column*; §7.15 *a row in the tree
has a two-faced menu*; §7.24 *the files column watches those folders itself*;
the `files.rs` module doc; the trailing entry of 2026-09-23 *the glance card's
foot names the folder that holds the file* — rulings of 2026-09-20 (the glance
card's foot locates its file in this column: the folder kept when it is inside
the root, re-rooted when it is not, the file's row selected) and 2026-09-23 (the
column does not switch back afterwards; it is navigation, not a peek). **Note
the door gap**: this subsystem's directory enumeration has no read-ledger lane
(see row 52).

### 18. The preview dispatcher — `folded`
**Rule.** Exactly one ladder decides what a preview surface shows:
`preview::preview_ftype` classifies the file by extension and, where the name
cannot answer, by content sniff; `preview::preview_view` returns the single
`PreviewView`; and `PreviewView::chrome()` maps that to one of four
`PreviewChrome` machines. **Every surface — pane, pop-out float, hover peek card,
focus thumbnail — reads that one answer** instead of descending a ladder of its
own. A new preview kind joins by adding a variant and one rung at the ruled
position (the rung order is itself a ruling: a diff name is tested before the
text surface so a patch never gets a text area) and by declaring which chrome
paints it. **A document's links are answered by the terminal's table**
(2026-09-23): `preview::link_action` says what a target names and
`reference_activation` — the table row 6 reads — says what a press spends; plain
click stays in the window, `Ctrl`/`⌘`+click hands it over. A `file:` link this
machine names no path from (a share's `file://server/…` off Windows) is the terminal's
own row for that URI, never the anchor's nothing (M-SWEEP-048).
**From.** §7.1.3 *the file tree, the preview minimum contract, and the tab-level
shared buffer pool*; §7.10 *a local file can also be a web page*; §7.32 *when a
name cannot answer, ask the file itself: text is decided by content, and a page's
source face is an editor*; trailing entry 2026-09-23 *Ctrl+click hands a share on
another machine and a link of any scheme to the system; a plain click and a hover
are unchanged, and a document's links answer the same row*.
**Overrides.** §7.32 overrode extension-only classification and made the source
face editable; §7.10 moved `html`/`htm` from the text extensions to the page
extensions by the owner's 2026-08-23 ruling; the video view was split out of the
image view by the owner's 2026-08-27 ruling.

### 19. Live editing in the preview — `folded`
**Rule.** The document is the buffer, not the pane. `preview::PreviewBuffer`,
owned by the tab's preview pool, holds the content, the revision, the
incarnation, the encoding and line-ending facts, the undo log, and the disk
baseline; the dirty dot is simply the undo log's position at the last save. The
caret (`preview_edit::EditCaret`, seated by `preview_live::CaretSeat`) belongs to
the **view**. A save is a request on the storage worker
(`PreviewBuffer::request_save`, S-6a), conditional on the file's exact bytes as
the buffer last read or wrote them; when the file holds others it **writes
nothing** — or, when they crossed the save itself, puts them back — and answers
a conflict: the edits survive and the foot says so. A rename moves the buffer's identity onto the
new path; the new suffix changes the view but cannot take back the content sniff.
On a rendered page **every block the selection touches is drawn as source, as one
unbroken run with the caret's own block** (`preview_live::source_span`), each in
the face its kind wears; with nothing selected that is the caret's one block. The
selection is the caret's, or else the rendered selection mapped back to the file.
**A table swept by a selection stays rendered; only the caret entering a table
flips it to source**, until the 0.5 in-cell table editor replaces the flip. Faces
change only when a gesture ends: **the span a gesture starts on is held until the
release** (`preview_press::held_span`), a press or a drag may move the caret
anywhere the held span draws as source (`preview_press::keeps_the_span`), and a
lost focus ends the drag. **The source blocks are banded from one range of file
bytes** (`preview_live::source_band`), stretched while a drag is in flight to the
last byte the hand reached. **Unsaved edits are asked about before anything
takes them away**: closing the tab's last preview pane, a tab or the window puts
the dirty gate (`restore::DirtyGate`), which answers raised, nothing to ask, or
busy — and **a busy gate never authorises the operation that found it busy**
(2026-09-25, ticket 58): only nothing to ask lets the verb go on; a request that
finds another question up is dropped, and that question keeps its own request.
**The last ordinary window's close is the summoned terminal's shut too when that
close ends the run** (2026-10-09, T-SUMMON-DIRTY-PREVIEW): with Keep running when
closed off, or for a last window whose shells all exited. Before the run ends, the
summoned terminal's gate is put the run's end (`GateRequest::ShutWithTheRun`) and,
when it asks, the summoned terminal is brought up holding the card; Save all or
Discard re-runs that window's close, and Cancel leaves it open. **On Windows and on
macOS, with the switch on (the default, 2026-11-14; macOS since 2026-11-20), the
last ordinary window's close puts the window away instead** (0.4.10 row 87):
nothing is asked, the summoned terminal stays as it was, and both go when the run
goes, which is only at a quit, the system's end, the outside quit message
(Windows), or the exit of the put-away window's last shell (Windows; on macOS that
window is filed into Recent and the application stays in the Dock, whose click
then opens a fresh window). A
put-away run the system restarts comes back on the glass: the layout keeps no
put-away bit. The summoned terminal never stands alone.
**From.** §7.1.3; §7.1.3q; §7.1.3s *undo lives on the buffer, and the dirty dot is
a position in it*; §7.1.3v *a buffer knows which disk state it is holding, and a
read is answered against the body it was issued for* (`T-EDIT-DISK`); §7.1.3w;
the 2026-09-21 entries *a block shows its source when the gesture ends, not
while a selection is drawn* and *a press inside the source block is answered
where it stands, and the seat holds until the gesture ends*; the 2026-09-23 entry
*a selection crossing the source block bands it too, a table only a selection
sweeps stays rendered, and a caret crossing into another block is measured*; the
2026-09-23 entry *every block a selection touches is drawn as source, a table it
only sweeps stays rendered, and the span is held until the gesture ends*; the
2026-09-25 entry *a busy dirty gate is never read as "nothing to ask"*; the 2026-10-09
entry *closing the last ordinary window asks the summoned terminal about its unsaved
preview edits first*.
**Overrides.** §7.1.3v overrides §7.1.3p: a read now carries the base it was
issued for, and a late answer about a body the buffer has moved past is refused
— it raises a disk-changed notice and keeps body, undo, caret and selection —
instead of landing. §7.1.3v also deleted a second copy of the atomic write.
The 2026-09-23 span entry overrides §7.1.3q's one source block and its "no block
is exempt", and the 2026-09-21 sentences "the page's face is a function of the
caret's seat alone" and "nothing is pinned in the painter".

### 20. The PDF glance — `not yet folded`
Entries: §7.10 item ⑥; the dependency essay in `crates/bt-app/Cargo.toml` that
admits the renderer under the dependency bar.

### 21. Math typesetting — `not yet folded`
Entries: §4.6 and its lettered continuations; §5 is a stub; the `bt-math` crate
doc, which carries the worker stack contract; trailing entry 2026-09-29 *A
formula inside a multiplexer's pane is detected in that pane's own rectangle and
drawn inside it* (a live block's band, fold, limits and marks are its pane's), and
trailing entry 2026-10-01 *math identity, stability, repaint ownership and
completion dependencies belong to `(row, pane)`, while global row freshness does
not move* (T-PANE-IDENTITY).

### 22. Animation and pacing — `folded`
**Rule.** One frame clock per window, its interval taken from the display and
defaulting to one sixtieth of a second when the display will not say. **A
journey's liveness is arithmetic on its own clock** — start ≤ now < landing —
and never a flag. **A wait is not motion.** An advancer's three jobs are
separate and only the third is paced: *service* (ungated — picture service, drag
autoscroll), *sample and draw* (at compose), and *ask for a frame of its own*
(the only gated one). Every composed frame carries every running journey, and
**landings are never paced**.
- **A surface fades as one piece** (2026-09-24). A fading or travelling surface —
  a tip, the glance card, a menu, the palette, the settings scrim and dialog, a
  notice, the key hint, the Cards bubble, a float, the rail's fold, the dock
  preview, the drag ghost, a video's bar — is one group (`bt_render::OverlayGroup`,
  handed in as `marks::Band`): drawn whole at full strength and composited once, on
  encoded bytes, exactly as CSS `opacity` composites an element. Its fade and its
  travel are never folded into its layers' own opacity or rectangles. A group at
  opacity 1 with no offset is drawn exactly as before, byte for byte; under reduced
  motion no fade leaves a group below 1. A ground inside a group cross-fades against
  what stands under it; everything else in it composites over. Spans nest and
  multiply.
**From.** §7.1 items ⑬ and ⑬′ (one pacer per window; the hover leaves with the
pointer); the `pace.rs` and `animation.rs` module docs; §7.18 *motion tokens:
three steps, one travel distance, two curves, and a register that forbids a
fourth*; §7.19 *an overlay's entry and exit: a picture that fades, not a menu that
can still be clicked*; §7.20 *the ones that are not overlays*; trailing entry
2026-09-24 *A fading surface is drawn whole and composited once, on encoded bytes,
as CSS does*.
**Overrides.** ⑬′ supersedes the earlier half-second hover delay. The pacing
closure series replaced four patches with three general rules, which are the
three above.

### 23. Present and the frame pipeline — `folded` for what is ruled; the lane is a design, not a rule
**Rule in force.** **Only an acknowledged presentation advances the picture.**
The presented picture revision is set solely in the presented arm; a textless
present and every skip re-file the frame through `LatestFrameSlot::publish` and
request another turn. Hit testing and hover are re-asked from that revision only
— a submitted or deferred frame does not advance it.
**Not built, and stated so.** The per-window presentation lane was specified
twice — `docs/plans/design/render-handoff-2026-09-16.md` and
`docs/plans/design/present-never-blocks-input-2026-09-20.md` — and built neither
time; both notes say design only, nothing was run. **The swapchain present mode
has no owner**: `configure_window_surface` starts from the surface's default
configuration, which takes the backend's first-listed mode, so the two platforms
run different modes from one source line and nobody chose either.
**From.** §7.1 ⑬; §2.2 item 4 ② *a textless present is a frame still owed*; the
two design notes, whose own §8 rules over their earlier sections.
**Overrides.** The present note's §8 withdraws revision 1's suppression of an
empty present, its zero-timeout waitable poll, and its force-a-present-after-N
rule.

### 24. GPU device lifecycle — `not yet folded`
Entries: §2.2 *the renderer's two layers: device and window*; §7.1.3m ⑤; §7.36
*whether the engine is there must be answered by a real creation attempt within a
bounded time*.

### 25. Fonts and the glyph atlas — `not yet folded` (the font-list half is folded, 2026-09-24)
Entries: §13.22 *glyphs on the Metal road are measured*; §7.1.3l and §7.1.3m.
There is no font charter; the rules are per-decision.

**The font list and the stored face, folded 2026-09-24 (0.4.5 ticket 50); the
lane's half reworded 2026-10-12 (S-4), on the completion seam.**
Entries read: §7.1.6c-8 ruling four (2026-08-19), *the picker ends in
`Install fonts…`* and the list rescans when the dialog reopens; §13.18 *the real list in the font picker*;
§13.52 *the gear asked the machine for its fonts* (GitHub issue #3); DESIGN
2026-09-24 *The font list is walked only on its lane*.

- **The machine's font collection is walked only on the font lane**
  (`settings::FONT_LANE`, its one `BelowNormal` worker `font-families`, started
  by the lane's first request through `lane::Executor::start_worker` and run in
  `run_font_lane`), never on the window thread.
  `bt_platform::monospace_font_families` and `cjk_font_families` have no other
  product caller. A start the thread door refuses refuses the request that
  asked for it, at the door, said once per streak; the lane is not in fault,
  and the next request starts the worker again (S-4, 2026-10-12).
- **The list rescans when the dialog opens, not while it is up** (2026-08-19):
  `Runtime::toggle_settings_panel` calls `settings::begin_monospace_scan`. One
  walk is out at a time and at most one waits. A request made while a walk is
  out waits for the next walk; a request made while one waits is the same
  question and is `Joined` to it, ending with that walk's answer.
- **Every request is numbered, and ends once** (S-4, 2026-10-12). Each request
  (`FontLane::request_walk`) is minted an identity by the lane's
  `lane::Ledger`, which owes at most 16 at once — the walk out, the one waiting
  with its joins, and the answers the window thread has not taken — and refuses
  a request past that at the door. A request ends `Done` with its walk's lists,
  `Joined` to the request it repeated, `Failed` — a font collection the platform cannot
  read, or a panic in the walk — said once per streak in `diagnostics.log`, or
  `WorkerGone` when the worker ends, which faults the lane and refuses every
  later request. A family the platform cannot describe is left out, and that
  shorter list is still the walk's answer. `adopt_scanned_families`, called
  only by the `FontsScanned` arm between two frames, takes the answers in the
  order the requests were made and puts a list on screen only if it is at
  least as new as the one there; a failed walk leaves the list on screen as it
  was. An older answer is dropped and asks for no frame.
- **Only the window thread publishes the adopted list**; the lane holds the
  answers. Every reader of the list in a frame (`monospace_families`,
  `family_index`) reads what was last adopted and cannot walk or block. Before
  an answer lands the list is a seed: the family in force and
  `DEFAULT_MONOSPACE_FAMILY` beside it, never empty.
- **The face `settings.json` names is loaded from the first frame, found by its
  name.** `apply_stored_terminal_font` asks `settings::monospace_family_files`,
  which answers from the adopted list when there is one and otherwise from
  `bt_platform::monospace_family_named` — one family asked of the system
  collection, whose files are derived by the same function the walk uses — and
  requests a walk so the picker follows. The looked-up family is never
  published as the list. The primary face is not drawn in the default and
  swapped when the walk lands: that would change every pane's grid after the
  shells started.
- **Every walk sees what was installed since the last one** (2026-09-25, ticket
  65). Each round of the lane walks both lists, the monospace families and the
  CJK families, and both walks ask the system collection for updates
  (Windows: `GetSystemFontCollection(…, true)` through `collection_for_walk`;
  macOS: CoreText's available-fonts collection, which is live). So a font
  installed while Folio runs is in the lists the next time the dialog opens.
  The lookup by name at launch (`collection_for_lookup`) does not ask: it runs
  on the window thread, for a face that existed when it was chosen.
- **The CJK face works the other way, on purpose**: `cjk_family_files` never
  looks anything up; a stored CJK family is applied again by the `FontsScanned`
  arm once the lane's list is adopted (the CJK face changes no cell metrics).

Left unfolded: the glyph atlas, the Metal-road measurement (§13.22) and the
renderer's font database (§7.1.3l, §7.1.3m). This ticket depends on none of
them.

**Weight in the terminal grid (0.4.5 ticket 38, 2026-09-24; not a fold).**
Entries: DESIGN 2026-09-24 *The primary family keeps its face for weight* and
*A bold cell whose family has no bold cut is drawn heavier from that family's
own regular glyph*, refining the 2026-09-20 ruling (`1ddd516c`).

- **In the terminal grid the family that draws a cluster never depends on the
  weight asked**, for the primary family and the Chinese families alike
  (`cjk_fonts::match_grid_attrs`, one derivation `family_face_matches`).
- **A bold request on a face with no bold cut is emboldened from that face's
  own outline** (`synthetic_bold`), decided at the shaping cache's miss;
  the ids of those rasters are retired only with the atlas that holds them.
- **Chrome labels and previews are not emboldened** and keep
  `match_cjk_attrs`.

The row stays `not yet folded`: §13.22, §7.1.3l and §7.1.3m are outside this
ticket.

### 26. IME — `not yet folded`
Entries: §7.1.5a″ and §7.1.5a‴; §13.16 *one composition*; §7.34 *a closed window
must leave the screen first, and a float holds the keyboard only when somebody
presses into it*.

Rule added 2026-09-25 (0.4.5 ticket 63; `DESIGN.md` entry of that date): **the
caret area is told to the input method by one road, at most once a turn and
only when it moved.** Every offer only wants (`WindowRuntime::ime_cursor`);
`Runtime::flush_ime_cursor_area` is the one caller of `Window::set_ime_cursor_area`,
at the turn's tail and once at `Ime::Enabled`, so the list opens at the caret.
Held by `ten_caret_moves_in_one_turn_tell_the_system_the_cursor_area_once` and
`enabling_the_ime_tells_the_area_before_the_first_preedit`. The row stays
`not yet folded`: §7.1.5a″, §7.1.5a‴, §13.16 and §7.34 are outside this ticket.

### 27. Keyboard routing — `not yet folded`
Entries: §7.1.5 and §7.1.5e; the `shortcuts.rs` module doc; the generated chord
table held by `scripts/check-shortcuts-table.ps1`. **The rung order of
`Runtime::keyboard_input` is today the specification** and it is written nowhere
— that is finding, not rule.

Ruling added 2026-09-22 (owner, keybinding-panel design note, ruling 4; 0.4.4
ticket 06): **a shipped string never spells a chord of the shortcut table by
hand.** A sentence that names a table chord composes it from the one effective
table at the draw (`Shortcuts::accelerator`, in the table's own dialect) — the
`Cards` row's is `i18n::focus_mode_row_in`. Held by
`i18n::tests::no_shipped_string_spells_a_chord_the_table_does_not_produce`, which
scans every `Text` × `Lang` × `HostPlatform`; its allowlist names keys that are
not table rows (the search field's `Shift+Enter`) and may not hold a table chord.
`docs/features.md` names verbs, not keys, and points at `docs/shortcuts.md`. The
row stays `not yet folded` (the rung order is still unwritten).

Rulings added 2026-09-22 and 2026-09-23 (owner, keybinding-panel design note,
rulings 1 and 2; 0.4.4 ticket 04): **a bare `Ctrl`+letter is recordable, at the
recorder and in `keybindings.json`; the row says `shell` instead of being
refused.** The note is on every row whose chord is a bare `Ctrl` and one ASCII
letter, default or recorded, in any scope (2026-09-23;
`shortcuts::takes_a_shell_control_key`, read by `Shortcuts::editor_rows`). The
AltGr zone and "a desktop-wide key needs a modifier" stay refusals. **The default
table does not change**: no two-key-first re-derivation, and a reader who wants
`Ctrl+N` records it once. This supersedes, for recordings, discipline ① of the
2026-08-17 audit. Held by `shortcuts::tests::a_bare_ctrl_letter_is_free_and_the_row_says_shell`,
`the_file_door_keeps_a_recorded_ctrl_letter` and
`every_row_on_a_shell_control_key_says_shell_default_or_custom`. **The terminal's copy and paste answer before the table** (owner, 2026-09-23):
in `Runtime::keyboard_input` the copy rung (`input::should_copy_selection`, a
selection present) and the paste rung (`input::is_paste_shortcut`) are asked
before `Shortcuts::lookup`, so a row recorded on `Ctrl+V` never fires on a
terminal and one on `Ctrl+C` fires only with nothing selected (macOS: `Cmd`;
`Ctrl+Shift+V`/`C` the same). This is kept, not fixed: the terminal's own copy
and paste are never displaced by a recording. Still `not yet
folded`: folding this row (the full rung order of `Runtime::keyboard_input`) is
design-note T5, not this ticket.

Entry added 2026-09-23 (0.4.4 ticket 02; owner's ruling 2026-09-23: "the card
is modal and answers only Enter, the Join key and Esc"): **the multi-line paste
card is a modal rung.** In `Runtime::keyboard_input` it stands directly under the
first-run card (under the PSReadLine invitation until that card retired on
2026-10-17) and above the settings dialog, and it returns for every
key; `paste_card_key` is the whole of what it answers. In `KeyboardOwner` it is
part of `menu_or_dialog`, so `is_modal` is true while it is up and a composition
resolves to `ImeOwner::Modal`.

Entry added 2026-09-24 (owner ruling on Q1, 2026-09-23; 0.4.5 ticket 37): **a
pane's text size answers `Ctrl+=` / `Ctrl+-` / `Ctrl+0` on Windows and `Cmd+=` /
`Cmd+-` / `Cmd+0` on a Mac, in `Scope::Terminal`** — held while
`keyboard_owner_is_a_shell`, on either screen, and not while a tree, a field, a
menu, a modal, a preview or a page holds the keyboard (a page keeps the three for
its own zoom). The rows reach `Runtime::step_pane_text_scale` through the shortcut
rung; **no keyboard rung is added**. On Windows bare `Ctrl` on these three keys is
a documented terminal-scoped exception to "Control is left to the terminal": the
encoder spells none of `-`, `=`, `0` as a control byte, but a layout that produces
`U+001F` for `Ctrl+-` loses that byte to the row, because `Chord::matches` accepts
the unmodified key. What real layouts report for the three was not measured for
this entry, and `takes_a_shell_control_key` is unchanged until it is. A repeat does
not step. Entry: DESIGN 2026-09-24 *Each terminal pane has its own text size*. The
row stays `not yet folded`: the full rung order of `Runtime::keyboard_input` is
design-note T5, and this entry adds no rung to it.

Entry added 2026-09-24 (0.4.5 ticket 57; the owner's 2026-09-23 ruling that the
multi-line paste card is modal, applied to the restore card as the same kind of
surface, and widened by the owner's ruling of 2026-09-25 to a full-window gate):
**the restore card is a modal rung, and keys, pastes and pointer reach nothing
beneath it.** In `Runtime::keyboard_input` it stands directly under the
palette's rung — under every surface drawn over it — and above every Esc rung,
the IME rung, the clipboard rung, the shortcut table and the encoder, and it
returns for every key;
**Enter restores, Esc declines for now**: `Enter` answers it with
`restore::FOCUSED_ANSWER`, and Esc (`RestorePrompt::consumes_escape`, `true` since
the coordinator's decision of 2026-09-25) closes it unanswered — no answer is
recorded, and the tabs it asked about fold back into `lastSession`. It is part of `KeyboardOwner::menu_or_dialog` and of
`a_surface_above_the_clipboard_rung_holds_the_keyboard`, and the terminal's
clipboard door (`paste_from_clipboard_into`) asks that list before it reads the
clipboard, so the terminal menu's *Paste* writes nothing under it either. One
reading of "up": `RestorePrompt::is_asking`. The pointer half (a press
swallowed unless it is on one of the card's buttons, a wheel notch swallowed
under any card `a_modal_covers_the_window` names) is `Runtime::mouse_input`'s and
`Runtime::mouse_wheel`'s, row 28. Entry: DESIGN 2026-09-24 *The restore card owns
the keyboard and the pointer while it is up: keys, pastes and presses reach
nothing beneath it*. The row stays `not yet folded` (T5).

Ruling added 2026-09-29 (owner, keyboard-protocol design note §7.1, Q1 = A;
0.4.7 T-KEYBOARD-RECORDS), which narrows the 2026-09-28 ruling "win32-input-mode
not planned": **on Windows, the chords VT cannot express go to the child as
win32-input-mode key records** — Enter, Tab, Backspace and Space with Shift, Alt
or Ctrl, Shift+Escape, and Ctrl with a text key the legacy encoder sends nothing for (no C0 code, or
Ctrl+Alt, which winit hands over with no character) — while ConPTY has
the mode on and no program asked for kitty or modifyOtherKeys (a program that
asked gets its protocol). Folio does not adopt the mode for any other key. The
PowerShell change this makes (Shift+Enter adds a line, Ctrl+Enter inserts one
above, Alt+Enter does nothing) is intended and disclosed. The set is the
`records` column of `key_encoding.tsv`. **A byte reader behind ConPTY sees what it
sees under Windows Terminal** (coordinator, 2026-09-29, within Q1 = A): the bytes
ConPTY's own encoder makes of a record (Ctrl+1 → `1`, Ctrl+Backspace → BS) are
intended, and are pinned for the ConPTY Folio ships. **Records are written only to that
ConPTY**: a pane that the process put on Windows' inbox ConPTY (the packaged pair missing or
not loading) gets none, so there a program that never asked receives exactly what it did
before, and the pane says why in `diagnostics.log`. A dead key is never a record. Entries: DESIGN 2026-09-29 *On
Windows, the chords VT cannot express reach console programs as win32-input-mode key
records…*, *On Windows, Ctrl+Alt on a text key is a key record too…* and *Key records are
written only to the ConPTY Folio ships, and never for a dead key*.

Added 2026-10-14 (issue #42): bytes ConPTY holds once it has read a record — a lone
ESC, or ESC with ESC/O/P/X/^/_/[/]/DEL — are written as the press's record on every
road but kitty's; byte readers read the same bytes; Escape with Ctrl or Alt keeps its
ESC. This widens the sentence above, "Folio does not adopt the mode for any other
key". Entry: DESIGN 2026-10-14.

### 28. Mouse routing — `not yet folded` (the wheel half is folded, 2026-09-24)
Entries: §7.1.5f, §7.1.5g, §7.1.5i; §7.21 and §7.22 *gesture disclosure*; §7.60
*`T-WHEEL-TRACE`: the wheel has no road in a recording, so an aiming question
cannot be settled by reading*. Same finding as row 27 for the rung order of
`Runtime::mouse_input`.

**The wheel, folded 2026-09-24 (0.4.5 ticket 37).** A notch reaches
`Runtime::mouse_wheel` as one burst (`queue_wheel` merges reports of one currency,
after `upright_wheel`; `flush_wheel` spends it), and the first station that takes
it keeps it. The stations, in order: the hover card under the pointer scrolls its
body (otherwise a hover card is put away); the first-run card; the Settings sheet;
any other card `a_modal_covers_the_window` names — the quit card, the dirty gate,
the PowerShell invitation, the paste card, the restore card — swallowed
(2026-09-24, 0.4.5 ticket 57; before it, a notch under those scrolled the pane
beneath); a toast (swallowed); the palette (its list, or nothing over its field); a hosted
page (`scroll_web_page` — the page's own scroll and its own `Ctrl`/`⌘`+wheel
zoom); a files float (its tree or its Git page); the card column or the vertical
rail (`scroll_rail`, where `Alt` aims a card's window, §7.1.6b′) or the horizontal
tab strip; a files column's tree or Git panel; a Git graph; a picture (the bare
wheel zooms it); a preview's document body. Then the terminal is chosen — the pane
under the pointer, the lone terminal when the pointer is off every pane, the
focused leaf when there is no pointer; a pane that is not a terminal, or no pane,
swallows the notch — and a hover card anchored to its text is dismissed. Then,
**the text-size rung**: the exact `Ctrl` (`⌘` on a Mac, nothing else held) with a
vertical component steps that pane's text size (`wheel_steps_text_size`,
`TextSizeAim`, `Runtime::step_pane_text_scale`), **ahead of the mouse report on
both screens** — the `Ctrl` bit of an SGR wheel report is no longer delivered.
Then a hovered, scrollable formula pans by whole pixels. Last, `wheel_route`: the
program's mouse reports, alternate-scroll arrows, the pane's own scrollback (rows,
or columns on a pane with a horizontal axis), or nothing for a mute full-screen
program; `Shift` is §7.1.5f's "this notch is the window's" throughout. Every exit
writes a `wheel_route` line (`every_exit_of_the_wheels_road_writes_a_line`; the
words are `mouse_trace::WHEEL_ROUTES`). The press half — the rung order of
`Runtime::mouse_input` — is not folded, which is why the row as a whole stays
`not yet folded`.

Ruling added 2026-09-23 (owner, next86 touch test, 2026-09-22; 0.4.4 ticket 11),
refining the 2026-09-21 entry *Owner ruling: touch is handed to the system, which
turns it into the mouse*: **the system recognises every gesture; Folio answers one
of them, the pan, as the wheel.** The touch door asks for single-finger pan with
the system's gutter and inertia (`SetGestureConfig` at window creation) and
answers `WM_GESTURE` / `GID_PAN` by parking its travel — the difference between
successive `ptsLocation`s, `bt_platform::PanTrack` — for
`Runtime::spend_parked_pans`, which moves the pointer to where the pan went down
(`pointer_moved`) and enters `Runtime::queue_wheel` with a `PixelDelta`. No
recogniser, threshold, timer or inertia of Folio's own; no second scroll road.
Every other gesture id, `WM_GESTURENOTIFY` and `WM_TABLET_QUERYSYSTEMGESTURESTATUS`
still reach `DefWindowProc`. A one-finger slide no longer selects text. Held by
`bt_platform::touch_pan::tests::a_pans_travel_is_the_difference_between_successive_points`,
`a_pan_gesture_is_answered_and_every_other_gesture_goes_to_the_system`,
`the_gesture_configuration_enables_single_finger_pan` and
`bt_app::tests::a_pan_enters_the_wheel_road_as_pixels`. Entry: DESIGN
2026-09-23 *A finger sliding over a pane scrolls it*. The row stays `not yet
folded` (the rung order of `Runtime::mouse_input` is still unwritten).

Entry added 2026-09-23 (owner ruling 2026-09-23; 0.4.4 ticket 35): §7.1.6e
*全屋 `⌄` 语法* (2026-08-16) with its amendments of 2026-08-21, 2026-09-10 and
2026-09-23 — **every `⌄` menu (pane head, tab strip, the rail's `Open ⌄`) opens
as a peek on a 250 ms rest and closes 150 ms after the hand leaves the button and
the menu; a click, left or right, pins it, from a peek or from closed (a right
click on a pane head raises the pane menu pinned); a pinned menu closes only on
Esc, a click elsewhere or a second click on its button (for the pane menu, a
second right click on the same head too).** One
`pinned` bit on `profiles::ChevronGate` (written by `pin`, read by `observe`,
cleared by `menu_gone`; `clear` stops only the clocks); no record of how the menu
opened and no new timer. Entries: DESIGN 2026-09-23 *Every `⌄` menu opens as a
peek* and *A right click is a click*. The row stays `not yet folded` for the reason above.

### 29. Attention — `folded`
**Rule.** An **episode** is one unanswered request from one pane.
`bt_workbench::attention::AttentionLedger` keeps a per-leaf account — strictly
increasing generations per credential, a watermark per answer, one live episode —
and **only the ledger may mint one**, so a generation above the watermark means
unanswered and at or below means dealt with. Three ingress lanes feed it and all
of them name the pane **by capability, never by coordinates**: the weak tier is a
fact about bytes (`OSC 1337;RequestAttention=yes` through
`AdapterEvent::AttentionRequest`, withdrawn by `=no`); the strong tier is the
pane-local endpoint (`folio attention wait`, parked in `attention_wire::INBOX`,
woken by `AppEvent::AttentionSpoke`, drained by `deliver_attention`); the third
is the `folio attention <family>:<event>` verb, which reads two environment
variables, looks up one map row and writes one line. Announced-tier signals — a
bare bell, a one-shot request, the other notification escape sequences, a turn
end — mint nothing and take no place. The routing field is `FOLIO_ATTENTION`
(128 unguessable bits, minted at pane birth, dead with the leaf); `FOLIO_PANE` is
diagnostic and routes nothing, so a hook cannot name a neighbouring pane.
**Seeing is not answering**: the look retires only the bell and failure latches
on a tab that is both active and in a focused window and takes no place away; the
ticket is retired only by `answer_attention` / `answer_attention_in`, **named for
the seat and not the tab**, so typing in a sibling pane does not answer it.
**Reach** is ordered `Nothing < Marks < Flash < Toast`: `notify::desktop_reach`
computes it from whether the tab is active and where the window stands, and
`notify::interruption` turns it into nothing, a taskbar flash, or a desktop
message. A desktop interruption is allowed **at most once per episode** and only
when the reach is the top tier and the notification setting is on.
**From.** `docs/plans/attention/plan.md` — the specification (the capability, the
reach table, the credential tiers, the ledger, the wait bounds, the trace
vocabulary and turn end); §7.1.5b *the session-state taxonomy: one dot, one
assertion*; §7.51 *a turn-end notification must carry the sentence the agent
ended on*; §13.37 *M4-7: the attention endpoint runs over a Unix socket — the
boundary becomes the user, written rather than implied*.
**Overrides.** §7.1.5b's original signal source is struck through in place (the
crate it named never existed; the real sources are the escape-sequence lane and
the pipe, wired 2026-08-25). The plan reopened and replaced the 2026-08-21 "a
bell enters the queue" and the earlier "only Enter dequeues" rulings. The reach
table gained its second tier by the owner's ruling of 2026-09-01. §13.37 replaced
the login-session named pipe with a per-user socket on macOS.

### 30. Notifications and the asking/telling surfaces — `folded`, and the family rule is `nowhere written`
**Rule.** The one written rule in this family is the attention lane's reach rule
(row 29): at most one of the in-window marks, a taskbar flash — once per raise
(`Runtime::raise_attention`, which the drain, the animation tick, the endpoint's
wake and a contradicted flash's replacement each call) however many panes spoke in
it (corrected 2026-10-17, T-CHAINS-72: it read "once per turn"), and **absent entirely on a desktop whose taskbar
auto-hides** — or a desktop message, with the notification setting gating only
the desktop arm. **Nothing maps a message kind to a surface kind.** Fifteen
surface types exist before menus and inline fields, eighteen to twenty-one with
them, and their mutual priority exists only as the rung order of the ladders
inside `Runtime::keyboard_input` and `Runtime::mouse_input`.
**From.** `notify.rs` (`desktop_reach`, `interruption`, `Interruption`) and
`Runtime::raise_attention`; §7.1.5o items ③ and ③′ *which two settings rows can
stop an announcement* (owner's ruling 2026-08-26); §7.6 *terminal notifications*.
**Overrides.** The owner's 2026-08-28 ruling removed the flash tier on
auto-hiding taskbars — a request there goes to the desktop instead. The old
three-tier table's second row was retired in favour of the marks tier on
2026-09-01. Since 0.4.5 ticket 62 (`DESIGN.md`, 2026-09-25) whether the taskbar
auto-hides is the taskbar lane's latest answer, not a question put to the shell
at each delivery ("asked at every delivery, never cached" of 2026-08-28 and
2026-09-01 is superseded): before the first answer it reads "on screen", and a
flash raised on a reading a newer answer contradicts is stopped and decided
again, so the flash tier stays absent on such a desktop once the answer is in.
**Open.** The kind × urgency × modality → surface table is **to be ruled before
0.5, by the project owner**. See `docs/ARCHITECTURE.md` §8.
**Ruled and not yet built.** Owner, 2026-09-21 (recorded in the multi-line paste
design note's "Owner rulings" 1 and 6): **pane strips become notifications.**
The pane notice strip (`notice.rs`, `NoticeShape::Band`) is to stop being a
surface for news; no ticket has moved a strip yet, so the strips in the tree
today are still strips.
**A datum for the table** (2026-09-22/23, 0.4.4 ticket 02): the multi-line paste
question is a *synchronous gate the reader's own gesture opened* — not a
notification — and its ruled surface is a small **modal card centred on the
window**, in the first-run card's and the dialogs' family, not anchored to the
pane it is about (the pane association is the focus border and the card's own
`→ <shell>`). And a second datum (2026-09-23, ticket 03): where the program can
take the block without running it — PowerShell at an open prompt — the same
gesture raises **no surface at all**; a question is put only where no road
lands the block unexecuted.

### 31. Settings and migrations — `not yet folded`
The settings chain (`docs/ARCHITECTURE.md` §7.2.6: a press, its store, its receipt,
the watch and the merge) is ruled in row 33; this row is the schema and its
migrations.
Entries: the M2 schema document §2; the `migrate.rs` module doc; §7.19 *the words
on the settings page are written for the reader: a copy standard, a forbidden-word
table, and a punctuation gate* (the second §7.19); 2026-09-23 *settings travel as
one exported file* — the bundle's own shape version is `folio_export` 1
(`bt_persist::FOLIO_EXPORT_VERSION`), separate from each part's `schema_version`,
and a part is read by `migrate::parse_document`, the chain its own file is read by.
Trailing entry: 2026-09-25 (ticket 60) — `settings.json` v39 carries `web_pages_used`,
a receipt; the structural step writes `Never` and stays pure, and the window process
completes the upgrade at startup from the session it has already loaded (a typed page
record writes `Used` through the receipt's one writer; nothing writes `Never`).
Trailing entry: 2026-10-04 (T-INTEGRATION-INJECT-1) — `shell_integration` is an
additive default-on key in the current schema, with no migration rung; retired
PowerShell offer and pending-intent keys remain accepted as unknown input and are
not serialized.

### 32. Profiles — `not yet folded`
Entries: §7.1.6c-6 *profiles as data*; §7.1.6c-6d *`profiles.json` is followed
live*, which reverses §7.1.6c-6's explicit statement that the file is not watched;
§7.27 *the best shell out of the box, and the invitation bar asks once per run*;
the 2026-09-26 entry *on macOS the shipped `zsh`, `bash` and `sh` rows start a login
shell* (issue #12), which supersedes the Mac port's Q8 for macOS: a login shell is a
row's `login` switch, and the `Program` field takes a program and never a command line.
**Where a new pane starts** (2026-10-05, GitHub issue #16): a folder named for this
launch — `Open in Folio`, `folio <folder>`, `--cwd`, `folio-here.cmd`, a second launch
handed over, a folder given to the Dock icon or a Service, `New terminal in folder…`,
a folder row's `New terminal here` — always wins; otherwise the profile's
`Starting directory` (Home, or a fixed folder); otherwise, for "the current pane's
folder", the folder carried from the pane it was opened beside, a restart, a duplicate
or a saved session; otherwise the profile's home. A named Windows folder is crossed
into a WSL profile's namespace as before. `profiles::place_for` is the one owner of
this order; a seed only says whether its folder is named (`SeedPlace::Named`) or
carried (`SeedPlace::Carried`). **A pane born in a named folder hands its folder on as
named** (coordinator's ruling 2026-10-05, with the owner's 2026-10-04 "Restart shell goes
back to the folder the pane was first opened in"): its Restart shell, Duplicate tab,
Duplicate pane and splits start where it stands (its last reported folder, else that named
folder) whatever the profile's starting place; its `+` and picker rows do not. That fact
lives on the pane for the life of the process only — the session document has no field for
it, so a restored pane's folder is carried and its next shells follow its profile.
**Where a pane is standing, as a folder to open** (2026-10-08, GitHub issue #28): the files
card from a pane's folder button, a files column opened from the pane (`Ctrl+Shift+B`), the
files column's root menu, the palette's place hint and the two folder choosers read the pane's
last `OSC 7` report, else the folder it was opened in (what the order above chose), and the
account's home only for a pane that has neither. A launcher's home mark (`~`) is not a folder
on this side and is skipped. One reader: `DualPlaneSession::standing_folder`. An unreadable
report forgets the reported folder (`docs/shell-integration.md`, OSC 7), which returns the pane to the folder it
was opened in, never to the home folder.
**The program list follows the machine** (T-PROGRAMS-REFRESH, 2026-10-08): which program each
profile row starts here is asked again — on its own worker, never on the window thread — when a menu
that lists programs opens (the new-tab menu, a pane's and a terminal's menu), when the Profiles, Agents
or a Git page opens, when Windows says a setting moved (`WM_SETTINGCHANGE`), on a table edit and when a
pane's birth needs an unanswered row; never on a timer. A row is known or unknown, and **nothing is
decided from unknown**: no fallback, banner, saved-pane rewrite, default, hidden agent or "git not
found"; a pane whose program depends on an unanswered row waits for the answer, keeping what is typed
into it, and the window opens without waiting. One owner, `bt-app::programs_lane`. **A menu that
lists programs always updates when a new answer arrives** (owner ruling 2026-10-04) — pointer inside
or outside, keyboard highlight or not: a highlight the keyboard put on a row follows its item by
identity and is cleared when the item is gone; a highlight the pointer lit is the row under the
pointer (coordinator's decision with the ruling); an activation acts on the item the pressed row
showed. One helper, `profiles::relit`.

### 33. The three configuration entrances — `folded`
**Rule.** Three entrances, each with a declared audience, and **a configuration
fact declares which one it uses**. There is no precedence ladder between them,
because they are different kinds of input.
*Settings file* — audience: the person using Folio; carries durable scalar
preferences; persists under the data directory; versioned through
`persist::SettingsStore` / `SettingsV1` and a forward-only migration list;
applied in process at its own door, and **re-read from disk when the storage watch
hears it** (`docs/plans/design/settings-reread-2026-10-11.md`; owner ruling Q3,
2026-10-11). **A press is in force in memory at the press and is handed to the
storage worker at once, with no debounce, and the file follows by receipt**
(T-STORAGE-WORKER-REQUEST; until 2026-10-17 written only in `SettingsStore`'s doc
comment): the write is made only if the file still holds the bytes Folio last read
or wrote there, one write is in flight per document with the newest change waiting
behind it, and only the worker's answer moves the store's revision. A settings
write is a person's click, so there is nothing to coalesce, and a quiet window
would only be a window in which the choice can be lost.
*CLI* — audience: the outside world (a shell, Explorer, another Folio); carries
per-launch placement and the twelve argv doors; never persists; `cli::parse` is pure
and total over the raw arguments, producing a request or a fault, and `resolve`
asks this machine once, at launch.
*Environment* — audience: whoever can already run programs as this user; carries
diagnostics only and grants no privilege; read at process start with no reload;
**set-but-empty is off**, and a name containing `TRACE` keeps the console.
This configuration entrance is not a pane's inherited process block. On Windows
each pane birth reads the current account block and then applies only launcher
overrides a caller identified explicitly, followed by Folio's declarations and
the profile's. A difference from Folio's inherited environment is never itself
an override: the parent may be a terminal, Explorer, a resident hotkey process,
or the old build handing off an update (owner ruling 2026-10-05, choice A). **The
one road that identifies overrides is the explicit entry** (F-SWEEP-2-048):
`folio --with-environment` carries the starting process's whole environment as the
overrides of the one tab that launch opens — on a first launch, and across the
launch wire (key `env`, inside the endpoint's 256 KiB frame) to a Folio already
running; an environment that does not fit the frame, or that the wire cannot write
as itself, refuses the launch with one line on its console and in
`diagnostics.log`, and is never cut. The overrides are an overlay: a carried
variable wins over the account's, an account variable the launcher lacks stays,
and Folio's pane variables and the profile's are laid over both — except Folio's
conditional declarations (`shell_integration::derive_environment_for_birth`:
`FORCE_HYPERLINK`, the locale, `ZDOTDIR`'s carry and kin), which Folio makes only where the
environment has no value of its own, so a carried value wins over them too: the person
asked to carry their environment. On Windows a carried variable longer than the 32,767
characters Windows holds for one variable refuses that shell's birth with the same kind of
line, in `diagnostics.log` and on the window's "Shell not started" card, never cut. Names
carried over the wire hold no control character. **They belong to
the tab** (coordinator's ruling 2026-10-09): every shell born in that tab — a split,
`Duplicate pane`, `Split with`, `Restart shell` — is born with them, and `Duplicate
tab` carries them to the new tab. They are held in memory only and never saved, so a
revived tab takes the account's environment; a pane torn into a tab of its own leaves
them behind. Folio's own process environment —
its `BT_*` configuration — is not changed by any of this. If the account read
fails, that birth alone uses ordinary process inheritance, with the carried
overrides over it, and the next birth asks again. On non-Windows hosts the
platform has no fresh-account block and pane birth retains ordinary inheritance,
with the carried overrides over it.
**One reload discipline**: `settings.json`, `keybindings.json`, `profiles.json` and
the pins are followed live by the named storage watch, each re-read compared with
the revision Folio last read or wrote, every write conditional on it, and a file
that changed merged against it, the file winning a conflict — `settings.json` by
field, `keybindings.json` by action and then by chord (the file's action keeping a
chord both sides claim), `profiles.json` by row and field and the pins by pin — with
an unparseable mid-run file leaving what is in force untouched.
**From.** The M2 persistence schema document (two files, unknown-field and
failure policy); §7.2 *the command-line front door* and the `cli.rs` module doc;
`docs/BT-ENVIRONMENT.md`, held complete in both directions by
`bt_app::diagnostics::bt_environment_doc_tests`; §7.1.6c-6 and §7.1.6c-6d.
**The export is not a fourth entrance** — it is the configuration files carried
by hand (owner rulings 2026-09-22: "Export / Import, no WebDAV … import validates through the
same doors as a hand edit and reports faults per row", and
2026-09-23: "ONE JSON file bundling settings + profiles + keybindings + schemes,
with a schema version — readable and diffable"). `Settings > About > Export…`
writes what is in force as one pretty-printed JSON document in a fixed key order
(`bt_persist::export`, `folio_export` 1; each part keeps its own
`schema_version`). `Import…` enters each part by that document's own door:
*schemes* through `parse_scheme`, each bad one named by its file and the rest
written into the `schemes` folder, which is then re-read in process
(`reread_schemes`); *profiles* through the store's compare and
`take_profile_table`, the half of `reread_profiles` a changed file takes;
*keybindings* through this build's defaults and `Shortcuts::apply_overrides`,
each refused line named; *settings* through `parse_document` — an older part
migrated, a future part refused whole — and then **each changed value through the
function a press on its row calls, never by writing `settings.json` and waiting**,
with the store's writes held so the batch lands as one write. A hand edit enters by
the same doors: the storage pass's merge puts each value the file gave through its
row's function, with the writes held the same way, and a merged `keybindings.json`
rebuilds the one table from this build's defaults and the merged departures through
`Shortcuts::apply_overrides`. A shortcut document has one reading rule — at launch, on
an import and in the merge each line is read in the dialect its file records and carried
to this one (`shortcuts::read_chord_in`), and what that refuses is refused by all three;
the last line about an action that reads is the one in force, and an earlier line about it,
readable or not, is neither dealt nor reported (`settings_bundle::read_lines`, the one
selection of all three, of the merge's sides and of a press, which removes an action's
shadowed lines with the line it takes away). A part the file does
not carry is left alone. Three keys are receipts about this machine and are not
imported (`first_run_card`, `cards_gesture_hint_offer`, `web_pages_used`);
`Focus mode` and `Shell integration` are
imported by pressing the row's own item, their only door; a row this platform
does not have is stored and named. No confirmation before an import — it is the
reader's deliberate gesture — and no network: syncing the file or the folder is a
folder-sync tool's job. `Settings folder` opens the data directory through the
reveal door on the OS hand-off lane.
**Overrides.** §7.1.6c-6d reverses §7.1.6c-6 on watching `profiles.json`.
**Open.** 0.5's outward interface is a fourth entrance and declares its row in
`docs/ARCHITECTURE.md` §9 before it accepts its first flag.

### 34. Bilingual text — `not yet folded`
Entries: §7.19 *the words on the settings page are written for the reader* (the
second §7.19); the copy guide under `docs/plans/ui-style/`; the `i18n.rs` module
doc. Strings are compiled in; the language revision invalidates the caches.

### 35. First run — `folded`
**Rule.** A window-modal card appears once per machine: only when
`settings.json` was missing at launch (`SettingsStore::was_missing`) **and** its
`first_run_card` is `NotShown`. `Shown` is written the moment the card goes up,
never when it is answered, and the v31 → v32 migration marks every existing file
`Shown`. The card asks together the questions whose answers leave a mark outside
what the reader opened: the update check, Explorer's right-click menu, and each
agent found on the path whose own configuration
does not yet call Folio. Each row declares the platform capability it needs
(`first_run::Capability`), and a row appears only where the platform has that
capability and the machine can honour the row (`rows_for(platform, machine)`:
the platform is a value, never a `cfg`). A Mac gets one row, the update check. A
card with no row is not shown (`Card::open`). The copilot row waits for the
version probe to settle. **Which rows arrive on:** the update check, on every
platform, and it is the first row; the Explorer row, where `install_channel`'s
fact is `Managed { uninstall_hook: true }` (`first_run::explorer_arrives_on`;
the card waits one turn for a fact that has not landed, then builds it as
unknown, which is off); every other row arrives off. Every answer leaves the card
as the press the Settings page sends (`settings_target`, through
`apply_settings_choice_announcing`); the card installs nothing itself. `Done`
spends every row that is on, and also the update check's answer when it is off.
`Not now`, `Esc` and closing the window spend nothing, a row that arrived on included.
Each row is one line;
the mechanism, and the address of the reader's own file, are in the row's
tooltip, which only the pointer raises. Focus opens on the first switch with the
ring hidden until a key the card acts on; `Enter` is `Done` and `Esc` is `Not
now`. `BT_FIRST_RUN_CARD` overrides the gate and nothing else. The card sits
under the gate and the quit card and above everything else.
**From.** §7.56 with ⓪ (v4), ⓪′ (v5), ⓪″ and ⑬ (M3-6); trailing entries
2026-09-21 *a removal that found nothing says nothing in the window* and *Folio's
own writers wait their turn for the marks record*; 2026-09-22 ruling 2 (the card
keeps its switches); 2026-09-26 *the first-run card's Explorer row arrives on
exactly where the install marker says the manager has an uninstall hook*.
**Overrides.** v4 and v5 replace v3's headings, second lines, row lines and
hover fill. The 2026-09-26 entry replaces "the update check is the only row that
arrives on". T-INTEGRATION-INJECT-1 removes the PowerShell row and its pending
intent; process-scoped integration asks no first-run question.

### 36. The update check — `folded`
**Rule.** **The check.** At most once every 24 hours across every window and
process on the machine — at launch, and again each day while Folio stays open,
turned by the first open window's application clock — Folio sends one
`GET` of `https://api.github.com/repos/lulu-loopp/folio-terminal/releases` with
the one header `User-Agent: Folio`, through the platform's own HTTP stack
(WinHTTP; `NSURLSession`, ephemeral). The newest tag is the greatest by
precedence, never the first listed. Every failure is silent and counts as that
day's attempt (`attempted_at_ms`) without moving the last answer's stamp
(`checked_at_ms`, which About's "Last checked" names); the check is due when
both are a day old (`update::owed`, over `update::due`, which reads a stamp in
the future as due). A held cross-process claim is looked at again after its
five-minute stale bound, to adopt the other process's answer without making a
second request. During an update's trial the schedule waits for the commit. The
check itself downloads, replaces and restarts nothing: its
answer is the gear's mark and About → Version's state line. `update-check.json`
(schema v2: the stamps, `latest_tag`, `seen_tag`, `skipped_tag`) has one owner,
`update::OfferState`, which holds one lock across every read-modify-write; a
claim file keeps a second process from asking the same day. The offer decision is
`update::should_offer`: a tag newer than the running build and above
`skipped_tag` by precedence (Skip only raises it). The **Automatic check** switch
directly below Version is the daily schedule and nothing else — **Off, Folio
never checks by itself**: no scheduled thread starts and nothing is written.
Version's **Check** still asks through the same worker door; a known offer and
the gear's mark stay; an answer already on the wire is recorded; a download
already started is not cancelled. The schedule is independent of the job: an
offer, download or failure card never suppresses a due check. A running update
transaction keeps its captured tag; a newer answer becomes the offer About asks
for after that transaction ends. The switch is not eligibility.
`--update-feed <file-URL>` makes one start read a local folder in the releases
list's shape instead of github.com, for the check and the download alike; it is
never persisted and moves nothing else — not the gate, not the checksum, not the
signer. **The job.** One `update_job::Job` per process, on `App`, waits typed
(`Pending`) for both the check to settle and the channel to be read, then
decides eligibility by a pure function in this order: a trial never offers; a
newer, unskipped tag; the channel (`Ours` only — `Managed` is sent to
its manager's command, `NotOurs` and `Unknown` to the releases page); the
updater flag; a release file named for this tag here. It says its answer once
per launch in `diagnostics.log`, with no path and no account. **The gate** is a
build fact per platform, `Job::offers_enabled_on`: **on for Windows** (U-31)
and **on for macOS** (U-32), off wherever no release is built. With the gate
off the job decides and stays `Idle`. With it on, an eligible answer mints the
offer once — `{txn, tag, asset, hash_doc, to_version}`, never derived again —
and raises the card once per launch in the ordinary window the reader was last
in, never the summoned terminal. An offer put away with Later, or a failed card
that was closed, comes back only when asked — About → Version's **Update and
restart** or **Retry** raises the same `Available` offer from `Idle`
(`Job::offer_again`), in the window pressed, for the decision the job keeps
current after its one unasked offer; never unasked. **A staged update is given
up only after two deliberate deferrals** (0.4.8 E3): a launch that finds one
counts against it only when the run before it ended on its clean-exit path
without pressing Restart — never after a crash or a power cut, which the
session sentinel says (`persist::previous_run_ended_orderly`) — and the second
such launch discards it; a restart that did not happen (a power cut before
anything moved, an admission refused: the road put back to `Prepared`) is
recorded in the journal (`restart_missed`), and the next launch's Ready card
says *The restart did not happen.* and offers the same Restart · Later,
counting nothing. A launch a finished rollback
sent (`--update-failed`) likewise raises nothing by itself, and its asked verbs
work once the check lands; while an update this launch was told is incomplete
may still be committed forward, nothing can be asked. **A launch a rollback sent
that finds a Folio already running hands its report over with its launch**
(U-36): the launch wire carries the start's own verdict — *Previous version
restored.*, the update stopped before the new version ran, or *Update
incomplete.* and its journal's folder, which the receiver holds to the gate the
launch's own folder meets — not a local path, it is dropped and the card names no
folder and offers the releases page, the report kept; never a trial's card, which is true only
of the trial — in two keys a v2 reader of 0.4.6 ignores, so that build takes the
launch unchanged and shows no card. The running Folio's job is told it as that
start would have been at its own start: the failed card is raised in the window
the launch landed in, over no card, an unpressed offer (its tag stays askable)
or an earlier failure closed or not — the newest report wins — and the
launch's unasked offer is spent; every window's Version row follows. A
transaction the running Folio is running — from the press to the quit, or while
its launch pass settles one — is not disturbed: the report is kept as the
launch's last failure, named on Version with Details once the job is `Idle`. A
reported launch whose folder the running Folio refuses opens its own window
instead of ending with a sentence nobody reads. **The frozen address**: a press fetches by the offer's own tag, from
`https://github.com/lulu-loopp/folio-terminal/releases/download/<tag>/`, never
`/releases/latest/`. Builds 0.4.6–0.4.9 fetch exactly two files —
`folio-<version>-windows-x64.zip` with `SHA256SUMS.txt`, or
`Folio-<version>-macos-arm64.dmg` with `SHA256SUMS-macos.txt` — and that
grammar does not change: the checksum files and the disk image keep those names
in every release, and a release whose archive is `-unsigned` is one those
builds do not find, so their readers install it by hand. From 0.4.10 a press fetches
`RELEASE-STATEMENT.txt` and `RELEASE-STATEMENT.txt.sig` first and then the one
file the verified statement names for its platform (0.4.10 plan row 102). **The card** says one line per state with C9's verbs (Update · Later ·
Skip; Cancel under the download's bar; Restart · Later at `Verified`; a failure's
reason, then `Nothing changed.`, `Previous version restored.` or `Update
incomplete.` with the folder of its own home's journal, whatever path
`--update-failed` carried; a trial started over `Stuck` whose receipt then
commits it forward says `Updated.` instead, from its watch's `Committed`),
holds the window's keys until answered
or put away, and follows its window when that window closes. **Restart asks the
application's quit** (`App::restart_for_update`: `Job::restart`, then the one
quit door with `Reason::UpdateRestart`), never the job alone. About → Version is
the one update surface: its line is `Folio <version> (<commit>) · <state>`, and
its single control is read from the job's actionable state and route, never
from the check's offer alone — `Pending` names its state and has no verb; an
eligible offer has **Update and restart** (the card's Update, and the restart
too: the button's name is the consent — when the download it started is verified,
Folio restarts as the Ready card's Restart does, through `App::restart_for_update`
and every refusal it has, without the Ready card asking again; a refused restart
leaves the Ready card up and the row at `<tag> ready` with **Restart…**; the ask
is spent at `Verified` and let go when its transaction fails, is cancelled or is
not the one running, `Job::ask_restart_when_ready`, N10 2026-10-06 — the Ready
card still asks on every other road: the card's Update, a download put away and
finished on its own); a download shows
`Downloading <tag>` and its progress; past the download the line says what the job
is doing — `Verifying <tag>` (`Staged`), `<tag> ready` with **Restart…**, which
raises the Ready card again (`Verified`), `Restarting…` (`Quitting`,
`Committing`) — with the bar full and no verb while nothing can be pressed (all
2026-10-05); the state is one state, so `Last checked: <when>` — the state of a check
that got no answer — is not shown beside an offer or a transaction (scheme 甲,
2026-10-01); the control is a keyboard stop only while it is enabled. A focus on any
Settings control that stops being a stop goes to the nearest stop before it on the page,
else the nearest after it, and to the dialog's `×` only when the page has no stop
(2026-10-05); a managed copy names its
manager's command with **Copy command**; every other ineligible answer (not
ours, unknown, no updater flag, no release file here, offers off in this build)
opens the releases page. A release links to that tag's notes. A failure stays
named for the rest of the launch after its card is closed, with **Details** (the
failed card again) and **Retry** (one new attempt through the card's Update;
disabled while an update this launch was told is incomplete may still be
committed forward). **The road
on Windows**: the Prepare stages inside the install folder
(`<install>\.folio-update\`) and holds every signed file to the running build's
signer; the ordinary quit hands the installation to the applier only on a
receipt for its own session document; the entrance at logon is one `Run` value
`FolioUpdate-<txn8>`, armed before any move and removed when the transaction
ends (`--uninstall-cleanup` removes one left behind for this copy); the new
build runs as a trial and is `Committed` only on its receipt; a journal write
refused because another program holds the journal open is asked again for ten
seconds, each refused round said in the log with the system's refusal and the
time held, and a hold that outlasts them is named, with that refusal, on the
card of the build that opens next — never as a new version that did not start
(E4); a failed trial is
rolled back by digest, and a rollback that fails is `Stuck` with everything kept,
retried at the next logon or start three times at most; whatever phase a dead
applier leaves, a start opens exactly one Folio, and the new build before
`Committed` only as a trial. **The card of an unfinished update names its
cause from the journal's facts, never from timing** (E4): the update stopped
before the new version started when no trial was ever begun; the update did
not finish when the start is itself the transaction's trial (the new version
runs there); the new version did not start only when a trial was begun. A
person's change a trial held — the settings, the shortcuts, the profiles, the
pins — is marked in the transaction's folder until the trial reads its
commit; a commit made after the trial ended (its applier dead, a recovery
committing from its receipt) cannot carry what the trial held, so the journal
writer copies the mark's version into `Committed`. A live trial's watch first
reads `Committed`, releases the held writes and takes the mark back, then
retires its receipt as the acknowledgement of that final decision; the holder
re-reads the mark and records only what remains before retirement can remove
the folder. The start that retires a journal noting the version says that the
changes made before Folio confirmed the update were not kept. **On Windows, a start whose rescue build cannot
be started — its folder gone, its file held, the operating system refusing it —
continues with its writes held** (E1, the owner's ruling E5 of 2026-10-08),
over every destructive phase but `TrialStarting`, which keeps U-35's road
below: the trial's write gate is shut for the life of that process, with no
trial, no receipt, no watch and no release, so nothing it changes is written
and nothing is recorded in the journal; its card says the update is not
finished and that the changes made in this session are not kept. The rollback a
later logon or start makes may put back what the new build wrote; nothing of
the held session is lost to it unannounced. **A rollback over a Folio whose
changes it did not keep says so on the restored build** (E5, the owner's ruling
of 2026-10-08: the overwrite is accepted, with a card): such a start, a trial
that held a person's change, and a macOS start that could start neither the
rescue clone nor its own program while it is the transaction's new bundle (it
writes as always) mark the transaction's folder with their version; the lock
holder that retires the rollback notes that version in the journal before the
folder can go, and the restored build's first start says *The update was
undone.* / *Changes made in Folio {version} were not kept.*, once — a rollback
whose journal notes nothing keeps its own card. **A journal a build cannot read
whole** (E1) — a journal file that cannot be read at all included; only one
that is not there is no journal — is preserved byte for byte, and only the
rescue build its envelope names settles it: every build reads the header's `txn`, `rescue` and
`written_by` whatever its `v`, `class` or `outcome` say, and a header it cannot
read is a `destructive` transaction with nothing decided. A start hands it to
that rescue build, continues past it with the card when sent with
`--update-failed` (or when its rescue cannot be started, held as above on
Windows), and continues with the card when not even the envelope reads; the
frozen class actions stay the exceptions — a `terminal` header is retired, a
`preparing` or `deferred` one continued past or discarded when the install was
replaced by hand. A lock holder stands aside: it records, removes and ends
nothing and lets the lock go. An exit answers what an unknown live set opens —
the rescue copy on Windows, a held-writes trial on macOS (the installed build
with `--update-failed` when no transaction can be named) — and never the
installed build plainly. A receipt it cannot read is never accepted or written
over. The job owner leaves it, the offer still shows, and the press answers
that a newer Folio's update is not finished. The card names the later build
the header's `written_by` names — attribution only, which words the card and
never changes what is done — and otherwise says the update's record cannot be
read. **What a build may write** (E1): the header's `class` and `outcome`
vocabularies are closed — no build adds a class, an outcome, a header version
or a change to the envelope; a trial writes only words its rescue build reads,
unless it reads that build's version first and writes the old form below it; a
body or receipt word an older rescue build would misread raises the release
manifest's `min_updater` to the word's first version; an optional field is
additive only when losing it costs a card's wording and nothing else. Every
product read of a journal or a receipt is made by one reader role and is
listed with it; a read that is not listed fails the build's tests (E1-a2).
**Every road process — the outgoing build once
its hand-over is over, the applier, the recovery build — leaves through one
exit guard**, armed when Restart to update is pressed: one mark
(`H\<txn>\owner`) says which one process has the duty to open a window —
the applier once it takes it, else the outgoing build — and that process
leaves a successor it knows is running, or starts what the disk names and
counts it only when a Folio acknowledges it by holding the data directory,
else the next program, else shows the failure window itself — a box a
process with no application can raise (`bt_platform::standalone_alert`:
Core Foundation's on macOS, the ownerless one on Windows). So a window
follows Restart to update whatever the road met — a refused write, a
hand-over past its 15 s, a refusal, a panic; the one exception is the
recovery at logon that attempted nothing. **The applier takes the duty
only by a mark that lands** (E2, the coordinator's ruling of 2026-10-08):
one whose mark cannot be written stands aside — it runs no road and starts
nothing — and the outgoing build, which finds no mark of it at the end of
its wait (or the election still held by it), opens the window, the
installed build with `--update-failed`, whether it then leaves at once or
lingers holding the transaction lock; an applier that ends before it has
the duty, a panic included, starts nothing either, and the outgoing build
opens the window. **Since U-35 (Windows only), when
at `Moving` the new live image's start and the previous build's rescue start
are both refused by the operating system, the holder durably records
`TrialStarting` with one nonce, then asks the same installed new image to
start once as that trial, with `--update-failed` too.** A created but
unacknowledged process is not this case; on macOS the case cannot be observed
(`/usr/bin/open` reports no refusal by LaunchServices), and the macOS road is
unchanged. At `TrialStarting` the reserved trial is the only one the
transaction runs: an exit guard names its nonce, a start admits only that
nonce (with or without `--update-failed`), and a start whose rescue build
cannot be started continues as that trial — beside a reserved trial that
already runs, which holds the data directory's claim, that start offers its
launch to it over the launch wire while it waits for the claim (30 s), as
every trial waits, and leaves once the trial takes it; one the trial has not
taken by the end of the wait stands down and opens a window of its own — no
trial, its writes held for its life, its card saying the update did not finish
and that this session's changes are not kept — with one line in
`diagnostics.log`, never leaving with nothing shown (0.4.8 E3). A trial a
holder launched never offers its launch, and does not start when the claim is
not had. The reserved trial holds its writes as every trial
does; once ready it takes the transaction lock and records `Committed` itself
on its own receipt, which must name it exactly (pid and start instant) — the
one road to `Committed` that needs no rescue process. A receipt is written
create-new and never over another, except over an earlier attempt of the same
trial: one of the same transaction and nonce that names no running process by
pid and start instant, which the next attempt replaces whole. A trial that
cannot read its own start instant says so once and stops asking. A recovery that can run
adopts it on that receipt, ends a handed-back instance that never became
ready, or rolls back, and the card after that rollback says the new version
did not start. If the same image is unlaunchable, that last start is refused
too, the holder shows the failure window, and `TrialStarting` and all rollback
material stay on disk until a rescue build can run. The reservation can be
made only from `Moving`, so this last attempt cannot start another. **A trial nobody alive decides is
decided anyway** (from a source build of 0.4.7 or later; every update from
0.4.6 to any later version keeps the 0.4.6 road): a lock holder records a
running trial of the new build only when its receipt names it exactly (pid and
start instant), and that receipt commits; before it decides, it defers — records,
starts and moves nothing, also before a `Stuck` retrial — beside any other
process of the new build, a held or unaskable data claim, a process list it
cannot read, or a transaction folder whose receipts it cannot list, while a
person's start
keeps its delivery; a trial whose transaction is still undecided hands it back
to the recovery build at 110, 220, 440 and 880 s, one recovery at a time, and
never ends itself — the recovery ends one that never became ready; on macOS the
trial's launch (`open -n -W`) is watched, so one that ends before it is seen
ends the applier's wait at once. **A start of Folio during the unsettled
window never decides the update from incomplete evidence** (U-40; from a
source build of 0.4.7 or later, as above): a holder names the trial it
launched only by exact evidence — on Windows the pid its launch returned; on
macOS, where `open` reports none, the trial's receipt or the process of the
installed executable whose arguments carry that launch's own words — never a
process because it started after the launch; a person's start of the new
build at any instant of a live holder's road hands itself to the recovery
build, which waits for the holder's lock and then takes its decision as it
stands (a retired or prepared transaction is left to the next ordinary
start); and the macOS process check before the exchange waits within its
window for a process of the installed executable to leave, as the Windows
road waits for a held file, reverting only for one still there at its end.
**A person's start a recovery defers is carried to the window, never dropped**
(0.4.8 E3): where the recovery build it was handed to starts nothing because
another process opens the window — the applier the mark names, an election in
flight (and the outgoing build behind it), a holder that kept the transaction
lock through the recovery's wait, a trial that runs, a Folio that holds the
data directory — it waits while that party is on its way, no longer than its
road's own bound (the old build's wait and the trial's deadline), and hands
that start's request — its folder, profile, switches and who started it, and
no report — over the launch wire to the Folio that holds the data directory
once one does, as a second launch beside a running Folio would; a Folio that
does not take it within 20 s is the window as it stands, and with no Folio
holding the data directory 20 s after the party is done the recovery starts
what the disk names with that start's command line. A command line the wire
cannot carry (a document) is not carried.
An applier killed from outside after
it has taken the window duty, and a live holder the recovery build deferred to
that is then killed from outside, are outside the guarantee and are recovered
by the next start or logon (before `Armed` there is no logon entrance, so the
next start); no watcher process is built (owner ruling 2026-09-28). **The road
on macOS** is the same contract: the Prepare stages beside the bundle
(`<parent>/.<Bundle>.app.folio-update/`) and holds the new bundle to the
running one's designated requirement; the entrance at login is one LaunchAgent
`io.github.lulu-loopp.folio.update-<txn8>.plist`, removed when the transaction
ends; the bundle is swapped whole by one `RENAME_SWAP`, and swapped back the
same way; a copy Homebrew installed is sent to `brew upgrade --cask folio`.
**From.** §7.52 *an installed preview has no way to know it is out of date: one
request, a stamp good for a day, and a gear*; the `update.rs` module doc;
`PRIVACY.md`; trailing entries 2026-09-26 *the update check's state has one
owner that holds one lock across every read-modify-write, and a skipped version
is compared by precedence*, *the update job is one per process, owned by the
application*, *the update card says one line per state …* (U-19), *an update's
Restart is the ordinary quit run to completion with the reason
`UpdateRestart` …* (U-21); 2026-09-27 *the Windows Prepare takes an offer from
the press to `Prepared` inside the install folder …* (U-20), *on Windows the
applier takes a handed-over update from `Handoff` to `Committed` …* (U-23), *on
macOS a failed trial is rolled back …* (U-29), *on macOS, whatever the journal
says, a start opens Folio …* (U-29b), *`--update-feed <file-URL>` makes one
start's update check and download read a local release feed …* (U-30b), *on
Windows a failed trial is rolled back by digest …, and U-29b's opening rules hold
on Windows too* (U-24), *Folio offers its own updates on Windows: the update
job's gate is a build fact per platform …* (U-31); 2026-09-28 *every road process
of an update leaves through one exit guard …* (U-34), *Folio offers its own
updates on macOS too …* (U-32); 2026-09-29 *a trial nobody alive is deciding is
decided anyway …* (U-37, U-38); 2026-10-04 *two OS launch refusals reserve one
last ordinary trial before it starts …* (U-35); 2026-10-05 *a start a rollback
sent hands its report to a Folio already running …* (U-36); 2026-10-05 *a start of
Folio during an update's unsettled window never decides the update from
incomplete evidence …* (U-40).
**Overrides.** The U-31 entry replaces the U-18 entry's "offers are the constant
`false` until U-31/U-32" and the U-19 entry's "no shipped build shows any of
this" for Windows, and replaces §7.52's "不下载、不替换、不重启" as a bound on
Folio (it remains the check's own bound). U-24 replaces U-23's rescue-copy
opening for every still-`destructive` journal and its wait for a live applier at
`Handoff`. U-34 replaces U-29's "after `Abandoned` no relaunch", U-23's and
U-24's "after `Committed` or `Abandoned` nothing" and their silent refusals, and
U-24's "a destructive journal on a home no road of this build recovers starts
nothing". U-32 replaces U-31's "off for macOS until U-32" and U-29's "the card's
folder is the one the rollback named". U-37 replaces U-29b's "a trial with a
nonce no journal records … its receipt is never heard" where that trial still
runs when a lock holder next looks and its receipt names it exactly: it is
recorded, and its receipt commits. U-35 replaces U-32's remaining double-launch
failure on Windows with the one reserved same-image trial, which can commit
itself, and its named failure road; its round 2 withdraws round 1's macOS
change and its "the next manual start hands the transaction to recovery".
U-40 replaces U-28's "the trial's pid … a process of the installed executable
that started after the launch" and the reading of §C.5's "a race with a manual
launch completes the transaction" as recording that manual launch, and U-28's
immediate revert of M4 for any process of the installed executable.

### 37. The Explorer and Finder verbs — `folded`
**Rule.** On Windows there is one verb in two registrations: the classic trees
`HKCU\Software\Classes\Directory\shell\Folio` and
`Directory\Background\shell\Folio` (`Open Folio here`; the command is
`"<folio.exe>" --cwd "%V"`, the icon the executable's resource 0), and, on
Windows 11, the menu's first page through the sparse package `folio.msix` beside
`folio.exe` (`Open in Folio`), whose `IExplorerCommand` is served out of process
by `folio.exe --explorer-command`. The Settings row is one On/Off switch. **On is
everything this machine can do** (`explorer_menu::place_when_on`: the package
and the classic trees where Windows 11 and `folio.msix` are both present, the
classic trees otherwise); Off is neither. The row's state is read from the
machine — the registry and the deployment database, through
`explorer_menu::place`, where a package registration wins — and never stored in
`settings.json`; a stale registration reads as On. At start a stale registration
is rewritten, and a package that points at another folder is re-registered,
unless the registration names a `folio.exe` that still exists and is not this
one (`bt_platform::explorer_reassert_wanted`); a machine that never had the verb
is never given it at start, and an explicit press always writes. Removal deletes
only the keys Folio created. **The default is off**, except that the first-run
card's row arrives on where the install marker says `uninstall_hook: true`
(rows 35 and 41). Package registration runs off the window thread and answers
through `AppEvent::ExplorerPackageChanged`. On macOS the verb is the Finder
service *Open in Folio* (`NSServices` and a services provider registered at
start, then `NSUpdateDynamicServices`), delivered through the application
delegate's channel; a file opens a tab in its folder (`explorer_menu::folder_for`),
where opening a document opens the document itself.
**From.** §7.4 with its 2026-09-07 correction; §7.4a with its 2026-09-08
correction; §7.4b with its same-day second ruling; §13.36; trailing entry
2026-09-26 *the first-run card's Explorer row arrives on exactly where the
install marker says the manager has an uninstall hook*.
**Overrides.** §7.4b's second ruling replaces §7.4a's two rows and §7.4b's own
three-state row. The 2026-09-07 and 2026-09-08 corrections replace "a stale
registration is always rewritten". The 2026-09-26 entry replaces "the first-run
card's Explorer row arrives off".

### 38. PSReadLine — `folded`
**Rule.** A Windows PowerShell 5.1 pane runs **Folio's own copy of Microsoft's
signed PSReadLine 2.4.5**, because the 2.0.0 that Windows ships anchors the edit
line to the pre-resize width, which makes Folio's resize-anchor chord a no-op.
The copy is the PowerShell Gallery's package, vendored unmodified and pinned by
SHA-256 (`vendor/psreadline/`, held by `scripts/ci/check-psreadline-artefact.ps1`);
the build takes its four assemblies and its licence, beside Folio's own
binary-only manifest (`assets/psreadline/PSReadLine.psd1`, which is what lets it
load under every execution policy), into the Windows executable. **The pane's
birth worker writes it**, to `%LOCALAPPDATA%\Folio\psmodules\<artefact>\PSReadLine\2.4.5\`
(the artefact is the package hash's first twelve hex), only where the files are
not already there byte for byte; a failed write is said once in
`diagnostics.log` and the next birth tries again; a launch prunes other builds'
artefacts and keeps whole one a running shell still holds. **The module path is
the pane's alone**: `PSModulePath` is composed with Folio's folder first, then
what 5.1 would have had (Documents only where the account's value is unset or the
machine's), and declared on that pane for its lifetime — only where the
integration loader is composed, the program is not `pwsh`, and **the edition
answered `FullLanguage`**. The prefix is composed from a known answer and from
nothing else (ruling B′, 2026-10-18): the edition is asked its language mode
(`-NoProfile -NonInteractive`, `$ExecutionContext.SessionState.LanguageMode`)
at launch, before the window; a 5.1 birth that arrives before the answer waits
for it on its birth worker, never the window thread, within the question's own
patience. Timing changes how long a pane takes, never which editor it gets.
Three rows: **`FullLanguage`** — prefix and loader, as above; **a constrained
machine** (any other mode, an application-control lockdown) — no prefix and no
loader, the pane is exactly the Shell-integration-off pane, and
`diagnostics.log` says once per launch that Folio's PSReadLine is not offered
(each birth that waited for the answer also says how long it waited — a
different fact, kept per birth);
**an account whose own profile switches the session to `ConstrainedLanguage`**
— the edition answered `FullLanguage`, so the host imported Folio's copy, and
the constrained profile leaves the pane on the host's legacy line editor: the
account's own choice, recorded and not repaired, beside the version-demand row
below. A question that fails or runs out of patience — or answers with anything
but a language mode — gives that birth no prefix, one line, and the next 5.1
birth asks again. The launch asks only with the Shell integration switch on. No
answer is kept across launches. A `pwsh` started inside it keeps its own. **Folio's copy always wins in
Folio's 5.1 panes** (owner ruling Q2): the host imports it through the pane's
`PSModulePath`, before any profile runs, and a profile that imports PSReadLine
by name gets the one already loaded. A profile that demands another version by
number gets that version (measured 2026-10-17: the prompt and commands work, and
the pane loses OSC 133 `C`/`D`) — the profile's choice, not repaired; the
integration says it once in `diagnostics.log`, naming the version, and never on
a card. The fork an earlier Folio left in Documents, loaded where Folio's copy
is not on a pane's path, keeps the resize chord's no-op, as it always had: it is
told by its `-bt.` build stamp. **Nothing is
written to Documents, `$PROFILE`, the account's environment or the marks
record, and nothing asks**: there is no Settings row, no probe and no invitation
(Q3). **The copy an earlier Folio wrote into Documents** (the fork,
`2.4.6-bt.*`) stays where it is (Q4); it is Folio's by its nine SHA-256 hashes
or an older `-bt.` stamp and by nothing weaker. While one is there the Terminal
page offers its removal, observed once per launch on a worker and removed on
another, each press answered to the window that pressed; the uninstall removes
it (row 41).
**From.** trailing entry 2026-10-17 *Folio's own PSReadLine in every Windows
PowerShell pane* (T-INTEGRATION-INJECT-2-BUILD; design note
`docs/plans/design/integration-inject-2-2026-10-15.md`, owner rulings Q1–Q4 of
2026-10-15). What the fork's rulings said about recognising Folio's own copy —
§7.1.6c-3b's byte-identical removal, the trailing entry 2026-09-20 *Folio
installs its module only where the place is empty or its own* — survives in the
legacy copy's identity rule.
**Overrides.** The 2026-10-17 entry replaces the row's former rule whole: the
patched fork and its Documents installer (`install_checked`), the
out-of-process probe, the Terminal page's switch and the invitation (§7.1.6c-3b),
§7.47's spoken refusals for that switch, which has nothing left to refuse, and
the launch-time upgrade (ruled 2026-09-21, ticket 56, option A). The debt this
row carried — `Runtime::apply_psreadline` holding the marks lock on the window
thread (`docs/ARCHITECTURE.md` §5.3 rows 3 and 4) — is repaid by the removal;
row 2 keeps the agent-hook presses.

### 39. Single instance and the launch pipe — `not yet folded`
Entries: §7.59 *a second launch is no longer a second process: it hands its one
sentence to the copy already running, then exits*; §7.59a *a second launch opens a
window, unless you say otherwise* (owner's ruling 2026-09-11); §7.59b *a launch
needs one thing that sees it from end to end*; the 2026-10-09 entry *a second
installed copy that shares the data directory hands its launch to the one running*
(D3): the copy already running is any Folio of this user holding the data directory,
whichever installed copy it was started from. The endpoint's frame is its own
256 KiB (`launch_pipe::MAX_FRAME_BYTES`), not the doorbell's 4 KiB, so a launch
carrying its environment (`--with-environment`, row 33) crosses; a frame past it is
refused whole on both ends. The Unix stale-claim sweep and
its `sweep.guard` protocol are one unreleased change; no released build may
sweep without participating in that guard.

### 40. The attention pipe — `not yet folded` (its rule is folded in row 29)
Entries: the attention plan's endpoint section; §7.51; §13.37.

### 41. The uninstall doors — `folded`
**Rule.** Folio must undo classes of thing outside its own folder — edits to
other programs' files (agent hooks and the patched module an earlier Folio wrote
into Documents), the `$PROFILE` line
(written again since T-INTEGRATION-INJECT-4 by the one-click fallback, §4) with the
file, folders and one copy its write recorded,
system registrations (the Explorer verb, the sparse package, the toast identity),
and its own data roots — and **every one of them must be inert and silent when
`folio.exe` is missing, and must have a non-interactive undo owned by the module
that wrote it**, all reachable through one door, `folio --uninstall-cleanup`
(`--purge` for user data, never by default). **An update's trial folder is this
copy's** (0.4.8 G7): `folio-trial-<txn>` in the system's temporary directory, where a
trial or a start holding its writes stages the integration script, is removed by both
verbs, its transaction the one this copy's journal names — read as every journal reader
reads it (`update_txn::Role::Uninstall`), so a journal it cannot read whole names its
transaction by its header, and one of which nothing reads names none and the row says
the record cannot be read. Cleanup removes only marks belonging
to **this copy**, compared by executable path, and a mark naming a vanished path
is nobody's and is removed; per-account marks (the `$PROFILE` line, the module)
are removed and reported. **How Folio was installed is read from a written
channel marker or Homebrew's own Caskroom record, never inferred from the
install path alone.** **The marker is composed by the
package manager; Folio may carry those exact bytes across an update it
performs** (managed-update §4, M1–M5: read before the transaction is
allocated, recorded in its journal, written only onto the staged new set and
read back equal, found again on the live side, and back unchanged with the old
set on a rollback; 0.4.8 D1): on Windows the file `folio-install.json`
beside `folio.exe`, on macOS the extended attribute
`io.github.lulu-loopp.folio.install` on the `.app` bundle, both holding
`{"v":1,"manager":"scoop"|"homebrew"|"winget","uninstall_hook":true|false}`
(exactly those keys; a byte-order mark and surrounding whitespace allowed).
The cask may write a second attribute beside it,
`io.github.lulu-loopp.folio.caskroom`, holding its Caskroom folder. Folio
carries whichever of those attributes exist, and updates a Homebrew copy in
place only where that Caskroom's own record names this very bundle as the app
it installed. Without the attribute it checks only
`/opt/homebrew/Caskroom/folio` and `/usr/local/Caskroom/folio`; the record's
link is sufficient even when no marker exists. A custom prefix without the
attribute stays a hand copy.
scoop's own receipt in the version folder (`install.json` with `manifest.json`)
also says scoop. **The one exception to "a marker written by a hook" is winget**,
which runs no hook and so writes no marker: its own uninstall record stands in —
a subkey of `HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall` with
`WinGetPackageIdentifier` `WeiyiShi.Folio`, `WinGetInstallerType` `portable` and
an `InstallLocation` that **contains** the running executable (both canonicalised,
compared by component without case, never by string equality) makes the copy
winget's, with no uninstall hook; a record for another location changes nothing,
and a registry read that fails, or two records containing the executable, is
unknown (ticket U-4, E2). With none of these, the copy is ours only if its
folder's owner is the account running Folio. Every failed read, and every marker or receipt that is
malformed, of another version, partial or in disagreement, is **unknown**, never
ours (`install_channel::classify`, ticket U-1). scoop's `post_install` writes the
marker with `uninstall_hook: true`, and its `pre_uninstall` runs the door on
`scoop uninstall` only — never on `scoop update` — and stops the uninstall on
the door's exit 2; the cask's `postflight` writes it with `uninstall_hook:
false`, since Homebrew runs uninstall steps on every upgrade, and the door runs
from `zap` only (ticket U-2). **And every such mark keeps a
format the previous version also reads** — the PSReadLine copy an earlier Folio
installed (read and removed, never written, since 2026-10-17), the
Explorer registration, the toast identity, the PowerShell profile line and the
agent hooks — so an update's rollback leaves nothing the old build cannot repair
on its next start; presses that write them during an update's trial are neither
held back nor greyed (owner's ruling 2026-09-27). **A person's uninstall is one
press** (owner's rulings 2026-09-29): `folio --uninstall [--remove-data]
[--after-pid <pid>]`, reached from Settings ▸ About ▸ Uninstall Folio and from the
zip's `uninstall.cmd`, runs the same cleanup in the language Folio is set to,
keeps settings and data unless `--remove-data` (the Settings switch, `n` in the
script) says otherwise, and after a cleanup that completed hands the program's
own files to a remover that takes them once the process that asked has gone —
on Windows only the files the release installed and then the folder if empty, on
macOS the bundle; a link among them refuses the removal, and a managed copy is
left to its manager. **Nothing irreversible precedes a step that can refuse**
(release read M1): the claims and the purge's preflight, then every removal row,
then the program's step, and the purge of settings and data last — only when
nothing before it refused; a run that refused keeps the data and says so on each
data row, for both verbs. A managed copy's row names the manager's command with the
cleanup joined before it by `cmd /c "… && …"` where the manager runs none, and
says to close Folio first. `--uninstall-cleanup` is otherwise unchanged, for the
managers' hooks. **A process has gone when it has let go of what it held** (0.4.7
uninstall fix): the door waiting for the Folio that asked, and the remover waiting
for the processes it outlives, wait on Windows until the process object is
signalled — its handles closed, its data-directory claim with them, and its image
unmapped — and not merely until its exit code can be read, which comes first. And
`uninstall.cmd` is a batch file `cmd.exe` reads: CRLF lines, no byte-order mark,
nothing past ASCII before its `chcp 65001`, and no command before its question
that reads the script's input. **The process that removes the data folder holds
nothing inside it** (0.4.7 T-UNINSTALL-SELFHOLD): the door Folio's way out starts
has no standard stream of the asker's — all three are the null device, and its
words reach the person only in the box it raises when the run did not complete —
and no Folio process passes a handle it was started with to a child that does not
name it, so no `diagnostics.log` handle reaches the door down a chain of Folio
processes. The purge's probe therefore never meets the door's own handles. The
native remover runs from a private folder below a per-user folder of its own,
`Folio-uninstall` beside the data folders (`%LOCALAPPDATA%` on Windows,
`~/Library/Application Support` on macOS), which no purge root contains. The remover,
and a schedule that was refused, remove it once nothing of it remains; a purge takes
what an ended remover left there (its own row, "Uninstaller staging"), except on the
run that has just started a remover from it, and the cask's `zap` trashes it.
**From.** `docs/plans/design/clean-uninstall-2026-09-20.md` — §1 what is left
outside, §3 the six committed rules, and §6 *what the reviews changed*, which
states that it rules, together with its closure addendum; the owner's ruling of
2026-09-27 at the end of `docs/plans/design/self-update-2026-09-16.md`; trailing
entry 2026-09-29 *One press uninstalls Folio* (T-UNINSTALL-UX); trailing entry
2026-10-06 *The uninstall waits for its asker to let go, and its script is CRLF*;
trailing entry 2026-10-07 *The uninstaller and its remover hold nothing in the data
folders they remove*.
**Overrides.** §6 supersedes §§2–5 wherever they disagree: §3's ownership rule is
replaced by §6's two-kinds-of-mark rule, and §6 corrects revision 1's harm
ranking and its claim about which removal code was new.

### 42. Diagnostics — `folded`
**Rule.** Where a diagnostic goes is decided by one line: **a synchronous answer
to the command just typed goes to the console; a resident asynchronous diagnostic
goes to the log.** The front door borrows the console for its answer only;
everything resident goes to `diagnostics.log` under the data directory, which
rolls to a previous copy at its size limit; the console is kept for the whole run
**only** when some `BT_…TRACE…` name is set. A log file that will not open goes
to the null device, never back to somebody else's shell. Trace lines go through
`trace_sink::Queue` — one writer, a bounded queue, dropped lines counted — while
`diagnostics::note` opens and closes its own handle per line and shares no lock
with a trace. Hang reports go to their own directory, written by the watchdog
before it says anything. **A new `BT_*` variable is admitted only by documenting
it**: `docs/BT-ENVIRONMENT.md` lists every name, its value grammar and exactly
what can land in any file it writes, and the doc-diff test fails on disagreement
**in either direction**.
**From.** §1.5b *the channel split*; §1.5c *trace writes leave the window thread*;
§7.35 and §7.43 item ④ (the run footer and the panic log's path);
`docs/BT-ENVIRONMENT.md`.
**Overrides.** §1.5b's lifetime fix replaced a console adopted for the life of
the process; nothing later reverses it.
**Open.** There is no event model — no event type, no severity, no schema —
behind that plumbing. The ruled shape is in `docs/ARCHITECTURE.md` §10.

### 43. The failure roads — `folded`
**Rule.** A normal quit is a four-phase transaction (`quit::Quit` / `QuitStep`,
advanced by `FolioApp::settle_quit`): ① one application-wide dirty gate over
every dirty preview buffer and uncommitted editor, offering save-all, discard-all
or cancel — **and over running work** (0.4.10 plan row 87, part 87e; the owner's
ruling R8 of 2026-11-14): while an agent's turn is under way or a command runs
(`running_work`: a pane bound to its agent's turns by them, every other pane by its
session's `OSC 133` `C` without its `D`, full screen included; a pane without shell
integration, or whose shell has ended, is not counted), the same step asks once, for a reason a person gave
(`quit::Reason::asks_about_running_work`) — the running-work line last on the unsaved
card, or alone on a card of its own, *Quit Folio?* (*Restart Folio?* for the update's
Restart) with Quit and Cancel, Cancel focused; a put-away window is brought back
before it asks; the system's end, the Restart Manager's close and the quit from
outside begin no quit and so never ask, and AppKit's log-out, restart or shut-down
answers a running-work card Quit, giving an update's Restart up and disarming an armed
Uninstall first, so that the system's end starts no applier and no uninstaller; ② a read-only photograph of every window; ③ the judged atomic write
(`Runtime::quit_save` and the judged flush — **a refused disk means do not
leave, unless the person chooses to leave without the change the refusal names,
on the card that names it**); ④ retirement, with windows hidden and the loop still pumping only the
browser-exit clock to its deadline. **Between ① and ② the four hand-editable
documents go to the disk first** (T-QUIT-DOCUMENTS; design note 2026-10-11,
revisions (c)2, (d)2): each owed one is sent and every answer processed until each
has landed or has a terminal answer, by `quit::QUIT_DOCUMENTS_BY`; each with a
terminal answer is copied into the data directory's `recovered` folder by
`quit::QUIT_RECOVERY_BY` — both inside the one `SESSION_SAVE_BUDGET`, and the
session write only behind them and only with what is left of that budget (none
left: it is given up as a timed-out write, with no new flush on the way out). An update
trial's receipt goes ahead of the documents and copies; the trial's write release waits
for the quit's outcome, and every exit disposes of it: performed when the quit is abandoned
(cancelled, or its final write refused); on a quit that goes on, the rest released behind the
copies, the session's half pending through the write with the sentinel armed, then consumed
and the launch backup skipped; on a stop that cannot ask, the sentinel armed. A document unanswered in time, or a copy refused
or unanswered in time, cancels the quit: the windows stay and one card names the
files with one choice, *Leave without this change*, which alone leaves without
them; a quit asked again runs the transaction again. **The spare web controller shares the run's one
bounded retirement** (ticket 60): `App::run_retiring_until` is set once, when the last
window closes or ④ begins, the spare retires in that same branch, and the run ends only
when it has let go or the bound has run out (then it is abandoned with one line); the last closed window stays in the registry, hidden, until then, as it stays for its own pages. **The quit has a reason** (`quit::Reason`, 0.4.6 U-21): `Asked` — the chord, the menu bar's Quit, the Settings card's Uninstall — `LaunchWireQuit { by_a_person }`, AppKit's quit, a person's only when it gives no reason (`quit::the_systems_quit_is_a_persons`, 87e) — or `UpdateRestart`, the update's Restart, which runs the same four phases unchanged. For `UpdateRestart`, ③ is a named session generation the loop waits for across turns under `quit::UPDATE_RECEIPT_DEADLINE` (a clock, not a wait); a Cancel at ①, an incomplete save or a refused write abandons the update with the quit, and a receipt that does not come in time abandons the update and **not** the quit; from the photograph on no session change is admitted, no launch is taken and the restore card neither rises nor is answered; and only after the receipt, at the way out, is `Handoff` written durably and the applier started (`update_handoff`). **The two failure roads skip phases ① and ③**;
the controlled one keeps the edits ① would have asked about by a write of its own.
`FolioApp::fail` — twelve call sites — asks the
device-loss latch first, then prints its stopped line and leaves by the one road a
stop that is not a quit leaves by, `FolioApp::stop_every_window`, which `exiting`
(a loop stopped by something that is not a window closing) takes as well (0.4.8 G7):
**every dirty preview buffer of every window is kept first** — written back through
the quit's judged write (`PreviewBuffer::save`, its conflict check included), and
where the file refuses or has changed on disk, copied into the data directory's
`recovered` folder under the instant and the file's name, never over the file — each
said in `diagnostics.log` with where its edit is; no card, no question, and the
writes are done before the road goes on. **The four hand-editable documents' owed
changes are copied into the same folder** (T-QUIT-DOCUMENTS), and every one no copy
could be made of is said once, together, through the system's own message box before
a window closes; a stop that lost nothing raises no box. **The next start says it** (T-RECOVERED-FOLDER,
owner ruling 2026-10-09): after the first frame, the `bt-recovered` worker lists the
`recovered` folder, and copies no start has said yet raise one toast — "An unsaved edit
was kept at <folder>", "N unsaved edits were kept at …" — an error card, six seconds and held while the pointer is on it, whose one verb
opens the folder in the system's file manager. The names said are recorded in the data directory's
`recovered-announced.json` before the toast is raised, so no copy is said twice, a crash
loop included; nothing in the folder is ever pruned, and there is no switch. It then closes **every** window with the
ending flag through `Runtime::close_window` so that no shell outlives its window, **abandons the
spare web controller without waiting (its controller closed, its parent left to process
exit; `exiting` does the same)**, finishes the application and exits the loop. `install_panic_log_hook` / `install_panic_log_hook_at`
ends the announcing panic by hiding every window of this process through a system
enumeration — not Folio's own window table — then leaves the process with a run
footer, and only for the one thread that won the announcement.
**From.** §7.17 *seven interaction rulings* (the quit transaction's four phases,
"save each, all or nothing"); §7.35 *a closed window waits for its engine to
leave first, and a process that has hosted a web view may not walk out through
`main`*; §7.43 item ④ *a panic leaves by the road a shutdown leaves by*.
**Overrides.** §7.35 supersedes the immediate window removal on ordinary close.
§7.17's button order was overturned by §7.17 item ② on 2026-08-25.
**The fact.** The controlled road keeps unsaved preview edits (0.4.8 G7, above;
trailing entry 2026-10-09 *A controlled failure keeps every unsaved preview edit*).
The emergency road — the panic hook — still loses them, and that is not an accepted
trade-off: it is `docs/plans/structural-debt.md` D-56 (0.5), the journal and a
defined recoverable revision of `docs/ARCHITECTURE.md` §11. The session snapshot
carries paths, names and source kinds and no edited content.

### 44. Git status — `not yet folded`
Entries: §7.1.3g; the git backend adjudication document under `docs/plans/`; the
no-polling rule recorded there. Owner: the git worker, its cache and its watch.
Where the git binary is found (`profiles::find_git_on`, DESIGN 2026-09-22
*on macOS the Git page finds git*): Windows — `git.exe` on `PATH`, then
`%ProgramFiles%`, `%ProgramFiles(x86)%`, `%LocalAppData%\Programs`; macOS — `git` on
`PATH`, then `/opt/homebrew/bin`, `/usr/local/bin`, `/usr/bin`, where Apple's
`/usr/bin/git` stub counts only when a developer directory holds a git and is
never run to find out; other Unix — `git` on `PATH`, then `/usr/bin/git`.

### 45. WSL — `not yet folded`
Entries: §7.40 *a terminal may not open another terminal at startup, nor boot a
virtual machine in order to write its own title*. `bt_app::wsl` reads the
registry through a trait and starts nothing; the module carries a source gate
asserting it constructs no command and spawns no thread.

### 46. The `bt-platform` boundary — `folded` as the layering rule; the crate's own shape is `not yet folded`
**Rule.** Platform-specific code lives behind `bt-platform`'s interface and no
crate below `bt-app` calls the platform directly; `bt-app` is the one crate that
may ask what platform it is on, and only in the files its own list names.
`scripts/check-portable-core.ps1` is the local guard over the fifteen named
portable crates; CI's macOS and Linux compiles are its authoritative CI proof.
`bt_app::platform_gate_tests` alone holds `bt-app`'s file list.
`bt_term::adapter_boundary_tests` holds the separate two vendor-seam modules,
which may not import a policy crate.
**From.** §13.1 *the rule is one sentence, and it is not new*; §13.2 *the portable
core, named one crate at a time*; §13.3 *two guards, and they are two different
things*; §2 of `docs/CONVENTIONS.md` (policy does not enter the vendor, and not
its facade either).
**Overrides.** none found.
**Open.** The crate is 64,102 lines over 52 files with 19 external dependencies
and five dependents. Whether groups of it leave is debt, not rule — see
`docs/plans/structural-debt.md`.

### 47. The Windows platform layer — `not yet folded`
Entries: §12.2 *PE resources: why the resource file is written by hand*; §7.4;
§13.17. Plus the vendored ConPTY notes under `vendor/conpty/`.

### 48. The macOS platform layer — `not yet folded`
Entries: §13.8 through §13.52 — forty-odd numbered entries, each an M-series or
T-series ticket, written over two weeks. The macOS plan under `docs/plans/port/`
is the index to them.

### 49. The web host — `not yet folded`
Entries: §7.7 through §7.16, the W-series (the web seat's shape, the host and its
input, a page as a preview buffer, a local file as a page, the card, naming by
pane, the site's own icon, the floor, the hole); §7.14 (both of them); §13.29
*`WKWebView` host*. §7.35 carries the teardown rule and is folded in row 43.
Trailing entries: 2026-09-20 *a page that may not fetch may not open a socket*;
2026-09-21 *a previewed local document is not walled off from the network*;
2026-09-23 *a previewed local page reaches the network, and its requests for
files on this machine are the engine's to answer* — the network rule (owner,
2026-09-21) and the two file-read rulings (owner, 2026-09-23: exactly what a
browser allows, no Folio list; a script's `fetch`/XHR of a local file is refused
by the engine, not by Folio's door), which supersede R1-10's "reads its own
folder and reaches no server".
2026-09-23 *a web pane asks its page for Folio's light or dark* (0.4.4 ticket 09):
the page is told `prefers-color-scheme` — WebView2's profile `PreferredColorScheme`,
WKWebView's own `appearance` — from Settings ▸ Appearance ▸ *Web pages* (`Theme`
by default, or `Light` / `Dark`), in the install step before the first navigation and
again on every theme or setting change; nothing else about a page is changed.
2026-09-25 *the first eligible web page adopts a spare controller made on a quiet turn*
(0.4.5 ticket 60; owner's ruling 2026-09-25, option A): only for a profile whose receipt
says a page has committed there, one spare per process, never replenished, handed over by
`WebSeat::rehost`; the controller stays on the window thread (§5.2, ruling 2026-09-24).
2026-10-09 *a path typed into a page's address field is a file's address on every
platform* (M-SWEEP-048): a string that parses as a local path on this machine —
absolute, `~`-rooted, or `./`/`../`-relative to the folder of the local page the seat
shows — is never a search phrase; a page opens in the seat as before, any other file
opens as a document on the same pane through the document door, and a path that names
no file is refused in the field with the words *No such file*. A share is refused.
2026-10-09 *a page that answers with an error shows that page* (T-WEB-404-SAYS-UNKNOWN,
coordinator's ruling 2026-10-09): a navigation a server answered — an HTTP status is present
(`WebEvent::NavigationCompleted::http_status`: WebView2's `HttpStatusCode`, the main-frame
`NSHTTPURLResponse` of that navigation on macOS) — is a page: no card, the address committed for
the row, as every browser shows a 404 or a 500. The "Cannot open" / did-not-load card is only for
a load that reached nothing (a name that did not resolve, a connection refused or cut before a
response).

**The host's thread and its wake** (T-CHAINS-72, 2026-10-17; read off the code — the
`webview` and `macos_webview` module headers in `bt-platform` and the doc of
`AppEvent::WebPageSpoke` — and the contract of `docs/ARCHITECTURE.md` §7.2.5; the
entries above are still unfolded):
1. **The engine calls back on the window thread.** WebView2 delivers every callback
   on the thread that created its environment and refuses an environment used from
   any other (`0x802A000C`); the environment and the controller are asked for only
   through window-thread doors (`doors::WebEnvironment`, `doors::WebController`),
   inside the message pump winit turns. WKWebView's delegates are main-thread only.
   So the host's event queue is a single-thread queue, not a channel, and nothing
   about a callback is cross-thread.
2. **A callback answers the engine only what cannot be answered later, and queues
   the rest.** WebView2's arguments (`SetCancel`, `SetResponse`, `SetState`,
   `SetHandled`, a dialog's accept) and WebKit's decision and completion handlers must
   be settled before the callback returns, so these are decided inside it, from the
   policy the caller handed the host at `WebHost::new` (the navigation gate and the
   request gate) or from a fixed answer. The list is closed as of 2026-10-17 (every
   `add_` registration of the Windows host and every WebKit delegate method of the
   macOS host read):
   - Windows: `NavigationStarting` asks the navigation gate and proceeds, cancels, or
     cancels and navigates to the rewritten target; `FrameNavigationStarting` asks the
     request gate and cancels a refused subframe; `WebResourceRequested` asks the
     request gate, returns with nothing queued when allowed and answers an empty 403
     when refused; `ScriptDialogOpening` returns without accepting or deferring, so the
     page's alert, confirm or prompt is dismissed; `NewWindowRequested` is marked
     handled, so the engine opens no window of its own; `DownloadStarting` is
     cancelled; `PermissionRequested` is denied and `LaunchingExternalUriScheme`
     cancelled, both with nothing queued; `AcceleratorKeyPressed` takes back a chord
     this window owns, before the page sees the key; `MoveFocusRequested` is marked
     handled. Every other registration only queues.
   - macOS: `decidePolicyForNavigationAction:` asks the navigation gate for the main
     frame and the request gate for a subframe, and answers before a rewrite is
     started; `decidePolicyForNavigationResponse:` cancels a response that would be a
     download; `didReceiveAuthenticationChallenge:` performs the default handling for a
     server-trust challenge and rejects every other protection space;
     `createWebViewWithConfiguration:` returns no view, so WebKit opens no window; the
     three JavaScript panels (alert, confirm, prompt) complete at once as dismissed;
     the media-capture and device-motion permission handlers answer `Deny`. Every other
     delegate method only queues.
   **Every event that is queued ends in `Shared::push`**, which pushes a `WebEvent` and
   wakes the loop with `AppEvent::WebPageSpoke`, which carries nothing; what it means
   for the pane — the refused request's notice, the new pane, the download's hand-off,
   the dismissed dialog's notice — is decided on the next turn by `WebSeat::drive`,
   which drives every window's seats, a closing window's included.
3. **Nothing in the host blocks, and a callback may arrive for a pane that has
   gone.** Creation is asynchronous — the pump is winit's and a nested one would run
   the application re-entrantly — and a callback cannot be cancelled, so the
   generation token of the seat's machine (`webhost::WebMachine`) decides whether
   an answer is still anyone's.

### 50. The video engine — `not yet folded`
Entries: §7.23 *video has a face: the first frame comes from the platform decoder,
and the set that can be drawn is not the set that can be played*; §7.42 *video no
longer borrows the browser's mouth*; §7.44 *a recording is the same recording on
every face*; §7.16 *video does not enter the page lane*.

### 51. CI gates and source readers — `not yet folded`
Entries: the scripts themselves; `docs/plans/bt-app-split-inventory-2026-09-21.md`
§5. **The rule worth stating before the fold**: a guard must prove it can go red
(`CONVENTIONS` §三), and when the pins stop naming files the rules they enforce
are stated in prose here, because a guard that outlives the understanding of its
rule becomes superstition.
Every canary runs on every CI run — a canary's red depends on the crate it
plants into as much as on its script, so no path filter decides when it is
needed; the ignored-test canary runs after the ordinary workspace test has
warmed the build. Historical inventories compare stable property keys with the
merge base, not source locations or a movable seed. `TIMING-BOUND-TESTS.tsv`
lists every test whose own body waits on the real clock (`sleep`,
`recv_timeout`, `wait_timeout`, …) or measures it (`elapsed`): `bt-source`'s
`timing` test holds the tree to the list, and
`scripts/ci/check-timing-bound.ps1` lets its whole rows only disappear against
the merge base. A clock a test reaches only through a function it calls is not
seen by that scan; review owns finding it.

### 52. Doors — a side effect has one named entrance — `folded`
**Rule.** A side effect with a door has exactly one named entrance and a pin that
keeps it the only one. **File bytes** go through `bt_platform::file_reads` on one
of ten named lanes (`inline_image`, `peek`, `animation`, `preview`, `pdf`,
`git_pipe`, `settings`, `fonts`, `attention`, `other`), with the source guard
`bt_app::file_reads_source_tests` against `file_reads_doors.txt` failing the
build when a product read appears in an item the manifest does not admit;
the manifest is a set of item keys with no occurrence counts, so a second read
inside an admitted item is not a new row, and the lane each counting adapter
charges is checked beside it. **Child
processes** are constructed only by `bt_platform::quiet_command` /
`quiet_command_named`: silent, an absolute program path resolved beforehand, an
explicit working directory; a child this process lets go of (its own image, the
applier, macOS's `open`) through `bt_platform::detached_command`, which hands it
none of this process's standard streams. **Hand-offs to the operating system** — the seven
verbs that leave the window — live only in `bt_platform::handoff`, which holds
the workspace's only `ShellExecuteW` and its only platform hand-off sites; the
verbs are private to it, reached only through `ShellThread::hand_over`, and a
`ShellThread` is entered only with a `WorkerCtx`, so they run on the OS hand-off
lane (`bt-app::handoff_lane`), never the window thread
(`no_handoff_runs_on_the_window_thread`). **Named threads** come only from
`bt_platform::spawn_at_priority`, the thread door, which sets the band as the new
thread's first statement (the band call is the single `unsafe` boundary for it),
makes the thread `Worker(name)` and **lends its body a `WorkerCtx`** — the
capability a worker-only door takes, made nowhere else but
`enter_standalone_main`. **Which kind of thread this is** is
`bt_platform::admission`'s fact: the window thread enters once, in `fn main`
after the argument parse, and each OS-owned callback enters through
`enter_callback` for its length; a door process's main thread enters once, as a
worker, through `enter_standalone_main`; a thread started outside the door is
`Unset` — since A1c only `bt-pty`'s four and the resample pool are, for good —
and `Unset` is never a worker and never the window. **Every thread `bt-app` and
`bt-platform` start, in every process, comes from the door**, and a source guard
holds it. **An owner-thread wait** — a row
of `docs/ARCHITECTURE.md` §5.3 — is admitted through `admission::admitted`, on the
window thread and in its door type's phases, or refused and counted; the door
types are the registry `crates/bt-app/src/window_waits.tsv`, and **every door
takes its token** by value (A1d), so it is called only inside its admission, at
the one statement the registry names. **A new side effect gets a door.**
**From.** `docs/BT-ENVIRONMENT.md`'s file-read self-report (the lanes, the budget,
and the exclusions); trailing entry 2026-09-20 *clock-run disk reads — a clock run
is a deadline or an edge, never a poll*; §7.40 item ① *every child process that
does not go through the pseudoconsole comes out of one silent door*; §13.18
*M2-2/M2-4: the four verbs handed to the machine live in one module*; §1.4
*resilience under CPU starvation* (three bands, one spawner); 2026-09-22 *a
hand-off to the system runs on its own lane, and the window that receives it may
take the front*; 2026-09-26 *every thread that runs Folio's code has a role, the window thread has a phase, and each owner-thread wait is a door the registry lists*; 2026-09-26 *the thread door lends every worker a `WorkerCtx`, and a hand-off can be made only with one*; 2026-09-26 *every thread `bt-app` and `bt-platform` start comes through the thread door, and a door process waits on its main thread as a worker*.
**Overrides.** none found.
**The gap, recorded as a fact.** The self-report declares that directory
enumeration and metadata are **excluded from the ledger's accounting**. That is a
statement about what the counters measure; it is not a decision that enumeration
needs no door. The files column's `bt_app::files::read_directory` therefore has
no lane, no door and no guard, and nothing rules whether it should. The
thread door's matching gap (`folio-web-thumb` and five unnamed spawns) is closed
since A1c.

### 53. Threads, bands and lanes — `folded`
**Rule.** **Three bands**, set as the new thread's first statement through
`bt_platform::spawn_at_priority`: the event and render loop above normal, the PTY
reader normal, **every** worker below normal — files, git and its two pipe
threads, preview, math, image scaling, the OS hand-off lane (`bt-os-handoff`),
the machine probes and the hang watchdog. **The exceptions, which stay at
`Normal`** (the coordinator with the owner's delegation, 2026-09-26; a thread's
role does not decide its band): the playback engines (`folio-video-engine`, both
platforms), first-frame extraction (`folio-video-frame`), launch and attention
ingress (`folio-launch-endpoint`, `folio-attention-endpoint`, and the tool endpoint's
`folio-tool-endpoint`, 2026-12-04, opened in Folio since 2026-12-05 with its opener
`folio-tool-open` and each connection's `folio-tool-link` and `folio-tool-say`), clipboard saves
(`clipboard-picture`) and the three standalone-process workers, with `folio mcp`'s three
(`folio-mcp-link`, `folio-mcp-pipe`, `folio-mcp-writer`, 2026-12-04); and **one walk of one
worker**: the `program-walk` worker serves a walk a pane waits on at `Normal` — the
launch's, a birth's, any walk asked or still out while a pane is in birth — and every
other walk below normal, the band set by the worker from its request (2026-10-08,
T-PROGRAMS-REFRESH rounds 3–4; measured in DESIGN). The observation
and probe threads that start at `Normal` today — `bt-dir-watch`,
`folio-video-prewarm`, `folio-video-canplay`, `folio-web-thumb`, the Explorer
probe and deployment — move to the workers' band in a 0.4.7 ticket. Off Windows a
band is requested, not enforced: the portable priority setter answers `false`.
Multimedia scheduling is explicitly refused. **A drain turn takes one quantum,
never "until the ring is empty"**: a fixed slice per pane, capped by the
per-turn slice count or the turn's time budget, then back to the pump; and when
the ring ran dry on a read that filled the transport's transfer unit, the turn
does **not** publish and books a short wait for the rest of the burst
(`coalesce::decide`, whose one caller is `Runtime::drain_pty`). **Liveness is
"it should have woken and did not" plus "it does not answer"** — a parked
deadline that expired, and a bounded ask of the window thread — and never "the
loop is not turning".
**From.** §1.3 *the thread and resource model*; §1.4 *resilience under CPU
starvation*; §1.5 *a hang leaves evidence of itself: a resident heartbeat and a
watchdog*; §1.5a *liveness is "should have woken" and "does not answer", not
"busy"*; §1.5c *trace writes leave the window thread*; §1.6 *a drain turn waits
for the rest of a burst the kernel said was coming*; the exceptions to the
worker band, `docs/plans/design/thread-door-2026-09-26.md` revision (c)9 and
2026-09-26 *every thread that runs Folio's code has a role, the window thread has a phase, and each owner-thread wait is a door the registry lists*.
**Overrides.** §1.5a explicitly supersedes §1.5's turn-counter criterion, which
produced 200 false reports out of its first 205.
**Open.** Which calls may be made on the window thread, the wait-budget table and
the result-return contract are ruled in `docs/ARCHITECTURE.md` §5, not here —
the lane contract and its return rule in §5.1 (2026-09-25, 0.4.6 ticket A5).

### 54. The look of the window — `folded`
**Rule.** **The current UI is the baseline** (2026-09-22): `docs/design/UI-SPEC.md`
describes the look as it ships, value by value, and does not redesign it. A rule
there is the value most surfaces already use, or the value a ruling below chose;
every constant that differs is a row in `docs/design/UI-DEVIATIONS.md`, and
bringing it into line is the whole of the work — no new values, components or
layout ride along. Four rulings of the same date close the questions the product
used to answer two ways:
- **The terminal pane is square at rest** (2026-09-22). Radius 0, panes flush on a
  1-pt hairline; only while a divider is held do the panes inset 5 and become r8
  cards (`SEAT_RESIZING_CARD_RADIUS_LOGICAL_PX`). The change of shape is the drag
  signal.
- **Two boolean controls, each in its place** (2026-09-22). Settings uses a combo
  reading `On` / `Off` for every boolean and has no switch; the first-run card uses
  switches, with an accent track when on. That track is the one persistent state the
  accent marks.
- **The icon-to-label gap is 8, everywhere** (2026-09-22). The 6s (files row, files
  foot, float head, focus-card head, peek head, git badge), the 7s (pane head, drag
  ghost, palette dot), the 9s (palette row, graph row) and the menus' 10 are
  deviations to 8.
- **Every head title is 11** (2026-09-22). The pane head's 11.5
  (`SEAT_TITLE_FONT_LOGICAL_PX`) is a deviation to 11, the float and glance heads'
  `HEAD_TITLE_FONT_LOGICAL_PX`; 11.5 is not on the type ladder.
- **A site's icon that would vanish into its ground stands on a plate** (2026-09-21,
  colour 2026-09-23). Where a site icon's luminance (measured once, when it is
  learned) and the ground it is drawn on are under 3:1 — WCAG 2.1 SC 1.4.11,
  `marks::SITE_ICON_CONTRAST_MINIMUM` — it is drawn on a circle of its own box, no
  border, no shadow, in the light theme's panel tone `#F7F7F5` in both themes
  (`marks::SITE_ICON_PLATE`), never pure white (2026-09-23). A pale icon on the light
  theme gains little from it (1.07:1), and that is accepted. The ground is whatever the
  frame laid under that box.
- **Decoration never covers text** (2026-09-23). The terminal grid reserves the
  command rail's width when the pane has a rail: the resting band (tick plus its
  padding, inboard of the scroll lane), not the hover crest. A pane has a rail from
  its shell's first mark for the rest of its life, alternate screen included; one
  function, `cmdrail::terminal_grid_for`, turns every seat into a grid.
**From.** trailing entry 2026-09-22 *The current UI gets its written
specification*; `docs/UI-UX.md` §二 (accent is attention, not position), §六 (the
divider drag); §7.28 *the small tags floating over the text wear one outfit: one
face, one hairline, one legible ink*; §7.18 *the icon system: one verb table, one
slot table, one optical gate*; §7.18 *motion tokens: three steps, one travel
distance, two curves, and a register that forbids a fourth* (two entries share
the number); trailing entry 2026-09-23 *Decoration never covers text*; 2026-09-23 *a
web pane asks its page for Folio's light or dark, and a site's icon without contrast
stands on a plate*.
**Overrides.** The two redesign proposals of 2026-09-22 were declined; nothing of
them is a rule. The motion entry's "two curves" predates `GRAB_EASE`; the code's
three are the rule.
**Open.** The deviations are scheduled for 0.4.4 and 0.4.5 by the ticket groups at
the end of `docs/design/UI-DEVIATIONS.md`.

### 55. Tickets — what a change states about the structure — `folded`
**Rule.** **Every implementation ticket carries an "Architecture impact"
section** (2026-09-23), filled when the ticket is drafted and checked at
acceptance against the final diff: which owned facts it touches — the
single-owner facts of `docs/ARCHITECTURE.md` §4 and the ownership contracts
named in `docs/plans/structural-debt.md` — each with its owner and what the
change does to it; which doors it goes through — file reads, child processes,
hand-offs to the operating system, threads, PTY writes — each with its door and
lane, or `no door` stated as a fact; and which structural debt it adds or
repays, with the ledger's D-n entry or the `docs/plans/MIGRATION-DEBT.tsv` row.
A fact, door or debt the diff touches and the section does not list is a
finding. **A ticket that changes who owns a fact** — moves it from one owner
to another, or splits it, as per-window into per-pane — **first gets a
one-page design note reviewed by Codex** (2026-09-23), before an implementer
is dispatched; the note lives under `docs/plans/design/`, the review under
`docs/plans/review/`. A pure feature ticket, one that moves no ownership, has
no design note. **A door that is built is wired in the same ticket, or dated**
(2026-09-29, U-44): an `allow(dead_code)` / `expect(dead_code)` in product code
is a row of `docs/plans/DEAD-CODE.tsv`, which only shrinks, or its reason reads
`<TICKET-ID> until YYYY-MM-DD: <why>` and it fails on the day after that date,
or — for code kept for a mechanism rather than a caller (Drop, serde, one
platform, FFI layout) where no `_` prefix or platform `cfg` can say so — it
reads `permanent: <why>`. A listed row whose only change is its file column is
the site moved, not a row added; `scripts/ci/check-dead-code.ps1` is the gate.
**From.** `docs/CONVENTIONS.md` §十 rules 10 and 11 and the field in
`docs/templates/brief.md`; the vocabulary is `docs/ARCHITECTURE.md` §4
(ownership) and §6 (doors), and the debt ledger is
`docs/plans/structural-debt.md`; the dead-code rule is `docs/CONVENTIONS.md` §八
and the `DESIGN.md` entry of 2026-09-29 on it.
**Overrides.** none found.

### 56. The preview's load, watch and formulas — `folded`
**Rule.** One sequence carries a file into a preview buffer and keeps it current
(`docs/ARCHITECTURE.md` §7.2.4); four facts hold it:
1. **A read is answered against the body it was issued for.** Every request the
   preview worker (`bt-preview-worker`) receives carries a base minted only by
   `PreviewBuffer::claim_head_read` — the buffer's incarnation and revision — and
   the worker keeps only the newest request per target (the window, the tab, the
   file and the kind of read; a replaced request ends with no outcome).
   `PreviewBuffer::land_read` refuses an answer whose base the buffer has moved
   past and keeps the body, the undo log, the caret and the selection; a buffer
   evicted and opened again has a new incarnation, so a late answer for the old
   one never lands in the new one.
2. **A watch event is a question, never a load.** The kernel's news, heard on
   `bt-dir-watch`, only wakes the window; the window's clock reads the file's stamp
   after a quiet window, and a stamp the buffer already holds is no news.
   `PreviewBuffer::note_disk_moved` then decides, in this order: a file that is gone
   keeps the buffer, says so, and reads nothing; a file moved under unsaved edits is
   read to compare and never overwritten, and the disagreement is said when the
   bytes differ; a file moved under a clean body is re-read quietly, and a file that
   still holds the body's bytes keeps the body and its history. The watch set is
   every tab's pool, not only the panes on screen.
3. **A formula's picture is the window's, keyed by its content.** A preview formula
   is asked on the computation lane's decoration share (`bt-math-worker`) with a
   `PreviewMathKey` — content, mode, size and ink, and no path, pane or tab — and
   its answer lands in that window's `PreviewMathCache` under the key it travelled
   with, so it serves whichever pane shows the same formula, and a late one lands
   under its own key without touching a newer picture.
4. **The application drains each worker's channel once.**
   `FolioApp::drain_preview_answers` and `FolioApp::drain_math_answers` take every
   answer once per process and offer the batch to each window in turn, which takes
   only what is addressed to it (`answers_for`); what no window takes was addressed
   to one that has closed, and is dropped.
**From.** The rule is `nowhere written` in `DESIGN.md` as one sequence (ARCHITECTURE
§7.2's first pass, 2026-09-23, said so); it is written here from the code's doc
comments — `PreviewBase` and `PreviewBuffer::land_read` (§7.1.3v *a buffer knows
which disk state it is holding, and a read is answered against the body it was
issued for*, `T-EDIT-DISK`, folded in row 19), `PreviewBuffer::note_disk_moved` (user
ruling 2026-08-29), the `preview_watch` module header, `PreviewMathKey`, and
`FolioApp::drain_preview_answers` (the 2026-08-23 incident `docs/CONVENTIONS.md`
records about addresses on a shared answer queue). T-CHAINS-72, 2026-10-17.
**Overrides.** none found.

---

## What is folded, and what is not

**Folded (23 rows):** 4, 5, 6, 8, 9, 18, 19, 22, 23, 29, 30, 33, 35, 37, 38, 41,
42, 43, 52, 53, 54, 55, 56. Row 46 is folded for the layering rule only.

**Not yet folded (33 rows):** everything else. For those rows the entries listed
are still the authority, and a ticket that depends on one of them folds it — into
this file, in the same commit.
