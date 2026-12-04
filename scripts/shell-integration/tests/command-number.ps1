# The command number `folio.ps1` gives each command (C1, the session-identity note's §2.6),
# measured rather than remembered.
#
# Each command a person runs is numbered from 1, before it runs, twice: on its `133;C`, as the
# `folio=` option, and in its own environment as `FOLIO_COMMAND`, which an agent the command starts
# and that agent's hooks inherit. Folio places a hook line in the command whose mark carries the
# line's number. A line that runs nothing — empty, whitespace, a comment — opens no region and takes
# no number, so the numbers on the marks are the numbers the commands saw.
#
# The session is driven as `exit-status.ps1` drives it: a real PowerShell, the integration
# installed, and the wrapper's inner read-line replaced by a queue of the case's lines.
#
#     pwsh -NoProfile -File scripts/shell-integration/tests/command-number.ps1
#     pwsh -NoProfile -File scripts/shell-integration/tests/command-number.ps1 -PowerShellHost powershell.exe

param(
    [string]$PowerShellHost = 'pwsh',
    [string]$Script = (Join-Path $PSScriptRoot '..\folio.ps1')
)

$ErrorActionPreference = 'Stop'
$Script = (Resolve-Path -LiteralPath $Script).Path
$work = Join-Path ([System.IO.Path]::GetTempPath()) ('folio-command-number-' + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $work | Out-Null

$stub = Join-Path $work 'stub-prompt.ps1'
Set-Content -LiteralPath $stub -Value "function global:prompt { 'P> ' }" -Encoding ascii

# What a command sees of its own number: a child process, as an agent is, reading its inherited
# environment.
$seen = 'cmd /c "echo SEEN[%FOLIO_COMMAND%]"'
if ($PowerShellHost -ne 'powershell.exe' -and -not $IsWindows) {
    $seen = 'sh -c ''printf "SEEN[%s]\n" "$FOLIO_COMMAND"'''
}
$lines = @($seen, '', '   ', '# nothing here', $seen, 'Get-Date | Out-Null', $seen)

$queue = Join-Path $work 'queue.ps1'
$body = @('$Global:__q = New-Object System.Collections.Queue')
foreach ($line in $lines) {
    $body += '$Global:__q.Enqueue(' + "'" + ($line -replace "'", "''") + "')"
}
$body += '$Global:__FolioShellIntegration.OriginalReadLine = { if ($Global:__q.Count) { $Global:__q.Dequeue() } else { $null } }'
Set-Content -LiteralPath $queue -Value ($body -join [Environment]::NewLine) -Encoding ascii

# The pane's environment carries no number of its own: a Folio started from a Folio pane takes
# `FOLIO_COMMAND` off every child it spawns, and this session stands for such a child.
$setup = @(
    'Remove-Item -LiteralPath Env:FOLIO_COMMAND -ErrorAction SilentlyContinue',
    ". '$stub'",
    ". '$Script'",
    ". '$queue'",
    "'<<<CASE>>>'")

$psi = [System.Diagnostics.ProcessStartInfo]::new()
$psi.FileName = (Get-Command $PowerShellHost).Source
$psi.Arguments = '-NoProfile -NoLogo'
$psi.RedirectStandardInput = $true
$psi.RedirectStandardOutput = $true
$psi.RedirectStandardError = $true
$psi.UseShellExecute = $false
$psi.EnvironmentVariables['TERM_PROGRAM'] = 'Folio'
$process = [System.Diagnostics.Process]::Start($psi)
$stdout = $process.StandardOutput.ReadToEndAsync()
$stderr = $process.StandardError.ReadToEndAsync()
$process.StandardInput.Write(($setup -join [Environment]::NewLine) + [Environment]::NewLine)
$process.StandardInput.Close()
if (-not $process.WaitForExit(60000)) {
    $process.Kill()
    $process.WaitForExit()
    throw 'the session never reached the end of its input'
}
$text = $stdout.Result
$index = $text.IndexOf('<<<CASE>>>')
if ($index -ge 0) { $text = $text.Substring($index) }
Remove-Item -LiteralPath $work -Recurse -Force

$marks = @([regex]::Matches($text, "\]133;C([^\a]*)\a") | ForEach-Object { $_.Groups[1].Value })
$saw = @([regex]::Matches($text, 'SEEN\[(\d*)\]') | ForEach-Object { $_.Groups[1].Value })

$failures = @()
$wantMarks = ';folio=1,;folio=2,;folio=3,;folio=4'
if (($marks -join ',') -ne $wantMarks) {
    $failures += "the 133;C marks: expected [$wantMarks], got [$($marks -join ',')]"
}
$wantSeen = '1,2,4'
if (($saw -join ',') -ne $wantSeen) {
    $failures += "the numbers the commands saw: expected [$wantSeen], got [$($saw -join ',')]"
}

if ($failures.Count -gt 0) {
    throw ('folio.ps1 numbers its commands wrongly:' + [Environment]::NewLine +
        ($failures -join [Environment]::NewLine) + [Environment]::NewLine +
        'stderr: ' + $stderr.Result)
}
Write-Host 'Each command is numbered once, from 1, on its mark and in its environment.'
