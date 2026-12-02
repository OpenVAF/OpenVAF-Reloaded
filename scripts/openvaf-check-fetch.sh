#!/usr/bin/env bash
# Run openvaf-check.sh with the released openvaf-r that matches the tag this
# hook repo is checked out at. The release is downloaded once and cached in
# the checkout.
#
# OPENVAF_R_VERSION      release tag to use instead of the checked out tag
# OPENVAF_R_RELEASE_URL  base url that holds one directory per release tag

set -eu

here=$(cd "$(dirname "$0")" && pwd)
root=$(dirname "$here")

version=${OPENVAF_R_VERSION:-}
if [ -z "$version" ]; then
    # Hooks inherit the git variables of the repo being committed to.
    version=$(
        # shellcheck disable=SC2046
        unset $(git rev-parse --local-env-vars)
        cd "$root"
        # pre-commit fetches the rev without tags.
        [ -n "$(git tag)" ] || git fetch --tags >/dev/null 2>&1 || true
        git describe --tags --exact-match --match 'v*' 2>/dev/null
    ) || version=
fi
if [ -z "$version" ]; then
    echo "openvaf-check needs rev to be a release tag such as v24.0.3mob." >&2
    echo "Change rev, or use the openvaf-check-system hook with openvaf-r on PATH." >&2
    exit 1
fi

case "$(uname -s)-$(uname -m)" in
    Linux-x86_64) platform=linux-x86_64 ;;
    Darwin-x86_64) platform=macos-x86_64 ;;
    Darwin-arm64 | Darwin-aarch64) platform=macos-aarch64 ;;
    *)
        echo "There is no prebuilt openvaf-r for $(uname -s) $(uname -m)." >&2
        echo "Use the openvaf-check-system hook with openvaf-r on PATH." >&2
        exit 1
        ;;
esac

cache=$root/.openvaf-r/$version
bin=$cache/bin/openvaf-r

if [ ! -x "$bin" ]; then
    asset=openvaf-r-$version-$platform.tar.gz
    if [ -n "${OPENVAF_R_RELEASE_URL:-}" ]; then
        proto=
    else
        proto='--proto =https --tlsv1.2'
    fi
    url=${OPENVAF_R_RELEASE_URL:-https://github.com/OpenVAF/OpenVAF-Reloaded/releases/download}/$version

    mkdir -p "$root/.openvaf-r"
    tmp=$(mktemp -d "$root/.openvaf-r/tmp.XXXXXX")
    trap 'rm -rf "$tmp"' EXIT

    echo "Downloading openvaf-r $version for $platform..." >&2
    for file in "$asset" SHA256SUMS; do
        # shellcheck disable=SC2086
        curl -fsSL $proto -o "$tmp/$file" "$url/$file" || {
            echo "Could not download $url/$file." >&2
            echo "The release may still be building or may not have a build for this platform." >&2
            echo "Use the openvaf-check-system hook with openvaf-r on PATH instead." >&2
            exit 1
        }
    done

    expected=$(awk -v f="$asset" '$2 == f || $2 == "*" f { print $1 }' "$tmp/SHA256SUMS")
    if command -v sha256sum >/dev/null 2>&1; then
        actual=$(sha256sum "$tmp/$asset" | awk '{ print $1 }')
    else
        actual=$(shasum -a 256 "$tmp/$asset" | awk '{ print $1 }')
    fi
    if [ -z "$expected" ] || [ "$expected" != "$actual" ]; then
        echo "The sha256 of $asset does not match SHA256SUMS, not using it." >&2
        exit 1
    fi

    mkdir "$tmp/x"
    tar -xzf "$tmp/$asset" -C "$tmp/x" --strip-components=1
    if ! err=$("$tmp/x/bin/openvaf-r" --version 2>&1); then
        echo "The downloaded openvaf-r does not start:" >&2
        echo "$err" >&2
        echo "On Linux it needs the LLVM runtime library it was built with and a recent glibc." >&2
        echo "On Debian and Ubuntu the library is in the libllvm package, for example libllvm18." >&2
        exit 1
    fi

    # Another run may have installed it in the meantime.
    [ -e "$cache" ] || mv "$tmp/x" "$cache"
    rm -rf "$tmp"
    trap - EXIT
fi

export OPENVAF_R=$bin
exec "$here/openvaf-check.sh" "$@"
