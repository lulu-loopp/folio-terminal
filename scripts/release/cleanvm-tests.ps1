<#
.SYNOPSIS
    The clean-VM scripts, asserted without a virtual machine: what
    `run-smoke-in-vm.ps1` copies into the guest, and what the updater harness
    (`cleanvm/updater/`) would run, read from their `-WhatIf` plans.

.DESCRIPTION
    Every case runs the real script as a child `pwsh` with `-WhatIf` and a stub
    `vmrun` (a `.cmd` that answers 0), in a scratch copy of the scripts where a
    case needs to change one, and reads the plan it prints. Nothing is started.

    **run_smoke_copies_what_smoke_loads** (T-CLEANVM-SCRIPTS, RC-046 H-10) —
    every file `smoke.ps1` dot-sources, and every file those name beside
    themselves, is copied into the guest beside `smoke.ps1`. The expectation is
    read out of `smoke.ps1` here with a pattern of its own, not with
    `guest-files.ps1`, so a copy list written by hand is caught: a dot-source
    added to `smoke.ps1` names the copy that is missing.
    MUTATION: in `run-smoke-in-vm.ps1`, drop the `foreach ($loaded in
    $smokeLoads)` that adds the derived copies.

    **run_smoke_finds_an_unsigned_archive** (0.4.10 plan row 102, the 1b+2
    review's P2-8) — with no `-Zip`, a package directory holding
    `folio-<version>-windows-x64-unsigned.zip` beside the stable
    `folio-windows-x64.zip` gives the versioned archive, under its own name.
    MUTATION: put back the filter `folio-*-windows-x64.zip` alone.

    **a_guest_bound_script_without_a_bom_is_refused** — `release-manifest.ps1`
    without its byte-order mark stops the run on the host, by name.
    MUTATION: in `guest-files.ps1` `Assert-GuestReadable`, return at once.

    **the_updater_rows_plan** — `updater/run-row.ps1 -Row all -WhatIf` plans
    every row of `rows.ps1`, including W14 (the journal held 3 s and 120 s) and
    W15 (the rescue copy held), starts every guest driver with `-noWait` in a
    hidden console and never with `-activeWindow` (U-31 H-2), and hides the
    passwords.

    **update_and_restart_are_shift_tab** — the key driver lights Update and
    Restart with Shift+Tab: Tab lights Skip or Later (U-31 H-4).

    **every_guest_script_carries_a_bom** — the updater's guest scripts and
    `ui-probe.ps1` start with a UTF-8 byte-order mark (U-31 H-3).

    **the_kill_waits_on_the_handle_within_its_bound** (H6) — `waits.ps1`
    `Stop-Within` on a sleeping `pwsh` this case starts (no window; ended by
    this case on its own handle at the end): a real kill answers true and the
    process has exited; a kill that has not ended it (a no-op kill, the stand-in
    for a process the kernel has not let go of) answers false at the bound, and
    the process is still running.
    MUTATION: in `Stop-Within`, `return $true` in place of the handle's
    `WaitForExit`.

    **the_w4_wait_fails_at_its_bound** (H6) — `Wait-RunValue` on a Run key
    with no FolioUpdate-* value and a journal entry that does not change
    answers `bound`, with what it last saw, once its bound has passed; a value
    answers `held`; an entry that changes answers `gone`. `Wait-Fact` refuses a
    pause over 250 ms. MUTATION: in `Wait-Fact`, `if ($true)` in place of
    `if ($wfLeft -le 0)` (the bound ends at once: the elapsed check goes red).

    **the_mac_capture_refuses_without_a_window** (H6) — `mac/row.sh
    --capture-dry-run` under bash, with `osascript`, `ps` and `screencapture`
    stubbed: a window list with no window of the name refuses (exit 1, a
    `REFUSED` line), as does an unreadable list; a window found is named and
    not captured; `screencapture` is never run. MUTATION: in
    `capture_folio_window`, drop the `-z "${id:-}"` refusal. Not dry
    (`--capture-window`): a screencapture that fails after a partial write, or
    writes an empty file, leaves no file and says FAILED; an image written is
    kept; screencapture is only asked for the window found (`-l`). MUTATION:
    drop the `rm -f "$out"`.

    **the_mac_feed_is_the_statement_its_signature_and_the_image** (0.4.10
    plan row 104) — `mac/setup.sh --feed-dry-run` under bash: an image its
    statement lists is served with the statement and its signature under the
    names the updater fetches, and nothing else, and `releases.json` lists the
    three under the statement's tag; an image whose SHA-256 is not the
    statement's `macos-arm64` line, a statement of the Windows half alone, a
    statement or signature not taken from `<folder>/in/` (where teardown.sh
    deletes them), and a successor whose patch number is below 1000 are
    refused. MUTATION: in `serve_b`, drop the comparison of the image with
    the statement's line (`plant-104-mac-image-unheld.py`); or the `in/`
    test (`plant-104-mac-inputs-anywhere.py`); or the patch floor
    (`plant-104-mac-release-number.py`).

    **make_feed_lists_the_statement_its_signature_and_the_archive** (0.4.10
    plan row 104) — `updater/make-feed.ps1` over a scratch checkout whose
    `release-statement.ps1` is a stand-in that writes a statement of the
    folder and records each call: the feed is the archive, the statement, its
    signature and `releases.json`, which lists those three under the
    statement's tag at `file:///C:/feed/`; the statement is composed, then
    checked against the signature given or, without `-Signature`, the one that
    appears in the folder; with `-Image` the statement states both halves and
    the image is not left in the Windows feed; a successor whose patch number
    is below 1000 is refused before the folder exists; a statement the check
    refuses, and a wait for the signature that runs out, leave no
    `releases.json`, no statement and no signature, and name `-Remove`;
    `-Remove` deletes the statement and its signature. MUTATION: list the
    package folder's files in `releases.json` instead of the statement's
    archive line and the two statement files (the signature drops out of the
    feed; `plant-104-feed-lists-the-package.py`); or skip the wait for the
    signature (`plant-104-feed-skips-the-wait.py`); or leave the statement on
    a failure (`plant-104-feed-failure-keeps-the-statement.py`).

    **install_candidate_holds_the_archive_to_its_statement** (0.4.10 plan row
    104) — `install-candidate.ps1 -Statement -WhatIf` takes an archive whose
    name, size and SHA-256 are its statement's `windows-x64` line and prints
    it, and refuses one the statement does not list before anything of the
    guest is planned. MUTATION: drop the comparison with `$zipLine`
    (`plant-104-install-unheld.py`).

    **the_host_reports_what_the_guest_saw** (H6) — `rows.ps1`
    `Get-RowVerdict`: a cut row's marker of FAILED, MISSED or NOT_REACHED, a
    cut row with no marker, and a `ROW <row> FAILED:` line in a live row's
    watcher log each fail the row on the host; a reached marker and a log with
    no failure line are ok. MUTATION: drop `'FAILED'` from the failing phases.

    **the_planted_rows_are_read_against_their_cells** (E1-b) — `rows.ps1`
    `Get-PlantedJournal` replaces exactly one word of a successor's journal per
    vocabulary (and adds the adapter key) and refuses a template that does not
    carry the word once; `Get-CardKind` names the card from its OCR lines;
    `Get-PlantedVerdict` reads an evidence folder: a journal left byte for byte
    is `kept`, one gone is `settled`, one rewritten is neither; the card, the
    window's owner and the diagnostics lines are each compared with the cell,
    and a differing cell fails the row naming it; the overlay rows' guard
    passes a journal a rescue settled or a header A acts on by its frozen
    promise, and fails one that changed with neither. MUTATION: in
    `Get-PlantedVerdict`, compare the journal with `-eq` on its length only;
    in the guard, drop `$byRescue`.
#>
[CmdletBinding()]
param()

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
if (Test-Path -LiteralPath 'Variable:PSNativeCommandUseErrorActionPreference') { $PSNativeCommandUseErrorActionPreference = $false }

$root = (Resolve-Path (Join-Path $PSScriptRoot '..\..')).Path
$pwsh = (Get-Process -Id $PID).Path
$scratch = Join-Path ([IO.Path]::GetTempPath()) ('folio-cleanvm-tests-' + [Guid]::NewGuid().ToString('n'))
[IO.Directory]::CreateDirectory($scratch) | Out-Null
$failures = [System.Collections.Generic.List[string]]::new()
function Check([bool] $ok, [string] $what) {
    if ($ok) { Write-Host "ok   $what" } else { Write-Host "FAIL $what"; $failures.Add($what) }
}

$stub = Join-Path $scratch 'vmrun.cmd'
[IO.File]::WriteAllText($stub, "@echo vmrun stub`r`n@exit /b 0`r`n")
$zip = Join-Path $scratch 'folio-9.8.7-windows-x64.zip'
[IO.File]::WriteAllBytes($zip, [byte[]](0x50, 0x4B, 0x05, 0x06) + [byte[]]::new(18))
$bom = [byte[]](0xEF, 0xBB, 0xBF)

# A scratch tree holding the release scripts run-smoke-in-vm.ps1 reads, at their repo paths.
function New-ScratchTree([string] $name) {
    $tree = Join-Path $scratch $name
    foreach ($rel in @('scripts\release\smoke.ps1', 'scripts\release\release-manifest.ps1',
            'scripts\release\signer-names.ps1', 'scripts\release\tray-place.ps1', 'scripts\release\archive-members.txt',
            'scripts\release\cleanvm\run-smoke-in-vm.ps1',
            'scripts\release\cleanvm\guest-files.ps1', 'scripts\release\cleanvm\in-guest.ps1')) {
        $to = Join-Path $tree $rel
        [IO.Directory]::CreateDirectory((Split-Path -Parent $to)) | Out-Null
        [IO.File]::Copy((Join-Path $root $rel), $to)
    }
    return $tree
}

# The plan's copies: "<guest path>" for every copyFileFromHostToGuest line.
function Invoke-Plan([string] $script, [string[]] $arguments) {
    $said = & $pwsh -NoProfile -File $script @arguments 2>&1 | Out-String
    return @{ Exit = $LASTEXITCODE; Text = $said }
}
function Get-GuestCopies([string] $plan) {
    return @([regex]::Matches($plan, 'copyFileFromHostToGuest \S+ (?:"[^"]+"|\S+) (\S+)') | ForEach-Object { $_.Groups[1].Value })
}

# What smoke.ps1 loads, read with a pattern of this file's own: its dot-sources, and what each of
# those names beside itself.
function Get-ExpectedLoads([string] $smoke) {
    $folder = Split-Path -Parent $smoke
    $names = @([regex]::Matches([IO.File]::ReadAllText($smoke), "(?m)^\s*\.\s+\(Join-Path\s+\`$(?:here|PSScriptRoot)\s+'([^']+)'\)") |
        ForEach-Object { $_.Groups[1].Value })
    $all = @($names)
    foreach ($name in $names) {
        $text = [IO.File]::ReadAllText((Join-Path $folder $name))
        $all += @([regex]::Matches($text, "Join-Path\s+\`$(?:here|PSScriptRoot)\s+'([^']+)'") |
            ForEach-Object { $_.Groups[1].Value } | Where-Object { $_ -ne '..' -and $_ -ne '.' })
    }
    return @($all | Select-Object -Unique)
}

function Test-SmokeCopies([string] $tree, [string] $label) {
    $smoke = Join-Path $tree 'scripts\release\smoke.ps1'
    $plan = Invoke-Plan (Join-Path $tree 'scripts\release\cleanvm\run-smoke-in-vm.ps1') @(
        '-Vmx', 'x.vmx', '-Zip', $zip, '-VmrunPath', $stub, '-WhatIf')
    Check ($plan.Exit -eq 0) "${label}: run-smoke-in-vm.ps1 -WhatIf exits 0 ($($plan.Exit))"
    $copies = Get-GuestCopies $plan.Text
    $expected = Get-ExpectedLoads $smoke
    Check ($expected.Count -gt 0) "${label}: smoke.ps1 dot-sources something ($($expected -join ', '))"
    foreach ($name in $expected) {
        $guest = "C:\folio-vm\scripts\release\$name"
        Check ($copies -contains $guest) "${label}: run-smoke-in-vm.ps1 copies $name, which smoke.ps1 loads, to $guest"
    }
    Check ($copies -contains 'C:\folio-vm\scripts\release\smoke.ps1') "${label}: smoke.ps1 itself is copied two folders deep"
}

try {
    # ── run_smoke_copies_what_smoke_loads ─────────────────────────────────────
    Test-SmokeCopies (New-ScratchTree 'as-is') 'as it is'

    $mutated = New-ScratchTree 'one-more-dot-source'
    $smoke = Join-Path $mutated 'scripts\release\smoke.ps1'
    $text = [IO.File]::ReadAllText($smoke)
    $anchor = ". (Join-Path `$here 'release-manifest.ps1')"
    Check ($text.Contains($anchor)) "smoke.ps1 dot-sources release-manifest.ps1 as '$anchor'"
    [IO.File]::WriteAllText($smoke, $text.Replace($anchor, "$anchor`r`n. (Join-Path `$here 'extra-helper.ps1')"),
        [Text.UTF8Encoding]::new($true))
    [IO.File]::WriteAllBytes((Join-Path $mutated 'scripts\release\extra-helper.ps1'),
        $bom + [Text.Encoding]::UTF8.GetBytes("`$extra = Join-Path `$PSScriptRoot 'extra-data.txt'`r`n"))
    [IO.File]::WriteAllText((Join-Path $mutated 'scripts\release\extra-data.txt'), "data`n")
    Test-SmokeCopies $mutated 'with a dot-source added'

    # ── run_smoke_finds_an_unsigned_archive ───────────────────────────────────
    $unsignedTree = New-ScratchTree 'unsigned-archive'
    $packaged = Join-Path $unsignedTree 'target\release-package'
    [IO.Directory]::CreateDirectory($packaged) | Out-Null
    foreach ($name in @('folio-9.8.7-windows-x64-unsigned.zip', 'folio-windows-x64.zip')) {
        [IO.File]::Copy($zip, (Join-Path $packaged $name))
    }
    $plan = Invoke-Plan (Join-Path $unsignedTree 'scripts\release\cleanvm\run-smoke-in-vm.ps1') @(
        '-Vmx', 'x.vmx', '-VmrunPath', $stub, '-WhatIf')
    Check ($plan.Exit -eq 0) "run-smoke-in-vm.ps1 -WhatIf with no -Zip exits 0 over an -unsigned archive ($($plan.Exit))"
    Check ((Get-GuestCopies $plan.Text) -contains 'C:\folio-vm\folio-9.8.7-windows-x64-unsigned.zip') `
        'with no -Zip, the -unsigned versioned archive is the one copied in, not the stable copy'

    # ── a_guest_bound_script_without_a_bom_is_refused ─────────────────────────
    $bare = New-ScratchTree 'no-bom'
    $manifest = Join-Path $bare 'scripts\release\release-manifest.ps1'
    $bytes = [IO.File]::ReadAllBytes($manifest)
    Check ($bytes.Length -ge 3 -and $bytes[0] -eq 0xEF -and $bytes[1] -eq 0xBB -and $bytes[2] -eq 0xBF) 'release-manifest.ps1 carries a UTF-8 byte-order mark'
    [IO.File]::WriteAllBytes($manifest, $bytes[3..($bytes.Length - 1)])
    $plan = Invoke-Plan (Join-Path $bare 'scripts\release\cleanvm\run-smoke-in-vm.ps1') @(
        '-Vmx', 'x.vmx', '-Zip', $zip, '-VmrunPath', $stub, '-WhatIf')
    Check ($plan.Exit -ne 0 -and $plan.Text -match 'release-manifest\.ps1 has no UTF-8 byte-order mark') `
        "release-manifest.ps1 without its BOM stops run-smoke-in-vm.ps1 by name (exit $($plan.Exit))"

    # ── the_updater_rows_plan ─────────────────────────────────────────────────
    $feed = Join-Path $scratch 'feed'
    [IO.Directory]::CreateDirectory($feed) | Out-Null
    [IO.File]::WriteAllText((Join-Path $feed 'releases.json'), "[]`n")
    $plan = Invoke-Plan (Join-Path $root 'scripts\release\cleanvm\updater\run-row.ps1') @(
        '-Vmx', 'x.vmx', '-VmPassword', 'vm-s3cret', '-GuestPassword', 'guest-s3cret', '-Snapshot', 'a-installed',
        '-Feed', $feed, '-Row', 'all', '-VmrunPath', $stub, '-WhatIf')
    Check ($plan.Exit -eq 0) "run-row.ps1 -Row all -WhatIf exits 0 ($($plan.Exit))"
    . (Join-Path $root 'scripts\release\cleanvm\updater\rows.ps1')
    $rows = Get-UpdaterRows
    foreach ($name in @('W1', 'W2', 'W3', 'W4', 'W5', 'W6', 'W7', 'W8', 'W9', 'W10', 'W11', 'W12', 'W13', 'W14', 'W14long', 'W15', 'happy', 'E7', 'rollback')) {
        Check ($rows.Contains($name)) "rows.ps1 has the row $name"
        Check ($plan.Text -match "row $name \((power cut|live)\)") "run-row.ps1 plans the row $name"
    }
    Check ($plan.Text -match 'watch\.ps1 -Tag W14 .*-HoldJournalOnRun 3(\s|$)') 'W14 holds the journal (no delete sharing) 3 s from the Run value'
    Check ($plan.Text -match 'watch\.ps1 -Tag W14long .*-HoldJournalOnRun 120(\s|$)') 'W14long holds it 120 s'
    Check ($plan.Text -match 'watch\.ps1 -Tag W15 .*-HoldRescueAt Prepared') 'W15 holds the rescue copy from Prepared'
    $drivers = @([regex]::Matches($plan.Text, '(?m)^.*runProgramInGuest.*\\(watch|keys)\.ps1.*$') | ForEach-Object { $_.Value })
    Check ($drivers.Count -gt 0) "the plan starts guest drivers ($($drivers.Count))"
    Check (@($drivers | Where-Object { $_ -notmatch ' -noWait ' }).Count -eq 0) 'every watcher and key driver is started with -noWait'
    Check (@($drivers | Where-Object { $_ -notmatch 'conhost\.exe .*-WindowStyle Hidden' }).Count -eq 0) 'every guest driver runs in a hidden console'
    Check ($plan.Text -notmatch '-activeWindow') 'no updater step runs -activeWindow'
    Check ($plan.Text -notmatch 's3cret') 'the plan prints neither password'
    Check ($plan.Text -match 'HARD STOP\s+vmrun .* stop x\.vmx hard') 'a cut row pulls the power with stop hard'

    $install = Invoke-Plan (Join-Path $root 'scripts\release\cleanvm\updater\install-candidate.ps1') @(
        '-Vmx', 'x.vmx', '-VmPassword', 'vm-s3cret', '-Zip', $zip, '-Snapshot', 'a-installed', '-VmrunPath', $stub, '-WhatIf')
    Check ($install.Exit -eq 0 -and $install.Text -match 'snapshot x\.vmx a-installed' -and $install.Text -match '-Phase unpack') `
        "install-candidate.ps1 -WhatIf plans the unpack phase and the snapshot (exit $($install.Exit))"

    # ── make_feed_lists_the_statement_its_signature_and_the_archive ───────────
    $feedTree = Join-Path $scratch 'feed-checkout'
    [IO.Directory]::CreateDirectory((Join-Path $feedTree 'scripts\release\cleanvm\updater')) | Out-Null
    [IO.File]::Copy((Join-Path $root 'scripts\release\cleanvm\updater\make-feed.ps1'), (Join-Path $feedTree 'scripts\release\cleanvm\updater\make-feed.ps1'))
    # The stand-in: a statement of the folder's archive (and image, unless -WindowsOnly) in the
    # grammar's order, and one line a call in STUB_CALLS; STUB_REFUSE makes the check refuse.
    [IO.File]::WriteAllText((Join-Path $feedTree 'scripts\release\release-statement.ps1'), (@(
                'param([string] $PackageDirectory, [switch] $WindowsOnly, [string] $Signature, [string] $CheckBinary)',
                '$ErrorActionPreference = ''Stop''',
                'if ($Signature) {',
                '    Add-Content -LiteralPath $env:STUB_CALLS "verify $([IO.Path]::GetFileName($Signature)) $((Get-Item -LiteralPath $Signature).Length)"',
                '    if ($env:STUB_REFUSE) { throw ''check-release-statement refused the release'' }',
                '    return',
                '}',
                '$files = @(Get-ChildItem -LiteralPath $PackageDirectory -File | Where-Object { $_.Name -match ''\.(zip|dmg)$'' } | Sort-Object Name -Descending)',
                '$lines = foreach ($f in $files) { $platform = if ($f.Extension -eq ''.zip'') { ''windows-x64'' } else { ''macos-arm64'' }; ''{0} {1} {2} {3}'' -f (Get-FileHash -LiteralPath $f.FullName).Hash.ToLowerInvariant(), $f.Length, $platform, $f.Name }',
                '$text = (@(''folio-release-statement 1'', ''product folio'', ''version 0.4.1010'', ''tag v0.4.1010-preview'', "assets $($files.Count)") + @($lines) + @(''members windows-x64 0'')) -join "`n"',
                '[IO.File]::WriteAllText((Join-Path $PackageDirectory ''RELEASE-STATEMENT.txt''), "$text`n")',
                'Add-Content -LiteralPath $env:STUB_CALLS "compose windows-only=$([bool] $WindowsOnly) $($files.Count)"',
                'Write-Host ''  openssl pkeyutl -sign ...''') -join "`n") + "`n")
    $feedPackage = Join-Path $feedTree 'target\release-package'
    [IO.Directory]::CreateDirectory($feedPackage) | Out-Null
    $feedArchive = 'folio-0.4.1010-windows-x64-unsigned.zip'
    [IO.File]::Copy($zip, (Join-Path $feedPackage $feedArchive))
    [IO.File]::Copy($zip, (Join-Path $feedPackage 'folio-windows-x64.zip'))
    $feedSig = Join-Path $scratch 'feed.sig'
    [IO.File]::WriteAllBytes($feedSig, [byte[]]::new(64))
    $makeFeed = Join-Path $feedTree 'scripts\release\cleanvm\updater\make-feed.ps1'
    function Invoke-MakeFeed([string] $name, [string[]] $more) {
        $env:STUB_CALLS = Join-Path $scratch "$name-calls.txt"
        try {
            $r = Invoke-Plan $makeFeed (@('-Out', (Join-Path $scratch $name)) + $more)
            $r.Calls = @(if (Test-Path -LiteralPath $env:STUB_CALLS) { Get-Content -LiteralPath $env:STUB_CALLS })
            return $r
        }
        finally { Remove-Item Env:STUB_CALLS }
    }
    function Get-FeedNames([string] $folder) {
        [string[]] $names = @(Get-ChildItem -LiteralPath $folder -File | ForEach-Object { $_.Name })
        [Array]::Sort($names, [StringComparer]::Ordinal)
        return ($names -join ',')
    }

    $made = Invoke-MakeFeed 'feed-given' @('-Signature', $feedSig)
    $given = Join-Path $scratch 'feed-given'
    Check ($made.Exit -eq 0 -and $made.Text -match 'FEED_DONE') "make-feed.ps1 makes a feed with the signature given (exit $($made.Exit))"
    Check ((Get-FeedNames $given) -ceq "RELEASE-STATEMENT.txt,RELEASE-STATEMENT.txt.sig,$feedArchive,releases.json") `
        "the feed is the archive, the statement, its signature and releases.json ($(Get-FeedNames $given))"
    Check (($made.Calls -join '|') -ceq 'compose windows-only=True 1|verify RELEASE-STATEMENT.txt.sig 64') "the statement is composed of the Windows half, then checked against the signature ($($made.Calls -join ' | '))"
    $feedList = [IO.File]::ReadAllText((Join-Path $given 'releases.json')) | ConvertFrom-Json
    Check (@($feedList).Count -eq 1 -and $feedList[0].tag_name -ceq 'v0.4.1010-preview') "releases.json lists one release under the statement's tag ($(@($feedList).tag_name -join ', '))"
    $feedAssets = @($feedList[0].assets | ForEach-Object { '{0}={1}={2}' -f $_.name, $_.size, $_.browser_download_url })
    $expectedAssets = @($feedArchive, 'RELEASE-STATEMENT.txt', 'RELEASE-STATEMENT.txt.sig') | ForEach-Object {
        '{0}={1}=file:///C:/feed/{0}' -f $_, (Get-Item -LiteralPath (Join-Path $given $_)).Length }
    Check (($feedAssets -join ',') -ceq ($expectedAssets -join ',')) "releases.json lists the statement's archive, the statement and its signature ($($feedAssets -join ', '))"

    $waitDir = Join-Path $scratch 'feed-waited'
    $signer = Start-ThreadJob -ArgumentList $waitDir -ScriptBlock {
        param($dir)
        $statement = Join-Path $dir 'RELEASE-STATEMENT.txt'
        for ($i = 0; $i -lt 600 -and -not (Test-Path -LiteralPath $statement); $i++) { Start-Sleep -Milliseconds 100 }
        Start-Sleep -Milliseconds 300
        [IO.File]::WriteAllBytes((Join-Path $dir 'RELEASE-STATEMENT.txt.sig'), [byte[]]::new(64))
    }
    $made = Invoke-MakeFeed 'feed-waited' @('-WaitSeconds', '60')
    $null = Wait-Job $signer; Remove-Job $signer
    Check ($made.Exit -eq 0 -and $made.Text -match 'waiting up to 60 s' -and ($made.Calls -join '|') -ceq 'compose windows-only=True 1|verify RELEASE-STATEMENT.txt.sig 64') `
        "without -Signature, make-feed.ps1 waits for the signature to appear and checks it (exit $($made.Exit): $($made.Calls -join ' | '))"

    $feedImage = Join-Path $scratch 'Folio-0.4.1010-macos-arm64.dmg'
    [IO.File]::WriteAllBytes($feedImage, [byte[]](1..50))
    $made = Invoke-MakeFeed 'feed-both' @('-Signature', $feedSig, '-Image', $feedImage)
    $both = Join-Path $scratch 'feed-both'
    Check ($made.Exit -eq 0 -and ($made.Calls -join '|') -ceq 'compose windows-only=False 2|verify RELEASE-STATEMENT.txt.sig 64' -and
        ([IO.File]::ReadAllText((Join-Path $both 'RELEASE-STATEMENT.txt')) -match ' 50 macos-arm64 Folio-0\.4\.1010-macos-arm64\.dmg')) `
        "with -Image the statement states both halves (exit $($made.Exit): $($made.Calls -join ' | '))"
    Check ((Get-FeedNames $both) -ceq "RELEASE-STATEMENT.txt,RELEASE-STATEMENT.txt.sig,$feedArchive,releases.json") "the image is not left in the Windows feed ($(Get-FeedNames $both))"

    $env:STUB_REFUSE = '1'
    try { $made = Invoke-MakeFeed 'feed-refused' @('-Signature', $feedSig) }
    finally { Remove-Item Env:STUB_REFUSE }
    Check ($made.Exit -ne 0 -and -not (Test-Path -LiteralPath (Join-Path $scratch 'feed-refused\releases.json'))) "a statement the check refuses leaves no releases.json (exit $($made.Exit))"
    Check ((Get-FeedNames (Join-Path $scratch 'feed-refused')) -ceq $feedArchive -and $made.Text -match '-Remove') `
        "a refused check deletes the statement and its signature and names -Remove ($(Get-FeedNames (Join-Path $scratch 'feed-refused')))"
    $made = Invoke-MakeFeed 'feed-timed-out' @('-WaitSeconds', '1')
    Check ($made.Exit -ne 0 -and $made.Text -match 'no 64-byte' -and $made.Text -match '-Remove' -and
        (Get-FeedNames (Join-Path $scratch 'feed-timed-out')) -ceq $feedArchive) `
        "a wait that runs out deletes the statement and names -Remove (exit $($made.Exit): $(Get-FeedNames (Join-Path $scratch 'feed-timed-out')))"

    [IO.File]::Move((Join-Path $feedPackage $feedArchive), (Join-Path $feedPackage 'folio-0.4.11-windows-x64-unsigned.zip'))
    $made = Invoke-MakeFeed 'feed-release-number' @('-Signature', $feedSig)
    Check ($made.Exit -ne 0 -and $made.Text -match 'which a release may carry' -and
        -not (Test-Path -LiteralPath (Join-Path $scratch 'feed-release-number')) -and $made.Calls.Count -eq 0) `
        "a successor numbered as a release could be is refused before anything is written (exit $($made.Exit))"

    $removed = Invoke-Plan $makeFeed @('-Out', $given, '-Remove')
    Check ($removed.Exit -eq 0 -and $removed.Text -match 'FEED_STATEMENT_REMOVED' -and (Get-FeedNames $given) -ceq "$feedArchive,releases.json") `
        "-Remove deletes the statement and its signature ($(Get-FeedNames $given))"

    # ── install_candidate_holds_the_archive_to_its_statement ──────────────────
    $zipLine = '{0} {1} windows-x64 {2}' -f (Get-FileHash -LiteralPath $zip -Algorithm SHA256).Hash.ToLowerInvariant(), (Get-Item -LiteralPath $zip).Length, [IO.Path]::GetFileName($zip)
    function Write-WindowsStatement([string] $path, [string] $line) {
        [IO.File]::WriteAllText($path, ((@('folio-release-statement 1', 'product folio', 'version 9.8.7', 'tag v9.8.7-preview', 'assets 1', $line, 'members windows-x64 0') -join "`n") + "`n"))
    }
    $listing = Join-Path $scratch 'install-statement.txt'
    Write-WindowsStatement $listing $zipLine
    $install = Invoke-Plan (Join-Path $root 'scripts\release\cleanvm\updater\install-candidate.ps1') @(
        '-Vmx', 'x.vmx', '-Zip', $zip, '-Statement', $listing, '-Snapshot', 'a-installed', '-VmrunPath', $stub, '-WhatIf')
    Check ($install.Exit -eq 0 -and $install.Text.Contains("statement: $zipLine")) "install-candidate.ps1 -Statement takes an archive its statement lists (exit $($install.Exit))"
    $stranger = Join-Path $scratch 'install-stranger.txt'
    Write-WindowsStatement $stranger ($zipLine -replace '^[0-9a-f]{64}', ('cd' * 32))
    $install = Invoke-Plan (Join-Path $root 'scripts\release\cleanvm\updater\install-candidate.ps1') @(
        '-Vmx', 'x.vmx', '-Zip', $zip, '-Statement', $stranger, '-Snapshot', 'a-installed', '-VmrunPath', $stub, '-WhatIf')
    Check ($install.Exit -ne 0 -and $install.Text -match 'the archive is not the one .* lists' -and $install.Text -notmatch 'revertToSnapshot') `
        "an archive its statement does not list is refused before the guest is planned (exit $($install.Exit))"

    # ── update_and_restart_are_shift_tab ──────────────────────────────────────
    $keys = [IO.File]::ReadAllText((Join-Path $root 'scripts\release\cleanvm\updater\guest\keys.ps1'))
    foreach ($verb in 'update', 'restart') {
        $line = [regex]::Match($keys, "(?m)^\s*'\^$verb\`$'.*$").Value
        Check ($line -match "'chord', '-ProcId', `"\`$w`", '-Mods', 's', '-Name', 'Tab'" -and $line -match "'-Name', 'Enter'") `
            "keys.ps1 presses $verb as Shift+Tab, Enter"
    }

    # ── every_guest_script_carries_a_bom ──────────────────────────────────────
    foreach ($rel in @('scripts\release\cleanvm\updater\guest\watch.ps1', 'scripts\release\cleanvm\updater\guest\waits.ps1',
            'scripts\release\cleanvm\updater\guest\keys.ps1',
            'scripts\release\cleanvm\updater\guest\collect.ps1', 'scripts\dev\ui-probe.ps1',
            'scripts\release\release-manifest.ps1', 'scripts\release\signer-names.ps1', 'scripts\release\tray-place.ps1',
            'scripts\release\smoke.ps1', 'scripts\release\cleanvm\in-guest.ps1')) {
        $head = [IO.File]::ReadAllBytes((Join-Path $root $rel))
        Check ($head.Length -ge 3 -and $head[0] -eq 0xEF -and $head[1] -eq 0xBB -and $head[2] -eq 0xBF) "$rel starts with a UTF-8 byte-order mark"
    }

    # ── the_kill_waits_on_the_handle_within_its_bound ─────────────────────────
    . (Join-Path $root 'scripts\release\cleanvm\updater\guest\waits.ps1')
    Check ($KillWithinMs -eq 2000) "the kill's bound is the product's CHILD_EXIT_BUDGET, 2 s ($KillWithinMs ms)"
    # A sleeping pwsh of this case's own, with no window; every one is ended here on its handle.
    $sleepers = [System.Collections.Generic.List[Diagnostics.Process]]::new()
    function Start-Sleeper {
        $info = [Diagnostics.ProcessStartInfo]::new($pwsh)
        foreach ($a in '-NoProfile', '-NonInteractive', '-Command', 'Start-Sleep -Seconds 600') { $info.ArgumentList.Add($a) }
        $info.UseShellExecute = $false
        $info.CreateNoWindow = $true
        $p = [Diagnostics.Process]::Start($info)
        $sleepers.Add($p)
        return $p
    }
    try {
        $killed = Start-Sleeper
        $ended = Stop-Within -Process $killed -Kill { param($x) $x.Kill() }
        Check ($ended -and $killed.HasExited) "a killed process is waited for on its handle and has exited (pid $($killed.Id))"

        $stuck = Start-Sleeper
        $ended = Stop-Within -Process $stuck -Kill { param($x) } -WithinMs 300
        Check (-not $ended -and -not $stuck.HasExited) "a process still running at the bound answers false (pid $($stuck.Id))"
    }
    finally {
        foreach ($p in $sleepers) {
            if (-not $p.HasExited) { $p.Kill(); [void]$p.WaitForExit(5000) }
            Check $p.HasExited "this case's sleeper pid $($p.Id) is ended"
            $p.Dispose()
        }
    }

    # ── the_w4_wait_fails_at_its_bound ────────────────────────────────────────
    Check ($W4RunWithinMs -eq 90000) "W4's bound is old_within 60 s + 30 s ($W4RunWithinMs ms)"
    $noValue = [pscustomobject]@{}
    $noValue | Add-Member -MemberType ScriptMethod -Name GetValueNames -Value { @('OneDrive', 'SecurityHealth') }
    $w4 = Wait-RunValue -RunKey $noValue -EntrySig { '638000000000000000:812:637999999999999999' } -WithinMs 300
    Check ($w4.Outcome -eq 'bound' -and $w4.ElapsedMs -ge 300) "no Run value: the W4 wait ends at its bound ($($w4.Outcome) after $($w4.ElapsedMs) ms)"
    Check ($w4.Seen -eq 'run=[] journal entry 638000000000000000:812:637999999999999999') "the W4 wait says what it last saw ($($w4.Seen))"
    $withValue = [pscustomobject]@{}
    $withValue | Add-Member -MemberType ScriptMethod -Name GetValueNames -Value { @('OneDrive', 'FolioUpdate-0123abcd') }
    $w4 = Wait-RunValue -RunKey $withValue -EntrySig { 'x' } -WithinMs 300
    Check ($w4.Outcome -eq 'held' -and $w4.Seen -eq 'run=[FolioUpdate-0123abcd]') "a FolioUpdate-* value holds W4 ($($w4.Outcome): $($w4.Seen))"
    $script:entries = 0
    $w4 = Wait-RunValue -RunKey $noValue -EntrySig { $script:entries++; "sig$([Math]::Min($script:entries, 2))" } -WithinMs 30000
    Check ($w4.Outcome -eq 'gone' -and $w4.Seen -eq 'run=[] journal entry sig1 -> sig2') "a journal entry that changes with no Run value ends W4's wait ($($w4.Outcome): $($w4.Seen))"
    $refused = $false
    try { [void](Wait-Fact -Look { @{ Holds = $true } } -WithinMs 10 -PauseMs 251) } catch { $refused = $true }
    Check $refused 'a fact wait refuses a pause over 250 ms'
    Check ($SpinWithinMs -eq 180000) "the millisecond rows' bound is 170 s of product bounds + 10 s ($SpinWithinMs ms)"

    # ── the_mac_capture_refuses_without_a_window ──────────────────────────────
    # Git for Windows' bash, never WSL's bash.exe: `git --exec-path` is <git>/<mingw64>/libexec/git-core
    # whichever git.exe answers, and the bash is <git>/bin/bash.exe. Elsewhere the system's.
    $bash = if ($IsWindows) { Join-Path ((& git --exec-path) | Split-Path -Parent | Split-Path -Parent | Split-Path -Parent) 'bin\bash.exe' } else { '/bin/bash' }
    Check (Test-Path -LiteralPath $bash) "a bash to run row.sh with ($bash)"
    function ConvertTo-Posix([string] $path) {
        if (-not $IsWindows) { return $path }
        return '/' + $path.Substring(0, 1).ToLowerInvariant() + $path.Substring(2).Replace('\', '/')
    }
    $stubs = Join-Path $scratch 'mac-stubs'
    [IO.Directory]::CreateDirectory($stubs) | Out-Null
    $called = Join-Path $scratch 'screencapture-called.txt'
    [IO.File]::WriteAllText((Join-Path $stubs 'osascript'), "#!/bin/sh`nprintf '%s\n' `"`$STUB_WINDOWS`"`n")
    [IO.File]::WriteAllText((Join-Path $stubs 'ps'), "#!/bin/sh`nprintf '%s\n' 101 202`n")
    [IO.File]::WriteAllText((Join-Path $stubs 'screencapture'), "#!/bin/sh`necho `"`$*`" >> '$(ConvertTo-Posix $called)'`n")
    $rowSh = Join-Path $root 'scripts\release\cleanvm\updater\mac\row.sh'
    function Invoke-DryCapture([string] $windows) {
        $env:STUB_WINDOWS = $windows
        try {
            $said = & $bash -c 'PATH="$1:$PATH"; export PATH; bash "$2" --capture-dry-run NoSuchApp' _ (ConvertTo-Posix $stubs) (ConvertTo-Posix $rowSh) 2>&1 | Out-String
            return @{ Exit = $LASTEXITCODE; Text = $said.Trim() }
        }
        finally { Remove-Item Env:STUB_WINDOWS }
    }
    $none = Invoke-DryCapture '43 '
    Check ($none.Exit -eq 1 -and $none.Text -eq 'screenshot dry-run.png REFUSED: no on-screen NoSuchApp window of pids [101 202] among 43 windows; nothing captured') `
        "no window of the name: the capture refuses (exit $($none.Exit): $($none.Text))"
    $unread = Invoke-DryCapture ''
    Check ($unread.Exit -eq 1 -and $unread.Text -match 'REFUSED: the window list could not be read') "an unreadable window list: the capture refuses (exit $($unread.Exit): $($unread.Text))"
    $found = Invoke-DryCapture '43 812'
    Check ($found.Exit -eq 0 -and $found.Text -eq 'dry run: window 812 of NoSuchApp found among 43 windows; nothing captured') "a window found is named, not captured (exit $($found.Exit): $($found.Text))"
    Check (-not (Test-Path -LiteralPath $called)) 'the dry run never runs screencapture'

    # A capture that is not dry: screencapture stubbed to fail after a partial write, to write an
    # empty file, or to write an image. No file may be left when the log says nothing was captured.
    [IO.File]::WriteAllText((Join-Path $stubs 'screencapture'), (@(
                '#!/bin/sh', "echo `"`$*`" >> '$(ConvertTo-Posix $called)'", 'for a; do out=$a; done',
                'case "$STUB_SHOT" in', "  fail) printf 'PN' > `"`$out`"; exit 1 ;;", '  empty) : > "$out" ;;',
                "  ok) printf 'PNG-bytes' > `"`$out`" ;;", 'esac') -join "`n") + "`n")
    function Invoke-WindowCapture([string] $shot, [string] $png) {
        $env:STUB_WINDOWS = '43 812'; $env:STUB_SHOT = $shot
        try {
            $said = & $bash -c 'PATH="$1:$PATH"; export PATH; bash "$2" --capture-window "$3" Folio 101' _ (ConvertTo-Posix $stubs) (ConvertTo-Posix $rowSh) (ConvertTo-Posix $png) 2>&1 | Out-String
            return @{ Exit = $LASTEXITCODE; Text = $said.Trim() }
        }
        finally { Remove-Item Env:STUB_WINDOWS, Env:STUB_SHOT }
    }
    foreach ($shot in 'fail', 'empty') {
        $png = Join-Path $scratch "shot-$shot.png"
        $r = Invoke-WindowCapture $shot $png
        Check ($r.Exit -eq 1 -and $r.Text -eq "screenshot shot-$shot.png FAILED: screencapture -l 812 wrote no image; nothing captured" -and -not (Test-Path -LiteralPath $png)) `
            "screencapture that $(if ($shot -eq 'fail') { 'fails after a partial write' } else { 'writes an empty file' }): no file is left (exit $($r.Exit): $($r.Text))"
    }
    $png = Join-Path $scratch 'shot-ok.png'
    $r = Invoke-WindowCapture 'ok' $png
    Check ($r.Exit -eq 0 -and $r.Text -eq 'screenshot shot-ok.png (window 812)' -and (Test-Path -LiteralPath $png)) "an image written is kept (exit $($r.Exit): $($r.Text))"
    $args812 = @(Get-Content -LiteralPath $called)
    Check ($args812.Count -eq 3 -and @($args812 | Where-Object { $_ -notmatch '^-x -o -l 812 ' }).Count -eq 0) "screencapture is only ever asked for window 812 ($($args812 -join ' | '))"

    # ── the_mac_feed_is_the_statement_its_signature_and_the_image ─────────────
    $setupSh = Join-Path $root 'scripts\release\cleanvm\updater\mac\setup.sh'
    $macRehearsal = Join-Path $scratch 'mac-rehearsal'
    $macInputs = Join-Path $scratch 'mac-inputs'
    [IO.Directory]::CreateDirectory($macInputs) | Out-Null
    $macIn = Join-Path $macRehearsal 'in'
    [IO.Directory]::CreateDirectory($macIn) | Out-Null
    $dmgName = 'Folio-0.4.1010-macos-arm64.dmg'
    $dmg = Join-Path $macInputs $dmgName
    [IO.File]::WriteAllBytes($dmg, [byte[]](1..200))
    $dmgSha = (Get-FileHash -LiteralPath $dmg -Algorithm SHA256).Hash.ToLowerInvariant()
    $otherSha = 'ab' * 32
    function Write-MacStatement([string] $path, [string[]] $assetLines, [string] $stated = '0.4.1010') {
        $text = (@('folio-release-statement 1', 'product folio', "version $stated", "tag v$stated-preview",
                'date 2026-11-18', 'key 0123456789abcdef', 'min_from 0.4.6', 'authenticode false', 'retires 0',
                "assets $(1 + $assetLines.Count)", "$otherSha 10 windows-x64 folio-$stated-windows-x64-unsigned.zip") +
            $assetLines + @('members windows-x64 1', "$otherSha 10 folio.exe")) -join "`n"
        [IO.File]::WriteAllText($path, "$text`n", (New-Object Text.UTF8Encoding $false))
    }
    $macSig = Join-Path $macInputs 'statement.sig'
    [IO.File]::WriteAllBytes($macSig, [byte[]]::new(64))
    # The statement and the signature are scp'd to <folder>/in/ under the names
    # the updater fetches; -Anywhere passes them from where they were written.
    function Invoke-MacFeed([string] $statementPath, [switch] $Anywhere, [string] $image = $dmg) {
        $statementIn = Join-Path $macIn 'RELEASE-STATEMENT.txt'
        $signatureIn = Join-Path $macIn 'RELEASE-STATEMENT.txt.sig'
        [IO.File]::Copy($statementPath, $statementIn, $true)
        [IO.File]::Copy($macSig, $signatureIn, $true)
        if ($Anywhere) { $statementIn = $statementPath; $signatureIn = $macSig }
        $env:FOLIO_REHEARSAL = ConvertTo-Posix $macRehearsal
        try {
            $said = & $bash (ConvertTo-Posix $setupSh) --feed-dry-run (ConvertTo-Posix $image) (ConvertTo-Posix $statementIn) (ConvertTo-Posix $signatureIn) 2>&1 | Out-String
            return @{ Exit = $LASTEXITCODE; Text = $said.Trim() }
        }
        finally { Remove-Item Env:FOLIO_REHEARSAL }
    }
    $macStatement = Join-Path $macInputs 'statement.txt'
    Write-MacStatement $macStatement @("$dmgSha 200 macos-arm64 $dmgName")
    $served = Invoke-MacFeed $macStatement
    Check ($served.Exit -eq 0 -and $served.Text -match 'FEED DRY RUN DONE') "setup.sh serves an image its statement lists (exit $($served.Exit): $($served.Text))"
    $macFeed = Join-Path $macRehearsal 'feed'
    [string[]] $servedNames = @(Get-ChildItem -LiteralPath $macFeed -File | ForEach-Object { $_.Name })
    [Array]::Sort($servedNames, [StringComparer]::Ordinal)
    Check (($servedNames -join ',') -ceq "$dmgName,RELEASE-STATEMENT.txt,RELEASE-STATEMENT.txt.sig,releases.json") `
        "the Mac feed holds the image, the statement, its signature and releases.json only ($($servedNames -join ', '))"
    Check (([IO.File]::ReadAllText((Join-Path $macFeed 'RELEASE-STATEMENT.txt'))) -ceq [IO.File]::ReadAllText($macStatement)) 'the statement is served byte for byte'
    $macList = [IO.File]::ReadAllText((Join-Path $macFeed 'releases.json')) | ConvertFrom-Json
    $prefix = 'file://' + (ConvertTo-Posix $macRehearsal) + '/feed/'
    Check (@($macList).Count -eq 1 -and $macList[0].tag_name -ceq 'v0.4.1010-preview') "releases.json lists one release under the statement's tag ($(@($macList).tag_name -join ', '))"
    $listedAssets = @($macList[0].assets | ForEach-Object { '{0}={1}' -f $_.name, $_.size })
    Check (($listedAssets -join ',') -ceq "$dmgName=200,RELEASE-STATEMENT.txt=$((Get-Item -LiteralPath $macStatement).Length),RELEASE-STATEMENT.txt.sig=64") `
        "releases.json lists the image, the statement and the signature with their sizes ($($listedAssets -join ', '))"
    Check (@($macList[0].assets | Where-Object { $_.browser_download_url -cne ($prefix + $_.name) }).Count -eq 0) "every asset's URL is the feed folder's ($prefix)"
    $otherImage = Join-Path $macInputs 'other.txt'
    Write-MacStatement $otherImage @("$otherSha 200 macos-arm64 $dmgName")
    $refused = Invoke-MacFeed $otherImage
    Check ($refused.Exit -ne 0 -and $refused.Text -match "SETUP STOPPED: B's image is not the one the statement lists") `
        "an image whose digest is not the statement's is refused (exit $($refused.Exit): $($refused.Text))"
    $windowsOnly = Join-Path $macInputs 'windows-only.txt'
    Write-MacStatement $windowsOnly @()
    $refused = Invoke-MacFeed $windowsOnly
    Check ($refused.Exit -ne 0 -and $refused.Text -match 'SETUP STOPPED: the statement has no single macos-arm64 line') `
        "a statement of the Windows half alone is refused (exit $($refused.Exit): $($refused.Text))"
    $refused = Invoke-MacFeed $macStatement -Anywhere
    Check ($refused.Exit -ne 0 -and $refused.Text -match 'SETUP STOPPED: the statement and its signature are taken from .*/in/RELEASE-STATEMENT\.txt') `
        "a statement not taken from in/ is refused (exit $($refused.Exit): $($refused.Text))"
    $releaseDmg = Join-Path $macInputs 'Folio-0.4.11-macos-arm64.dmg'
    [IO.File]::WriteAllBytes($releaseDmg, [byte[]](1..200))
    $releaseStatement = Join-Path $macInputs 'release-number.txt'
    Write-MacStatement $releaseStatement @("$dmgSha 200 macos-arm64 Folio-0.4.11-macos-arm64.dmg") '0.4.11'
    $refused = Invoke-MacFeed $releaseStatement -image $releaseDmg
    Check ($refused.Exit -ne 0 -and $refused.Text -match 'SETUP STOPPED: B is 0\.4\.11, which a release may carry') `
        "a successor numbered as a release could be is refused on the Mac too (exit $($refused.Exit): $($refused.Text))"

    # ── the_host_reports_what_the_guest_saw ───────────────────────────────────
    $v = Get-RowVerdict -Cut -Marker "row=W4 phase=FAILED at=10:00:01.250`r`n" -WatchLog @()
    Check ($v.Failed -and $v.Line -eq 'marker: row=W4 phase=FAILED at=10:00:01.250') "a FAILED marker fails the row on the host ($($v.Line))"
    foreach ($phase in 'MISSED', 'NOT_REACHED') {
        $v = Get-RowVerdict -Cut -Marker "row=W5 phase=$phase at=10:00:02.000" -WatchLog @()
        Check $v.Failed "a $phase marker fails the row on the host ($($v.Line))"
    }
    $v = Get-RowVerdict -Cut -Marker $null -WatchLog @()
    Check ($v.Failed -and $v.Line -eq 'no marker came back from the guest') "a cut row with no marker fails ($($v.Line))"
    $v = Get-RowVerdict -Cut -Marker 'row=W1 phase=Allocated at=10:00:03.000' -WatchLog @('10:00:00.000 watch start row=W1')
    Check (-not $v.Failed -and $v.Line -eq 'reached Allocated') "a reached marker is ok ($($v.Line))"
    $log = @('10:00:00.000 watch start row= freeze=False', '10:02:00.000 ROW rollback FAILED: the trial pid=4242 was killed and is still running 2000 ms later')
    $v = Get-RowVerdict -WatchLog $log
    Check ($v.Failed -and $v.Line -eq 'watcher: 10:02:00.000 ROW rollback FAILED: the trial pid=4242 was killed and is still running 2000 ms later') "a live row's FAILED log line fails it on the host ($($v.Line))"
    $v = Get-RowVerdict -WatchLog @('10:00:00.000 watch start', '10:00:05.000 watch end')
    Check (-not $v.Failed) "a live row with no failure line is ok ($($v.Line))"

    # -- the_planted_rows_are_read_against_their_cells -----------------------------
    $tpl = '{"v":1,"txn":"5d5d5d5d5d5d5d5d5d5d5d5d5d5d5d5d","rescue":"C:\\folio-vm\\folio\\.folio-update\\5d5d5d5d5d5d5d5d5d5d5d5d5d5d5d5d\\rescue\\folio.exe","class":"destructive","outcome":"rolled_back","written_by":"0.4.98","body":{"layout":{"layout":"Members","old_shipped":[],"old_present":[],"new":[]},"phase":{"phase":"RolledBack"}}}'
    $want = @{
        'class' = '"class":"rehearsal_destructive"'; 'outcome' = '"outcome":"rehearsal_rolled_back"'; 'v' = '{"v":2,'
        'phase' = '"phase":"RehearsalRolledBack"'; 'layout' = '"layout":"RehearsalMembers"'; 'adapter' = '"body":{"adapter":"RehearsalOurs",'
    }
    foreach ($word in $want.Keys) {
        $j = Get-PlantedJournal -Template $tpl -Word $word
        $changed = ($j.Length - $tpl.Length)
        Check ($j.Contains($want[$word]) -and $j.Contains('"written_by":"0.4.98"') -and ($j -ne $tpl)) "the planted $word word is B's test-only word, written_by kept ($changed chars)"
        $null = $j | ConvertFrom-Json
    }
    $retiredTpl = $tpl -replace '"class":"destructive"', '"class":"terminal"' -replace '\{"phase":"RolledBack"\}', '{"phase":"Retired","outcome":"RolledBack"}'
    Check ((Get-PlantedJournal -Template $retiredTpl -Word 'retired-outcome').Contains('"outcome":"RehearsalRolledBack"')) "the planted Retired.outcome word is B's"
    $threw = $false
    try { $null = Get-PlantedJournal -Template ($tpl -replace '"destructive"', '"terminal"') -Word 'class' } catch { $threw = $true }
    Check $threw 'a template that does not carry the word is refused, never planted'

    Check ((Get-CardKind -Lines @('window pid=1 path=C:\folio-vm\folio\folio.exe size=1x1', 'An update by a newer Folio is not finished.', 'It finishes when you next sign in, or when you start Folio 0.4.98. Changes made in', 'this session are not ke pt.')) -eq 'newer-held') 'the newer card with the held sentence reads newer-held'
    Check ((Get-CardKind -Lines @('window pid=1 path=x size=1x1', 'An update by a newer FOIi0 is not finished.')) -eq 'newer') 'the newer card reads newer through the OCR misreads measured (FOIi0)'
    Check ((Get-CardKind -Lines @('window pid=1 path=x size=1x1', 'The new version did not start.', 'Previous version restored.')) -eq 'restored') 'the rollback card reads restored'
    Check ((Get-CardKind -Lines @('window none')) -eq 'no-window') 'no window reads no-window'
    Check ((Get-CardKind -Lines @('window pid=1 path=x size=1x1', 'PS C:\Users\folio>')) -eq 'none') 'a pane with no card reads none'

    function New-Evidence([string] $name, $after, [string[]] $diag, [string[]] $card) {
        $e = Join-Path $scratch $name
        [IO.Directory]::CreateDirectory((Join-Path $e 'after-start1\shots')) | Out-Null
        [IO.Directory]::CreateDirectory((Join-Path $e 'after-start2')) | Out-Null
        [IO.File]::WriteAllText((Join-Path $e 'planted-journal.json'), $tpl)
        if ($null -ne $after) { [IO.File]::WriteAllText((Join-Path $e 'after-start2\journal.json'), $after) }
        [IO.File]::WriteAllLines((Join-Path $e 'after-start2\diagnostics.log'), $diag)
        [IO.File]::WriteAllLines((Join-Path $e 'after-start1\shots\start1-card-start1.txt'), $card)
        [IO.File]::WriteAllText((Join-Path $e 'after-start2\processes.txt'), '42 parent=1 C:\folio-vm\folio\folio.exe :: folio.exe')
        return $e
    }
    $installed = 'window pid=42 path=C:\folio-vm\folio\folio.exe size=800x600'
    $rescueWin = 'window pid=43 path=C:\folio-vm\folio\.folio-update\5d5d5d5d5d5d5d5d5d5d5d5d5d5d5d5d\rescue\folio.exe size=800x600'
    $heldLine = '10:00:01 BT_UPDATE_START transaction 5d5d is unfinished and its rescue build C:\x (os error 2) could not be started; Folio starts with its writes held, and nothing this session changes is kept'
    $heldCell = @{ Journal = 'kept'; Card = 'newer-held'; Window = 'installed'; Lines = @('could not be started; Folio starts with its writes held') }
    $newerHeld = @($installed, 'An update by a newer Folio is not finished.', 'Changes made in this session are not kept.')
    $v = Get-PlantedVerdict -Expect $heldCell -Evidence (New-Evidence 'held-ok' $tpl @($heldLine) $newerHeld)
    Check (-not $v.Failed) "a held cell with the journal kept, its card and its line passes ($($v.Line))"
    $fromStderr = New-Evidence 'held-stderr' $tpl @('10:00:00 run started') $newerHeld
    [IO.File]::WriteAllLines((Join-Path $fromStderr 'after-start2\updater-stderr-start1.txt'), @($heldLine))
    $v = Get-PlantedVerdict -Expect $heldCell -Evidence $fromStderr
    Check (-not $v.Failed) "a start's line read from its standard error counts ($($v.Line))"
    $v = Get-PlantedVerdict -Expect $heldCell -Evidence (New-Evidence 'held-rewritten' ($tpl -replace '0.4.98', '0.4.97') @($heldLine) $newerHeld)
    Check ($v.Failed -and $v.Cells['Journal'].Got -eq 'rewritten') "a journal rewritten in one byte, same length, is not kept ($($v.Line))"
    $v = Get-PlantedVerdict -Expect $heldCell -Evidence (New-Evidence 'held-plain' $tpl @('10:00:01 BT_UPDATE_START x is left as it is: y') @($installed, 'PS C:\>'))
    Check ($v.Failed -and -not $v.Cells['Card'].Ok -and -not $v.Cells['Line /could not be started; Folio starts with its writes held/'].Ok) "a plain start with no card fails the held cell on its card and its line ($($v.Line))"
    $settled = @{ Journal = 'settled'; Card = 'restored'; Window = 'installed'; Lines = @('BT_UPDATE_RECOVER .*recovery ended RolledBack') }
    $v = Get-PlantedVerdict -Expect $settled -Evidence (New-Evidence 'settled' $null @('10:00:02 BT_UPDATE_RECOVER transaction 5d5d; recovery ended RolledBack; x') @($installed, 'Previous version restored.'))
    Check (-not $v.Failed) "a journal settled by the rescue with its card passes ($($v.Line))"
    $failedPlant = New-Evidence 'plant-failed' $tpl @($heldLine) $newerHeld
    [IO.File]::WriteAllLines((Join-Path $failedPlant 'after-start1\updater-plant-x.txt'), @('00:00:01 placed a', '00:00:02 PLANT FAILED: no rescue'))
    $v = Get-PlantedVerdict -Expect $heldCell -Evidence $failedPlant
    Check ($v.Failed -and $v.Cells['Planted'].Got -match 'PLANT FAILED: no rescue') "a row whose plant failed fails, whatever its other cells say ($($v.Line))"
    # A live row's cells are read from its own collections (RW-receipt-v2: `t240`, `then`).
    $live = Join-Path $scratch 'live'
    [IO.Directory]::CreateDirectory((Join-Path $live 't240\shots')) | Out-Null
    [IO.Directory]::CreateDirectory((Join-Path $live 'then')) | Out-Null
    [IO.File]::WriteAllLines((Join-Path $live 't240\shots\RW-receipt-v2-card-start1.txt'), @($installed, 'The new version did not start.', 'Previous version restored.'))
    [IO.File]::WriteAllLines((Join-Path $live 'then\diagnostics.log'), @('BT_UPDATE_APPLY the receipt: version 2 is not one this build reads', 'BT_UPDATE_APPLY transaction x wrote [Armed, Moving, Trial, RollbackIntent, RolledBack, Retired]'))
    $receiptRow = (Get-UpdaterRows)['RW-receipt-v2']
    Check ($receiptRow.Answer -and -not $receiptRow.Cut) 'the receipt v2 row is a live row that answers the first run'
    $v = Get-PlantedVerdict -Expect $receiptRow.Expect -Evidence $live -FirstCollection 't240' -LastCollection 'then'
    Check (-not $v.Failed) "a live row's cells read from t240 and then pass ($($v.Line))"
    $v = Get-PlantedVerdict -Expect $receiptRow.Expect -Evidence $live
    Check ($v.Failed) "the same evidence read from after-start1/after-start2 finds nothing ($($v.Line))"
    $aside = @{ Journal = 'kept'; Card = 'newer'; Window = 'rescue' }
    $v = Get-PlantedVerdict -Expect $aside -Evidence (New-Evidence 'aside' $tpl @() @($rescueWin, 'PS C:\>'))
    Check ($v.Failed -and $v.Cells['Window'].Ok -and $v.Cells['Card'].Got -eq 'none') "the rescue copy's window with no card fails the card cell only ($($v.Line))"

    $guardE = Join-Path $scratch 'guard'
    foreach ($c in 'after-logon', 'after-start1', 'after-start2') { [IO.Directory]::CreateDirectory((Join-Path $guardE $c)) | Out-Null }
    [IO.File]::WriteAllText((Join-Path $guardE 'after-logon\journal.json'), $tpl)
    [IO.File]::WriteAllLines((Join-Path $guardE 'after-logon\diagnostics.log'), @('a'))
    [IO.File]::WriteAllText((Join-Path $guardE 'after-start1\journal.json'), $tpl)
    [IO.File]::WriteAllLines((Join-Path $guardE 'after-start1\diagnostics.log'), @('a', 'b'))
    [IO.File]::WriteAllLines((Join-Path $guardE 'after-start2\diagnostics.log'), @('a', 'b', 'c BT_UPDATE_START retired'))
    [IO.File]::WriteAllText((Join-Path $guardE 'after-start2\processes.txt'), '42 parent=1 C:\folio-vm\folio\folio.exe :: folio.exe')
    $v = Get-PlantedVerdict -Expect @{ JournalGuard = $true; Window = 'any' } -Evidence $guardE
    Check ($v.Failed -and $v.Cells['JournalGuard'].Got -match 'after-start2: the journal went away') "a destructive journal gone with no rescue's line breaks the guard ($($v.Line))"
    [IO.File]::WriteAllLines((Join-Path $guardE 'after-start2\diagnostics.log'), @('a', 'b', 'c BT_UPDATE_RECOVER transaction 5d5d; recovery ended RolledBack; x'))
    $v = Get-PlantedVerdict -Expect @{ JournalGuard = $true; Window = 'any' } -Evidence $guardE
    Check (-not $v.Failed) "a journal a rescue settled in that interval keeps the guard ($($v.Line))"
    [IO.File]::WriteAllText((Join-Path $guardE 'after-logon\journal.json'), ($tpl -replace '"destructive"', '"deferred"'))
    [IO.File]::WriteAllText((Join-Path $guardE 'after-start1\journal.json'), ($tpl -replace '"destructive"', '"preparing"'))
    [IO.File]::WriteAllLines((Join-Path $guardE 'after-start2\diagnostics.log'), @('a', 'b', 'c'))
    $v = Get-PlantedVerdict -Expect @{ JournalGuard = $true; Window = 'any' } -Evidence $guardE
    Check (-not $v.Failed) "a preparing or deferred journal A discards keeps the guard (A1) ($($v.Line))"
}
finally {
    Remove-Item -LiteralPath $scratch -Recurse -Force -ErrorAction SilentlyContinue
}

Write-Host ''
if ($failures.Count -gt 0) {
    Write-Host "$($failures.Count) check(s) failed"
    exit 1
}
Write-Host 'the clean-VM scripts copy what they load and plan the rows they name'
