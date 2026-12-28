#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
BUILD="${BUILD:-${ROOT}/build}"
TARGET="${TARGET:-x86_64-unknown-uefi}"
PROFILE="${PROFILE:-release}"
BOOTLOADER="${BOOTLOADER:-${ROOT}/../Zuse-Bootloader}"

KERNEL="${ROOT}/target/${TARGET}/${PROFILE}/zuse.efi"
LOADER="${BOOTLOADER}/build/BOOTX64.EFI"
ESP="${BUILD}/esp"
ESP_IMAGE="${BUILD}/esp.fat"
IMAGE="${BUILD}/esp.img"

if [[ ! -f "${KERNEL}" ]]; then
    echo "kernel is not built: ${KERNEL}" >&2
    exit 1
fi

if [[ ! -d "${BOOTLOADER}" ]]; then
    echo "bootloader is missing: ${BOOTLOADER}" >&2
    exit 1
fi

KERNEL_HASH="$(sha256sum "${KERNEL}" | cut -d' ' -f1)"
rm -f "${BOOTLOADER}/build/bootx64.o"
if ! make -C "${BOOTLOADER}" KERNEL_HASH="${KERNEL_HASH}" >/dev/null; then
    echo "could not build the bootloader" >&2
    exit 1
fi

if [[ ! -f "${LOADER}" ]]; then
    echo "bootloader is not built: ${LOADER}" >&2
    exit 1
fi

rm -rf "${ESP}"
mkdir -p "${ESP}/EFI/BOOT" "${ESP}/EFI/Zuse" "${ESP}/loader/entries"
cp "${LOADER}" "${ESP}/EFI/BOOT/BOOTX64.EFI"
cp "${KERNEL}" "${ESP}/EFI/Zuse/KERNEL.EFI"
if [[ -f "${BUILD}/python.elf" ]]; then
    cp "${BUILD}/python.elf" "${ESP}/EFI/Zuse/PYTHON.ELF"
    printf '\003' | dd of="${ESP}/EFI/Zuse/PYTHON.ELF" bs=1 seek=7 conv=notrunc status=none
fi
cp "${ROOT}/boot/loader.conf" "${ESP}/loader/loader.conf"
cp "${ROOT}/boot/zuse.conf" "${ESP}/loader/entries/zuse.conf"

rm -f "${ESP_IMAGE}"
truncate -s 62M "${ESP_IMAGE}"
mkfs.vfat -F 32 -n ZUSE "${ESP_IMAGE}" >/dev/null
mcopy -i "${ESP_IMAGE}" -s "${ESP}"/* ::/

rm -f "${IMAGE}"
truncate -s 128M "${IMAGE}"
printf 'label: gpt\nstart=2048, size=126976, type=U, bootable\nstart=129024, type=L\n' | sfdisk "${IMAGE}" >/dev/null
dd if="${ESP_IMAGE}" of="${IMAGE}" bs=1M seek=1 conv=notrunc status=none

echo "wrote ${IMAGE}"
