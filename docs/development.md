# WinOrdo 开发指南

[项目首页](../README.md) · [前端样式](#修改前端样式与动效) · [自动构建与发布](#自动构建与发布) · [测量](#测量) · [工程与许可](#工程与许可)

## 从源码构建

Linux 构建环境、命令行和窗口测试见 [Linux 指南](linux.md#从源码构建)。以下 Windows 构建步骤使用 Windows x64、Rust 1.100 或更高版本的稳定工具链、Cargo、rustfmt 和 Clippy。常规 MSVC 环境需 Visual Studio Build Tools 的“使用 C++ 的桌面开发”和 Windows SDK，包含资源编译器和 `fxc.exe`。也可用 x86_64-pc-windows-gnu 工具链，配套 x64 MinGW-w64 的 GCC 和 windres。SQLite 由 rusqlite 编译并链接。

在项目根目录打开 PowerShell。先确认环境并按锁文件获取当前平台依赖。第一次获取依赖需要访问 Cargo 仓库。

```powershell
rustc -V
cargo -V
cargo fetch --locked --target ((rustc -vV | Select-String '^host: (.*)$').Matches[0].Groups[1].Value.Trim())
```

如果没有 `fxc.exe`，在同一 PowerShell 会话中先运行以下可选脚本。它从 Cargo 元数据定位锁定的 GPUI 渲染器，用 Windows 自带的 D3DCompiler_47 编译 HLSL，并为当前会话设置 `GPUI_SHADERS_DIR`。已有 SDK 着色器编译器时可跳过。

```powershell
.\scripts\prepare-shaders.ps1
```

构建、测试和运行本地版本。按系统策略允许的方式运行本地脚本即可，不需要改变系统执行策略。若自定义了 `CARGO_TARGET_DIR`，请相应更换下方的输出路径。

```powershell
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo clippy --locked --all-targets --all-features -- -D warnings
cargo test --locked
cargo build --locked
.\target\debug\winordo.exe
cargo build --release --locked
.\target\release\winordo.exe
```

缓存完整后可为 Cargo 命令添加 `--offline`。运行程序无需 Rust 和构建工具。Windows 测试会读取本机 SCM、调度器、事件和进程数据，并在内存中调用调度器解析 XML。快捷方式测试会在临时目录创建并删除指向测试进程的快捷方式，核实目标路径、进程匹配和文件内容。闪窗测试只观察测试进程自己的短时窗口。写入与恢复测试使用内存后端和临时数据库，测试不会更改实际服务或注册、删除任务。

## 修改前端样式与动效

界面由 Rust 和 GPUI 原生绘制。[theme.css](../frontend/theme.css) 集中定义样式。开发时只需修改已有的 CSS 自定义属性。

- 在 `:root` 调整字体、行高、按钮和状态标签尺寸。调整 `--control-height` 后，底栏会为按钮和边框预留空间。快速跳转的行高和可见区域高度都跟随 `--quick-row-height`。
- 窗口宽度低于 `--nav-stacked-below` 时，Windows 主导航的九个入口等宽排列，图标在上，文字在下。低于 `--compact-below` 时，页面采用紧凑布局。英文界面使用带 `-en` 的变量。窗口高度低于 `--short-below` 时减小页面间距。
- 浅色和深色主题各自使用 `--tint-strength` 和 `--highlight-strength` 调整选中与高亮背景。导航标记按移动距离计算时长，范围由 `--nav-travel-min-time` 与 `--nav-travel-max-time` 决定。
- `:root` 中的 `--badge-strength` 控制状态标签底色的不透明度。生成样式时，脚本会在两种主题和每种强调色下，把标签底色分别叠加到普通、悬停和选中行的背景上。只要标签文字与叠色后背景的对比度低于 4.5∶1，生成就会失败。鼠标悬停在日历选中日期时，运行次数通常用 `--muted` 显示，当天有失败记录时改用 `--bad`，生成器会校验两种文字颜色与按 `--highlight-strength` 混合的底色之间的对比度均不低于 4.5∶1。

[design.ts](../frontend/design.ts) 读取约定的属性，检查单位、尺寸关系、字号层级和文字对比度，计算配色并为缓动曲线生成采样点。[build.js](../frontend/build.js) 把结果写入 [generated.rs](../frontend/generated.rs)，由 [原生界面](../src/ui/design.rs) 在编译时引入。新增属性时需要在 TypeScript 中声明、校验，并在 Rust 组件中使用。

普通 Cargo 构建直接使用仓库里的生成文件。修改前端时准备 Node.js 24 和 npm，在仓库根目录执行下列命令。脚本通过 [Node.js 的 TypeScript 支持](https://nodejs.org/api/typescript.html) 读取类型可擦除的源码。

```powershell
npm.cmd --prefix frontend ci --ignore-scripts --no-audit --no-fund
npm.cmd --prefix frontend run build
npm.cmd --prefix frontend test
cargo build --locked
.\target\debug\winordo.exe
```

连续调试样式时，在单独的终端运行以下命令，按 Ctrl+C 结束。

```powershell
npm.cmd --prefix frontend run watch
```

[监听脚本](../frontend/watch.js) 启动时生成一次样式，保存 `theme.css`、`design.ts`、`build.js` 或 [publish.js](../frontend/publish.js) 后自动重新生成。内容相同时保留文件时间戳。在 Windows 上，若 `generated.rs` 暂时被占用，脚本会对最后的文件替换操作最多重试 5 次。生成失败时保留上次成功的文件，下次保存时再试。**生成成功后，需重新编译并启动应用才能看到变化。**

在 WSL 中把 `npm.cmd` 换成 `npm`。提交前运行前端测试，确认类型、布局、配色、动效、监听和生成文件检查通过，并将变化的 `frontend/generated.rs` 一并提交。程序运行时无需 Node.js 或联网下载字体。界面优先使用 Segoe UI，中文回退到 Microsoft YaHei UI，表格数字使用等宽数字特性。

## 自动构建与发布

[Desktop CI and Release](../.github/workflows/windows.yml) 在提交到 `main` 和向 `main` 提交 PR 时检查样式、版本信息、格式、Clippy 和两个平台的 Rust 测试。Windows 使用 x64 MSVC 工具链，Linux 使用 Ubuntu 24.04 x86-64 和 GNU 工具链，两端均固定 Rust 1.100.1。

1. 发布前同步更新 `Cargo.toml`、`Cargo.lock`、`assets/winordo.rc`、`docs/quickstart.txt`、[Linux 指南](linux.md)、中英文 README 的版本号和下载链接。在 `docs/releases/vX.Y.Z.md` 记录本次变化。更新依赖时检查[补充许可](../assets/LICENSE-SUPPLEMENT)。
2. 在 [Actions](https://github.com/LingYiCode/WinOrdo/actions/workflows/windows.yml) 选择 **Run workflow** 和 `main`，将版本标签留空。测试包在运行页面的 Artifacts 区域保留 14 天。此模式不会创建标签或修改 Release。
3. 下载两份测试产物，分别核对校验清单。Windows 产物含安装程序、便携 ZIP 和 `SHA256SUMS.txt`。Linux 产物含 DEB、便携 tar.gz、对应源码和 `SHA256SUMS-linux.txt`。
4. 正式发布新版本时，在 `main` 手动运行并填写与项目版本一致的新标签，或推送相应的 `vX.Y.Z` 标签。两端打包和测试通过后，发布任务会核对文件名、校验值和 Linux 源码提交号，再创建包含七个文件的 Release。手动发布遇到现有标签会停止。

Windows 打包任务在临时环境中安装、重装和卸载，逐个比对安装目录与便携包中的文件，并检查模拟用户数据能否保留。Linux 在 Xvfb 中测试搜索和确认操作，模拟命令只写入临时日志。打包检查会比对两份程序、版本、许可、源码和校验值，再让 APT 模拟解析安装依赖。

手动打包或推送版本标签时，[普通账户安装测试](../tests/installer-user.ps1)只在本仓库的 GitHub 托管 Windows 虚拟机上运行。它检查安装程序和主程序的清单均为 `asInvoker`、`uiAccess=false`，随后在临时标准账户下验证受保护目录被拒绝、默认目录安装、当前用户卸载项、原位升级及卸载后的数据保留。测试结束后清理临时账户。不要在开发机上创建测试账户。

v0.2.5 保留原有 Windows 资产和 Git 标签。Linux 补充包使用独立的源码压缩包和校验清单，具体提交号见其 `README.txt`。从标签页面获取 Linux 源码时请选文件名包含 `linux-source` 的附件。

也可以在本地完成上面的 Windows Release 构建后运行以下命令。以下命令只打包便携版。自定义 Cargo 输出路径时，第二条命令的 `-Executable` 应指向实际的程序文件。

```powershell
.\scripts\package.ps1
.\tests\package.ps1 -Executable .\target\release\winordo.exe
```

[打包脚本](../scripts/package.ps1) 只收录程序、使用说明和许可材料，输出到 `target/packages`。[校验脚本](../tests/package.ps1) 核对 SHA-256、归档文件清单、程序和许可内容。

同时生成安装版需要 [Inno Setup](https://jrsoftware.org/isinfo.php) 6.7.1，放在默认安装目录或将 `ISCC.exe` 加入 PATH。也可以在第一条命令中通过 `-Iscc` 指定编译器路径。安装包使用与便携包相同的程序、说明和许可文件，沿用先前的安装标识，按用户安装。安装程序的发布者字段为 `LingYi`。当前流水线没有配置 Authenticode 代码签名证书。

```powershell
.\scripts\package.ps1 -WithInstaller
.\tests\package.ps1 -Executable .\target\release\winordo.exe -WithInstaller
```

## 应用图标

标题栏与引导使用内嵌的 [PNG](../assets/winordo.png)，资源管理器和任务栏使用多尺寸 [ICO](../assets/winordo.ico)。两份资源都已随源码提供。[图标生成脚本](../scripts/prepare-icon.ps1)接受边长至少 256 像素的正方形 PNG。

Windows `main` 的[原生导航模块](../src/ui/navigation.rs)在编译时内嵌 [`assets/navigation/`](../assets/navigation/) 下的 16 组 SVG，分别用于 9 个主导航入口、搜索和 6 个设置分类。每组包含常规和填充两种图标。已发布的 Windows v0.2.5 沿用早期的 Fluent 图标，仓库和发行包继续保留其许可。

## 测量

以下命令在本机测量搜索、窗口和空闲指标。窗口回归按 `main` 的界面和快捷键编写，请使用当前源码构建的程序。已发布的 Windows v0.2.5 包没有“关于”等测试入口。测试需要可交互的 Windows 桌面。脚本将指定的程序复制到独立临时目录，启动不抢焦点的窗口，只向所启动的进程发送测试消息。退出后清除临时目录。请勿操作、最小化或关闭测试窗口。

```powershell
cargo run --release --locked --example search
.\scripts\measure.ps1 -Exe .\target\release\winordo.exe -Seconds 15
.\scripts\measure.ps1 -Exe .\target\release\winordo.exe -Seconds 15 -FirstRun
.\scripts\measure.ps1 -Exe .\target\release\winordo.exe -Seconds 190
.\tests\search-window.ps1 -Exe .\target\release\winordo.exe -Rounds 20
.\tests\search-window.ps1 -Exe .\target\release\winordo.exe -CheckShortcuts
.\tests\search-window.ps1 -Exe .\target\release\winordo.exe -CheckSettings
.\tests\search-window.ps1 -Exe .\target\release\winordo.exe -CheckPrivileges
.\tests\search-window.ps1 -Exe .\target\release\winordo.exe -CheckCpu
```

- [匹配基准](../examples/search.rs)报告本机清单及重复扩展的万条数据的匹配耗时，另测快速跳转高亮和活动索引。计时不含加载、按键和绘制。
- [窗口测量](../scripts/measure.ps1)只在内存中观察应用窗口的像素，估算首次出现内容的时间。默认跳过引导，`-FirstRun` 测新用户看到的引导页。等待 5 秒后测工作集、私有提交和按逻辑处理器数归一化的 CPU。190 秒测量另比较起止各 15 秒的平均工作集，覆盖资源历史轮换。脚本不会清空系统缓存或修改系统设置。
- [窗口回归](../tests/search-window.ps1)检查首次跳过、前后切换、偏好保存、完成和重播，然后重启并在 `windows` 和 `windows~` 之间切换，验证退格、Esc 和列表刷新。耗时包含消息投递与 `PrintWindow` 观测开销。若清单没有匹配 Windows 的条目或未及时读完，测试会失败。
- 单独运行 `-CheckPrivileges` 验证管理员启动默认关闭、跳过引导丢弃选择、明确完成后才保存、在“权限与数据”中关闭后撤销偏好。窗口回归只为测试子进程指定临时 `LOCALAPPDATA`。测试带有 `--no-activate`，只验证偏好和界面，不会弹出系统授权框。
- 单独运行 `-CheckShortcuts`。脚本将中文浅色测试窗口调整为 880 × 590。程序读取本机清单，偏好仅写入临时目录的 `winordo-data`，不会修改实际服务、任务或用户配置。
  - 在快速跳转中用 `Tab` 和 `Page Down` 移动后仍可输入，按 `Esc` 返回概览。`QuickFocus` 检查在服务页按 `Esc` 或点击空白处取消后，焦点回到快速跳转按钮，按 `Enter` 可重新打开。
  - `QuickSpace` 用 `Tab` 选中“服务”，验证空格已输入且 `Enter` 仍打开服务页。`SamePageFilter` 输入 `network`，检查再次点击当前“服务”标签或通过快速跳转重选该页时，搜索词均保留。
  - 日历用方向键选日、`Page Up` 翻月、`Home` 回到今天。
  - `EditorFocus` 检查按 `Esc` 后焦点回到“新建任务”。按 `Enter` 重开表单，再点击“取消”，全程不预览或提交任务。
  - `GuideKeyboard` 按 `F1` 重播引导，用键盘切换到英文和深色主题，启用减少动效与紧凑列表。脚本核对临时配置并验证 `Esc` 可退出。
- `-CheckCpu` 在 880 × 590 的测试窗口切换整机与服务进程 CPU，比较暂停、切换筛选和等待新样本前后的指标区，检查返回实时、Esc 取消及再次打开排行。输出的 `CountdownProcessCpuPercent` 是倒计时内约 2.1 秒的测试进程 CPU 使用率，已按逻辑处理器数归一化。需要单处理器组、支持浅色主题的交互桌面。
- `-CheckSettings` 在 880 × 590 窗口中打开再关闭“自动检查更新”，核对临时配置。它还检查按住 `Enter` 不误触动效预览、单按可切换，以及方向键调整、强调色预览、列表字号和配置只读时的回退。刷新检查会实际等待计时器，验证 `F5` 重置倒计时、自动刷新、手动模式取消定时、立即刷新和退出引导后返回原分类。

在独立目录构建 `main` 源码的诊断版，单独运行 `-CheckCompact` 检查小屏布局。只有启用 `frame-metrics` 且同时传入 `--no-activate --compact-test` 的测试进程会放宽窗口最小尺寸。脚本自动传入这两个参数，不改变系统缩放。常规构建和已发布的 v0.2.5 均不支持此模式。

```powershell
cargo build --release --locked --features frame-metrics --target-dir target\metrics
.\tests\search-window.ps1 -Exe .\target\metrics\release\winordo.exe -CheckCompact
```

测试使用中文、浅色和减少动效，关闭自动更新检查。以下尺寸均为客户区逻辑像素。脚本比较窗口内局部像素，不打开外链。

- 在 **805 × 396** 下，用 `Tab` 检查概览的“查看历史”按钮能否随焦点滚入视口。设置左栏应能同时显示六个分类。用 `End`、`↑`、`Home` 切换分类，在“关于”“权限与数据”“快捷键”“外观与语言”中逐一用 `Page Down`、`Page Up` 往返翻页，并检查“快捷键”标题固定。
- 缩至 **805 × 370** 后，按 `End` 选中“关于”，用滚轮将它滚出左栏，再按 `Tab` 返回，检查焦点框重新可见且不被滚动条遮挡。
- 恢复 **805 × 396** 后，在“本版更新”中用 `Page Down`、`Home` 翻页和回到首段，检查 `Esc` 关闭后焦点回到原按钮，按住 `Esc` 后仍能用 `Enter` 重开。用 `Tab` 检查六个项目链接和页脚版本入口。快速跳转到 `Components` 后应能向上翻页，定位 `Dark` 和 `Compact rows` 时原设置应保持不变。最后用 `F1` 检查引导中的主题、动效焦点及滚动条留白。

以下命令复用诊断版测量 GPUI 绘制和转场。测试程序只有在脚本设置 `WINORDO_FRAME_METRICS=1` 时才在临时目录生成统计文件。后台测试窗口在此模式下解除 GPUI 对非活动窗口的 30 Hz 限制，保留系统低电量及温度限制。

```powershell
.\tests\search-window.ps1 -Exe .\target\metrics\release\winordo.exe -SkipGuide -MeasureFrames -Rounds 48
.\tests\search-window.ps1 -Exe .\target\metrics\release\winordo.exe -MeasureNavigation -Rounds 4
.\tests\search-window.ps1 -Exe .\target\metrics\release\winordo.exe -MeasureNavigation -ReducedMotion -Rounds 2
.\tests\search-window.ps1 -Exe .\target\metrics\release\winordo.exe -MeasureSettings -Rounds 3
.\tests\search-window.ps1 -Exe .\target\metrics\release\winordo.exe -MeasureSettings -ReducedMotion -Rounds 2
.\tests\search-window.ps1 -Exe .\target\metrics\release\winordo.exe -MeasureInteractions -Rounds 4
.\tests\search-window.ps1 -Exe .\target\metrics\release\winordo.exe -MeasureInteractions -ReducedMotion -Rounds 2
```

`-MeasureSettings` 每轮先用鼠标点击，再用上下方向键往返六个设置分类，各切换 10 次。`Settings` 记录鼠标切换，启用 `-ReducedMotion` 时每次应在首帧完成。`SettingsKeys` 记录键盘切换，无论是否减少动效，每次都应在首帧完成，`IntermediateFrames` 应为 0。

使用 `-MeasureInteractions` 时需要至少 880 × 580 个逻辑像素和一项可读的服务依赖。测试仅在内存中定位窗口内蓝色根节点，并在相同位置反复点击分支按钮。统计结果的 `Guide` 和 `Branches` 分别列出完成次数、中间帧数以及连续帧的间隔。

## 工程与许可

- [Linux 界面和命令行](../src/linux_app) 共用 [systemd 适配器](../src/linux)。[窗口测试](../tests/linux-window.sh) 在独立显示环境中使用[模拟命令](../tests/fixtures/systemctl)。
- [src/native](../src/native) 封装 SCM、任务计划程序 COM、事件日志、文件信息、服务宿主采样和短时窗口观察。Tokio 工作线程执行系统访问，窗口观察使用独立消息循环。
- [src/ui](../src/ui) 提供 GPUI 页面与虚拟列表。[interaction.rs](../src/interaction.rs) 处理引导、浏览记录和快速跳转。[dependency.rs](../src/dependency.rs) 负责分层布局和路径查找。
- [usage.rs](../src/usage.rs) 维护进程采样历史。[investigation.rs](../src/investigation.rs) 关联窗口、日志和任务实例。[analysis.rs](../src/analysis.rs) 实现日历、依赖与排查规则。
- [updates.rs](../src/updates.rs) 比较正式版号并安排检查时间。[WinHTTP 适配器](../src/native/updates.rs) 向本仓库的 `releases/latest` 发送 HTTPS HEAD 请求，只读取响应状态和跳转地址。连接中断时最多重试一次。默认测试不联网，[更新测试](../tests/updates.rs)中的 GitHub 实测需要单独运行。
- [changes.rs](../src/changes.rs) 管理操作计划、确认与回读。[store.rs](../src/store.rs) 管理备份和历史。[tests](../tests) 覆盖分析、配置安全、XML 往返和只读 Windows 集成。

WinOrdo 项目代码使用 [GNU Affero General Public License v3.0](../LICENSE)（`AGPL-3.0-only`）。[Cargo.toml](../Cargo.toml) 和 [Cargo.lock](../Cargo.lock) 记录 Rust 依赖与版本。下表列出直接使用的主要组件。

| 组件 | 用途 | 组件许可 |
| --- | --- | --- |
| GPUI、GPUI Kit | 窗口、数据表、标签栏、输入控件和动效 | Apache-2.0 |
| windows-rs | Windows 服务、计划任务、事件、进程和 WinHTTP 接口 | MIT 或 Apache-2.0 |
| semver | 解析正式版号并按主、次、修订号比较 | MIT 或 Apache-2.0 |
| Tokio | 异步任务和后台工作线程 | MIT |
| rusqlite、libsqlite3-sys | SQLite 数据库绑定 | MIT |
| nucleo-matcher | 快速跳转中的模糊搜索 | MPL-2.0 |
| serde、serde_json、toml | 配置、记录和快照的序列化 | MIT 或 Apache-2.0 |
| chrono、roxmltree、unicode-segmentation | 时间处理、XML 读取和文本分段 | MIT 或 Apache-2.0 |
| anyhow、image | 错误处理和应用图标像素处理 | MIT 或 Apache-2.0 |
| embed-resource | 构建时嵌入 Windows 图标与版本信息 | MIT |
| [TypeScript](../frontend/package.json) | 构建时的样式类型检查 | Apache-2.0 |
| [Fluent UI System Icons](../assets/LICENSE-FLUENT) | 早期 Windows 界面的导航图标 | MIT |
| [Lucide 与 Feather](../assets/LICENSE-LUCIDE) | 组件和操作图标 | ISC、MIT |
| [Inno Setup 简体中文语言文件](../scripts/installer/LICENSE-ChineseSimplified) | 安装向导本地化 | MIT |

安装版和便携版均包含项目 `LICENSE` 和 `notices` 目录。`notices/THIRD-PARTY-NOTICES.txt` 列出当前目标平台的运行依赖、版本、许可及对应的源码包链接。图标、nucleo-matcher 与 Rust 标准库的许可文本另附。安装版还附带安装向导简体中文语言文件的许可。

Copyright © 2026 WinOrdo contributors
