# shellcheck shell=bash
# Shared by the Linux release builder and its artifact checks.
set -euo pipefail
umask 022
export LC_ALL=C
root=$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)
binary=${CARGO_TARGET_DIR:-"$root/target"}/release/winordo
output=$root/target/linux-packages
usage="Usage: bash $0 [--binary FILE] [--output DIR]"
while (($#)); do
    case $1 in
        --binary) binary=${2:?$usage}; shift 2 ;;
        --output) output=${2:?$usage}; shift 2 ;;
        -h|--help) echo "$usage"; exit 0 ;;
        *) echo "$usage" >&2; exit 2 ;;
    esac
done
binary=$(realpath -m -- "$binary")
output=$(realpath -m -- "$output")
cd "$root"
version=$(awk -F '"' '/^version[[:space:]]*=/ { print $2; exit }' Cargo.toml)
[[ $version =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || { echo "Invalid Cargo.toml version" >&2; exit 1; }
base=WinOrdo-$version-linux
portable=$base-x64
source_dir=$base-source
deb=$base-amd64.deb
sums=SHA256SUMS-linux.txt
artifacts=("$portable.tar.gz" "$deb" "$source_dir.tar.gz")
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
