#!/usr/bin/env bash
# Validate a local build without installing the .deb or opening a window.
source "$(dirname "$0")/../scripts/linux/common.sh"
trap 'echo "Linux package check failed at line $LINENO: $BASH_COMMAND" >&2' ERR

# Compare the exact filenames as well as their digests before extracting.
(cd "$output" && sha256sum "${artifacts[@]}" | cmp - "$sums")
tar -xzf "$output/$portable.tar.gz" -C "$work"
bundle=$work/$portable
package=$output/$deb
[[ $(dpkg-deb -f "$package" Package) == winordo ]]
[[ $(dpkg-deb -f "$package" Version) == "$version" ]]
[[ $(dpkg-deb -f "$package" Architecture) == amd64 ]]
depends=$(dpkg-deb -f "$package" Depends)
for requirement in 'libc6 (>=' systemd libvulkan1 libxkbcommon-x11-0 libwayland-client0; do
    [[ $depends == *"$requirement"* ]]
done
dpkg-deb -x "$package" "$work/deb"
usr=$work/deb/usr
doc=$usr/share/doc/winordo

unset DISPLAY WAYLAND_DISPLAY
for exe in "$bundle/winordo" "$usr/bin/winordo"; do
    cmp "$binary" "$exe"
    [[ $(stat -c %a "$exe") == 755 ]]
    header=$(readelf -h "$exe")
    [[ $header == *ELF64* && $header == *X86-64* ]]
    reported=$(timeout 10 "$exe" --version)
    [[ $reported == "WinOrdo $version" ]]
    help=$(timeout 10 "$exe" --help)
    [[ ${help%%$'\n'*} == "WinOrdo $version" ]]
    for flag in --system --user --list --json --version --help; do
        [[ $help == *"$flag"* ]]
    done
done

check_copy() {
    cmp "$1" "$2"
    [[ $(stat -c %a "$2") == 644 ]]
}
check_copy LICENSE "$bundle/LICENSE"
check_copy LICENSE "$doc/copyright"
check_copy assets/winordo.png "$bundle/winordo.png"
check_copy assets/winordo.png "$usr/share/icons/hicolor/192x192/apps/winordo.png"
check_copy scripts/linux/winordo.desktop "$bundle/winordo.desktop"
check_copy scripts/linux/winordo.desktop "$usr/share/applications/winordo.desktop"
grep -Fxq 'Exec=winordo' "$bundle/winordo.desktop"
grep -Fxq 'Icon=winordo' "$bundle/winordo.desktop"
check_copy "$bundle/README.txt" "$doc/README.txt"
grep -Fq "$portable.tar.gz" "$doc/README.txt"
grep -Fq "$deb" "$doc/README.txt"
grep -Fq "$depends" "$doc/README.txt"

gzip -dc "$output/$source_dir.tar.gz" > "$work/source.tar"
commit=$(git get-tar-commit-id < "$work/source.tar")
[[ $commit == "$(git rev-parse HEAD)" ]]
# Both READMEs are identical. Bind their references to the actual source archive.
repo=https://github.com/LingYiCode/WinOrdo
for reference in "$source_dir.tar.gz" "$sums" "Git $commit" \
                 "$repo/tree/$commit" "$repo/blob/$commit/docs/linux.md"; do
    grep -Fxq "  $reference" "$doc/README.txt"
done
if grep -Fq '/releases/download/' "$doc/README.txt"; then
    echo "A version-only download link can point to a different build." >&2
    exit 1
fi
tar -xf "$work/source.tar" -C "$work"
src=$work/$source_dir
for path in Cargo.toml Cargo.lock build.rs LICENSE \
            frontend/{build.js,publish.js,watch.js,design.ts,theme.css,generated.rs} assets/winordo.png \
            docs/linux.md "docs/releases/v$version.md" scripts/package-linux.sh scripts/linux/README.txt \
            tests/package-linux.sh tests/linux-window.sh tests/fixtures/systemctl; do
    cmp "$path" "$src/$path"
done
[[ -d $src/src/linux ]]
diff -r src "$src/src"
diff -r assets/navigation "$src/assets/navigation"
[[ -z $(find "$src" \( -name '*.mp4' -o -name target -o -name node_modules \) -print -quit) ]]
cargo metadata --locked --offline --manifest-path "$src/Cargo.toml" \
    --format-version 1 --filter-platform x86_64-unknown-linux-gnu > /dev/null
for name in LICENSE-FLUENT.txt LICENSE-LUCIDE.txt rust-library.html THIRD-PARTY-NOTICES.txt; do
    [[ -s $bundle/notices/$name ]]
    check_copy "$bundle/notices/$name" "$doc/notices/$name"
    check_copy "$bundle/notices/$name" "$src/notices/$name"
done
grep -Fq 'gpui_platform_linux v' "$doc/notices/THIRD-PARTY-NOTICES.txt"
grep -Fq 'nucleo-matcher v' "$doc/notices/THIRD-PARTY-NOTICES.txt"
echo "Verified WinOrdo $version Linux x64 archives, Debian package, CLI and SHA-256 checksums."
