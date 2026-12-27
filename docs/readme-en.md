<div align="center">

<img src="../assets/winordo.png" alt="WinOrdo owl" width="104" height="104">

# WinOrdo

**Native service management for Windows and Linux**

Inspect Windows services and scheduled tasks, or manage systemd services and timers on Linux.

[简体中文](../README.md) · English

[![Release v0.2.5](https://img.shields.io/badge/release-v0.2.5-245AD5)](https://github.com/LingYiCode/WinOrdo/releases/tag/v0.2.5)
[![Windows 10 / 11 x64](https://img.shields.io/badge/Windows-10%20%2F%2011%20x64-0078D4)](#download-and-update)
[![Linux x64 · systemd](https://img.shields.io/badge/Linux-x64%20systemd-374151)](linux.md)
[![Desktop CI](https://github.com/LingYiCode/WinOrdo/actions/workflows/windows.yml/badge.svg?branch=main)](https://github.com/LingYiCode/WinOrdo/actions/workflows/windows.yml)
[![AGPL-3.0-only](https://img.shields.io/badge/license-AGPL--3.0--only-7950BC)](../LICENSE)

**[Windows installer](https://github.com/LingYiCode/WinOrdo/releases/download/v0.2.5/WinOrdo-0.2.5-setup-x64.exe)** · **[Windows portable ZIP](https://github.com/LingYiCode/WinOrdo/releases/download/v0.2.5/WinOrdo-0.2.5-windows-x64.zip)** · [Quick start](quickstart.txt) · [Releases](https://github.com/LingYiCode/WinOrdo/releases)

**[Linux DEB](https://github.com/LingYiCode/WinOrdo/releases/download/v0.2.5/WinOrdo-0.2.5-linux-amd64.deb)** · **[Linux tar.gz](https://github.com/LingYiCode/WinOrdo/releases/download/v0.2.5/WinOrdo-0.2.5-linux-x64.tar.gz)** · [Linux guide (Chinese)](linux.md)

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../assets/services-en-dark.png">
  <img src="../assets/services-en.png" width="100%" alt="Search results for network, with the selected service’s startup type, account and command on the right">
</picture>

<sub>This screenshot shows the Windows services view from <code>main</code>. The downloads above are for v0.2.5.</sub>

[Drag and drop](../assets/app-drop.mp4) · [Investigating background activity](../assets/investigation.mp4) · [Appearance and motion](../assets/appearance-preview.mp4)

</div>

## Troubleshooting on Windows

You can find a service even if you only know the app icon. Drop a desktop shortcut or an executable onto WinOrdo. If you only know the symptom, press <kbd>Ctrl</kbd> + <kbd>K</kbd> and type `high CPU`, `pop-up` or `keeps restarting`.

| What happened? | Where to look |
| --- | --- |
| [I closed the app. Why is it still running?](../assets/app-services.png) | Compare the app and service paths, process IDs and startup types. A service can keep running under a different executable. Check the reason for each match. |
| [The computer is busy but services use less than 1% CPU.](../assets/usage-cpu.png) | Compare total CPU with service CPU. Choose **CPU leaders** for a three-second sample of up to five busy processes across the system. Shared service hosts count once. |
| [A console window flashed and disappeared.](../assets/trace.png) | Check recent activity. If it happens again, start a five-minute trace to compare times, process IDs and paths. If only the times match, the cause stays unknown. |
| [Is anything relying on this service?](../assets/dependencies.png) | Explore dependencies in both directions. Expand individual branches or find a path to another service, including nodes in collapsed branches. |

## Windows services and tasks

- **Services** — Filter by status, origin or startup type. Inspect the account and launch command before starting, stopping, restarting or changing startup settings in bulk.
- **Scheduled tasks** — [Create a task from a template](../assets/new-task.png), edit XML, import or export definitions, and compare past and planned runs in day, week and month views.
- **Activity** — [Select a time range](../assets/usage-range.png) to see service process averages, peaks and nearby events. Check failures, missing files and frequent launches before making changes.
- **Snapshots** — Review changes before applying them. WinOrdo saves the original settings first. Compare and restore individual configurations or a batch. Restoring settings cannot undo the effects of a program that already ran.

## Download and update

**v0.2.5** supports Windows 10 and 11 x64 and x86-64 Linux with systemd. Choose English or Simplified Chinese on first launch. Light, dark and system themes are available.

| Package | How to use it |
| --- | --- |
| [Windows installer EXE](https://github.com/LingYiCode/WinOrdo/releases/download/v0.2.5/WinOrdo-0.2.5-setup-x64.exe) | Run Setup under your own account, choose a writable folder and open WinOrdo from the Start menu. Close WinOrdo before upgrading. |
| [Windows portable ZIP](https://github.com/LingYiCode/WinOrdo/releases/download/v0.2.5/WinOrdo-0.2.5-windows-x64.zip) | Extract everything to a writable local folder and run `WinOrdo.exe`. Keep `winordo-data` when updating. |
| [Linux DEB](https://github.com/LingYiCode/WinOrdo/releases/download/v0.2.5/WinOrdo-0.2.5-linux-amd64.deb) | Install on compatible Ubuntu or Debian systems, then launch WinOrdo from the application menu. |
| [Linux tar.gz](https://github.com/LingYiCode/WinOrdo/releases/download/v0.2.5/WinOrdo-0.2.5-linux-x64.tar.gz) | Extract the archive and run `./winordo`. For a read-only terminal listing, run `./winordo --list`. |

[Linux SHA-256](https://github.com/LingYiCode/WinOrdo/releases/download/v0.2.5/SHA256SUMS-linux.txt) · [Linux source for this build](https://github.com/LingYiCode/WinOrdo/releases/download/v0.2.5/WinOrdo-0.2.5-linux-source.tar.gz) · [Linux guide (Chinese)](linux.md)

Linux packages are built on Ubuntu 24.04. The desktop uses X11 or Wayland and Vulkan. Select the system or user manager, filter units, inspect dependencies and timer schedules, then confirm any changes. WinOrdo runs with your existing permissions. Settings are stored under `$XDG_CONFIG_HOME/winordo` or `~/.config/winordo`. The original v0.2.5 tag and GitHub’s automatic source downloads refer to the Windows build.

**Linux test builds from `main`** include controls that are unavailable in the v0.2.5 packages. Press `Ctrl+F` to focus search and select the current query. To copy the full unit name, click the [copy button](../assets/systemd-units.png) or press `Ctrl+C` outside search. In search, `Ctrl+C` copies the selected text.

Press `Ctrl+,` to focus the theme button under **Settings** at the top right, then `Tab` to reach the language button. This leaves your preferences, scope and filters unchanged. Click the version at the bottom right or press `Ctrl+9` to open the [local About window](../assets/systemd-about.png). It makes no network requests. Press `Esc` to return to the previous control or resume typing at the same position.

[Windows SHA-256](https://github.com/LingYiCode/WinOrdo/releases/download/v0.2.5/SHA256SUMS.txt) · [Quick start in Chinese and English](quickstart.txt) · [Test results and limitations (Chinese)](verification.md)

### Windows test builds

These features are available in builds from `main`. The v0.2.5 downloads above retain the original installer and interface.

- **Installation folder.** Setup keeps your previous folder for upgrades. If you cannot write there, choose **Use my default folder** for `%LOCALAPPDATA%\Programs\WinOrdo` or browse to another writable folder. Contact your administrator if organization policy blocks installation or launch.
- **Administrator access.** This option is off by default. On the last tour page, turn it on and choose **Authorize and continue**. Approval restarts WinOrdo. Cancelling this first request reverses the opt-in. Each later normal launch asks for Windows UAC consent or administrator credentials. Cancel to continue with standard access for that session.
- **Settings → Access & data.** Press `Ctrl+K`, type `Administrator` or `UAC` and press `Enter` to find the startup switch. Press `Tab` to reach it. Changes apply on the next launch. If you used another administrator account, cancel UAC next time to change the original account's setting.
- **Settings → About** (`Ctrl+9`). Daily checks for stable releases on GitHub start one minute after the tour. Turn them off in the tour or About. Checks never upload your inventory or install updates.

## Windows privacy and permissions

Start as a standard user. Windows may restrict access to protected services, tasks and logs. Dropping a file reads its metadata without launching it. Core features work offline.

In `main` builds, opening WinOrdo with arguments or dropping a file onto `WinOrdo.exe` skips the startup request. `%LOCALAPPDATA%\WinOrdo\elevation.toml` stores only the executable paths for which this account opted in.

Window tracing is opt-in. It keeps short-lived window events in memory without recording titles, screen contents or keystrokes. Interface preferences, snapshots and history are stored in plaintext under `winordo-data` next to the executable. Remove sensitive paths, account names and arguments before sharing files.

## Windows keyboard shortcuts

| Keys | Action |
| --- | --- |
| <kbd>Ctrl</kbd> + <kbd>O</kbd> | Choose an app to inspect |
| <kbd>Ctrl</kbd> + <kbd>K</kbd> / <kbd>Ctrl</kbd> + <kbd>F</kbd> | Jump to a tool or search the current view |
| <kbd>Alt</kbd> + <kbd>←</kbd> / <kbd>Alt</kbd> + <kbd>→</kbd> | Go back or forward |
| <kbd>Ctrl</kbd> + <kbd>N</kbd> | Create a scheduled task |
| <kbd>Ctrl</kbd> + <kbd>,</kbd> / <kbd>F1</kbd> | Open settings or replay the welcome tour |

**On Windows builds from `main`**, press `Ctrl+,` for Settings or `Ctrl+9` for [About](../assets/settings-about.png). Use `PgUp` and `PgDn` to scroll the current pane. Press `Esc` to close **What's new** and return to its button. To find a control, press `Ctrl+K`, type an exact Appearance or About label such as `Compact rows` or `Components`, then select the settings result. This highlights the target without changing a setting or opening a link. [Page motion](../assets/settings-preview.png) lets you preview transitions for mouse clicks. Keyboard navigation switches pages instantly.

## Build from source

For Linux, see [dependencies, build instructions and desktop tests](linux.md#从源码构建).

For Windows, install Rust 1.100 or later with the Windows x64 MSVC toolchain, the Desktop development with C++ workload in Visual Studio Build Tools, and the Windows SDK. In PowerShell, run these commands from the repository root.

```powershell
cargo build --locked
cargo test --locked
cargo build --release --locked
.\target\release\winordo.exe
```

Rust and GPUI render the interface. [CSS](../frontend/theme.css) defines colors, control sizes, responsive layouts and motion. TypeScript validates the styles and JavaScript generates Rust constants. The generated file is included, so building and running the app requires no Node.js installation. The [development guide (Chinese)](development.md#修改前端样式与动效) explains how to watch for style changes, rebuild and test.

## Contributing

[File an issue](https://github.com/LingYiCode/WinOrdo/issues) with Windows and WinOrdo versions, steps to reproduce and redacted screenshots. Code and documentation pull requests are welcome.

## Technology and licenses

WinOrdo is written in Rust and licensed under [GNU AGPL-3.0-only](../LICENSE). Third-party components retain their own licenses.

Current Windows source builds embed the new navigation icons from [`assets/navigation/`](../assets/navigation/). The v0.2.5 Windows release uses the original [Fluent UI System Icons](../assets/LICENSE-FLUENT). The repository and release packages retain their MIT license.

| Purpose | Components | License |
| --- | --- | --- |
| Native UI | GPUI, GPUI Kit | Apache-2.0 |
| Windows APIs and version checks | windows-rs, semver | MIT or Apache-2.0 |
| Background tasks and storage | Tokio, rusqlite | MIT |
| Fuzzy search | nucleo-matcher | MPL-2.0 |
| Component and action icons | [Lucide and Feather](../assets/LICENSE-LUCIDE) | ISC, MIT |

[Implementation and licenses](development.md#工程与许可) · Both packages include license texts and source links in `notices`.

Copyright © 2026 WinOrdo contributors
