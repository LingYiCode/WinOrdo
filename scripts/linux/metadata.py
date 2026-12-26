"""Derive Debian runtime requirements and notices from this Linux build."""

import json
import re
import subprocess
import sys
from pathlib import Path

TARGET = "x86_64-unknown-linux-gnu"
LICENSE = re.compile(r"^((un)?licen[cs]e|copyright|copying|notice)([._-]|$)", re.I)
# The published subcrates omit their workspace license. HarfRust's license at
# efdae3142ab76a2f1524d72cff9e3dfdc5afd7ca is identical to the 0.12.0 copy.
SHARED_LICENSE = {
    "harfrust v0.5.2": "harfrust v0.12.0",
    "zed-xim-ctext v0.3.0": "zed-xim v0.3.0",
    "zed-xim-parser v0.3.0": "zed-xim v0.3.0",
}


def run(*args):
    return subprocess.check_output(args, encoding="utf-8").strip()


def dependencies(binary):
    elf = run("readelf", "-WhdV", binary)
    if not re.search(r"Class:\s+ELF64", elf) or not re.search(
        r"Machine:\s+Advanced Micro Devices X86-64", elf
    ):
        sys.exit("Expected an x86-64 Linux executable")
    glibc = re.findall(r"\bGLIBC_([\d.]+)", elf)
    if not glibc or not re.search(r"Type:\s+(DYN|EXEC)", elf):
        sys.exit("Expected a dynamically linked glibc executable")
    minimum = max(glibc, key=lambda s: tuple(map(int, s.split("."))))
    # GPUI also loads the Vulkan driver and display libraries at runtime.
    packages = {
        "systemd", "libvulkan1", "libwayland-client0", "libfontconfig1",
        "libxkbcommon0", "libxkbcommon-x11-0", "libxcb1",
    }
    libraries = {
        "libgcc_s.so.1": "libgcc-s1",
        "libfontconfig.so.1": "libfontconfig1",
        "libfreetype.so.6": "libfreetype6",
        "libxcb.so.1": "libxcb1",
        "libxkbcommon.so.0": "libxkbcommon0",
        "libxkbcommon-x11.so.0": "libxkbcommon-x11-0",
        "libwayland-client.so.0": "libwayland-client0",
        "libvulkan.so.1": "libvulkan1",
        "libX11.so.6": "libx11-6",
        "libX11-xcb.so.1": "libx11-xcb1",
        "libz.so.1": "zlib1g",
    }
    for name in re.findall(r"\(NEEDED\).*?\[(.*?)\]", elf):
        if name in {
            "libc.so.6", "libm.so.6", "libdl.so.2", "libpthread.so.0",
            "librt.so.1", "ld-linux-x86-64.so.2",
        }:
            continue
        if name not in libraries:
            sys.exit(f"Review Debian package requirements for {name}")
        packages.add(libraries[name])
    return ", ".join([f"libc6 (>= {minimum})", *sorted(packages)])


def notices(destination, version):
    metadata = json.loads(run(
        "cargo", "metadata", "--locked", "--format-version", "1", "--filter-platform", TARGET
    ))
    packages = {f"{p['name']} v{p['version']}": p for p in metadata["packages"]}
    tree = run(
        "cargo", "tree", "--locked", "--target", TARGET, "--color", "never",
        "--edges", "normal", "--prefix", "none"
    )
    ids = {" ".join(row.split()[:2]) for row in tree.splitlines()}
    ids.remove(f"winordo v{version}")
    if not ids:
        sys.exit("No Linux dependencies found")
    lines = [
        f"WinOrdo {version} | Third-party notices", TARGET + " | " + run("rustc", "--version"),
        "See LICENSE-FLUENT.txt, LICENSE-LUCIDE.txt and rust-library.html.",
        "SQLite is bundled by libsqlite3-sys. See https://sqlite.org/copyright.html", "",
    ]
    extra = Path("assets/LICENSE-SUPPLEMENT").read_text(encoding="utf-8")
    texts = {}
    missing = []
    for key in sorted(ids):
        pkg = packages[key]
        if pkg["source"] != "registry+https://github.com/rust-lang/crates.io-index":
            sys.exit(f"Review the dependency source for {key}")
        lines.extend([
            f"{key}  |  {pkg['license']}",
            f"  https://crates.io/api/v1/crates/{pkg['name']}/{pkg['version']}/download",
        ])
        folder = Path(packages[SHARED_LICENSE.get(key, key)]["manifest_path"]).parent
        files = sorted(f for f in folder.iterdir() if f.is_file() and LICENSE.match(f.name))
        if not files and f"{key} / " not in extra:
            # Reuse the complete Apache license already distributed with WinOrdo.
            if "Apache-2.0" in re.split(r" OR |/", pkg["license"] or "") and "Apache License" in extra:
                lines.append("  Apache-2.0 text in LICENSE-SUPPLEMENT below.")
            else:
                missing.append(key)
        for file in files:
            text = file.read_text(encoding="utf-8-sig").strip()
            if not text:
                sys.exit(f"Empty license for {key}")
            texts.setdefault(text, []).append(f"{key} / {file.name}")
    if missing:
        sys.exit("Missing license material for " + ", ".join(missing))
    for text, names in texts.items():
        lines.extend(["", "=" * 72, *names, "-" * 72, text])
    lines.extend(["", "LICENSE-SUPPLEMENT", extra])
    destination.write_text("\n".join(lines), encoding="utf-8")


if __name__ == "__main__":
    bundle = Path(sys.argv[1])
    depends = dependencies(bundle / "winordo")
    notices(bundle / "notices/THIRD-PARTY-NOTICES.txt", sys.argv[2])
    print(depends)
