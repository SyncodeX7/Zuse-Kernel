#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
BUILD="${BUILD:-${ROOT}/build}"
IMAGE="${BUILD}/esp.img"
ISO="${ISO:-}"
OVMF_CODE=""
OVMF_VARS=""

for candidate in \
    /usr/share/edk2/x64/OVMF_CODE.4m.fd \
    /usr/share/edk2-ovmf/x64/OVMF_CODE.4m.fd \
    /usr/share/OVMF/OVMF_CODE.fd \
    /usr/share/ovmf/x64/OVMF_CODE.fd \
    /usr/share/edk2/ovmf/OVMF_CODE.fd; do
    if [[ -f "${candidate}" ]]; then
        OVMF_CODE="${candidate}"
        break
    fi
done

for candidate in \
    /usr/share/edk2/x64/OVMF_VARS.4m.fd \
    /usr/share/edk2-ovmf/x64/OVMF_VARS.4m.fd \
    /usr/share/OVMF/OVMF_VARS.fd \
    /usr/share/ovmf/x64/OVMF_VARS.fd \
    /usr/share/edk2/ovmf/OVMF_VARS.fd; do
    if [[ -f "${candidate}" ]]; then
        OVMF_VARS="${candidate}"
        break
    fi
done

if [[ -z "${OVMF_CODE}" ]]; then
    echo "could not find OVMF firmware" >&2
    exit 1
fi

if [[ -n "${ISO}" && ! -f "${ISO}" ]]; then
    echo "iso image is missing: ${ISO}" >&2
    exit 1
fi

if [[ -z "${ISO}" && ! -f "${IMAGE}" ]]; then
    echo "disk image is missing: ${IMAGE}" >&2
    exit 1
fi

ARGS=(
    -machine q35
    -m 512
    -net none
)

if [[ -n "${ISO}" ]]; then
    ARGS+=(
        -drive "if=none,id=cdrom,file=${ISO},format=raw"
        -device ide-cd,drive=cdrom
    )
else
    ARGS+=(
        -drive "if=none,id=esp,file=${IMAGE},format=raw"
        -device virtio-blk-pci,drive=esp
    )
fi

if [[ -e /dev/kvm ]] && [[ -w /dev/kvm ]]; then
    ARGS+=(-enable-kvm -cpu host)
fi

if [[ -n "${OVMF_VARS}" ]]; then
    VARS="${BUILD}/OVMF_VARS.fd"
    if [[ ! -f "${VARS}" ]]; then
        cp "${OVMF_VARS}" "${VARS}"
    fi
    ARGS+=(
        -drive "if=pflash,format=raw,readonly=on,file=${OVMF_CODE}"
        -drive "if=pflash,format=raw,file=${VARS}"
    )
else
    ARGS+=(-bios "${OVMF_CODE}")
fi

if [[ "${HEADLESS:-0}" == "1" ]]; then
    ARGS+=(-display none -serial stdio -monitor none)
else
    ARGS+=(-serial "file:${BUILD}/serial.log")
fi

exec qemu-system-x86_64 "${ARGS[@]}" "$@"
