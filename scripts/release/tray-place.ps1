<#
.SYNOPSIS
    Where the shell says a notification-area icon is, read out of its answer to
    `Shell_NotifyIconGetRect`. Dot-sourced by `smoke.ps1` (check 6: the icon
    stands while the run is put away, and leaves with the run); it runs nothing
    on its own.

.DESCRIPTION
    Moved out of `smoke.ps1` so that its self-test (`smoke-tests.ps1`) can ask
    it every answer without a Folio to start (0.4.11 plan row 6,
    T-SMOKE-CHECK6-TRAY-OVERFLOW). It is copied into the clean guest beside
    `smoke.ps1`, so it is read by Windows PowerShell 5.1 there: it carries a
    UTF-8 byte-order mark and speaks that dialect.
#>

Set-StrictMode -Version Latest

function Get-TrayIconPlace {
    <#
    .SYNOPSIS
        The place one icon is in, from the shell's answer about it: `shown`,
        `overflow` or `absent`, with the answer itself as eight hex digits for
        the line that reports it.

    .DESCRIPTION
        **Two answers mean the shell holds the icon, and they are not the same
        place.** `S_OK` (0) is an icon on the taskbar. `S_FALSE` (1) is an icon
        the shell holds in the overflow area, with the overflow chevron's
        rectangle as its place: that is what Windows 10's default notification
        area answers for a new icon (`EnableAutoTray` unset), and the same build
        answers 0 once `EnableAutoTray=0` shows every icon (0.4.10 gate G1,
        `RC-0410-G1-G5-G6.md` note G1-a). Counting only 0 as present failed the
        smoke on every Windows 10 guest whose icon was fine.

        **Every other answer is no icon.** An icon the shell does not hold is
        answered with a failure (`E_FAIL`, 0x80004005, after the run that put
        it up has exited); a success code other than those two is not one the
        shell documents for this call, and the check reports it rather than
        reading a place into it.
    #>
    param([Parameter(Mandatory)] [int] $Answer)

    $place = switch ($Answer) {
        0 { 'shown' }
        1 { 'overflow' }
        default { 'absent' }
    }
    return [pscustomobject]@{
        Place  = $place
        Answer = '0x{0:X8}' -f $Answer
    }
}
