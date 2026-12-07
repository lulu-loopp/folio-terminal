# Changelog

All notable changes to Folio are recorded here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow
[Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## Unreleased

Nothing yet.

## 0.5.0-preview — 2026-12-07

### Added

- A web page can now open in a browser profile of its own. The ⌄ menu of a web pane has Open in profile ▸, which shows the profile the page is on and lists Folio, Blank, each named profile and New profile…. A named profile keeps its own sign-ins and cookies, apart from Folio's pages and from every other profile, and two pages on one named profile share them. A Blank starts signed out, and its folder is deleted when its pane closes. <!-- zh: 网页现在可以在单独的浏览器档案中打开。网页窗格的 ⌄ 菜单中有「用浏览器档案打开 ▸」，它显示页面当前所在的档案，并列出 Folio、Blank、各个命名档案和「新建档案…」。命名档案有自己的登录状态和 cookie，与 Folio 的页面和其他档案都分开；同一命名档案上的两个页面共用它们。Blank 打开时未登录任何网站，窗格关闭时它的文件夹会被删除。 -->
- Settings > Connectors > Browser profiles lists the named profiles, each with Rename…, Delete and two switches, Ask before acting and Social sites; turning Social sites on turns Ask before acting on with it. A profile is not deleted while a page or browser of it is still open, and its line says so; once nothing uses it, Delete removes the profile and its folder. <!-- zh: 设置 > 连接器 >「浏览器档案」列出各个命名档案，每个都有「重命名…」「删除」和两个开关：「操作前询问」和「社交网站」；打开「社交网站」时，「操作前询问」会随之打开。档案还有页面或浏览器开着时不会被删除，它所在的行会说明这一点；不再有任何东西使用它之后，「删除」会移除档案及其文件夹。 -->
- An agent running in a Folio pane can open a browser pane of its own with `folio browser open`, and list and close its own browser panes with `folio browser list` and `folio browser close`. The pane opens on a fresh Blank profile beside the agent's pane, and the keyboard stays where it was. On Windows the agent is also told a local debugging address for that pane, so a tool such as Playwright can drive it; the address is written to no log. On macOS there is no such address, and the agent drives the pane through Folio's browser tools. Only a limited number of Blank browsers may be open at once; past it the open is refused with the reason, and no other pane is closed. <!-- zh: 在 Folio 窗格中运行的 agent 可以用 `folio browser open` 打开自己的浏览器窗格，并用 `folio browser list` 和 `folio browser close` 列出和关闭自己的浏览器窗格。窗格以一个全新的 Blank 档案在 agent 的窗格旁打开，键盘焦点留在原处。在 Windows 上，agent 还会得到该窗格的本地调试地址，Playwright 等工具可以借此操控它；这个地址不写入任何日志。macOS 上没有这种地址，agent 通过 Folio 的浏览器工具操控窗格。同时打开的 Blank 浏览器有数量上限；超过上限时，打开请求会被拒绝并说明原因，不会关闭任何其他窗格。 -->
- Closing an agent's browser pane ends its whole browser, windows the agent opened through it included, and deletes its folder within a second or two. Downloads in such a pane are cancelled, and a file that lands first is deleted. The pane is not saved: after a restart its place comes back as an empty preview pane. When the agent's run ends, the pane stays as an ordinary Blank page with no debugging address, and no agent reaches it again. <!-- zh: 关闭 agent 的浏览器窗格会结束它的整个浏览器，包括 agent 通过它打开的窗口，并在一两秒内删除它的文件夹。这种窗格中的下载会被取消，抢先下载完成的文件会被删除。这种窗格不会被保存：重启后，它的位置显示为一个空的预览窗格。agent 的运行结束后，窗格保留为一个普通的空白页，没有调试地址，任何 agent 都无法再访问它。 -->
- `folio mcp` is an MCP server that connects an agent started in a Folio pane to the Folio running it, so the agent can use Folio's tools. An agent started outside Folio sees the server connected with no tools. <!-- zh: `folio mcp` 是一个 MCP 服务器，它把在 Folio 窗格中启动的 agent 连接到运行这个窗格的 Folio，让 agent 可以使用 Folio 的工具。在 Folio 之外启动的 agent 会看到服务器已连接，但没有任何工具。 -->
- When Claude Code or Codex starts in a pane and its configuration has no Folio entry, the pane's band asks "Add Folio to Claude Code's MCP servers?" with Add and Not now. Add writes Folio's entry into `.claude.json` or `config.toml` and leaves everything else in the file as it was; Not now is not asked again for that configuration folder. Uninstalling removes only Folio's entry, listed as Claude Code MCP entry and Codex MCP entry. <!-- zh: Claude Code 或 Codex 在窗格中启动、而它的配置中没有 Folio 的条目时，窗格的横条会询问「把 Folio 加入 Claude Code 的 MCP 服务器？」，并给出「添加」和「暂不」。「添加」把 Folio 的条目写入 `.claude.json` 或 `config.toml`，文件中的其他内容保持原样；选择「暂不」后，同一配置文件夹不会再被询问。卸载时只移除 Folio 的条目，列为「Claude Code 的 MCP 条目」和「Codex 的 MCP 条目」。 -->
- Agents get Folio's pane tools. `pane_list` lists the panes of the agent's tab: each pane's kind, title and folder, whether an agent runs in it, and which one is the agent's own. `pane_read` reads a terminal pane's text, and `recent_files` lists the files the tab has mentioned or opened. `pane_open` opens a shell, agent or preview pane beside the agent's own, without moving the keyboard and without typing anything into it; a preview an agent opens is not added to your recent files. Panes of other tabs are reached only after you allow it. <!-- zh: agent 可以使用 Folio 的窗格工具。`pane_list` 列出 agent 所在标签页的窗格：每个窗格的类型、标题和文件夹，其中是否运行着 agent，以及哪一个是 agent 自己的窗格。`pane_read` 读取终端窗格中的文字，`recent_files` 列出该标签页提到过或打开过的文件。`pane_open` 在 agent 自己的窗格旁打开一个 shell、agent 或预览窗格，不移动键盘焦点，也不向其中输入任何内容；agent 打开的预览不会加入你的最近文件。其他标签页的窗格只有在你允许后才能访问。 -->
- `pane_focus` lets an agent bring one of the panes into view, and asks you every time. Nothing else an agent does through Folio's tools moves the keyboard or raises the window. <!-- zh: `pane_focus` 让 agent 把某个窗格显示出来，每次都会询问你。除此之外，agent 通过 Folio 的工具所做的任何事都不会移动键盘焦点，也不会把窗口提到最前面。 -->
- An agent can ask you a question with `card_ask`. It appears at the top of the agent's own pane, with up to four choices as buttons, or a line to type into once you click it, sent with Enter or Answer. The question never takes the keyboard by itself; Esc puts it away and Show brings it back, and a question whose agent has ended goes. <!-- zh: agent 可以用 `card_ask` 向你提问。问题出现在 agent 自己窗格的顶部，以按钮列出最多四个选项，或者给出一行输入框，单击后即可输入，按 Enter 或「回答」发送。问题从不自行占用键盘；Esc 将它收起，「显示」将它重新显示；提问的 agent 结束后，问题随之消失。 -->
- When an agent asks for something that needs your permission, a strip at the top of its own pane says what it asks, such as "Claude Code asks to read Work mail", with Allow, Deny and Always allow. For a write, ⌄ opens the whole record of what would run: its target, each of its values, and the agent's reason in the agent's own words. The strip never takes the keyboard: Esc puts it away, and "n more" counts the agent's other questions waiting. A question whose agent has ended reads No longer asked and answers nothing. <!-- zh: agent 请求需要你许可的操作时，它自己窗格顶部的横条会说明请求的内容，例如 Claude Code 请求读取「Work mail」，并给出「允许」「拒绝」和「始终允许」。如果是写入，⌄ 会展开将要执行的完整记录：目标、每一项值，以及 agent 用自己的话说明的理由。横条从不占用键盘：Esc 将它收起，「还有 n 个」是该 agent 其他正在等待的问题数。提问的 agent 结束后，问题显示「已不再询问」，不再作出任何回答。 -->
- Always allow is recorded in `grants.json` for that agent program, its configuration folder, what it reaches and the kind of access, so the same request is not asked again. Social sites, and requests asked every time such as focusing a pane, offer only Allow and Deny. When the agent's configuration folder is missing, or is removed while its card waits, the request is refused and nothing is recorded. <!-- zh: 「始终允许」记录在 `grants.json` 中，按 agent 程序、它的配置文件夹、访问的对象和访问的类型记录，因此同样的请求不会再次询问。社交网站，以及每次都要询问的请求（例如让某个窗格获得焦点），只提供「允许」和「拒绝」。agent 的配置文件夹不存在，或者在卡片等待期间被移除时，请求会被拒绝，也不记录任何内容。 -->
- Agents get Folio's browser tools for the browser panes they opened, and for no other: `browser_open` opens one on a Blank or on a named profile of yours; `browser_list` and `browser_close` list and close them; `browser_navigate` goes to a web address and answers when the page has loaded, with the browser's own words when it could not; `browser_read` reads the page's text or an outline of its elements; `browser_screenshot` takes a picture of the page; `browser_act` clicks, types or selects an element the last read named; and `browser_propose` asks you before an action. Your own web pages are never reachable by any tool. <!-- zh: agent 可以对自己打开的浏览器窗格使用 Folio 的浏览器工具，对其他窗格则不能：`browser_open` 用一个 Blank 档案或你的某个命名档案打开浏览器窗格；`browser_list` 和 `browser_close` 列出和关闭这些窗格；`browser_navigate` 打开一个网址，页面加载完成后作答，无法打开时给出浏览器自己的说明；`browser_read` 读取页面的文字或其元素的大纲；`browser_screenshot` 给页面截图；`browser_act` 对上一次读取列出的元素执行单击、输入或选择；`browser_propose` 在执行操作前先询问你。你自己的网页，任何工具都无法访问。 -->
- A named profile opens for an agent only after you allow it on the agent's card, and it is never given a debugging address: the agent works in it only through Folio's browser tools, signed in as you. Settings > Agents > Signed-in profiles are always allowed, off until you turn it on, lets every agent open named profiles without a card. <!-- zh: 命名档案只有在你于 agent 的卡片上允许之后才会为它打开，而且从不提供调试地址：agent 只能通过 Folio 的浏览器工具在其中操作，用的是你的登录身份。设置 > Agent >「已登录的档案一律允许」默认关闭，打开后，所有 agent 无需卡片即可打开命名档案。 -->
- On a profile marked Ask before acting or Social sites, and on any named profile whose page is on a social site, `browser_act` is refused and the agent must use `browser_propose`. Folio comes with a list of common social and video sites that you can edit in settings.json. A proposal raises a card on the agent's pane that shows the action, the agent's description, and a picture of the page with the element outlined; it is asked every time, on every profile. On Allow Folio performs exactly what the card showed; if the page has changed since, nothing is done and the agent proposes again. <!-- zh: 在标记了「操作前询问」或「社交网站」的档案上，以及页面位于社交网站的任何命名档案上，`browser_act` 会被拒绝，agent 必须改用 `browser_propose`。Folio 自带一份常见社交和视频网站的列表，你可以在 settings.json 中编辑它。提议会在 agent 的窗格上弹出一张卡片，显示该操作、agent 的描述，以及一张标出该元素的页面截图；无论在哪个档案上，每次都会询问。按「允许」后，Folio 严格执行卡片上显示的操作；如果页面在此之后已经变化，则不执行任何操作，agent 需要重新提议。 -->
- A browser action acts on the element the agent's last read named, once, while that element is still in its page, visible, and the same kind of element with the same name, link and form; what the page then does with the click is the page's own. Otherwise nothing is done, and the agent is told why: the page changed, the element is not visible, something else covers it, or the element is of a kind Folio does not act on, such as a button asked to submit as a field would or an element inside a turned or tilted frame. Each pane takes one navigation from its agent at a time: another is refused while the first is on its way, and a navigation you start in the pane meanwhile ends the agent's as interrupted. <!-- zh: 浏览器操作只作用于 agent 上一次读取列出的元素，且只执行一次，前提是该元素仍在页面中、可见，并且仍是同一类元素，名称、链接和所属表单都没有变；单击之后页面如何响应，由页面自己决定。否则不执行任何操作，并告诉 agent 原因：页面已变化、元素不可见、元素被其他内容遮住，或者元素属于 Folio 不操作的类型，例如被要求像输入框那样提交的按钮，或者位于旋转、倾斜的框架中的元素。每个窗格同一时间只接受 agent 的一个导航：前一个还在进行时，新的会被拒绝；在此期间你在该窗格中发起的导航，会让 agent 的导航以「被打断」结束。 -->
- Settings > Agents has new rows. Claude Code MCP entry and Codex MCP entry add or remove Folio's entry in that agent's file, and list the configuration folders answered Not now, each with Add. Agent approval says that adding Folio asks nothing in the agent, and that the agent's own approval setting decides when it asks; Codex's mode is shown under it. Authorized lists each Always allow as the agent and what it reaches, with Revoke. Accounts opens Settings > Connectors. <!-- zh: 设置 > Agent 新增了几行。「Claude Code 的 MCP 条目」和「Codex 的 MCP 条目」在该 agent 的文件中添加或移除 Folio 的条目，并列出选过「暂不」的配置文件夹，每个旁边都有「添加」。「Agent 审批」说明添加 Folio 时 agent 不会就此询问，何时询问由 agent 自己的审批设置决定；下面显示 Codex 的审批模式。「已授权」把每一项「始终允许」按 agent 及其访问的对象列出，并附有「撤销」。「账户」会打开设置 > 连接器。 -->
- Revoke under Settings > Agents > Authorized ends what that grant allowed at once: the named-profile panes it opened for that agent close, its calls not yet carried out are cancelled, and a call already sent is reported to the agent as cancelled with its effect possibly done. <!-- zh: 在设置 > Agent >「已授权」中按「撤销」，会立即终止该授权允许的一切：它为该 agent 打开的命名档案窗格会关闭，尚未执行的调用会被取消，已经发出的调用会以「已取消」报告给 agent，但其效果可能已经发生。 -->
- Settings > Connectors > Mail accounts adds a mail account with Add account…: its name, address, user name, incoming (IMAP) and outgoing (SMTP) host:port, each with TLS or STARTTLS, and an app password. The password shows as bullets, cannot be copied, and is kept only in the system's secret store, never in settings.json. Test says Connected, Refused, No TLS or Unreachable, and Remove deletes the account and its password. Agents cannot reach these accounts yet; that comes in a later 0.5 release. <!-- zh: 设置 > 连接器 >「邮件账户」可以用「添加账户…」添加邮件账户：填写名称、地址、用户名、收信 (IMAP) 和发信 (SMTP) 的 host:port（各自选择 TLS 或 STARTTLS），以及应用密码。密码显示为圆点，无法复制，只保存在系统的凭据存储中，从不写入 settings.json。「测试」会显示「已连接」「被拒绝」「无 TLS」或「无法连接」，「移除」会删除账户及其密码。agent 暂时还无法访问这些账户，之后的 0.5 版本会加入。 -->
- Settings > Connectors > Calendars adds a calendar by its private ICS address, such as Google's secret address in iCal format or an Outlook published calendar. The address is kept only in the system's secret store; the list and the logs show only its host. Test says Reachable, Refused, Not a calendar or Unreachable. Agents cannot reach these calendars yet; that comes in a later 0.5 release. <!-- zh: 设置 > 连接器 >「日历」可以用日历的私密 ICS 地址添加日历，例如 Google 日历「iCal 格式的私密地址」或 Outlook 发布的日历。地址只保存在系统的凭据存储中；列表和日志中只显示它的主机名。「测试」会显示「可访问」「被拒绝」「不是日历」或「无法连接」。agent 暂时还无法访问这些日历，之后的 0.5 版本会加入。 -->
- Uninstalling Folio removes the connectors' passwords and calendar addresses from the system's secret store every time, listed as Connector secrets, and says that a removed app password still works at the mail provider until you revoke it there. <!-- zh: 卸载 Folio 时，每次都会从系统的凭据存储中移除连接器的密码和日历地址，列为「连接器凭据」，并说明已移除的应用密码在邮件服务商处仍然有效，直到你在那里撤销它。 -->
- Each call an agent makes to Folio's tools leaves one line in `agent-actions.log` in Folio's data folder, naming the agent, the tool and its outcome but never its arguments; `diagnostics.log` names the file once. When the line cannot be written, the call is refused rather than run unrecorded. The log keeps its newest 1 to 2 MiB in two files, and only an uninstall with `--purge` removes it. <!-- zh: agent 每次调用 Folio 的工具，都会在 Folio 数据文件夹的 `agent-actions.log` 中留下一行，写明 agent、工具和结果，但从不记录参数；`diagnostics.log` 会提到一次这个文件。这一行无法写入时，调用会被拒绝，而不会在没有记录的情况下执行。日志分两个文件保留最新的 1 到 2 MiB，只有带 `--purge` 的卸载才会移除它。 -->

### Changed

- When Folio saves settings.json, keybindings.json, profiles.json or pins.json and finds that the file has been changed into one it cannot read, it now shows the same card it shows when it reads such a file, instead of waiting until it next reads the file. <!-- zh: Folio 保存 settings.json、keybindings.json、profiles.json 或 pins.json 时，如果发现文件已被改成无法读取的内容，现在会显示与读到这种文件时相同的提示，不再等到下次读取文件时才提示。 -->
- An agent typed into PowerShell, zsh or bash is now matched to the command it was typed as by the number Folio's shell integration gives each command, so what the agent says is filed under the right command even when it arrives before or after the shell's own marks. A fork of a conversation no longer replaces the conversation the pane brings back; `/clear` and `/resume` still do. <!-- zh: 在 PowerShell、zsh 或 bash 中输入命令启动的 agent，现在按 Folio 的 shell 整合给每条命令的编号对应到启动它的那条命令，因此即使 agent 发出的消息比 shell 自己的标记先到或后到，也会归到正确的命令下。从一段对话分叉出的对话不再取代窗格恢复时接着的那段对话；`/clear` 和 `/resume` 仍会取代。 -->
- On Windows, Folio now takes the `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS` variable out of its own environment when it starts, so a value set where Folio is started no longer reaches Folio's web and preview pages, and never opens a debugging port on them. <!-- zh: 在 Windows 上，Folio 现在启动时会从自己的环境中去掉 `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS` 变量，因此在启动 Folio 的地方设置的值不再影响 Folio 的网页和预览页面，也绝不会在它们上面打开调试端口。 -->

### Fixed

- On Windows, closing one web or preview pane no longer stops the other pages on the same browser from hearing that their browser crashed or that a WebView2 update is ready, so they still recover as they should; before, the first pane to close took that news away from every other. <!-- zh: 在 Windows 上，关闭一个网页或预览窗格后，同一浏览器上的其他页面仍能得知浏览器已崩溃或 WebView2 更新已就绪，因此仍会照常恢复；以前，第一个关闭的窗格会让其他所有页面都收不到这些消息。 -->

### Known issues

- Folio 0.4.8 on Windows cannot update itself to this version: the certificate that signed it was revoked after its release, and it checks its own signature before an update, so its card says "The update is not verified." and nothing is changed. Download the zip from the release page and unpack it over your Folio folder; your settings stay. A copy installed with Scoop takes it with `scoop update folio`. <!-- zh: Windows 上的 Folio 0.4.8 无法自行更新到此版本：为它签名的证书在发布后被吊销，而它在更新前会校验自身的签名，因此卡片显示「更新未通过验证。」，Folio 没有做任何改动。请从发布页下载 zip，解压覆盖原来的 Folio 文件夹，设置会保留。用 Scoop 安装的副本，运行 `scoop update folio` 即可。 -->
- This Windows version is not signed, which the `-unsigned` in its archive's name says: SmartScreen warns before the first start and names no publisher, and Settings > About > Version says the copy is not signed. The release statement published with it vouches that the files are the ones released. <!-- zh: 这个 Windows 版本没有签名，压缩包名称中的 `-unsigned` 即表示这一点：首次启动前 SmartScreen 会发出警告，发布者显示为「未知发布者」；设置 > 关于 >「版本」会注明这份 Folio 没有签名。随版本发布的发布声明担保这些文件就是发布的文件。 -->
- Folio 0.4.7 and 0.4.6 on Windows cannot update themselves to this version either: they take only a signed archive, and their card says "Download stopped."; nothing is changed. Install it by hand. <!-- zh: Windows 上的 Folio 0.4.7 和 0.4.6 也无法自行更新到此版本：它们只接受已签名的压缩包，卡片显示「下载已停止。」，Folio 没有做任何改动。请手动安装。 -->
- With Smart App Control on, Windows does not start this version. On Windows 11, Folio cannot be put on the first page of Explorer's menu with it, because Windows registers only a signed package; an entry an earlier version added keeps working. <!-- zh: 开启「智能应用控制」时，Windows 不会启动此版本。在 Windows 11 上，此版本无法把 Folio 加入资源管理器右键菜单的第一级，因为 Windows 只注册已签名的包；早先版本加入的菜单项照常可用。 -->
- Updating from 0.4.6 still uses 0.4.6's updater: on macOS, do not open Folio while the update is finishing, or 0.4.6 may come back although 0.5.0 works. <!-- zh: 从 0.4.6 更新仍使用 0.4.6 的更新器：在 macOS 上，更新收尾时手动打开 Folio，更新器可能把正常运行的 0.5.0 换回 0.4.6。 -->
- macOS: the first self-update makes macOS show its "…software was added that can run in the background" notice for Folio's login item; it is the updater's recovery entry and is removed once the update finishes. <!-- zh: macOS：首次自行更新时，macOS 会提示"已添加可在后台运行的软件"；该登录项是更新器的恢复入口，更新完成后自动移除。 -->
- A copy installed with Homebrew before 0.4.8 takes this update with `brew upgrade`; from then on it updates itself from About. <!-- zh: 0.4.8 之前用 Homebrew 安装的副本，这次更新请用 `brew upgrade`；之后即可在关于页中自行更新。 -->
- Windows, with PowerShell 7 installed from the Microsoft Store: if Folio is ended from outside or crashes at the moment it starts that PowerShell to learn about it, the PowerShell can stay behind, paused, until it is ended in Task Manager. macOS: after a force quit or a crash, a command Folio had started to learn about the machine finishes on its own instead of being stopped. <!-- zh: Windows，从微软商店安装了 PowerShell 7 时：如果 Folio 恰在启动该 PowerShell 以了解其信息时被外部结束或崩溃，该 PowerShell 可能暂停并一直留在后台，直到在任务管理器中结束它。macOS：Folio 被强制退出或崩溃后，它为了解本机环境而启动的命令会自行运行结束，而不是被停止。 -->
- macOS: while Folio's window is closed and Folio keeps running, Folio still uses CPU: a check that starts with Folio keeps running every 10 ms, and the hidden window keeps redrawing. With one idle pane this came to about 11 % of one core when 0.4.10 was measured. A fix is planned for a later version. <!-- zh: macOS：窗口关闭而 Folio 继续运行时，Folio 仍会占用 CPU：随 Folio 启动的一项检查每 10 毫秒运行一次且不会停止，隐藏的窗口也一直在重绘。在 0.4.10 上测量时，只有一个空闲窗格，约占一个核心的 11%。计划在以后的版本中修复。 -->
- An agent's browser action acts once on the element its last read named, while that element is still in its page, visible and unchanged; what the page then does with the action is the page's own, and outside what Folio promises. <!-- zh: agent 的浏览器操作只对它上一次读取列出的元素执行一次，前提是该元素仍在页面中、可见且没有变化；操作之后页面如何响应，由页面自己决定，不在 Folio 的保证之内。 -->
- macOS: an agent's browser has no debugging address, so a tool such as Playwright cannot drive it; the agent works in it through Folio's browser tools. <!-- zh: macOS：agent 的浏览器没有调试地址，Playwright 等工具无法操控它；agent 通过 Folio 的浏览器工具在其中操作。 -->
- Agents cannot reach the mail accounts and calendars added under Settings > Connectors yet; that comes in a later 0.5 release. <!-- zh: 在设置 > 连接器中添加的邮件账户和日历，agent 暂时还无法访问，之后的 0.5 版本会加入。 -->

## 0.4.11-preview — 2026-12-01

### Changed

- The install notes now say that Scoop needs git to add Folio's bucket, so on a Scoop without it `scoop install git` comes first. <!-- zh: 安装说明现在写明 Scoop 添加 Folio 的 bucket 需要 git，没有 git 时先运行 `scoop install git`。 -->
- On macOS, when an agent finishes a turn while Folio's window is closed and Folio keeps running, the Dock icon now bounces once you are in another app, as Settings > Agents > Turn finished says, instead of a desktop notification appearing; clicking the Dock icon brings the window back on that agent's pane. While Folio is still the app in front, a notification appears as before. <!-- zh: 在 macOS 上，窗口关闭而 Folio 继续运行时，若你已切换到其他应用，agent 结束一个回合后程序坞图标现在会跳动，与设置 > Agent >「回合结束提醒」所述一致，不再显示桌面通知；单击程序坞图标会重新显示窗口，并停在该 agent 的窗格上。若 Folio 仍是最前面的应用，则照旧显示通知。 -->
- The speed button on a video's control bar opens a list of six speeds, 0.5× to 2×, with the current one marked. The mouse wheel over the button and Shift+, / Shift+. step one speed slower or faster, and Shift+0 returns to 1×. <!-- zh: 视频控制条上的倍速按钮改为点开一个列表，列出 0.5× 到 2× 六档速度，并标出当前一档。在按钮上滚动鼠标滚轮或按 Shift+, / Shift+. 可以慢一档或快一档，按 Shift+0 回到 1×。 -->

### Fixed

- On macOS, Cmd+H hides Folio and Option+Cmd+H hides the other applications, as the Hide Folio and Hide Others items of the Folio menu now show. <!-- zh: 在 macOS 上，Cmd+H 隐藏 Folio，Option+Cmd+H 隐藏其他应用；Folio 菜单中的「隐藏 Folio」和「隐藏其他」现在标出了这两个快捷键。 -->
- In Settings, the update mark beside About in the list of pages now sits near the item's right end instead of on the rounded corner of its highlight. Under Settings > About > Version, the What's new link is underlined when the pointer is over it, and the keyboard's focus ring round it is a small box that fits the words. <!-- zh: 设置页面列表中「关于」旁的更新标记现在位于该项右端附近，不再压在高亮底色的圆角上。设置 > 关于 > 版本中的「改了什么」链接在指针悬停时显示下划线；键盘焦点框是贴合文字的小框。 -->
- On macOS with Homebrew 7.0.10 or later, `brew uninstall --zap folio` now also removes the hidden `.Folio.app.folio-update` folder an update left beside the app; before, it stayed where the app had been. <!-- zh: 在 macOS 上使用 Homebrew 7.0.10 及以后版本时，`brew uninstall --zap folio` 现在也会移除更新在应用旁留下的隐藏文件夹 `.Folio.app.folio-update`；以前，该文件夹会留在应用原来的位置旁。 -->
- Once the update to this version is kept, agents started by hand or re-entered with `/resume` are recorded at once, so a restart brings them back even before their first turn ends; Codex asks once to allow Folio's new hook. <!-- zh: 更新到这一版并确认保留之后，手动启动或用 `/resume` 重新进入的 agent 会立即被记录，因此即使第一轮对话还没有结束，重启后也能恢复；Codex 会询问一次是否允许 Folio 新增的钩子。 -->
- On Windows, `uninstall.cmd` run by another program that holds what it starts and does not let it go (PowerShell's `Start-Process -Wait`, for one) now removes Folio's program files too; before, it removed the agent hooks, the PowerShell profile line and the sign-in entry, then stopped with the files left. Where the program files could not be removed after that program, the uninstaller now changes nothing and says to run `uninstall.cmd` from File Explorer, or from a console window opened from the Start menu. <!-- zh: 在 Windows 上，由另一个程序启动、且该程序会把它启动的进程留在身边不放（例如 PowerShell 的 `Start-Process -Wait`）时，`uninstall.cmd` 现在也会移除 Folio 的程序文件；以前，它移除了代理钩子、PowerShell 配置文件中的那一行和登录启动项后就停下，程序文件留在原处。如果程序文件无法在该程序之后移除，卸载程序现在不做任何更改，并提示从文件资源管理器或从开始菜单打开的控制台窗口运行 `uninstall.cmd`。 -->
- On macOS, closing a window that is in full screen while Keep running when closed is on now takes it out of full screen first and then hides it; before, an empty black full-screen space was left behind. <!-- zh: 在 macOS 上，开启「关闭后继续运行」时关闭全屏的窗口，现在会先退出全屏再隐藏窗口；以前会留下一个空白的黑色全屏空间。 -->
- On macOS, while Folio's window is closed and Folio keeps running, macOS can now slow Folio down with App Nap once its shells and agents have written nothing for 10 seconds; before, any command left running, even one that printed nothing, kept Folio at full speed. <!-- zh: 在 macOS 上，窗口关闭而 Folio 继续运行时，shell 和 agent 连续 10 秒没有任何输出后，macOS 现在可以用 App 小憩为 Folio 降低速度；以前，只要还有命令在运行，即使它没有任何输出，Folio 也会一直全速运行。 -->

### Known issues

- Folio 0.4.8 on Windows cannot update itself to this version: the certificate that signed it was revoked after its release, and it checks its own signature before an update, so its card says "The update is not verified." and nothing is changed. Download the zip from the release page and unpack it over your Folio folder; your settings stay. A copy installed with Scoop takes it with `scoop update folio`. <!-- zh: Windows 上的 Folio 0.4.8 无法自行更新到此版本：为它签名的证书在发布后被吊销，而它在更新前会校验自身的签名，因此卡片显示「更新未通过验证。」，Folio 没有做任何改动。请从发布页下载 zip，解压覆盖原来的 Folio 文件夹，设置会保留。用 Scoop 安装的副本，运行 `scoop update folio` 即可。 -->
- This Windows version is not signed, which the `-unsigned` in its archive's name says: SmartScreen warns before the first start and names no publisher, and Settings > About > Version says the copy is not signed. The release statement published with it vouches that the files are the ones released. <!-- zh: 这个 Windows 版本没有签名，压缩包名称中的 `-unsigned` 即表示这一点：首次启动前 SmartScreen 会发出警告，发布者显示为「未知发布者」；设置 > 关于 >「版本」会注明这份 Folio 没有签名。随版本发布的发布声明担保这些文件就是发布的文件。 -->
- Folio 0.4.7 and 0.4.6 on Windows cannot update themselves to this version either: they take only a signed archive, and their card says "Download stopped."; nothing is changed. Install it by hand. <!-- zh: Windows 上的 Folio 0.4.7 和 0.4.6 也无法自行更新到此版本：它们只接受已签名的压缩包，卡片显示「下载已停止。」，Folio 没有做任何改动。请手动安装。 -->
- With Smart App Control on, Windows does not start this version. On Windows 11, Folio cannot be put on the first page of Explorer's menu with it, because Windows registers only a signed package; an entry an earlier version added keeps working. <!-- zh: 开启「智能应用控制」时，Windows 不会启动此版本。在 Windows 11 上，此版本无法把 Folio 加入资源管理器右键菜单的第一级，因为 Windows 只注册已签名的包；早先版本加入的菜单项照常可用。 -->
- Updating from 0.4.6 still uses 0.4.6's updater: on macOS, do not open Folio while the update is finishing, or 0.4.6 may come back although 0.4.11 works. <!-- zh: 从 0.4.6 更新仍使用 0.4.6 的更新器：在 macOS 上，更新收尾时手动打开 Folio，更新器可能把正常运行的 0.4.11 换回 0.4.6。 -->
- macOS: the first self-update makes macOS show its "…software was added that can run in the background" notice for Folio's login item; it is the updater's recovery entry and is removed once the update finishes. <!-- zh: macOS：首次自行更新时，macOS 会提示"已添加可在后台运行的软件"；该登录项是更新器的恢复入口，更新完成后自动移除。 -->
- A copy installed with Homebrew before 0.4.8 takes this update with `brew upgrade`; from then on it updates itself from About. <!-- zh: 0.4.8 之前用 Homebrew 安装的副本，这次更新请用 `brew upgrade`；之后即可在关于页中自行更新。 -->
- Windows, with PowerShell 7 installed from the Microsoft Store: if Folio is ended from outside or crashes at the moment it starts that PowerShell to learn about it, the PowerShell can stay behind, paused, until it is ended in Task Manager. macOS: after a force quit or a crash, a command Folio had started to learn about the machine finishes on its own instead of being stopped. <!-- zh: Windows，从微软商店安装了 PowerShell 7 时：如果 Folio 恰在启动该 PowerShell 以了解其信息时被外部结束或崩溃，该 PowerShell 可能暂停并一直留在后台，直到在任务管理器中结束它。macOS：Folio 被强制退出或崩溃后，它为了解本机环境而启动的命令会自行运行结束，而不是被停止。 -->
- macOS: while Folio's window is closed and Folio keeps running, Folio still uses CPU: a check that starts with Folio keeps running every 10 ms, and the hidden window keeps redrawing. With one idle pane this came to about 11 % of one core when 0.4.10 was measured. A fix is planned for a later version. <!-- zh: macOS：窗口关闭而 Folio 继续运行时，Folio 仍会占用 CPU：随 Folio 启动的一项检查每 10 毫秒运行一次且不会停止，隐藏的窗口也一直在重绘。在 0.4.10 上测量时，只有一个空闲窗格，约占一个核心的 11%。计划在以后的版本中修复。 -->

### Internal

- When an update stops before it is ready, `diagnostics.log` now says why in one line, naming the check that stopped it, such as the new build's code signature; before, for most reasons only the card said that the update had stopped. <!-- zh: 更新在准备就绪前停止时，`diagnostics.log` 现在会用一行说明原因，指出让它停止的检查，例如新版本的代码签名；以前，多数情况下只有卡片显示更新已停止。 -->
- On macOS, when an update's `open` of the new or the old Folio fails, its reason (such as `LSOpenURLsWithRole() failed with error -10810`) is written to `diagnostics.log` again; since 0.4.10 it was lost. <!-- zh: 在 macOS 上，更新用 `open` 打开新版或旧版 Folio 失败时，失败原因（例如 `LSOpenURLsWithRole() failed with error -10810`）重新写入 `diagnostics.log`；自 0.4.10 起它会丢失。 -->

## 0.4.10-preview — 2026-11-25

This version carries the work of 0.4.9, which was not published. <!-- zh: 本版本同时包含为 0.4.9 所做的改动；0.4.9 没有公开发布。 -->

### Added

- Clicking a video's picture plays it or pauses it. <!-- zh: 单击视频画面即可播放或暂停。 -->
- Double-clicking a video's picture zooms its pane, and the video goes on playing or stays paused as it was. <!-- zh: 双击视频画面会放大它所在的窗格，视频照旧播放或保持暂停。 -->
- Turning the mouse wheel over a video's picture changes its volume, and the new volume shows for a moment above the control bar. <!-- zh: 在视频画面上滚动鼠标滚轮可调节音量，新的音量会在控制条上方短暂显示。 -->
- Hovering over a video's progress bar shows the time under the pointer, and while you drag the playhead it shows where you are. <!-- zh: 鼠标停在视频进度条上时显示指针处的时间；拖动播放头时显示当前位置。 -->
- `Home` and `End` go to a video's start and end, and while it is paused `,` and `.` step one frame back and forward. <!-- zh: `Home` 和 `End` 跳到视频的开头和结尾；暂停时，`,` 和 `.` 后退或前进一帧。 -->
- A video that has ended plays again from the start, whether you press the play button, press Space or click the picture. <!-- zh: 已播完的视频再次播放时从头开始，无论是按播放按钮、按空格还是单击画面。 -->
- When a picture is zoomed in past its pane, the arrow keys move around it, and Shift with an arrow moves further. <!-- zh: 图片放大到超出窗格时，方向键可在图上移动，按住 Shift 再按方向键移动得更远。 -->
- Middle-clicking a file in the files column opens it in a new preview pane beside the current one, which keeps what it shows. <!-- zh: 在文件列中用鼠标中键单击文件，会在当前预览窗格旁新开一个窗格显示它，当前窗格的内容保持不变。 -->
- On Windows, a pane where Claude Code or Codex was running comes back after Folio or Windows restarts with that agent resuming the same conversation in the same folder; when the session cannot be resumed, the pane opens its shell and says so. Settings > Agents > Resume agents after restart turns this off. <!-- zh: 在 Windows 上，Folio 或 Windows 重启后，运行过 Claude Code 或 Codex 的窗格会重新出现，该 agent 在同一文件夹中接着同一段对话；会话无法恢复时，窗格打开它的 shell 并说明这一点。设置 > Agent >「重启后恢复 agent」可将其关闭。 -->
- On macOS, a pane where Claude Code or Codex was typed into the shell comes back after Folio restarts with that agent resuming the same conversation in the same folder, started by the pane's own shell; when the session cannot be resumed, the pane opens its shell and says so. Settings > Agents > Resume agents after restart turns this off. <!-- zh: 在 macOS 上，Folio 重启后，在 shell 中输入命令运行过 Claude Code 或 Codex 的窗格会重新出现，由窗格自己的 shell 启动该 agent，在同一文件夹中接着同一段对话；会话无法恢复时，窗格打开它的 shell 并说明这一点。设置 > Agent >「重启后恢复 agent」可将其关闭。 -->
- Settings > Agents now says why an agent's hooks are not this Folio's: another copy of Folio runs them, shown with its location; Folio cannot read the file; or an entry looks like Folio's in a form Folio did not write. While Resume agents after restart is on, that row names the agents whose hooks it still needs, and on a first run the Claude Code and Codex rows start switched on. <!-- zh: 设置 > Agent 现在会说明某个 agent 的 hook 为什么不属于这个 Folio：hook 由另一份 Folio 运行（并显示那份 Folio 的位置）；Folio 无法读取该文件；或某一项看似 Folio 的条目，格式却不是 Folio 写过的。「重启后恢复 agent」开启时，这一行会列出它还需要哪些 agent 的 hook，首次运行时欢迎卡片上的 Claude Code 和 Codex 两项也默认开启。 -->
- A resumed Claude Code or Codex pane comes back with the flags its agent was started with, such as `--dangerously-skip-permissions` or `--model`. A flag that belongs to the first start only, such as `-w`, is left out, and the pane names it in one line. <!-- zh: 恢复的 Claude Code 或 Codex 窗格会带上 agent 当初启动时的参数，例如 `--dangerously-skip-permissions` 或 `--model`。只属于首次启动的参数（例如 `-w`）不会带上，窗格中会用一行注明。 -->
- On Windows, pasting a file copied from inside a program, such as an attachment in a mail or chat app, a photo in Phone Link or a file in a zip folder, now saves it to Folio's clipboard folder and pastes its path, as a pasted screenshot is; before, Folio asked you to copy a saved file instead. A program that sends nothing of the file for 30 seconds is given up on, and the paste says so. <!-- zh: 在 Windows 上，粘贴从程序内部复制的文件（例如邮件或聊天应用中的附件、手机连接中的照片、zip 文件夹里的文件）时，Folio 现在会把它保存到 Folio 的剪贴板文件夹并粘贴它的路径，与粘贴截图时一样；以前 Folio 会请你改为复制一个已保存的文件。提供文件的程序 30 秒都没有送来任何内容时，Folio 放弃这次粘贴，并说明这一点。 -->
- On Windows, Settings > General > Start at sign-in starts Folio when you sign in, and is off until you turn it on. It is one entry for your account that starts this copy of Folio: a value named Folio under the Run key. When the copy moves, the next start points the entry at it, and turning the switch off or uninstalling Folio removes it. <!-- zh: 在 Windows 上，设置 > 常规 >「登录时启动」会在你登录时启动 Folio，默认关闭。它是你账户下的一个启动项，即 Run 键下名为 Folio 的值，启动的是这份 Folio。这份 Folio 换了位置后，下次启动时会把该启动项改为指向新位置；关闭这个开关或卸载 Folio 会移除该启动项。 -->
- On Windows, each terminal pane is now a text control for accessibility clients such as Narrator: they can find it, read its text and follow the caret and the keyboard focus. <!-- zh: 在 Windows 上，每个终端窗格现在都是讲述人等辅助功能工具能识别的文本区域：这些工具可以找到它、读取其中的文字，并跟随文本光标和键盘焦点。 -->
- On Windows, when an update is ready and its new Folio is not signed by Microsoft's signing service, the card says "Windows may warn about this update." before you press Restart, and Settings > About > Version says so of a copy you are running that is not signed. A release that is not signed has `-unsigned` in its archive's name. <!-- zh: 在 Windows 上，更新已就绪而新版 Folio 没有 Microsoft 签名服务的签名时，卡片会在你按下「重启以更新」之前显示「Windows 可能会对此更新发出警告。」；正在运行的 Folio 没有这一签名时，设置 > 关于 >「版本」也会注明。未签名版本的压缩包名称中带有 `-unsigned`。 -->
- When this Folio cannot read a file a newer Folio saved, it says so once and names the copy it kept. When the newer Folio starts again and finds its file replaced, it offers to bring that copy back. <!-- zh: 这个 Folio 无法读取较新版本的 Folio 保存的文件时，会说明一次，并注明它保留的副本。较新版本的 Folio 再次启动、发现文件已被替换时，会询问是否找回该副本。 -->
- Closing the last window now keeps Folio running with its shells and agents. On Windows Folio stays in the notification area, where its icon shows when an agent is working, has finished or is waiting for you; click it or start Folio again to bring the window back. On macOS Folio stays in the Dock; click it to bring the window back. Settings > General > Keep running when closed turns this off. <!-- zh: 关闭最后一个窗口后，Folio 现在会继续运行，shell 和 agent 也不会结束。在 Windows 上，Folio 留在通知区域，图标会显示 agent 正在工作、已完成或正在等你；单击图标或再次启动 Folio 即可重新显示窗口。在 macOS 上，Folio 留在程序坞中，单击程序坞图标即可重新显示窗口。关闭设置 > 常规 >「关闭后继续运行」即可停用。 -->

### Changed

- Quitting Folio while an agent is working or a command is running now asks first, on one card that says how many of each are running, with Quit and Cancel; when something is also unsaved, the same card says so under the files it names. Restart to update asks the same way. Signing out, restarting or shutting down never waits for the question about running work, and never installs a waiting update or uninstalls on the way out. <!-- zh: 有 agent 正在工作或有命令正在运行时退出 Folio，现在会先询问：一张卡片说明两者各有多少在运行，并提供「退出」和「取消」；若还有未保存的内容，同一张卡片会在列出的文件下方写明正在运行的数量。按「重启以更新」时也会这样询问。注销、重启或关机时，Folio 不会因运行中的工作停下来询问，退出途中也不会安装已就绪的更新，也不会执行卸载。 -->
- Folio now trusts an update by Folio's own release key: every release carries a statement signed with that key, which lists each of its files with its checksum, and Folio installs only what the statement lists; an update the statement does not vouch for stops with "The update is not vouched for." An update no longer depends on the Windows signing certificate, so a certificate that is withdrawn or a signing service that is suspended no longer stops Folio from updating. <!-- zh: Folio 现在凭自己的发布密钥信任更新：每个版本都附有一份用该密钥签名的发布声明，列出版本中的每个文件及其校验值；Folio 只安装声明中列出的内容，声明不担保的更新会停止，并显示「更新未获发布声明担保。」更新不再依赖 Windows 签名证书，因此证书被吊销或签名服务被暂停时，Folio 仍能更新。 -->
- While a command is running in a tab, a Folio window wakes about half as often as before: each step of the tab's working mark, each blink of the text cursor and most bursts of a pane's output now reach the screen in one pass of the window's loop instead of two. What you see, and when, is unchanged. <!-- zh: 标签页中有命令运行时，Folio 窗口被唤醒的次数约为以前的一半：标签页运行标记的每一步、文本光标的每次闪烁以及窗格的大部分输出，现在只需窗口循环的一轮就能显示到屏幕上，而不是两轮。你看到的内容及其出现的时间都没有变化。 -->
- Folio keeps the newest three copies of each file it could not read, such as `settings.json.rejected-…`, and removes older ones when it starts. It never removes the newest copy of a file that a newer version of Folio saved in a form this version cannot read, so that version can still bring it back. <!-- zh: Folio 为每个无法读取的文件保留最新的三个副本（例如 `settings.json.rejected-…`），并在启动时移除更早的副本。若文件由较新版本的 Folio 以这个版本无法读取的格式保存，Folio 从不移除它的最新副本，以便那个版本仍能找回。 -->
- While a tab's mark breathes or turns for a running command, Folio now spends less processor time on each step of it: the panes are no longer drawn again when nothing in them has changed. The mark moves as often as before, and this adds no wakes. <!-- zh: 标签页的标记因命令运行而呼吸或转动时，Folio 现在在它的每一步上花的处理器时间更少：窗格中没有任何变化时不再重新绘制。标记移动的频率与以前相同，也不会因此增加唤醒次数。 -->

### Fixed

- On Windows, Folio follows a contrast theme (Settings > Accessibility > Contrast themes): while one is on, the terminal and the window use its colours, and turning it off brings back your own scheme. <!-- zh: 在 Windows 上，Folio 跟随对比度主题（设置 > 辅助功能 > 对比度主题）：开启时，终端与窗口使用该主题的颜色；关闭后恢复你自己的配色。 -->
- On Windows, Folio comes back with its windows after Windows restarts for an update, or at sign-in when "Restart apps" is on in Settings, and it now closes when an installer asks it to instead of staying open. <!-- zh: 在 Windows 上，Windows 因更新而重启后，或在设置中开启「重启应用」时登录后，Folio 会带着它的窗口重新打开；安装程序要求它关闭时，Folio 现在会关闭，不再保持打开。 -->
- On Windows, Folio now tells the system where the text cursor is on every keyboard layout, not only while typing Chinese, so tools that follow the text cursor, such as Magnifier and the emoji panel (Win+.), have a place to follow. <!-- zh: 在 Windows 上，Folio 现在在所有键盘布局下都向系统报告文本光标的位置，而不只在输入中文时，因此放大镜和表情面板（Win+.）等跟随文本光标的工具有了可以跟随的位置。 -->
- The previous and next buttons at the sides of a picture preview now light up when the pointer is over them, and the pointer shows a pointing hand there even when the picture is zoomed in. <!-- zh: 图片预览两侧的上一张和下一张按钮现在会在指针悬停时亮起；即使图片已放大，指针在那里也显示为手形。 -->
- On Windows 11, resting the pointer on the maximize button opens the snap layouts, and Win+Z shows them over the button. <!-- zh: 在 Windows 11 上，指针停在最大化按钮上会打开贴靠布局，按 Win+Z 时贴靠布局显示在该按钮上方。 -->
- On Windows 10 machines without a graphics driver, Folio no longer closes at its first start or when Settings opens. <!-- zh: 在没有显卡驱动的 Windows 10 电脑上，Folio 不再在首次启动或打开设置时关闭。 -->
- A PDF opened from a web address that does not end in `.pdf` is no longer drawn stretched on a 125 %, 150 % or 175 % display, and a web page at an address ending in `.pdf` is no longer drawn too large. <!-- zh: 从不以 `.pdf` 结尾的网址打开的 PDF，在缩放为 125%、150% 或 175% 的显示器上不再被拉伸显示；网址以 `.pdf` 结尾的网页也不再显示得过大。 -->
- When answers from the clipboard arrive together, Folio now handles them in the order you asked, so a paste's text or notice no longer comes after a copy you made after it. <!-- zh: 剪贴板的多个应答同时到达时，Folio 现在按你请求的顺序处理，粘贴的文字或提示不会再排到你随后所做的复制之后。 -->
- When several saves finish together, Folio now handles them in the order you saved, so on a drive that cannot replace a file in one step, the note that says so appears on the file you saved first. <!-- zh: 多个保存同时完成时，Folio 现在按你保存的顺序处理，因此在不支持一步替换文件的磁盘上，说明这一点的提示会出现在你最先保存的文件上。 -->
- On Windows, a one-finger swipe scrolls a pane again after a mouse or touch release was lost (for example when a window moved between displays while a finger was down); before, a held press that never ended made every swipe do nothing until the next click. <!-- zh: 在 Windows 上，鼠标或触摸的松开丢失后（例如手指按住时窗口移到了另一台显示器），单指滑动又能滚动窗格了；以前，一次始终没有结束的按住会让之后的每次滑动都不起作用，直到下一次单击。 -->
- Chinese and other input-method text can now be typed into the Settings and profile fields, and the candidate window sits at the field's caret. <!-- zh: 现在可以在设置和配置文件的输入框中用输入法输入中文等文字，候选窗口显示在输入框的光标处。 -->
- When Folio stops after an internal error and a second error happens while it closes, it now closes as it does after any crash, instead of possibly leaving a window on the screen with Folio still running. <!-- zh: Folio 因内部错误停止、并在关闭过程中再次出错时，现在会像其他崩溃之后一样关闭，不再可能把窗口留在屏幕上而 Folio 仍在运行。 -->
- On Windows, a one-finger swipe over a program that reads the mouse, such as vim, htop or Claude Code, now scrolls about as far as the finger moved; a swipe over a picture or a video no longer zooms it or changes the volume, and a one-finger swipe over a zoomed picture moves it instead of zooming. <!-- zh: 在 Windows 上，在 vim、htop 或 Claude Code 等读取鼠标的程序上单指滑动，现在滚动的距离与手指移动的距离大致相同；在图片或视频上滑动也不再缩放图片或改变音量，在放大的图片上单指滑动会移动图片，而不是缩放它。 -->
- On Windows, when an antivirus scan or the copy of Folio that finished an update still holds the update's leftover files for a moment, Folio now removes them in the background once they are let go, while it goes on starting, so the card that says changes were not kept is no longer shown again at the next start. <!-- zh: Windows 上，更新留下的文件若仍被杀毒软件扫描或被完成更新的那份 Folio 短暂占用，Folio 现在会在后台等它们被释放后再清除，启动照常进行，说明更改没有保留的卡片不再在下次启动时再次显示。 -->
- Letters begun with an input method in one place, such as a shell, a search field or a name box, no longer land somewhere else after a click or a tab switch; the composition is cancelled instead, and the commit graph's search box no longer keeps showing its half-typed letters after a click elsewhere. <!-- zh: 在一处（例如 shell、搜索框或名称框）用输入法开始输入的字母，单击别处或切换标签页后不再落到其他地方，这次输入会被取消；提交图的搜索框在单击别处后也不再继续显示输入了一半的字母。 -->
- On Windows, an update no longer fails to prepare when an antivirus scan or another program holds one of its files open for a moment; Folio now waits for the file to be let go and goes on. <!-- zh: 在 Windows 上，杀毒软件扫描或其他程序短暂占用更新的某个文件时，更新不再准备失败；Folio 现在会等该文件被释放后继续。 -->
- On Windows, when Folio was started from a PowerShell or Command Prompt window, pressing Restart to finish an update no longer sometimes ends with an "Update incomplete." box and no Folio window. <!-- zh: 在 Windows 上，从 PowerShell 或命令提示符窗口启动的 Folio，按「重启以更新」完成更新时，不再可能只留下「更新未完成。」对话框而没有 Folio 窗口。 -->
- When a video's picture takes too long to appear on a busy computer, Folio now asks for it once more by itself instead of treating the video as one it cannot show. <!-- zh: 电脑繁忙、视频画面迟迟未出现时，Folio 现在会自行再请求一次画面，不再认定这个视频无法显示。 -->
- When the video player takes a few seconds to start on a busy or freshly started computer, Folio now gives it a few more seconds instead of saying the video's format cannot be played; if it still does not start, or cannot start on this computer (Media Foundation, the graphics device or the video engine refused), the pane, a floating window or a card says "The video player did not start" rather than blaming the file. <!-- zh: 电脑繁忙或刚启动、视频播放器需要几秒才能启动时，Folio 现在会多等几秒，不再说该视频的格式无法播放；播放器仍未启动，或在这台电脑上无法启动（Media Foundation、图形设备或视频引擎拒绝）时，窗格、浮动窗口或卡片会显示「视频播放器未启动」，不再归咎于文件。 -->
- While you rename a tab, a file or a page's address, clicking inside the name now puts the text cursor where you clicked, Shift-clicking extends the selection, and dragging selects. <!-- zh: 重命名标签页或文件、编辑页面地址时，在名称中单击现在会把文本光标放在单击处，按住 Shift 单击可扩展选区，拖动可选择文字。 -->
- On Windows, tabs come back after a restart or a shutdown again: the system ends the tabs' shells before it asks Folio to close, and each of those shells used to close its tab, pinned or not, so the layout Folio then saved was missing them. A shell the system ends now leaves its pane in place, with the note "Ended by the system at shutdown", and the tab is restored at the next start, pinned or offered by the restore card. If you run 0.4.8, install this version by hand: 0.4.8 cannot update itself to it. <!-- zh: 在 Windows 上，重启或关机后标签页又能恢复了：系统先结束标签页中的 shell，再要求 Folio 关闭，而以前每个被结束的 shell 都会关闭它的标签页，无论是否固定，因此 Folio 随后保存的布局中缺少这些标签页。现在被系统结束的 shell 会把窗格留在原处，并注明「关机时被系统结束」，下次启动时，固定的标签页会恢复，未固定的出现在恢复卡片中。0.4.8 无法自行更新到此版本，请手动安装。 -->
- On Windows, a picture or video that another program is holding open (for example a recording still being written) is no longer treated as a file Folio cannot show: Folio asks for it once more by itself, and again when you look at it anew, and a picture's preview says the file is in use by another program. <!-- zh: 在 Windows 上，被其他程序打开占用的图片或视频（例如仍在写入的录制文件）不再被当作 Folio 无法显示的文件：Folio 会自行再读取一次，你重新查看时也会再读取，图片预览会说明该文件正被其他程序使用。 -->
- Clicking inside the find bar, a commit graph's search, a Settings field, the command palette or a git branch prompt now puts the text cursor where you clicked, Shift-clicking extends the selection, and dragging selects; a selection in any of them is now shown highlighted, and a long Settings field no longer shifts its text under the pointer when you click in it. <!-- zh: 在查找栏、提交图的搜索框、设置中的输入框、搜索面板或 Git 分支名输入框中单击，现在会把文本光标放在单击处，按住 Shift 单击可扩展选区，拖动可选择文字；这些输入框中的选区现在会高亮显示，内容较长的设置输入框在单击时，文字不再在指针下移动。 -->
- On Windows, three more pictures are no longer given up on while another program holds the file: an animated GIF is no longer marked "would not play" and plays when you open it again or the file changes; a picture path printed in the terminal gets its underline and Ctrl+click when Folio's second read finds the file free; and a background picture is read once more before Folio says it could not be read. <!-- zh: 在 Windows 上，另外三种图片在其他程序占用文件时也不再被放弃：动画 GIF 不再被标为「无法播放」，再次打开或文件变化后即可播放；终端中打印的图片路径，在 Folio 第二次读取时发现文件已不再被占用，就会显示下划线并可 Ctrl+点击；背景图片在 Folio 说明无法读取之前会再读取一次。 -->
- When Folio is started through the `folio` link an older winget (before 1.9) makes, Settings > About > Licences now opens the notices file that came with the copy instead of the web page. <!-- zh: 通过旧版 winget（1.9 之前）创建的 `folio` 链接启动 Folio 时，设置 > 关于 > 许可证现在会打开这份副本自带的许可声明文件，而不是网页。 -->
- The first picture, glance or page Folio shows after it starts no longer waits while Folio reads the fonts installed on the computer, which only formulas need; Folio now reads them alongside. <!-- zh: Folio 启动后显示的第一张图片、悬停卡片或页面，不再等待 Folio 读取电脑上安装的字体（只有公式需要这些字体）；Folio 现在一边显示一边读取字体。 -->
- Turning Claude Code or Codex hooks on or off in Settings > Agents, and uninstalling Folio, now change only Folio's own entries in that agent's settings file. Everything else in the file stays exactly as it was, including your other hooks, the order, the formatting and the line endings. <!-- zh: 在设置 > Agent 中开启或关闭 Claude Code 或 Codex 的 hook，以及卸载 Folio，现在只改动该 agent 设置文件中 Folio 自己的条目。文件中的其余内容完全保持原样，包括你的其他 hook、顺序、格式和换行符。 -->
- On Windows, Folio's windows now show Folio's icon in the snap layouts and Snap Assist, in Alt+Tab and Task View, and above the taskbar's window previews, and the icon stays sharp when a window moves to a display with a different scale. <!-- zh: 在 Windows 上，Folio 的窗口现在在贴靠布局和贴靠助手、Alt+Tab 和任务视图中，以及任务栏的窗口预览上方都显示 Folio 的图标；窗口移到缩放比例不同的显示器上时，图标依然清晰。 -->
- When Folio starts, it removes the update entrances that point at a program that is gone: the sign-in entry an update leaves until it finishes, left behind by a copy of Folio that was deleted during its update. On Windows, Explorer's Show more options entry is now brought up to date only after an update has been kept, so the version you may go back to keeps its entry until then. <!-- zh: Folio 启动时，会移除指向已不存在程序的更新入口：更新在完成前会留下一个登录时运行的条目，若那份 Folio 在更新过程中被删除，这个条目就会遗留下来。在 Windows 上，资源管理器「显示更多选项」中的条目现在要等更新确认保留后才改为指向新版本，因此在那之前，你可能退回的版本仍保有它的条目。 -->
- On macOS, the hidden `.Folio.app.folio-update` folder an update leaves beside the app is removed once that app is gone: at the next start of any Folio of the same account, and by `brew uninstall --zap`. A folder whose update is unfinished, or that holds anything that is not Folio's, is left as it is. <!-- zh: 在 macOS 上，更新在应用旁留下的隐藏文件夹 `.Folio.app.folio-update`，会在该应用被删除后移除：同一账户下任何一份 Folio 下次启动时移除，`brew uninstall --zap` 也会移除。更新尚未完成的文件夹，或其中有不属于 Folio 的内容的文件夹，保持原样。 -->
- When Folio starts, an agent's hooks that point at a copy of Folio that is no longer there, or that this copy wrote in an older form, are pointed at this copy, so the agents go on marking tabs and resuming after an update; a notice says so once for each agent whose hooks pointed at the missing copy. Hooks of another copy that is still installed, or that is on a drive that is not connected, are left as they are, and so are your own changes to Folio's entries. When such hooks cannot be fixed, Settings > Agents says why. <!-- zh: Folio 启动时，指向已不存在的那份 Folio 的 agent hook，或这份 Folio 以旧格式写入的 hook，会改为指向这份 Folio，因此更新之后 agent 照常标记标签页、照常恢复会话；hook 曾指向那份已不存在的 Folio 的每个 agent，各有一条通知说明一次。仍安装着的另一份 Folio 的 hook，或位于未连接驱动器上的那份 Folio 的 hook，保持原样，你对 Folio 条目所做的改动也保持原样。这类 hook 无法修复时，设置 > Agent 会说明原因。 -->
- Codex 0.148 and later reach Folio through a Codex hook instead of its notify line, so Folio works beside another program that uses that line, such as Codex's computer use. Codex asks once to trust the hook. With an older Codex, Folio still adds its notify line, and Settings > Agents names the Codex version. A notify line an earlier Folio added keeps working as it is. The Codex row is not shown on when Codex will not run the hook, for example when hooks are switched off in Codex's config.toml. <!-- zh: Codex 0.148 及更高版本改为通过 Codex hook 通知 Folio，不再使用 notify 行，因此 Folio 可以与同样使用这一行的其他程序并存，例如 Codex 的 computer use。Codex 会询问一次是否信任这个 hook。对于较早版本的 Codex，Folio 仍添加它的 notify 行，设置 > Agent 会注明 Codex 的版本。早先的 Folio 添加的 notify 行照常有效。Codex 不会运行该 hook 时（例如在 Codex 的 config.toml 中关闭了 hook），Codex 一行不显示为开启。 -->
- On Windows, the first-run card no longer reads the agents' settings files while Folio's window is starting. It opens once Folio has checked the agents' hooks, which on a computer with Codex can be a moment later (Folio waits at most ten seconds for Codex to give its version). The card no longer offers to add an agent's hooks that Folio would then refuse to add, for example when Copilot's `folio.json` belongs to another program, when Claude Code's settings name one of Folio's hook keys twice, or when Folio tried to rewrite the hooks there when it started and was refused (the file could not be changed safely), and it now offers to rewrite hooks this copy of Folio wrote in an older form that it did not get to fix when it started, for example because an update was still on trial. <!-- zh: 在 Windows 上，首次运行的欢迎卡片不再在 Folio 窗口启动期间读取各 agent 的设置文件。它在 Folio 检查完各 agent 的 hook 之后打开，在装有 Codex 的电脑上可能稍晚一些（Folio 最多等十秒让 Codex 报告版本）。卡片不再提议添加 Folio 随后会拒绝添加的 hook，例如 Copilot 的 `folio.json` 属于另一个程序、Claude Code 的设置中重复写了 Folio 的某个 hook 键，或 Folio 启动时尝试改写那里的 hook 却被拒绝（文件无法安全修改）；对于这份 Folio 以旧格式写入、启动时未能修复的 hook（例如更新仍在试运行），卡片现在会提议改写。 -->
- A tab's blue dot no longer stands on every tab running Claude Code or Codex that you are not looking at. In a pane whose agent's hooks reach Folio, the dot now appears when the agent finishes a turn while you are elsewhere, goes away while Claude Code or Copilot works on its next turn (a Codex tab's dot waits until you look), and goes out when you look at the pane; an agent started from a shell prompt now gets the dot as well, and another agent's run inside it, such as `codex exec` from Claude Code, does not light it. <!-- zh: 标签页的蓝色圆点不再停留在每个运行 Claude Code 或 Codex、而你没在看的标签页上。在 agent 的 hook 能通知到 Folio 的窗格中，圆点现在在你看着别处、agent 结束一个回合时出现，在 Claude Code 或 Copilot 处理下一回合时消失（Codex 标签页的圆点要等你看过才消失），你看向该窗格时熄灭；在 shell 中启动的 agent 现在也有圆点，而在它内部运行的另一个 agent（例如 Claude Code 中运行的 `codex exec`）不会点亮圆点。 -->
- On Windows, the message boxes Folio shows now carry Folio's icon in Alt+Tab and on the taskbar, and the notice Folio shows as it stops while one of its windows is on the screen belongs to that window instead of appearing as a separate program on the taskbar. <!-- zh: 在 Windows 上，Folio 显示的消息框现在在 Alt+Tab 和任务栏中带有 Folio 的图标；Folio 停止时若有它的窗口在屏幕上，此时显示的提示属于那个窗口，不再在任务栏上作为单独的程序出现。 -->
- On Windows, when an uninstall stops because Folio's remover did not start in time, the remover's copy of Folio is now removed right away instead of staying in the Folio-uninstall folder until a later uninstall that removes data. <!-- zh: 在 Windows 上，卸载因 Folio 的移除程序未能及时启动而中止时，移除程序所用的那份 Folio 现在会立即删除，不再留在 `Folio-uninstall` 文件夹中，直到之后某次连同数据一起移除的卸载。 -->
- On Windows, when Folio starts, a line an older Folio wrote into your PowerShell profile is rewritten to the current line, which prints nothing when Folio's script is gone; nothing else in the file changes, a line you edited is left as it is, and nothing is changed while the PowerShell integration is off. Turning the integration on for an account whose data is still in the BetterTerminal folder now writes the line that loads that folder's script, and turning it on for a data folder outside `%APPDATA%` says why it cannot. <!-- zh: 在 Windows 上，Folio 启动时，会把旧版 Folio 写入你 PowerShell 配置文件的那一行改写为当前的写法，新的这一行在 Folio 的脚本不存在时什么也不输出；文件中的其他内容不变，你改过的行保持原样，PowerShell 整合关闭时不做任何改动。数据仍在 BetterTerminal 文件夹中的账户开启整合时，现在写入的是加载该文件夹中脚本的那一行；数据文件夹在 `%APPDATA%` 之外时开启整合，会说明为什么无法开启。 -->
- When a pane rings its bell, as many agents do when a turn has finished, Folio now announces it at once even while another pane in the same window is printing fast; it used to wait for that output to pause. <!-- zh: 窗格响铃时（许多 agent 在一个回合结束时会这样做），即使同一窗口中另一个窗格正在快速输出，Folio 现在也会立即发出提醒；以前要等那些输出停下来才提醒。 -->
- In a Markdown preview, a page holding a very long paragraph written over many lines now opens, and takes each keystroke anywhere in it, in time that grows with the paragraph's length rather than with its square. <!-- zh: 在 Markdown 预览中，若页面里有一个分多行写成的很长的段落，现在打开该页面、在页面中任意位置按键所需的时间，随段落长度增长，而不再随长度的平方增长。 -->
- A pane whose scrollback is full (100,000 lines by default) now takes in new lines about as fast as before it filled; a program that went on printing past that point used to make each line cost about twenty times as much, which kept the window busy for most of every second. <!-- zh: 回滚区已满（默认 10 万行）的窗格，现在接收新行的速度与回滚区填满之前大致相同；以前程序在此之后继续输出时，每一行的开销约为原来的二十倍，窗口每秒大部分时间都在忙于处理。 -->
- A pane no longer keeps a second copy of everything it prints once it has been resized, which a split, a window resize or the layout a new pane gets all do: the copy grew by about 6 KB for each long line until the pane was closed or resized again, and resizing it again also put that earlier output into its scrollback a second time. <!-- zh: 窗格改变大小后（拆分窗格、调整窗口大小、新窗格加入布局都会改变窗格大小），不再为它输出的全部内容另存一份副本：以前这份副本每遇到一个长行约增长 6 KB，直到窗格关闭或再次改变大小；再次改变大小时，之前的那些输出还会第二次放进它的回滚区。 -->
- After a pane is resized while its program keeps writing (an agent at work, a progress bar), formulas are typeset again within a second, and the pane no longer keeps a growing second copy of everything printed since. <!-- zh: 程序持续输出时（例如正在工作的 agent、进度条）改变窗格大小后，公式现在会在一秒内重新排版，窗格也不再为此后输出的全部内容另存一份不断增长的副本。 -->

### Known issues

- Folio 0.4.8 on Windows cannot update itself to this version: the certificate that signed it was revoked after its release, and it checks its own signature before an update, so its card says "The update is not verified." and nothing is changed. Download the zip from the release page and unpack it over your Folio folder; your settings stay. A copy installed with Scoop takes it with `scoop update folio`. <!-- zh: Windows 上的 Folio 0.4.8 无法自行更新到此版本：为它签名的证书在发布后被吊销，而它在更新前会校验自身的签名，因此卡片显示「更新未通过验证。」，Folio 没有做任何改动。请从发布页下载 zip，解压覆盖原来的 Folio 文件夹，设置会保留。用 Scoop 安装的副本，运行 `scoop update folio` 即可。 -->
- This Windows version is not signed, which the `-unsigned` in its archive's name says: SmartScreen warns before the first start and names no publisher, and Settings > About > Version says the copy is not signed. The release statement published with it vouches that the files are the ones released. <!-- zh: 这个 Windows 版本没有签名，压缩包名称中的 `-unsigned` 即表示这一点：首次启动前 SmartScreen 会发出警告，发布者显示为「未知发布者」；设置 > 关于 >「版本」会注明这份 Folio 没有签名。随版本发布的发布声明担保这些文件就是发布的文件。 -->
- Folio 0.4.7 and 0.4.6 on Windows cannot update themselves to this version either: they take only a signed archive, and their card says "Download stopped."; nothing is changed. Install it by hand. <!-- zh: Windows 上的 Folio 0.4.7 和 0.4.6 也无法自行更新到此版本：它们只接受已签名的压缩包，卡片显示「下载已停止。」，Folio 没有做任何改动。请手动安装。 -->
- With Smart App Control on, Windows does not start this version. On Windows 11, Folio cannot be put on the first page of Explorer's menu with it, because Windows registers only a signed package; an entry an earlier version added keeps working. <!-- zh: 开启「智能应用控制」时，Windows 不会启动此版本。在 Windows 11 上，此版本无法把 Folio 加入资源管理器右键菜单的第一级，因为 Windows 只注册已签名的包；早先版本加入的菜单项照常可用。 -->
- Updating from 0.4.6 still uses 0.4.6's updater: on macOS, do not open Folio while the update is finishing, or 0.4.6 may come back although 0.4.10 works. <!-- zh: 从 0.4.6 更新仍使用 0.4.6 的更新器：在 macOS 上，更新收尾时手动打开 Folio，更新器可能把正常运行的 0.4.10 换回 0.4.6。 -->
- macOS: the first self-update makes macOS show its "…software was added that can run in the background" notice for Folio's login item; it is the updater's recovery entry and is removed once the update finishes. <!-- zh: macOS：首次自行更新时，macOS 会提示"已添加可在后台运行的软件"；该登录项是更新器的恢复入口，更新完成后自动移除。 -->
- A copy installed with Homebrew before 0.4.8 takes this update with `brew upgrade`; from then on it updates itself from About. <!-- zh: 0.4.8 之前用 Homebrew 安装的副本，这次更新请用 `brew upgrade`；之后即可在关于页中自行更新。 -->
- Windows, with PowerShell 7 installed from the Microsoft Store: if Folio is ended from outside or crashes at the moment it starts that PowerShell to learn about it, the PowerShell can stay behind, paused, until it is ended in Task Manager. macOS: after a force quit or a crash, a command Folio had started to learn about the machine finishes on its own instead of being stopped. <!-- zh: Windows，从微软商店安装了 PowerShell 7 时：如果 Folio 恰在启动该 PowerShell 以了解其信息时被外部结束或崩溃，该 PowerShell 可能暂停并一直留在后台，直到在任务管理器中结束它。macOS：Folio 被强制退出或崩溃后，它为了解本机环境而启动的命令会自行运行结束，而不是被停止。 -->

### Internal

- On Windows, when the computer restarts, shuts down or signs out, Folio's log now says whether the layout it saved had reached the disk before Windows ended Folio, and the log's lines up to that point are written out before Windows ends Folio, waiting at most one second for them. <!-- zh: 在 Windows 上，电脑重启、关机或注销时，Folio 的日志现在会记录它保存的布局在 Windows 结束 Folio 之前是否已写入磁盘；到那一刻为止的日志行也会在 Windows 结束 Folio 之前写出，最多为此等待一秒。 -->
- On macOS, when you log out, restart or shut down, or quit Folio from the Dock, Folio's log now says whether the layout it saved had reached the disk, and the log's lines up to that point are written out before macOS ends Folio, waiting at most one second for them. <!-- zh: 在 macOS 上，注销、重启或关机时，或从程序坞退出 Folio 时，Folio 的日志现在会记录它保存的布局是否已写入磁盘；到那一刻为止的日志行也会在 macOS 结束 Folio 之前写出，最多为此等待一秒。 -->
- When Folio refuses a paste, it now writes the reason to its diagnostics log, and each terminal paste's clipboard read records what it found, so a refusal that showed only a short notice can be traced afterwards. <!-- zh: Folio 拒绝一次粘贴时，现在会把原因写入诊断日志；每次向终端粘贴读取剪贴板时，也会记下读到了什么，因此只显示过简短提示的拒绝事后也能追查。 -->

## 0.4.8-preview — 2026-10-23

### Added

- The file search in the palette is kept current in the background, so its rows are ready when it opens. <!-- zh: 搜索面板中的文件搜索现在在后台保持更新，打开时结果已经就绪。 -->
- Programs installed while Folio runs appear in + and the default profile without opening a menu; a drive that arrives is read where a folder was waiting for it. <!-- zh: Folio 运行期间安装的程序无需打开菜单即出现在 + 菜单和默认配置文件中；驱动器接入后，等待它的文件夹随即被读取。 -->
- On macOS, a drive that mounts is read where a folder was waiting for it, and a changed system language reaches new panes. <!-- zh: macOS 上，磁盘挂载后，等待它的文件夹随即被读取；系统语言更改后，新窗格随之使用新语言。 -->
- A Folio installed with Homebrew now updates itself in place from About, like a copy you dragged to Applications; Homebrew keeps managing and uninstalling it. <!-- zh: 用 Homebrew 安装的 Folio 现在也能在关于页中就地更新，和拖进应用程序文件夹的副本一样；Homebrew 仍负责管理和卸载。 -->
- After a graphics failure, Folio tells you at its next start where it kept your unsaved edit, with a button that opens the folder. <!-- zh: 图形故障之后，Folio 下次启动时会告诉你未保存的编辑保留在哪里，并附一个打开该文件夹的按钮。 -->

### Changed

- The first formula or picture after Folio starts takes a moment longer (about two seconds on a Mac), because the formula engine now loads when it is first needed rather than at startup. <!-- zh: Folio 启动后的第一个公式或图片会多花一点时间（Mac 上约两秒），因为公式引擎现在在首次需要时才加载，而不是在启动时。 -->
- A preview on a drive that cannot replace a file in one step (such as some USB sticks and memory cards) is saved by writing a copy beside the file and renaming it over the file, and the first save on each such drive says so. A change another program made to the file before the save is not written over, but one made between the save's last check of the file and the rename is. Settings, shortcuts, profiles and pins on such a drive are still not saved. <!-- zh: 在无法一步替换文件的磁盘上（如部分 U 盘和存储卡），预览改为先在文件旁写一份副本、再重命名覆盖原文件来保存，每个这样的磁盘上第一次保存时会说明。其他程序在保存之前对文件做的改动不会被覆盖，但在保存最后一次检查文件与重命名之间做的改动会被覆盖。这类磁盘上的设置、快捷键、配置文件和钉住条目仍不会保存。 -->
- Changes to settings.json, keybindings.json, profiles.json and pins.json saved in another editor while Folio runs take effect without a restart, and a change made in Folio at the same time is kept beside them; when both change the same value, or give one key to two shortcuts, the file wins, and one card names what came from disk. <!-- zh: Folio 运行期间在其他编辑器中保存的 settings.json、keybindings.json、profiles.json 和 pins.json 改动无需重启即可生效，同时在 Folio 中所做的改动也一并保留；两边改了同一个值，或把同一个键分给两个快捷键时，以文件为准，并由一张卡片列出哪些取自磁盘。 -->
- A keybindings.json that says it was written on Windows or Linux no longer reads `Cmd+` there, and one written on macOS no longer reads `Win+`; such a line now reads as the other system's key on that system, and a file with no recorded system still reads both. <!-- zh: 注明写于 Windows 或 Linux 的 keybindings.json 在那些系统上不再把 `Cmd+` 当作本系统的键，注明写于 macOS 的也不再把 `Win+` 当作本系统的键；这样的行现在按另一系统的对应键读取，未注明系统的文件仍两种都读。 -->
- Quitting first saves any change to settings, shortcuts, profiles or pins that is not on disk yet. If one cannot be saved or kept in the recovered folder, Folio stays open and a card names the file, with a button to leave without that change; quitting again tries again. <!-- zh: 退出前，Folio 先保存设置、快捷键、配置文件或钉住条目中尚未写入磁盘的改动。某项改动既无法保存、也无法保留到 `recovered` 文件夹时，Folio 保持打开，由一张卡片指明该文件，并提供放弃这项改动直接退出的按钮；再次退出会再试一次。 -->
- If Folio stops after a failure with such a change unsaved, the change is kept in the recovered folder; if it cannot be kept anywhere, the system's own message says so. <!-- zh: Folio 因故障停止时若有这类改动未保存，改动会保留在 `recovered` 文件夹中；哪里都无法保留时，由系统自己的消息框说明。 -->
- In a Windows PowerShell pane, Folio now uses its own copy of Microsoft's PSReadLine 2.4.5, so a long command you are still typing stays in one piece when the pane is resized. It is kept in Folio's own folder and used by Folio's panes only: nothing is installed for the rest of your account, nothing is asked, and Windows Terminal and other windows keep the PSReadLine they have. <!-- zh: Windows PowerShell 窗格现在使用 Folio 自带的一份微软 PSReadLine 2.4.5，调整窗格大小时，正在输入的长命令不再错乱。它放在 Folio 自己的文件夹中，只供 Folio 的窗格使用：不为账户的其他部分安装任何东西，也不询问，Windows Terminal 和其他窗口仍使用原有的 PSReadLine。 -->
- If an earlier Folio installed its PSReadLine into Documents, Folio no longer uses or updates it; Settings ▸ Terminal offers to remove it from Documents while it is there, and uninstalling Folio removes it. <!-- zh: 旧版 Folio 若在「文档」中装过它的 PSReadLine，Folio 不再使用或更新它；它还在时，设置 ▸ 终端会提供从「文档」移除，卸载 Folio 时也会将它移除。 -->
- The formula's right-click menu and the picture filter in the Windows file chooser take their words from Folio's interface language, as the rest of Folio does. <!-- zh: 公式的右键菜单和 Windows 文件选择框中的图片筛选项，现在与 Folio 其他部分一样使用 Folio 的界面语言。 -->
- On macOS and Linux, a profile that asks for PowerShell 7 now finds a `pwsh` on `PATH` (it used to find nothing outside Windows). <!-- zh: macOS 和 Linux 上，要求 PowerShell 7 的配置文件现在能找到 `PATH` 中的 `pwsh`（以前在 Windows 以外什么也找不到）。 -->
- A copy installed with winget still updates with `winget upgrade`; the card is for zip, scoop and Homebrew copies. <!-- zh: 用 winget 安装的副本仍通过 `winget upgrade` 更新；更新卡片用于 zip、scoop 和 Homebrew 安装的副本。 -->
- A Homebrew-installed copy is recognized from Homebrew's own record even when an official cask does not add Folio's install attributes. <!-- zh: 即使官方 cask 没有添加 Folio 的安装属性，用 Homebrew 安装的副本也能根据 Homebrew 自己的记录识别。 -->
- A long address in a web pane shows its site and page instead of being cut off: the middle of the path folds into …, and a narrow pane keeps the site. <!-- zh: 网页窗格中的长地址显示站点和页面，不再被截断：路径中段折叠为 …，窄窗格保留站点。 -->
- What you install or change while Folio runs is seen without a restart: a Copilot CLI (or the Node.js it needs) on the Agents page, a display's refresh rate, a keyboard layout that moves the summon key, and a new `CLAUDE_CONFIG_DIR`, `CODEX_HOME` or `COPILOT_HOME`; files added inside folded folders appear the next time you open the command palette, a picture that was not ready the first time you hovered it shows on the next hover, and on macOS a font installed while Folio runs can be chosen and used. <!-- zh: Folio 运行期间安装或更改的内容无需重启即可识别：Agent 页上的 Copilot CLI（或它所需的 Node.js）、显示器刷新率、改变快捷终端快捷键位置的键盘布局，以及新的 `CLAUDE_CONFIG_DIR`、`CODEX_HOME` 或 `COPILOT_HOME`；折叠文件夹中新增的文件在下次打开搜索面板时出现，首次悬停时未就绪的图片在下次悬停时显示；macOS 上，Folio 运行期间安装的字体可以选用。 -->
- Folio's window no longer waits while Folio looks for installed programs: usually the shell is already running when the window first appears, but on the first start after the computer boots (or when `PATH` holds a slow network folder) the window opens first, its tab says "Terminal", and whatever you type is held until the shell starts. <!-- zh: Folio 查找已安装程序时，窗口不再等待：通常窗口出现时 shell 已在运行；但在开机后首次启动时（或 `PATH` 中有较慢的网络文件夹时），窗口先打开，标签页显示「终端」，输入的内容会保留到 shell 启动。 -->
- Folio's window now appears before its shells have started, instead of waiting for each one: on a slow start a tab shows its profile's name (or "Terminal") and whatever you type is kept until the shell is ready. If a shell cannot start, Folio says why and keeps running. <!-- zh: Folio 的窗口现在会在 shell 启动前出现，不再逐个等待：启动较慢时，标签页显示配置文件名称（或「终端」），输入的内容保留到 shell 就绪。shell 无法启动时，Folio 说明原因并继续运行。 -->

### Removed

- The PSReadLine row on Settings ▸ Terminal, and the card that offered to install PSReadLine when a Windows PowerShell tab opened: there is nothing to install any more. <!-- zh: 设置 ▸ 终端中的 PSReadLine 行，以及打开 Windows PowerShell 标签页时提供安装 PSReadLine 的卡片：已无需安装任何东西。 -->

### Fixed

- When an update could not be finished and Folio opened from the copy it keeps for that case, the window now shows the card that says the update is not finished and names its folder, as the installed Folio's window does. <!-- zh: 更新无法完成、Folio 从为此保留的副本打开时，窗口现在也会显示说明更新未完成并指明其文件夹的卡片，与已安装的 Folio 窗口一致。 -->
- On Windows, an update is no longer rolled back, or left unfinished, because an antivirus or another program held one of Folio's files for a moment while the update moved it into place or back: Folio waits up to ten seconds for each file, and if one stays held, the card names that file, with the error Windows gave. <!-- zh: Windows 上，更新把 Folio 的文件移入或移回时，杀毒软件或其他程序短暂占用其中某个文件，不再导致更新回滚或无法完成：Folio 对每个文件最多等待十秒；某个文件一直被占用时，卡片会指明该文件，并附上 Windows 给出的错误。 -->
- The copy Folio opens when an update could not be finished is no longer offered that update and no longer checks for updates; before, an update started from it would have been prepared inside that copy's folder instead of the installed Folio's. <!-- zh: 更新无法完成时 Folio 打开的那份副本不再提供该更新，也不再检查更新；以前从它开始的更新会准备在该副本的文件夹中，而不是已安装的 Folio 的文件夹中。 -->
- On Windows, saving over a recording or another file right after Folio has shown it is no longer refused because Folio still has the file open. <!-- zh: Windows 上，在 Folio 显示录制文件或其他文件之后立即覆盖保存，不再因 Folio 仍打开着该文件而被拒绝。 -->
- A window no longer keeps one processor busy after a clock it was waiting for has passed (most often an agent's pane in a tab not on screen), which under a heavy CPU load left the terminal slow to draw and scroll. <!-- zh: 窗口等待的时刻过去之后，不再让一个处理器核心一直忙碌（最常见于不在屏幕上的标签页中的 agent 窗格）；这在 CPU 负载很高时曾让终端绘制和滚动变慢。 -->
- A PDF previewed in a pane on a display scaled to 125 %, 150 % or 175 % no longer shows letters of uneven weight and words with gaps in them. On such a display the PDF viewer's own controls are drawn larger than before (a third larger at 150 %), and its toolbar is shortened in panes narrower than about 1800 pixels at 150 %, shortened again below about 1150, and may not be shown at all. A pane resized after a PDF is opened does not re-fit the page to its new width until the PDF is opened again, as in earlier versions. <!-- zh: 在缩放为 125%、150% 或 175% 的显示器上，窗格中预览的 PDF 不再出现笔画粗细不均、单词中间断开的文字。在这类显示器上，PDF 查看器自身的控件比以前画得更大（150% 时大三分之一）；150% 时，窗格窄于约 1800 像素时工具栏会缩短，窄于约 1150 像素时再缩短，也可能完全不显示。PDF 打开后再调整窗格大小，页面不会按新的宽度重新排布，重新打开该 PDF 才会；以前的版本也是如此。 -->
- When Folio cannot save your window layout (a full disk, a folder that became read-only), it tells you once and stops trying again every couple of seconds; it tries again at your next change and when you quit. <!-- zh: Folio 无法保存窗口布局时（磁盘已满、文件夹变为只读），只提示一次，不再每隔几秒重试；下次改动时和退出时会再试。 -->
- A picture that could not be loaded is no longer read again and again while the window holds many other pictures. <!-- zh: 窗口中有许多其他图片时，无法载入的图片不再被反复读取。 -->
- A GIF caught while it was being written plays once the write finishes. <!-- zh: 正在写入时被打开的 GIF，写入完成后即可播放。 -->
- A GIF that changes while it is being opened shows its new contents, not the old ones. <!-- zh: 打开过程中发生变化的 GIF 显示新内容，不再显示旧内容。 -->
- A picture that changes while it is being read shows its new contents, not the old ones. <!-- zh: 读取过程中发生变化的图片显示新内容，不再显示旧内容。 -->
- An update is no longer undone because the new version's note that it started properly was refused for a moment (another program holding the folder, say); Folio tries again about four times a second, for up to about fifteen minutes, or for as long as it takes when the new version has to confirm the update itself. <!-- zh: 新版本记录自己已正常启动的写入被短暂拒绝时（例如另一个程序占用了文件夹），更新不再被撤销：Folio 每秒重试约四次，最长约十五分钟；需要新版本自己确认更新时，则一直重试到写入为止。 -->
- On the Git page, presses in one repository run one after another and never wait for work in another repository, and a press Folio could not carry out says so and lets its row go instead of leaving it dimmed. <!-- zh: Git 页上，同一仓库中的操作依次执行，不再等待其他仓库的工作；Folio 无法执行的操作会加以说明并恢复该行，不再让它一直变暗。 -->
- After an update, Folio no longer says that changes made while the new version was being tried were not kept when they were, in a rare case where the disk took the note but would not confirm it. <!-- zh: 更新之后，在磁盘已写入记录却不予确认的少见情况下，Folio 不再误报新版本试运行期间所做的更改没有保留。 -->
- On Windows, the card that says changes were not kept, or that the update was undone, is no longer shown on two starts in a row when the update was finished as Folio opened. <!-- zh: Windows 上，更新在 Folio 打开时完成后，说明更改没有保留或更新已撤销的卡片不再在连续两次启动时都显示。 -->
- A Git page that is docked, popped out or moved to another tab while git is still working on it now gets the answer: its dimmed rows come back and a checkout it started no longer blocks the next one. <!-- zh: git 仍在处理时被停靠、弹出或移到另一个标签页的 Git 页，现在能收到结果：变暗的行会恢复，它发起的检出不再阻塞下一次检出。 -->
- A slow checkout or other git action in one repository no longer holds up the Git pages of other repositories: their files and branches are read while it runs. <!-- zh: 某个仓库中缓慢的检出或其他 git 操作不再拖住其他仓库的 Git 页：它运行期间，其他仓库的文件和分支照常读取。 -->
- A diff or a file at a commit opened from a Git page now shows up even when that page is closed, or its tab merged into another, before git answers; if Folio's git reading has stopped, the pane says it was not loaded instead of "Loading…" for ever, and opening it again tries again. <!-- zh: 从 Git 页打开的差异或某次提交时的文件，即使在 git 回答前该页已关闭、或其标签页已并入另一个，现在也会显示；Folio 的 git 读取已停止时，窗格显示未载入，不再一直显示「载入中…」，再次打开即会重试。 -->
- A panic in one picture or formula no longer ends Folio; that picture or formula stays as it was and is tried again after the next change in its pane. <!-- zh: 某个图片或公式内部崩溃不再导致 Folio 退出；该图片或公式保持原样，在其窗格下次变化后重试。 -->
- Saving a preview no longer holds the window while the disk writes, and a save over a file another program changed within the same second now notices it and leaves that program's text on the disk instead of writing over it. <!-- zh: 保存预览时，窗口不再等待磁盘写入；其他程序在同一秒内改动过的文件，保存时现在能察觉，并保留该程序写入的内容，不再覆盖。 -->
- A video that never finishes loading now says so after ten seconds instead of showing a player that never starts, and a video that declares no length shows "No length" on its bar instead of a clock stuck at 0:00. <!-- zh: 一直加载不完的视频现在会在十秒后说明，不再显示一个永远不开始的播放器；没有声明时长的视频在进度条上显示「无时长」，不再显示停在 0:00 的时间。 -->
- On Windows, Esc reaches Codex and other programs every time; it was sometimes lost after a key such as Shift+Enter or Shift+Tab, and so were Ctrl+[ and some Alt keys (Alt+[ and Alt+], for example). <!-- zh: Windows 上，Esc 每次都能送达 Codex 和其他程序；以前在 Shift+Enter 或 Shift+Tab 等按键之后有时会丢失，Ctrl+[ 和部分 Alt 组合键（如 Alt+[ 和 Alt+]）也是。 -->
- File paths printed by Cygwin's bash (`/cygdrive/c/…`), by a WSL profile without shell integration, and by a WSL distribution's own launcher are now links, as in Git Bash and WSL panes. <!-- zh: Cygwin 的 bash 打印的文件路径（`/cygdrive/c/…`），以及未启用 shell 整合的 WSL 配置文件和 WSL 发行版自带启动器打印的路径，现在都是链接，与 Git Bash 和 WSL 窗格一致。 -->
- A path pasted into a Cygwin bash pane is now written as `/cygdrive/c/…`, which Cygwin can open. <!-- zh: 粘贴到 Cygwin bash 窗格中的路径现在写成 Cygwin 能打开的 `/cygdrive/c/…`。 -->
- A pane whose shell could not start and fell back to another one now reads the paths printed in it in the spelling of the shell that started, not of the one that was asked for. <!-- zh: shell 无法启动、改用另一个 shell 的窗格，现在按实际启动的 shell 的写法识别其中打印的路径，不再按原本请求的 shell。 -->
- A profile that starts WSL through `bash.exe` now gets shell integration, with the script named in a path WSL can open instead of a Windows path. A profile that starts a distribution's own launcher no longer hands it a Windows path it cannot open. In both, the profile's own environment variables and Folio's terminal variables now reach the shell. <!-- zh: 通过 `bash.exe` 启动 WSL 的配置文件现在也有 shell 整合，脚本以 WSL 能打开的路径给出，而不是 Windows 路径。启动发行版自带启动器的配置文件，不再交给它一个它打不开的 Windows 路径。两种情况下，配置文件自己的环境变量和 Folio 的终端变量现在都会传给 shell。 -->
- On macOS, an update that is ready to install is written fully to disk before Folio records it as ready, so a power cut cannot leave a half-written update behind a ready one. <!-- zh: macOS 上，待安装的更新会先完整写入磁盘，Folio 再将其记为就绪，因此断电不会留下一个标为就绪却只写了一半的更新。 -->
- When an update check gets an answer but cannot save it, other open copies of Folio no longer ask GitHub again the same day. <!-- zh: 更新检查收到回答却无法保存时，其他打开着的 Folio 不再在同一天再次询问 GitHub。 -->
- Folio no longer runs a helper program (Git, PowerShell, a macOS update tool) that it could not stop again, so none can be left running behind it; on macOS, an update tool that runs too long is now reported with what it had printed. <!-- zh: Folio 不再运行它无法再停止的辅助程序（Git、PowerShell、macOS 的更新工具），因此不会有辅助程序在它之后继续运行；macOS 上，运行过久的更新工具现在会连同它已输出的内容一起报告。 -->
- A change to settings, shortcuts, profiles or pins that cannot be saved is now reported while Folio runs, not only at startup. <!-- zh: 设置、快捷键、配置文件或钉住条目的改动无法保存时，现在在 Folio 运行期间就会报告，不只在启动时。 -->
- Folio no longer overwrites an edit you save in another editor at the moment Folio saves the same settings, shortcuts, profiles or pins file, and no longer replaces such a file when it is a link or has a second name; it says the file could not be saved instead. <!-- zh: 你在其他编辑器中保存的改动，恰逢 Folio 保存同一个设置、快捷键、配置文件或钉住条目文件时，不再被 Folio 覆盖；这类文件是链接或有第二个名称时，Folio 也不再替换它，而是说明文件无法保存。 -->
- A line a link asked to jump to, still waiting for its file, is no longer applied to a different file opened onto the same pane. <!-- zh: 链接要求跳转到的行在等待其文件时，不再被套用到同一窗格中打开的另一个文件上。 -->
- On macOS the window buttons stay on Folio's bar after a tab switch or a title change. <!-- zh: macOS 上，切换标签页或标题变化后，窗口按钮仍留在 Folio 的标题栏上。 -->
- Pasting while the files column, a read-only preview or a switcher menu has the keyboard no longer types the clipboard into the shell behind it. <!-- zh: 键盘焦点在文件列、只读预览或切换菜单上时粘贴，不再把剪贴板内容输入到后面的 shell 中。 -->
- Renaming a file can no longer replace another file that takes the new name at the same moment. <!-- zh: 重命名文件时，不再可能替换掉同一时刻取得该新名称的另一个文件。 -->
- When the Git page has more changed files than it lists, it now says so even if none of them are untracked. <!-- zh: Git 页上改动的文件多于列出的数量时，即使其中没有未跟踪的文件，现在也会说明。 -->
- A conflicted file on the Git page shows its hover preview again. <!-- zh: Git 页上有冲突的文件重新显示悬停预览。 -->
- A Git refusal notice in a Chinese window is now in Chinese. <!-- zh: 中文界面中，Git 的拒绝提示现在是中文。 -->
- A diff or an old version of a file that is not UTF-8 is marked as not shown exactly, and a UTF-16 file reads correctly. <!-- zh: 非 UTF-8 文件的差异或旧版本会标明未能原样显示，UTF-16 文件能正确读取。 -->
- With "one screen at a time" scrolling on, a notch over the commit graph moves one screenful instead of a distance that depended on the number of commits. <!-- zh: 系统设置为「一次滚动一个屏幕」时，在提交图上滚动一格移动一屏，不再移动随提交数量而变的距离。 -->
- On a Mac, the card-scroll hint and the reserved rows in Shortcuts say Option instead of Alt. <!-- zh: Mac 上，滚动卡片内容的提示和快捷键页中的保留行写 Option，不再写 Alt。 -->
- On a Mac, the note under the reserved rows in Shortcuts says Option+arrow instead of Alt+arrow. <!-- zh: Mac 上，快捷键页保留行下方的说明写 Option+方向键，不再写 Alt+方向键。 -->
- A link or page the system cannot open now says why: no program to open it, not found, or access denied — "no program to open it" only when that is so. <!-- zh: 系统无法打开的链接或页面现在会说明原因：无程序可打开、找不到或拒绝访问——只有确实如此时才显示「无程序可打开」。 -->
- On a Mac, the terminal opens in Menlo when no font is chosen, as it does after the choice is cleared, and symbols and emoji are drawn from Apple Symbols and Apple Color Emoji. <!-- zh: Mac 上，未选择字体时终端使用 Menlo，与清除选择后一致；符号和 emoji 取自 Apple Symbols 和 Apple Color Emoji。 -->
- On a keyboard layout that is not Latin, such as Russian or Greek, copy, cut, paste and select all in an edited file and M in the video player work by the key's position. <!-- zh: 在俄语、希腊语等非拉丁键盘布局下，编辑文件时的复制、剪切、粘贴、全选，以及视频播放器中的 M 键，都按按键位置生效。 -->
- A profile's environment table in Settings lists every variable Folio sets for its sessions, such as TERM and TERM_PROGRAM_VERSION, not three of them. <!-- zh: 设置中配置文件的环境变量表列出 Folio 为其会话设置的每个变量，如 TERM 和 TERM_PROGRAM_VERSION，不再只列三个。 -->
- The pane strip's "more do not fit" line is part of the translated text. <!-- zh: 窗格条上「还有 N 个放不下」这一行现在随界面语言显示。 -->
- A space can be typed into the commit graph's search and the Git branch prompt, and Ctrl+Backspace deletes a word in every one-line box. <!-- zh: 提交图的搜索框和 Git 分支名输入框中可以输入空格；Ctrl+Backspace 在所有单行输入框中删除一个词。 -->
- A fault while a new pane's shell is starting, or while settings, shortcuts, profiles or pins are being saved, no longer closes Folio: the pane says its shell could not start, and the save is reported as not done. <!-- zh: 新窗格的 shell 启动期间，或保存设置、快捷键、配置文件、钉住条目期间出现内部故障，不再关闭 Folio：窗格说明其 shell 未能启动，保存则报告为未完成。 -->
- Web page thumbnails on the focus cards now appear at display scales above 200%. <!-- zh: 显示缩放高于 200% 时，卡片列中的网页缩略图现在也会显示。 -->
- On a Mac, the names of Chinese fonts in Settings follow the system language. <!-- zh: Mac 上，设置中中文字体的名称随系统语言显示。 -->
- A wrapped table row in accented Latin, Cyrillic, Greek or Korean keeps the space between its words, and a formula block next to Japanese or Korean prose is no longer drawn as a formula. <!-- zh: 以带重音的拉丁文、西里尔文、希腊文或韩文书写的表格行换行后，词与词之间的空格得以保留；与日文或韩文正文相邻的公式块不再被画成公式。 -->
- A system shell that replaces one which stopped during startup now opens at the pane's current size, even when the window was resized while the replacement was starting. <!-- zh: 启动中途停止的 shell 由系统 shell 替代时，替代的 shell 现在以窗格当前的大小打开，即使替代 shell 启动期间窗口被调整过大小。 -->
- Folio keeps one `session.prev.json` copy of the layout it saw at startup, so a useful earlier layout remains available if a later session save goes wrong. <!-- zh: Folio 会在 `session.prev.json` 中保留启动时看到的一份布局；之后的会话保存若出错，仍可找回此前有用的布局。 -->
- A shell that stops as Folio starts no longer removes its restored pane or tab: Folio falls back to the system shell when it can, or keeps the shell's output and the pane in place. <!-- zh: Folio 启动时随即停止的 shell 不再让恢复的窗格或标签页消失：Folio 能改用系统 shell 时就改用，否则保留该 shell 的输出和窗格。 -->
- The diagnostics log now says when a pane's shell exits and why Folio's last window closed. <!-- zh: 诊断日志现在记录窗格的 shell 何时退出，以及 Folio 最后一个窗口为何关闭。 -->
- An invisible window Folio kept in reserve for web pages no longer swallows clicks at the top-left of your main screen. <!-- zh: Folio 为网页预备的隐形窗口不再吞掉主屏幕左上角的点击。 -->
- A web page that answers with an error, such as 404 Not Found, shows the page the server sent instead of a card saying it could not be opened; the card is for an address that could not be reached at all. <!-- zh: 网页返回错误（如 404 Not Found）时，现在显示服务器发来的页面，不再显示无法打开的卡片；卡片只用于完全无法访问的地址。 -->
- With `BT_ATTENTION_TRACE` set, a request still standing in a pane is now closed in the trace when its window closes or Folio quits, as it already was when the pane or its tab closed. <!-- zh: 设置了 `BT_ATTENTION_TRACE` 时，窗格中仍未结束的请求，现在在其窗口关闭或 Folio 退出时也会在跟踪记录中结束，与窗格或其标签页关闭时一样。 -->
- `folio --with-environment` opens a tab that keeps the environment of the terminal you started it from — an activated Python or conda environment, a developer prompt — also when Folio is already running. <!-- zh: `folio --with-environment` 打开的标签页沿用启动它的终端的环境——已激活的 Python 或 conda 环境、开发者命令行——Folio 已在运行时也一样。 -->
- A link an agent printed with a stray full-width mark after it, such as `http://example.com：`, now opens the right address, and a link Folio will not open says why — the address is invalid, it is blocked, or no program opens it — instead of always saying it was blocked. <!-- zh: agent 打印的链接后面多了一个全角符号（如 `http://example.com：`）时，现在打开正确的地址；Folio 不打开的链接会说明原因——地址无效、已拦截或无程序可打开——不再一律显示已拦截。 -->
- A folder that could not be watched is read again at the next sync; opening and closing folder watches no longer waits in the window. <!-- zh: 无法监视的文件夹会在下次同步时重新读取；开始和停止监视文件夹不再让窗口等待。 -->
- On a Mac with two copies of Folio installed, opening the second one joins the one already running instead of opening a window that saves nothing; this includes the copy an update restores after it fails. <!-- zh: Mac 上装有两份 Folio 时，打开第二份会并入已在运行的那份，不再打开一个什么都不保存的窗口；更新失败后恢复的那份也是如此。 -->
- An unsaved edit in a preview survives Folio stopping on a graphics failure: it is saved to its file, or, when the file cannot be written or was changed by another program, kept as a copy in Folio's `recovered` folder, and `diagnostics.log` says where. <!-- zh: Folio 因图形故障停止时，预览中未保存的编辑不会丢失：写回原文件；文件无法写入或已被其他程序改动时，在 Folio 的 `recovered` 文件夹中保留一份副本，`diagnostics.log` 记下位置。 -->
- Closing the last window no longer throws away an unsaved edit in the summoned terminal: Folio shows it and asks first, and Cancel keeps the window open. <!-- zh: 关闭最后一个窗口时，快捷终端中未保存的编辑不再被丢弃：Folio 先显示它并询问，选取消则窗口保持打开。 -->
- Enabling and undoing the PowerShell integration from two windows never removes your own line from your PowerShell profile: if the profile changed since the page looked at it, Folio changes nothing and asks you to reload the page. <!-- zh: 从两个窗口启用和撤销 PowerShell 整合，不再删掉 PowerShell 配置文件里你自己写的行：此页读取之后配置文件若有改动，Folio 不做修改，并提示重新加载此页。 -->
- Uninstalling Folio while an update's new version is still being tried no longer leaves a `folio-trial-…` folder behind in your temporary folder. <!-- zh: 更新的新版本仍在试运行时卸载 Folio，不再在临时文件夹中留下 `folio-trial-…` 文件夹。 -->
- The card after an unfinished update says what happened — that the update stopped before the new version started, or that it did not finish while the new version is already running — instead of always saying the new version did not start. <!-- zh: 未完成的更新之后，卡片说明实际发生了什么——更新在新版本启动前停止，或新版本已在运行而更新未完成——不再一律显示新版本未能启动。 -->
- If you change a setting in the first window of a new version and the update is only finished later, the next start says those changes were not kept, instead of losing them without a word. <!-- zh: 在新版本的第一个窗口中改了设置、更新却稍后才完成时，下次启动会说明这些更改没有保留，不再无声丢失。 -->
- On a Mac, Folio now says when changes made during an update's trial were not kept. <!-- zh: Mac 上，更新试运行期间所做的更改没有保留时，Folio 现在会说明。 -->
- If an update is undone after you already used the new version, Folio says that your changes from it were not kept, instead of only saying the previous version was restored. <!-- zh: 更新在你已用过新版本之后被撤销时，Folio 会说明你在新版本中所做的更改没有保留，不再只说已恢复上一版本。 -->
- Restart shell, Split and Duplicate in a folder on a network share that stopped answering no longer freeze the window: the pane waits for the share by itself and, when the folder does not answer, starts in its usual folder and says so in the diagnostics log. <!-- zh: 在不再响应的网络共享文件夹中重启 shell、拆分和复制窗格，不再卡住窗口：窗格自行等待共享；文件夹没有响应时，从平常的文件夹启动，并在诊断日志中注明。 -->
- A PowerShell check that a security program held suspended no longer waits for ever: it is stopped after five seconds without progress and the diagnostics log says another program suspended it; a check that is still working, such as a first start on a new account, is given the time it needs. <!-- zh: 被安全软件挂起的 PowerShell 检测不再无限等待：五秒没有进展即停止，诊断日志写明它被其他程序挂起；仍在进行的检测（如新账户首次启动）则给足时间。 -->
- Folio started through a link — the one winget installs — finds its own files, so its panes run on the console host that comes with it. <!-- zh: 通过链接（winget 安装的那个）启动的 Folio 能找到自己的文件，窗格因此运行在随附的控制台主机上。 -->
- Alt+Backspace (on a Mac, Option+Backspace as well) deletes a word and Ctrl+Space reaches the program, as in other terminals, in panes that do not carry key records — every pane on macOS, and Windows panes on the system's own console host. <!-- zh: Alt+Backspace（Mac 上也可用 Option+Backspace）删除一个词，Ctrl+Space 送达程序，与其他终端一致；适用于不带按键记录的窗格——macOS 上的所有窗格，以及使用系统自带控制台主机的 Windows 窗格。 -->
- In a web preview, a link or a page that asks for a new window opens it as a new pane beside the page (issue #27). Addresses a preview would not open when typed stay refused, and so does a pop-up you did not ask for. <!-- zh: 网页预览中，请求新窗口的链接或页面会在页面旁新开一个窗格（issue #27）。手动输入时预览不打开的地址仍被拒绝，未经请求的弹出窗口也是。 -->
- Enter works on every item in Settings — moving a profile up or down, taking over one of a profile's suggested environment variables, and the summoned terminal's key box — and on Load more commits on the Git page. <!-- zh: 设置中的每一项都响应 Enter——上移或下移配置文件、采用配置文件建议的环境变量、快捷终端的快捷键输入框——Git 页的加载更多提交也是。 -->
- After Restart to update, Folio always comes back, also when the update cannot write to its own folder and the closing Folio takes a long time to go away — before, nothing reopened until you started Folio again. <!-- zh: 按下重启以更新后，Folio 总会重新打开，包括更新无法写入自身文件夹、且正在关闭的 Folio 迟迟不退出的情况——以前要再次启动 Folio 才会打开。 -->
- If the updater stops on an internal error before it starts working, one Folio opens afterwards, not two. <!-- zh: 更新程序在开始工作前因内部错误停止时，之后只打开一个 Folio，不再打开两个。 -->
- Opening Folio in a folder while an update is being installed (Open in Folio, `folio-here.cmd`, starting Folio again) now opens that folder in the Folio that comes back, instead of being forgotten. <!-- zh: 更新安装期间在某个文件夹打开 Folio（在 Folio 中打开、`folio-here.cmd`、再次启动 Folio），现在会在重新打开的 Folio 中打开该文件夹，不再被忽略。 -->
- A downloaded update is no longer thrown away because the computer lost power or Folio crashed; only choosing Later twice does that. If you pressed Restart to update and the restart did not happen, Folio says so the next time it opens and offers Restart again. <!-- zh: 已下载的更新不再因断电或 Folio 崩溃而被丢弃，只有两次选择以后才会。按下重启以更新却没有重启时，Folio 下次打开会说明，并再次提供重启。 -->
- Starting Folio a second time while an interrupted update's new version is still finishing no longer waits 30 seconds and shows nothing: the folder opens in the running Folio, or, if it does not answer, in a window of its own that says the update is not finished. <!-- zh: 中断的更新的新版本仍在收尾时再次启动 Folio，不再等待 30 秒却什么都不显示：文件夹在运行中的 Folio 里打开；它没有响应时，在一个单独的窗口中打开，并说明更新未完成。 -->
- On a Mac, a pane whose shell would not start and fell back to another one says so in its first line instead of closing. <!-- zh: Mac 上，shell 无法启动、改用另一个 shell 的窗格会在第一行说明，不再直接关闭。 -->
- Typing a file path into a page's address bar — `/Users/you/notes.md`, `~/notes.md` or `./notes.md` — opens the file on a Mac as it does on Windows, instead of searching the web for it; a document opens as a document, and a path to nothing says No such file in the address bar. <!-- zh: 在页面的地址栏中输入文件路径——`/Users/you/notes.md`、`~/notes.md` 或 `./notes.md`——在 Mac 上也会像在 Windows 上一样打开该文件，不再拿它去网上搜索；文档以文档形式打开，指向不存在文件的路径会在地址栏中显示「文件不存在」。 -->
- On a Mac, a document's link to a network share answers Ctrl+click the same way the same link in the terminal does. <!-- zh: Mac 上，文档中指向网络共享的链接对 Ctrl+点击的响应与终端中同一链接一致。 -->
- A second window's Git page now follows changes on disk as the first window's does. <!-- zh: 第二个窗口的 Git 页现在也像第一个窗口的一样跟随磁盘上的变化。 -->
- Before a pane's shell reports its folder, everything that offers "where this pane is" uses the folder the pane was opened in: the pane's files card and a files column opened from it (which showed your home folder), the files column's folder menu, the place hints in the command palette, and the folder picker of New terminal in folder… in the pane menu and the new-tab menu — for example a PowerShell 7 profile with a fixed starting folder, before its first prompt (issue #28). <!-- zh: 窗格的 shell 报告所在文件夹之前，所有提供“此窗格所在位置”的地方都使用窗格打开时的文件夹：窗格的文件卡片和从它打开的文件列（以前显示的是主文件夹）、文件列的文件夹菜单、搜索面板中的位置提示，以及窗格菜单和新标签页菜单中「在文件夹里新建终端…」的文件夹选择器——例如设了固定起始文件夹的 PowerShell 7 配置文件，在首次出现输入行之前（issue #28）。 -->
- Every pasted picture's `[Image #N]` on an agent's input line can be opened, not only the last one. <!-- zh: agent 输入行中每张粘贴图片的 `[Image #N]` 都可以打开，不再只有最后一张。 -->
- A program that died with mouse or keyboard modes on no longer leaves the prompt typing junk (Ctrl+C interrupts again), and a full-screen program that died on its own screen no longer leaves the prompt stuck behind it, when the shell has Folio's integration. <!-- zh: 程序在开启鼠标或键盘模式时意外退出，不再让输入行冒出乱码（Ctrl+C 又能中断）；全屏程序在自己的屏幕上意外退出，也不再把输入行挡住。适用于启用了 Folio 整合的 shell。 -->
- If an update is interrupted and Folio cannot finish it straight away, Folio still opens, says the update is not finished and that changes made in that session are not kept, and the update is finished at your next sign-in — instead of opening as usual and keeping changes the unfinished update would later undo. <!-- zh: 更新被中断且 Folio 无法立即完成时，Folio 仍会打开，说明更新未完成、本次运行中的更改不会保留，更新在下次登录时完成——不再照常打开、保留那些未完成的更新稍后会撤销的更改。 -->
- An older copy of Folio that finds an update started by a newer one now leaves it for the newer one to finish and says so, instead of ignoring it. <!-- zh: 旧版 Folio 发现较新版本发起的更新时，现在会留给较新版本完成并加以说明，不再忽略它。 -->
- A check that failed once — which PSReadLine Windows PowerShell has, where your PowerShell profile is, writing the shell integration script — is tried again instead of staying failed until restart, and a PowerShell module installed while Folio runs is seen the next time you open the Terminal settings page; a PowerShell that runs in Constrained Language Mode is no longer listed as integrated. <!-- zh: 失败过一次的检测——Windows PowerShell 的 PSReadLine 版本、PowerShell 配置文件的位置、写入 shell 整合脚本——现在会重试，不再到重启前一直失败；Folio 运行期间安装的 PowerShell 模块在下次打开终端设置页时可见；运行于 Constrained Language Mode 的 PowerShell 不再显示为已整合。 -->
- Programs installed while Folio is running appear in the new-tab menu, Split with, the default profile and the Agents page without a restart, and a Git installed while Folio is running is found by the Git page. Folio looks again when one of those menus or pages opens and when Windows says the environment changed; a menu that is open when the answer arrives updates in place. <!-- zh: Folio 运行期间安装的程序无需重启即出现在新标签页菜单、「拆分并运行」、默认配置文件和 Agent 页中；Folio 运行期间安装的 Git 也能被 Git 页找到。打开这些菜单或页面时，以及 Windows 通知环境变化时，Folio 会重新查找；结果到达时已打开的菜单会就地更新。 -->
- A page that cannot open in a web pane says why in one line under "Cannot open" and the address — the name that did not resolve, or the kind of address a preview does not open — and the card no longer carries a button: reload, the address and copy are in the row right above it. <!-- zh: 网页窗格无法打开页面时，在「无法打开」和地址下用一行说明原因——无法解析的域名，或预览不打开的地址类型——卡片不再带按钮：重新加载、地址和复制都在它正上方的一行。 -->
- While a page loads, the address bar shows the address you asked for, and after a page fails to load it still shows it, so you can correct it instead of retyping it. <!-- zh: 页面加载时，地址栏显示你请求的地址；页面加载失败后仍保留，可以直接修改，不必重新输入。 -->
- Letting go of a divider, tab or scroll thumb while a card or menu is over it now ends the drag. <!-- zh: 卡片或菜单盖在分隔条、标签或滚动滑块上方时松开鼠标，现在会结束拖动。 -->
- Typing with an input method (Microsoft Pinyin, say) in a program that hides the terminal's cursor and draws its own, such as pi, now shows what you are composing in its input box, with the candidate list beside it. <!-- zh: 在隐藏终端光标、自己绘制光标的程序（如 pi）中用输入法（如微软拼音）输入时，正在组字的内容现在显示在它的输入框中，候选列表就在旁边。 -->
- Right after Windows starts, Folio no longer closes a moment after opening when its PowerShell 7 tabs come from the Microsoft Store: a background check of PowerShell 7 no longer runs while such a tab is starting. <!-- zh: Windows 刚启动时，若 Folio 的 PowerShell 7 标签页来自 Microsoft Store，Folio 不再在打开片刻后关闭：这类标签页启动期间不再在后台检测 PowerShell 7。 -->
- A failure while Folio checks your PowerShell profiles for its line no longer closes Folio, and a check that could not start when Folio opened is tried again at the next chance (after an update is confirmed, say) instead of waiting until you open the Profiles page. <!-- zh: Folio 在 PowerShell 配置文件中检查自己那一行时出错，不再关闭 Folio；Folio 打开时未能开始的检查会在下一个时机重试（例如更新确认之后），不必等到你打开配置文件页。 -->
- Typing with an input method while you are scrolled back through a pane's history no longer opens the candidate list over a line of that history; it opens at the bottom edge of the pane, toward the line you are typing on. <!-- zh: 在窗格中向上翻看历史时用输入法输入，候选列表不再盖在某行历史上，而是出现在窗格底边，靠近你正在输入的那一行。 -->
- When Folio's check of your PowerShell profiles cannot start, or stops before it finishes, while the Profiles page is open, the PowerShell rows with their own arguments now say the check could not run, instead of keeping what they said before with no word of why; opening the page again checks again. <!-- zh: 配置文件页打开期间，Folio 对 PowerShell 配置文件的检测无法开始或中途停止时，带自定义参数的 PowerShell 行现在会说明检测未能运行，不再沿用之前的内容而不作解释；再次打开此页会重新检测。 -->
- If Folio fails unexpectedly while saving one file, that file's save says so and the others go on being saved; before, saving stopped for the rest of the run. A preview save made while 32 others are still on their way to the disk says so on its pane and keeps your edits. <!-- zh: Folio 保存某个文件时意外出错，只有该文件的保存会说明，其他文件照常保存；以前在本次运行剩余时间里都不再保存。已有 32 次保存正在写入磁盘时再保存预览，会在其窗格中说明，并保留你的编辑。 -->
- When Folio cannot start adding its line to your PowerShell profile or taking it back out (Undo or the Settings removal), the window now says so in a card instead of doing nothing; the same click tries again. When Folio cannot start switching its Explorer first-page entry on or off, or its launch check of that entry, Folio no longer closes: the switch says so in a card, and the card blames Windows only when Windows refused. <!-- zh: Folio 无法开始向 PowerShell 配置文件添加自己的那一行、或将其移除（撤销或设置中的移除）时，窗口现在会用一张卡片说明，不再毫无反应；再点一次即重试。Folio 无法开始开启或关闭资源管理器菜单第一页的条目、或无法开始启动时对该条目的检查时，不再关闭：开关会用一张卡片说明，只有 Windows 确实拒绝时，卡片才归因于 Windows。 -->
- A picture's hover preview in the terminal no longer stays blank after the glance card showed the same file. <!-- zh: 文件列的悬停卡片显示过同一文件后，终端中图片的悬停预览不再一直空白。 -->
- While you hold one mouse button in a drag or a selection, pressing another button does nothing: a right click no longer opens a menu under the held button, and letting go of the other button does nothing either. <!-- zh: 拖动或选择时按住一个鼠标键，再按另一个键不起作用：按住一个键时，右键不再弹出菜单，松开另一个键也不起作用。 -->
- Two preview panes showing the same picture now both show it sharp, at either size; before, one of them could keep saying "Loading" for good. A picture in a Markdown page that you resized while it was sharpening no longer stays soft at the size you go back to, and a picture's hover preview whose answer came back while you were on another tab now shows when you return. <!-- zh: 两个预览窗格显示同一张图片时，现在两边都清晰，无论大小；以前其中一个可能一直显示「载入中」。Markdown 页面中的图片在变清晰的过程中被调整大小后，回到原来的大小时不再一直模糊；悬停预览的结果在你位于另一标签页时返回，回来后现在会显示。 -->
- When a pane's shell does not tell Folio which folder it is in (a shell without Folio's integration), Folio now reads the folder the shell's process is in. The folder button, Ctrl+Shift+B, the folder choosers, Split with, Duplicate pane, Duplicate tab and Restart shell use it instead of the folder the pane was opened in, and a new tab opened beside the pane starts there instead of where its profile starts. When that folder cannot be read either, each does what it did before, and the files card and column open in your home folder with "Folder unknown" on their foot. <!-- zh: 窗格的 shell 不告诉 Folio 自己所在的文件夹时（未启用 Folio 整合的 shell），Folio 现在读取 shell 进程所在的文件夹。文件夹按钮、Ctrl+Shift+B、文件夹选择器、「拆分并运行」、「复制窗格」、「复制标签」和「重启 shell」都使用它，而不再使用窗格打开时的文件夹；在该窗格旁打开的新标签页也从这里开始，而不是从其配置文件的起始位置。这个文件夹也读不到时，各项照旧，文件卡片和文件列在主文件夹中打开，底部显示「文件夹未知」。 -->
- Closing a pane, a tab or a window right after saving no longer asks whether to discard your changes while the save is still on its way: it waits for the save, and closes once it is in the file and nothing on screen differs from it. It asks if the save did not land, or if what is on screen is not what was saved (after an undo, say); when no unsaved changes are left, the question says a save has not reached the disk. A tab whose shell has exited waits the same way before it closes on its own. Save all on a window's question saves every file the same way; the window stays open until the saves have landed, then closes. <!-- zh: 保存后立即关闭窗格、标签页或窗口，不再在保存仍在写入时询问是否放弃改动：Folio 等待保存，写入文件且屏幕上的内容与之一致后再关闭。保存没有写入，或屏幕上的内容与保存的不同（例如撤销之后）时才会询问；没有未保存的改动时，提问说明有保存尚未写入磁盘。shell 已退出的标签页在自行关闭前也同样等待。窗口提问中的「全部保存」以同样方式保存每个文件；保存全部写入之前窗口保持打开，之后再关闭。 -->
- Closing a pane, a floating window or a glance card that is playing a video no longer freezes the window while the video's decoder stops, which could take up to two seconds per video when the decoder was stuck; quitting waits for such a decoder once, for at most two seconds. <!-- zh: 关闭正在播放视频的窗格、浮动窗口或悬停卡片时，窗口不再在视频解码器停止期间卡住（解码器卡死时每个视频最多可达两秒）；退出时只为这样的解码器等待一次，最多两秒。 -->
- When another program holds the clipboard, copying and pasting no longer freeze Folio's window for a moment: the clipboard is asked in the background, and a paste arrives a moment later, with whatever you typed meanwhile after it (two pastes pressed quickly both arrive, in order). If the clipboard stays busy, the paste is dropped, what you typed goes through, and a notice says the clipboard was busy. <!-- zh: 其他程序占用剪贴板时，复制和粘贴不再让 Folio 的窗口卡顿片刻：剪贴板在后台读取，粘贴内容稍后到达，期间输入的内容排在它之后（快速按两次粘贴，两次都会按顺序到达）。剪贴板一直被占用时，这次粘贴会被放弃，输入的内容照常送达，并有提示说明剪贴板被占用。 -->
- Choosing Save on the quit card no longer freezes the windows while the files are written: the saves are handed to the background writer, and Folio quits once they are all in their files. If one could not be saved, the quit stops and the window says which file; if a save is still on its way after three seconds, the quit stops and says so. When Folio stops after an error, unsaved edits are saved the same way, and only an edit that could not be saved is kept in the recovered folder. <!-- zh: 在退出卡片上选择「全部保存」时，窗口不再在写入文件期间卡住：保存交给后台写入，全部写入文件后 Folio 再退出。某个文件无法保存时，退出中止，窗口指明是哪个文件；三秒后仍有保存在写入时，退出中止并加以说明。Folio 因错误停止时，未保存的编辑也以同样方式保存，只有无法保存的编辑才保留在 `recovered` 文件夹中。 -->
- Shutting down, restarting or signing out of Windows no longer loses unsaved edits in a preview: Folio saves them before it saves your layout, and anything that could not be written in time is kept in the recovered folder, which Folio offers at the next start. <!-- zh: 关机、重启或注销 Windows 时，预览中未保存的编辑不再丢失：Folio 先保存它们，再保存窗口布局；来不及写入的内容保留在 `recovered` 文件夹中，Folio 下次启动时会提示。 -->
- A Markdown preview draws code blocks the way the terminal reads them and as CommonMark defines them: a block fenced with `~~~`, or with a fence indented by up to three spaces, is code; a shorter fence or one with text after it no longer ends the block early; three backticks with another backtick later on the line are inline code, not a block that runs to the end of the page; a code block inside a list item is drawn as code, between the items before and after it, and an item whose first line is the code block's fence is drawn without its bullet; and the label names only the language, the first word after the fence. <!-- zh: Markdown 预览按终端的读法、也按 CommonMark 的定义绘制代码块：用 `~~~` 围起、或围栏缩进不超过三个空格的块是代码；较短的围栏或后面带文字的围栏不再提前结束代码块；同一行后面还有反引号的三个反引号是行内代码，不再是一直延续到页尾的代码块；列表项中的代码块按代码绘制，位于前后两项之间，首行就是代码块围栏的列表项不画项目符号；标签只显示语言名，即围栏后的第一个词。 -->
- In the terminal, a fence line followed by anything other than spaces or tabs (such as a full-width space) no longer ends a code block, so a formula below it stays text, as in the preview. <!-- zh: 终端中，后面跟着空格或制表符以外字符（如全角空格）的围栏行不再结束代码块，因此其下方的公式仍为文本，与预览一致。 -->
- A drag, a selection, a scroll thumb or a press you are holding now ends when what it was about goes away — you switch tabs, close the pane or tab, the window loses focus, or Windows takes the mouse away — instead of going on after you let go; a divider goes back to where it was and a tab in your hand goes home, and a program you were clicking in is told the button came up. <!-- zh: 正在进行的拖动、选择、滚动滑块或按住的按键，现在会在其对象消失时结束——切换标签页、关闭窗格或标签页、窗口失去焦点，或 Windows 收回鼠标——不再在你松手后继续；分隔条回到原位，手中的标签回到原处，你正在点击的程序会收到按键已松开的通知。 -->
- While you hold a mouse button in a drag or a selection, resting on a ⌄ no longer opens its menu, no tooltip, flyout or hover preview appears, and a web page under the pointer neither reacts nor scrolls on the wheel; a touch pan made meanwhile is ignored. <!-- zh: 拖动或选择时按住鼠标键，停在 ⌄ 上不再打开其菜单，也不会出现工具提示、弹出面板或悬停预览，指针下的网页不响应也不随滚轮滚动；此间的触摸平移会被忽略。 -->

### Known issues

- Updating from 0.4.7 or 0.4.6 still uses that version's updater: a program that holds Folio's update record or one of its files for a few seconds can still roll the update back, and a window that opens from the kept copy shows no card. Updates from 0.4.8 on use 0.4.8's updater, which handles both. <!-- zh: 从 0.4.7 或 0.4.6 更新仍使用该版本的更新器：程序占用 Folio 的更新记录或某个文件几秒钟，仍可能使更新回滚；从保留的副本打开的窗口不显示卡片。从 0.4.8 起的更新使用 0.4.8 的更新器，这两点都已处理。 -->
- Updating from 0.4.6 still uses 0.4.6's updater: on macOS, do not open Folio while the update is finishing, or 0.4.6 may come back although 0.4.8 works. <!-- zh: 从 0.4.6 更新仍使用 0.4.6 的更新器：在 macOS 上，更新收尾时手动打开 Folio，更新器可能把正常运行的 0.4.8 换回 0.4.6。 -->
- macOS: the first self-update makes macOS show its "…software was added that can run in the background" notice for Folio's login item; it is the updater's recovery entry and is removed once the update finishes. <!-- zh: macOS：首次自行更新时，macOS 会提示"已添加可在后台运行的软件"；该登录项是更新器的恢复入口，更新完成后自动移除。 -->
- A copy installed with Homebrew before 0.4.8 takes this update with `brew upgrade`; from then on it updates itself from About. <!-- zh: 0.4.8 之前用 Homebrew 安装的副本，这次更新请用 `brew upgrade`；之后即可在关于页中自行更新。 -->
- A PDF whose address does not end in `.pdf` is still drawn stretched on a scaled display. <!-- zh: 地址不以 `.pdf` 结尾的 PDF，在缩放的显示器上仍会被拉伸。 -->
- Windows, with PowerShell 7 installed from the Microsoft Store: if Folio is ended from outside or crashes at the moment it starts that PowerShell to learn about it, the PowerShell can stay behind, paused, until it is ended in Task Manager. macOS: after a force quit or a crash, a command Folio had started to learn about the machine finishes on its own instead of being stopped. <!-- zh: Windows，从微软商店安装了 PowerShell 7 时：如果 Folio 恰在启动该 PowerShell 以了解其信息时被外部结束或崩溃，该 PowerShell 可能暂停并一直留在后台，直到在任务管理器中结束它。macOS：Folio 被强制退出或崩溃后，它为了解本机环境而启动的命令会自行运行结束，而不是被停止。 -->

### Internal

- The diagnostics line Folio writes when an input method breaks its own composition bracket now carries the window's input-method facts at that moment (whether the window still had its input context and the keyboard focus), read at most 32 times per window. <!-- zh: 输入法打破自身组字边界时，Folio 写入的诊断行现在附带窗口当时的输入法状态（窗口是否仍有输入上下文和键盘焦点），每个窗口最多读取 32 次。 -->

## 0.4.7-preview — 2026-10-06

### Added

- PowerShell profiles whose startup command cannot be safely extended can enable Folio through that edition's `$PROFILE` in one click from Settings, with Undo. When PowerShell's execution policy blocks `$PROFILE`, the row says who set it and, when it is yours to change, offers the one command to copy.
- In an image or video preview, ‹ › and the arrow keys step to the previous or next file of the same kind in that folder. In a video preview, seeking moved to Shift+← and Shift+→.
- A pane can reset the terminal modes a program left behind (pane menu ▸ Reset terminal modes).
- Programs that ask for it can tell Ctrl+Enter, Shift+Enter, Alt+Enter,
  Shift+Tab, Ctrl+I, Ctrl+M and Esc apart from Enter, Tab and a lone escape:
  Folio supports the first tier of the kitty keyboard protocol and xterm's
  modifyOtherKeys. neovim, fish, helix and Claude Code ask for it, and so
  does Codex on macOS and in WSL. Programs that do not ask are unaffected.
- On Windows, Ctrl+Enter, Shift+Enter and Alt+Enter reach console programs
  such as Codex as those keys, so a Codex set up to submit with Ctrl+Enter
  now does.
- Settings has an Uninstall row; the zip's uninstall script removes Folio in
  one step and speaks your language; settings and data stay unless you turn
  on the option.
- In Claude Code, `[Image #N]` in the input line is a link to the pasted
  picture, with the same hover card as in the transcript.
- Formulas inside tmux, screen, zellij or herdr panes are typeset per pane, and a pane that keeps printing no longer unsettles its neighbour's formulas.

### Changed

- On Windows, new panes derive Folio's prompt, WSL forwarding, hyperlink and zsh startup declarations from the account environment at the moment the pane starts, so changes made after Folio opened are kept.
- Folio's PowerShell integration script does nothing when your `$PROFILE` is read by another terminal. By default, a PowerShell you start by typing `pwsh` or `powershell` in a pane is not integrated; it is when your `$PROFILE` has Folio's line. A PowerShell on another machine reached by ssh is integrated only if ssh forwards `TERM_PROGRAM`. The bash and zsh scripts are unchanged: a copy you source yourself, for example on a server you ssh into from Folio, keeps working.
- On Windows, a newly installed command is found in a new tab without restarting Folio.
- On Windows, a pane starts from your account's environment as it is now and no longer inherits variables that were set only in the shell Folio was started from (for example an activated Python or conda environment). For a pane that needs a prepared environment, use a profile. (After 0.4.7: `folio --with-environment` opens a tab that keeps the environment of the terminal you started it from.)
- PowerShell panes have command marks, folder tracking and inline formulas without setup when their command line can be safely extended; Settings offers the per-edition `$PROFILE` fallback for rows that cannot be extended.
- PowerShell profile rows that run a command at startup — including Visual Studio Developer PowerShell and conda environments — now keep that command and receive the same command marks, folder tracking and inline formulas when PowerShell confirms the command parses.
- The new-version notice and the update button are on About → Version; the daily check switch moved there too, and turning it off stops only the daily check.
- The README says how to uninstall each kind of copy, and the zip's
  `uninstall.cmd` prints its lines in Chinese as well as English.
- The outline folder icon is the filled folder's own shape, so the two read as one.
- In PowerShell, Shift+Enter now adds a line and Ctrl+Enter inserts one
  above, as in Windows Terminal, instead of running the command; Alt+Enter no
  longer runs it either. Press Enter to run.

### Fixed

- In Settings ▸ About, the Version row says "1 minute ago" (and "1 hour ago", "1 day ago") rather than "1 minutes ago", and an available update's version no longer runs into "What's new ↗".
- On Windows, Settings ▸ About ▸ Uninstall no longer stops with "A Folio instance is running" after Folio has quit: it waits until the quitting Folio has fully gone, then removes Folio.
- On Windows, Settings ▸ About ▸ Uninstall with "Also remove settings and data" on no longer refuses with "A process holds Folio data" naming `diagnostics.log`: the uninstaller was holding Folio's log itself. It now removes your settings and data as asked.
- On Windows, `uninstall.cmd` answered `n` no longer says the local data folder was refused with "Access is denied" while removing it anyway, and it prints "Removal continues after this window closes." again.
- The zip's `uninstall.cmd` no longer runs pieces of its own lines when the console uses UTF-8, and an `n` answer handed to it from a file or a pipe now removes settings and data as asked.
- "Enable via $PROFILE" is offered only when your other PowerShell windows would load the profile too; on a machine whose policy refuses scripts it offers the command that allows them, so enabling it can no longer make every PowerShell window print an error.
- Undo, removing the `$PROFILE` line and uninstalling also remove the profile file and folder Folio created and the one backup copy it kept; a file you had, or added to, stays.
- Uninstalling no longer stops because a PowerShell was slow to start; it says which profile it could not check and goes on, and with "remove settings and data" on, nothing is deleted unless every other step succeeded.
- The winget copy's Uninstall row says to close Folio first, and its command runs winget only after the cleanup succeeded, in Command Prompt and PowerShell alike.
- The "Remove the line from $PROFILE" row appears only for a line Folio wrote, and a Profiles row's "could not be determined" no longer reads as a refusal; Folio asks again when the page is opened.
- In a narrow Settings window, a profile's "default" badge no longer runs under its button.
- The privacy notes and the README describe the update check where it now is (About → Automatic check), and that Check still asks when the automatic check is off.
- A click on a pane's title-bar controls while the pane is moving lands only on a control that is drawn there.
- In a narrow Settings window, a button whose edge is cut off no longer answers a click on the space beside it.
- Commands Folio runs to learn about the machine no longer leave helper processes behind after a timeout or after Folio exits.
- On Windows, ending Folio from outside (Task Manager, `Stop-Process`) or a crash no longer leaves behind a paused command that Folio had just started to learn about the machine.
- PowerShell integration preparation can be retried after a failed or missing write, concurrent preparations cannot leave a partial script, and an update trial's temporary script is removed when that transaction is retired.
- PowerShell's integration loader now keeps its PSReadLine reflection state process-wide and silently leaves the shell unchanged if its owned script cannot be read.
- Folio left running now learns about a new version within a day.
- Two Folio windows can no longer both start the same update.
- On macOS, opening Folio again while an update is being finished no longer
  undoes a new version that works, or puts the update off; this holds for
  updates made from this version on.
- On Windows, if after an update the system will start neither the new version nor the previous one, Folio opens the new version once more with its changes held until it confirms itself, and keeps them once it does, instead of opening nothing.
- When an update fails and is undone while Folio is already open, the open Folio now says so on the update card instead of saying nothing.
- On Windows, Ctrl+Alt with a letter or digit reaches programs that asked for
  the kitty protocol or modifyOtherKeys.
- Chinese font choices stay in Chinese coverage order instead of being sorted
  back into English order before they are shown.
- Creating and renaming files use the filesystem rules of the machine Folio is
  running on; macOS names are no longer refused for Windows-only restrictions.
- A hidden-profile guard protects the platform's real fallback shell, and
  imported shortcuts carry Command between macOS and Ctrl on other platforms
  without silently collapsing two modifiers into one.
- Paths pasted into csh and tcsh are quoted with their history expansion rule,
  alongside the existing bash, zsh, fish, PowerShell and cmd rules.
- File links and opened file URLs now agree on Chinese escapes, drive roots,
  localhost and UNC forms instead of decoding them differently.
- A link a program sends whose text runs on into Chinese punctuation or an ideograph ends where a typed address would.
- After a power cut while an update was being installed, the card says the
  update was interrupted, not that the new version did not start.
- A release that needs a newer Folio to install it says this version is too
  old to update itself, instead of "not verified".
- An update stopped by a file another program holds open names that file.
- Update lines are no longer written twice in `diagnostics.log`.
- An update check read from a local test feed is not offered to later
  ordinary starts.
- On macOS, Folio no longer leaves an empty lock file behind for every data
  folder it has used; old ones are cleared at start.
- F1–F12 reach the program (they sent nothing before); Shift, Alt and Ctrl
  on them are encoded as in xterm.
- A web address written without its scheme is recognised after a colon, an
  equals sign or any other byte that cannot be part of a name, as an address
  with a scheme already was.
- An update whose new version could not be recorded as it started — its record
  kept out by another program holding it open, or a folder made read-only —
  no longer leaves the new version running with nothing it changes saved. Once
  the record can be written, the next start, the next logon or the new version
  itself finishes the update, and a new version that started properly is kept.
  This needs the version you update from to be 0.4.7 or later.
- On macOS, a new version that quits the moment it is started no longer leaves
  about 90 seconds with no Folio window before the previous version comes back,
  when the version you update from is 0.4.7 or later.
- After an update fails, About → Version no longer says the previous version
  was restored when nothing had been replaced; it says the previous version was
  restored only when it was, and says the update is incomplete when putting it
  back did not finish.
- On a profile that starts in the current pane's folder, Restart shell,
  Duplicate pane, the splits and Duplicate tab start the new shell in the
  folder the pane was opened in when its shell never reported one, instead of
  the profile's default folder. A folder that has since been
  deleted opens the profile's own starting folder rather than the folder Folio
  itself was started from.
- Pointing at a pane's notice strip — its words or its `×` — no longer also
  answers the pane's corner folder or `⌄` hidden under it: the files card no
  longer opens and the pane menu no longer drops from under the strip.
- Open in Folio, `folio <folder>`, `--cwd`, New terminal in folder… and New
  terminal here open the folder you chose even when the profile's Starting
  directory is Home or a fixed folder, and that pane's Restart shell, Duplicate
  and splits start in the folder it last reported, else the one you chose
  (issue #16).
- About → Version says what an update is doing after the download: Verifying,
  then ready with Restart…, then Restarting…, instead of Downloading again or
  offering Update and restart for an update already downloaded.
- Update and restart in About → Version now restarts Folio once the update is
  downloaded and checked, instead of stopping at a second Restart button.
  An update downloaded from the update card still asks before it restarts.
- In Settings, Enter on About's buttons presses them, and when a focused
  button stops being pressable the focus moves to the nearest control before
  it on the page (after it when none is before) instead of staying on it with no
  ring.
- An update download on a slow connection is no longer stopped after ten
  minutes; it stops only when the transfer stalls. This holds for updates made
  from this version on: updating from 0.4.6 still uses 0.4.6's download.

### Known issues

- Windows, with PowerShell 7 installed from the Microsoft Store: if Folio is
  ended from outside or crashes at the moment it starts that PowerShell to
  learn about it, the PowerShell can stay behind, paused, until it is ended in
  Task Manager. macOS: after a force quit or a crash, a command Folio had
  started to learn about the machine finishes on its own instead of being
  stopped.
- When updating from 0.4.6 to any later version, a new version whose start
  could not be recorded (its record kept out by another program, or a folder
  made read-only) runs without saving what it changes until the next start or
  logon finishes the update.
- Updating from 0.4.6 still uses 0.4.6's updater: on macOS, do not open Folio
  while the update is finishing, or 0.4.6 may come back although 0.4.7 works.
- Updating from 0.4.6: if the update fails while another 0.4.6 window is open,
  that window does not say so.
- macOS: the first self-update makes macOS show its "software was added that
  can run in the background" notice for Folio's login item — the updater's
  recovery entry, removed once the update finishes.

### Internal

- Tests and the shell-integration script suites start their shells without the
  variables Folio gives its own panes, so a run from inside Folio sees what CI
  sees.
- CI's structural gates now hold derived enum coverage and stable properties
  instead of hand-maintained counts, snapshots and source-location inventories,
  and every gate's self-test runs on every run. Tests that wait on or measure
  the real clock are listed, the list only shrinks and a new one is refused, and
  four existing tests now wait on events instead of the clock.
- A `dead_code` allowance in product code is either on a list that only
  shrinks or dated to a ticket, and CI fails it the day after its date.
- Eighty-six of that list's ninety sites are decided: the stale attributes
  are gone, test-only helpers are compiled for the tests only, code nothing
  read is deleted, and three pin rules and one mouse door that restated or
  skipped their shared rule now ask it.
- The clean-machine smoke copies into the virtual machine every file the
  smoke script loads, read out of the script itself, so the release smoke runs
  there as documented again. The updater's power-cut checklist has one set of
  scripts in the repository, the ones the 0.4.6 rehearsals proved on Windows
  and macOS, with the journal-hold and the refused-helper rows in its table.
- The Homebrew cask uses the forms Homebrew 7 asks for (`depends_on macos:
  :sonoma` and a `postflight_steps` step list); the tap takes them at the next
  release.
- The Homebrew tap and the scoop bucket are updated and read back before the
  release page is published, and put back from a saved record if a write fails
  or the page does not go out; the winget pull request follows publication.

## 0.4.6-preview — 2026-09-29
### Added

- Folio can update itself on Windows, and on macOS through the same card and
  row. When a newer release is published, a card offers it and, once it is
  downloaded, restarts Folio into it; a Restart to update row on Settings >
  General brings the card back. A copy installed with scoop or winget is told
  to use its manager, with the command to copy, and a Homebrew install on
  macOS is told to run `brew upgrade --cask folio`.

### Changed

- The Chinese settings dialog reads as a settings page: the descriptions
  are written statements, refer to things as 此 / 该 rather than 这个, and
  use one word for each thing across every page.
- The update card, the settings update row, the shortcut panel's zoom
  actions, the profile editor's login switch, and the shutdown screen all
  carry Chinese translations. `CHINESE_PENDING` is empty.
- When the settings gear wears its update dot, clicking it opens Settings at
  the update row, which wears the same dot for as long as you stay on the page;
  the About page's Version row names the newer version and carries the same
  button as the update row.

### Fixed

- A web address written right after Chinese text, a colon or an `=` is a
  link, and one followed by an opening bracket, as in `…/a.html(note)`, ends
  before the bracket.
- A reboot or logout saves your layout like a quit; pinned tabs come back
  with their panes.
- Renaming a file to a name that differs only in capitals no longer replaces a
  different file of that name in a folder that tells capitals apart; the
  rename is refused instead.
- Pasting with the find bar, the git graph's search, the git branch prompt or
  a settings field focused puts the text into that field instead of the
  terminal behind it — by Ctrl+V, Shift+Insert, Cmd+V or Edit ▸ Paste.
- macOS: a shell that names the Mac in its working-directory report, as fish
  does, now gives the pane its folder: new tabs start there and relative paths
  are clickable.
- Markdown preview: `file:///Users/…` links and images open on macOS, and
  links written with `%20` for a space (`my%20notes.md`) find the file on both
  platforms.
- Windows: after Restart to update, Folio always comes back. A journal write
  that another program (a scanner or a backup tool) briefly holds open is tried
  again for about two seconds; an update that still cannot go on, a hand-over
  that takes longer than the start of the new copy allows (now 15 s, where it
  was 3 s), or a fault in the updater now reopens the installed Folio, with an
  "Update incomplete" card when the update did not finish, instead of leaving
  no window until the next sign-in; if Folio cannot be started at all, the
  updater itself says the update is incomplete and where.
- An update whose card said "Update incomplete" and which then completed on
  the next try says so on its card. On macOS, when the updater cannot start
  Folio at all, its "Update incomplete" message is now shown in a box rather
  than only written to the log.
- macOS: the shipped shells start as login shells, so tools whose PATH is set
  in .zprofile — Homebrew's — are found; a profile can turn login on or off;
  a profile with arguments no longer reads as not installed.
- A trace file that cannot be opened is now reported without waiting behind
  other output, so a trace pointed at a bad path can no longer stall tracing.
- Windows: opening Folio from Explorer's right-click menu, or running
  `folio --version` while another Folio starts, no longer leaves the new
  window unable to save its settings and tabs.
- Windows: an update that was downloaded but not installed — Folio closed
  with Later, or the machine lost power mid-download — no longer blocks every
  later update. The next start shows the downloaded update again, ready to
  restart, without downloading it a second time; a download that never
  finished, or one no longer intact, is cleared, and one still unused at the
  second start after it is cleared too.

### Internal

- On Windows, the coming updater can now put the previous version back when a
  new one does not start: the new copy is asked to close, then ended, the new
  files are moved aside and the old ones back, and the old build opens again
  with its update card saying the previous version was restored. If putting it
  back fails, everything is kept, the card says the update is incomplete and
  shows the folder, and the next login or start tries again, three times at
  most. A cut-off update now always opens the old build or, while the new one
  is still unproven, the new one only as a trial — on Windows as on macOS.
  Nothing can start an update yet.
- A copy installed with winget is now told apart from one unpacked by hand, by
  the record winget itself keeps of the install, so the coming updater will
  point it at `winget upgrade --id WeiyiShi.Folio --exact` instead of updating
  it itself.
- The coming updater can be rehearsed on a clean machine before a release:
  `folio --update-feed file:///C:/feed/` makes that one start look for updates
  in a local folder instead of GitHub, and copy the new version from there. What
  it delivers must still be signed by the same publisher, and nothing is kept:
  the next start without the flag asks GitHub again.
- scoop and Homebrew now mark the copies they install, so Folio can tell it is
  theirs, and clean up after Folio when they uninstall it: scoop on
  `scoop uninstall` (and not while Folio is running), Homebrew on
  `brew uninstall --zap`. The bucket and the tap receive this at the next release.
- On macOS, the coming updater now finishes an update that was cut off at any
  point — a crash or a power cut while it was swapping the app, waiting for the
  new one, or putting the old one back — at the next login or start, and
  starting Folio always opens it. A new version that has not yet proven it
  starts is only ever opened as a trial whose changes are held back; if the
  old one cannot be put back, that trial can still complete the update. If
  finishing fails, Folio opens with the update-incomplete card. (At the time
  nothing could start an update on macOS; U-32 turned the macOS offer on.)
- On macOS, the coming updater can now put the previous version back when a new
  one does not start: the new copy is asked to quit, the old app is swapped
  back in one step and opened again, and its update card says the previous
  version was restored. If putting it back fails, everything is kept, the card
  says the update is incomplete and shows the folder, and the next login or
  start tries again, three times at most. (At the time nothing could start an
  update on macOS; U-32 turned the macOS offer on.)
- On Windows, the coming updater can now apply a prepared update: after Folio
  quits, a copy of the old build waits for it to be gone, checks the prepared
  files again, makes sure no file of the install folder is still in use, moves
  the old files aside and the new ones in, starts the new build, and keeps the
  old files until the new one has opened a window with text in it; then they
  are removed. If the new build does not get that far in 90 seconds, the update
  is marked for rolling back (the rollback itself comes next). Starting Folio
  while an update was cut short always opens a window: the old build, or the
  new one once it has proved itself. Nothing can start an update yet.
- On macOS, the coming updater can now apply a prepared update: after Folio
  quits, a copy of the old app waits for it to be gone, swaps the new app into
  place in one step, starts it, and keeps the old one until the new one has
  opened a window with text in it; then the old copy is removed. If the new
  one does not get that far in 90 seconds, the update is marked for rolling
  back (the rollback itself comes next). (At the time nothing could start an
  update on macOS; U-32 turned the macOS offer on.)
- On Windows, the coming updater can now prepare an update end to end, inside
  the install folder: it downloads the release, makes sure the disk has room
  (and says how much more it needs if not), checks that the new `folio.exe`
  is signed by the same publisher as the running one, stages a checked copy of
  the release beside a copy of the running build, and removes everything again
  if any step fails or the update is cancelled. Nothing is offered yet.
- The split inventory's census no longer tells a test that asks for a method by
  name to follow that method to a new file: only tests that read a file's text
  are listed as needing an edit when code moves.
- On macOS, the coming updater can now prepare an update end to end: it
  downloads the new version's disk image and checksum, checks the app inside
  against the running copy's signature, version and architecture, copies it
  beside the app and checks the copy again, and keeps a copy of the running
  app to fall back on. Any failure puts everything back and unmounts the
  image, and a copy run from a read-only place is sent to the releases page.
  A leftover mounted image no longer stops Folio's own clean-up. (At the time
  nothing could start an update on macOS; U-32 turned the macOS offer on.)
- Every turn of Folio's window thread is now measured, and so is every call it
  makes that waits on the system. A turn that runs past its frame, waits too
  long in total, makes one call past its bound, or spends too long on
  unexplained work writes a line to `diagnostics.log`, at most one a second
  for each of the four, with a count of the turns it skipped; a summary for
  the whole run is written when Folio exits. Lines that could not be queued
  are counted, never silently dropped.
- Work Folio can put off (reading more of a long history for a search, and
  warming up the web engine in the background) now stops for the moment when
  the window is about to owe the screen its next frame, and carries on
  afterwards; the run's summary says how often that happened and how much of
  each turn it took.
- Which part of the code changes which piece of window and tab state is now
  worked out from the source and checked into the repository; a change that
  adds a new writer shows up as a changed line there.
- On macOS, the updater can now mount a downloaded disk image inside its own
  folder beside the app and unmount it again on every path, even when a step
  fails; a mount that a stopped update left behind can be found there and
  removed later. Nothing uses this yet.
- The clean-machine VM checklist now covers the self-updater's power-cut
  recovery: one step per state in the Windows and macOS state tables, with a
  hard-reset harness that cuts the VM's virtual power at each boundary.
- The coming updater's Restart runs the ordinary quit to the end: every
  unsaved-file question is asked as usual, and only once the session is
  safely written does Folio hand the update to its installer and close.
  Cancelling, a failed save, or a session that takes too long to write keeps
  the update for later; the last one still closes Folio. Nothing can press
  Restart yet.
- The coming Windows updater can tell whether a downloaded `folio.exe` or
  `folio.msix` is the same publisher's Folio: Windows' own signature check, a
  required time stamp, a revocation check that must answer, and the signer's
  name and Artifact Signing identity equal to the running copy's. A copy that
  is not signed, or not built as a release, cannot update itself. Nothing calls
  it yet.
- Every call in the program that can block the window thread outside a door
  is now listed in one file that CI only lets shrink (242 today), and the
  configuration the coming blocking-call lint needs is fenced and proven on
  Windows and macOS. Nothing changes for anyone using Folio.
- The macOS CI job now lints every crate with the same warnings-as-errors line
  as Windows, shows that line can fail, and runs the renderer's and the
  corpus's tests on a Mac.
- After an update, the next start re-registers Folio's first-page Explorer
  entry for the folder it runs from, so the entry matches the new version. It
  never touches another copy's entry, and if Windows refuses, the Explorer row
  says so and the next start tries again.
- The coming updater's card and its Settings row exist: one line per state, a
  progress bar for the download, a way back to a finished download from the
  Update check row, and the package manager's command with a Copy button for a
  copy scoop, Homebrew or winget installed. No build shows them yet.
- An update that is cut off can now leave itself a way back in: one
  `FolioUpdate-…` entry in the Windows startup list, written and checked
  before anything moves, and removed by `--uninstall-cleanup`. Nothing
  writes one yet.
- The self-updater's recovery rules exist as tested code: what an interrupted
  update leaves on disk decides whether it is finished, rolled back or retried.
  Nothing calls them yet, and no build updates itself.
- A build now records whether it may ever update itself, and only a release
  build says yes; `diagnostics.log` names it on each run's first line
  (`updater on` / `updater off`). Nothing uses it yet.
- An updated Folio can take over the data directory from the copy it
  replaces without a moment in which neither copy owns it. Nothing uses this
  yet.
- The update check can remember a version you chose to skip, and never offers
  that version or an older one again; turning the check off also hides a
  version it had already found. There is no Skip button yet.
- The coming updater can write its record of an update so that it survives a
  power cut, move files the same way, and tell a running Folio from the one
  applying an update through a lock in the install folder. Nothing uses it yet.
- `folio.exe` now carries a signed list of every other file in the Windows
  download, with their hashes, and a release is refused if any file differs
  from it; the Mac app records the same update facts in its signed bundle.
- Every start now checks, before anything else, whether an update of its own
  install is unfinished: a finished one's leftovers are cleared, and a start
  made while an update is being applied waits for it. No build writes such an
  update yet, so nothing changes for anyone today.
- The coming updater can read a downloaded Windows release and stage it only
  if every file is one the new `folio.exe`'s signed list names, with the same
  bytes; odd file names, oversized or damaged files and anything unlisted are
  refused by name. Nothing uses it yet.
- A Folio started to try out an update writes nothing to your settings, your
  data folder, your shell profiles or the registry until the update is
  confirmed, so undoing the update leaves everything as it was; once it has
  drawn its first text it leaves the note that confirms it. No build starts
  such a trial yet.
- The coming Mac updater can check that a downloaded Folio is signed by the
  same developer as the one running and what Gatekeeper says about it; it
  refuses a copy Gatekeeper rejects, and when Gatekeeper is turned off it
  relies on the signature alone. Nothing uses it yet.
- The coming updater decides, once per launch, whether this copy may be
  offered the newer release the daily check found: only a copy you unpacked
  yourself, from a release build, with the check on and the version not
  skipped — a copy a package manager installed is pointed at its manager's
  command instead. It waits until both facts are known, says its answer once
  in `diagnostics.log`, and offers nothing to anybody yet.
- On the Mac, the coming updater can keep its record of an update in a folder
  beside the app, register a login item that finishes an interrupted update,
  and copy the running app to run that recovery from; `--uninstall-cleanup`
  removes the folder and the login item. The login item and the
  Windows logon entry now give the coming updater the same proof that recovery
  is registered. Nothing uses them yet.

### Fixed

- macOS: uninstall cleanup with `--purge` now removes the clipboard staging
  folder and the panic log instead of reporting them refused.
- A web pane survives the browser engine updating itself underneath it.
- A redraw that arrives in several pieces no longer shows a formula's source
  for a frame.
- Pasting a picture works with every kind of bitmap the clipboard can hold,
  including browser and screenshot-tool copies and long screenshots.

### Changed

- The right-click menu is offered on by default only in installs that can
  remove it again.

### Internal

- Folio can download a release file on its own, for the coming in-app update:
  one request, a size limit set before the first byte, and nothing left behind
  when a download fails or is cancelled. Nothing uses it yet.
- Building Folio for Windows no longer needs Windows PowerShell: the ConPTY
  files are unpacked by the build itself, so the Windows build can be checked
  from Linux or macOS.
- Folio notes in its diagnostics log how this copy was installed — by scoop,
  Homebrew or winget, or by hand — the groundwork for updating itself.
- Folio now knows which of its threads is the window's, and the waits that
  thread may make are listed in one place the architecture notes are built from.
- Every background thread Folio starts now carries proof that it is one, and
  opening or revealing something in the system can only be done from such a
  thread.
- The last threads Folio started on the side — the web page thumbnails, video,
  folder watching, the two doorbells, the Explorer menu's work and the helper
  commands' waits — now start the same way as every other, and a test keeps it
  that way. No thread runs at a different priority.
- Each wait the window thread may make — presenting a frame, starting a shell,
  resizing it, opening a window's surface, the title, the cursor, the page
  engine, the session save on the way out — can now only happen on the window
  thread, at the stage of the run it belongs to, and is timed where it happens.
  Nothing changes while Folio runs normally.
- A test now reads Folio's own code for the ways around those rules that the
  compiler cannot see — a forged proof, a second maker of one, a rule switched
  off, a wait hidden in a macro or in something's clean-up — and names the one
  it finds. Nothing changes while Folio runs.

### Known issues

- If another program keeps the update journal (`.folio-update\journal.json`)
  open for minutes right after the new files are in place, the new version
  is left running unconfirmed; the next start restores the previous version,
  which offers the update again (the checklist's D-14; 0.4.7 ends the trial
  it started instead).
- macOS: the first self-update makes macOS show its "software was added that
  can run in the background" notice for Folio's login item — the updater's
  recovery entry, removed once the update finishes.
- Ctrl+Enter and Shift+Enter reach programs as Enter until the kitty keyboard
  protocol lands (issue #13, 0.4.7).

## 0.4.5-preview — 2026-09-26

### Added

- Each terminal pane can have its own text size: Ctrl+= and Ctrl+− (⌘ on a
  Mac) or Ctrl+wheel over the pane, Ctrl+0 to reset. The pane shows the size
  while it is not 100 %; it resets when Folio restarts.

### Changed

- The first web page you open after launch can appear in a fraction of a
  second: once you have opened web pages in Folio, it gets one ready while it
  is idle.
- Search, video controls, notices, toasts, tab previews, restore lists and close buttons now use the same text sizes, spacing and corners as the rest of the window.
- The download notice uses the same padding, shadow, corners and text sizing as other dialogs and floating notices.
- Right-click and drop-down menus use the same icon-to-label spacing as Settings.
- The first-run card uses the same window-edge spacing and title line height as other dialogs.
- Command palette rows use the same corners and icon spacing as other lists.
- Pane heads, files bars and floating windows now share the standard spacing, captions, icons and control styling.
- Tooltips, cards, menus and other fading surfaces now fade as one piece, so
  their edges and text no longer arrive before their plates.
- Bold text in a terminal font that has no bold style is now drawn heavier in
  that same font, instead of looking like the text around it.
- Settings key caps, profile badges, navigation spacing, bottom padding and menu-button corners now match their counterparts elsewhere.
- Git panel and graph spacing, corners, captions, badges and icons now match the rest of the window.
- Glance-card head spacing, drag-tag padding and spacing, and peek-tag line height now match the other floating tags.
- When Folio stops responding for half a second or more while a web page
  opens, the line it writes to `diagnostics.log` now names the step that took
  the time, including the time the system spent between Folio's own handlers.
- A web pane on Windows uses the system's overlay scrollbars instead of the classic bars.
- When Folio is upgraded, it updates the PSReadLine copy it installed earlier
  by itself; copies you installed are left alone.

### Fixed

- Typing with an input method no longer pauses while Folio repositions the
  candidate window.
- Folio no longer pauses to ask Windows about the taskbar while you type.
- Typing no longer pauses while Folio asks Windows several times a turn
  where its window is; it asks once.
- A program that keeps changing its window title no longer slows typing;
  Folio passes the title on at most once a frame.
- Typing in the find box stays quick in a pane with a long history; matches
  further back fill in over the next few frames.
- A launch with a chosen terminal font no longer waits for Folio to list every
  font on the machine.
- A font installed while Folio is running shows up in the font lists the next
  time Settings opens.
- A terminal font with no bold style no longer switches to another font's bold
  for bold text.
- Bold Chinese text no longer leaves single characters at regular weight.
- Keys, pastes, clicks and the mouse wheel no longer reach what is under the
  "reopen your other tabs" card while it is up; the wheel no longer scrolls a
  pane under the other dialogs either. Esc puts the card away, and the next
  launch asks again.
- Closing a window while it is still asking about unsaved changes no longer
  discards them.

## 0.4.4-preview — 2026-09-24

### Added

- Settings can be exported to one file and imported on another machine:
  **Settings > About** has Export…, Import… and the settings folder. Every
  link on that page is now a button, all of one size.
- Sliding a finger over a pane now scrolls it, with the system's own flick.
  A one-finger slide no longer selects text.
- Pasting several lines into a shell that would run them one by one now asks
  first: run them line by line, join them into one line, or cancel. A setting
  under Terminal turns the question off.
- Web panes follow Folio's light or dark theme; a setting can pin either. A
  site's icon that would disappear into the bar it sits on gets a small round
  plate.

### Changed

- When a pasted block is one command wrapped across lines (each line but the
  last ends with `^` in cmd, a backtick in PowerShell or `\` in a Unix
  shell), the paste card's Enter joins it into one line and drops those marks.
- The multi-line paste card works like any two-button dialog: Tab and
  Shift+Tab move between Join and Run line by line, Enter presses the
  highlighted one, Esc cancels.
- In a Markdown preview you are editing, every block a selection touches shows
  its Markdown, as in Obsidian; a table the selection only passes through stays
  rendered. The blocks change when you let go of the mouse, not while you drag.
- A local HTML page in the preview can load its stylesheets, scripts and fonts
  from the web.
- A ⌄ menu you click now stays open until you press Esc, click elsewhere or
  click the ⌄ again; resting on it still shows it only while the pointer is
  there.
- A multi-line paste into PowerShell now waits on the input line for Enter.
- A shortcut can now use Ctrl with a letter; the row notes that the key no
  longer reaches the shell.
- Ctrl+click on a network-share path or on a mailto:, vscode: or other link now
  hands it to Windows or macOS. Links inside a previewed document do the same.
- The glance card's bottom line shows the file's folder; click it to find the
  file, Ctrl+click to show it in Explorer.
- On macOS, the Option key row in Settings > General explains itself in two
  lines.

- In the Markdown preview, a paragraph turns into its source when the gesture
  ends, not while a selection is being drawn across it.

- The glance card's shadow and the tooltip's padding and corners now match the
  rest of the float-tag family.

- The Git page's row height, head and row type, and section labels now match
  the rest of the window.

- Every pane's head title is the same size as the float and glance heads', and
  the pane head's `⌄`, the preview switch, the float's dock and the files
  root button now stand in the same tool box every other head control uses.
  The formula band's own buttons, which already reuse
  the pane head's, grow with it.

- The command palette's field and rows are the same text size as the rest of
  the window.

- The first-run card's option rows are the same height as a Settings row.

- The section labels inside the right-click and `⌄` menus are the same size
  and spacing as Settings and the rail.

- Every Settings combo wears the same `⌄` every other drop-down opener wears,
  and the dialog title, the combo drop-down rows, the row titles and the nav
  items are on the same scale as the rest of the window.

### Fixed

- Folio no longer stops within seconds of launch when a restored window's
  shell prints its first prompt before the window has drawn; this stopped
  every launch on macOS.
- The multi-line paste card's title no longer runs under its × button; a very
  long profile name is shortened with an ellipsis.
- A zoomed picture in a floating window can be dragged to pan it, and a
  double-click zooms it in or out, as in a pane.
- The folder at the bottom of the glance card now lights up under the
  pointer, like every other line you can click.
- The open-in-browser arrow on a web pane showing an `http` or `https` page
  now opens that page in your browser; it used to do nothing.
- While a divider is dragged, the pane under the pointer keeps the rounded
  top-right corner its card has.
- On a slow disk, turning on PowerShell integration from the welcome card
  could report a lock error although everything was written; it no longer
  does.
- The command marks down a pane's right edge no longer cover the last column of
  text.
- The Cards setting named the wrong shortcut on macOS and after a rebind.
- In the Markdown preview, a selection dragged across the paragraph or table
  you are editing highlights it too, instead of skipping it.

- On macOS the Git page found no git, and the dark scheme setting named a
  Windows folder.
- Ctrl+click no longer freezes the window while Windows opens the file;
  Explorer comes to the front.

- Touch input — a touch screen, or a remote-desktop tool that sends touch —
  now reaches Folio the way it reaches other Windows programs: a tap is a
  click, and press-and-hold opens the menu. Windows does the translating.

- A printed path with spaces in it is a link when the file is there.

- A relative path an agent prints with a full-width colon or comma right
  behind it (`experiments/plot.png：…`) is a link again when the file is in
  the pane's folder.

- A folder an agent prints with a slash on the end (`whydrift/models/`) is a
  link, like the same folder printed without one. Clicking it shows the folder.

- A printed path followed by a full-width stop and a number or a Latin word
  (`notes.md。18 items`) is a link when the file is there.

## 0.4.3-preview — 2026-09-21

### Added

- **Rendered blocks → Repair row breaks.** Folio restores the row separators a
  coding agent's own redraw of its finished answer eats, so a matrix arrives as
  a matrix rather than as one long row. The repair compensates for another
  program's markdown renderer, and this row is how you say not to — the day
  those tools stop damaging their own output, it stops being a repair. It ships
  on, it reaches the formulas already on screen the moment it is changed, and
  either way it never alters what copying a formula gives you.

- **`folio --remove-explorer-menu` takes Folio back out of Explorer's
  right-click menu, without opening a window.** Both entries go: the one on
  Windows 11's first page and the classic one under "Show more options". It is
  the piece that was missing from every way of removing Folio — there is no
  installer, so deleting the files left a menu entry pointing at a `folio.exe`
  that is no longer there, and the switch that could have taken it off went with
  the folder. A registration belonging to another copy of Folio on the same
  machine is left exactly as it is; one whose `folio.exe` has gone is cleared,
  because nobody is answering it. It prints one line saying what it removed and
  what it left, exits `0` when the machine is the way you asked for it —
  including when there was nothing to remove — and non-zero only when a removal
  was refused, with the reason on standard error. `docs/install.md` has the
  per-channel steps.

- **Terminal settings now include a separate CJK font choice.** Automatic uses
  Folio's platform defaults, and an installed Chinese, Japanese or Korean face
  can be chosen without changing the monospace font used for ASCII.

- **`folio --uninstall-cleanup` undoes what Folio wrote outside its own folder,
  in one command and without a window.** The `$PROFILE` line, the agent hooks,
  the Explorer entries and the PSReadLine module, each reported on its own line
  with what was removed and what was left. Hooks and Explorer entries belonging
  to another copy of Folio that is still on the machine are left alone. It exits
  `0` when the machine is the way you asked for it, including when there was
  nothing to remove; `1` names a refusal to fix and retry; `2` means a Folio is
  running, or, with `--purge`, that a process still holds the data. `--purge` on
  the same command also deletes settings, sessions and browser data — both
  Windows data roots and the legacy one, or all six macOS locations — while
  keeping the dated recovery copies beside your own configuration files. The
  application folder is never deleted. On macOS, Folio cannot tell whether
  another program holds that data, and the command says so as it starts rather
  than implying a check it never made. Windows also ships `uninstall.cmd`, which
  is the same command by double-click. `docs/install.md` has the per-channel
  steps.

- **`folio --remove-shell-integration` takes Folio's line out of your PowerShell
  `$PROFILE`, without opening a window.** It is the same remover the settings
  switch uses, and it matches only the exact forms Folio itself writes — never
  "a line mentioning `folio.ps1`", which may be your own. A profile that is
  read-only, hard-linked, symlinked, or in an encoding it cannot rewrite is
  refused and left byte-identical, with the reason on standard error. The
  profile is replaced through `ReplaceFileW`, so its permissions, alternate
  streams, attributes and creation time survive.

- **A page for anyone who already deleted an older Folio.**
  `docs/recovery-after-deleting-folio.md` names the exact `$PROFILE` line to
  remove from which file, and the hook entries to delete from each coding
  agent's own configuration — copy-and-paste, with no Folio needed. It exists
  because a copy that is already gone cannot repair its own marks.

### Changed

- **When Folio's window pauses, its own log now names the call it was inside.**
  The log records the GPU adapter Folio actually opened, then separates surface
  acquisition, frame composition, submission and presentation from one another;
  terminal-output turns say whether time went into the ring, the parser,
  detection or publication, and input turns name both the event and either IME
  platform call. A stall line also carries the run's age and its own number, so
  one day's recording can show whether pauses grew as the session aged.

- **The log now names the GPU Folio asked for as well as the one it got, and a
  laptop with two can be told to try the other.** Folio has always asked for the
  highest-performance adapter, which on a laptop with two graphics chips is the
  discrete one; it still does, and nothing about a normal run changes. What is
  new is that the `GPU adapter` line in `diagnostics.log` says what was asked
  for beside what the driver answered, and that setting `BT_GPU_PREFERENCE=low`
  for one run asks for the integrated adapter instead
  (`docs/BT-ENVIRONMENT.md`). It is there to find out whether a particular
  machine's long pauses belong to its discrete GPU — the same build can be run
  both ways and the two recordings compared.

- **A save in the preview editor replaces the content and keeps what the file
  was carrying.** On Windows the alternate data streams (the `Zone.Identifier` a
  download carries), the DACL, the creation time and the attribute word travel
  through `ReplaceFileW`; on Unix the ownership, the mode and every extended
  attribute — quarantine, Finder tags, `user.*` — are put on the replacement
  before the rename. **Content is guaranteed and what the file carried is best
  effort**, stated in that order: a volume that answers that it has no such
  operation, and has provably changed nothing, gets the plain writer instead,
  and a metadata step never fails a save on any platform. A symlinked or
  unopenable name keeps the plain writer, as before; **a hard-linked target keeps
  it too**, so the file's second name still reads the old bytes — the preserving
  replacement refuses such targets rather than breaking the link. The staging
  file is born private and widened afterwards to the mode the replaced file
  carried, so a private note is never world-readable, not even for the length of
  one write. **One window is open and recorded:** `ReplaceFileW` is a sequence
  and not an atomic rename, so a crash or power loss between its two halves
  leaves the old document under a `.tmp-<hex>` name that nothing in Folio looks
  for.

- **Folio installs its PSReadLine module only where the place is empty or its
  own.** Until now the install door had no occupancy check at all: it wrote its
  nine files into `<Documents>\WindowsPowerShell\Modules\PSReadLine\2.4.6`
  whatever was standing there, and two states of the settings row let that write
  through over a module the reader had installed from the PowerShell Gallery —
  the folder then read as Folio's, so switching the row **Off** deleted it and
  the gallery's `PSGetModuleInfo.xml`, `en-US\` and catalog with it. **This is
  byte-identical back to v0.3.0.** To tell whether it happened to you, read the
  version stamp on the module in that folder and look for the record the gallery
  leaves beside a module it installed:

  ```powershell
  $d = Join-Path ([Environment]::GetFolderPath('MyDocuments')) 'WindowsPowerShell\Modules\PSReadLine\2.4.6'
  (Get-Item "$d\Microsoft.PowerShell.PSReadLine.dll").VersionInfo.ProductVersion
  Test-Path "$d\PSGetModuleInfo.xml"
  ```

  A version containing `-bt.` is Folio's copy — only Folio's own builds put that
  in the string — and anything else is yours, and untouched. Folio's copy **with**
  `True` on the second line means a gallery install of yours stood there first
  and was written over: install the PSReadLine you wanted again from wherever you
  got it, at the version you had. Folio cannot put back a module it replaced, and
  it does not try to. From 0.4.3 the check lives inside the one function that
  writes: a folder is Folio's when the assembly is ours by bytes or by the
  `2.4.6-bt.` stamp, or when there is no assembly and every name in it is one
  Folio itself writes, and anything else is foreign — neither written to nor
  deleted, with both verbs on the row dark over it. The disk fact is read before
  the stored invitation, so a remembered "installed" can no longer offer the
  button over somebody else's module. Removal was narrowed with it: the nine
  names go, and the directories go only while they are empty, so the records
  beside a mixed folder an older Folio left stay where they are and the cleanup
  door names them.

- **Folio's line in your PowerShell `$PROFILE` is one guarded form, and existing
  installs are rewritten at start-up.** The bare dot-source line errored at every
  PowerShell start once `%APPDATA%\Folio` was gone — a Folio that had been
  deleted went on making an error in a file that is yours and not Folio's. The
  line is now one exact managed form that is silent when the script it names is
  missing, in Windows PowerShell 5.1 and PowerShell 7 and under strict mode, and
  legacy lines are rewritten to it when Folio starts, off the window thread,
  across every profile file Folio has written to and every one it can find. An
  account still on the legacy data root keeps a line that loads the script it
  actually has. Turning the integration off is recorded, and start-up then does
  nothing for that account.

- **An agent hook belongs to the `folio.exe` it names.** Until now Folio
  recognised its own hook entries by a marker alone, so one copy removed
  another's live hooks and an install silently replaced them. Ownership is now
  read from the executable the entry names: Folio removes or refreshes an entry
  naming this copy, removes one naming a `folio.exe` that no longer exists, and
  leaves one naming another copy that is still there — taking that one over needs
  a second, explicit press within thirty seconds, and the paths are named before
  it happens. Only the operand's own file name says whether an entry is a Folio
  at all, so a reader's own hook that happens to use the same words is a stranger
  and stays; an entry Folio cannot decode is nobody's and has no say over the
  entries beside it; and the bare `folio.exe` 0.4.2 wrote when it could not name
  its own path names no copy, so it is removable rather than permanent. A
  configuration path reached through a link is resolved once, at the top of the
  operation, and only to a regular file inside the folder that path names — so a
  machine whose `~/.claude` is a junction can install and uninstall like any
  other, while a target outside the folder, a link to nothing, a hard link and a
  read-only file are refused each with its own sentence, and the row says which
  instead of reading Off over hooks that are firing. The entries are written in
  each agent's direct-execution form, which also ends a quoting hazard on Windows
  where a path containing `$` or a backtick was expanded by a shell. Folio
  refuses to write a hook at all when it cannot say where its own executable is,
  or when it is running translocated on macOS. Updating hooks may reformat that
  agent's JSON settings; a dated backup is kept beside the file.

- **The offer to switch the PowerShell integration on asks whether you already
  have it, not whether Folio wrote it.** Two facts had been folded into one, and
  the offer appeared in front of someone whose profile already loaded
  `folio.ps1` by their own hand. A profile Folio never wrote to is no longer
  claimed by Folio's record of where it has written.

- **The window thread never asks a filesystem about a path a program printed.**
  A hover resolved a reference by calling `symlink_metadata` and `is_dir` on the
  thread that draws, three times per pointer move and uncached; a drive letter is
  lexically local whatever it stands for, so a mapped network drive whose server
  is gone — or a junction on a local disk into a dead share, which needs no
  mapped drive at all — held the event loop for the redirector's own timeout,
  re-armed on every motion over the cell. The pane's printed-path ledger is the
  single owner of "is this a real, readable, local path" now, and the hover, the
  press, the pointing finger and the glance card read it and call nothing; the
  question itself is asked on a lane of its own that nobody waits on, so a stat
  blocking inside SMB cannot starve the formulas and pictures on the decoration
  queue. An unanswered name is not a link yet, which is the rhythm a bare printed
  path has always had, and an `OSC 8` target is asked about on the pointer event
  that meets it.

- **On Windows the terminal names its own Chinese family, and the weight asked
  for never changes it.** A chosen family with no bold cut keeps its regular face
  rather than leaving for another family's bold, so one bold word in a line of
  Chinese is no longer set in a different face. Which family owns a script is
  read from the font's own `OS/2` declaration, with `cmap` block coverage where
  it declares nothing, never from one sample character. Proportional text and
  previews keep their own YaHei-first chain and now name their family too. Font
  enumeration stays off the window thread.

- **Three diagnostics lines are always on, and none of them contains typed
  text.** A shown window that has owed a picture for longer than the threshold
  and shown none writes one line. A minute in which file reading went over budget
  with no input from you writes one line naming the lanes that read and the three
  most re-read **basenames** — never a directory, never contents; the bounded
  name table is cleared every minute. A composition that starts inside a live one
  (`shape=restarted-inside-a-live-composition`) or ends without ever having
  started (`shape=ended-without-a-start`) writes one line carrying the live
  pre-edit's byte length and no text, at most 32 per window. `docs/PRIVACY.md`
  says what may appear and advises reading it before attaching a log to an issue.

- **`BT_IME_TRACE` no longer records composed or committed text.** It writes
  event kinds, byte lengths, cursor ranges, rectangles, static reasons and
  results, and a focused pane now records when an input method is active and has
  not engaged. Older builds wrote the literal characters an input method
  produced.

### Fixed

- **A matrix an agent printed is set in the rows it was written in, in three
  places it was not.** Coding agents redraw a finished answer through their own
  markdown renderer, which eats the `\\` that ends a row of a matrix, an
  `aligned` block or a `cases` block; Folio has restored those for a while.
  Three cases were wrong. A row end inside `\text{…}` gained a row break that
  broke the text open, because a backslash one brace deep belongs to whatever
  opened the brace and not to the block. A line end inside `\begin{equation}`
  gained one too, although an `equation` holds a single formula and has no rows
  to separate — so what it drew was a row nobody wrote. And a nested
  `\begin{array}{cc}` was not repaired at all, because the scan looked only at
  the environments that may open a block on their own. The rest of the redraw's
  damage is still left exactly as it arrives, and deliberately: `\,` arrives as
  a comma, `\[` as a bracket, and a line holding only `=` is deleted outright —
  none of those can be put back without typesetting an equation nobody wrote.
  What is repaired is repaired for the typesetter only; copying a formula, or
  showing its source, gives back the bytes the terminal received.

- **Folio names the family it draws Chinese with, instead of leaving the choice
  to the font library.** The terminal gets a chain of its own, beginning with
  **NSimSun** on Windows — the family the Windows terminal was measured already
  resolving to in 0.4.2, reached by falling through the library's own search
  rather than by being chosen; 0.4.3 makes it the decision, and Settings ▸
  Terminal can name another family. Proportional text — headers, tab titles, the
  files column, the preview — keeps its YaHei-first chain and now names it too,
  so a header asking for a medium weight no longer falls through the library's
  exact-weight filter to SimSun.

- **Pasting a screenshot no longer makes Folio copy the same picture three
  times before it uses one of them.** A screenshot tool puts the same picture on
  the clipboard in several shapes at once — on Windows a `PNG`, a `CF_DIBV5` and
  a `CF_DIB`; on macOS a PNG and a TIFF — and Folio was copying every one of them
  into memory, on the thread that draws the window, before handing the best one
  to the worker that writes the file. For a 4K screen that was about 66 MB copied
  to use perhaps 4 MB of it, and up to three synchronous round trips into the
  application the picture was copied from, each of which can render the picture
  on demand. Folio now walks its preference list and stops at the first shape it
  can see is whole — a few hundred bytes of header, no decoding — so one shape is
  copied and the source is asked once. What ends up in the folder is the same
  picture it always was. Sources that advertise a picture shape and then hand
  over something no decoder can read, which some browsers and remote-desktop
  clients do, still paste: Folio reads the header, sees it is not a picture and
  takes the next shape, exactly as it used to after copying all of them. A source
  that offers only the older shapes is read as before, and text or a file list on
  the clipboard still wins over a picture without any of it being read.

- **A local page or PDF whose path contains Chinese — or a space with `{`, `}`,
  `^` or `` ` `` in the name — now opens in the preview, instead of being turned
  away by Folio itself.** Double-clicking `报告.pdf` under `D:\文档\项目 (1)\`
  drew Folio's own refusal card: the window had opened the file and then refused
  it, because it was comparing two *spellings* of one path where it meant to
  compare the path. The browser engine re-spells a local address in its own
  form — every character outside a small set comes back percent-encoded — and
  the two strings no longer matched. Folio now reads a local address as the file
  it names, once, at the door, so the two spellings are one answer. The address
  row shows the ordinary path again (`D:\文档\报告.pdf`, not `file:///D:/%E6…`),
  links to files beside the page, in-page jumps and reload keep working, and a
  session saved before this change still reopens its pages. Nothing that was
  refused for a safety reason is opened now: a path that walks out of the page's
  own folder, a network share, or an address that matches only after a spelling
  is guessed at is refused exactly as before. Reported as issue #7.

- **`diagnostics.log` now always opens with the line that says which build
  wrote it.** The file a bug report arrives as is a stack of runs, and the line
  between them carries the version, the commit and the process id. It was
  written only by a run whose diagnostics went to that file, so a run started
  with a trace variable set — or one whose log would not take the program's
  output — appended its watchdog's lines to a file with no such line anywhere in
  it, and nothing in what you sent said which Folio had written it. The line is
  now written when the log is opened, before the run has said anything else, on
  every kind of run.

- **An idle Folio window now lets the event loop sleep.** Wake-up deadlines are
  retained as absolute appointments owned by the event that armed them instead
  of being renewed from each loop turn; unchanged macOS menu inputs also stop
  before entering AppKit, and memory diagnostics no longer query the platform
  on every wake.

- **A PowerShell script now opens in the preview highlighted, instead of as
  plain text.** `.ps1`, `.psm1` and `.psd1` files, and a ` ```powershell `,
  ` ```pwsh ` or ` ```ps1 ` fence inside a Markdown document, get the same
  keywords, strings, comments, numbers and function names every other language
  has had — on Windows, on macOS and on Linux, with nothing new to install.
  PowerShell was the one common language missing from the set of grammars Folio
  carries, for a reason that was never visible from the outside: the grammar
  needed one pattern rewritten before the pure-Rust regex engine Folio uses
  would take it. The rewritten line, what it was, and why it means the same
  thing are recorded in `assets/syntaxes/README.md`, beside the grammar itself.

- **Folio no longer reads its installed PSReadLine module off disk on every turn
  of the event loop.** Once a Windows PowerShell pane had reported its PSReadLine
  version — or the Terminal settings page had been opened, which asks the same
  question — the clock run's invitation check re-read the module from disk on
  every turn, for the rest of the session, to answer a question the Settings row
  asks once. The module is nine files and 437 KB; the reads come from the file
  cache and were measured at about 100 MB a second, for as long as the window was
  open, with nothing on screen or in the log to say why. **0.4.2 has this defect
  too, and restarting Folio was the only relief.** The fact is now owned once by
  the application rather than per window, and read at three edges: the moment the
  version answer lands, an install or removal of the module, and the opening of
  the Terminal page. A redraw or a hover on an already-open page is not an edge.
  The rule this establishes is written down: a clock-run entry is a deadline or
  an edge, never a poll, and a quiescent turn does no filesystem, registry,
  PATH-search or process-start work.

- **A frame a program held inside a synchronized update is no longer dropped,
  and ending one keeps the sequence it interrupted.** Folio has two readers of
  the instruction that opens a DEC 2026 block, and they disagreed on two
  spellings of it: `CSI ? 1 ; 2026 h` and `CSI ? 2026 : 0 h` opened a block in
  one and none in the other, so a window resized at that moment installed a grid
  the held bytes had never reached — off the screen and off the history alike.
  Both read every parameter now, and the first sub-parameter of each; an open
  block ends on an exact byte match, because a parser holding one searches bytes
  and reads no parameters at all. Separately, the deadline that closes a block a
  program never ends used to throw away the escape sequence the boundary parser
  was inside along with the block's own bytes, so the rest of that sequence's
  payload was printed into the terminal as text. One function owns the release
  now, and it never writes the flag that says a sequence is open.

- **The key that redraws your prompt is sent only to a prompt the shell opened
  in order.** `ESC[24;8~` is what `folio.ps1` binds `InvokePrompt` to, owed after
  a ConPTY resize; whether a prompt was open was read from an `OSC 133` region,
  which any program can open by printing one — a file through `cat`, a git author
  name, a compromised motd. The next resize then wrote those seven bytes onto the
  standard input of whatever was really running: `ssh`, `python`, an editor, an
  agent's own display. The marks themselves stay permissive, deliberately, since
  a program printing a whole cycle cannot be told from a nested shell speaking
  the protocol; the order is checked once, where bytes leave for the child.
  `shell_prompt_opened_in_order` asks for an open region, for the `B` to have
  stood in a prompt an `A` opened, and for no command this session watched start
  that it has not watched end. A nested integrated shell keeps its marks and is
  not typed at while the command it runs inside is live.

- **A printed path the disk refused is asked about again when the program prints
  it again.** A denial used to stand until the pane's next `OSC 133 D`, and a
  pane whose foreground program is one agent running for hours never ends a
  command — so a file the agent named before writing it stayed dark for good,
  including over the finished file. A denial is re-asked when a live row whose
  fingerprint changed still spells the name; a repaint is not a printing, so an
  unchanged row and a full-viewport redraw both cost nothing, no clock is
  consulted, yeses are never re-asked, and a re-ask enters the same bounded
  budgets by the same door.

- **A name that is not there says "not found"**, where a reveal used to hand the
  file manager a folder nobody had asked for — and on macOS to post nothing at
  all. The routing table reads existence itself, so no arm can forget it, and the
  press re-asks the question although the pane already holds an answer.

- **A link under a resting pointer answers the first click.** The ledger's
  question was put from pointer motion and nowhere else, so a path that arrived
  by a wheel scroll or a fresh line of output, under a pointer already standing
  on it, was never asked about: clicking it changed nothing, repeatably. One
  function takes that question now and four doors ask through it — the pointer
  move, the press going down, the hand-over modifier going down, and a frame
  redrawn under a pointer standing still — with no filesystem call added to the
  window thread to make it true.

- **The Settings page is laid out when its content changes, not when the pointer
  moves.** Every reader of the page's geometry in a turn — hit test, hover,
  drawing, scroll clamp, the long menu's scroll-to-selected, the expansion clock
  — laid the whole page out again, two or three times per pointer callback and
  about 145 times in one turn. The geometry is a function of content, size, scale
  and language, and it has one owner now that the readers share. Counted: opening
  the page and moving the pointer across it 64 times went from 257 layouts to
  one.

- **A formula's two marks are placed from the frame being drawn, and stop when
  the block lands.** They read the picture *before* the one being presented, so
  during a change between a block's typeset picture and its source they trailed
  the band by a frame and snapped into place when it landed. The band's own
  geometry had a second fault at the same moment: its height and opacity were
  interpolated while its width flipped in a single frame, so its ground and both
  marks, which sit against the block's right edge, jumped sideways on the landing
  frame of a shrink and the first frame of a grow — and the flight was settled
  before that frame was composed, so it went on easing for another 90 ms after
  the block had stopped. A window with no marks on screen now asks the picture
  nothing at all.

- **A focused pane is no longer sent a focus report it did not ask for.** Every
  time a program turned focus reporting on, Folio reset what it believed the
  program knew and sent an opening `CSI I`. ConPTY re-asserts focus reporting at
  every program teardown and when the shell reads cooked input, so the byte
  arrived at the prompt as a literal `^[[I`. A program that has just subscribed
  already assumes the pane is focused; only the contrary is owed.

- **A waiting card keeps the whole of its halo, and its dot breathes.** An outset
  decoration grows from the card as drawn and is never clamped a second time; the
  first card's top is the list's top exactly, so clamping the grown box had been
  costing the waiting halo its entire top outset — 6 device pixels at 200% — on
  every frame since the column existed, and the flight shadows were the same
  shape. A decoration now grows only into the room its layout gives it, one
  amount for all four sides, floored to whole device pixels, so a clamped card's
  ring stays concentric and no scale that was already exact changed. The status
  dot had never pulsed at all: the design page it was transcribed from names an
  animation it never defines, and the transcription inherited the name without a
  curve. It now takes the window's own 1.7-second breath, the one the halo uses;
  reduced motion answers each channel's flat value — no halo, full dot.

- **A zoomed pane's name is no longer printed under the zoom mark.** Three
  functions owned "where the name starts" and only one of them knew about the
  zoom, so a zoomed web pane set the first letter of its name in the same column
  of pixels as the accent mark. The head is laid out once now, the mark is one of
  its slots, and the name's left edge is derived from the slots actually present.
  That pin caught an older overlap with it: a preview head with no room for a
  name at all still placed the switcher and its badge under the tools.

- **A preview pane too narrow for its switcher no longer swallows the keyboard.**
  The layout folded the menu away while the window went on believing a popup was
  up, so one press on the name of a pane dragged under about 262 logical pixels
  ate every keystroke over a glass with nothing drawn on it. Each popup anchored
  inside a pane has one answer to "would this draw anything" now, read by both
  the layout and the window, so being drawn and taking the keyboard are the same
  answer. Neither that menu nor the root menu folds for want of an anchor any
  more: the switcher hangs from the name when the head wears no pill and the root
  menu from the caption when the head carries no button, so the list of what the
  preview has open stays reachable at every width, by pointer and by keyboard.

- **A clipboard picture's shape is checked before it is decoded**, on the one
  encoding that was not checking it. There is no TIFF decoder in this tree, so
  the shape comes back out of the platform — the representation's own pixel
  width, height and depth — and is judged by the same ceiling the PNG and DIB
  arms use, and that judgement is the argument the decoding call is given. It
  matters because an allocation failure inside AppKit ends the process rather
  than returning an error, so a picture whose bytes are all there and whose real
  shape is past the ceiling is now turned away instead of drawn at any cost.

- **macOS: the loser of a two-launch race no longer keeps a window whose session
  is discarded.** The data directory's claim is the single owner of "I am the
  writer" and both of its endpoints are opened off it; ungated, the loser bound
  the names first and the writer latched itself to nothing for the life of the
  process, so every later launch landed in the window whose session writes go
  nowhere. **And a preview goes to the last address it was given**, so an address
  superseded by a later navigation is not replayed a round-trip later.

- **An italic request on an upright-only CJK family stays italic.** Writing the
  matched face's style back turned an italic request into Normal, so the
  synthetic slant was never applied: italic Chinese in the terminal, and
  `*emphasis*` in a preview, drew upright.


## 0.4.2-preview — 2026-09-18

### Added

- **Dragging a file out of the files column into the middle of a terminal now
  pastes its path, spelled for the shell running there.** The pane you are over
  says which of the two things it will do before you let go: aim at a pane's
  edge and you get the same split preview you have always got, and the file
  opens beside it; aim at the middle of a terminal and the pane lights up with
  `Paste path` on it, and the path arrives on that terminal's command line —
  the one you dropped it on, not the one you had been typing in. It is the same
  quoting a file dropped in from File Explorer or the Finder gets, so
  PowerShell, `cmd`, a WSL shell and the rest each get the spelling they read,
  and Folio runs no command of its own: the path is put in front of the cursor
  for you to finish the line. A preview pane and a files column are unchanged —
  their middles still mean what they meant — and `Esc` still calls the whole
  thing off. If anything moves between the moment the pane lights up and the
  moment you let go — your hand to another pane, a pane closing, a tab closing
  under it — nothing is written at all, rather than written somewhere else. The
  terminal that receives the path also takes the keyboard, so the next thing you
  type — `Enter`, or the rest of the command — goes to the shell you dropped
  onto; a drop that writes nothing leaves the keyboard where it was.

- **Dropping a file onto Folio now puts its path on the command line.** Drag a
  file out of File Explorer or the Finder and let go of it over a split, and its
  path arrives in the terminal you dropped it on — not the one you happened to
  be typing in — spelled for the shell running there. It is the same quoting a
  file you *copied* has had since 0.4.1, so PowerShell, `cmd`, a WSL shell and
  the rest each get the spelling they read. Several files let go of together
  arrive on one line, one argument each, and a name the shell has no way to
  spell is reported instead of being mangled. Folio runs no command of its own:
  the path is put in front of the cursor for you to finish the line. The terminal
  that receives the path also takes the keyboard, and Folio comes to the front —
  you dropped the file here, so here is where you can carry on typing. A drop
  that writes nothing changes neither, and a file let go of anywhere that is not
  a terminal — over a card Folio is asking you something on, over a floating
  window, on the tabs or in the gap between panes — is not typed anywhere at
  all, rather than going to whichever pane you were last typing in.

- **A picture on the clipboard now pastes as the path of a file Folio writes
  for it.** A screenshot taken with `Win`+`Shift`+`S`, or with
  `⌘`+`Ctrl`+`Shift`+`4` on a Mac, is on the clipboard as a picture rather than
  as a file, so pasting it into a terminal used to type nothing at all — there
  was nothing there a shell could be handed. Folio now writes it out as a PNG
  and pastes that file's path, quoted for the shell in the pane exactly as the
  path of a file copied in Explorer or the Finder already was. What the
  clipboard holds still decides in one order: a copied file pastes its path,
  text pastes as text, and only a clipboard holding a picture and nothing else
  becomes a file — so copying a picture in a browser, which puts the page's own
  text on the clipboard beside it, goes on pasting the text. The files are
  written to `%TEMP%\folio\clipboard\` on Windows and to the same folder inside
  your own temporary directory on a Mac, named for the moment they were taken,
  and Folio keeps the twenty newest and removes the rest as it writes.

### Changed

- **When Folio's window stops answering, its own log now says which kind of
  event it was answering.** The line Folio writes about a window that held on
  too long used to end at `window_event`, which is every key, every pointer
  move, every redraw and every resize under one word; it now names the handler
  the event went to — `keyboard_input`, `redraw`, `resized` and ten others — so
  a report about a window that froze for a few seconds says where inside it the
  time went. And a run started with `BT_PERF_TRACE` set now writes a full hang
  report after two seconds of silence instead of five, which is where the stalls
  people actually notice live; a run started without it is unchanged.

### Fixed

- **Everything that moves in a window is now drawn once per display frame, on
  both platforms.** Turning a typeset formula over with `‹›`, and the two small
  marks that travel with the block, moved in bursts rather than smoothly: Folio
  was composing pictures as fast as the loop could turn — a dozen or two inside
  one ninety-millisecond motion, far more than a screen can show — and then one
  of them waited the better part of a tenth of a second for the display to take
  them, so the eye read a flurry of near-identical steps and then a pause.
  Windows was the worse of the two. A motion now asks for the next picture the
  display will actually show, at the refresh rate of the monitor the window is
  on, so a formula turning over and its marks travel evenly; a 144 Hz screen
  gets twice the steps a 60 Hz one does. The same rate now governs every other
  fade and slide in the window, and a window with nothing moving in it still
  falls completely silent. A pane printing hard no longer holds anything still
  either: whatever a picture was drawn for, it draws every motion at the instant
  it is drawn, so a formula turning over beside a busy shell keeps moving and
  still finishes on time.

- **A typeset formula's highlight now leaves as soon as the pointer does, like
  every other hover.** Move off a formula and its shading and its two small
  marks stayed for another half-second before they began to go — the only thing
  in the window that waited. They now start leaving on the same movement that
  takes a pane header's buttons, a tab's close, a link's underline and a tooltip
  away, and they fade out over the same ninety milliseconds they faded in on.
  Reaching for one of the two marks still cannot drop the highlight: the marks
  stand inside the formula's own shaded area, so the pointer never leaves it to
  get to them. A formula caught in the middle of turning over goes on turning
  over — looking away no longer cuts it short.

- **A formula's highlight no longer stays lit after the formula has scrolled out
  from under a resting pointer, and turning one over no longer stutters.** Two
  things shared a screen. A formula showing its `$$…$$` source instead of its
  picture had that picture drawn again on every single frame, thrown away each
  time — several hundred renderings of one formula for a window nobody had
  touched — which is the halting the change of face was reported for and which
  left every other formula waiting behind it. A formula Folio could not draw at
  all was tried again on every frame the same way, and fails the same way every
  time; it is now tried once, and again only when something it was worked out
  from changes — the text, the window's scale, the way formulas are read. And
  the pale band under a formula, with the two marks beside it, was worked out
  only when the pointer moved: if the formula itself moved away instead — a
  wheel, a full-screen program redrawing, new output, a resized window — the
  band stayed lit under a hand that was no longer on anything. Folio now asks
  what the pointer is on whenever either of the two moves, and a formula that
  comes back under the pointer before the half-second grace is up simply keeps
  its marks rather than fading them in again.

- **A formula scrolled partly off the top of a full-screen program's screen no
  longer swallows the formula below it, and what is left of it on screen is left
  as text.** When a program like Claude Code moves its output up and a formula's
  opening `$$` goes off the top of the window, the `$$` still on screen is that
  formula's closing one. Folio used to read it as the opening of something new,
  which swallowed everything down as far as the next formula's own `$$` — so the
  next formula stayed as plain text however long you looked at it, and where the
  scrolled formula's `\begin{aligned}` was still visible, that much of it was
  typeset on its own: a picture of part of a formula with the formula's last line
  sitting underneath it as text. The formula below is now typeset, and the rows
  above the stray `$$` that belong to no complete formula are left as the text
  they are. An environment that is whole on the screen is still typeset on its
  own, as it always was, and the `$$` under it stays one line of text: nothing
  on screen says what that `$$` once enclosed. A formula Folio has already
  typeset keeps its picture when its beginning scrolls off the top — that has
  not changed. It is a formula Folio meets for the first time with its
  beginning already gone that stays text: there is nothing on screen that says
  what the whole of it was, so it waits until you scroll its beginning back into
  view.
- **A file name printed right before an opening bracket is recognised as a file
  link again.** An agent that wrote `docs/report.html（commit …）` — the name, a
  bracket, no space in between — left the name dark: Folio read the bracket and
  everything behind it as part of the name and then found no such file. A
  bracket now ends a name from either half of its pair, in every script one is
  written in (`(`, `[`, `{`, `（`, `「`, `【`, `《` and the rest), exactly as the
  closing half always did. Nothing a name could carry is lost by it: a file
  whose name really holds a bracket was already unreadable without quotes,
  because the closing half ends the name too — and quoting a path still opens
  every name there is.

- **A formula no longer flashes back to its source while you scroll inside a
  full-screen program.** On macOS the system hands a terminal a program's
  output in pieces of at most 1,024 bytes, so one redraw of a full screen
  arrives as several of them a millisecond or two apart — and Folio could draw a
  frame in between, with half of the redraw on it and a formula's source only
  half written, which is not a formula, so the picture came down and the text
  showed through. Folio now waits up to three milliseconds for the rest
  whenever the system says there was more to come, and draws the whole redraw at
  once. Typing is not delayed: a keystroke's echo is the system saying there is
  nothing more, so it is drawn on the same frame as before. A program that
  pauses in the middle of writing its own redraw can still be caught half-drawn
  — nothing outside that program can know it has not finished — unless it marks
  its redraws with synchronized output, which Folio has always honoured.

- **A formula scrolling back into view inside a code block stays code.** When a
  formula came back onto the screen, Folio asked whether it still reads those
  lines as a formula — but it worked out the answer for those lines on their
  own, while reading the screen as a whole can reach a different one. On a
  screen whose first `$$` belongs to a formula that began above the top of it,
  the two disagree: reading the whole screen finds a code fence and leaves the
  `$$x^2$$` below it as code, and the shorter reading did not see the fence at
  all — so a picture appeared over a line inside a code block, went away on the
  next redraw of the same screen, and came back on the one after. The question
  is now answered once, by reading the whole screen, which is the same reading
  everything else in Folio uses.

- **Folio no longer looks for a formula it has already failed to find, over and
  over, on a screen that has not changed.** When a formula scrolls out of view,
  Folio keeps its picture aside so that it can be given straight back the moment
  the same text comes into view again. Looking for it means reading the whole
  screen and working out what is on it, and that was being done afresh on every
  read from the program — so a full-screen program that redraws its whole screen
  each time you press a key made Folio do all of it on every keystroke, for each
  formula it was holding aside, to reach the answer it had reached the moment
  before. It is now asked once and asked again the instant anything it depends
  on moves, so a formula scrolling back into view is still typeset in the very
  frame that brings it back.

- **A picture Folio has just taken down does not come back a moment later.**
  While a full-screen program or a reprinting one is redrawing, Folio holds the
  formulas already on the screen steady. If something ruled one of them out
  during that redraw — the shell saying those lines are the command line you
  type on, or Folio reading them again and deciding they are no longer a
  formula, for instance because a code fence opened above them — the picture
  went, and then the end of the redraw put it straight back, over lines it had
  just been ruled off. A formula ruled out while a redraw is in progress now
  stays out; one that is worked out again in the same redraw keeps its new
  picture.

- **After dragging a window's edge back to where it started, formulas in that
  pane are typeset again — they used to stop for good.** If a drag, a divider,
  a zoom or a move between monitors ended on the same size it began on, the
  pane it happened to was left believing the gesture had never finished. Nothing
  looked wrong at the time, and nothing ever came back: from that moment on
  that pane typeset no formula, drew no table, and showed no picture for an
  image path you printed — the ones already on the screen stayed, so the change
  was easy to miss until the next thing you ran came out as source text and
  stayed that way. Anything else Folio waits for a quiet screen to do was
  waiting on the same signal, so it stopped too. It is over when the gesture is,
  now, whether or not the size changed; the shell in that pane is still told
  only when its size actually moved, so nothing is sent to it that it does not
  need.

- **Programs that ask which terminal they are running in now get an answer.**
  Folio was silent when a program asked, and a terminal that says nothing is
  treated as one that can do nothing — so full-screen programs such as Claude
  Code never went on to ask whether Folio can update the screen in one piece,
  and drew their frames the old way instead. Folio now answers with its own name
  and version, the second question gets asked, and those programs switch to
  updating the whole screen at once.

- **A formula whose source was too long for the pane was read and typeset all
  over again when it scrolled up into the history, instead of taking the
  picture it already had with it.** A formula is proven on the rows of the
  screen it stands on; history is kept in lines, and a line too long for the
  pane takes two rows and is still one line. The handover counted rows and
  looked for the end of the block one line too far down, found nothing there,
  and let go of the picture — so the same formula was found and drawn a second
  time, for nothing. Nothing of this was ever on the screen: the last row of a
  block leaves the window in the same instant it leaves the live screen, so
  what came back was already out of sight. It is work that is no longer done,
  not a flicker that has stopped.

- **A formula typeset while a full-screen program was redrawing no longer
  disappears the moment that redraw finishes.** Folio holds its formulas steady
  across a redraw by remembering them when one starts — but a formula Folio
  worked out *during* the redraw was not in that memory, and finishing the redraw
  threw it away, so it went back to LaTeX and had to be worked out and drawn all
  over again. Replaying the owner's own recording, that happened at every one of
  its 117 redraws.

- **When a program finishes one screenful and begins the next in the same breath,
  the formulas on the finished one stay where they are.** Folio went on reading the
  new screen against the old one's layout, so with two identical formulas on show
  one picture was placed over the other's lines and the other went back to LaTeX.

- **A picture is never left standing over a formula that has just been edited.** A
  program that replaced a formula's body in the middle of redrawing could leave
  Folio showing the old picture over the new text until the redraw after it. Every
  picture is now checked against the lines underneath it the moment they change.

- **A formula edited in place is typeset again.** When a program rewrote only the
  middle of a formula and left its `$$` lines untouched, the old picture went — it
  was a picture of text that was no longer there — and nothing replaced it: Folio
  had already answered the question on that formula's first line, and nothing on
  that line had changed to make it ask again. A line that changes now reopens every
  formula it belonged to, and a formula whose lines come back unchanged is still
  never read twice.

- **A picture is never put on a line that is a formula plus something else.** When
  a formula scrolled back into view on the very last line of the content — the line
  a full-screen program often shares with its own "jump to bottom" chip — Folio drew
  the picture there even though it does not read such a line as a formula at all. A
  moment later it took the picture off again, and drew it for real only once the
  formula had scrolled onto a line of its own. Replaying the owner's own scrolling
  session, that was the last of its flicker. A formula scrolling back onto a
  bulleted line, a heading, or a line ending in a comma keeps its picture, and one
  indented as code is left as code — Folio asks the same question there that it
  asks everywhere else.

- **Resizing the window while a program is drawing no longer loses a formula.** A
  redraw that was still in progress when the window changed size went on measuring
  against the old shape of the screen, so a formula could be drawn over the wrong
  lines and another one lost — on a screen whose text had not changed at all. The
  same redraw no longer loses them for a frame when Windows hands back the size it
  settled on, either.

- **A formula edited before Folio finished reading it the first time is read
  again.** If a program replaced a formula's middle while Folio was still drawing
  that formula, the drawing was thrown away — rightly, it was of text that had gone
  — but nothing went back to look at what replaced it, and the formula stayed as
  LaTeX for as long as it was on the screen. Going back to look costs the same
  whether the screen is drawn thirty times a second or three hundred: Folio waits
  for the whole formula to stop moving, not just its first line.

- **A prompt that scrolls up the screen still is not typeset.** Folio decides
  what a command printed from the text itself as it arrives, and it now keeps
  that decision when the line scrolls off into the history rather than working
  it out again from where the line used to sit — so a prompt that spelled the
  same thing a command had printed stayed a prompt on its way past, instead of
  becoming a formula the moment it left the screen.

- **Dragging a window edge no longer lets a formula swallow the line under
  it.** A formula kept while you resize is put back where its source now sits,
  but it went on claiming as many rows as it used to occupy — so widening the
  window, which lets a long formula fit in fewer lines, left it covering the
  text underneath, and narrowing it left the formula showing its source until
  the next redraw. Both lasted as long as the drag. A formula now occupies
  exactly the lines its own source occupies at the width you are at.

- **Two lines with the same formulas in them no longer show each other's
  picture.** Where a line has more than one `$…$` in it, Folio draws the whole
  line's formulas as one picture, and it was filing that picture under the
  formulas alone — so two lines carrying the same formulas with different words
  between them were treated as the same picture, and whichever Folio drew first
  was shown for both. On the other line the second formula appeared in the wrong
  place, over the words beside it. The picture is now filed under where its
  formulas actually sit as well, and lines that really do match go on sharing
  one. The same is true of a line whose formulas are spread over more than one
  row: each row's picture is now filed under the part of the image it shows,
  rather than only under where that part begins.

- **Right-clicking a formula copies that formula, not one from the pane you
  last typed in.** Copy LaTeX asked whichever pane held the keyboard, and a
  right press does not move the keyboard — so in a split, copying from a formula
  in the pane you were only pointing at either did nothing at all or, when the
  other pane happened to hold a block in the same place, copied that one
  instead. All three of a formula's actions — copy, show source, and the source
  toggle's animation — now act on the pane the formula is in.

- **A formula nested past what Folio can draw is refused, rather than ending
  the program.** Some shapes of mathematics nest as deeply as they are long —
  a stack of superscripts, a fraction inside a fraction inside a fraction, or a
  short definition repeated — and following one down far enough used to end
  Folio outright, from text a program had only printed. Folio now stops at its
  limit as it reads, rather than trying to guess beforehand how far a formula
  would take it, and leaves anything past that limit as the text you printed,
  the way it leaves anything else it cannot draw. The limit is far beyond any
  formula written to be read: thirty fractions inside one another, a dozen roots
  inside one another, and every ordinary matrix and alignment are drawn as
  before. An earlier attempt at the same fix guessed the depth in advance, and
  guessed it wrong in both directions — it let several shapes of deep nesting
  through, and refused a long row of perfectly flat fractions.

- **A table of mathematics that would be too big to draw is refused before it is
  drawn, not after.** A row of column markers and a column of row markers is a
  handful of characters, and it asks for a grid as wide and as tall as both —
  eight thousand characters could have asked for seven million cells, which is
  minutes of work and more memory than Folio has. It now works that out from the
  formula itself and leaves anything past its limit as the text you printed. It
  works it out from what the formula becomes rather than from how it was written,
  so putting the markers in a group, or behind an abbreviation, or in no table at
  all, makes no difference. The limit is a sixty-four by sixty-four grid; an
  ordinary matrix, a long alignment, a definition with thirty cases and a
  multi-line derivation are all nowhere near it.

- **A formula cannot run a program.** Mathematics written for TeX has a corner
  of its notation that says "and here is some Typst" — Folio passed that through
  and ran it, so a line of text a program printed into a pane could ask Folio to
  loop forever, or to build something so large that it ran out of memory. The
  first would have left every later formula on screen as plain text, with nothing
  to show it was waiting; the second would have ended Folio. Folio now leaves
  such a formula as the text you printed, the way it leaves anything else it
  cannot draw, and the spacing commands that used to be worked out by running
  them are read instead. Nothing that was ever a formula changes.

- **One formula that cannot be drawn no longer takes the whole window with
  it.** A fault while typesetting was caught in one stage of the work and not in
  the others, so a fault in any of the rest ended Folio — every pane, every
  shell, over one line of mathematics. A formula that goes wrong now stays as
  the text you printed and nothing else is disturbed. Folio also refuses a
  formula nested past its stated limit when the nesting is written without
  braces, which it used to count only one way and let through the other.

- **A screenful of formulas all at once no longer leaves the first few as raw
  text.** Printing a dense page of mathematics — a report, a log, anything that
  arrives in one go — gave Folio more formulas to draw than it queues at a time,
  and the ones it could not take right away were forgotten rather than picked up
  on the next pass. They stayed as `$…$` until something else disturbed the
  line. Folio now comes back for them without letting a continually repainted
  line hold up the rest.

- **An inline formula in a command's output is typeset even when its picture is
  ready only after the prompt has come back.** Printing a file of mathematics
  hands Folio the whole file and the shell's "the command is done" mark in one
  breath, so every picture in it is finished a moment later — and a `$…$` was
  being judged, at that moment, against a command that had already ended. Some
  of them typeset and some were left as raw text, the same file coming out
  differently from one run to the next, and a line long enough to wrap tended to
  lose both of its formulas at once. Which text a command printed is now written
  down as it is printed, so the answer no longer depends on when the picture
  happens to be ready. Displayed `$$` blocks were never affected: they carry
  their own proof.

- **Your prompt is never typeset as mathematics, whatever it says, wherever it
  moves, and whatever a command does to the line afterwards.** Folio decides what a command printed by remembering it at the
  moment it arrives, rather than by working it out afterwards from where things
  sit — so a shell that redraws its prompt with the very text a command had just
  printed gets a prompt, not a formula, and so does one that clears the screen
  first, or reprints after a reset, or writes a shorter prompt over an older
  line. The same holds when the screen moves underneath: inserting, deleting,
  scrolling or shrinking rows carries each line's own history with it instead of
  handing it whatever used to stand in that place. And a command that writes
  over part of your prompt's line — with a tab, an accent, or by filling the
  screen first — does not thereby take the rest of it: Folio asks that every
  character on a line be one a command printed, so text that arrives by a route
  nobody has taught it about is left alone rather than taken for output.

- **Formulas printed after a full-screen program exits are typeset again.** When
  a command shows something full-screen on its way — a pager, an editor, a menu
  — and then carries on printing, everything it printed after that program left
  was treated as though nobody knew where it came from, so `$…$` in it stayed as
  raw text until the next command started. What a command prints on the screen
  it has just been handed back is that command's output, and it is typeset like
  the rest of it. What the full-screen program itself drew is unchanged.

- **A formula is no longer taken down by its neighbour's result.** Folio looks
  at every line that could be the start of something, and inside a block of
  mathematics its own body lines look like that too. When one of those came back
  as "nothing here", it took down whichever picture happened to be standing over
  it — so a matrix could vanish the instant the formula above it finished, and
  come back only when something else made Folio look again. An answer about one
  line is now an answer about that line.

- **A formula block that had partly scrolled into the history is no longer cut
  off at the bottom by the line after it.** Print the same file twice and the
  second printing pushed the first one's `$$` block up until its opening line
  had already settled into the history while its closing line was still on the
  live screen. A block standing across that join was drawn at the height of the
  three lines it was written on rather than at the height of the picture it had
  become, so a tall formula — an integral, a fraction, anything with something
  above and below the line — lost its bottom edge under the next line of
  output. The lines the block spans now make room for the whole of it wherever
  it stands, and a block shorter than its own lines is placed exactly as
  before.

- **Clicking a command's mark beside the scroll bar goes to that command every
  time, also when a formula is on screen.** A mark for one of the newest
  commands — one whose own line is still on the live screen — could not always
  be brought to the top of the pane, because there is nothing below it to
  scroll to, and Folio answered that by forgetting the jump altogether: the
  pane went back to following the output, and the moment there *was* room to
  stand on the command you were left at the bottom instead. It took a second
  click on the same mark to get there, so the same click did two different
  things. A jump is now kept as the place you asked for until you say
  otherwise, and a pane resting at the bottom still follows new output exactly
  as it did.

- **Losing the graphics device no longer closes Folio.** A power cut that
  switches a laptop to battery, a graphics driver that updates itself, a machine
  that changes which GPU it draws on: each of these takes the device away
  underneath whatever is on screen at that instant. Folio already knew how to
  ask the machine for another one and carry on, but a picture that was halfway
  prepared when the device went reached a call that could only end the run —
  the window closed, and every shell open in it closed with it. Nothing on
  that path can end the run any more: the half-prepared picture is dropped, the
  device is asked for again, and the window draws everything it was saying on
  the new one.

- **A dropped file now lands in the terminal you dropped it on even when Folio
  is busy, or when you were last hovering somewhere else.** Where the file was
  let go of was worked out after the fact — when Folio got round to typing the
  path — and it preferred the last place it had seen your pointer, which during
  a drag from another program is wherever your hand happened to be the previous
  time it was over the window. On a split, either reading could name the wrong
  terminal: the one you had been hovering before you went to fetch the file, or
  whichever one your hand had moved on to while Folio was catching up with a
  busy pane. The position is now read at the instant the file is released, and
  nothing later can change it.

- **Closing a pane or a tab no longer pauses the window while the program
  inside it winds down.** Shutting a shell down is several steps, and one of
  them waits for the console host to let go of everything running under it —
  which for a pane that had an agent or a Node program in it can take seconds.
  All of it used to happen between your click and the next frame, so closing a
  tab could leave the window sitting still for as long as the program took to
  go. The pane now leaves the window the moment you close it and is taken apart
  on its own; if something in there takes an unusual amount of time, Folio notes
  it in its own log instead of making you watch. Quitting still waits for those
  to finish, briefly and with a limit, so nothing is left running behind a
  window that has gone.

- **On a Mac, Shift+wheel now scrolls the rows a formula pushed out of view.**
  A typeset formula is taller than the line it was typed on, so it lifts the
  rows above it off the top of the pane; the chip under a full-screen program
  counts them and offers Shift+wheel to go back and read them. On a Mac that
  gesture did nothing at all. macOS turns Shift plus a wheel into a sideways
  scroll before Folio is shown it, so the notch arrived pointing along a line
  instead of up a document, and a pane asked to move up by nothing moved by
  nothing. Folio now reads it as the turn your hand made. Shift+wheel over a
  line longer than the pane still scrolls sideways, and on a Mac it now goes
  the way it has always gone on Windows rather than the opposite way.

- **Closing Folio no longer waits for ever on a disk that has stopped
  answering.** Folio writes your session to a file on the way out, and it waited
  for that write to finish however long it took. On a folder that lives on a
  network share or a cloud-sync drive that has gone quiet, that is for ever —
  the windows are already leaving and there is nothing left to click. Folio now
  gives the save three seconds, writes one line in its own log saying the save
  did not finish, and closes. What you find on the disk next time is the last
  save that completed, which may be the one that was still going when Folio
  left: the file is never half written, so whichever of the two it is, it is
  whole. Folio also keeps the marker that says this run did not see its save
  finish, so the next start offers to restore rather than assuming all was well.
  did not finish and that the last completed one still stands, and closes. The
  file itself is never left half written: a save replaces it in one move. A save
  that has already begun can still finish after Folio has gone, so what you open
  next time is the last save that completed.
- **Closing a pane whose reader is stuck no longer hangs the window.** When a
  pane closes, Folio waits for the thread that was reading that shell's output
  to come out of its last read. On one machine that wait held the window for
  five seconds. It is now bounded: the reader gets two seconds, and past that it
  is left to finish by itself while the window carries on. A shell that refuses
  to be reaped no longer leaves the console and the reader standing behind it
  either.

- **A Codex, Claude Code or Copilot configuration file Folio cannot read is now
  left exactly as it is.** Turning one of the agent rows on Settings ▸ Agents on
  or off reads that program's own configuration file first — `config.toml`,
  `settings.json`, `folio.json` — and a file Folio could not read was taken for
  a file that was not there: a single byte that is not UTF-8 somewhere in it, a
  permission that withholds it, or another program holding it open, and Folio
  wrote a fresh file over the one you had written, with no copy kept anywhere.
  Folio now tells "there is no file" apart from "there is a file and I could not
  read it". The second one leaves your file untouched, shows the row as
  something it will not write, and says so when the row is pressed. A file it
  can read is still copied beside itself before anything is changed, as it was.

- **A picture that has not changed no longer asks the GPU to draw it again.**
  Repeated redraws compare each pane and the window furniture around it with the last
  complete picture. Caret blinks, hover marks and moving panes still redraw;
  resizing and replacing a surface always get their own frame.

- **Reordering your profiles no longer closes the window when a pane is
  opened.** Moving a row in Settings ▸ Profiles, or deleting one, changed which
  profile every already-open pane thought it was running: a pane held the row's
  place in the list rather than the profile itself, and the list had just moved
  under it. Splitting or restarting such a pane started whichever profile had
  slid into that place, without saying so, and that wrong profile was written
  into your saved session, so it came back the same way the next morning. When
  the list had grown shorter than the place a pane was holding, opening a pane
  closed Folio outright, taking every tab in every window with it. A pane now
  names its profile by the profile, so a list that moves cannot move it; a row
  you really did delete costs that pane its shell choice and nothing else, and
  the pane says so in its first line.

- **On a Mac, a second Folio started from a terminal now hands over instead of
  becoming a second writer.** Which Folio is allowed to write your settings and
  your saved session was decided in a directory whose location came from
  `TMPDIR` — so a Folio started from the Dock and one started from an `ssh`
  session, a script or a login shell that clears the environment were each
  certain they were the only one. Both wrote, the later write erased the
  earlier, and the second window never found the first to pass your command line
  to. The location is now asked of macOS itself, which gives every process you
  run the same answer however it was started.
- **On a Mac, Folio no longer tells the system it has dealt with a keyboard
  shortcut that is not its own.** The summon key's handler answered "handled" to
  every hot key event offered to Folio, including ones registered by something
  else inside the same application and ones it could not read at all. It now
  says so only for the press it actually acted on, and leaves the rest to carry
  on to whoever was waiting for them.
- **On a Mac, a video left playing no longer builds up memory for as long as it
  is open.** The thread that plays a video ran without an autorelease pool, so
  everything the system's media framework handed it in passing was held until
  the preview was closed rather than released as it went. It now opens and
  drains one on every pass, so a video that plays for an hour costs what a video
  that plays for a minute does.

- **A Markdown file too big to edit now keeps up with the file.** Above 8 MB
  Folio shows the first screen of a document and will not let you type in it.
  That first screen used to be the one it was opened with, for as long as the
  pane stayed open: writing to the file from anywhere else changed nothing on
  screen, and `Reload from disk` changed nothing either. It now shows the file's
  current first screen whenever the file is written. Unsaved edits of your own
  are still never replaced — the notice about the file having changed stays up,
  with the same two answers on it.

- **A formula broken across two lines is now typeset.** When a program wraps its
  own text — Claude Code does, at the width of the pane — a formula that does not
  fit the rest of a line is split in two, with `$x` left at the end of one line
  and the rest of it starting the next. Folio read each line by itself, so the
  formula between them stayed as you typed it while the ones that happened to fit
  on a line were typeset around it. The two halves are now read together: the
  formula is set on the line that finishes it, and the piece left hanging above is
  taken down with it. A line only joins the one below it when the reading is
  unambiguous — one unclosed `$`, the matching one near the start of the next
  line, and nothing in between that starts a new paragraph, bullet or heading — so
  a price at the end of a sentence is still a price.
- **An inline formula in earlier output stays typeset when the window is
  resized.** Changing a window's width has every formula on screen set again at
  the new size. A `$…$` formula inside a command's output had to establish a
  second time that its line was printed by a command, and the evidence for that
  leaves when the prompt line the command began on scrolls out of the history —
  so an older formula came back as the text you typed and stayed that way for
  the rest of the session, while the `$$…$$` blocks beside it were set again as
  usual. Where a line was printed is now noted as the line arrives and kept with
  it, so a resize gives back the formulas it took away.

- **A typeset formula no longer flashes back to its source while a program
  repaints the screen.** A redraw arriving in several pieces now keeps the
  formula's picture until the whole turn has finished, without waiting for it
  to be typeset again.

- **Maximising or resizing a window no longer pauses when a pane has a long
  history behind it.** Every pane on screen was copying its whole terminal
  twice at the start of a resize — everything that had scrolled past included,
  on the window thread, before a single frame at the new size was drawn — and
  the second of those two copies was thrown away without ever being read. It is
  gone.

- **The tinted block behind a formula's source now stops where the text does.**
  Pressing the show-source mark on a display formula used to lay a shaded band
  across the whole width of the pane, however short the `$$…$$` lines standing on
  it were, with the two marks out at the far right edge of the window. The band
  now fits the longest of those lines, with the same clear column around it that
  the typeset formula's block has, and the show-source and copy marks sit at that
  edge — so both forms of a formula read as the same block.

- **On a Mac, a tab can be dragged to reorder it or out into its own window
  again; the window moves only when the empty part of the header is dragged.**

- **A Markdown line beginning with an angle bracket and carrying non-ASCII
  text no longer crashes the preview.** Such a line now stays readable, and
  the other tabs in the window stay open.

- **Showing a formula's source now applies to that one formula on the screen.**
  Turning a block over with the `‹›` mark used to be remembered against the
  formula's own text for the rest of the session, so printing the same `$$…$$`
  again showed that one as source too, and a formula you had once looked behind
  never went back to its typeset form on its own. Looking at the source is an
  action on the block in front of you: the next block arrives typeset, and the
  block you turned over keeps its face, including while it scrolls off the
  screen into the history above.

- **A wheel notch at the end of a pane no longer asks for the same frame.**
  When the view and its contents stay put, the wheel skips the terminal frame
  and leaves the next keystroke or pointer move less work to wait behind.
  A scroll that moves the view still draws it, and the scrollbar still gets
  its own frame when its thumb or fade changes.

- **A traced run no longer pauses when whatever is reading the trace falls
  behind.** This only concerns runs started with one of the `BT_…_TRACE`
  variables set — a diagnostic recording, not an ordinary launch. Those runs
  used to stop dead for seconds at a time, mid-keystroke, whenever the shell
  collecting the trace stopped reading it: the window was waiting for the
  recording to be taken, so the very thing being measured was what made it slow.
  The trace's lines now go to a thread of their own, and a run that produces them
  faster than they can be written drops some and says how many rather than
  holding the window. What Folio writes about itself no longer goes near that
  recording either: the watchdog that reports a window which has stopped
  answering writes the report and the line naming it into `diagnostics.log`
  through a handle of its own, so it stays at work whatever the shell reading the
  trace is doing, and so do the notes about a copied picture that could not be
  saved and a session that could not be written on the way out. The other
  messages Folio can print on that console — each of them about something that
  has already gone wrong — still go to it directly and can still wait for it.

## 0.4.1-preview — 2026-09-16

### Added

- **Settings has an About page, and it says which Folio this is.** The last word
  in the list on the left. It carries the version and the build it came from —
  the same line `folio --version` prints and the same one at the top of every
  diagnostic file, so a report about something going wrong can quote it — the
  system and processor this copy was made for, and three rows that open in your
  browser: the release notes, the place a defect is filed, and the licences of
  everything Folio is made of. The licences row opens the copy that came with
  this download where there is one, so what you read is what this copy was built
  from. Nothing on the page is a setting, so nothing on it can be changed by
  accident.

- A copied file or a copied path from Explorer/Finder pastes as one quoted
  argument in the shell’s own spelling.

### Changed

- **A typeset formula now sits in a block with room around it, and the block's
  two marks sit inside it.** A display formula keeps whole blank lines above and
  below it — as many as the window has room for — and a clear column on each
  side, so it no longer touches the text it stands between; hovering it lights
  that whole region, and the show-source and copy marks stand at its right edge,
  on its middle line, drawn as the same buttons a pane head wears. An inline formula no longer starts a few pixels
  right of where its source began, which closes the gap that opened before it in
  the middle of a sentence.

- **Switching a formula between its typeset and source forms now animates
  instead of jumping.** The block grows or shrinks to the height of the other
  form while the picture and the `$$…$$` text cross-fade, and its two marks ride
  along with it; if you have asked your system to reduce motion, the change still
  happens in a single frame.

- **The release page now also carries download files with a fixed name, so a
  link to the latest build never goes stale.** Beside the versioned archive and
  disk image there is now a `folio-windows-x64.zip` and a
  `Folio-macos-arm64.dmg` — the same bytes under a name that does not change
  from one release to the next, covered by the same checksum file.

- **The checksum files on the release page can be checked where you downloaded
  them.** Both `SHA256SUMS.txt` and `SHA256SUMS-macos.txt` now name each file
  plainly — the hash, two spaces, the file name — so putting them next to the
  archive or the disk image and running `sha256sum -c` or `shasum -c` answers
  `OK` without anything being edited first. The macOS file used to carry the
  folder it was built in ahead of the name, which sent that check looking for a
  directory nobody downloaded.

- **Two files moved out of the top of the repository.** `CONVENTIONS.md` is now
  `docs/CONVENTIONS.md`, beside the rest of the written record, and the
  `cargo-about` configuration and template — `about.toml` and `about.hbs` — are
  now `licenses/about.toml` and `licenses/about.hbs`, beside the licence texts
  they assemble into `THIRD-PARTY-NOTICES.md`. Nothing about any of them changed
  except where they are; a fork that names one by path updates the path.

- **The gates that compile now all compile the same thing.** The shortcut-table
  script and its generator asked cargo for a narrower set of crates than the test
  gate does, and one dependency came out with one feature more under one of them
  than the other — enough to make every crate above it, up to and including the
  test executable, a different thing to build. So each script rebuilt what the
  run before it had just finished building. They now ask for what the gate asks
  for, and the feature is named outright rather than arriving by accident, so a
  script run after a green gate has nothing left to compile.

### Fixed

- **On a Mac, an idle Folio window no longer keeps a processor core busy.** A
  window left open behind other windows — nothing typed into it, nothing
  printing, no watched file having moved — ran at a full core for as long as
  it stayed open. Every turn, Folio brings its file, folder and repository
  watches level with what the window is showing; doing so took out a small
  handle on the window's own loop, and on macOS taking one of those out is
  itself a request for another turn, so the window kept asking itself to wake
  up. The handle is now taken where it was always meant to be — once, at the
  moment a watch is actually opened — and a turn that changes nothing costs
  nothing.

- **Typing stays responsive while a pane prints a lot.** A build log or a long
  answer scrolling past no longer holds the window for seconds at a time: the
  output is taken in a short turn and the window goes back to answering the
  keyboard, the pointer and the tab strip between turns, however much is still
  coming.

- With the search box open, typing in a pane that is printing no longer pauses
  while the whole history is searched again.

- **On a Mac, a window that is covered or hidden no longer keeps drawing at full
  speed, and the pictures it prepared while hidden no longer pile up on the
  GPU.**

- **Text sent from a phone keyboard, or from another program that types for you,
  now reaches the terminal.** A sentence typed on a phone through its desktop
  companion, or pasted in by a tool that types on your behalf, arrived as
  characters with no key behind them — and Folio, which decides what a keystroke
  means by looking at which key it was, had nothing to look at and typed
  nothing. Such a character is now the key that would have produced it, so it
  lands wherever you are typing: the shell, the search box, a file being edited,
  a tab you are renaming.

- **Opening Settings no longer makes the window wait.** Clicking the gear used
  to freeze the window for several seconds on a machine with a lot of fonts
  installed, every time it was opened. Folio was asking the system for the list
  of monospaced families — the list the `Terminal font` picker offers — and
  waiting for the answer before it would draw anything. It now asks in the
  background: the page opens at once, the font row shows the family you are
  already using, and the rest of the list fills in a moment later. `Install
  fonts…` still does what it did — leave, install a family, come back, and it
  is there.

- **Copying a formula no longer leaves the window busy.** The tick that confirms
  the copy has always come down after a moment on screen, but the window went on
  asking to be woken for it for as long as it stayed open — one processor core,
  spent on a window doing nothing. The confirmation is now finished with when it
  leaves the screen.

- **Turning a formula into its source no longer makes the window hesitate.**
  Pressing the `‹›` mark beside a typeset block — or pressing it again to put the
  picture back — used to hitch for a moment before the block changed. Changing a
  formula makes the lines under it move, and the window was measuring the width
  of every line in the whole scrollback again to find out where they landed;
  with a long history behind you, that is the pause. It now measures the lines
  that actually changed, and the rest of your scrollback is left alone. The
  formula, the mark and the block's own tools are unchanged.

- A formula whose macros expand into more and more text is now refused instead
  of exhausting memory.

- **A formula's two marks stay with the formula.** Switching tabs or closing a
  pane used to leave the marks from the block you had been pointing at standing
  over whatever came next, until you moved the mouse. And in a window split into
  panes of different sizes, the marks in an unfocused pane were placed — and
  could be pressed — as though that pane were the size of the focused one.

- Inner products and bra-kets written with `\langle … \rangle` now typeset.

- **Aiming a card's window with the wheel keeps up with the hand.** On a tall
  card over a pane with a long history, every notch used to copy out every line
  between the bottom of the pane and the place the card was pointing at — three
  times over, for one row of movement — so the card stuttered and the notches
  piled up behind it. It now reads only as far as it has to and keeps only the
  rows the card draws. Where a notch lands, and where the card stops at the top,
  are unchanged.

- **On a Mac, Folio can be quit with no window open.** With the last window
  closed — where Folio stays in the Dock — `Quit Folio` in the menu bar was
  greyed out and `Cmd+Q` did nothing, so the only way out was the Dock icon's
  own menu. Quit now answers from an empty desk, and it is the same quit as
  always: what you were working on is written down before Folio goes.

- **On a Mac, opening a shortcut from the files column opens what it points at.**
  The files column does not run programs, and a shortcut whose name gave nothing
  away — a link called `notes` pointing at an application — used to get past that
  rule and start the application. The rule is now asked about the file the link
  leads to, which is the file that would have been opened, so a shortcut to a
  program is refused for what it is and a shortcut to a document still opens.

- **On a Mac, a previewed page is only reported as guarded when it really is.**
  When a preview was built twice in quick succession — a slow start and the
  retry behind it — the rules that keep a local page from reaching the network
  could land on the page that had just been replaced, while Folio went on saying
  the new page was covered by them. A page now only counts as guarded when its
  own rules are on it, and closing a preview while its rules were still being
  prepared no longer leaves that preview unable to prepare them again.

- **On a Mac, Folio carries its licences with it.** The application now holds
  the MIT and Apache-2.0 licence texts, the notices for every library it is
  built from, and the trademark notice, inside `Folio.app` — so they travel with
  the copy you keep rather than with a disk image you throw away. The Windows
  download has carried the same four files since the first release; the macOS
  one, until now, carried none of them.

## 0.4.0-preview — 2026-09-14

### Added

- **Folio runs on macOS.** It is the same program, built for Apple silicon and
  asking for macOS 14 or newer. A pane runs a native shell, and the files
  column, the Git page and the preview pane — a Markdown document you can edit
  where it is shown, pictures, video, typeset formulas — are the ones that were
  already there; several windows come back where they were left, and a
  background agent still says when it has finished. Where the two systems
  differ, this one follows the system it is on: the chords are Command chords
  and the Shortcuts page lists them that way, the window wears the three buttons
  macOS draws instead of its own, and the menu bar is a real one. A settings
  file written on either machine is read by both.

- **On a Mac, a key summons the terminal from anywhere.** Press `Ctrl` and the
  backtick key — the one to the left of `1` — and the quick terminal comes down
  over whatever you were doing, from any application; press it again and it
  goes away and the keyboard goes back where it came from. It is an ordinary
  row on the Shortcuts page: record a different key and it takes effect at once,
  and `Restore all defaults` brings this one back. Folio asks macOS for no
  permission to do it. Windows keeps `Win` and the backtick, unchanged.

- **On a Mac, Folio's Dock icon offers a new window and a new tab.** Press and
  hold the icon — or right-click it — and `New window` and `New tab` stand above
  the rows macOS puts there for every app. They work from another app and from
  an empty desk: with every window closed, either one opens a window.

- **A focus card can be asked to record what it does.** Set `BT_CARD_TRACE` to a
  file name and Folio appends one line per decision behind the miniature in the
  sidebar — where it clamped itself and which row that leaves on screen, what a
  wheel notch did to it, every new size the pane behind it was given, and what a
  change of display did to its height. It is off unless you set it, changes
  nothing about how the card behaves, and shares its clock with `BT_MOUSE_TRACE`
  so the two files read together. `docs/BT-ENVIRONMENT.md` says what a trace
  file can contain.

### Changed

- **Moving the caret and typing in a very large Markdown document no longer
  waits on the whole document.** Each keystroke used to copy the text, rescan
  every line for the widest one and rebuild the caret's map of lines from
  scratch; on a three-megabyte document that was a visible pause on every key.
  The document is now shared rather than copied, undo is derived from the edit
  itself, and the line index and widths are kept up to date incrementally. On
  that same document a caret move inside a paragraph went from a few
  milliseconds to nothing measurable; opening it is still slow, and that is the
  next change.

- **A typeset formula in a terminal pane now looks like the rest of the
  window.** Resting on one lays down the same rounded panel a fenced code block
  stands on, instead of the flat dark rectangle it used to get. The two buttons
  beside it have become ordinary Folio icons: nothing at rest, fading in as your
  pointer reaches the formula, lit in a soft pill under the pointer and a darker
  one while you hold the button down. The first one now shows where it takes you
  — angle brackets on a typeset formula, an eye on one showing its source — and
  the second turns into a tick for a moment once the LaTeX is on your clipboard.
  Both are a little larger than before, and right-clicking a formula still
  offers `Copy LaTeX`.

- **Opening a very large Markdown document is immediate.** The preview used to
  lay out every block of a document before it could show the first one; on a
  three-megabyte file that was a three-second freeze, and a resize or a scale
  change paid it again. It now measures only the blocks near the viewport and
  estimates the rest from their line counts, correcting each estimate as it
  scrolls into view; an anchor keeps the text under your eye where it is while
  the heights above it settle, so the page does not jump. On that same file
  the open went from about 3.4 seconds to a tenth of one, and a keystroke
  from 143 to 66 milliseconds.

- **A Markdown file opens complete, and is editable at once.** The preview
  used to read the first 64 KB of a file, show that much under a
  `Read-only · 64 KB` badge, and fetch the rest only when you entered edit,
  which made an editable file look read-only. It now reads the whole file on
  the first open, up to the 8 MB editing ceiling: the document scrolls to its
  end and the caret can go in immediately. A file over the ceiling keeps a head
  on screen and the badge says its real size. Text, CSV and diffs keep their
  bounded first read.

- **Badges in a Markdown preview now stand in a row instead of one under
  another.** Folio does not fetch pictures from the web, and it used to say so
  in a full-width card three lines tall for every one of them — so the four
  badges at the top of a README became four cards and pushed the document itself
  off the screen. A web picture written in a line with anything else on it is
  now a small rounded chip on that line, carrying its alt text (or the last part
  of its address where there is no alt), wrapping like a word among the words.
  Resting on one says why there is no picture and shows the address; pressing it
  opens the address, as before. A picture written alone in its own paragraph
  still gets the card, and pictures on your disk are unchanged.
- **On a Mac, the Appearance page no longer offers Acrylic.** Folio does not
  blur what sits behind a window on macOS, and the row said so on a line of its
  own while its picker stood greyed at `Off` — a row about something there is
  nothing to decide. It is gone instead, and the rows under it close up. Nothing
  changes on Windows, where the row still stands and still reports when a
  version of Windows has no blur to offer; and your settings file keeps the
  value either way, so a Windows machine sharing that file reads it as before.
- **A changed file in the Git page says what happened to it in words.** Resting
  on a row used to give you its path and the name of the group it stands in,
  leaving git's two letters to be read off the badges: `UU` on a row meant
  nothing unless you already knew it meant a merge conflict where both sides
  changed the file. Every status git can report now has a phrase — `Modified`,
  `Added, staged`, `Modified, staged — modified since`,
  `Conflict (both modified)` — and git's own two letters stand beside it, so a
  row and a `git status` in the pane next to it still read the same. The files
  under an expanded commit say theirs too.

- **The card that appears when you rest on a file now fades in.** It used to
  arrive solid in a single frame; it now takes the same ninety milliseconds the
  small labels elsewhere in the window take, and arrives without moving or
  growing. The wait before it appears is unchanged, it still leaves the instant
  you move away, and if you have asked your system for reduced motion it appears
  and leaves instantly as before.
- **The top bar takes the hand anywhere it is not a button.** Dragging the window
  by its top bar used to work only in the stretch between the last tab and the
  buttons in the corner; the space between two tabs, the strip above them and the
  gaps around the settings button did nothing at all. Every part of that bar that
  is not one of this window's own buttons now picks the window up, and
  double-clicking it still does what it did.
- **A quit keeps every tab a window was holding.** Quitting with a page still
  closing down could write the session out again on the way out, with the tabs
  that had already gone missing from it; the document a quit writes is the one
  the next launch reads, so it is no longer written over by the teardown.
- **The preview's bottom line appears only when it has something to say.** Every
  preview — a document, a Markdown page, a picture, a PDF, a recording, in a pane
  or in a window you have torn off — used to keep a strip along its bottom edge
  whether or not there was anything in it, and most of the time there was not.
  The page now runs all the way to the bottom of what is showing it. When there
  is news — `Saved`, `Revealed`, or a file that changed on disk under your edits
  — it floats over the bottom of the page for as long as it has something to say,
  and moves nothing while it comes and goes; `Changed on disk` still waits there
  with `Reload` and `Keep my edits` until you answer it. A file you cannot edit
  shows a small padlock at the end of the path row instead, which says why when
  you point at it — and says it out loud, for two seconds, the moment you click
  into the page or type at it, with `Open in default app` beside it. What a
  picture is — `PNG · 670 KB`, `6000 × 4000 · shown at 41%` — has moved up to
  that same row, and the video controls sit on the bottom edge of the picture
  with the recording's format and size at their right end.
- **A file the preview cannot show offers to open it in the default app, like an
  executable does.** A picture Folio declines — one with too many pixels, a file
  too large to read, a picture that would not load — used to say so in the middle
  of an empty pane and leave you there. It now wears the card an unknown file
  type has always worn: the same sentence, and under it the same
  `Open in default app` button, which hands the file to whatever the system has
  registered for it. The same goes for a picture Folio could not draw, a pane too
  small to draw one in, and a recording in a format this machine cannot play. It
  is the same card in a torn-off window as in a pane. A file the disk itself
  refused to read still says only what happened, because another program would
  be refused in the same way.

### Fixed

- **The two marks beside a typeset formula behave like the rest of the window's
  buttons.** Pointing at `‹›` or `⧉` now lights that mark the way a pane head's
  buttons light, so you can see which one a click would reach. Turning a block
  into its source makes it taller — the marks move with it straight away,
  instead of staying beside the shape the block used to have until you took the
  pointer off the formula and brought it back; the same is true when a window
  resize re-wraps the block or the display scale changes. And they arrive, move
  and leave gently rather than blinking in and out. If you have asked your
  system for less motion, they simply appear and disappear where they belong.

- **A focus card's head now rests the way a tab does.** The pane-count badge on
  a card in the sidebar sat where it belongs only while the pointer is on the
  card, one slot in from the end of the head, with an empty gap beside it where
  the pin would appear. At rest the badge now stands at the end of the head,
  against the close button's own place; bring the pointer onto the card and it
  slides aside to let the pin and the `×` in, and slides back when the pointer
  leaves — the same movement, over the same time, that a tab has always used.
  A pinned card keeps its pin on show at rest, as it did. Reduced motion settles
  it in one frame, as before.

- **Hovering a typeset formula puts that formula's two buttons beside it.** The
  `<>` and copy buttons had stopped arriving at all, and where a second formula
  had been hovered a moment earlier they stood beside *that* one — a block above
  the one the pointer was on, which was the block wearing the lit background. The
  background is painted into the terminal's own picture and the buttons are drawn
  over it, and the buttons were being placed from the picture the pane had shown
  *before* the pointer moved, with nothing coming back to look again once the new
  one had been drawn. The buttons now belong to the formula the pointer named, so
  they and the background can never be on two different formulas, and the moment
  the picture that lights a formula reaches the screen its buttons are drawn on
  it and fade in over the same ninety milliseconds as everything else this window
  raises under the hand.

- **A terminal showing formulas no longer stops when the window leaves full screen or
  changes display.** A formula that a narrower window folded onto the next row was
  placed on that row but still counted against the row its line began on, and the
  frame's own check refused it; Folio then ended without a word. The placement and
  the check now read the same row, and if a frame is ever refused again the cause is
  written to the panic log and shown before Folio stops.

- **On a Mac, the key that summons the terminal works.** Pressing `Ctrl` and the
  backtick key did nothing at all: no window came down, and nothing was written
  anywhere that said why. Folio had claimed the chord from the system correctly
  — which is why no other application saw it either — but the handler that
  answers the press asked macOS for the wrong name for the one piece of
  information that says *which* key was pressed, got nothing back, and threw the
  press away. It now reads the right one, and the key does what the Shortcuts
  page says it does. Windows was never affected.
- **On a Mac, the candidate list follows the caret onto a second display.**
  Typing Chinese in a terminal pane on a display other than the main one left
  the list of candidates floating in the middle of the window instead of
  standing under the line you were typing into; on the main display it was
  correct. macOS remembers where a window's caret is in screen coordinates and
  only asks again when it is told the answer is stale, and moving a window
  between displays never told it. Folio now says it again on every move, so the
  list stands under the caret on any display, and dragging a window costs no
  more than typing in it.
- **On a Mac, the sentence under `Option key sends Alt` is shown whole.** The
  row's description is the one deliberately longer than the rest, and on the
  General page — whose pickers take their half of the row — it ran past the
  three lines a row would draw and lost its ending to an ellipsis: the fourth
  line in Chinese, the fourth through sixth in English. A settings row now grows
  to hold every line its sentence needs, and the row, the page's scrolling and
  where you can click all follow the taller row. Every other description is
  unchanged, and none of them got longer.
- **A formula no longer loses a symbol without saying so.** A sign that the
  fonts on your computer cannot draw used to vanish from a typeset formula
  silently — not as a box or a blank, but gone, with the symbols either side of
  it closed up as though the author had never written it. Folio now asks your
  font list for every character a formula needs, not only for Chinese, Japanese
  and Korean ones, and names every installed family that can draw one the maths
  font cannot; a character nothing on the machine can draw stops the formula and
  leaves the source on the page, which is the answer that is at least true. (On
  a Mac, this is being read against a report that the minus sign in front of a
  fraction was not drawn where Windows drew it.)
  The picture of the formula was also being laid on the screen half a pixel off
  and smeared across two rows at half strength; a picture shown at its own size
  is now laid on whole pixels and copied untouched.

- **A table on a focus card lines up again, and a symbol on one is drawn whole.** A card showing a box-drawing table whose cells hold Chinese text drew its borders in a different place on every row, while the same table in the pane beside it was square. A card's rows are now laid out column by column, as the pane's own grid is, so a wide character takes exactly two columns and a border stands in the same place on every row. Laying them out that way then cut a symbol off at its column's edge — a shell printing `○` showed a clean circle in the pane and a large arc on the card — so a card now draws a symbol from the same font the pane draws it from, and sets a character that is still wider than the columns it stands in a little smaller until it fits them, instead of cutting it.
- **A formula you have selected now looks selected.** Dragging across a typeset
  formula in a terminal pane copied it correctly — the formula's own source,
  right where the picture stands — but nothing on screen said so: the selection
  coloured the text on either side and stopped at the picture. It now washes the
  picture too, in the same colour, for a formula set in a line and for one
  standing in a block of its own, on the live screen and back through the
  scrollback. What it washes is what it copies: cross part of a formula and only
  that part is washed.
- Keep rendering later formulas when an incomplete macro definition fails during conversion.
- Refuse recursive macros and excessive macro expansion before they can stall formula rendering.
- Preserve prose and later headings after display formulas, empty delimiters, and unfinished math blocks.
- Inline integrals and sums now match the terminal font size and fit within their line on shorter line spacing.
- **Two formulas on one line no longer take each other's place away when the
  window is narrow.** A line carrying `$…$` twice was typeset whole at a wide
  window and printed as source at a narrow one: the two formulas are worked out
  together, as one picture, and a picture cannot straddle the place where the
  line folds — so as soon as the fold fell between them, neither was drawn.
  Each formula now stands on the row its own `$` stands on, and how wide the
  window is decides nothing about whether either of them is set.
- **A one-column matrix keeps its rows.** `\begin{pmatrix} x \\ y \end{pmatrix}`
  came out as the single row `(x y)` beside a 2×2 on the line above that came
  out right. Both had had their row separators shortened to one backslash before
  Folio ever saw them, and Folio's repair for that read the row from the `&`
  between its cells — which a one-column row has not got. It now reads a
  one-column row too, and still leaves `\,`, `\;`, `\:`, `\!` and real commands
  such as `\frac` alone.
- **A table on a focus card lines up again.** A card showing a box-drawing table whose cells hold Chinese text drew its borders in a different place on every row, while the same table in the pane beside it was square. A card's rows are now laid out column by column, as the pane's own grid is, so a wide character takes exactly two columns and a border stands in the same place on every row.
- **On a Mac, `Edit ▸ Copy` and `Edit ▸ Paste` now act on the pane you are
  looking at.** Over a terminal they did nothing at all — the selection never
  reached the clipboard and the menu's Paste typed nothing — because macOS had
  nothing to hand those rows to. They now copy the terminal's selection, or the
  text you have selected in a file you are editing in a preview, and paste into
  whichever of the two has the keyboard. A page in a web pane and a text field
  in a dialog keep answering for themselves as before, and `⌘C` and `⌘V` are
  unchanged.

- **`REMOTES` on the Git page no longer sits under a highlight nobody put
  there.** Opening the sub-group left a filled block behind the word that stayed
  after the pointer had gone — it was the keyboard's own highlight, which a
  header should never have worn, and the pointer's could land on the wrong row
  besides, because the list is rebuilt as the repository changes while your hand
  holds still. At rest `REMOTES` is now exactly one of the section headers —
  the same size, weight and ink as `BRANCHES` and `COMMITS` above and below it —
  and under the pointer the word and its triangle brighten to the colour a row
  of the files column takes under your hand, with no block at any time. The
  whole row is still what you press — and it now brightens every time your
  pointer comes back to it. Opening or closing the sub-group used to leave the
  keyboard standing on the header, which lights it in the same way a hover does,
  so from your first press on it the word stayed bright and moving the pointer
  on and off it changed nothing. A press with the pointer now leaves the
  keyboard where it already was; the arrow keys still reach the header, and
  Enter on it still opens and closes the group.
- **A focus card shows what it showed across a resize or a display move
  again.** A resting card keeps following the newest output. Alt+wheel moves
  by whole lines and stops at the top without debt: the first downward notch
  moves immediately, even after a taller card reduces how far back it can go.
  And carrying the window to a display of another scale no longer loses the
  card's place through the size the window wears on the way: while the pane is
  briefly too small to hold what the card was showing, the card shows as much of
  it as fits and goes back to the rows you left it on.
- **On a Mac, tabs now take the whole width of the title bar.** The tab strip was setting aside room for four window buttons on a window that carries one — macOS draws minimise, zoom and close at the other end of the bar — so the tabs were squeezed to their profile marks, their names hidden, with a wide empty band before the settings gear. Seven tabs in a 934-point window now stand 91 points wide with their names showing instead of 72 without.
- **Every picker in Settings that offers profiles now shows their marks.** The
  summoned terminal's `Profile for new tabs` listed its profiles as bare words,
  where the same profiles carry their marks on the tab strip, on the pane head
  and in the new-tab `⌄` menu; and no picker showed a mark once it was closed.
  Both now do, in the marks and at the size that menu draws. `Default profile`,
  which is a deferral rather than a profile, keeps its word and borrows nobody's
  mark.

- Reuse unchanged Markdown prose measurements across caret moves and edits, and reset block scroll offsets after reparsing.

- **While you type pinyin, the caret stands at the end of what you have typed.**
  Composing over the terminal, the upright caret sometimes stood one character
  short of the end — `hai'you` drew it between `o` and `u`, `bin` between `i`
  and `n` — although the underline covered the whole composition. It happened
  where the composition was typed over a Chinese character already on screen:
  half of that character stayed behind, and the caret read it as a wide
  character it was standing in the middle of. A composition now takes the whole
  character it covers half of with it, and a caret trusts such a half only when
  the character it belongs to is still there.
- **On a Mac, a pane started from the Dock or Finder can read what you type in
  your own language.** A shell started that way is handed no language setting at
  all by macOS, and one without it treats every byte as a character: `天下为公`
  typed at the prompt came back as `天` followed by highlighted `<008b>`, and a
  filename outside ASCII listed as question marks. Folio already passed on your
  own regional setting when this machine has a matching locale installed; when it
  has none — a Chinese interface in the United States is an ordinary example — it
  now says what it does know, that this window reads UTF-8, in the same two
  variables Terminal.app uses for it. It still never picks a country for you, and
  a setting you already have — inherited, or written into a profile — is left
  alone.
- **A menu closes when you press the button that opened it.** With the `Open ⌄`
  menu up at the end of a preview's path row, pressing the pill again opened it
  afresh instead of putting it away, and so did the `…` that stands in for the
  folders a narrow row has no width to show. Every menu in this window that hangs
  from a button now closes on a press on that button and does nothing else with
  that press — including the commit graph's branch list inside a torn-off window,
  which had the same fault and was not in the report.
- **A formula that took a moment to typeset now appears when it is ready.** A
  page holding `$$\int_0^1 x\,dx$$` shows the formula as you wrote it until the
  picture is set, which is right — but if the picture arrived after the page had
  settled, nothing put it on the page, and the page went on showing the text you
  wrote until you scrolled it, resized the pane or opened something else. The
  first formula of a session is the slow one, so this was most of the time it
  could happen.
- **A letter your keyboard layout makes reaches the shell.** On a German layout
  `ü`, `ä`, `ö` and `ß` produced nothing at all — the key was pressed, and not a
  byte left this window — and the same was true of every other letter a layout
  composes outside ASCII. They are sent now, as the bytes they are. A character
  an input method is still composing is unaffected: it arrives once, when the
  method commits it, exactly as before.
- **The command marks along a pane's right edge keep up with the shell.** A tick
  that appeared, or turned red when a command failed, was drawn as soon as it
  landed only while the command was visibly still running; once the pane went
  quiet the rail waited for the next thing you did — a keystroke, a pointer
  moved — before it caught up, and it could sit a whole minute behind if you sat
  still. It is drawn on the turn the shell reports it now.
- **A chord held with the Windows key no longer types its letter into a box.**
  With the caret in the command palette, the search box, a name being edited, the
  branch prompt, the commit graph's search or a document being edited, `Win+C`
  typed a `c`. A chord is not text, and none of these take one now.

## 0.3.0-preview — 2026-09-12

### Added

- **Right-clicking the empty space in a files column opens the folder the column
  is standing in — including when that folder is empty.** The menu offers
  `New terminal here`, `New file…` and `New folder…`, then `Copy path`,
  `Insert path into terminal` and `Reveal in Explorer` — the same verbs a folder
  row offers, about the folder at the top of the column. A column standing in a
  folder with nothing in it has no rows at all, and the whole of its body is that
  folder's, so that is where the first file in it gets made. It cannot be renamed
  or deleted from there, because that folder is the column itself rather than a
  row in it.
- **A Markdown file can be edited where it is shown.** Click into the text and
  the block under the caret shows its own Markdown — a paragraph, heading, list
  or quote in the reading typeface, a code block, table or formula in the
  monospace source view — while everything else on the page stays as it reads; type, and it is
  back to its rendered form as soon as you leave it. The caret moves between
  blocks the way it moves between lines, so there is nothing to enter and
  nothing to leave — arrows, Home and End, Enter and Backspace all do what they
  do anywhere else. Escape leaves the page, and so does clicking the empty
  ground beside the text or clicking away from the pane altogether: the page
  goes back to reading as a page, and the caret stays where you left it. Ctrl+S
  saves, Ctrl+Z undoes. What you select is what you copy, and copying out of a
  document you are editing brings the marks with it, so what you paste back is
  what was there. A file
  that cannot be edited — one Folio could not fully read, one past the size
  limit, a table or a patch — still opens, reads and copies exactly as before,
  and the foot of the pane says why it is read-only.
- **The files column's menu can create a file or a folder and send either to the
  Recycle Bin.** Right-clicking a folder row now offers `New file…` and
  `New folder…` above the line, and both file rows and folder rows offer
  `Delete`. The two New rows put a field in the tree where the new row will
  appear, so the name is typed where the name is going to be: Enter creates,
  Escape cancels, and a name the folder will not take — nothing at all, a path
  separator, a name something in that folder already has whether or not it is
  spelled in the same case, a Windows device name like `NUL` — turns red in the
  box rather than being explained somewhere else.
  A new file is created empty and selected; opening it is your next click.
  `Delete` asks nothing first, because what it does is reversible: the row goes
  to the Recycle Bin and never to a permanent delete, and a folder goes whole.
  The name editor behind all of this — the one a tab, a file's name, a
  breadcrumb and an address already use — has grown the things a text field
  should have: shift-selection, word jumps with Ctrl and the arrow keys,
  Ctrl+Backspace, copy, cut, paste, and an in-progress Chinese or Japanese
  composition drawn where it is being typed instead of appearing a syllable at a
  time.

- **Undo and redo while editing a file in a preview, on Ctrl+Z and Ctrl+Y.** The
  little editor a text or Markdown file opens in had no way back: a line deleted
  by accident was gone, and the only thing that could restore it was closing the
  file without saving and losing everything else with it. Ctrl+Z now takes back
  the last change and Ctrl+Y puts it again. A run of typing comes back in one
  press rather than one letter at a time — the run ends where you moved the
  caret, pressed Enter, changed from typing to deleting, or saved — and a paste
  comes back in one press however much it brought. Both keys work only while a
  preview holds the keyboard, so Ctrl+Z still suspends a job in every terminal.
  The history belongs to the file, so the same file open in two panes has one
  history and either pane can walk it.
- **The unsaved dot goes out when you undo back to your last save.** It used to
  stay lit until the file was written, because there was no history to compare
  against; now there is, so returning to the words the file was saved with is
  being saved again as far as the dot is concerned, and one more change lights
  it back up.

### Changed

- **A paragraph, heading, list or quote you click into stays in the reading
  typeface and shows its Markdown marks.** The `#` of a heading, the `**` around
  a bold phrase, the `- ` in front of a list item and the `> ` down the side of
  a quote come back where the file spells them, in the same face and at the same
  size the page was being read in — the block you are editing looks like the
  page it is part of, and the caret walks the file's own characters through the
  marks. Only code blocks, tables and formulas switch to the monospace source
  view, because for those the way the characters line up is part of what they
  say.

- **Folio is one program now: starting it again opens another window of the one
  that is running, instead of a second copy.** One Folio, one set of settings,
  one place your tabs are remembered — whether you start it from the taskbar,
  the Start menu, a shortcut or `folio.exe`. What you get is a new window, which
  is what starting a program again gets you everywhere else. If you would rather
  it opened a tab in the window you used last, **Settings > General > Opening
  Folio again** has both answers, and `folio.exe --new-window` and
  `folio.exe --tab` ask for one or the other whatever that row says.
- **Explorer's "Open in Folio" and `folio-here.cmd` open a tab in the window you
  used last, and bring that window forward.** Those two mean "give me a terminal
  in this folder" rather than "give me another Folio", so they answer the same
  way whichever way the row above is set. That is also what VS Code's external
  terminal runs, so a terminal opened from there arrives as a tab.
- A second copy of Folio starts only when there is no Folio running to answer.
  If the one that is running has stopped responding, is in the middle of
  quitting, or already has a queue of launches waiting, the one you just started
  opens a window of its own rather than leaving you with nothing — which
  includes the case you most want it to: starting Folio again while a window is
  frozen now gets you a window.
- **`folio .` and `folio --cwd ..\somewhere` open where you meant.** A folder
  named relative to wherever you typed the command used to work when no Folio
  was running and answer "There is no ." when one was.
- **A text or Markdown file larger than the preview's first look can be
  edited.** The pane reads the first 64 KB of a file to show it to you, which is
  what keeps opening a huge file as quick as opening a small one, and until now
  that was also as much of it as there was: anything longer stayed read-only.
  Turning a Markdown file to its source, or clicking into the text of a file
  that has a caret, now reads the rest of it, once, and the file becomes
  editable — up to 8 MB, past which it stays read-only and says so.
- **When the window stops answering, Folio's own log now names what it was
  doing.** The line it writes afterwards used to say only that the window had
  been woken, which was true of every pause it ever recorded and told nobody
  anything: a file arriving, a folder being listed, a formula being drawn and a
  repository being read all looked the same from outside. Each of those now has
  its own name in that line, so a pause you report carries the answer with it.
  The report Folio writes beside it, in `hang-reports`, can also be read back to
  the exact function that was running: the build that ships now carries the
  table that makes that possible, which it did not before.

- **The preview's `Open` menu opens when the pointer rests on it, as the other
  menus do.** Resting on the `Open` control at the right of a preview's
  breadcrumb row for a quarter of a second brings up the same menu a click
  brings up, and clicking still opens it at once. Moving onto the menu keeps it
  there; leaving both the control and the menu puts it away. This is the rule the
  `⌄` in a pane's head and the one beside the tab strip's `+` have always
  followed, and it applies to a preview in a pane and to one in a window of its
  own.

### Fixed

- **The tab cards look right, and Alt+wheel scrolls them, on a second display of
  a different scale.** A window carried from a 200% display to a 150% one took
  the card column's scroll position with it in the first display's pixels, which
  is a third of the way further down the list on the second: the card at the top
  lost its head off the edge of the column, the `New tab` row came away from the
  foot of the panel and left a blank strip under the last card, and Alt+wheel
  over that blank aimed at nothing. Where the column stands is now said again in
  the new display's pixels, along with everything else a display change
  re-measures — a list at its end is at its end on both, a list halfway down is
  halfway down on both, and carrying the window back and forth leaves it where
  it was.
- **Pictures up to 64 MB open in the preview, and one with more pixels than
  Folio keeps is shown reduced instead of refused.** A phone photograph or a 4K
  screenshot is five to fifteen megabytes and a 24 megapixel frame is ninety-six
  megabytes of pixels, and both came back as `Preview failed: inline image
  exceeds its decode limit` — from the files column, from a link, from a
  `.md` page and from the card that pops up over a file name. The limit was real
  and it belonged to something else: eight megabytes is the allowance for a
  picture a program pastes straight into a terminal, where it arrives unasked and
  a screenful of them can arrive at once. A picture file you opened is now read
  up to 64 MB, and one whose picture is larger than Folio will hold is resampled
  down to fit and shown, with its real size in the line under it —
  `6000 × 4000 · shown at 5016 × 3344 · PNG · 92.0 MB · Fit`. Past either line the
  pane says which one: the file is too large, or the picture has too many pixels.
  Nothing changed for a picture written into the terminal itself, which keeps the
  allowance it had.
- **Moving the pointer over a floating window no longer highlights, or pops the
  preview card of, the row hidden underneath it.** A preview window standing
  over a files column was solid to look at and see-through to the mouse: resting
  the pointer on the window's own text lit up whichever row of the column was
  behind it, and a moment later raised that row's preview card on top of the
  window. The window now takes the pointer over its whole face, exactly as it
  takes a click — nothing behind it lights up, nothing behind it opens a card,
  and the pane it is covering no longer shows the buttons a pane shows when the
  pointer is inside it. The window's own rows go on lighting up and go on
  showing their cards.
- **Typing with an input method into a Markdown page shows the letters being
  composed.** Typing Chinese into a `.md` file put the candidate list under the
  caret and drew nothing at all between them: the reading you were part-way
  through was invisible until the moment it committed. The letters now stand at
  the caret in the typeface of the paragraph, heading, list, quote, code block
  or table they are being typed into, with a line under them and the input
  method's own caret inside them, and the rest of the line moves along in front
  of them instead of being drawn over. The candidate list follows that caret
  rather than the one in front of the letters. Nothing is written into the file
  until it commits, so Escape still leaves the document exactly as it was.
- **A composition left over from the command palette or a name box no longer
  floats over the window.** Typing Chinese into the palette and then picking a
  row left the candidate list on screen, over whatever the row had opened, with
  nothing to receive what you typed next and no way to dismiss it. A composition
  now belongs to the box it was started in: when that box goes away the letters
  in progress are thrown away with it, and they are never delivered to whatever
  has the keyboard next.
- **An animated picture of any ordinary size plays.** A `.gif` over about 8 MB
  showed nothing at all — an empty pane saying the picture was too large and the
  preview had failed — which is the size an ordinary screen recording or a
  simulation reaches in a few seconds. Folio now reads an animation from its file
  as it plays it instead of holding the whole file in memory, so the length of
  the file is no longer a limit on it, and the foot of the pane says which of the
  two sizes it means on the rare file it still declines.
- **Switching between animated pictures shows the right one at once.** Opening a
  second `.gif` on a pane or a card that was already playing one could leave the
  first file's picture on the glass, under the second file's name, for as long as
  a quarter of an hour. Each picture that moves is now its own picture, so the
  new one's first frame is the one you see.
- **An animation starts from its beginning when you open it.** A `.gif` opened
  from the files column, or handed to a pane showing something else, begins at
  its first frame rather than wherever it had got to. A picture in a tab you are
  not looking at holds still instead of playing to itself, so coming back to the
  tab finds it where you left it and moving again straight away.
- **A picture pane, a formula and a hover card keep the picture they were
  given.** Opening several large pictures at once, or a page with more formulas
  than Folio keeps in memory, no longer sends the window into a loop of decoding
  and re-drawing that nobody asked for: what is already on the glass stays there.
  A picture that was fetched to sharpen now arrives by itself, and a card
  hovering a Markdown file shows its pictures instead of their placeholders.
- **The name box takes a long pasted line without freezing the window**, and a
  name the folder will not take now says so in the box even when the difference
  is only upper and lower case, instead of leaving Enter doing nothing. Clicking
  away from a half-typed new name lands on the row you clicked, not on the one
  that moved up into its place.
- **Saving a file you are editing no longer throws away what you can undo.**
  Folio now recognises its own write instead of reading it as somebody else's, so
  Ctrl+S leaves the history, the caret and the selection where they were — and a
  file that really did change under you still says so. A read that arrives while
  you are typing no longer replaces what you typed.
- **A menu opened over a floating window is about that window, not about what it
  is covering.** Right-clicking a float used to raise the menu of the row hidden
  underneath it — `Delete` included, with nothing on screen naming the file. A
  floating tree also no longer offers verbs it cannot carry out, and a column
  standing in an empty folder can finally open the menu that makes its first
  file.
- **The caret in an edited paragraph sits on the character it edits, on Chinese
  text too.** On a line of Chinese the bar stood to the right of the character it
  was in front of, further out with every character on the line, so typing landed
  somewhere other than where the bar was. A file's text is drawn in evenly spaced
  character cells, and Folio counts everything about editing it in those cells —
  where the caret is, where a click lands, where a line folds — but the Chinese
  characters themselves were being drawn a little narrower than the two cells
  they take up, so the words crept leftwards away from where the caret was put.
  Each character now fills the cells it takes up, and clicking a Chinese
  character puts the caret on that character rather than after it.
- **A new empty file can be typed into.** A file just made with `New file…`
  opened as a blank page, and clicking anywhere in it did nothing at all: there
  was no text on the page for the click to land on, so nothing took the caret and
  nothing took what was typed. A page with nothing on it now takes the caret from
  a click anywhere in the body, and the first thing typed becomes its first
  paragraph.
- **The caret at the end of a file that does not end in a blank line stands at
  the end of the text.** In a file whose last line has no line break after it,
  pressing End on that line — or typing at the end of the document — drew the
  caret at the left margin of a line below the text that is not there, and left
  the paragraph rendered rather than showing the source being typed into.
- **A Markdown page full of large screenshots no longer freezes the window.**
  Opening this project's own README on a large screen could pin a processor core
  and leave the window standing on whatever it had drawn last — still answering
  the mouse and the keyboard as far as Windows was concerned, but painting
  nothing, for as long as the page stayed open. The page was asking for its
  pictures over and over: Folio keeps a fixed amount of memory for the pictures
  it has read from disk, nine screenshots of that size do not all fit in it, and
  every one that arrived pushed out another that the page was still showing —
  which the page read as a picture it had never asked for, so it asked again.
  A page now keeps the answer it was given: it holds the picture it is drawing,
  it asks for each one once, and running out of room to remember them changes
  nothing about what it shows. Clicking into one of its paragraphs to edit it no
  longer freezes the window either: once a screenshot had been sharpened to the
  width it is drawn at, the page could no longer tell which file it had come
  from, so the first thing the reader did to the page sent every one of those
  reads out again. A picture the page is already showing is now never read from
  disk a second time, and a picture arriving for something already on the screen
  no longer re-lays the whole document out.

- **A long animated GIF now plays in the preview instead of showing its first
  frame.** Folio used to read every frame of an animation into memory before
  drawing any of it, and a file whose frames did not all fit was drawn as its
  first frame and left there, with nothing to say why — which for a screen
  recording is most of them: a few hundred frames at any useful size is more
  pixels than a preview of one file is worth holding. Frames are now read a
  second or so ahead of the one on the screen and let go of behind it, so the
  length of the file no longer decides whether it moves, and what it costs while
  it plays is the same whether it is eight frames long or four hundred. A file
  Folio still will not play — one whose single frames are larger than it will
  hold, or that will not read past the first — says so in the foot of the pane
  instead of just sitting still.

- **A large picture zoomed past the edge of its pane no longer disappears.**
  Enlarge a big photograph or screenshot far enough and the preview went blank
  where the picture had been, while the file's name above it and the line of
  facts below it stayed exactly where they were. The pixels were never lost:
  everything drawn at one instant shares a single store of graphics memory, and
  a picture large enough to fill most of that store could be pushed out of it
  after Folio had settled on drawing it and before it was drawn — which left
  nothing to draw from and nothing to say about it. Folio now holds on to a
  picture from the moment it settles on drawing it until it is drawn, so
  nothing prepared afterwards can take it away.
- **A zoomed picture can be dragged up and down as well as sideways.** Dragging
  one that stands taller than the pane moved it left and right and then stopped
  answering vertically. Letting go of the button while the pointer was outside
  the window was not heard at all, so the picture was still being carried when
  you thought you had put it down, and the next drag started from where the last
  one had left off. Because a preview pane fills the window's height, up and
  down is the direction that runs out of window almost at once, while sideways
  travels across the pane next door and never leaves — which is why one
  direction worked and the other did not. Letting go now ends the gesture
  wherever the pointer has reached, inside the window or out of it.
- **A file that says what it is keeps saying it after you save.** Some files
  begin with a few bytes that name their own encoding — the ones Windows
  PowerShell writes are the common case here — and Folio read those bytes,
  showed the file correctly, and then threw the answer away. Editing one line of
  such a file and pressing Ctrl+S wrote the whole of it back in a different
  encoding, without the opening bytes: every character outside the line you
  touched came out different, and nothing said so. The encoding now travels with
  the text from the moment it is read to the moment it is written, so a save
  changes the part you edited and leaves the rest of the file identical, down to
  the byte. Line endings, trailing spaces and a missing last line survived
  before and still do.
- **A file Folio cannot fully read is no longer offered for editing.** Where a
  few bytes will not read as text, they are drawn as the replacement character
  so the rest of the file can still be looked at — but saving would have put
  that stand-in character on the disk in place of whatever was really there.
  Such a file is now read-only, and the foot of the pane says why.

## 0.2.5-preview — 2026-09-09

### Fixed

- **A window with a full row of tabs can still be dragged by its title bar.**
  Folio draws its own title bar, and the only stretch of it a window may be
  moved by is whatever the row of tabs leaves over. With a dozen open the row
  reached all the way to the settings gear and left nothing: the top edge could
  not be dragged anywhere along its length, and double clicking it to maximise
  had no place to happen either. The row now stops 96 pixels short of the
  buttons in the corner whatever it is carrying, so there is always a band there
  to take hold of. The tabs pay for it the way they already pay for one more
  tab, by growing narrower first and scrolling only once they are as narrow as
  they go. A window with the tabs down its side is unaffected, and so is a
  window with room to spare in the bar.
- **The four split pictures at the top of a pane's menu can be seen.** The
  little pane and the four bars around it were drawn in the same hairline the
  menu's own edge is drawn in, and a hairline is meant to be found rather than
  read: on the white card of the light theme it came out a shade off white, so
  the picture the menu opens with was there and invisible, and on the dark card
  it was only just there. Both are now drawn in the ink the words on the rows
  under them are set in, which is a colour a reader can trace, and any theme
  whose own ink sits too close to its card has the picture lifted clear of it.
  The bar under the pointer still turns and fills with the accent colour, so
  pointing at one reads as clearly as it ever did.
- **A table whose rows the printing program wrapped is drawn whole.** An agent
  printing a wide table lays it out to the width of the pane and wraps a long
  row onto a second line, usually stopping a word or two short of the last
  column. Folio drew the heading and the first row and left every row after
  them as text, which is worse than drawing no table at all. A wrapped row is
  now put back together whenever the lines spell exactly the row the heading
  calls for, whether or not the program ran the first line right to the edge,
  and while the rest of a row is still on its way nothing is drawn from the part
  that has arrived. A row is read across as many lines as it takes rather than
  two, so a row a narrow pane broke into three or four comes back as one row,
  and a break that lands right beside one of the row's own bars is read as the
  break it is instead of ending the row there. A pipe anywhere in the same
  paragraph that the table cannot account for takes the whole table down, so a
  table can no longer end halfway through the block it was printed in; a pipe
  after a blank line, and a second table under a caption line, still leave it
  standing.
- **A pane restored behind another tab comes up at the width it is going to
  have.** A window that was closed maximized is put back at its own rectangle
  first and maximized a moment later, and until now the panes of every tab were
  measured against that first rectangle. A tab you were not looking at kept
  those measurements until you clicked it, so a tab holding three panes in a
  window too narrow for three could start a shell two columns wide: its first
  prompt came out two characters to a line, and widening the pane afterwards
  could not put back together what had already scrolled past. Every tab now
  follows the window, whether or not it is the one on screen, and a pane is
  never started at the width of the little bar the layout shows in place of a
  pane it has no room for. The little picture on a tab's card follows the pane
  the same way: where a line was broken across rows at a width the pane has since
  stopped having, the card puts it back together instead of drawing the old
  break.
- **Text follows the edge of the window again while you drag it, with several
  tabs open.** A pane re-wraps its lines as the window is made narrower, and
  since every tab started following the window's size that stayed true only for
  the tab you could see: each tab behind it laid its own pane out again on every
  step of the drag, ahead of the one in front of you. With six tabs open the
  picture arrived about a third less often, and with a dozen it arrived rarely
  enough that the text looked frozen at the old width until the drag stopped. A
  tab you are not looking at now takes the new size the way its shell already
  did — once, when the drag settles — and the pane in front of you re-wraps on
  every step, as it always has.

## 0.2.4-preview — 2026-09-08

### Added

- **A file inside the folder card previews on hover, like a file anywhere
  else.** Hovering a folder path printed in a pane opens the folder card and its
  tree; resting on a file row inside that tree showed nothing, while the same
  name in the file column, in a window you tore off, or printed in the output
  all answer a resting hand with a preview. It now opens that file's preview
  beside the folder card — on whichever side has more room — after the same
  350ms, at the same size, showing the same thing: a Markdown file rendered, an
  image drawn, a PDF as a column of pages you can scroll. Move off the row and
  it goes; rest on another file and the preview follows you to it. The folder
  card stays where it is the whole time, including while you are reading the
  card it opened. It stops at one: the preview never opens a card of its own,
  and a folder row inside the folder card still just expands.

### Changed

- **The repository tree is nine directories.** Fixtures moved under `tests/`
  (`tests/corpus/` for the recorded sessions, `tests/assets/` for the documents
  and videos the preview tests open), the two CI helpers under `scripts/ci/`,
  the design prototypes and the icon round under `docs/design/` with the shipped
  mark and its generators under `assets/app-icon/`, and the August handoff under
  `docs/handoff/`. The spike workspaces left the tree — they were research
  records in no build graph, `docs/spikes/README.md` says where to read them in
  history, and the two files the program actually needed from them are now
  `assets/mitex-specs/` and `tests/corpus/`. `docs/BUILDING.md` lists what each
  directory holds. Nothing about the program changed.
### Fixed

- **Resizing a window no longer types into a bash prompt.** A Git Bash or WSL
  pane running Folio's shell integration picked up `;8~` at its prompt every
  time the window changed size, and the next command answered `bash: syntax
  error near unexpected token ';'`. What arrived there is a key of PowerShell's:
  Folio presses it after a resize so PowerShell can put its prompt back in the
  right place, and bash, which has no such key, typed the part of it that it
  could read. It now goes only to the PowerShell panes it was written for.
  Resizing a bash, zsh or Command Prompt pane sends that pane nothing.

- **A printed table is drawn whole or not at all.** A table an agent prints
  arrives a row at a time, and a row can arrive damaged: a cell holding a bare
  `|` counts as extra columns, and a program that lays out its own output wraps
  a long row onto a second line. Either one used to stop the table where it
  stood, so the rows above were drawn as a table and everything after them
  stayed text, with no sign that a row was missing. Now a row the program itself
  wrapped is put back together and drawn as the one row it was printed as, using
  the width the terminal was when it was printed, so dragging the window does
  not split it again. And a line that starts with `|` and is not a row of the
  table takes the whole table down: every line goes back to text, including the
  rows that were already drawn. Output that merely starts with a pipe — a branch
  graph, a compiler's underline, the side of somebody else's box — no longer
  ends a table halfway and leaves half of one on the screen.

- **A saved tab whose shell is no longer on the machine opens as a tab.**
  Uninstalling Git with a Git Bash tab pinned stopped Folio before its first
  window, on every launch, until the saved session was edited by hand. Such a
  tab now opens in the folder it was standing in, running the shell the machine
  does have, with a first line naming the one it could not start. A machine with
  nothing at all to run gets a pane that says so.

- **A terminal font size Folio cannot draw no longer stops it starting.** A
  `terminal_font_size` of `0` in `settings.json`, from a hand edit or a
  half-written file, reached the text layer and ended the launch before any
  window opened. Any stored size is now brought into the range the Appearance
  page offers, and a size inside that range is used exactly as written.

- **A preferences or session file Folio cannot read is kept.** A file that would
  not parse, or that a newer Folio wrote, was replaced by defaults with one line
  on a console nobody was watching, and the first thing you did afterwards
  overwrote it. Folio now copies it beside itself as `<name>.rejected-` and the
  date and time before anything can replace it, and says on the window which
  file it was and where the copy is. The same is true of `keybindings.json`,
  `profiles.json` and `pins.json`.

- **A second Folio no longer erases the first one's preferences and tabs.** Two
  Folio windows started from two processes each held the whole of
  `settings.json` and `session.json` from the moment they opened and wrote all
  of it back, so whichever wrote last erased everything the other had done.
  Only one process now writes those two files; a second one keeps its window,
  keeps every gesture in it working, and says once that nothing in it is saved.

- **A saved session larger than Folio will open says so.** A file describing
  more windows, tabs and panes than Folio opens at once was expanded into that
  many shells before the first frame. Folio now stops at a ceiling, keeps the
  front of what you had arranged, and tells you the rest was left closed. Every
  file it reads also has a size limit, and one past it is moved aside rather
  than read whole.

- **A restored window always comes back with its title bar on a monitor.** A
  window whose recorded size still fitted its display kept its recorded corner
  whatever that corner was, so a stale or hand-edited position could bring the
  window back above the top of the desktop with nothing to take hold of. The
  corner now comes back onto the display far enough for the title bar to be
  caught, and a window parked half off the side is still left where you parked
  it.

- **A setting that could not be saved is saved when you choose it again.**
  Choosing a row wrote the file and remembered the new value whether or not the
  write worked, so choosing the same row a second time matched what was already
  remembered and tried nothing. Folio now knows a value has not reached the
  disk and writes it again at the next chance.

- **A file that keeps refusing to be written says so and stops trying.** A full
  disk or a folder gone read-only meant a save attempt every second and a half
  for as long as the window stayed open, each one leaving a half-written file
  behind, and nothing on screen about any of it. Folio now removes what it left,
  gives up after a few tries, says which file could not be saved, and starts
  again the next time you change something.

- **The marker Folio leaves while it runs no longer empties whatever stands at
  its name.** A link planted at `session.lock` was followed and emptied at every
  launch. Folio now looks at the name before opening it, leaves a link alone,
  and never truncates anything.

- **Your PowerShell profile is replaced in one step, and every write takes a
  copy.** Adding the integration line emptied the file and then wrote it, so a
  shell starting at that instant read a profile with nothing in it; and a second
  write on the same day took no copy at all, losing whatever you had typed into
  the file since the first. The file is now replaced whole, and every write
  keeps a copy of what was there.

- **A PowerShell integration file that was upgraded, deleted or truncated is
  written again.** Once the line was in your profile, the file it points at was
  never looked at again, so a Folio upgrade left your shells reading an older
  copy and a cleaner left them reading nothing, in both cases with the setting
  still saying it was installed. It is now compared against what ships and
  written again when it differs, the way the bash one already was.

- **Turning the Explorer entry off while it is being installed takes effect.**
  The switch compared your press against what the machine was before the install
  started, so an Off pressed while On was still running matched, started
  nothing, and the entry appeared anyway. A press made during that few seconds
  is now kept and acted on the moment the first job ends.

- **Folio's first-page Explorer entry reads as this copy's only when it would
  open this copy.** The entry names one fixed program inside a folder, and Folio
  compared only the folder, so an entry that would open a different Folio was
  read as belonging to this one. Both are now compared, and a launch that could
  not put itself behind the entry leaves it alone rather than re-registering it
  at every start.

- **Dismissing the update mark while a check is running is not undone by it.**
  The daily check wrote back the state it read before asking, so a mark you had
  just acknowledged came back lit and stayed that way until you acknowledged it
  after every check. The check now writes only what it learned.

- **A command line a program printed is never typed into a restored pane.** A
  program in a pane could print shell markers around any text it liked, and that
  text became the tab's last command and was put back on the prompt of the
  restored pane with the cursor after it. Only a line your own keyboard was
  present for is kept now, and only within a length anybody could have typed.
- **A local page previewed in a pane reads only the folder it was opened in.**
  A `.html` file opened from the file column could name a picture, a stylesheet,
  a script or a frame anywhere else on the disk, or on a network share, and the
  preview fetched it: only the address of the page itself was checked, and
  nothing a page loads is that address. A previewed local file now reads its own
  folder and the folders under it, and nothing else — not a folder beside it,
  not another drive, not a share, and nothing from the network. Pages opened
  from an address go on loading their own contents as before, and they now
  cannot read the disk at all.

- **A page cannot hold a preview pane shut with its own message boxes.** The
  engine's default was to open a modal window for every `alert`, `confirm` and
  `prompt` a page asked for, and a page that asked in a loop opened another the
  moment you dismissed one. The pane now answers those itself and says so for a
  moment on its bottom strip, so a page can ask as often as it likes and the
  pane stays yours.

- **Closing a preview pane lets go of everything opening it took.** Two
  subscriptions on the shared engine, the engine handle the pane cached, the
  slot a still-arriving page would have landed in, and the counter behind the
  search box were all left standing: a search in a page rebuilt after a crash or
  an engine update stopped showing how many matches it had found, and a pane
  that was torn out and closed could not be torn out again for the rest of the
  session.

- **A preview whose engine never answers offers a Retry that works.** When the
  engine was asked for and said nothing at all, the pane drew the card that says
  so and the button on it did nothing when pressed. It now asks for the engine
  again. A browser that exits under a page that is still open is no longer
  silently ignored either: the page is rebuilt rather than left as an empty
  rectangle.

- **A preview that fails to start leaves nothing running behind it.** Any step
  after the engine handed over a page kept that page and its browser alive on a
  pane that had just failed to set it up. The pane now closes what it made
  before it reports the failure, and each of its settings is applied through the
  oldest interface that carries it, so an engine that cannot take one of them no
  longer loses the other eight. An engine too old to be given the page rules at
  all will show a page from an address and refuses to open a file from your
  disk, saying which rule it could not be given.

- **The key that summons the quick terminal raises it when it is on screen and
  you are working somewhere else.** The chord read only whether the window was
  visible, so pressing it while the terminal stood behind your editor sent the
  terminal away and gave the keyboard to a third window. It now raises and
  focuses a terminal that is up but not yours, and hides one you are typing in.

- **The summon key needs Ctrl, Alt or Win.** Recording a bare letter, or a
  letter with only Shift, claimed that key from every program on the machine for
  as long as Folio ran, and brought the state back at the next launch because the
  row is saved. The recorder refuses such a chord and says why, a line in
  `keybindings.json` carrying one is refused with the same reason on its row, and
  the claim is never made.

- **A hung program in front does not stop Folio.** Summoning the terminal joins
  the input queue of whichever window has the keyboard, and joining an
  application that has stopped answering handed Folio that application's freeze.
  Folio now asks Windows whether that window is answering before joining it, and
  gives the whole handover a deadline.

- **The quick terminal answers its own key and nobody else's.** Another program
  running as you could post the same message Windows posts for the chord, and the
  terminal came down for it even when the shortcut was cleared or when Windows
  had refused Folio the key. A press is now acted on only while Folio's own claim
  on that key is live.

- **One pane's runaway hook no longer silences the others.** The endpoint an
  agent's hooks speak into counted every message against one allowance for the
  whole window, so a hook stuck in a loop in one pane spent it and the other
  panes' notifications were dropped. Each pane now has its own allowance, counted
  after the message says which pane it is for.

- **One toast per turn, whatever a program prints.** A program in a pane could
  raise a fresh Folio notification for every different sentence it wrote between
  one turn and the next. A turn ending now raises one notification, the way the
  attention dot always has, and the words in it can no longer carry the invisible
  characters that reorder or hide the rest of the line.

- **Folio's entry in the Explorer menu is repaired when it was left half
  written.** A registration interrupted part way through leaves a menu entry with
  nothing to run; Folio read that as no entry at all and left it alone at every
  later launch. It now recognises it and writes it again, and a registration that
  fails removes what it had written rather than leaving the half.

- **The Explorer menu switch says so when Windows will not answer.** A failed
  query to the Windows package database read as "nothing is registered", so
  turning the switch off reported success over an entry that was still there. The
  row now says the question could not be answered, and turning it off says so
  rather than claiming to have removed something.

- **Folio's menu entry registers correctly from a folder with `#`, `?` or `%` in
  its name.** The folder's path was handed to Windows without being encoded, so
  those three characters named a different folder and the entry pointed nowhere.

- **The watchdog reports a window that stops answering while it is idle.** A
  window parked with nothing to wait for was never asked whether it was alive, so
  a freeze that began the moment something woke it produced no report at all. It
  is now asked whenever the silence passes the threshold, whatever it was waiting
  for.

- Internal contracts at the Windows boundary: a cancelled read on the attention
  endpoint is waited for before its storage is reused or freed, two error paths
  there no longer leak a handle, and `folio attention` checks the endpoint name
  it was given, asks for the narrowest impersonation level, and writes under a
  deadline.
- **A pane starts in the environment this window is standing in.** Every pane
  rebuilt its environment from the machine's registry and wrote it over the one
  Folio itself was launched with, so the `PATH` your shell exported was thrown
  away: the program Folio found under a name and the program your pane found
  under the same name could be two different files. A pane now inherits this
  window's environment, with anything a profile row sets layered on top, and the
  registry only fills in names this window does not have.

- **Closing a pane closes what the pane started.** A build, a server or a watcher
  started inside a pane went on running after the pane was gone, with nothing
  left on screen to show it and no way to reach it but the task manager. What a
  pane starts now ends with the pane.

- **Closing a pane no longer waits on a program that will not stop.** The window
  waited without limit for a killed shell to answer. It waits a couple of seconds
  now, and what has not ended by then is ended with the pane.

- **A profile whose program is a batch file runs the file you picked.** A `.cmd`
  or `.bat` whose path holds an `&`, a `|`, a `<`, a `>` or a `^` was handed to
  the command interpreter as two commands rather than one, so the pane ran
  something else, or nothing. The whole line is now quoted the way the
  interpreter reads it.

- **A profile row that cannot name a variable changes nothing.** A row whose
  name held an equals sign used to set a different variable than the one it
  named, quietly overwriting it in every pane of that profile. Such a row, and
  one whose name holds a null character, is now left out of the pane's
  environment entirely, like the empty-name row beside it.

- **A window that could not come back after a graphics device was lost is not
  reported as recovered.** When a driver reset took the device away, Folio marked
  itself recovered before every window had a device again, so a window that could
  not be given one sat blank while everything else carried on. The recovery is
  now over when the last window has come back, and a window that could not is
  tried again.

- **A video thumbnail refuses a frame it cannot measure.** A file whose stream
  changed shape while it was being read could make the frame copy read past the
  end of the decoded frame. Both ways in now check the frame's own stride and
  length first and refuse it otherwise.

- **Closing Folio while a video is still being read waits for the reader.** The
  media platform was taken down as soon as the window loop ended, which could be
  while a slow file was still inside the decoder.

- **Five contracts with Windows that Folio was keeping only half of.** A registry
  string is given the terminator the system reads it to before it is expanded; a
  notification's connection to Windows is released before the apartment holding
  it is; the video engine's device protection is asked of the object documented
  to carry it and a machine that refuses is reported rather than run over; an
  engine that fails to open is taken off the ledger it was put on; and closing a
  video pane stops waiting for the engine's own thread after a couple of seconds.
  Nothing about any of them is visible while they work.

- **The last shell exiting closes its tab, and closing the last tab ends the
  program.** A tab holding one pane whose shell exited stayed open with a dead
  shell inside it, and a window whose only tab ended that way went on running
  with nothing left to show. Two sweeps ask each pane whether its shell has
  ended, and the first one was taking the answer away from the second; a pane now
  remembers that its shell ended and says so to everyone who asks.

- **A formula printed in the pane you are not typing in gets drawn.** A block
  between `$$` in a split pane that did not hold the keyboard stayed as its own
  source until you clicked into that pane. Every pane on screen now settles its
  rows and typesets what it printed, on the pass that was already drawing it.

- **A display, font, theme or language change reaches every pane.** All four hand
  every pane new measurements, but only the pane holding the keyboard was told
  that the pictures it had already drawn were built for the old ones, so a split
  pane kept formulas rastered for the previous cell size until something else
  happened to rebuild them.

- **A resize while a full-screen program is up leaves the command marks where
  their commands are.** Dragging the window edge while an editor or a coding
  agent is on screen re-wraps the screen behind it. The ticks on the command rail
  kept the rows they stood on before that re-wrap, so leaving the program put
  them in the middle of some other line. They now move with the lines they name.

- **Running the same command twice keeps a mark for each run.** Two prompt lines
  that read exactly alike were treated as one when the window was resized, so the
  older command's tick was moved onto the newer command's prompt.

- **A card in the focus column keeps up with a pane whose screen a timer
  released.** A program can ask for a screenful to be held back and then never
  say it is finished; Folio releases it on a timer. The cells moved with no
  output arriving, and the card went on showing the picture from before the
  release until the pane said something else.

- **A search hit on a line with wide characters is highlighted on the character
  it found.** A match on a line that has just left the screen was drawn one cell
  to the right for every CJK character in front of it, and pressing Enter put the
  view on the wrong character too.

- **A bash pane keeps the startup files, the hooks and the arguments it was
  supposed to have.** A pane whose profile asked for a plain interactive shell
  now reads `~/.bashrc`, which is where bash's own documentation puts your
  aliases and functions; only a profile that asks for a login shell reads
  `/etc/profile` and `~/.bash_profile`. Anything else you wrote in the profile's
  arguments, such as `--noediting` or `-O globstar`, reaches the shell instead of
  being dropped the moment that profile had shell integration. If your
  `PROMPT_COMMAND` is a list, which is what bash 5.1 and later allow, your hooks
  run once per prompt rather than twice, and the command mark belongs to the
  command you typed, so the output of every command is decorated again. A DEBUG
  trap you had already installed keeps running, and it no longer costs your shell
  its positional parameters.
- **zsh gets shell integration, and `sh` stops pretending to.** A zsh pane, on
  Windows or inside WSL, is served through `ZDOTDIR`, so it draws command marks,
  reports where it is standing and carries exit codes the way a bash pane does,
  and your own `.zshenv`, `.zprofile` and `.zshrc` still run. A `sh` or `dash`
  profile is told it has no integration rather than being handed bash's flag,
  which it accepted and ignored, so the profile page says what that pane can
  really do.
- **A Command Prompt in a folder with a `#` or a space in its name is not
  forgotten.** `cmd` can only spell a directory one way, and the terminal read
  that spelling as a URI, so `D:\Code\C# Projects` was recorded as `D:\Code\C`
  and a folder with a `%` in it was dropped. The directory a pane reports is now
  read as the path it is.
- **A WSL pane sitting at `/` still knows where it is.** The root was refused as
  a directory, so the pane lost it and new tabs opened from that pane started
  somewhere else.
- **A PowerShell prompt of your own is told the truth.** A prompt this terminal
  wraps, whether it is oh-my-posh, conda's or one you wrote, now sees whether
  your last command succeeded instead of always seeing success, and a prompt that
  changes directory is reported from where it left the shell rather than one
  prompt behind. The line written into your `$PROFILE` survives a script path
  holding a `$` or a backtick.
- **A colour set right after a command mark is a colour again.** An escape
  sequence that interrupted an unfinished `OSC 133` or `OSC 7` lost its first two
  bytes, so the rest of it printed as text in the middle of the output.
- **The cursor lands where a program put it inside a scrolling region.** With
  origin mode on, moving the cursor to a column or up and down a line counted
  from the top of the region twice, so full-screen programs drew rows further
  down the screen than they meant to.
- **A mouse encoding this terminal cannot write is refused rather than
  promised.** A program that asked for UTF-8 mouse reporting was told it had it
  and then sent coordinates in the ordinary encoding, which it could not frame
  past column 95.
- **A name ending in a dot or a space can no longer smuggle a program past the
  file column.** Double-clicking a row in the file column opens the file and
  refuses to run one, and the refusal read the name exactly as it was written.
  Windows does not: it drops trailing dots and spaces before it looks anything
  up, so a file called `invoice.exe.` was read as a document by Folio and
  started as a program by Windows. Folio now reads the name the way Windows
  will, and the check and the launch use that one name. Paths written in the
  form that asks Windows to skip its own reading are not opened at all.

- **Show in Explorer only hands over a file that is really there.** The path
  went onto Explorer's command line wrapped in quotes and nothing else was
  asked about it, so a path that no longer existed opened whatever folder
  Explorer falls back to — which looks like Folio having shown you the wrong
  thing — and a name carrying a quote character would have been split into two
  arguments. Folio now resolves the path against the disk first, hands over the
  answer the operating system gives, and shows nothing at all when there is
  nothing there.

- **The card that refuses to read a file on another machine no longer offers to
  open it.** Folio does not read a network share unless you ask, because a
  disconnected share can hold the window for as long as the network takes to
  give up. The card that says so carried the same *Open in default app* button
  as every other card, and one press handed the share straight to the shell —
  the wait that had just been refused. That button is now on the cards it is
  true of: the ones that cannot read *what is in* the file. A card refusing a
  share, or reporting that the disk said no, has no button.

- **A local page in the preview stays a local page.** A `.html` file opened in
  the preview could navigate itself anywhere: a link, a redirect, or the
  page's own script would take the preview onto the network, carrying whatever the
  local document had reached. The preview now goes to the file it was opened
  with and nowhere else, and says so when a page tries.

- **A page can no longer send an address to your browser on its own.** A page
  that starts a download has that download cancelled, since Folio's preview writes
  no files — and the address used to go straight to your real browser, at a
  moment the page chose. It now goes onto the card the cancelled download
  raises, and the browser opens when you press the button.

- **A link with a name in front of the host is refused before your browser
  opens.** `https://your-bank.example@somewhere-else/` shows one name and goes
  to another, and Folio's address bar has always refused it. Ctrl-clicking the
  same address printed in a pane handed it to your browser anyway. Both now
  read the one rule, and the hover line says the address is refused.

- **A title or a hover address cannot be written backwards.** A program can put
  the invisible characters that reverse text into the title it sets, so a tab
  could read `report.txt` over a pane running `report.exe`, and the address
  under the pointer — the one a Ctrl-click is about to open — could show a
  different host than it goes to. Folio now removes those characters from tab
  titles and pane heads and marks them in the hover address. Titles in Chinese,
  Arabic and Hebrew are unchanged.

- **A program Folio starts to ask a question is the one that is installed.**
  The agent version check, the PowerShell probes and the shell-integration
  probe named their programs without a path, and Windows looks in the folder
  the process is standing in before it looks anywhere else. So a `copilot.cmd`
  or a `powershell.exe` left in a folder you had opened would run — opening
  Settings ▸ Agents was enough. Folio now finds these programs itself, in the
  places programs are installed, and never in a working folder.

- **A directory a shell reports cannot turn into a network share.** A shell
  says where it is standing with a short message, and a percent-escaped
  backslash inside one was read back as a path separator, rebuilding a
  `\\server\share` address that the next new tab then asked the network
  about. Such a message now names nothing, and a shell's report is never read
  as a share.
- **A program can no longer decide how much a pane remembers.** A program can
  ask a terminal to hold its output back until the picture is complete, and
  Folio kept every byte of that request so a window resize could replay it. The
  parser underneath gives up on such a request once it has held two megabytes,
  and Folio did not hear it give up: from then on every byte the program printed
  was kept forever, and every drag of the window edge replayed all of them. A
  request carrying more numbers than the parser accepts started the same
  keeping, and nothing could end it. Folio now follows the parser it reads
  through, and stops keeping bytes at the same point the parser does.

- **A sequence that never ends no longer grows without a limit.** A program sets
  the window title, a link target or a clipboard payload with a sequence that
  runs until it says it is finished, and one that never says so was held whole,
  in three places at once, for as long as the pane lived. Folio now holds at most
  64 KB of a sequence it does not read itself and drops the rest of it, so a
  title nobody ended costs a pane the same as a title.

- **A row of links costs one link.** A program can put one address behind a
  whole line of text, and Folio copied that address once per cell, on every
  repaint. A 48 KB address across 200 columns cost nine megabytes a frame; it now
  costs the address once, shared by every cell that wears it.

- **A long session stops collecting the shells it has already forgotten.** Every
  prompt a shell drew left behind a record of where its command started and
  ended, and those records were never released, not even when the lines they
  stood on had scrolled out of the transcript and been thrown away. A shell that
  redraws its prompt on every window resize could leave thousands of them, and
  each was walked again on the next scroll. Records now leave with the lines they
  describe, and the search for the command that is running looks at the newest
  one instead of reading all of them.

- **A cell holds one character, however many marks are sent for it.** Accents and
  other marks attach to the character before them, and a program sending ten
  thousand of them for one cell made Folio re-measure and re-copy the whole
  thing on every one, on the thread that draws the window. Folio now stops at 32,
  which is past anything Unicode itself allows a real cluster to hold.

- **A clipboard request Folio does not honour costs nothing.** A program can ask
  a terminal to put text on the clipboard, and Folio does not do that. It was
  still decoding the whole request first and then throwing the result away, so a
  megabyte asked for a megabyte of work. It is now refused before it is read.

- **An SVG can no longer make Folio open a file it names.** An SVG document can
  point an `<image>` at a path, and Folio's renderer used to follow it: a file
  anywhere on the machine, or on a network share, was read while the picture was
  being drawn. A `.svg` file only has to be printed in a pane to get there,
  because a printed image path is drawn on sight, so a file someone sent you
  could read `C:\Users\you\.ssh\id_rsa` into the picture, or reach a share
  belonging to whoever wrote it and hand over your Windows sign-in along the
  way. Folio now draws only the images an SVG carries inside itself and follows
  no path out of one. Formulas and the author's own artwork are unchanged: they
  never pointed anywhere.

- **A repository Folio only reads no longer gets to run a program of its
  choosing.** A repository keeps its settings in a file that travels with the
  folder, and two of those settings name programs for git to run: one on every
  status check, one whenever a file is diffed. Folio ran git without turning
  them off, so opening the Git page on a folder somebody sent you ran whatever
  that folder asked for, and a click on a printed folder path is enough to open
  it. Every git command Folio runs now switches those off, along with the
  per-file diff and text-conversion programs a repository can name for its own
  paths.

- **Text a program prints can no longer send Folio to a file server, a named
  pipe, or a stopped WSL distribution.** A link a program printed, a path it
  printed, or a picture written into a Markdown file could name a place that is
  not on this machine, and resting the pointer on it was enough: Folio opened
  the card, went for the file, and Windows offered your account name and
  password to whatever answered. A picture on a share was fetched even while the
  card said it would not be shown; a video on one was opened by the media
  decoder; a link written `file://./pipe/name` reached a blocking read with no
  end, which stopped every later preview in that window; a folder shortcut
  pointing at a share was followed while merely listing the folder it sits in,
  and while painting a card. Folio now asks one question of every such path
  before it touches it, in every one of those places: it reads without being
  asked only a path on a drive of this machine, or the files of the WSL
  distribution the pane itself is standing in, and it reads what a shortcut
  points at before following it. A path that fails the question gets the card
  that says so, a picture that fails it draws the same placeholder a picture
  Folio cannot read draws, and a link that fails it is plain text. Opening a
  file you name yourself is unchanged, and so is everything about ordinary
  paths on this machine.

- **Starting Folio no longer takes the right-click menu's first page off
  another copy of Folio that is still installed.** On Windows 11 the entry on
  the first page of the menu belongs to whichever folder Folio was last
  registered from, and every launch used to claim it for the folder it was
  started from. So running a second copy once — a build you were trying out, a
  copy still sitting in `Downloads` — pointed that menu item at the second copy
  for good, and the install you actually use went on standing where you left
  it. A launch now looks at the folder the menu item names first: if `folio.exe`
  is gone from it, the item is repaired to point here, which is what happens
  when you move Folio and is the whole reason the repair exists; if the file
  there is this very one under another spelling, the item is rewritten for the
  same reason; and if another Folio is still standing there, nothing is touched
  and the Explorer row in Settings says the menu item belongs to a copy in
  another folder. Switching the row on by hand still names the Folio you
  switched it in, exactly as before. The classic entry under *Show more
  options* has behaved this way since the previous release; the two now decide
  it with one piece of code.
- **A card of a pane that repaints its screen in one piece is no longer a frame
  behind.** A full-screen program can ask the terminal to hold a whole frame
  back and put it up at once. Where the terminal was the one to put it up — the
  program's end-of-frame marker having come too late — the pane showed the new
  frame and that pane's card in focus mode kept the picture from before it,
  until the program printed something else. The card is keyed to a count of the
  moments the screen could have changed, and putting a held frame up was the one
  way to write the screen without moving that count. It moves now, the way a
  resize's reflow has always moved it, so the card shows the frame on the frame
  it lands. A held frame that turns out to carry nothing still costs nothing.
- **A path printed by Git Bash or by WSL is a link, in the spelling those
  shells print it in.** `D:\Demo\report.md` was recognised in every pane and
  `/d/Demo/report.md` was recognised in none — so in the two shells that spell
  a path their own way, the names on the screen were the ones you could not
  click, could not hover for a preview, and could not `Ctrl`-click into an
  editor. A pane now reads the spelling its own shell prints: `/d/Demo` and
  `/c/Users` in a Git Bash pane, `/mnt/d/Demo` in a WSL one, `~/notes/a.md` in
  Git Bash, and a relative name in a WSL pane measured from the folder that
  pane reported. The file still has to be on the disk before anything is drawn,
  exactly as before. Which spelling a pane reads comes from the profile it was
  started from and not from the text, so `/d/Demo` typed into a PowerShell or
  Command Prompt pane is still ordinary words.
- **A file inside a WSL distribution opens too**, which the entry above had left
  as the one thing a WSL pane still could not click. `/etc/hosts`,
  `/home/you/notes.md` and `~/notes.md` printed in a WSL pane are now links, to
  the same file Windows opens at `\\wsl.localhost\<distribution>\…` — a plain
  click puts it in the preview beside the pane, `Ctrl`-click hands it to the
  machine, and the folder it sits in points the files column at it. Which
  distribution is the one that pane's profile starts: its own `-d` argument, or
  the one `wsl.exe` starts by default. `~` is whatever the shell said its home
  was when it opened. This is one translation in one kind of pane and nothing
  wider: a share printed anywhere — `\\server\share\notes.md`, and a
  `\\wsl.localhost\…` written out as text in any pane — names nothing, exactly
  as before, and a network share still meets the card that says this window does
  not read one unasked.
- **A path right after a prompt's `user@host:` opens.** Ubuntu's own prompt
  writes the folder you are standing in behind that colon, and the colon was
  read as the kind that belongs to a scheme — so `alice@box:/mnt/d/Demo$` and
  `alice@box:~/notes` were words. A colon with a host name in front of it is a
  prompt's separator, and the path behind it is a path; the shape an `scp`
  address is written in is the same one. Nothing else moved: `http://…`,
  `scheme:/opaque` and the `:`-separated list a shell prints its `PATH` as are
  refused exactly as they were.
- **The tick on the prompt you are typing at no longer says a command is
  running.** Every prompt gets a tick the moment it is drawn, and hovering the
  newest one — the prompt with nothing typed into it yet — read `running ·
  command`. Nothing was running and nothing had been typed: the record had no
  ending because it had no beginning. It now says `at the prompt`. Reported in a
  Command Prompt pane, where the shell reports its prompts and nothing else, but
  the tick was the same in every shell. A line you started and abandoned with
  `Ctrl+C` still shows what you typed.

- **A tab is named after the folder its pane is standing in, whatever shell is
  in it.** A PowerShell tab used to be called `PowerShell 7` for the life of the
  pane — with the pane standing in `D:\Demo`, and its own pane head saying so —
  because the integration script ends every prompt by announcing the name the
  profile already goes by, and the tab believed it. A shell that merely repeats
  its launcher's name has announced nothing, so the folder names the tab. A
  shell that sets a title of its own is still shown saying it (Git Bash's
  `MINGW64:/d/Demo`, and the command a Command Prompt pane is running), and a
  tab you renamed still keeps your name.
- **A tab wears its folder from the moment it opens**, rather than the profile's
  name until its shell gets as far as its first prompt. The name now reads the
  whole ladder the rest of the window already reads — the shell's last report,
  else the folder the profile started it in — so a pane whose shell reports no
  directory at all is named after where it was put down.
- **A picture cannot ask Folio for more memory than it has, by saying it is
  bigger than it is.** Resting the pointer on an animated `.gif` read the whole
  file however large it was, and decoded its frames with no limit on the size
  the file declared itself to be. Nine bytes of picture behind a header claiming
  a 65535 by 65535 screen had Folio ask the machine for seventeen gigabytes
  before deciding not to keep the result. Folio now reads at most the eight
  megabytes it will read of any picture, and refuses a declared size larger than
  it could ever draw before a single frame is made. Site icons and page
  thumbnails are held to the same rule, so a very large picture served as a
  favicon is refused rather than decoded and thrown away.
- **Pictures Folio has decoded no longer pile up for as long as the window is
  open.** Three stores held decoded pixels and nothing ever took anything out of
  them: the pictures behind hover cards and previews, the pictures printed in a
  pane, and the frames of animated files. Every distinct file the pointer had
  rested on stayed in memory until the window closed, so a session spent
  browsing a folder of screenshots kept all of them. Each store now has a size
  it will not grow past and lets go of whatever has gone longest unlooked at.
- **A rendered Markdown page reads the pictures near what you are looking at.**
  Opening a page asked the disk for every image in the whole document at once,
  so a README with hundreds of screenshots in it read hundreds of files to show
  you the first screenful. It now reads the ones on screen and several either
  side, and reads further ones as you scroll toward them.
- **Hovering a large file named `.pdf` no longer holds up the previews behind
  it.** Counting a document's pages read the file to its end however long it
  was, on the one worker every preview waits for, so one hover over a three
  hundred megabyte file stalled every card behind it. Folio now reads at most
  the same amount it will parse, and states the file's size alone when it
  cannot count within that.
- **A folder with a hundred thousand names costs what it shows.** The file
  column shows at most two thousand entries, and it read and sorted every name
  in the folder before cutting the list down. It now keeps only the two thousand
  it will draw, as it reads, and the rows it shows are the same rows as before.

## 0.2.3-preview — 2026-09-07

Most of this release is about reading what a pane is showing, and about the
panes that were left out. Command Prompt carries command marks and its working
directory in its own prompt, and the first WSL pane of a run is integrated like
every one after it. A tab's card follows its pane whatever shell is in it, and
draws everything that pane is showing. A Markdown document is set in a column
wide enough to use a maximised window, a wide table in it scrolls sideways under
the tilt wheel most mice already have, and a link whose text carries code or
emphasis is drawn as a link. In the terminal, a pane wears a scroll bar only
when it has something to scroll to, its thumb rides the pane's own edge, and a
tick on the command strip still lands on that command's prompt after the pane
has been split or dragged. The two Explorer rows in Settings became one switch
that does whatever this Windows can do, and a change it makes is announced to a
File Explorer that is already running; the four picture-in-picture rows left the
Shortcuts page until the window they summon exists; and the interface reads
better in both languages after an audit of every string a reader can see.
Underneath, the core now compiles on macOS and a job on every push keeps it that
way — groundwork, not a port.

### Added

- **A Command Prompt pane has a command rail.** `cmd.exe` has no startup file
  to hand a script to, so until now its rail was empty however many commands had
  been run: nothing to click, and `Ctrl+Shift+↑`/`↓` with nowhere to go. Its one
  way in is the `PROMPT` variable, and what fits there is what describes the one
  moment `cmd` expands it at — just before it reads a line, which is the end of
  the last command and the start of this prompt at once. So a `cmd` pane now
  reports both, and every prompt gets a tick that lands on its own prompt row.
  Whatever `PROMPT` you had set is kept and reported in front of, never replaced,
  and a `cmd` started from a `cmd` does not report twice. Two things `cmd` cannot
  say, it does not: a tick carries no exit code, because `PROMPT` has no way to
  read one, and nothing marks where a typed line ends, so an inline `$…$` in a
  `cmd` pane is still read as text. Display formulas and image previews in its
  output are exactly where they were.

- **A wide table in a Markdown preview scrolls sideways, and a tilt wheel is
  enough to do it.** A table whose columns need more room than the page can give
  has always had a bar along its own foot that a hand could drag, and a
  `Shift`+wheel that moved it. What it did not have was the wheel most mice
  already carry: a tilt wheel, and a touchpad's second finger, were reported to
  the window all along and dropped before they reached the page. They are not
  dropped any more, they need no modifier, and the table under the pointer is
  the one that moves — a page with several wide tables has several scrolling
  regions, exactly as a browser does. `Shift`+wheel still does what it did,
  everywhere it did it.

### Changed

- **A Markdown document is set in a wider column.** The reading column was
  capped at 702 logical pixels, which is Typora's own 860-pixel page carried
  across to this window's smaller body type. On a maximised window that left a
  document reading down a strip in the middle of the pane. The cap is now about
  a thousand pixels. Everything else about the column is unchanged: it is still
  centred, a pane too narrow for it still gets the whole pane, and prose still
  stops there rather than running the width of the window. Tables and code
  blocks are set in the same column as the prose, exactly as before; one wider
  than the column scrolls inside itself.

- **The core builds on macOS, and CI keeps it that way.** Everything below the
  application layer — the terminal grid, the renderer, the transcript, the
  document model, the detectors, the layout, the maths — now compiles on a Mac,
  and a job on every push compiles it there so that it goes on doing so.
  Nothing about Folio on Windows changes: this is groundwork, not a port, and
  there is no Mac build to download. What it buys is that the next feature
  cannot quietly assume Windows without somebody being told the same day.

- **The welcome card draws no line between its rows.** The Settings page — whose
  row shape this card borrows, and where every one of its rows also lives —
  draws none either. The rows keep their 42-pixel rhythm and abut; what separates
  Folio's own rows from the agents found on this machine is 16 pixels of air. A
  row under the pointer is no longer filled: it still carries its tooltip and a
  press anywhere along it still flips that row's switch, which is what the
  Settings page does too. The ring on a switch waits for a key that moves
  something rather than for any key at all, and it is no longer clipped at its
  right-hand side when it comes.

- **A terminal pane's scroll mark rides the pane's own edge.** Every other bar
  in the window — the glance card's, an open picker's, a preview pane's — puts
  its thumb against the inner edge of the surface it belongs to, and this one
  stood two logical pixels off its own. The bar along the foot moves with it,
  because it is the same instrument turned. Nothing else about the edge changed:
  the reserved lane is the same eight pixels, the command marks beside it have
  not moved, and the thumb is grabbed and dragged exactly where it was.
- **The Shortcuts page no longer lists `Summon picture in picture`.** Those four
  rows offered a key for a window Folio cannot summon yet: a chord could be
  recorded into one, pressing it did nothing, and the only place that was said
  was a line under the row that appeared once the chord was already there. A
  shortcut you can set and cannot use is not a setting, so the four rows are off
  the page and out of `docs/shortcuts.md` until the window they summon exists.
  Nobody loses a chord they had already recorded: `keybindings.json` still names
  all four slots, a chord written into one stays in the file exactly as it was,
  and `Restore all defaults` still clears it. The rows come back, with their
  names and their Record buttons, the day the window does.

- **The two Explorer rows in Settings are one switch.** `Explorer context menu`
  and `First page of that menu` asked one question twice, and the second was
  meaningless without the first. There is now one row, and it is on or off like
  every other switch on the page. **On is everything this Windows can do**: on
  Windows 11 with `folio.msix` beside `folio.exe` it puts "Open Folio here"
  under `Show more options` and registers the package that puts "Open in Folio"
  on the page Windows 11 opens first; anywhere else it writes the menu entry
  alone. Off takes back whichever of the two is there. Because On means
  different amounts on different machines, the line under the row says what it
  does on yours — and on a Windows 10 that line names no page, because that
  Windows has one menu. The row is now on the General page of every Windows
  rather than the pair being a Windows 11 shape, the card that used to say
  `folio.msix is not beside folio.exe` after a press is gone, and nothing about
  where the answer is stored changed: it is still read off the registry and off
  the deployment database, so removing the package from `Settings > Apps >
  Installed apps` still moves the row. The welcome card's Explorer switch means
  the same thing it always did, and now says so by calling the same function.

- **The Chinese interface reads more naturally.** A native-writing review of
  every Chinese string a reader can see reworded 52 of them: settings
  sentences that had been carrying a reassurance nobody asked for, lines that
  explained an internal mechanism instead of what the switch does, and words
  left in English — `tab`, `profile` — where the rest of the Chinese says
  标签页 and 配置. No fact changed, no default moved, and the English is
  untouched.

- **The English interface reads the way an English writer would put it.** The
  83 strings an audit proposed are in, along with the passages it proposed in
  `README.md`, `docs/PRIVACY.md`, `SECURITY.md` and the 0.2.2 release page. No
  em-dash is left inside a UI string, a sentence whose only job was to say what
  Folio will not do is gone, and a mechanism the reader cannot act on gives way
  to the result they get. No fact changed, no default moved, and the Chinese is
  untouched. `docs/plans/copy/en-copy-audit-2026-09-07.md` has every proposal
  and the width each one was measured against.

### Fixed

- **A card keeps up with its pane whatever shell is running in it.** The cards
  in the tab column were refreshed by the same clock that breathes a tab's mark
  while a command runs, and that clock is started by a shell reporting its own
  prompt. So a PowerShell or Git Bash card followed every row, while a Command
  Prompt card caught up at the next prompt and a WSL pane that reports nothing
  at all caught up whenever something else happened to repaint the window — most
  visibly at the end of a burst, where the last rows a pane printed could sit
  unreproduced on its card until you moved the pointer over it. A card now
  refreshes because the pane it is a picture of changed, which is the same thing
  for every shell. It costs no more than it did: the refresh rides the frame the
  window was already drawing at, a card still redraws at most ten times a
  second, and a card you cannot see — column collapsed, tab scrolled out of the
  list, mode off — costs a comparison and no frame at all.
- **The first WSL tab of a Folio window is integrated like every other one.** A
  WSL pane gets its command marks, its working directory and its clickable
  paths from a small script handed to the shell the distribution logs you into
  — and which shell that is, is a question only the distribution can answer.
  Folio used to ask it by starting a second `wsl.exe` beside the pane and
  never waiting for the reply, so the *first* WSL pane of every run went out
  before the answer existed and was started without the script: no ticks on
  the rail, no folder in the tab or the files column, no `Ctrl+Shift+↑`/`↓`,
  and a card in `Cards` that never refreshed while a command ran. The second
  WSL tab you opened worked, and every one after it — which on a machine whose
  default profile is WSL is no consolation, because the first pane is the only
  one there is. The question now travels *in* the pane's own command line and
  the distribution answers it about itself, so there is nothing left to wait
  for and every WSL pane is composed the same way. A distribution that logs you
  into zsh or fish still keeps its shell, untouched, exactly as before.

- **Folio now tells Windows when it changes the folder right-click menu.** Every
  program that registers a menu entry has to announce it, and Folio never did.
  A running File Explorer reads the association and context-menu tables once and
  goes on drawing what it read, so an entry written into a live session — the
  classic "Open Folio here", and the packaged "Open in Folio" that Windows 11
  puts on the page it opens first — could be registered correctly, verifiably
  present on the machine, and still invisible until the next sign-in. Both
  directions of both registrations now end with the announcement, on a refusal
  as well as on a success, because a refused write can still have changed half
  of what it was writing.

  The first page is the one Windows does not promise to refresh on that
  announcement: its list of entries belongs to the packaging system rather than
  to the tables the announcement is about, and a File Explorer that has been
  running since before the registration is reported to show a new entry late or
  only after it restarts. So where Folio itself registered the package during
  this run, the Explorer row and the card that follows the registration both say
  so and give the one step that always works — sign out and back in. Folio does
  not restart anybody's File Explorer.

- **A tab's card draws everything its pane is showing, not only what is still on
  screen.** A card is a picture of the pane under it, and it was reading the
  terminal's live screen alone — so a pane that had scrolled and was then made
  taller, which leaves it showing lines from its own scrollback above the ones
  still on screen, was pictured by a card holding nine rows at the top with two
  thirds of itself empty while the pane showed twenty-four. It was reported
  against Git Bash sitting beside PowerShell 7, and nothing about it belonged to
  either shell: both are in the same position after the window is resized, and
  what separated them was only that one had gone on printing until its screen
  filled again. A card now reads the same three places its pane reads — the
  lines that have been kept, the ones on their way there, and the ones on
  screen — and stops when it is full or the pane has no more to give. Turning
  the wheel over a card can now lift its window into lines that have scrolled
  off, for the same reason. A full-screen program is the one exception: nothing
  is kept behind its screen, so the card stops exactly where the pane does.

- **A tab mark hook writes the file it says it writes.** The first-run card's
  three agent rows name the file each switch will copy and then write, and they
  spelled `~/.claude/settings.json`, `~/.codex/config.toml` and
  `~/.copilot/hooks/folio.json` whatever the machine was set to. Claude Code
  reads `CLAUDE_CONFIG_DIR`, codex reads `CODEX_HOME` and Copilot CLI reads
  `COPILOT_HOME` before any of them looks beside your profile, and so does
  Folio's installer — so on a machine that sets one of those, the consent
  disclosure named a file that was never touched. Each row now names the file
  its own machine will actually write. Nothing moved on a machine that sets
  none of the three: the spelling there is the one it always was.

- **An agent installer that refuses says why in one sentence.** "Copilot CLI's
  hooks were not changed: copilot 1.0.26 or newer is needed for this" — the
  reason the installer gave now follows a colon rather than a dash, and a reason
  long enough to need a second line gets one instead of being cut.

- **The README, the changelog and the design note no longer say the welcome card
  asks six questions.** It offers as few as two: an agent that is not on the
  machine is not listed at all. They also said every row on it writes outside
  `%APPDATA%\Folio`, which was never true of the update-check row — that one
  writes Folio's own `settings.json`, inside that folder.

- **A second copy of Folio no longer takes over your "Open Folio here" menu
  entry.** The launch has always rewritten a right-click entry that names a
  different folder than the one it is running from, so that moving `folio.exe`
  and its files to another folder keeps the entry working. But "names another
  folder" was also true of an entry belonging to a Folio still sitting there and
  answering it perfectly well — a second copy run once out of a downloads folder
  quietly became the one your menu ran, and if you then deleted that copy the
  entry pointed at nothing. Now a launch rewrites the entry only when nothing is
  at the path it names, or when that path is this very file. A copy started
  beside an installation that is still there leaves the menu alone. Moving
  `folio.exe` still works exactly as before, because after a move there is
  nothing at the old path; and if you do want the copy to take the entry,
  Settings > General > Explorer context menu writes it the moment you ask.

- **A link whose text is set in code, or carries emphasis, is drawn as a link.**
  In the Markdown preview, a line reading ``[`folio-0.2.2-windows-x64.zip`](https://…)``
  printed its own Markdown source, brackets and address and all, while the
  plain-text link beside it on the same line rendered. The reader of code spans
  and formulas ran first and handed on what it had not claimed, and the reader of
  links then looked for a pair inside each leftover: anything at all in a link's
  text — a code span, a formula, a picture — left the opening bracket in one
  leftover and the closing one in another, and neither could see a pair. Brackets
  are now matched along the whole line, the way emphasis already was, and a
  link's text is read as what CommonMark says it is: ordinary inline content. A
  code span in it stays monospace and takes the link colour, the way it does on
  GitHub; a bold word stays bold; a formula stays a formula; and every one of
  them answers a click. `[**bold** text](url)` no longer shows its asterisks,
  a picture wrapped in a link — a badge — draws its picture, and a picture whose
  description contains code says what that code says. Where the specification
  puts a code span ahead of the brackets it is still ahead of them: `` [foo`](/uri)` ``
  is a literal bracket beside a code span, and not a link.
- **A terminal pane whose whole transcript fits wears no scroll bar, and a pane
  scrolled to the top shows its thumb at the top of the track.** After one run of
  a script that prints display formulas, with the prompt back and empty space
  below it, a thumb was drawn down the right edge of a pane that could not be
  scrolled at all — starting a fifth of the way down and running flush to the
  bottom. A display formula makes its row taller than a row, so the live screen
  stands taller than the pane it is drawn in, and the blank rows under the prompt
  give that height back where they can, which is why the pane looks complete
  standing still. Those given-back pixels were still being counted as somewhere
  the view could travel to. They are not, and the bar, the wheel and the question
  of whether a pane has any history to look at now all read the same number the
  frame itself is clamped by. On a pane that really does scroll, the thumb's top
  is the track's top when the view is at the top, and its length is the pane's
  share of the whole transcript.

- **A tick on the command strip lands on the command's own prompt row again,
  after a pane has been split or resized.** Pressing the newest tick used to drop
  the reader into the middle of that command's own output, with the highlight on
  the wrong row and the prompt line above the top of the pane. A command mark is
  taken on the screen cell its prompt was drawn on, and a resize that changes the
  width re-wraps every line on the screen at the new width, so the rows that no
  longer fit leave the top and that cell now holds somebody else's text. The
  resize used to re-date every such mark onto the new screen without looking at
  what was under it. It now writes down the whole wrapped line each mark sits in
  before the screen is re-wrapped — the one thing a re-wrap keeps — and puts each
  mark back on that line afterwards, whether the line is still on the screen or
  has scrolled out of it. Two runs of the same command draw the same prompt line
  twice, so which is which is settled by their order, which a re-wrap also keeps.
  Dragging an edge is a run of re-wraps rather than one, and each of them moves
  the rows the last one pushed off, so a mark is carried through every step of
  the drag and not only the first. A mark whose line the re-wrap genuinely lost
  leaves the strip instead of pointing somewhere the command never was.

## 0.2.2-preview — 2026-09-06

Fixes and polish for 0.2.1-preview, and one card: a machine that has never run
Folio is welcomed once and asked its boundary questions together, on a card that
presses the Settings rows rather than doing anything of its own. Everything else
here is something that was already meant to work — a pane dropped between two
tabs, a menu that lists only the shells this machine can start, a page that opens
on the pane it was dropped on, two pictures side by side in two preview panes,
and the formulas on the screen of a program that repaints itself, folds a line
too long for the pane, or has pushed the top of a block off the window.

### Added

- **Welcome to Folio: one card, once, on a machine that has never run Folio.**
  It asks whether to check for updates, add Folio to the folder right-click
  menu, enable the PowerShell integration, and mark the tab for each of Claude
  Code, Codex and Copilot CLI this machine has, and it asks them together,
  because they are one decision about how much of this machine Folio may touch.
  Each row is one line, and the line is what you get. The update check arrives
  on; the rest arrive off. A machine with no agent on it is asked fewer. Rest
  the pointer on a row and it says how — including which of your own files it writes, and that
  the file is copied to a dated backup first. **Done** applies the rows that are
  on. **Not now** and `Esc` close the card with the shipped values and change
  nothing. The shell behind it has been running the whole time.
  - **Every row on the card is a row in Settings**, and the card presses those
    rows rather than doing anything of its own — so nothing on it is a last
    chance, and the switch you find in Settings an hour later is the same switch
    in the same place on the same shape of row.
  - A row is only offered if it can be honoured. An agent that is not on this
    machine, or whose configuration already calls Folio, is not listed at all,
    and when none of the three is there the rule above them goes with them. On
    Windows 11 unpacked without `folio.msix`, the Explorer row still offers the
    entry it can offer, worded for it.
  - The PowerShell row records an intent rather than acting: where your
    `$PROFILE` is comes from the shell, so the line is added by the next
    PowerShell that starts, and `Settings > Terminal` says so until it does. As
    always, the file as it stood is copied to a dated backup beside it first.
  - Success is silent — you asked for these a moment ago and the Settings rows
    now show it. Anything that fails still says so, in the same words it says it
    in on the Settings page, and the card still closes.
  - **If you were already using Folio, you never see it.** The step that brings
    your `settings.json` up to date is what records that.

- **Dropping a pane *between* two tabs is now a target you can hit.** The join
  between two entries in the tab list is a band eight logical pixels either
  side, and a pointer inside it makes the pane a new tab there rather than
  handing it to the tab it happens to be over — the list opens a slot and the
  pane stands in it, which is where releasing puts it. It takes four more pixels
  to leave the band than to enter it, so the open slot and the tab highlight do
  not trade places under a hand that is holding still. The horizontal tab strip,
  the vertical rail and the card column all read the same rule.

### Changed

- **A menu that starts a shell now lists only the profiles this machine can
  start.** `Split with`, on a pane head and in the terminal menu alike, drew
  every profile it knew and greyed the ones whose program is not installed —
  on an ordinary machine five of the seven agent rows, filling half the
  submenu with lines a press could not spend. Those rows are simply not on
  those lists now, and neither are shells this machine has not got. All twelve
  profiles are still on the Profiles page in Settings, greyed there and naming
  the program each one looked for, which is where installing one and having its
  row come back can be read about. A profile you made yourself is never left off
  a menu, whatever its program resolves to.

- **`settings.json` is read and written forward.** The card's two keys are new,
  and a file written by 0.2.1 is brought up to date the first time 0.2.2 reads
  it: automatically, with nothing to do, nothing to delete and nothing to
  re-enter. That step is also what records that the card has been shown, so a
  machine that was already running Folio never meets it. `session.json`,
  `profiles.json`, `keybindings.json` and `pins.json` are read and written
  exactly as 0.2.1 left them, and no shortcut, default or file location has
  moved.

### Fixed

- **An inline `$…$` formula that the line wraps through is typeset like any
  other.** Where a line folds is decided by how wide the pane happens to be, and
  it was deciding something else as well: a formula whose closing `$` had been
  pushed onto the next row stayed as source text, while every other formula in
  the same output — including the same formula one column of pane width wider —
  was drawn. Nothing was recorded against it either, so a diagnostic trace of
  that screen showed no failure and no formula: it simply was not there. Folio
  reads a wrapped line as the one line it is when it looks for formulas, and now
  reads the same line when it draws one. The picture goes where the formula
  begins, over the formula's own characters wherever the fold has put them, and
  it may be as wide as the characters it replaces on the row it is drawn on —
  which is the same rule as before on a line that does not wrap. A formula whose
  picture cannot fit there keeps its source, as it always has.

- **A `$$` block under a formula whose top has gone off the screen is drawn
  again.** A full-screen program owns its whole window and moves its transcript
  up by redrawing it, not by scrolling, so the topmost formula's opening `$$`
  can leave the window without a single row being removed and without anything
  noticing. The first `$$` still on screen is then that formula's *closing* one,
  and reading it as an opening shifted every `$$` below it by one place: each
  pair then enclosed a heading instead of a formula and was refused as ordinary
  text, and the last block on the screen — the one in the report — was never
  even paired. It showed its own source with nothing recorded against it, not
  even a failure. Folio already knew how to read a screen that begins in the
  middle of a formula, but it could only say so when a line of scrollback stood
  in front of that screen, which in a program of this kind never happens. That
  question is now asked of any window, however it begins, so the formulas under
  a half-visible one are typeset like all the others.

- **A pane you drag over a web preview can now be dropped there.** The landing
  outline was drawn correctly over the page, but letting go did nothing: the
  press router handed every mouse button inside a page to the browser, releases
  included, and every gesture that spends a release — the drop, the divider, the
  video scrubber, the preview thumbs and pans, the terminal's own selection — is
  answered below that line. A hand that is already carrying something no longer
  counts as a hand hovering a page, so the release reaches the gesture that
  started it. While you are carrying something the page also stops lighting its
  own links under the pointer and stops replacing the drag cursor with its own.

- **A window holds as many web previews as it has preview panes.** Opening a
  second page in one tab used to navigate the first pane and leave the new one
  standing on its empty placeholder. A page now lands where every other preview
  lands — the first preview pane that is not locked, or a new one when there is
  none — so locking a page and opening another puts them side by side, each with
  its own engine, sharing the one browser profile they always shared. A page that
  cannot be reached or downloaded shows its card over its own pane rather than
  over the first page in the tab.

- **A page dropped on a pane opens on that pane, and the preview beside it keeps
  what it was showing.** Dragging an `.html` or a `.pdf` out of the file column
  onto a pane of its own split the layout where you aimed, then opened the page
  somewhere else: in the first preview pane of the tab, replacing the document
  you were reading there, while the pane the drop had just made stood on its
  empty placeholder. Two symptoms, one cause — where a page opens was decided
  twice, and the second answer overrode the pane you had aimed at. A page now
  opens where you put it, exactly as a picture or a text file already did, and
  the rule that picks a pane for you is asked only when nothing else has. This
  also covers dropping a page onto the middle of a locked preview pane, a page
  carried out of a hover card into its own window, and renaming a file into a
  page's name (`notes.md` → `notes.html`) on a pane that is locked. A page that
  turns out not to be on the disk shows the reason on the pane it was aimed at,
  too.

- **A formula on the screen of a program that repaints itself now gets
  typeset.** A full-screen redraw writes every row, so every row arrives as a
  change even when not one byte of it moved, and a display block (`$$ ... $$`)
  is only typeset once the rows it sits on have been still for a moment. A
  program that redraws more often than that — Claude Code redraws at a median of
  106 ms, and the wait is 200 ms — kept restarting the wait, so a block that
  landed on the screen while the program was busy stayed as its own source text
  for as long as it was there, sitting beside another block that had been drawn
  during a lull and was a picture. Both are pictures now: a row rewritten with
  the bytes it already had counts as unchanged, whether or not there is already
  a formula on it, and a row that really does change — a character or a colour —
  still restarts its wait exactly as before. Markdown tables and the pictures
  drawn under image paths wait on the same stillness, so they come back on those
  screens too.

- **A formula the pane was too narrow to hold on one row now gets typeset too.**
  When a line is longer than the pane, the terminal folds it onto the next row,
  and the fold can land on a space. Folio read each row on the screen with its
  right-hand blanks removed — right for a row that ends a line, wrong for one
  that carries on — so the two halves were welded together and the space between
  them was lost. `\quad g_i(x)` folded at that space read back as `\quadg_i(x)`,
  which is not a command, and the whole block stayed as its own source text at
  that one pane width while typesetting at every other. One column of window
  width was the whole difference, which is why the same answer from Claude Code
  drew some of its formulas and not others, and why making the window smaller
  could bring back a formula while taking away the one beside it. A line is now
  read as the line the program printed, wherever the pane happened to fold it —
  so a wider or narrower window changes where the fold falls and nothing else.
  Markdown tables and the pictures drawn under image paths are read the same way.

- **A picture stays in its own preview pane when a second preview pane is open.**
  Open an image, then open a page or a text file beside it, and the picture went
  somewhere else: drawn over the other pane's contents, or — where the other pane
  held a web page — hidden underneath it, leaving nothing but the size line where
  the picture should have been. The same thing happened when a preview pane was
  inserted between the picture and the terminal. Every frame moved the picture to
  whichever preview pane came first in the window, which was the picture's own
  only while a tab had a single one of them. It now travels with the pane that is
  holding it, through splits, insertions, divider drags and tab switches alike.

- **Two preview panes can show two pictures at once.** With an image open,
  dragging a video in from the file column beside it left the image pane with
  nothing but its size line, and doing it the other way round left the video
  pane blank instead; closing the pane that arrived did not bring the first one
  back. A window could hold one picture texture, so a tab elected one preview
  pane to it and starved the rest, and a video pane counts as a picture until
  you press play. Every preview pane holding a picture now draws it, so an
  image, a recording and a third picture beside them are three pictures on the
  screen.

### Known issues

- **A new signature has no reputation yet.** SmartScreen can still raise "Windows
  protected your PC" on the first run of a freshly signed build. **More info**
  names Weiyi Shi as the publisher and `folio.exe` as the application; **Run
  anyway** is the way through, and switching SmartScreen off is not.
- **Folio cannot be a panel inside Visual Studio Code.** That panel takes a
  process speaking a protocol, not a terminal; `folio-here.cmd` in the archive
  makes Folio the external terminal VS Code opens instead.
- **A window saved on a monitor that enumerates late** comes back on the primary
  display. The displays are counted once, before the window is made, and a second
  monitor can take a few seconds to appear after a cold start.
- **Two pages whose panes cross while the layout is rearranging can overlap for
  about 200 ms.** Under every hosted page is a plate of the window's colour, and
  the plate belonging to the page opened first sits above the page opened after
  it. Standing still that costs nothing, because two panes never overlap; while
  the panes are gliding to new places — a split, a close, a pane dropped, torn
  out or merged, all of which take 200 ms — the two rectangles can cross, and for
  that long one page is covered by the other's plate. Both are whole again as
  soon as the panes land, and a divider drag does not do it at all.
- **A window was once reported drawing its top half black** after a move to a
  second monitor, unreproduced. Attach `%APPDATA%\Folio\diagnostics.log` if you
  hit it.
- **`.webm` needs the VP9 or AV1 Video Extension** from the Microsoft Store. A
  stock Windows has neither, and without one there is no still and no playback.
  The other six containers play on a stock Windows.

## 0.2.1-preview — 2026-09-06

Fixes and polish for 0.2.0-preview. The one thing that is new is the one 0.2.0
said was coming: `Open in Folio` on the page Windows 11 opens first. Nothing
here changes a setting, a file on disk or a key: a `settings.json` and a
`session.json` written by 0.2.0 are read as they stand.

### Added

- **Open in Folio, on the first page of the Windows 11 right-click menu.**
  `Settings > General > First page of that menu` puts it there. Windows 11 shows
  only entries declared by a signed package on the page that opens first, so
  switching this on registers `folio.msix` — the file that now ships beside
  `folio.exe` in the archive — for your account alone, with no elevation and
  nothing written outside that account. Right-clicking a folder, or the empty
  space inside an open one, then gives you `Open in Folio` without pressing
  `Show more options` first. It takes a second or two and the switch says so when it is
  done.
  - The old entry stays exactly where it was. `Open Folio here` under
    `Show more options` is still its own switch, still just two registry keys,
    and is what Windows 10 and any machine without the package have. Neither
    switch touches the other.
  - The row is not there at all below Windows 11, which has no such page.
  - Move `folio.exe` to another folder and the entry follows it: the next launch
    notices that the registration names the old one and re-registers it where the
    program actually is. That needs `folio.msix` to have come along; where it did
    not, the row says so.
  - Removing it is the same switch. It also comes off in
    `Settings > Apps > Installed apps`, and the row reads the machine rather than
    a remembered answer, so it agrees with whatever you did there.

### Fixed

- **A page keeps the whole pane it is in, whatever else the window has open.**
  With more than one page open in a window — a `.pdf` in one tab and a page in
  another, say — the one you were looking at could come up drawn in a narrow
  strip down the left of its pane, with the rest of the pane in the window's own
  colour, or blank from edge to edge. Under every hosted page there is a plate of
  the window's colour that keeps the desktop from showing through while the page
  is still arriving, and a page that went out of view left its plate lying where
  it last stood, over the top of any page opened after it. A plate is now down
  only while the page it belongs to is on screen.

- **A hover card over a PDF from LaTeX now says how many pages it has, and its
  pages turn.** A document written by `pdflatex` — most of them — packs its
  catalogue, its page tree and every page object into compressed streams, and
  the reader that counted pages read the file's bytes without inflating
  anything, so it found nothing to count. The card drew the first page and
  printed the size, the page count never arrived, and because the column of
  pages is as long as the count says, the wheel had nothing to turn. The count
  now falls back to the same reader that draws the page, which inflates those
  streams and answers off the document's own page list. Files whose structure
  is in the clear are still counted without being parsed.

- **The Chinese half of a hover line is the same size as the Latin half.**
  Pointing at a folder printed `file:///D:/Demo · Ctrl+点击在资源管理器中显示`
  with the Chinese set at about six tenths of the height of the address beside
  it. The fallback face was fine; the row it was laid on was not. That line is
  the one place window text is set on the terminal's own grid, and it was laid
  out one character per cell — a full-width character in a one-cell slot is
  shrunk until it fits. It now takes the two cells it owns, exactly as typed
  Chinese and Chinese scrolled into history always have. The same line carries
  the `N rows above` count and the notices a lost background thread raises, so
  those read at full size too.
  - The line's own budget is counted in cells now as well. The aside about
    `Ctrl` is printed only when the whole address is already on the line, and in
    Chinese that test was being answered by counting characters — the aside went
    out onto a grid too narrow for it and the start of the address fell off the
    left.

- **Both of a pane's clearing verbs do what they say.** `Clear screen` used to
  leave the pane blank with no prompt in it, and the next characters typed
  appeared on their own, part-way across an empty pane. It now keeps the row you
  are typing on, moves it to the top, and puts the rows that were above it into
  the scrollback, where they can still be scrolled back to, searched and copied.
  The shell is told the same thing, so it goes on drawing where the window does.
  Those rows used to be thrown away rather than kept, which is why
  `Clear scrollback…` on the same pane then appeared to do nothing at all, and
  why the marks down the right-hand edge went on pointing at lines that were no
  longer anywhere. Both verbs are on a pane's right-click menu.
- **A sentence's own punctuation is no longer part of the file it names.** A line
  ending `see docs/notes.md.` opened `notes.md.` — a name nothing on the disk
  holds and the preview could make nothing of. An ASCII stop, comma, semicolon,
  colon or quote at the end of a name is now read as the sentence's: the printed
  string is still asked about first and a file that really carries one still
  wins, but where it does not, the name without it does.

### Known issues

- **A new signature has no reputation yet.** SmartScreen can still raise "Windows
  protected your PC" on the first run of a freshly signed build. **More info**
  names Weiyi Shi as the publisher and `folio.exe` as the application; **Run
  anyway** is the way through, and switching SmartScreen off is not.
- **Folio cannot be a panel inside Visual Studio Code.** That panel takes a
  process speaking a protocol, not a terminal; `folio-here.cmd` in the archive
  makes Folio the external terminal VS Code opens instead.
- **A window saved on a monitor that enumerates late** comes back on the primary
  display. The displays are counted once, before the window is made, and a second
  monitor can take a few seconds to appear after a cold start.
- **A window was once reported drawing its top half black** after a move to a
  second monitor, unreproduced. Attach `%APPDATA%\Folio\diagnostics.log` if you
  hit it.
- **`.webm` needs the VP9 or AV1 Video Extension** from the Microsoft Store. A
  stock Windows has neither, and without one there is no still and no playback.
  The other six containers play on a stock Windows.

## 0.2.0-preview — 2026-09-05

Two surfaces that were not there before — a terminal that comes down on a key
from anywhere, and one box that searches everything this window knows about —
and the first release that carries a signature.

### Added

- **A terminal on a hotkey.** ``Win+` `` brings a terminal down across the top of
  whichever screen the pointer is on, over whatever was standing there, and the
  same key takes it away again and hands the keyboard back to the program it came
  down over. It is the same Folio — tabs, panes, the files column, the preview,
  every shortcut — and it keeps its shells and its scrollback between summons. It
  lives and dies with the run: there is no icon of its own and no process left
  behind, so closing the last window you can see ends it. The window keeps one
  `×`, and pressing it is the summon key pressed again. The key is on the
  Shortcuts page as **Summon the terminal** and can be changed or cleared there.
- **Settings > Summoned terminal.** A page of its own for the summon key
  (recorded in place), which profile a new tab opens on, a command to run on the
  first summon of each run, the window's height and width as a share of the
  screen, the gap it hangs below the top, whether it hides when the keyboard
  leaves it — off as it ships — and what comes back. The gear on the summoned
  terminal's own title bar opens that page; every other window's gear opens
  General as before.
- **What comes back (Settings > Summoned terminal).** Three answers for what a
  new run puts back into the summoned terminal: nothing, the tabs and their
  folders, or the tabs, their folders **and** the last command a pinned tab ran
  — typed at its prompt and **not** run. Nothing on this row ever runs anything;
  the restored line stands there for you to press `Enter` on or edit. It ships
  on the third answer. Restoring a command needs shell integration, because that
  is what tells Folio which line was a command; without it the tabs and folders
  come back and nothing is typed.
- **Command on first summon (Settings > Summoned terminal).** One command, run
  once each time Folio starts, on the first summon. This is the one thing the
  summoned terminal runs on your behalf, and it runs because you wrote it into
  that row. Empty by default.
- **Search everything: `Ctrl+Shift+P`.** One box over the top of the window,
  answering five questions at once and never mixing their answers: what Folio
  can do, the panes and tabs this window already has open, the commands it has
  run, the files under the folder its column is standing in, and the settings.
  Typing narrows all five together, the arrow keys walk them, and `Enter` goes
  straight to the highlighted row — a pane is raised, a file opens in the
  preview pane, a setting opens at its own row, and a command still running is
  pointed at with a ring around the pane it is running in. `Esc`, or a click
  outside, puts the box away.
- **The folder menu remembers where you have been.** The list under a files
  column's folder button now has a third group, between the folders your shells
  are standing in and the folder above: the last five folders you pointed a
  column at, newest first, each marked `recent`. Picking one from the menu,
  choosing one through `Browse…`, dropping one on a column, walking into one,
  and starting Folio on one with `--cwd` or `Open Folio here` all count; a shell
  running `cd` does not, so the list stays the places you meant to go. A folder
  already offered above keeps its place and picks up the extra note rather than
  appearing twice. Every window reads the one list, which is kept in
  `session.json` and is still there after a restart. A folder that is no longer on
  the disk is greyed rather than removed, and picking it says so where the tree
  would be.
- **`folio-here.cmd` ships beside `folio.exe`.** One line, `folio.exe --cwd`
  with the directory it was started in, for a program that opens an external
  terminal by running a command and gives it no arguments. Visual Studio Code's
  `terminal.external.windowsExec` is the setting it was written for; Folio
  cannot be embedded in VS Code's own panel, and this is the other half of that
  answer.

### Changed

- **The release is signed.** From 0.2.0 the `folio.exe` in the published archive
  carries a signature made under **Weiyi Shi** with a certificate from
  Microsoft's Artifact Signing service, countersigned by Microsoft's time
  stamping service so that it keeps verifying long after the three-day
  certificate that made it has expired. `conpty.dll` and `OpenConsole.exe` are
  Microsoft's and keep Microsoft's own signature. SmartScreen can still stop a
  download until a new signature has a reputation, but **More info** now names
  the publisher instead of saying there is none.
- **`settings.json` and `session.json` are read and written forward.** The
  summoned terminal's rows and the folders the folder menu remembers are new
  keys; a file written by 0.1.1 is migrated the first time 0.2.0 reads it, and
  nothing has to be deleted or re-entered.

### Fixed

- **The summon key no longer types itself.** ``Win+` `` used to leave a
  `` ` `` sitting at the prompt of the terminal it had just called up, because
  the window reports every key that is physically down at the moment it takes
  the keyboard, and that report was being read as somebody typing. A key that
  was already down when a window took the keyboard is not a key that was pressed
  at it, and no chord's own characters reach a shell now.
- **The command palette's input takes a paste, and narrows while you
  compose.** With the palette open, `Ctrl+V` — and `Ctrl+Shift+V` and
  `Shift+Insert`, which mean the same thing here — puts the clipboard into the
  input; before, the key was taken and nothing happened. What goes in is the
  first line of what was copied, with control characters taken out, because the
  input holds one line. `Ctrl+A` selects what is in it and `Ctrl+Backspace` takes the word
  behind the caret. And a query typed through an input method now narrows the
  list as it is being composed rather than only once it is committed; pressing
  Escape part-way through a composition puts the list back where it was.
- **A file path an application wrapped over several indented rows is one link
  again.** When an agent prints a block of indented text holding a single path
  and breaks it at the window's width, the rows are read back as the one file
  they spell between them — as many as eight rows, where only two were ever put
  together before, and at the block's own indent, which used to be read as a
  column of separate lines. A path continued under the text of a bullet, where
  the second row starts further in than the first, is put back together for the
  same reason. The whole path underlines and opens as one. Rows that really are a
  column of separate lines are untouched: a listing whose rows are each a file of
  their own, and any row with other text in front of the path, are left exactly
  as they were.
- **A path after a full-width colon is found.** A line such as
  `早就在:dist\folio.exe` left the file unmarked, because the colon was read as
  the one that makes a drive letter or a URL scheme — and nothing before a
  colon that is spelled outside ASCII can be either. The name after it opens as
  the name it is.
- **A path holding an 8.3 short name is one path.** `~` is what Windows builds
  every short name out of, and it was not among the characters a path is spelled
  with, so `PROGRA~1\tools\a.txt` was never recognised and a short name inside a
  wrapped path broke the rejoin. Only a `~` a name opens with is still the
  home directory it has always been.

### Known issues

- **A new signature has no reputation yet.** SmartScreen can still raise "Windows
  protected your PC" on the first run of a freshly signed build. **More info**
  names Weiyi Shi as the publisher and `folio.exe` as the application; **Run
  anyway** is the way through, and switching SmartScreen off is not.
- **"Open Folio here" is not on the first page** of the Windows 11 context menu.
  That page needs a packaged application as well as a signed one, and it is
  planned for 0.2.1.
- **Folio cannot be a panel inside Visual Studio Code.** That panel takes a
  process speaking a protocol, not a terminal; `folio-here.cmd` in the archive
  makes Folio the external terminal VS Code opens instead.
- **A window saved on a monitor that enumerates late** comes back on the primary
  display. The displays are counted once, before the window is made, and a second
  monitor can take a few seconds to appear after a cold start.
- **A window was once reported drawing its top half black** after a move to a
  second monitor, unreproduced. Attach `%APPDATA%\Folio\diagnostics.log` if you
  hit it.
- **`.webm` needs the VP9 or AV1 Video Extension** from the Microsoft Store. A
  stock Windows has neither, and without one there is no still and no playback.
  The other six containers play on a stock Windows.

## 0.1.1-preview — 2026-09-02

A fixes-and-polish release for 0.1.0-preview. Nothing below changes how anything
is driven; what changes is what the window tells you, and what it tells the
programs running inside it.

### Added

- **Update check.** Folio asks the releases page once a day whether a newer
  version exists. When there is one, the settings gear wears a dot and
  Settings > General names the version, with `Open releases page` at the foot of
  that row's picker. Nothing is downloaded and nothing is replaced. The request
  is one `GET` of a fixed address carrying `User-Agent: Folio` and nothing else;
  it is at most once every 24 hours across every window on the machine, and any
  failure is silent. Switch it off at Settings > General > **Update check**, or
  with `"update_check": false` in `settings.json`. What is asked and what is
  stored is written out in [`docs/PRIVACY.md`](docs/PRIVACY.md).
- **A finished turn says what the agent said.** The notice raised when an agent
  finishes a turn now carries that agent's own first sentence instead of the
  words "Turn finished". Claude Code's comes from the transcript its `Stop` hook
  names, Codex's from the `last-assistant-message` field of the payload it hands
  its notify command, and a program that supplied its own text through `OSC 9` or
  `OSC 777` is quoted as it always was. Nothing is read off the screen. The
  sentence is cut at 80 characters, and a turn that ended without prose — a
  table, a tool call, nothing at all — raises the notice it used to.

### Changed

- **The release archive can be signed.** `scripts/release/sign.ps1` signs
  `folio.exe` with a certificate Microsoft's Artifact Signing service issues, and
  `scripts/release/package.ps1 -Sign` puts the signed file into the archive
  before the hashes are written. It is off by default, so a build with nobody
  signed in still packages exactly as it did. Nothing published so far is signed;
  the first release that is will say so here, and the note about "Windows
  protected your PC" will go when it does. How it is set up is in
  `docs/RELEASING.md`.
- **A window you can see is not interrupted.** When the window holding a waiting
  agent is somewhere you can see it, a second monitor included, the wait is
  marked inside that window and nowhere else: no taskbar flash and no message on
  the desktop. A window covered by another one, minimised, or on another desktop
  escalates as before, and a pane you are typing in stays silent as before. The
  description under Turn finished in Settings is worded for this.

### Fixed

- **A file name an agent wrapped inside its own bullet paragraph went
  unmarked.** A name cut at the right edge of the window and continued on the
  next line was only put back together when the continuation began at the very
  first column. An agent writing a bullet paragraph aligns its continuations
  under the bullet's text instead, so a real file printed that way was left with
  no mark on either line. A continuation opening deeper than the line it
  continues is now read as one, while two lines opening at the same column are
  still two lines.
- **A picture pane went on showing the file it first read.** An image opened in a
  pane is now watched on disk like every other kind of file a tab stands on:
  writing a different file over the same name is a change, and so is deleting it
  and writing it again. Opening an image always reads the disk rather than a
  remembered decode, so closing a pane and opening the same name again shows what
  is there now. The hover card, an image inside a typeset markdown page, and an
  image torn out into a floating window are fixed by the same change.
- **A lost graphics device ended the run.** A laptop changing power source makes
  the driver reset the device, and that used to close the window and every shell
  in it. The device is now rebuilt where it stood — a new adapter, every window
  taking the new device — with the sessions, the terminal contents, the layout
  and the open documents untouched, because none of them were ever on the card.
  Three failed rebuilds in a row still end the run, as does a device Folio
  destroys itself. A rebuild writes `Folio rebuilt the GPU device after it was
  lost (#N)` to `%APPDATA%\Folio\diagnostics.log`, and the first frames after one
  send their pictures to the card again.
- **A minimised window left every shell in it two columns wide.** Windows
  describes a minimised window with the rectangle of its icon — 314x50, parked
  far off the screen — and that rectangle was being laid out like any other: the
  panes were solved for it, and a fifth of a second later every pane's ConPTY was
  told it was two or three columns wide. It stayed that way for as long as the
  window was minimised, so a shell wrote its output at that width the whole time,
  and text already wrapped at three columns cannot be unwrapped by a later
  resize. A minimised window is now refused by its posture rather than by its
  size, so a window somebody really has dragged down to 314x50 is still a window.
- **Dragging a divider told the shell every width the hand passed through.** The
  quiet mark that decides when to tell a shell its new size is reached at every
  pause in a drag, so a child process was sent the whole tour, the two-column
  floor included. A hand still on a divider or on the window frame is now told
  nothing at all: one gesture sends one size, and it is the size at the moment
  the hand lets go. What is drawn still follows the hand frame by frame, and a
  change no hand is holding — opening a preview, closing a tab — arrives exactly
  as it did. `BT_RESIZE_TRACE=1` now prints a line for every size sent to a
  ConPTY.
- **A restored window could open below the bottom of the screen.** A size
  recorded on a larger display was taken as it stood, on the reasoning that a
  size cannot be off-screen. It is now fitted to the work area of the display it
  will actually land on — the one that would hold most of it, or the primary
  display when none would. Fitting only ever makes a window smaller, and a window
  whose size was not touched keeps the corner it was parked at, half off a
  monitor included.
- **A second window's recorded place was replaced by a default one.** Only the
  first window was told where it had been restored to, so a second window that
  came back maximised had no plain rectangle of its own to record and was written
  down at 100,100,1280,800 on the next start. Every window is now recorded at the
  rectangle it opens at, before it is asked what it looks like.
- **A floating preview never said that its document had changed on disk.** The
  `Reload` / `Keep` strip belonged to panes and had no row to stand in inside a
  floating window, so a reader there was looking at stale text with nothing to
  say so. A floating preview now keeps a strip of its own under its head, the
  same height as a pane's, and the body moves down for it rather than being
  covered by it. `Reload` and `×` mean there what they mean in a pane.
- **A pane dragged into another window was carried by a blank card.** The
  stand-in card in the other window's card column drew nothing, while every card
  beside it drew its own contents. It now draws the pane in the hand, fetched
  from the window the pane came from once a turn — which is what a hand that
  crosses the border and then stops needs, a still hand sending no events at all.
  The first frame after the border can still be empty, and fills in on the next.
- **A drag held at the foot of the card column could not decide what it was
  doing.** With the pointer still and the list auto-scrolling under it, the
  landing changed between dropping into a card and becoming a card of its own,
  once for every card that went past. The drag was the one reader of that column
  that had never been told a row cropped away is not a row you can point at; it
  is now, and so is the vertical tab column. Over one auto-scroll run 407 frames
  out of 470 named a card that was not on screen; none do now.

### Known issues

- **Not signed.** The first run may raise "Windows protected your PC". Click
  "More info", check the application named there is `folio.exe`, and click "Run
  anyway".
- **"Open Folio here" is not on the first page** of the Windows 11 context menu.
  That page needs a signed, packaged application, so it waits on signing.
- **A window saved on a monitor that enumerates late** comes back on the primary
  display. The displays are counted once, before the window is made, and a second
  monitor can take a few seconds to appear after a cold start.
- **A window was once reported drawing its top half black** after a move to a
  second monitor, unreproduced. Attach `%APPDATA%\Folio\diagnostics.log` if you
  hit it.
- **`.webm` needs the VP9 or AV1 Video Extension** from the Microsoft Store. A
  stock Windows has neither, and without one there is no still and no playback.
  The other six containers play on a stock Windows.

## 0.1.0-preview — 2026-08-31

The first public build. Everything below is new, so it is grouped by what part of
the window it belongs to rather than by added and changed. The last two sections
are for what was wrong on the way here, and for what is still wrong.

### Terminal

- Panes split horizontally (`Alt+Shift+-`) and vertically (`Alt+Shift+=`), tabs
  carry them, and one process holds many windows.
- A tab or a single pane can be dragged out into a window of its own, dropped into
  another window, or sent to one from a menu. A dragged tab keeps a ghost under
  the pointer and wears a badge when it is over another window.
- Dropping a pane somewhere else is a move rather than a close and a re-open: the
  panes it did not touch keep their widths to the pixel, and putting a pane back
  where it came from changes nothing at all.
- A drag held near the end of a tab list scrolls that list — the tab strip, the
  vertical tab column and the card column alike — and the place the thing in hand
  will land is worked out again against the list that moved.
- Cards (`Ctrl+Shift+Z`) lays the tab's panes out at readable size, each one laid
  out by the same rules as the window it came from, so a fixed-width column takes
  its space on a card exactly as it does on the window. A card scrolls under the
  wheel with `Alt` held. A pane dropped on a card moves into that tab; dropped
  between two cards or below the last one, it becomes a tab of its own.
- Zoom one pane to fill the tab (`Ctrl+Shift+X`), and back.
- Quit (`Ctrl+Shift+Q`) asks once, with a card listing what is about to close a
  line at a time and an offer to save everything unsaved.
- Command marks: with PowerShell or bash integration installed, `Ctrl+Shift+↑` and
  `Ctrl+Shift+↓` step between commands, and a failed command is marked as failed.
- Mathematics printed into command output is typeset in place, and shown as it was
  printed when it cannot be.
- Find in a pane (`Ctrl+F`), `F3` and `Shift+F3` between matches.
- A tab has a menu of its own, every menu row prints the key it answers to, and
  the status line says what `Ctrl`-clicking a link will do.
- `Shift+Insert` pastes and `Ctrl+Insert` copies. Copy-on-select is a setting.
- Clicking a file path or a web address printed in the terminal opens it in this
  window; holding `Ctrl` hands it to the machine's own browser or application
  instead. A path nobody marked up is found too, once the file is confirmed to
  exist, and it is read up to the punctuation that ends it — a comma with a
  Chinese word welded to it, a closing backtick, an opening bracket before a
  version number.
- A host written without a scheme in front of it is a link as well, opened over
  `https`, recognised from a deliberately short list of endings so that
  `README.md` and `main.rs` stay ordinary text.
- A link an application broke across several printed rows lights up whole, and
  either half opens the same target.
- A pane answers a program's colour queries with the colours the window is
  actually wearing, and again after the scheme changes.

### Files and preview

- A files column beside the terminal follows the pane's directory, and keeps a
  watch on the root and on every unfolded folder, so a file a command has just
  written appears without a refresh. Folding a folder gives the handle back.
- Files and folders can be pinned, renamed on disk, revealed in Explorer, opened
  in their default application, or opened as a new pane rooted there.
- Hovering a file name shows a card: a PDF the wheel winds page by page, a video
  that plays where it stands, the first lines of a text file, an image, or the
  file's own format and size when nothing can read it. A file the terminal
  printed raises the same card, and pulling a card by its head six pixels turns
  it into a floating window that carries on where the card left off.
- Markdown is typeset — headings, tables, code, images, and mathematics written as
  `$…$`, `\(…\)`, `\[…\]` or as one of the bare `amsmath` environments. A
  `<picture>` takes the source that matches the theme in force. A remote image is
  never fetched; it stands as its own alt text and a link.
- Text in a typeset page can be dragged over, double-clicked by word and copied as
  it reads rather than as it was written, with tabs between a table's cells. The
  right button offers Copy and Select all.
- A file no list of extensions covers is read once and shown as text when its
  bytes say it is text — UTF-16 written by Windows PowerShell included.
- A local HTML file can be read as a page or flipped to its source, and flipping
  costs no reload. That source view is an editor: `Ctrl+S` writes the file, and
  the page reloads itself from what was written.
- Web pages open in a pane of their own, with an address field (`Ctrl+L`), the
  site's own icon, a source view for local pages, and a place in the session so
  they come back when Folio does. A link inside a typeset page reads the same
  rule the terminal reads: a plain click opens it here, `Ctrl`+click hands it to
  the browser.
- Every document a tab is holding is watched, not only the one on screen. A file
  rewritten outside Folio is read again when nothing is unsaved, offers Reload or
  Keep my edits on a strip when something is, and stays on screen with a notice
  saying so when it is deleted.
- A preview pane moved to another tab takes its document, its unsaved edits and
  its place in the page with it.
- Video is decoded by Windows itself and plays in the pane, in a floating window
  and on the hover card, from `.mp4`, `.m4v`, `.mov`, `.mkv`, `.avi`, `.wmv` and
  `.webm`. The controls — play, a scrubber, the times, mute, volume and speed —
  are drawn by the window, shed from the right when there is no room, and answer
  Space, the arrow keys and `M`. A tab playing sound out of sight wears a speaker
  that takes you to it. An animated GIF advances by its own frame delays.
- The files column turns into a git panel (`Ctrl+Shift+G`): branch, working tree,
  staged and unstaged files, and the commit graph, with a selected file's diff in
  the preview.

### Agents and notifications

- A pane can say it is waiting for you, and the window says which one. Programs
  that write the terminal's own attention sequences are heard without anything
  being installed.
- `Ctrl+Shift+A` jumps to the pane that has been waiting longest.
- Seven profiles start an agent — Claude Code, Codex, Copilot CLI, Kimi Code, pi,
  Hermes, OpenCode — looked for on the Windows path and in npm's global
  directory. The new-tab picker lists the ones this machine can start; the
  Profiles page lists all seven and says once how to run one that lives inside
  WSL.
- The Agents page in Settings installs one notification hook each into Claude
  Code's, Codex's and GitHub Copilot CLI's own configuration files, and takes it
  back out again — the file is written whole or not written, and a dated copy of
  what was there is kept first. Nothing is installed by default.
- A window that is genuinely out of reach — minimised, hidden, on another desktop
  — raises a real Windows notification carrying the program's own words. A
  taskbar that hides itself has no flash to give, so a wait there reaches the
  desktop as a notification instead. There is a separate switch for the
  notification a turn's end raises.

### Settings

- One dialog: font, colour scheme, cursor, scrollback, line wrapping, background
  opacity, minimum contrast, what the preview renders, shell profiles, and every
  shortcut key.
- English and Chinese, switched without restarting. Every row name and every
  sentence is written for the person reading it rather than for the source, and a
  Chinese sentence breaks between Chinese characters instead of carrying a whole
  run of them to the next line.
- The Shortcuts page records a chord as you press it, says when the chord is
  already taken and offers to take it off the row that has it, and writes
  `keybindings.json`.
- Profiles: the five shipped shells can be overridden field by field and restored,
  and profiles of your own carry their own command line, environment and colours.
  The Arguments field shows what a startup script looks like.
- Colour schemes are files in `%APPDATA%\Folio\schemes`.
- Light or dark is read from `settings.json` alone and resolved against the
  Windows setting before the window is made, so a fresh installation on a light
  Windows opens light and the first pane is told so.
- The PSReadLine row names the execution policy when that is what stops it, and a
  press hands back the `Set-ExecutionPolicy` command that lets the module load.
- A press anywhere outside a dropdown or a row menu closes it, and that press goes
  no further.
- Animation follows the system's "reduce motion" setting, and notices the moment
  that setting changes rather than at the next start.

### Windows

- "Open Folio here" is in the Explorer context menu, under "Show more options".
- Windows PowerShell 5.1 ships PSReadLine 2.0.0, which misplaces the input line
  after the window is resized. Folio carries a patched 2.4.6 and installs it into
  your module path on request.
- The first tab opens the first shell the machine actually has — PowerShell 7,
  Windows PowerShell, WSL, Git Bash, Command Prompt, in that order. One whose
  program is not installed is greyed out in the picker rather than hidden.
- The first time a PowerShell pane prints something, a strip offers to append one
  line to `$PROFILE`, after copying that file as it stood to a dated backup beside
  itself. It offers once per run.
- The taskbar button carries a running command's progress, and flashes for a pane
  that is waiting while another program holds the focus.
- WSL distributions are read from the registry, and the question of which login
  shell to use waits until a WSL pane is actually opened.
- Nothing is sent anywhere. What Folio remembers lives in `%APPDATA%\Folio`, and
  the web preview's cookies and cache in `%LOCALAPPDATA%\Folio\WebView2`.

### Fixed

- **A files column stayed empty in every window but the first.** Answers from the
  background workers were addressed by a number each window counted for itself, so
  the window that opened earliest took everybody's answers off the queue and threw
  away the ones that did not match its own. Every address now carries the window
  it belongs to.
- **A window that had shown a web page would not close.** It stayed on screen with
  its browser processes alive behind it, and the corpse held the keyboard, so a
  Folio started afterwards could not compose Chinese and beeped at every key.
  Every road out of a window now takes it off the screen first, waits for the
  engine, and leaves the process by the one route a host of that engine may take.
- **A crash left its window standing.** A panic now leaves by the same road as a
  close: every window of the process is hidden, then the process ends.
- **A machine with no WebView2 drew nothing where the preview should be.** The
  preview is now always there, wearing either the card that names the runtime to
  install or the card carrying the machine's own words about why the engine did
  not start.
- **A machine with no graphics card of its own stretched the window's own text.**
  Everything a window draws is now divided by one resolution instead of two.
- **Starting Folio raised a Windows Terminal window and took seconds.** Every
  child process outside a pane now starts quietly, and the first frame waits for
  no probe: opening the window went from seconds to hundredths of a second.
- **A window could lose every character it was drawing.** In a long session across
  many font sizes the shared glyph store wore out and then refused every frame
  after that. A frame that comes back without its text is now given fresh storage
  once, so the words return on the next frame, and each such repack writes a
  numbered line to `%APPDATA%\Folio\diagnostics.log`.
- **A hover card could come up with everything but its words**, and show them only
  on a second hover. A document that lands is now credited to every surface
  reading it, the card included.
- **A printed web address did nothing when clicked.** Plain click and `Ctrl`+click
  now read one table, on the terminal and inside a typeset page alike.
- **A web address broken across two lines opened someone else's site.** The first
  half was a valid address on its own, so it was the one that opened. Both halves
  are now one link.
- **A new installation opened dark on a light Windows.** The theme had two stores
  and the window read the wrong one; there is now one, and it is the one Settings
  writes.
- **The web preview filed away what you typed into a page.** General autofill and
  password saving are now switched off explicitly rather than left at the engine's
  defaults.
- **A page could be rasterised for the wrong display.** The window tells a hosted
  page which display it is on instead of leaving the engine to guess late.
- **A hovered video restarted the decoder every time.** The media session now
  lives as long as the process: a first frame costs about ten milliseconds warm,
  where it used to cost hundreds.
- **A floating preview took the keyboard the moment it appeared**, and kept it, so
  everything typed afterwards went to the preview instead of the shell. It now
  takes the keyboard only on a press inside it, and gives it back on a press in a
  pane.
- **Diagnostics could land in somebody else's pane.** The console borrowed at
  startup to answer a command line is given back before the run begins, and a
  run's own output goes to `%APPDATA%\Folio\diagnostics.log`.
- **A control nobody could see could still be clicked.** A hidden run of buttons
  on a pane head does not take a press until the pointer has revealed it.
- **An emptied environment variable was read as a filename.** `BT_PTY_DUMP=` and
  every switch like it now read set-but-empty as off.
- **A menu on its way out could still be pressed.** A leaving popup is a fading
  picture with nothing left to click, and switching tabs leaves none standing.
- **A sentence too long for its place was cut at both ends.** An error card, a
  notice strip, the Git panel's empty page and a pane's own middle line now wrap
  where they stand, and a notice strip keeps its buttons whole while its sentence
  shortens.
- **The window could stop answering with nothing to show for it.** A watchdog
  writes a report naming modules and offsets when the window thread misses a
  deadline it declared, and an indefinite park is not counted as a hang.

### Known issues

- **Not signed.** The first run may raise "Windows protected your PC". Click
  "More info", check the application named there is `folio.exe`, and click "Run
  anyway".
- **A window was once reported drawing its top half black** after a move to a
  second monitor, unreproduced. Attach `%APPDATA%\Folio\diagnostics.log` if you
  hit it.
- **"Open Folio here" is not on the first page** of the Windows 11 context menu.
  That page needs a signed, packaged application, so it waits on signing.
- **`.webm` needs the VP9 or AV1 Video Extension** from the Microsoft Store. A
  stock Windows has neither, and without one there is no still and no playback.
  The other six containers play on a stock Windows.
