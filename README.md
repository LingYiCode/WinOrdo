<div align="center">

<img src="assets/winordo.png" alt="WinOrdo 守时鸮" width="104" height="104">

# WinOrdo · 时序

**Windows 与 Linux 原生服务管理器**

管理 Windows 服务与计划任务，或查看 Linux 的 systemd 服务与定时器。

简体中文 · [English](docs/readme-en.md)

[![正式版 v0.2.5](https://img.shields.io/badge/release-v0.2.5-245AD5)](https://github.com/LingYiCode/WinOrdo/releases/tag/v0.2.5)
[![Windows 10 / 11 x64](https://img.shields.io/badge/Windows-10%20%2F%2011%20x64-0078D4)](#下载与更新)
[![Linux x64 · systemd](https://img.shields.io/badge/Linux-x64%20systemd-374151)](docs/linux.md)
[![Desktop CI](https://github.com/LingYiCode/WinOrdo/actions/workflows/windows.yml/badge.svg?branch=main)](https://github.com/LingYiCode/WinOrdo/actions/workflows/windows.yml)
[![AGPL-3.0-only](https://img.shields.io/badge/license-AGPL--3.0--only-7950BC)](LICENSE)

**[Windows 安装版](https://github.com/LingYiCode/WinOrdo/releases/download/v0.2.5/WinOrdo-0.2.5-setup-x64.exe)** · **[Windows 便携版](https://github.com/LingYiCode/WinOrdo/releases/download/v0.2.5/WinOrdo-0.2.5-windows-x64.zip)** · [使用指南](docs/guide.md) · [更新日志](docs/releases/v0.2.5.md)

**[Linux DEB](https://github.com/LingYiCode/WinOrdo/releases/download/v0.2.5/WinOrdo-0.2.5-linux-amd64.deb)** · **[Linux 便携版](https://github.com/LingYiCode/WinOrdo/releases/download/v0.2.5/WinOrdo-0.2.5-linux-x64.tar.gz)** · [Linux 使用指南](docs/linux.md)

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/services-dark.png">
  <img src="assets/services.png" width="100%" alt="在 WinOrdo 中搜索 network，左侧列出匹配服务，右侧显示启动类型、账户和启动命令">
</picture>

<sub>上图展示 <code>main</code> 分支的 Windows 服务界面，上方下载链接仍指向 v0.2.5 正式版。</sub>

[6 秒看懂拖放查服务](assets/app-drop.mp4) · [后台排查演示](assets/investigation.mp4) · [外观与动效](assets/appearance-preview.mp4)

</div>

## 在 Windows 上排查问题

不记得服务名或任务名也能查。把桌面快捷方式拖进窗口，或按 <kbd>Ctrl</kbd> + <kbd>K</kbd> 输入「卡顿」「黑窗」「关了又开」。选中结果，就能对照程序路径、进程和运行记录。

<table>
  <tr>
    <td width="50%" valign="top">
      <a href="assets/app-services.png"><img src="assets/app-services.png" alt="Clash Verge 客户端和关联服务使用不同的程序文件"></a>
      <br><strong>关掉应用，为什么后台还在运行？</strong>
      <p>以 Clash Verge 为例，客户端和服务各有一个进程。拖入快捷方式就能看到两者的状态，以及服务是否随系统启动。</p>
    </td>
    <td width="50%" valign="top">
      <a href="assets/usage-cpu.png"><img src="assets/usage-cpu.png" alt="资源表分别显示整机 CPU、服务进程 CPU 和每个宿主的趋势"></a>
      <br><strong>整机 CPU 很高，服务加起来却不到 1%？</strong>
      <p>整机用量还包括应用和系统活动。卡顿时点「谁在占用 CPU」，约 3 秒后查看占用最高的 5 个进程。</p>
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <a href="assets/trace.png"><img src="assets/trace.png" alt="闪窗排查页按时间对照近期活动和任务记录"></a>
      <br><strong>刚才一闪而过的黑窗是谁开的？</strong>
      <p>先看近期活动。能复现时再开启短时捕捉，核对时间、进程号和程序路径。仅凭时间接近，来源仍标为未知。</p>
    </td>
    <td width="50%" valign="top">
      <a href="assets/dependencies.png"><img src="assets/dependencies.png" alt="以 DHCP 客户端为中心，沿箭头展开它所依赖的服务"></a>
      <br><strong>停掉这项服务，会影响谁？</strong>
      <p>在依赖图中切到「影响范围」，展开分支或搜索服务名。看清哪些运行中的服务依赖它，再决定是否停止。</p>
    </td>
  </tr>
</table>

## Windows 服务与计划任务

- **管理服务**　按状态、来源和启动类型筛选，核对厂商、账户和启动命令。支持批量启停、重启和调整延迟启动。
- **安排任务**　[从模板创建任务](assets/new-task.png)，编辑或导入导出 XML。在日、周、月视图中对照执行记录和未来计划。
- **回看卡顿**　[在曲线上拖选时段](assets/usage-range.png)，查看服务进程的均值、峰值和同期活动。共享进程只计算一次。
- **查找异常**　从概览的失败趋势打开对应时段，检查文件缺失、疑似重复任务和频繁启动。优化建议由你决定是否处理。
- **恢复配置**　确认后先备份原配置，再执行修改。在配置快照里比较差异，按单项或批次预览恢复。

## 下载与更新

**v0.2.5 正式版** · Windows 10 / 11 x64 · Linux x64（systemd）· 简体中文、English · 浅色、深色或跟随系统

| 版本 | 使用方式 |
| --- | --- |
| [Windows 安装版 EXE](https://github.com/LingYiCode/WinOrdo/releases/download/v0.2.5/WinOrdo-0.2.5-setup-x64.exe) | 用当前账户双击安装包，选择可写目录，之后从开始菜单打开。升级前先退出旧版。 |
| [Windows 便携版 ZIP](https://github.com/LingYiCode/WinOrdo/releases/download/v0.2.5/WinOrdo-0.2.5-windows-x64.zip) | 完整解压到可写目录，双击 `WinOrdo.exe`。更新时保留原目录里的 `winordo-data`。 |
| [Linux 安装版 DEB](https://github.com/LingYiCode/WinOrdo/releases/download/v0.2.5/WinOrdo-0.2.5-linux-amd64.deb) | 在兼容的 Debian 或 Ubuntu 上安装后，从应用菜单打开。 |
| [Linux 便携版 tar.gz](https://github.com/LingYiCode/WinOrdo/releases/download/v0.2.5/WinOrdo-0.2.5-linux-x64.tar.gz) | 解压后运行 `./winordo`。无桌面环境可用 `./winordo --list` 只读查询。 |

[Linux 校验清单](https://github.com/LingYiCode/WinOrdo/releases/download/v0.2.5/SHA256SUMS-linux.txt) · [Linux 对应源码](https://github.com/LingYiCode/WinOrdo/releases/download/v0.2.5/WinOrdo-0.2.5-linux-source.tar.gz) · [Linux 使用与构建](docs/linux.md)

Linux 版在 Ubuntu 24.04 上构建。可切换系统和当前用户，查看失败单元、依赖和定时器的上次与下次触发时间，确认后按当前权限启停、重启、启用或禁用单元。原 v0.2.5 标签及 GitHub 自动生成的源码包对应 Windows 版。

[Windows 校验清单](https://github.com/LingYiCode/WinOrdo/releases/download/v0.2.5/SHA256SUMS.txt) · [所有版本](https://github.com/LingYiCode/WinOrdo/releases) · [首次使用](docs/guide.md#安装与首次使用)

### Windows 测试构建

以下功能适用于 `main` 分支和对应测试包。上方 v0.2.5 正式版下载仍保留原有安装向导和界面。

- **安装目录**　升级时沿用上次目录。若无法写入，点“使用当前用户默认目录”回到 `%LOCALAPPDATA%\Programs\WinOrdo`，或选择其他可写位置。若组织策略限制安装或运行，请联系管理员。
- **启动权限**　默认关闭。在首次引导末页开启并点“授权并继续”，Windows 允许后会重启 WinOrdo。首次取消会撤回刚开启的选项。以后每次正常启动都需要 UAC 确认或管理员凭据，取消后仅本次以普通权限运行。
- **权限与数据**　按 `Ctrl+K` 搜“管理员”或“UAC”，按 `Enter` 定位启动开关，可随时关闭。若使用了另一管理员账户，下次取消 UAC 后再改原账户的偏好。详见[安装与首次使用](docs/guide.md#安装与首次使用)。
- **[关于与更新](docs/guide.md#关于与更新)**　按 `Ctrl+9` 查看版本、手动检查更新或关闭自动检查。

## Windows 权限与隐私

- **先用普通权限打开。** 拖入文件只查询关联信息，不会运行该文件。受保护的服务、任务或日志可能无法读取，界面会提示访问限制。
- **测试版按账户记住选择。** `%LOCALAPPDATA%\WinOrdo\elevation.toml` 仅记录当前账户选择请求授权的程序路径。带参数启动或把文件拖到 `WinOrdo.exe` 上会跳过启动授权。
- **核心功能离线运行。** 闪窗捕捉需手动开启，不读取窗口标题、屏幕内容或键盘输入。捕捉记录随窗口退出清除。
- **修改前需要确认。** 快照能恢复服务启动类型或任务配置，无法撤销程序已经执行的操作。界面偏好和历史以明文保存在程序旁的 `winordo-data`，分享前请移除账户、路径和敏感参数。

## Windows 常用快捷键

| 按键 | 功能 |
| --- | --- |
| <kbd>Ctrl</kbd> + <kbd>O</kbd> | 选择应用，查看关联服务 |
| <kbd>Ctrl</kbd> + <kbd>K</kbd> / <kbd>Ctrl</kbd> + <kbd>F</kbd> | 快速跳转 / 搜索当前页 |
| <kbd>Alt</kbd> + <kbd>←</kbd> / <kbd>Alt</kbd> + <kbd>→</kbd> | 后退 / 前进，保留浏览位置 |
| <kbd>Ctrl</kbd> + <kbd>N</kbd> | 创建计划任务 |
| <kbd>Ctrl</kbd> + <kbd>,</kbd> / <kbd>F1</kbd> | 打开设置 / 重看首次使用引导 |

[全部快捷键](docs/guide.md#快捷键) · [调整动效和刷新间隔](docs/guide.md#设置与刷新) · [如何理解 CPU 读数](docs/guide.md#cpu-占用来自哪里) · [验证记录与已知限制](docs/verification.md)

## 从源码构建

Linux 环境请参阅[依赖、构建与窗口测试](docs/linux.md#从源码构建)。

在 Windows x64 上安装 Rust 1.100 或更高版本、Visual Studio Build Tools 的「使用 C++ 的桌面开发」和 Windows SDK。使用 MSVC 工具链，在仓库根目录打开 PowerShell 运行以下命令。

```powershell
cargo build --locked
cargo test --locked
cargo build --release --locked
.\target\release\winordo.exe
```

界面由 Rust 和 GPUI 原生绘制。[CSS](frontend/theme.css) 集中定义配色、控件尺寸、窗口布局和动效，TypeScript 校验样式，JavaScript 生成 Rust 常量。仓库已包含生成文件，构建和运行应用无需 Node.js。修改样式时可[开启文件监听](docs/development.md#修改前端样式与动效)。其他工具链、着色器编译、测试与打包步骤见[开发指南](docs/development.md)。

## 反馈与贡献

欢迎通过 [GitHub Issues](https://github.com/LingYiCode/WinOrdo/issues) 描述你遇到的现象，附上操作系统版本、WinOrdo 版本和复现步骤。提交截图前请遮住用户名、路径和命令参数。改进代码或文档可直接提交 Pull Request。

## 技术与许可

WinOrdo 使用 Rust 开发，项目代码采用 [GNU AGPL-3.0-only](LICENSE)。第三方组件保留各自的开源许可。

Windows 源码版内嵌 [`assets/navigation/`](assets/navigation/) 中的新版导航图标。已发布的 Windows v0.2.5 沿用早期界面的 [Fluent UI System Icons](assets/LICENSE-FLUENT)，仓库和发行包均保留其 MIT 许可。

| 用途 | 组件 | 许可 |
| --- | --- | --- |
| 原生界面 | GPUI、GPUI Kit | Apache-2.0 |
| Windows 接口与版本检查 | windows-rs、semver | MIT 或 Apache-2.0 |
| 异步任务与本地存储 | Tokio、rusqlite | MIT |
| 模糊搜索 | nucleo-matcher | MPL-2.0 |
| 组件和操作图标 | [Lucide 与 Feather](assets/LICENSE-LUCIDE) | ISC、MIT |

[工程与许可](docs/development.md#工程与许可) · 发行包的 `notices` 目录包含第三方许可文本和依赖源码链接。

Copyright © 2026 WinOrdo contributors
