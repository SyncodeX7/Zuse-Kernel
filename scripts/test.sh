#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
BUILD="${BUILD:-${ROOT}/build}"
LOG="${BUILD}/boot-test.log"

mkdir -p "${BUILD}"
rm -f "${LOG}"

wait_for() {
    local i
    for ((i = 0; i < 400; i++)); do
        if grep -q -- "$2" "$1" 2>/dev/null; then
            return 0
        fi
        sleep 0.2
    done
    return 1
}

(
    wait_for "${LOG}" "zuse:/>"
    sleep 1
    printf 'uname\nneofetch\npid\nppid\nps\nls /\ncat /readme\nrun /bin/hello\nrun /bin/hello &\nsleep 1\nwait\nwait 999\nrun /bin/linux\nrun /bin/probe\nmkdir /tmp/demo\nwrite /tmp/demo/note hello from the fs\ncat /tmp/demo/note\nmkdir /tmp/emptydir\nrmdir /tmp/emptydir\nrmdir /tmp/demo\nwrite /tmp/demo/cut abcdefgh\n'
    if [[ -f "${BUILD}/esp/EFI/Zuse/PYTHON.ELF" ]]; then
        printf 'python -V\npython -c '\''print("python says hello from zuse", 1+1)'\''\n'
        printf 'python -c '\''import os; os.truncate("/tmp/demo/cut", 4); os.sync()'\''\n'
        printf 'python -c '\''import os; fd=os.open("/tmp/demo/ft", os.O_RDWR|os.O_CREAT, 420); os.write(fd, b"123456"); os.ftruncate(fd, 4); os.fsync(fd); os.close(fd)'\''\n'
        printf 'python -c '\''print(open("/tmp/demo/ft","rb").read())'\''\n'
    fi
    printf 'exit\nmem\nuname\n'
    sleep 8
) | timeout 120 env BUILD="${BUILD}" HEADLESS=1 "${ROOT}/scripts/qemu.sh" >"${LOG}" 2>&1 || true

if ! grep -q "zuse kernel 0.1.1" "${LOG}"; then
    echo "the kernel did not start" >&2
    tail -20 "${LOG}" >&2
    exit 1
fi

if ! grep -q "Zuse zuse 0.1.1" "${LOG}"; then
    echo "the shell did not answer uname" >&2
    tail -20 "${LOG}" >&2
    exit 1
fi

if ! grep -q "user@zuse" "${LOG}"; then
    echo "neofetch did not run" >&2
    tail -20 "${LOG}" >&2
    exit 1
fi

if ! grep -q "OS: Zuse 0.1.1" "${LOG}"; then
    echo "neofetch did not report the version" >&2
    tail -20 "${LOG}" >&2
    exit 1
fi

if ! grep -q "memory:" "${LOG}"; then
    echo "the memory report is missing" >&2
    tail -20 "${LOG}" >&2
    exit 1
fi

if ! grep -q "display:" "${LOG}"; then
    echo "the framebuffer console was not set up" >&2
    tail -20 "${LOG}" >&2
    exit 1
fi

if ! grep -q "zuse user shell" "${LOG}"; then
    echo "the user program did not run" >&2
    tail -20 "${LOG}" >&2
    exit 1
fi

if ! grep -q "init exited with status 0" "${LOG}"; then
    echo "the user program did not exit cleanly" >&2
    tail -20 "${LOG}" >&2
    exit 1
fi

if ! grep -q "hello from a spawned program" "${LOG}"; then
    echo "spawning a user program failed" >&2
    tail -20 "${LOG}" >&2
    exit 1
fi

if ! grep -q "exit status 7" "${LOG}"; then
    echo "the spawned program did not return its status" >&2
    tail -20 "${LOG}" >&2
    exit 1
fi

if ! grep -q "started pid" "${LOG}"; then
    echo "the background program did not start" >&2
    tail -20 "${LOG}" >&2
    exit 1
fi

if [ "$(grep -c "hello from a spawned program" "${LOG}")" -lt 2 ]; then
    echo "the background program did not run" >&2
    tail -20 "${LOG}" >&2
    exit 1
fi

if [ "$(grep -c "exit status 7" "${LOG}")" -lt 2 ]; then
    echo "wait did not collect the background exit status" >&2
    tail -20 "${LOG}" >&2
    exit 1
fi

if ! awk '/started pid/ { seen = 1 } seen && /hello from a spawned program/ { ran = 1 } END { exit !ran }' "${LOG}"; then
    echo "the background program did not run before wait" >&2
    tail -20 "${LOG}" >&2
    exit 1
fi

if ! grep -q "wait: no child" "${LOG}"; then
    echo "wait did not report a missing child" >&2
    tail -20 "${LOG}" >&2
    exit 1
fi

if ! grep -q "hello through the syscall instruction" "${LOG}"; then
    echo "the syscall instruction did not work" >&2
    tail -20 "${LOG}" >&2
    exit 1
fi

if ! grep -q "hello through the linux entry" "${LOG}"; then
    echo "the linux syscall entry did not work" >&2
    tail -20 "${LOG}" >&2
    exit 1
fi

if ! grep -q "exit status 42" "${LOG}"; then
    echo "the linux exit group did not return the right status" >&2
    tail -20 "${LOG}" >&2
    exit 1
fi

if ! grep -q "null pointer: -14" "${LOG}"; then
    echo "a bad user pointer was not refused" >&2
    tail -20 "${LOG}" >&2
    exit 1
fi

if ! grep -q "exit status 139" "${LOG}"; then
    echo "a faulting program did not die on its own" >&2
    tail -20 "${LOG}" >&2
    exit 1
fi

if ! grep -q "ppid 0" "${LOG}"; then
    echo "process ids do not point at the right parent" >&2
    tail -20 "${LOG}" >&2
    exit 1
fi

if ! grep -q "pid ppid state" "${LOG}"; then
    echo "the process listing is missing" >&2
    tail -20 "${LOG}" >&2
    exit 1
fi

if ! grep -q "welcome to zuse" "${LOG}"; then
    echo "the root filesystem was not mounted" >&2
    tail -20 "${LOG}" >&2
    exit 1
fi

if ! grep -q "hello from the fs" "${LOG}"; then
    echo "writing and reading a file failed" >&2
    tail -20 "${LOG}" >&2
    exit 1
fi

if ! grep -q "rmdir: cannot remove /tmp/demo" "${LOG}"; then
    echo "rmdir removed a non-empty directory" >&2
    tail -20 "${LOG}" >&2
    exit 1
fi

if ! grep -q "disk: .* on ahci" "${LOG}"; then
    echo "the ahci disk was not found" >&2
    tail -20 "${LOG}" >&2
    exit 1
fi

if ! grep -q "filesystem: formatted persistent disk" "${LOG}"; then
    echo "the data partition was not formatted" >&2
    tail -20 "${LOG}" >&2
    exit 1
fi

if [[ -f "${BUILD}/esp/EFI/Zuse/PYTHON.ELF" ]]; then
    if ! grep -q "RustPython 0.6.1" "${LOG}"; then
        echo "python did not start" >&2
        tail -30 "${LOG}" >&2
        exit 1
    fi

    if ! grep -q "python says hello from zuse 2" "${LOG}"; then
        echo "python did not run the test program" >&2
        tail -30 "${LOG}" >&2
        exit 1
    fi

    if ! grep -q "b'1234'" "${LOG}"; then
        echo "ftruncate or fsync did not work" >&2
        tail -30 "${LOG}" >&2
        exit 1
    fi

    if ! grep -q "exit status 0" "${LOG}"; then
        echo "python did not exit cleanly" >&2
        tail -30 "${LOG}" >&2
        exit 1
    fi
fi

PERSIST_LOG="${BUILD}/persist.log"
rm -f "${PERSIST_LOG}"
(
    wait_for "${PERSIST_LOG}" "zuse:/>"
    sleep 1
    printf 'cat /tmp/demo/note\nls /tmp\nls /tmp/emptydir\n'
    if [[ -f "${BUILD}/esp/EFI/Zuse/PYTHON.ELF" ]]; then
        printf 'cat /tmp/demo/cut\npython -c '\''print(open("/tmp/demo/ft","rb").read())'\''\n'
    fi
    sleep 2
) | timeout 60 env BUILD="${BUILD}" HEADLESS=1 "${ROOT}/scripts/qemu.sh" >"${PERSIST_LOG}" 2>&1 || true

if ! grep -q "filesystem: persistent (" "${PERSIST_LOG}"; then
    echo "the persistent filesystem did not mount on the second boot" >&2
    tail -20 "${PERSIST_LOG}" >&2
    exit 1
fi

if ! grep -q "hello from the fs" "${PERSIST_LOG}"; then
    echo "a file written before reboot did not survive" >&2
    tail -20 "${PERSIST_LOG}" >&2
    exit 1
fi

if ! grep -q "d demo" "${PERSIST_LOG}"; then
    echo "a directory written before reboot did not survive" >&2
    tail -20 "${PERSIST_LOG}" >&2
    exit 1
fi

if [[ -f "${BUILD}/esp/EFI/Zuse/PYTHON.ELF" ]]; then
    if ! grep -q "abc" "${PERSIST_LOG}"; then
        echo "a truncated file did not survive" >&2
        tail -20 "${PERSIST_LOG}" >&2
        exit 1
    fi

    if ! grep -q "b'1234'" "${PERSIST_LOG}"; then
        echo "an ftruncated file did not survive" >&2
        tail -20 "${PERSIST_LOG}" >&2
        exit 1
    fi
fi

if ! grep -q "ls: /tmp/emptydir: no such directory" "${PERSIST_LOG}"; then
    echo "a removed directory came back after reboot" >&2
    tail -20 "${PERSIST_LOG}" >&2
    exit 1
fi

TAMPER="${BUILD}/tamper"
rm -rf "${TAMPER}"
mkdir -p "${TAMPER}/staging"
cp "${BUILD}/esp.img" "${TAMPER}/esp.img"
mcopy -i "${TAMPER}/esp.img@@1048576" ::/EFI/Zuse/KERNEL.EFI "${TAMPER}/staging/KERNEL.EFI"
printf 'x' >> "${TAMPER}/staging/KERNEL.EFI"
mcopy -o -i "${TAMPER}/esp.img@@1048576" "${TAMPER}/staging/KERNEL.EFI" ::/EFI/Zuse/KERNEL.EFI

rm -f "${BUILD}/tamper.log"

(
    wait_for "${BUILD}/tamper.log" "Refusing to boot"
    sleep 1
) | timeout 40 env BUILD="${TAMPER}" HEADLESS=1 "${ROOT}/scripts/qemu.sh" >"${BUILD}/tamper.log" 2>&1 || true

if ! grep -q "Refusing to boot" "${BUILD}/tamper.log"; then
    echo "the bootloader did not reject a modified kernel" >&2
    tail -20 "${BUILD}/tamper.log" >&2
    exit 1
fi

if grep -q "zuse kernel" "${BUILD}/tamper.log"; then
    echo "a modified kernel was started anyway" >&2
    tail -20 "${BUILD}/tamper.log" >&2
    exit 1
fi

echo "boot test passed"
