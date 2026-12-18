# Zuse

A Unix-like kernel for x86_64, written in Rust. The end goal is a small but complete POSIX system that boots to a usable shell. Redox is the main source of ideas: keep the structure simple, write it all in Rust, and make the interfaces explicit.

Named after Konrad Zuse, who built the Z3, the first programmable, fully automatic digital computer.

Zuse boots as a UEFI application, takes over the machine, sets up its own page tables and interrupt handlers, and starts a small init program in ring 3. That init is a shell: it reads commands from the keyboard or serial port and talks to the kernel through `int 0x80`. If it exits, the kernel drops back to a built-in recovery shell.

## What Works

- booting through Zuse Bootloader
- leaving UEFI boot services and owning the hardware directly
- a GDT with kernel and user segments, a TSS, and an IDT
- a 16 GiB identity direct map built from 2 MiB pages
- a first-fit heap with splitting and coalescing
- the native framebuffer console, with COM1 mirrored alongside it
- PIC remapping, a 100 Hz PIT, PS/2 keyboard input, and the RTC
- an in-memory filesystem with directories and files
- an ELF64 loader and ring-3 user programs
- a syscall interface for files, the console, time, processes, and exit
- a process table with parent/child links and remembered exit codes
- separate address spaces and kernel stacks for every process
- a round-robin scheduler driven by the timer interrupt
- a user shell with common file and system commands
- running programs from the filesystem, with their exit status returned to the parent
- replacing a running image in place with `exec`
- a small `/bin/hello` program used to exercise spawning
- no-execute and write-xor-execute for user code, data, and stack
- a guard page below every user stack
- SMEP and SMAP when the cpu supports them, with explicit user-copy windows
- a faulting user process dies alone instead of taking the kernel down
- per-process page tables without the kernel direct map, entered through a small shared trampoline
- verified boot, with the loader pinning the kernel digest before it runs
- kernel text and rodata mapped read-only, and the rest of the image non-executable
- page tables and kernel stacks reclaimed on exit and exec
- a small Linux ABI entry through `syscall` and `int 0x81`

Spawning a child blocks the parent until it exits, so the shell still feels sequential. The scheduler and per-process state are in place for background work, and the filesystem lives entirely in memory. Those are the next pieces.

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
`int 0x81` kept as a second entry for testing. The calls wired up so far are
read, write, open, close, lseek, getpid, getppid, uname, getcwd, chdir, mkdir,
unlink, arch_prctl, and exit/exit_group; a few compatibility calls return zero,
and everything else returns `ENOSYS`. Programs still have to be static ELF64
images built for this layout. There is no dynamic loader, fork, signals, pipes,
or termios yet.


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
sudo pacman -S rustup nasm lld qemu-system-x86 edk2-ovmf dosfstools mtools
rustup target add x86_64-unknown-uefi x86_64-unknown-none
```

Build the kernel only:

```
make kernel
```

Build a 64 MiB FAT image with the bootloader, kernel, and loader config:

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

The image ends up at `build/esp.img`. The bootloader menu waits three seconds and then starts `\EFI\Zuse\KERNEL.EFI`.

## Layout

```
src/main.rs            entry point and panic handler
src/uefi/              firmware tables, console, keyboard, load options
src/arch/x86_64/       gdt, idt, interrupts, timer, keyboard, serial, rtc, cpu guards, syscall entry
src/mem/               heap, frame allocator, memory map, page tables
src/console/           native framebuffer and console switching
src/elf.rs             ELF64 loader
src/process.rs         process table, scheduler, and the ring-3 entry path
src/syscall.rs         syscall dispatch for int 0x80, int 0x81, and syscall
src/vfs.rs             in-memory filesystem
src/shell.rs           the in-kernel recovery shell
user/                  the ring-3 init program and its own shell
boot/                  loader configuration copied into the image
scripts/               image and QEMU helpers
```

## License

GPLv3 or later. See LICENSE.
