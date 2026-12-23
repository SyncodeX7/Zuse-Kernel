#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
BUILD="${BUILD:-${ROOT}/build}"
IMAGE="${BUILD}/esp.img"
ISO="${BUILD}/zuse.iso"
NAME="zuse-vmware"
DIR="${BUILD}/${NAME}"
VMDK="${DIR}/zuse.vmdk"
VMX_SRC="${ROOT}/vmware/zuse.vmx"

if [[ ! -f "${IMAGE}" ]]; then
    echo "disk image is missing: ${IMAGE}" >&2
    exit 1
fi

if [[ ! -f "${ISO}" ]]; then
    echo "iso is missing: ${ISO}" >&2
    exit 1
fi

if [[ ! -f "${VMX_SRC}" ]]; then
    echo "vmx template is missing: ${VMX_SRC}" >&2
    exit 1
fi

rm -rf "${DIR}"
mkdir -p "${DIR}"

qemu-img convert -f raw -O vmdk -o subformat=monolithicFlat "${IMAGE}" "${VMDK}"
cp "${ISO}" "${DIR}/zuse.iso"
cp "${VMX_SRC}" "${DIR}/zuse.vmx"

(
    cd "${BUILD}"
    rm -f "${NAME}.zip"
    python3 - "${NAME}" "${NAME}.zip" <<'PY'
import os
import sys
import zipfile

name = sys.argv[1]
out = sys.argv[2]
with zipfile.ZipFile(out, "w", compression=zipfile.ZIP_DEFLATED, compresslevel=9) as zf:
    for root, _, files in os.walk(name):
        for file in sorted(files):
            path = os.path.join(root, file)
            zf.write(path, os.path.relpath(path, "."))
PY
)

echo "wrote ${BUILD}/${NAME}.zip"
