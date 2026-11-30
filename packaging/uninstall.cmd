@echo off
setlocal
rem One press: one question, then the uninstaller, which removes what Folio set
rem up outside this folder, and then this folder's Folio files once this window
rem has closed. The uninstaller's lines are in the language Folio is set to; this
rem script's own lines are printed in English, then in Chinese. The Chinese is
rem UTF-8, so the console reads this file as UTF-8 (code page 65001) from here
rem on, and the code page it had is put back before the script ends.
rem Its lines end in CRLF and it has no byte-order mark: cmd.exe reads a batch
rem file by CRLF lines, and would read a mark as part of the first command.
rem chcp is given nothing to read (<nul): it shares this script's input, and
rem reads what a file handed to the script holds, which would take the answer
rem before the question is asked.
rem The uninstaller answers 2 while a Folio runs, and 3 when whatever started
rem this script holds what it starts so that nothing could remove the program
rem files after it (a job that lets no child leave and ends its processes as
rem it closes, counts them, or is waited for from outside); neither changes
rem anything.
for /f "tokens=*" %%a in ('chcp ^<nul') do for %%b in (%%a) do set "codepage=%%b"
set "codepage=%codepage:.=%"
chcp 65001 >nul <nul
echo Keep settings and data? [Y/n]
set "answer="
set /p "answer=保留设置和数据？[Y/n] "
if defined answer set "answer=%answer:"=%"
set "remove="
if /i "%answer%"=="n" set "remove=--remove-data"
if /i "%answer%"=="no" set "remove=--remove-data"
"%~dp0folio.exe" --uninstall %remove%
set "door=%errorlevel%"
if "%door%"=="2" (
    echo Folio is running. Quit Folio, then run uninstall.cmd again.
    echo Folio 正在运行。退出 Folio 后重新运行 uninstall.cmd。
)
if "%door%"=="3" (
    echo Run uninstall.cmd from File Explorer, or from a console window opened from the Start menu.
    echo 请从文件资源管理器运行 uninstall.cmd，或从开始菜单打开的控制台窗口中运行。
)
if "%door%"=="0" (
    echo Removal continues after this window closes.
    echo 关闭此窗口后继续移除。
)
pause
chcp %codepage% >nul <nul
exit /b %door%
