> 本版本 GitHub Release 正文的中文版。

# Folio 0.5.0

**下载：**[zip](https://github.com/lulu-loopp/folio-terminal/releases/download/v0.5.0-preview/folio-0.5.0-windows-x64-unsigned.zip)（Windows 10 1809 及以上 / Windows 11，64 位）· [dmg](https://github.com/lulu-loopp/folio-terminal/releases/download/v0.5.0-preview/Folio-0.5.0-macos-arm64.dmg)（macOS 14 及以上，Apple 芯片）

**下载：** 上方 zip 与 dmg 即为完整下载，其余为校验和、发布声明、物料清单与源码。[English release note](https://github.com/lulu-loopp/folio-terminal/blob/v0.5.0-preview/docs/plans/release/release-note-v0.5.0-preview.md)

Folio 0.5.0 让 agent 有了自己的浏览器：在 Folio 窗格中工作的 agent 可以在旁边打开自己的浏览器窗格，与你自己的页面分开。一个 `folio mcp` 条目让 agent 可以使用 Folio 的窗格工具和浏览器工具；需要你许可的事，都在 agent 自己窗格的卡片上询问；在设置 ▸ Agent 中可以查看和撤销你给出的授权。邮件和日历账户现在可以在设置 ▸ 连接器中添加；agent 要到之后的 0.5 版本才能使用它们。

**Folio 0.4.10 和 0.4.11 可以在关于页中自行更新到此版本。**两者都用 Folio 自己的发布密钥校验它。

这个 Windows 版本与 0.4.10、0.4.11 一样没有签名；这对首次启动、Folio 0.4.7 和 0.4.6、「智能应用控制」、资源管理器右键菜单和杀毒软件有什么影响，见「已知问题」中关于未签名版本的各条。

## 亮点

- 在 Folio 窗格中运行的 agent 可以在自己的窗格旁打开自己的浏览器窗格，每个都用一个全新的档案，窗格关闭时档案随之删除。
- 一个 `folio mcp` 条目让 agent 可以使用 Folio 的窗格工具和浏览器工具；Folio 会主动提出把它加入 Claude Code 和 Codex。
- agent 请求需要你许可的操作时，请求显示在它自己窗格顶部的卡片上，卡片从不占用键盘。
- 网页可以在单独的浏览器档案中打开，有自己的登录状态和 cookie。
- 设置 ▸ Agent 列出你选过「始终允许」的每一项，按「撤销」立即终止。

## 变更

### 新增

- 网页现在可以在单独的浏览器档案中打开。网页窗格的 ⌄ 菜单中有「用浏览器档案打开 ▸」，它显示页面当前所在的档案，并列出 Folio、Blank、各个命名档案和「新建档案…」。命名档案有自己的登录状态和 cookie，与 Folio 的页面和其他档案都分开；同一命名档案上的两个页面共用它们。Blank 打开时未登录任何网站，窗格关闭时它的文件夹会被删除。
- 设置 > 连接器 >「浏览器档案」列出各个命名档案，每个都有「重命名…」「删除」和两个开关：「操作前询问」和「社交网站」；打开「社交网站」时，「操作前询问」会随之打开。档案还有页面或浏览器开着时不会被删除，它所在的行会说明这一点；不再有任何东西使用它之后，「删除」会移除档案及其文件夹。
- 在 Folio 窗格中运行的 agent 可以用 `folio browser open` 打开自己的浏览器窗格，并用 `folio browser list` 和 `folio browser close` 列出和关闭自己的浏览器窗格。窗格以一个全新的 Blank 档案在 agent 的窗格旁打开，键盘焦点留在原处。在 Windows 上，agent 还会得到该窗格的本地调试地址，Playwright 等工具可以借此操控它；这个地址不写入任何日志。macOS 上没有这种地址，agent 通过 Folio 的浏览器工具操控窗格。同时打开的 Blank 浏览器有数量上限；超过上限时，打开请求会被拒绝并说明原因，不会关闭任何其他窗格。
- 关闭 agent 的浏览器窗格会结束它的整个浏览器，包括 agent 通过它打开的窗口，并在一两秒内删除它的文件夹。这种窗格中的下载会被取消，抢先下载完成的文件会被删除。这种窗格不会被保存：重启后，它的位置显示为一个空的预览窗格。agent 的运行结束后，窗格保留为一个普通的空白页，没有调试地址，任何 agent 都无法再访问它。
- `folio mcp` 是一个 MCP 服务器，它把在 Folio 窗格中启动的 agent 连接到运行这个窗格的 Folio，让 agent 可以使用 Folio 的工具。在 Folio 之外启动的 agent 会看到服务器已连接，但没有任何工具。
- Claude Code 或 Codex 在窗格中启动、而它的配置中没有 Folio 的条目时，窗格的横条会询问「把 Folio 加入 Claude Code 的 MCP 服务器？」，并给出「添加」和「暂不」。「添加」把 Folio 的条目写入 `.claude.json` 或 `config.toml`，文件中的其他内容保持原样；选择「暂不」后，同一配置文件夹不会再被询问。卸载时只移除 Folio 的条目，列为「Claude Code 的 MCP 条目」和「Codex 的 MCP 条目」。
- agent 可以使用 Folio 的窗格工具。`pane_list` 列出 agent 所在标签页的窗格：每个窗格的类型、标题和文件夹，其中是否运行着 agent，以及哪一个是 agent 自己的窗格。`pane_read` 读取终端窗格中的文字，`recent_files` 列出该标签页提到过或打开过的文件。`pane_open` 在 agent 自己的窗格旁打开一个 shell、agent 或预览窗格，不移动键盘焦点，也不向其中输入任何内容；agent 打开的预览不会加入你的最近文件。其他标签页的窗格只有在你允许后才能访问。
- `pane_focus` 让 agent 把某个窗格显示出来，每次都会询问你。除此之外，agent 通过 Folio 的工具所做的任何事都不会移动键盘焦点，也不会把窗口提到最前面。
- agent 可以用 `card_ask` 向你提问。问题出现在 agent 自己窗格的顶部，以按钮列出最多四个选项，或者给出一行输入框，单击后即可输入，按 Enter 或「回答」发送。问题从不自行占用键盘；Esc 将它收起，「显示」将它重新显示；提问的 agent 结束后，问题随之消失。
- agent 请求需要你许可的操作时，它自己窗格顶部的横条会说明请求的内容，例如 Claude Code 请求读取「Work mail」，并给出「允许」「拒绝」和「始终允许」。如果是写入，⌄ 会展开将要执行的完整记录：目标、每一项值，以及 agent 用自己的话说明的理由。横条从不占用键盘：Esc 将它收起，「还有 n 个」是该 agent 其他正在等待的问题数。提问的 agent 结束后，问题显示「已不再询问」，不再作出任何回答。
- 「始终允许」记录在 `grants.json` 中，按 agent 程序、它的配置文件夹、访问的对象和访问的类型记录，因此同样的请求不会再次询问。社交网站，以及每次都要询问的请求（例如让某个窗格获得焦点），只提供「允许」和「拒绝」。agent 的配置文件夹不存在，或者在卡片等待期间被移除时，请求会被拒绝，也不记录任何内容。
- agent 可以对自己打开的浏览器窗格使用 Folio 的浏览器工具，对其他窗格则不能：`browser_open` 用一个 Blank 档案或你的某个命名档案打开浏览器窗格；`browser_list` 和 `browser_close` 列出和关闭这些窗格；`browser_navigate` 打开一个网址，页面加载完成后作答，无法打开时给出浏览器自己的说明；`browser_read` 读取页面的文字或其元素的大纲；`browser_screenshot` 给页面截图；`browser_act` 对上一次读取列出的元素执行单击、输入或选择；`browser_propose` 在执行操作前先询问你。你自己的网页，任何工具都无法访问。
- 命名档案只有在你于 agent 的卡片上允许之后才会为它打开，而且从不提供调试地址：agent 只能通过 Folio 的浏览器工具在其中操作，用的是你的登录身份。设置 > Agent >「已登录的档案一律允许」默认关闭，打开后，所有 agent 无需卡片即可打开命名档案。
- 在标记了「操作前询问」或「社交网站」的档案上，以及页面位于社交网站的任何命名档案上，`browser_act` 会被拒绝，agent 必须改用 `browser_propose`。Folio 自带一份常见社交和视频网站的列表，你可以在 settings.json 中编辑它。提议会在 agent 的窗格上弹出一张卡片，显示该操作、agent 的描述，以及一张标出该元素的页面截图；无论在哪个档案上，每次都会询问。按「允许」后，Folio 严格执行卡片上显示的操作；如果页面在此之后已经变化，则不执行任何操作，agent 需要重新提议。
- 浏览器操作只作用于 agent 上一次读取列出的元素，且只执行一次，前提是该元素仍在页面中、可见，并且仍是同一类元素，名称、链接和所属表单都没有变；单击之后页面如何响应，由页面自己决定。否则不执行任何操作，并告诉 agent 原因：页面已变化、元素不可见、元素被其他内容遮住，或者元素属于 Folio 不操作的类型，例如被要求像输入框那样提交的按钮，或者位于旋转、倾斜的框架中的元素。每个窗格同一时间只接受 agent 的一个导航：前一个还在进行时，新的会被拒绝；在此期间你在该窗格中发起的导航，会让 agent 的导航以「被打断」结束。
- 设置 > Agent 新增了几行。「Claude Code 的 MCP 条目」和「Codex 的 MCP 条目」在该 agent 的文件中添加或移除 Folio 的条目，并列出选过「暂不」的配置文件夹，每个旁边都有「添加」。「Agent 审批」说明添加 Folio 时 agent 不会就此询问，何时询问由 agent 自己的审批设置决定；下面显示 Codex 的审批模式。「已授权」把每一项「始终允许」按 agent 及其访问的对象列出，并附有「撤销」。「账户」会打开设置 > 连接器。
- 在设置 > Agent >「已授权」中按「撤销」，会立即终止该授权允许的一切：它为该 agent 打开的命名档案窗格会关闭，尚未执行的调用会被取消，已经发出的调用会以「已取消」报告给 agent，但其效果可能已经发生。
- 设置 > 连接器 >「邮件账户」可以用「添加账户…」添加邮件账户：填写名称、地址、用户名、收信 (IMAP) 和发信 (SMTP) 的 host:port（各自选择 TLS 或 STARTTLS），以及应用密码。密码显示为圆点，无法复制，只保存在系统的凭据存储中，从不写入 settings.json。「测试」会显示「已连接」「被拒绝」「无 TLS」或「无法连接」，「移除」会删除账户及其密码。agent 暂时还无法访问这些账户，之后的 0.5 版本会加入。
- 设置 > 连接器 >「日历」可以用日历的私密 ICS 地址添加日历，例如 Google 日历「iCal 格式的私密地址」或 Outlook 发布的日历。地址只保存在系统的凭据存储中；列表和日志中只显示它的主机名。「测试」会显示「可访问」「被拒绝」「不是日历」或「无法连接」。agent 暂时还无法访问这些日历，之后的 0.5 版本会加入。
- 卸载 Folio 时，每次都会从系统的凭据存储中移除连接器的密码和日历地址，列为「连接器凭据」，并说明已移除的应用密码在邮件服务商处仍然有效，直到你在那里撤销它。
- agent 每次调用 Folio 的工具，都会在 Folio 数据文件夹的 `agent-actions.log` 中留下一行，写明 agent、工具和结果，但从不记录参数；`diagnostics.log` 会提到一次这个文件。这一行无法写入时，调用会被拒绝，而不会在没有记录的情况下执行。日志分两个文件保留最新的 1 到 2 MiB，只有带 `--purge` 的卸载才会移除它。

### 变更

- Folio 保存 settings.json、keybindings.json、profiles.json 或 pins.json 时，如果发现文件已被改成无法读取的内容，现在会显示与读到这种文件时相同的提示，不再等到下次读取文件时才提示。
- 在 PowerShell、zsh 或 bash 中输入命令启动的 agent，现在按 Folio 的 shell 整合给每条命令的编号对应到启动它的那条命令，因此即使 agent 发出的消息比 shell 自己的标记先到或后到，也会归到正确的命令下。从一段对话分叉出的对话不再取代窗格恢复时接着的那段对话；`/clear` 和 `/resume` 仍会取代。
- 在 Windows 上，Folio 现在启动时会从自己的环境中去掉 `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS` 变量，因此在启动 Folio 的地方设置的值不再影响 Folio 的网页和预览页面，也绝不会在它们上面打开调试端口。

### 修复

- 在 Windows 上，关闭一个网页或预览窗格后，同一浏览器上的其他页面仍能得知浏览器已崩溃或 WebView2 更新已就绪，因此仍会照常恢复；以前，第一个关闭的窗格会让其他所有页面都收不到这些消息。

## 已知问题

- **Windows 上的 Folio 0.4.8 无法自行更新到此版本。**为 0.4.8 签名的证书在发布后被吊销，而 0.4.8 在更新前会校验自身的签名，因此卡片显示「更新未通过验证。」，Folio 没有做任何改动。请从本页下载 zip，解压覆盖原来的 Folio 文件夹，设置会保留。用 Scoop 安装的副本，运行 `scoop update folio` 即可。从 0.4.10 起，Folio 用自己的发布密钥校验更新，之后的版本又可以在关于页中更新。
- **这个 Windows 版本没有签名**，压缩包名称中的 `-unsigned` 即表示这一点。首次启动前，Windows 会发出警告：SmartScreen 显示「Windows 已保护你的电脑」，发布者显示为「未知发布者」；点击**更多信息** ▸ **仍要运行**即可通过。关于 ▸ 版本会注明这份 Folio 没有签名。本页的发布声明担保这些文件就是发布的文件（见安装说明）。
- **Windows 上的 Folio 0.4.7 和 0.4.6 也无法自行更新到此版本**：它们只接受已签名的压缩包，卡片显示「下载已停止。」，Folio 没有做任何改动。请按第一条的方法手动安装。
- **开启「智能应用控制」时**，Windows 不会启动此版本；请继续使用现有版本。
- **在 Windows 11 上，此版本无法把 Folio 加入资源管理器右键菜单的第一级**，因为 Windows 只注册已签名的包；早先版本加入的菜单项照常可用。
- **部分杀毒软件会拦截或移除新出现的未签名程序**；如遇此情况，请把 Folio 所在的文件夹加入该软件的信任列表。
- 从 0.4.6 更新仍使用 0.4.6 的更新器：在 macOS 上，更新收尾时手动打开 Folio，更新器可能把正常运行的 0.5.0 换回 0.4.6。
- macOS：首次自行更新时，macOS 会提示"已添加可在后台运行的软件"；该登录项是更新器的恢复入口，更新完成后自动移除。
- 0.4.8 之前用 Homebrew 安装的副本，这次更新请用 `brew upgrade`；之后即可在关于页中自行更新。
- Windows，从微软商店安装了 PowerShell 7 时：如果 Folio 恰在启动该 PowerShell 以了解其信息时被外部结束或崩溃，该 PowerShell 可能暂停并一直留在后台，直到在任务管理器中结束它。macOS：Folio 被强制退出或崩溃后，它为了解本机环境而启动的命令会自行运行结束，而不是被停止。
- macOS：窗口关闭而 Folio 继续运行时，Folio 仍会占用 CPU：随 Folio 启动的一项检查每 10 毫秒运行一次且不会停止，隐藏的窗口也一直在重绘。在 0.4.10 上测量时，只有一个空闲窗格，约占一个核心的 11%。计划在以后的版本中修复。
- agent 的浏览器操作只对它上一次读取列出的元素执行一次，前提是该元素仍在页面中、可见且没有变化；操作之后页面如何响应，由页面自己决定，不在 Folio 的保证之内。
- macOS：agent 的浏览器没有调试地址，Playwright 等工具无法操控它；agent 通过 Folio 的浏览器工具在其中操作。
- 在设置 ▸ 连接器中添加的邮件账户和日历，agent 暂时还无法访问，之后的 0.5 版本会加入。

<details>
<summary>安装说明（SmartScreen、Gatekeeper、校验和、发布声明）</summary>

### Windows

| 文件 | 说明 |
| --- | --- |
| `folio-0.5.0-windows-x64-unsigned.zip` | 十个归属文件，打包在一个文件夹中 — `sha256:<ZIP_SHA256>` |
| `folio-windows-x64.zip` | 同一份压缩包，名称在各版本间固定不变 — 同一个 `sha256` |
| `SHA256SUMS.txt` | 压缩包两个名称和物料清单的哈希，格式为 `sha256sum -c` 可读 |
| `folio-0.5.0.cdx.json` | CycloneDX 物料清单 |
| `RELEASE-STATEMENT.txt` | 发布声明：本页其余每个文件以及 zip 中每个文件的 SHA-256 和大小 |
| `RELEASE-STATEMENT.txt.sig` | 发布声明的 Ed25519 签名，用 Folio 自己的发布密钥签署 |

将 zip 解压到存放程序的位置，运行 `folio.exe`。没有安装程序；保持解压后的文件在同一个文件夹中，覆盖旧文件夹即可保留设置。需要 **Windows 10 1809 或更高版本，或 Windows 11，64 位**。网页预览需要 **WebView2 Runtime**，Windows 11 已自带，Windows 10 通常也有。

也可以用 [Scoop](https://scoop.sh)。Scoop 需要 git 才能添加 bucket，没有 git 时请先运行 `scoop install git`；否则第一行会提示 "Git is required for buckets"。

```powershell
scoop bucket add folio https://github.com/lulu-loopp/scoop-folio
scoop install folio
```

此版本的 `folio.exe` 和 `folio.msix` **没有签名**。首次运行时，SmartScreen 会弹出 **"Windows 已保护你的电脑"**，发布者显示为「未知发布者」：点击**更多信息** ▸ **仍要运行**即可通过。

文件是否就是发布的文件，由发布声明担保。发布声明用 Folio 自己的发布密钥签署，0.4.10 及以后的 Folio 都用这把密钥校验更新；声明列出本页其余每个文件以及 zip 中每个文件的哈希。用普通的 OpenSSL 校验的方法和公钥见 [RELEASING.md](https://github.com/lulu-loopp/folio-terminal/blob/v0.5.0-preview/docs/RELEASING.md#the-release-statement)。

校验下载文件，将 zip 和 `SHA256SUMS.txt` 放在同一个文件夹中：

```powershell
Get-FileHash folio-0.5.0-windows-x64-unsigned.zip -Algorithm SHA256
```

或者在有 `sha256sum` 的环境——Git Bash、WSL、Linux：

```sh
sha256sum -c SHA256SUMS.txt
```

### macOS

| 文件 | 说明 |
| --- | --- |
| `Folio-0.5.0-macos-arm64.dmg` | 应用程序，已签名并经过 Apple 公证 — `sha256:<DMG_SHA256>` |
| `Folio-macos-arm64.dmg` | 同一个磁盘映像，名称在各版本间固定不变 — 同一个 `sha256` |
| `SHA256SUMS-macos.txt` | 磁盘映像两个名称的哈希，格式为 `shasum -c` 可读 |

打开磁盘映像，将 **Folio** 拖入"应用程序"文件夹。需要 **Apple 芯片 Mac，运行 macOS 14 或更高版本**；此预览版没有 Intel 构建。也可以用 [Homebrew](https://brew.sh)：

```sh
brew trust lulu-loopp/folio
brew install --cask lulu-loopp/folio/folio
```

（第一行用于 Homebrew 7 及以后的版本：第三方 tap 须先信任才会加载；旧版 Homebrew 没有这条命令，也不需要它。）

磁盘映像及其中的应用程序使用 Developer ID 签名，并经过 Apple 公证。首次打开时会弹出一个面板显示开发者名称，面板中有**打开**按钮；如果打开时没有出现**打开**选项，右键点击应用程序并选择**打开**，只需确认一次。如果弹出的面板提示无法验证开发者，或提示应用程序已损坏无法打开，说明下载到的内容与发布的不一致——对照校验和文件检查，并从发布页重新下载。

校验下载文件，将磁盘映像和 `SHA256SUMS-macos.txt` 放在同一个文件夹中：

```sh
shasum -c SHA256SUMS-macos.txt
```

**Folio 没有遥测、没有数据分析、没有崩溃上报。**连接网络的只有三项：在网页窗格或浏览器窗格中打开的页面，无论由你还是由 agent 打开；更新检查及其下载；以及对连接器账户按「测试」，它会连接你填写的邮件服务器或日历地址。设置 ▸ 关于 ▸ **自动检查** 可关闭每日检查；关闭后按其上方「版本」一行中的**检查**仍然可以查询。

</details>

完整列表见 [CHANGELOG.md](https://github.com/lulu-loopp/folio-terminal/blob/v0.5.0-preview/CHANGELOG.md#050-preview--2026-12-07) · [v0.4.11-preview…v0.5.0-preview](https://github.com/lulu-loopp/folio-terminal/compare/v0.4.11-preview...v0.5.0-preview)
