#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
BUILD="${BUILD:-${ROOT}/build}"
IMAGE="${BUILD}/esp.img"
ISO="${BUILD}/zuse.iso"
BOOT="${BUILD}/efiboot.img"

if [[ ! -f "${IMAGE}" ]]; then
    echo "disk image is missing: ${IMAGE}" >&2
    exit 1
fi

rm -f "${BOOT}" "${ISO}"
dd if="${IMAGE}" of="${BOOT}" bs=1M skip=1 count=62 status=none

xorriso -as mkisofs \
    -R -J \
    -V ZUSE \
    -e efiboot.img \
    -no-emul-boot \
    -o "${ISO}" \
    "${BUILD}/esp" \
    "${BOOT}"

echo "wrote ${ISO}"
