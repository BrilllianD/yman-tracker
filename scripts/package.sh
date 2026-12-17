#!/usr/bin/env bash
# Build release artifacts for yman (linux x86_64 gnu) into dist/.
set -euo pipefail

usage() {
    cat <<'EOF'
Usage: scripts/package.sh [--arch | --no-arch] [-h|--help]

Builds a release binary and writes to dist/:
  yman-<version>-x86_64-unknown-linux-gnu/            staging directory
  yman-<version>-x86_64-unknown-linux-gnu.tar.gz      release tarball
  yman-<version>-x86_64-unknown-linux-gnu.tar.gz.sha256

By default it also builds the Arch Linux package (yman-bin) with makepkg from
packaging/arch/PKGBUILD when makepkg is installed, and skips it otherwise.

Options:
  --arch      always build the Arch package; fail when makepkg is missing
  --no-arch   never build the Arch package
  -h, --help  show this help
EOF
}

# auto: build the Arch package when makepkg is installed.
arch=auto
for arg in "$@"; do
    case "$arg" in
        --arch) arch=1 ;;
        --no-arch) arch=0 ;;
        -h | --help)
            usage
            exit 0
            ;;
        *)
            echo "package.sh: unknown argument: $arg" >&2
            usage >&2
            exit 2
            ;;
    esac
done

die() {
    echo "package.sh: error: $*" >&2
    exit 1
}

repo="$(CDPATH='' cd -- "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$repo"

# Version from the [package] table of Cargo.toml.
version="$(sed -n '/^\[package\]/,/^\[/{s/^version[[:space:]]*=[[:space:]]*"\([^"]*\)".*/\1/p}' Cargo.toml | head -n1)"
[[ -n "$version" ]] || die "could not read the package version from Cargo.toml"

target="x86_64-unknown-linux-gnu"
name="yman-$version-$target"
dist="$repo/dist"
stage="$dist/$name"
tarball="$dist/$name.tar.gz"

[[ "$(uname -s)" == "Linux" ]] || die "only Linux hosts are supported (got $(uname -s))"
[[ "$(uname -m)" == "x86_64" ]] || die "only x86_64 hosts are supported (got $(uname -m))"
# --arch needs makepkg: fail before the long build, not after it.
if [[ "$arch" == 1 ]]; then
    command -v makepkg >/dev/null 2>&1 || die "--arch needs makepkg, which is not installed"
fi

echo "==> Building yman $version (release)"
cargo build --release --locked

# A relative CARGO_TARGET_DIR is relative to the repo root, where cargo runs.
target_dir="${CARGO_TARGET_DIR:-$repo/target}"
[[ "$target_dir" == /* ]] || target_dir="$repo/$target_dir"
bin="$target_dir/release/yman"
[[ -x "$bin" ]] || die "release binary not found at $bin"

echo "==> Staging $stage"
rm -rf "$stage" "$tarball" "$tarball.sha256"
mkdir -p "$stage/man" "$stage/completions"
install -m755 "$bin" "$stage/yman"
install -m644 README.md LICENSE CHANGELOG.md "$stage/"
# Man pages and completions come from the binary itself.
"$bin" man --dir "$stage/man"
"$bin" completions bash >"$stage/completions/yman.bash"
"$bin" completions zsh >"$stage/completions/_yman"
"$bin" completions fish >"$stage/completions/yman.fish"

# Reproducible-ish tarball: fixed order, owner and mtime (last commit time).
if epoch="$(git log -1 --format=%ct 2>/dev/null)" && [[ -n "$epoch" ]]; then
    :
else
    epoch="$(date +%s)"
fi
export SOURCE_DATE_EPOCH="$epoch"

echo "==> Creating $tarball"
tar --sort=name --owner=0 --group=0 --numeric-owner --mtime="@$epoch" \
    --mode='u+rwX,go+rX,go-w' \
    -C "$dist" -cf - "$name" | gzip -n -9 >"$tarball"
(cd "$dist" && sha256sum "$name.tar.gz" >"$name.tar.gz.sha256")

artifacts=("$stage/yman" "$tarball" "$tarball.sha256")

if [[ "$arch" == auto ]]; then
    if command -v makepkg >/dev/null 2>&1; then
        arch=1
    else
        echo "==> makepkg not found, skipping the Arch package (--no-arch to silence)"
        arch=0
    fi
fi

if ((arch)); then
    command -v makepkg >/dev/null 2>&1 || die "--arch needs makepkg, which is not installed"
    echo "==> Building Arch package"
    pkgdir_arch="$repo/packaging/arch"
    # YMAN_VERSION feeds pkgver in the PKGBUILD; see the comment at its top.
    export YMAN_VERSION="$version" SRCDEST="$dist" PKGDEST="$dist" BUILDDIR="$dist/build"
    (cd "$pkgdir_arch" && makepkg -f --cleanbuild --clean)
    pkglist="$(cd "$pkgdir_arch" && makepkg --packagelist)" || die "makepkg --packagelist failed"
    while IFS= read -r pkg; do
        [[ -n "$pkg" ]] || continue
        [[ -f "$pkg" ]] || die "makepkg did not produce $pkg"
        artifacts+=("$pkg")
    done <<<"$pkglist"
fi

echo "==> Artifacts"
for a in "${artifacts[@]}"; do
    echo "  ${a#"$repo"/}"
done
