> 本版本 GitHub Release 正文的中文版。

<!-- PLACEHOLDER for the Chinese writer (0.4.11 run-book P4): replace this whole file with the
     Chinese note, in the shape of release-note-v0.4.10-preview.zh-CN.md, translating
     release-note-v0.4.11-preview.md line by line. Keep the <!--U--> / <!--S--> markers on the
     same blocks as the English file until M1 decides the signing variant. -->

# Folio 0.4.11

## Lines to translate

1. The two download lines (U: the `-unsigned` zip; S: the plain zip) and the line linking the
   English note: from release-note-v0.4.10-preview.zh-CN.md, version and tag changed to 0.4.11.
2. The lead: "Folio 0.4.10 updates itself to this version from About. It is the first update a
   Folio checks with Folio's own release key, on Windows and on macOS." and the U line "The
   Windows version is not signed, as 0.4.10 was not; ...".
3. Highlights: all five bullets (new sentences, no Chinese yet).
4. Changes: every line below has its Chinese in CHANGELOG.md's zh comment; take it as written:

   ### 改动 (Changed)
   - 安装说明现在写明 Scoop 添加 Folio 的 bucket 需要 git，没有 git 时先运行 `scoop install git`。

   ### 修复 (Fixed)
   - 在 macOS 上，Cmd+H 隐藏 Folio，Option+Cmd+H 隐藏其他应用；Folio 菜单中的「隐藏 Folio」和「隐藏其他」现在标出了这两个快捷键。
   - 设置页面列表中「关于」旁的更新标记现在位于该项右端附近，不再压在高亮底色的圆角上。设置 > 关于 > 版本中的「改了什么」链接在指针悬停时显示下划线；键盘焦点框是贴合文字的小框。
   - 在 macOS 上使用 Homebrew 7.0.10 及以后版本时，`brew uninstall --zap folio` 现在也会移除更新在应用旁留下的隐藏文件夹 `.Folio.app.folio-update`；以前，该文件夹会留在应用原来的位置旁。
   - 更新在准备就绪前停止时，`diagnostics.log` 现在会用一行说明原因，指出让它停止的检查，例如新版本的代码签名；以前，多数情况下只有卡片显示更新已停止。
   - 更新到这一版并确认保留之后，手动启动或用 `/resume` 重新进入的 agent 会立即被记录，因此即使第一轮对话还没有结束，重启后也能恢复；Codex 会询问一次是否允许 Folio 新增的钩子。
   - 在 Windows 上，由另一个程序启动、且该程序会把它启动的进程留在身边不放（例如 PowerShell 的 `Start-Process -Wait`）时，`uninstall.cmd` 现在也会移除 Folio 的程序文件；以前，它移除了代理钩子、PowerShell 配置文件中的那一行和登录启动项后就停下，程序文件留在原处。如果程序文件无法在该程序之后移除，卸载程序现在不做任何更改，并提示从文件资源管理器或从开始菜单打开的控制台窗口运行 `uninstall.cmd`。
   - 在 macOS 上，开启「关闭后继续运行」时关闭全屏的窗口，现在会先退出全屏再隐藏窗口；以前会留下一个空白的黑色全屏空间。
   - 在 macOS 上，窗口关闭而 Folio 继续运行时，shell 和 agent 连续 10 秒没有任何输出后，macOS 现在可以用 App 小憩为 Folio 降低速度；以前，只要还有命令在运行，即使它没有任何输出，Folio 也会一直全速运行。
   - 在 macOS 上，窗口关闭而 Folio 继续运行时，若你已切换到其他应用，agent 结束一个回合后程序坞图标现在会跳动，与设置 > Agent >「回合结束提醒」所述一致，不再显示桌面通知；单击程序坞图标会重新显示窗口，并停在该 agent 的窗格上。若 Folio 仍是最前面的应用，则照旧显示通知。

5. Known issues: carried from release-note-v0.4.10-preview.zh-CN.md's 已知问题, minus the
   Homebrew zap item (fixed in this version), with three edits to mirror the English: the 0.4.8
   item's last sentence reads "from 0.4.10 on" (not "from this version on"); the 0.4.6 macOS item
   names 0.4.11; the S variant has its own 0.4.7/0.4.6 line and Smart App Control line (new).
6. Install notes: from the 0.4.10 Chinese note with the version changed, plus the Scoop sentence
   (Scoop needs git for a bucket; `scoop install git` first) and, for S, the signed paragraph.
7. The full-changelog line: anchor #0411-preview--<DATE>, compare v0.4.10-preview...v0.4.11-preview.
