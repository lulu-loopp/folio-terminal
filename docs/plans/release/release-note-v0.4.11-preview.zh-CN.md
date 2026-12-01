> 本版本 GitHub Release 正文的中文版。

# Folio 0.4.11

<!--U-->**下载：**[zip](https://github.com/lulu-loopp/folio-terminal/releases/download/v0.4.11-preview/folio-0.4.11-windows-x64-unsigned.zip)（Windows 10 1809 及以上 / Windows 11，64 位）· [dmg](https://github.com/lulu-loopp/folio-terminal/releases/download/v0.4.11-preview/Folio-0.4.11-macos-arm64.dmg)（macOS 14 及以上，Apple 芯片）

<!--S-->**下载：**[zip](https://github.com/lulu-loopp/folio-terminal/releases/download/v0.4.11-preview/folio-0.4.11-windows-x64.zip)（Windows 10 1809 及以上 / Windows 11，64 位）· [dmg](https://github.com/lulu-loopp/folio-terminal/releases/download/v0.4.11-preview/Folio-0.4.11-macos-arm64.dmg)（macOS 14 及以上，Apple 芯片）

**下载：** 上方 zip 与 dmg 即为完整下载，其余为校验和、发布声明、物料清单与源码。[English release note](https://github.com/lulu-loopp/folio-terminal/blob/v0.4.11-preview/docs/plans/release/release-note-v0.4.11-preview.md)

**Folio 0.4.10 可以在关于页中自行更新到此版本。**这是第一个由 Folio 用自己的发布密钥校验的更新，Windows 和 macOS 上都是如此。

<!--U-->这个 Windows 版本与 0.4.10 一样没有签名；这对 0.4.10 之前的版本和首次启动有什么影响，见「已知问题」的前两条。

## 亮点

- Folio 0.4.10 在关于页中自行更新到此版本，并用 Folio 自己的发布密钥校验它。
- 手动启动的 agent，或手动切换到另一段对话的 agent，即使第一个回合还没有结束，重启后也会恢复。
- 在 macOS 上，Cmd+H 隐藏 Folio；Folio 继续运行时关闭全屏的窗口，不再留下空白的全屏空间。
- 在 macOS 上，Homebrew 的 zap 卸载会移除更新在应用旁留下的文件夹。
- 在 Windows 上，启动卸载程序的程序会等待它结束时，卸载可以完成；无法完成时不做任何更改，并说明该怎样运行它。

## 变更

### 变更

- 安装说明现在写明 Scoop 添加 Folio 的 bucket 需要 git，没有 git 时先运行 `scoop install git`。
- 视频控制条上的倍速按钮改为点开一个列表，列出 0.5× 到 2× 六档速度，并标出当前一档。在按钮上滚动鼠标滚轮或按 Shift+, / Shift+. 可以慢一档或快一档，按 Shift+0 回到 1×。

### 修复

- 在 macOS 上，Cmd+H 隐藏 Folio，Option+Cmd+H 隐藏其他应用；Folio 菜单中的「隐藏 Folio」和「隐藏其他」现在标出了这两个快捷键。
- 设置页面列表中「关于」旁的更新标记现在位于该项右端附近，不再压在高亮底色的圆角上。设置 ▸ 关于 ▸ 版本中的「改了什么」链接在指针悬停时显示下划线；键盘焦点框是贴合文字的小框。
- 在 macOS 上使用 Homebrew 7.0.10 及以后版本时，`brew uninstall --zap folio` 现在也会移除更新在应用旁留下的隐藏文件夹 `.Folio.app.folio-update`；以前，该文件夹会留在应用原来的位置旁。
- 更新在准备就绪前停止时，`diagnostics.log` 现在会用一行说明原因，指出让它停止的检查，例如新版本的代码签名；以前，多数情况下只有卡片显示更新已停止。
- 更新到这一版并确认保留之后，手动启动或用 `/resume` 重新进入的 agent 会立即被记录，因此即使第一个回合还没有结束，重启后也能恢复；Codex 会询问一次是否允许 Folio 新增的 hook。
- 在 Windows 上，由另一个程序启动、且该程序会把它启动的进程留在身边不放（例如 PowerShell 的 `Start-Process -Wait`）时，`uninstall.cmd` 现在也会移除 Folio 的程序文件；以前，它移除了 agent 的 hook、PowerShell 配置文件中的那一行和登录启动项后就停下，程序文件留在原处。如果程序文件无法在该程序之后移除，卸载程序现在不做任何更改，并提示从文件资源管理器或从开始菜单打开的控制台窗口运行 `uninstall.cmd`。
- 在 macOS 上，开启「关闭后继续运行」时关闭全屏的窗口，现在会先退出全屏再隐藏窗口；以前会留下一个空白的黑色全屏空间。
- 在 macOS 上，窗口关闭而 Folio 继续运行时，shell 和 agent 连续 10 秒没有任何输出后，macOS 现在可以用 App 小憩为 Folio 降低速度；以前，只要还有命令在运行，即使它没有任何输出，Folio 也会一直全速运行。
- 在 macOS 上，窗口关闭而 Folio 继续运行时，若你已切换到其他应用，agent 结束一个回合后程序坞图标现在会跳动，与设置 ▸ Agent ▸「回合结束提醒」所述一致，不再显示桌面通知；单击程序坞图标会重新显示窗口，并停在该 agent 的窗格上。若 Folio 仍是最前面的应用，则照旧显示通知。

## 已知问题

- **Windows 上的 Folio 0.4.8 无法自行更新到此版本。**为 0.4.8 签名的证书在发布后被吊销，而 0.4.8 在更新前会校验自身的签名，因此卡片显示「更新未通过验证。」，Folio 没有做任何改动。请从本页下载 zip，解压覆盖原来的 Folio 文件夹，设置会保留。用 Scoop 安装的副本，运行 `scoop update folio` 即可。从 0.4.10 起，Folio 用自己的发布密钥校验更新，之后的版本又可以在关于页中更新。
- <!--U-->**这个 Windows 版本没有签名**，压缩包名称中的 `-unsigned` 即表示这一点。首次启动前，Windows 会发出警告：SmartScreen 显示「Windows 已保护你的电脑」，发布者显示为「未知发布者」；点击**更多信息** ▸ **仍要运行**即可通过。关于 ▸ 版本会注明这份 Folio 没有签名。本页的发布声明担保这些文件就是发布的文件（见安装说明）。
- <!--U-->**Windows 上的 Folio 0.4.7 和 0.4.6 也无法自行更新到此版本**：它们只接受已签名的压缩包，卡片显示「下载已停止。」，Folio 没有做任何改动。请按第一条的方法手动安装。
- <!--S-->**Windows 上的 Folio 0.4.7 和 0.4.6 也无法自行更新到此版本**：它们只接受与自己签名方式相同的压缩包。Folio 没有做任何改动；请按第一条的方法手动安装。
- <!--U-->**开启「智能应用控制」时**，Windows 不会启动此版本；请继续使用现有版本。
- <!--S-->**开启「智能应用控制」时**，Windows 会检查 Folio 的更新器安装的每个程序；如果它阻止新版本启动，Folio 会换回之前的版本，并显示「已恢复旧版。」
- <!--U-->**在 Windows 11 上，此版本无法把 Folio 加入资源管理器右键菜单的第一级**，因为 Windows 只注册已签名的包；早先版本加入的菜单项照常可用。
- <!--U-->**部分杀毒软件会拦截或移除新出现的未签名程序**；如遇此情况，请把 Folio 所在的文件夹加入该软件的信任列表。
- 从 0.4.6 更新仍使用 0.4.6 的更新器：在 macOS 上，更新收尾时手动打开 Folio，更新器可能把正常运行的 0.4.11 换回 0.4.6。
- macOS：首次自行更新时，macOS 会提示"已添加可在后台运行的软件"；该登录项是更新器的恢复入口，更新完成后自动移除。
- 0.4.8 之前用 Homebrew 安装的副本，这次更新请用 `brew upgrade`；之后即可在关于页中自行更新。
- Windows，从微软商店安装了 PowerShell 7 时：如果 Folio 恰在启动该 PowerShell 以了解其信息时被外部结束或崩溃，该 PowerShell 可能暂停并一直留在后台，直到在任务管理器中结束它。macOS：Folio 被强制退出或崩溃后，它为了解本机环境而启动的命令会自行运行结束，而不是被停止。

<details>
<summary>安装说明（SmartScreen、Gatekeeper、校验和、发布声明）</summary>

### Windows

| 文件 | 说明 |
| --- | --- |
| <!--U-->`folio-0.4.11-windows-x64-unsigned.zip` | 十个归属文件，打包在一个文件夹中 — `sha256:<ZIP_SHA256>` |
| <!--S-->`folio-0.4.11-windows-x64.zip` | 十个归属文件，打包在一个文件夹中 — `sha256:<ZIP_SHA256>` |
| `folio-windows-x64.zip` | 同一份压缩包，名称在各版本间固定不变 — 同一个 `sha256` |
| `SHA256SUMS.txt` | 压缩包两个名称和物料清单的哈希，格式为 `sha256sum -c` 可读 |
| `folio-0.4.11.cdx.json` | CycloneDX 物料清单 |
| `RELEASE-STATEMENT.txt` | 发布声明：本页其余每个文件以及 zip 中每个文件的 SHA-256 和大小 |
| `RELEASE-STATEMENT.txt.sig` | 发布声明的 Ed25519 签名，用 Folio 自己的发布密钥签署 |

将 zip 解压到存放程序的位置，运行 `folio.exe`。没有安装程序；保持解压后的文件在同一个文件夹中，覆盖旧文件夹即可保留设置。需要 **Windows 10 1809 或更高版本，或 Windows 11，64 位**。网页预览需要 **WebView2 Runtime**，Windows 11 已自带，Windows 10 通常也有。

也可以用 [Scoop](https://scoop.sh)。Scoop 需要 git 才能添加 bucket，没有 git 时请先运行 `scoop install git`；否则第一行会提示 "Git is required for buckets"。

```powershell
scoop bucket add folio https://github.com/lulu-loopp/scoop-folio
scoop install folio
```

<!--U-->此版本的 `folio.exe` 和 `folio.msix` **没有签名**。首次运行时，SmartScreen 会弹出 **"Windows 已保护你的电脑"**，发布者显示为「未知发布者」：点击**更多信息** ▸ **仍要运行**即可通过。

<!--S-->`folio.exe` 和 `folio.msix` 由 **<SIGNER>** 签名，但签名不等于信誉，首次运行时 SmartScreen 仍可能弹出 **"Windows 已保护你的电脑"**：点击**更多信息**会显示发布者为 **<SIGNER>**，再点击**仍要运行**即可通过。

文件是否就是发布的文件，由发布声明担保。发布声明用 Folio 自己的发布密钥签署，0.4.10 及以后的 Folio 都用这把密钥校验更新；声明列出本页其余每个文件以及 zip 中每个文件的哈希。用普通的 OpenSSL 校验的方法和公钥见 [RELEASING.md](https://github.com/lulu-loopp/folio-terminal/blob/v0.4.11-preview/docs/RELEASING.md#the-release-statement)。

校验下载文件，将 zip 和 `SHA256SUMS.txt` 放在同一个文件夹中：

<!--U-->
```powershell
Get-FileHash folio-0.4.11-windows-x64-unsigned.zip -Algorithm SHA256
```

<!--S-->
```powershell
Get-FileHash folio-0.4.11-windows-x64.zip -Algorithm SHA256
```

或者在有 `sha256sum` 的环境——Git Bash、WSL、Linux：

```sh
sha256sum -c SHA256SUMS.txt
```

### macOS

| 文件 | 说明 |
| --- | --- |
| `Folio-0.4.11-macos-arm64.dmg` | 应用程序，已签名并经过 Apple 公证 — `sha256:<DMG_SHA256>` |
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

**Folio 没有遥测、没有数据分析、没有崩溃上报。**连接网络的操作只有两项：在网页预览中打开的页面，以及更新检查及其下载。设置 ▸ 关于 ▸ **自动检查** 可关闭每日检查；关闭后按其上方「版本」一行中的**检查**仍然可以查询。

</details>

完整列表见 [CHANGELOG.md](https://github.com/lulu-loopp/folio-terminal/blob/v0.4.11-preview/CHANGELOG.md#0411-preview--<DATE>) · [v0.4.10-preview…v0.4.11-preview](https://github.com/lulu-loopp/folio-terminal/compare/v0.4.10-preview...v0.4.11-preview)
