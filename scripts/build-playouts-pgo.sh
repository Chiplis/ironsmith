#!/usr/bin/env bash
# Build the native random-playout driver with profile-guided optimization.
# Requires the llvm-tools-preview component for the active Rust toolchain.
# Example:
#   export BENCH_DECKS=/path/spike-rg.txt,/path/spike-ubw.txt
#   scripts/build-playouts-pgo.sh
#   BENCH_MAX_DECISIONS=200000 target/playouts-pgo/bench_playouts spike 16 1 100
# The binary targets the build CPU. It omits fine-grained internal timers
# while retaining the driver's engine clock, work counters and digest.
set -euo pipefail
cd "$(dirname "$0")/.."
: "${BENCH_DECKS:?Set BENCH_DECKS to two training deck files separated by a comma}"
export BENCH_DECKS BENCH_MAX_DECISIONS=200000
unset BENCH_CLONE_PROBE BENCH_ONLY BENCH_EXACT_MENU BENCH_PROBE BENCH_TRACE BENCH_TRACE_ACTIONS BENCH_SIZES BENCH_WORK BENCH_DIGEST BENCH_VERBOSE
host=$(rustc -vV | awk '/^host:/ {print $2}')
llvm_profdata="$(rustc --print sysroot)/lib/rustlib/$host/bin/llvm-profdata"
if [[ ! -x "$llvm_profdata" ]]; then
    echo 'Install llvm-tools-preview for the active Rust toolchain.' >&2
    exit 1
fi

# Keep the same wrapper path in both passes. Cargo hashes this path into
# crate identifiers, which LLVM uses to match functions to their counts.
mkdir -p target/playouts-pgo
export PGO_DIR
PGO_DIR=$(mktemp -d "$PWD/target/playouts-pgo/build.XXXXXXXX")
export CARGO_TARGET_DIR="$PGO_DIR/target"
export CARGO_INCREMENTAL=0
export RUSTC_WORKSPACE_WRAPPER="$PGO_DIR/profile-rustc"
cat > "$RUSTC_WORKSPACE_WRAPPER" <<'WRAPPER'
#!/bin/sh
set -eu
case "${CARGO_PKG_NAME:-}/${CARGO_CRATE_NAME:-}" in
    ironsmith-engine/ironsmith|ironsmith-tools/bench_playouts)
        echo "$CARGO_CRATE_NAME" >> "$PGO_DIR/$PGO_PASS.log"
        exec "$@" -Ctarget-cpu=native -Ccodegen-units=4 "-Cprofile-$PGO_PASS=$PROFILE_PATH" ;;
    *) exec "$@" ;;
esac
WRAPPER
chmod +x "$RUSTC_WORKSPACE_WRAPPER"
build() {
    export PGO_PASS=$1 PROFILE_PATH=$2
    cargo build --locked --release -p ironsmith-tools --features native-mimalloc,ironsmith/omit-detail-timings --bin bench_playouts
    grep -qx ironsmith "$PGO_DIR/$PGO_PASS.log"
    grep -qx bench_playouts "$PGO_DIR/$PGO_PASS.log"
}

raw="$PGO_DIR/counts"
mkdir "$raw"
build generate "$raw"
bin="$CARGO_TARGET_DIR/release/bench_playouts"
# Training and evaluation have disjoint seeds. Include both menu modes.
LLVM_PROFILE_FILE="$raw/default-%m.profraw" "$bin" spike 8 43001 100
BENCH_EXACT_MENU=1 LLVM_PROFILE_FILE="$raw/exact-%m.profraw" "$bin" spike 2 44101 100
profile="$PGO_DIR/playouts.profdata"
"$llvm_profdata" merge -o "$profile" "$raw"/*.profraw
# Cargo cannot see compiler arguments added by the wrapper. Force a
# rebuild of the instrumented packages in this run's private target.
cargo clean --release --target-dir "$CARGO_TARGET_DIR" -p ironsmith-engine -p ironsmith-tools
build use "$profile"
cp "$bin" target/playouts-pgo/bench_playouts
# The copied executable is self-contained. Release the isolated Cargo cache.
cargo clean --target-dir "$CARGO_TARGET_DIR"
echo "Native binary at $PWD/target/playouts-pgo/bench_playouts"
