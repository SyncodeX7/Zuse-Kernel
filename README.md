# Zuse

A Unix-like kernel for x86_64, written in Rust. The end goal is a small but complete POSIX system that boots to a usable shell. Redox is the main source of ideas: keep the structure simple, write it all in Rust, and make the interfaces explicit.

Named after Konrad Zuse, who built the Z3, the first programmable, fully automatic digital computer.

Zuse boots as a UEFI application, takes over the machine, sets up its own page tables and interrupt handlers, and starts a small init program in ring 3. That init is a shell: it reads commands from the keyboard or serial port and talks to the kernel through `int 0x80`. If it exits, the kernel drops back to a built-in recovery shell.

## Demo

[![Zuse demo](docs/demo.png)](docs/demo.mp4)

[Watch the demo video](docs/demo.mp4). It covers booting through the loader, the shell, neofetch, process listing, the Linux syscall entry, the guard-page test, filesystem writes, and the recovery shell.

## What Works

- Booting through Zuse Bootloader
- Leaving UEFI boot services and owning the hardware directly
- A GDT with kernel and user segments, a TSS, and an IDT
- A 16 GiB identity direct map built from 2 MiB pages
- A first-fit heap with splitting and coalescing
- The native framebuffer console, with COM1 mirrored alongside it
- PIC remapping, a 100 Hz PIT, PS/2 keyboard input, and the RTC
- A persistent log-structured filesystem on an AHCI SATA disk, with checksummed records and crash-safe replay
- An in-memory filesystem when no data disk is attached
- An ELF64 loader and ring-3 user programs
- A syscall interface for files, the console, time, processes, and exit
- A process table with parent/child links and remembered exit codes
- Separate address spaces and kernel stacks for every process
- A round-robin scheduler driven by the timer interrupt
- Background processes, with `wait` and sleeps that yield the cpu
- A user shell with common file and system commands
- Running programs from the filesystem, with their exit status returned to the parent
- Replacing a running image in place with `exec`
- A small `/bin/hello` program used to exercise spawning
- No-execute and write-xor-execute for user code, data, and stack
- A guard page below every user stack
- SMEP and SMAP when the cpu supports them, with explicit user-copy windows
- A faulting user process dies alone instead of taking the kernel down
- Per-process page tables without the kernel direct map, entered through a small shared trampoline
- Verified boot, with the loader pinning the kernel digest before it runs
- Kernel text and rodata mapped read-only, and the rest of the image non-executable
- Page tables and kernel stacks reclaimed on exit and exec
- A Linux ABI entry through `syscall` and `int 0x81`
- RustPython 0.6.1 running as a static Linux-ABI binary, staged from the ESP as `/bin/python`
- An AHCI disk driver

Starting a program with `run <path> &` returns to the shell right away, and `wait [pid]` collects its exit status. Sleeping and waiting for console input hand the cpu to other runnable processes.

The filesystem mounts the Linux data partition from the GPT disk. On first boot it formats the partition with two alternating log slots; after that, every `mkdir`, file creation, write, truncate, and removal appends a checksummed record. Writes are flushed and the superblock is committed only after the record lands, so a torn tail is ignored on the next boot. When the active log fills, the live tree is compacted into the other slot and the superblock switches over. Built-in binaries under `/bin` are staged from the ESP on every boot and are not written to the log. Booting the ISO without a disk leaves the data partition absent and falls back to an in-memory filesystem.

## Security

Security is the main goal, not an afterthought. The kernel treats every user
pointer as hostile: it checks that the range is inside the user window and
mapped before touching it, and returns `EFAULT` rather than guessing. User
memory is never executable unless the program header says so, no user page is
ever both writable and executable, and the stack keeps a hole below it so a
growing stack hits a wall instead of quietly overwriting the image.

`/bin/probe` is the test for that: it hands the kernel null, kernel-side, and
overflowing pointers, then walks into the guard page. The kernel answers the
first three with `EFAULT` and kills only the offending process on the last one.

The image that boots is verified before it runs. `make image` hashes the kernel
and builds the bootloader with that digest pinned inside it; the loader reads
the kernel once, hashes the same bytes, and passes that buffer to `LoadImage()`.
A kernel that does not match is never started. `make test` covers this by
patching one byte onto the kernel on the ESP and checking that the loader
refuses it.

That still leaves the loader itself and the firmware below it trusted. Inside
the kernel, a user address space no longer carries the direct map: the only
kernel pages it can address are the entry trampoline, the syscall stub, the
GDT, the TSS, and the IDT, all supervisor-only. The trampoline code page is
read-only and executable, its data page is neither. An interrupt taken in ring
3 switches to the kernel page tables before it touches a kernel stack, and the
return path swaps back through the same page. The kernel root mirrors the
active user pml4 entry so syscalls can still read and write user memory through
the usual checked copies.

The kernel image itself gets the same treatment: text is read-only and
executable, rodata is read-only, and data/bss are writable but never
executable.

## Linux ABI

Linux syscall numbers are accepted through the `syscall` instruction, with
`int 0x81` kept as a second entry for testing. Static ELF64 executables and
static PIE images are both supported; PIE images are loaded at a fixed base in
the user window with a Linux-style initial stack containing `argc`, `argv`,
`envp`, and auxiliary vectors. Per-process `FS_BASE` and `GS_BASE` are saved and
restored across context switches, so thread-local storage works.

The calls wired up so far cover process startup and memory (`brk`, `mmap`,
`munmap`, `mprotect`, `mremap`, `arch_prctl`, `set_tid_address`), files and
metadata (`read`, `write`, `open`, `openat`, `close`, `lseek`, `stat`, `fstat`,
`newfstatat`, `access`, `readlink`, `getcwd`, `chdir`, `mkdir`, `rmdir`, `unlink`,
`truncate`, `ftruncate`, `fsync`, `fdatasync`, `sync`, `fcntl`, `ioctl`, `poll`), time and randomness (`nanosleep`, `gettimeofday`,
`clock_gettime`, `time`, `getrandom`), basic signals (`rt_sigaction`,
`rt_sigprocmask`, `sigaltstack`), and exit/exit_group. A few compatibility
calls return zero, and everything else returns `ENOSYS`. There is no dynamic
loader, fork, pipes, or termios yet.

The user shell has a `python [args]` command that spawns `/bin/python` with
quoted arguments, for example:

```
python -V
python -c 'print("hello from python", 1+1)'
```

`/bin/python` is the stripped RustPython binary copied from `build/python.elf`
into the ESP by the image script. The kernel loads it from the ESP before
leaving boot services and registers it as a read-only static file, so it does
not get embedded in the kernel image and a build without the Python artifact
still boots normally.


## Building

The bootloader is a separate repository and needs to sit next to this one:

```
.
├── Zuse Bootloader
└── Zuse-Kernel
```

Both are public:

```
git clone https://github.com/SyncodeX7/Zuse-Bootloader
git clone https://github.com/SyncodeX7/Zuse-Kernel
```

The build calls `make` in the bootloader directory, so its output does not have to exist beforehand.

Install the usual tools on Arch:

```
sudo pacman -S rustup nasm lld qemu-system-x86 edk2-ovmf dosfstools mtools xorriso
rustup target add x86_64-unknown-uefi x86_64-unknown-none
```

The image scripts also use `sfdisk`, `qemu-img`, `xorriso`, and `python3`.

Build the kernel only:

```
make kernel
```

Optionally build RustPython and stage it as `build/python.elf` so the image gets `/bin/python`:

```
make python
```

This needs the RustPython source at `build/RustPython` (the script clones it if it is missing), a Rust toolchain named `1.100.1` with the `x86_64-unknown-linux-musl` target, and `clang`. The script pins the tested RustPython revision. If `build/python.elf` is absent, the image is built without Python.

Build a 128 MiB GPT disk with a 62 MiB EFI System Partition holding the bootloader, kernel, and loader config, plus a 64 MiB data partition for the persistent filesystem:

```
make image
```

Run it in QEMU with a window:

```
make run
```

Run it headless, with the serial port on the current terminal:

```
make headless
```

Run the boot test:

```
make test
```

The image ends up at `build/esp.img`. The bootloader menu waits three seconds and then starts `\EFI\Zuse\KERNEL.EFI`. QEMU attaches the image as a SATA disk on the built-in AHCI controller.

## ISO And VMware

Build a bootable UEFI ISO:

```
make iso
```

It lands at `build/zuse.iso`. `make run-iso` boots it in QEMU and `make headless-iso` does the same on the serial port. An ISO-only boot has no data disk, so its filesystem is memory-only.

Build a VMware VM bundle:

```
make vmware
```

That builds the ISO first and writes `build/zuse-vmware.zip`. Unzip it and open `zuse.vmx` in VMware Workstation. The bundle contains the VMDK disk, `zuse.iso`, and the VMX config; `zuse.iso` is attached as the SATA CD-ROM at `sata0:1`. The VM is set to EFI, one CPU, 512 MiB, a SATA disk, and COM1 logging to `serial.log`. It boots the same GPT disk as QEMU, so files written in one session are still there after a reboot. This was checked with VMware Workstation 26.0.1; `make test-vmware` runs the same boot check headlessly through `vmrun` when it is installed.

Build both release artifacts together:

```
make release
```

## Layout

```
src/main.rs            entry point and panic handler
src/uefi/              firmware tables, console, keyboard, load options
src/arch/x86_64/       gdt, idt, interrupts, timer, keyboard, serial, rtc, cpu guards, syscall entry
src/mem/               heap, frame allocator, memory map, page tables, user VMAs
src/console/           native framebuffer and console switching
src/elf.rs             ELF64 loader for fixed and static PIE executables
src/process.rs         process table, scheduler, and the ring-3 entry path
src/syscall.rs         syscall dispatch for int 0x80, int 0x81, and syscall
src/disk.rs            AHCI SATA driver and block I/O
src/vfs.rs             persistent log-structured filesystem and memory fallback
src/random.rs          rdtsc-seeded random bytes for getrandom and auxv
src/uefi/fs.rs         reads a file from the ESP before boot services are released
src/shell.rs           the in-kernel recovery shell
user/                  the ring-3 init program and its own shell
boot/                  loader configuration copied into the image
scripts/               image, ISO, VMware, and QEMU helpers
```
## Trying Out
I've provided both a VMware disk image (.vmdk) and a .iso file as releases for anyone who wants to try out Zuse. Thanks! :) By the way, this project is still VERY MUCH work in progress. I expect it to take at least a few more years to become at least partially "usable"

## License

GPLv3 or later. See LICENSE.
