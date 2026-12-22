#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
BUILD="${BUILD:-${ROOT}/build}"
SRC="${RUSTPYTHON_SRC:-${BUILD}/RustPython}"
TARGET="${BUILD}/rp-target"
OUT="${BUILD}/python.elf"
TOOLCHAIN="${RUSTPYTHON_TOOLCHAIN:-1.100.1}"
COMMIT="b35490d"

mkdir -p "${BUILD}"

if [[ ! -d "${SRC}" ]]; then
    git clone https://github.com/RustPython/RustPython "${SRC}"
fi

if [[ -d "${SRC}/.git" ]]; then
    git -C "${SRC}" checkout --detach "${COMMIT}" >/dev/null 2>&1 || true
fi

rustup toolchain install "${TOOLCHAIN}" --profile minimal >/dev/null 2>&1 || true
rustup target add --toolchain "${TOOLCHAIN}" x86_64-unknown-linux-musl >/dev/null 2>&1 || true

cd "${SRC}"
RUSTUP_TOOLCHAIN="${TOOLCHAIN}" \
CARGO_TARGET_DIR="${TARGET}" \
CC_x86_64_unknown_linux_musl=clang \
CFLAGS_x86_64_unknown_linux_musl="--target=x86_64-linux-musl" \
cargo build --release --target x86_64-unknown-linux-musl \
    --no-default-features --features "freeze-stdlib,stdio,host_env"

BINARY="${TARGET}/x86_64-unknown-linux-musl/release/rustpython"
cp "${BINARY}" "${OUT}"
strip "${OUT}"
chmod +x "${OUT}"
echo "wrote ${OUT}"
