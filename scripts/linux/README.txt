WinOrdo @VERSION@ · Linux x86-64 · AGPL-3.0-only

简体中文
使用运行 systemd 的 x86-64 Linux，图形界面需要 X11 或 Wayland 会话、Vulkan
驱动和可显示中文的字体。请以普通用户运行。操作仅使用当前权限，不会自动提权。

便携版请解压 WinOrdo-@VERSION@-linux-x64.tar.gz，在解压目录中运行 ./winordo。
Debian 或 Ubuntu 请在下载目录中执行以下命令，然后从应用菜单启动或运行 winordo。
  sudo apt install ./WinOrdo-@VERSION@-linux-amd64.deb

无图形界面时，用 winordo --list 列出单元，加 --user 查看用户单元。
便携版请把命令中的 winordo 换成 ./winordo。更多选项见 winordo --help。

English
Use x86-64 Linux with systemd. The GUI requires X11 or Wayland, a working
Vulkan driver and suitable fonts. Run as a regular user. WinOrdo uses your
current permissions and does not request elevation.

Portable build — extract WinOrdo-@VERSION@-linux-x64.tar.gz and run ./winordo
from the extracted directory. On Debian or Ubuntu, install the .deb from
the download directory and launch WinOrdo from the menu or run winordo.
  sudo apt install ./WinOrdo-@VERSION@-linux-amd64.deb

For headless use, run winordo --list or winordo --user --list --json.
Use ./winordo for the portable build. Run winordo --help for all options.

运行依赖 / Debian and Ubuntu runtime packages
  @DEPENDS@

许可 / License
  LICENSE or /usr/share/doc/winordo/copyright
  notices/THIRD-PARTY-NOTICES.txt

本次构建的源码与校验值 / Source and checksums for this build
请使用与本包同批提供的源码包和校验清单。测试版和正式版可能共用版本号。
Use the source archive and checksum list supplied with this build.
Test builds and releases can share a version number.
  WinOrdo-@VERSION@-linux-source.tar.gz
  SHA256SUMS-linux.txt
  Git @COMMIT@

源码树与构建说明 / Source tree and build instructions
  https://github.com/LingYiCode/WinOrdo/tree/@COMMIT@
  https://github.com/LingYiCode/WinOrdo/blob/@COMMIT@/docs/linux.md
