#!/usr/bin/env bash
# Check Verilog-A files with `openvaf-r --dry-run`. That covers parsing, name
# resolution, type and discipline checks and lints, but no code generation.
#
# Arguments ending in .va are files, everything else is passed to openvaf-r.
# With no files, every tracked .va outside test_data is checked.
#
# The compiler is taken from $OPENVAF_R, then from a cargo target dir, then PATH.

here=$(cd "$(dirname "$0")" && pwd)

find_bin() {
    if [ -n "$OPENVAF_R" ]; then
        echo "$OPENVAF_R"
        return
    fi
    local dir profile
    for dir in "$CARGO_TARGET_DIR" "$here/../target" "$here"/../target-*; do
        [ -n "$dir" ] || continue
        for profile in release debug; do
            if [ -x "$dir/$profile/openvaf-r" ]; then
                echo "$dir/$profile/openvaf-r"
                return
            fi
        done
    done
    command -v openvaf-r
}

bin=$(find_bin)
if [ -z "$bin" ] || [ ! -x "$bin" ]; then
    echo "openvaf-r not found${bin:+ at $bin}." >&2
    echo "Build it with 'cargo build --release --bin openvaf-r', put it on PATH or set OPENVAF_R." >&2
    exit 1
fi

files=()
opts=()
for arg in "$@"; do
    case $arg in
        *.va) files+=("$arg") ;;
        *) opts+=("$arg") ;;
    esac
done

if [ ${#files[@]} -eq 0 ]; then
    while IFS= read -r f; do
        files+=("$f")
    done < <(git ls-files '*.va' | grep -Ev '(^|/)test_data/')
fi

failed=0
for f in "${files[@]}"; do
    if ! out=$("$bin" --dry-run "${opts[@]}" "$f" 2>&1); then
        printf '%s\n' "$out"
        failed=1
    fi
done
exit $failed
