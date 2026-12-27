# WinOrdo Linux 使用与构建指南

[项目首页](../README.md) · [下载 v0.2.5](https://github.com/LingYiCode/WinOrdo/releases/tag/v0.2.5) · [发布流程](development.md#自动构建与发布)

Linux 版管理 systemd 的服务和定时器。可以在系统和当前用户之间切换，搜索单元名称或描述，查看失败状态、配置文件位置、依赖关系和定时器触发时间。Windows 的任务计划程序、应用拖放、进程采样和配置快照只在 Windows 版提供。

## 开发版界面预览

以下截图使用模拟的 systemd 单元。`main` 测试构建新增的设置快捷键、搜索词全选、复制单元名和“关于”入口，尚未包含在 v0.2.5 正式安装包和便携包中。

在右上角选择**当前用户**，再选中 `demo.timer`。右侧会显示下次触发时间和它将启动的 `alpha.service`。

![单元列表和右侧详情中的复制按钮](../assets/systemd-units.png)

按 `Ctrl+,` 聚焦右上角“设置”中的主题按钮，再按 `Tab` 移到语言按钮。这两步只移动焦点，主题、语言、作用范围和筛选条件都保持不变。

点击右下角的版本号或按 `Ctrl+9`，可查看本地“关于”窗口中的版本、快捷键和许可证。打开这个窗口不会联网检查更新。按 `Esc` 返回原来的控件，从搜索框打开时可在原位置继续输入。

![Linux 版关于窗口中的版本、常用快捷键和许可证](../assets/systemd-about.png)

**系统范围**的操作会影响所有用户。图中已将焦点移到“Start service”。确认目标为 `alpha.service` 后再按 `Enter` 启动，或按 `Esc` 取消。

![英文浅色界面中系统服务的启动确认框](../assets/systemd-confirm.png)

## 选择下载文件

适用于使用 systemd 和 glibc 的 x86-64 Linux。发行程序在 Ubuntu 24.04 上构建。桌面需要 X11 或 Wayland、可用的 Vulkan 驱动和字体。中文环境建议安装 `fonts-noto-cjk`。使用其他发行版时，先核对压缩包内 `README.txt` 标明的最低 glibc 版本和动态库依赖。也可以在本机从源码构建。

| 文件 | 用途 |
| --- | --- |
| `WinOrdo-0.2.5-linux-amd64.deb` | 在兼容的 Debian 或 Ubuntu 系统上安装应用和菜单入口 |
| `WinOrdo-0.2.5-linux-x64.tar.gz` | 解压后运行，系统仍需提供所列运行库 |
| `WinOrdo-0.2.5-linux-source.tar.gz` | Linux 构建对应的源码、锁文件、构建和测试脚本 |
| `SHA256SUMS-linux.txt` | 上述三个文件的 SHA-256 清单 |

v0.2.5 的原始 Git 标签与 GitHub 自动生成的源码包对应 Windows 发布时的提交。Linux 属于后续补充构建，请用名称带 `linux-source` 的源码包。便携包的 `README.txt` 和安装后的 `/usr/share/doc/winordo/README.txt` 都记录了 Linux 的提交号。

下载所需文件和 Linux 校验清单后，在同一目录运行以下命令。确认下载的每个文件都显示 `OK`。

```bash
sha256sum --check --ignore-missing SHA256SUMS-linux.txt
```

### 安装版

在下载目录安装后，从应用菜单启动。安装软件需要管理员权限，运行 WinOrdo 时请使用普通用户。

```bash
sudo apt install ./WinOrdo-0.2.5-linux-amd64.deb
winordo
```

### 便携版

```bash
tar -xzf WinOrdo-0.2.5-linux-x64.tar.gz
cd WinOrdo-0.2.5-linux-x64
./winordo
```

## 查看与修改

- 使用 `Ctrl+F` 搜索，方向键上下移动，`F5` 刷新，`Esc` 取消确认或清空搜索，`Ctrl+Q` 退出。右上角可以切换语言和主题。
- 选择服务或定时器，核对名称与作用范围后，才能确认启动、停止、重启、启用或禁用。启用和禁用只更改持久配置。启停操作可能影响依赖该单元的其他服务。Linux 版不自动备份或撤销 systemd 单元的更改。
- WinOrdo 通过 [systemctl](https://manpages.ubuntu.com/manpages/jammy/man1/systemctl.1.html) 使用当前权限，不主动提权。系统服务可能拒绝更改。模板、别名和已屏蔽单元只读。临时启用的单元不能在这里切换持久启用状态。
- 连接不到 systemd 管理器时，程序会尝试列出可读的单元文件，并提示状态未知。命令超时后请刷新并核对结果，程序不会重试写操作。
- 偏好保存在 `$XDG_CONFIG_HOME/winordo/config.toml`，未设置时使用 `~/.config/winordo/config.toml`。这也适用于便携版。
- **`main` 源码版**读取已有配置失败时，会在窗口内提示当前使用默认设置。若 `config.toml` 无法解析或未通过校验，下次保存偏好时会先在同一目录生成 `config.toml.invalid.bak`。若已有备份，从 `config.toml.invalid.1.bak` 起依次编号，不覆盖旧备份。读取或备份失败时保留原文件。v0.2.5 正式包没有这项保护。

### 最新源码版的操作与确认

按 `Ctrl+F` 聚焦搜索框并全选已有搜索词，直接输入即可替换。用 `Tab` 或 `Shift+Tab` 在控件间移动焦点。选中可操作的单元后，从搜索框按 `Tab` 可直达第一个可用的操作按钮。

窄窗口中，列表把状态移到说明行右侧，让首行留给单元名称。空间不足时，长名称可能省去 `.service` 或 `.timer` 后缀。在 640 × 432 的测试窗口中，可以直接区分末尾为 `24` 和 `25` 的两个服务实例。将鼠标悬停在缩略的名称上可查看全名。

单元名和操作按钮固定在右侧面板顶部。悬停在标题上可查看完整名称和描述。点击标题旁的复制按钮，或在搜索框外按 `Ctrl+C`，都能复制完整单元名。搜索框内的 `Ctrl+C` 只复制选中的文字。

焦点在搜索框外且未按住修饰键时，用 `PageUp` 或 `PageDown` 翻阅右侧属性，用 `Home` 和 `End` 跳到开头和末尾。`↑` 和 `↓` 仍用于切换单元，切换后属性区回到顶部。v0.2.5 正式包尚不支持属性区键盘翻页。

确认框会将长名称换行显示。正文超出窗口时，用 `PageDown` 或 `PageUp` 翻页，按 `End` 查看末尾的权限说明。标题和按钮保持原位，重新打开时正文回到开头。

确认框打开时，焦点默认在“取消”，直接按 `Enter` 会取消操作。用 `Tab` 或 `Shift+Tab` 在“取消”和对应的操作按钮之间切换。核对单元名称和作用范围后，将焦点移到操作按钮，再按 `Enter` 或空格键执行。按 `Esc` 可随时退出确认框，放弃本次操作。

## 无桌面环境

命令行只读。便携版请把下列命令中的 `winordo` 换成 `./winordo`。

```bash
winordo --version
winordo --help
winordo --system --services --failed --list
winordo --user --timers --json
winordo --list --search network
```

`--json` 返回 `units` 和 `warnings`。定时器的 `next`、`last` 是 Unix 秒，未知时为 `null`。界面和表格显示本地时间。省略 `--list` 和 `--json` 会使用指定的范围和筛选条件打开桌面窗口。

## 从源码构建

使用 Rust 1.100.1 的 GNU x86-64 工具链。以下步骤适用于 Ubuntu 24.04 与已安装 rustup 的环境。Rust 依赖由 Cargo 按锁文件获取，已提交的界面样式无需额外生成。

```bash
sudo apt-get update
sudo apt-get install -y build-essential pkg-config binutils git python3 dpkg \
  libxkbcommon-dev libxkbcommon-x11-dev libxcb1-dev libx11-xcb-dev libwayland-dev \
  libfontconfig1-dev libssl-dev libasound2-dev libvulkan1 mesa-vulkan-drivers \
  fonts-dejavu-core xvfb xauth xdotool desktop-file-utils
export RUSTUP_TOOLCHAIN=1.100.1-x86_64-unknown-linux-gnu
rustup toolchain install "$RUSTUP_TOOLCHAIN" --profile minimal --component clippy,rustfmt --no-self-update
```

在 Linux 对应源码包解压目录或 Git 检出根目录中执行以下命令。窗口测试在独立虚拟显示中运行，只访问模拟的 systemd 命令。

```bash
cargo fmt --all -- --check
cargo clippy --locked --all-targets --all-features -- -D warnings
cargo test --locked
export CARGO_PROFILE_RELEASE_LTO=thin CARGO_PROFILE_RELEASE_CODEGEN_UNITS=8
cargo build --locked --release
target/release/winordo --list
xvfb-run -a -s '-screen 0 1440x900x24' bash tests/linux-window.sh target/release/winordo
```

`main` 的[窗口测试](../tests/linux-window.sh)在私有 Xvfb 中打开 752 × 380 的窗口，使用名称长达 255 字节的模拟服务。脚本通过 Python 标准库 `ctypes` 调用 X11，比较属性区翻页、到达末尾和返回顶部时的画面，再检查确认框翻页、按 `Enter` 默认取消和重新打开后回到开头。模拟 `systemctl` 的日志用于确认此场景未执行修改。

测试构建 `c1c09e2` 通过了两项检查。对照测试中，按 `PageDown` 后，旧构建 `4295756` 的属性区和 `7a853c9` 的确认框均未滚动。

重新打包还需要完整 Git 检出。请先提交构建输入并用该提交重新构建，打包脚本从 `HEAD` 提取源码并记录提交号。以下命令生成 `target/linux-packages/`，验证程序、源码、许可和校验清单，最后模拟解析安装依赖。

```bash
desktop-file-validate scripts/linux/winordo.desktop
bash scripts/package-linux.sh
bash tests/package-linux.sh
apt-get -s install ./target/linux-packages/WinOrdo-*-linux-amd64.deb
```

自定义构建位置时，两个打包脚本都接受 `--binary FILE` 和 `--output DIR`。如果设置了 `CARGO_TARGET_DIR`，请相应调整上面的程序路径。
