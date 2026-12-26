#!/usr/bin/env bash
# Run after cargo build --locked --release, from a committed source tree.
source "$(dirname "$0")/linux/common.sh"
[[ -x $binary ]] || { echo "Missing executable: $binary" >&2; exit 1; }
grep -Fq 'GNU AFFERO GENERAL PUBLIC LICENSE' LICENSE
grep -Eq '^license[[:space:]]*=[[:space:]]*"AGPL-3.0-only"' Cargo.toml

paths=(Cargo.toml Cargo.lock LICENSE README.md build.rs src frontend examples
       tests scripts docs .github/workflows/windows.yml .gitattributes .gitignore
       assets/navigation 'assets/LICENSE-*' assets/winordo.{ico,png,rc})
commit=$(git rev-parse HEAD)
dirty=$(git --no-optional-locks status --porcelain -- "${paths[@]}")
if [[ -n $dirty ]]; then
    printf 'Source archive requires committed inputs:\n%s\n' "$dirty" >&2
    exit 1
fi
SOURCE_DATE_EPOCH=$(git show -s --format=%ct "$commit")
export SOURCE_DATE_EPOCH
bundle=$work/$portable
install -Dm755 "$binary" "$bundle/winordo"
install -m644 LICENSE assets/winordo.png scripts/linux/winordo.desktop "$bundle/"
mkdir "$bundle/notices"
for name in FLUENT LUCIDE; do
    install -m644 "assets/LICENSE-$name" "$bundle/notices/LICENSE-$name.txt"
done
install -m644 "$(rustc --print sysroot)/share/doc/rust/COPYRIGHT-library.html" \
    "$bundle/notices/rust-library.html"
depends=$(python3 scripts/linux/metadata.py "$bundle" "$version")
sed -e "s|@VERSION@|$version|g" -e "s|@COMMIT@|$commit|g" -e "s|@DEPENDS@|$depends|g" \
    scripts/linux/README.txt > "$bundle/README.txt"
tar -C "$work" --sort=name --owner=0 --group=0 --numeric-owner --mtime="@$SOURCE_DATE_EPOCH" \
    -cf - "$portable" | gzip -n > "$work/$portable.tar.gz"

pkg=$work/deb
doc=$pkg/usr/share/doc/winordo
install -Dm755 "$bundle/winordo" "$pkg/usr/bin/winordo"
install -Dm644 "$bundle/winordo.desktop" "$pkg/usr/share/applications/winordo.desktop"
install -Dm644 "$bundle/winordo.png" "$pkg/usr/share/icons/hicolor/192x192/apps/winordo.png"
install -Dm644 LICENSE "$doc/copyright"
cp -r "$bundle"/{README.txt,notices} "$doc/"
mkdir "$pkg/DEBIAN"
cat > "$pkg/DEBIAN/control" <<EOF
Package: winordo
Version: $version
Architecture: amd64
Maintainer: LingYiCode <144639506+LingYiCode@users.noreply.github.com>
Section: admin
Priority: optional
Homepage: https://github.com/LingYiCode/WinOrdo
Depends: $depends
Recommends: mesa-vulkan-drivers | vulkan-icd, fonts-noto-cjk
Description: Manage systemd services and timers
 Native GPUI desktop interface with a command-line inventory mode.
EOF
dpkg-deb --root-owner-group -Zxz --build "$pkg" "$work/$deb"

# Preserve Git's commit ID in the tar header, along with the same notices.
extras=(--prefix="$source_dir/notices/")
for file in "$bundle"/notices/*; do extras+=(--add-file="$file"); done
git -c tar.umask=0022 archive --format=tar "${extras[@]}" --prefix="$source_dir/" \
    "$commit" "${paths[@]}" | gzip -n > "$work/$source_dir.tar.gz"
(cd "$work" && sha256sum "${artifacts[@]}" > "$sums")
mkdir -p "$output"
for name in "${artifacts[@]}" "$sums"; do
    mv -fT "$work/$name" "$output/$name"
done
echo "Linux packages written to $output"
