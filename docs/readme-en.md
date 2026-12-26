<div align="center">

<img src="../assets/winordo.png" alt="WinOrdo owl" width="104" height="104">

# WinOrdo

**A native Windows service and scheduled task manager**

Drop an app icon to find its services. Trace CPU spikes and flashing windows. See what depends on a service before you stop it.

[简体中文](../README.md) · English

[![Release v0.2.5](https://img.shields.io/badge/release-v0.2.5-245AD5)](https://github.com/LingYiCode/WinOrdo/releases/tag/v0.2.5)
[![Windows 10 / 11 x64](https://img.shields.io/badge/Windows-10%20%2F%2011%20x64-0078D4)](#download-and-update)
[![Windows CI](https://github.com/LingYiCode/WinOrdo/actions/workflows/windows.yml/badge.svg?branch=main)](https://github.com/LingYiCode/WinOrdo/actions/workflows/windows.yml)
[![AGPL-3.0-only](https://img.shields.io/badge/license-AGPL--3.0--only-7950BC)](../LICENSE)

**[Installer](https://github.com/LingYiCode/WinOrdo/releases/download/v0.2.5/WinOrdo-0.2.5-setup-x64.exe)** · **[Portable ZIP](https://github.com/LingYiCode/WinOrdo/releases/download/v0.2.5/WinOrdo-0.2.5-windows-x64.zip)** · [Quick start](quickstart.txt) · [Releases](https://github.com/LingYiCode/WinOrdo/releases)

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../assets/services-en-dark.png">
  <img src="../assets/services-en.png" width="100%" alt="Search results for network, with the selected service’s startup type, account and command on the right">
</picture>

[Drag and drop](../assets/app-drop.mp4) · [Investigating background activity](../assets/investigation.mp4) · [Appearance and motion](../assets/appearance-preview.mp4)

</div>

## Start with what you noticed

You can find a service even if you only know the app icon. Drop a desktop shortcut or an executable onto WinOrdo. If you only know the symptom, press <kbd>Ctrl</kbd> + <kbd>K</kbd> and type `high CPU`, `pop-up` or `keeps restarting`.

| What happened? | Where to look |
| --- | --- |
| [I closed the app. Why is it still running?](../assets/app-services.png) | Compare the app and service paths, process IDs and startup types. A service can keep running under a different executable. Check the reason for each match. |
| [The computer is busy but services use less than 1% CPU.](../assets/usage-cpu.png) | Compare total CPU with service CPU. Choose **CPU leaders** for a three-second sample of up to five busy processes across the system. Shared service hosts count once. |
| [A console window flashed and disappeared.](../assets/trace.png) | Check recent activity. If it happens again, start a five-minute trace to compare times, process IDs and paths. If only the times match, the cause stays unknown. |
| [Is anything relying on this service?](../assets/dependencies.png) | Explore dependencies in both directions. Expand individual branches or find a path to another service, including nodes in collapsed branches. |

## Manage services and tasks

- **Services** — Filter by status, origin or startup type. Inspect the account and launch command before starting, stopping, restarting or changing startup settings in bulk.
- **Scheduled tasks** — [Create a task from a template](../assets/new-task.png), edit XML, import or export definitions, and compare past and planned runs in day, week and month views.
- **Activity** — [Select a time range](../assets/usage-range.png) to see service process averages, peaks and nearby events. Check failures, missing files and frequent launches before making changes.
- **Snapshots** — Review changes before applying them. WinOrdo saves the original settings first. Compare and restore individual configurations or a batch. Restoring settings cannot undo the effects of a program that already ran.

## Download and update

**v0.2.5** runs on Windows 10 and 11 x64. Choose English or Simplified Chinese on first launch. Light, dark and system themes are available.

| Package | How to use it |
| --- | --- |
| [Installer EXE](https://github.com/LingYiCode/WinOrdo/releases/download/v0.2.5/WinOrdo-0.2.5-setup-x64.exe) | Follow the wizard, then open WinOrdo from the Start menu. Close the previous version before upgrading. |
| [Portable ZIP](https://github.com/LingYiCode/WinOrdo/releases/download/v0.2.5/WinOrdo-0.2.5-windows-x64.zip) | Extract everything to a writable local folder and run `WinOrdo.exe`. Keep `winordo-data` when updating. |

[SHA-256 checksums](https://github.com/LingYiCode/WinOrdo/releases/download/v0.2.5/SHA256SUMS.txt) · [Quick start in Chinese and English](quickstart.txt) · [Test results and limitations (Chinese)](verification.md)

**Source builds** include **Settings → About** (`Ctrl+9`). Automatic checks start one minute after the welcome tour and run daily. You can turn them off during the tour or in About. WinOrdo checks the latest stable release on GitHub without uploading your inventory or installing updates. The published v0.2.5 packages do not include this feature.

## Privacy and permissions

Start as a standard user. Windows may restrict access to protected services, tasks and logs. Dropping a file reads its metadata without launching it. Core features work offline.

Window tracing is opt-in. It keeps short-lived window events in memory without recording titles, screen contents or keystrokes. Settings, snapshots and history are stored in plaintext under `winordo-data` next to the executable. Remove sensitive paths, account names and arguments before sharing files.

## Keyboard shortcuts

| Keys | Action |
| --- | --- |
| <kbd>Ctrl</kbd> + <kbd>O</kbd> | Choose an app to inspect |
| <kbd>Ctrl</kbd> + <kbd>K</kbd> / <kbd>Ctrl</kbd> + <kbd>F</kbd> | Jump to a tool or search the current view |
| <kbd>Alt</kbd> + <kbd>←</kbd> / <kbd>Alt</kbd> + <kbd>→</kbd> | Go back or forward |
| <kbd>Ctrl</kbd> + <kbd>N</kbd> | Create a scheduled task |
| <kbd>Ctrl</kbd> + <kbd>,</kbd> / <kbd>F1</kbd> | Open settings or replay the welcome tour |

## Build from source

Install Rust 1.100 or later with the Windows x64 MSVC toolchain, the Desktop development with C++ workload in Visual Studio Build Tools, and the Windows SDK. In PowerShell, run these commands from the repository root.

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

| Purpose | Components | License |
| --- | --- | --- |
| Native UI | GPUI, GPUI Kit | Apache-2.0 |
| Windows APIs and version checks | windows-rs, semver | MIT or Apache-2.0 |
| Background tasks and storage | Tokio, rusqlite | MIT |
| Fuzzy search | nucleo-matcher | MPL-2.0 |
| Icons | [Fluent UI System Icons](../assets/LICENSE-FLUENT), [Lucide and Feather](../assets/LICENSE-LUCIDE) | MIT, ISC |

[Implementation and licenses](development.md#工程与许可) · Both packages include license texts and source links in `notices`.

Copyright © 2026 WinOrdo contributors
