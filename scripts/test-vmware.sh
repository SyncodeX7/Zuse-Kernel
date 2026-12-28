#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
BUILD="${BUILD:-${ROOT}/build}"
VMRUN="${VMRUN:-vmrun}"
HOST_TYPE="${HOST_TYPE:-ws}"
BUNDLE="${BUILD}/zuse-vmware"
WORK="$(mktemp -d "${TMPDIR:-/tmp}/zuse-vmware.XXXXXX")"
VMX="${WORK}/zuse.vmx"
LOG="${WORK}/serial.log"

cleanup() {
    "${VMRUN}" -T "${HOST_TYPE}" stop "${VMX}" hard >/dev/null 2>&1 || true
    rm -rf "${WORK}"
}
trap cleanup EXIT

if ! command -v "${VMRUN}" >/dev/null 2>&1; then
    echo "vmrun is not available" >&2
    exit 1
fi

if [[ ! -f "${BUNDLE}/zuse.vmx" || ! -f "${BUNDLE}/zuse.vmdk" || ! -f "${BUNDLE}/zuse.iso" ]]; then
    echo "vmware bundle is missing a required file: ${BUNDLE}" >&2
    exit 1
fi

cp -a "${BUNDLE}/." "${WORK}/"
rm -f "${LOG}"

boot() {
    rm -f "${LOG}"
    if ! "${VMRUN}" -T "${HOST_TYPE}" start "${VMX}" nogui >/dev/null 2>&1; then
        echo "could not start the vmware vm" >&2
        exit 1
    fi
    for ((i = 0; i < 180; i++)); do
        if grep -aq "zuse:/>" "${LOG}" 2>/dev/null; then
            return 0
        fi
        sleep 0.5
    done
    echo "the vmware vm did not reach the shell" >&2
    tail -20 "${LOG}" >&2
    exit 1
}

stop() {
    "${VMRUN}" -T "${HOST_TYPE}" stop "${VMX}" hard >/dev/null 2>&1 || true
    sleep 1
}

boot
for expected in "zuse kernel 0.1.1" "cpu guards" "display:" "disk: .* on ahci" "filesystem: formatted persistent disk" "zuse user shell" "zuse:/>"; do
    if ! grep -aq -- "${expected}" "${LOG}" 2>/dev/null; then
        echo "the vmware vm did not reach the shell" >&2
        tail -20 "${LOG}" >&2
        exit 1
    fi
done
stop

boot
for expected in "filesystem: persistent (" "zuse:/>"; do
    if ! grep -aq -- "${expected}" "${LOG}" 2>/dev/null; then
        echo "the vmware vm did not mount the persistent filesystem" >&2
        tail -20 "${LOG}" >&2
        exit 1
    fi
done
stop

echo "vmware boot test passed"
