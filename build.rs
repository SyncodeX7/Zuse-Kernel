use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    let manifest = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let out = PathBuf::from(env::var("OUT_DIR").unwrap());
    let user = manifest.join("user");
    let target = manifest.join("target").join("user");

    println!("cargo:rerun-if-changed=user/Cargo.toml");
    println!("cargo:rerun-if-changed=user/link.ld");
    println!("cargo:rerun-if-changed=user/src/main.rs");
    println!("cargo:rerun-if-changed=user/src/bin/hello.rs");
    println!("cargo:rerun-if-changed=user/src/bin/linux.rs");
    println!("cargo:rerun-if-changed=user/.cargo/config.toml");

    let cargo = env::var("CARGO").unwrap_or_else(|_| "cargo".to_string());
    let status = Command::new(cargo)
        .current_dir(&user)
        .args(["build", "--release", "--target", "x86_64-unknown-none"])
        .env("CARGO_TARGET_DIR", &target)
        .env_remove("CARGO_ENCODED_RUSTFLAGS")
        .env(
            "RUSTFLAGS",
            "-C relocation-model=static -C code-model=large -C link-arg=-Tlink.ld -C link-arg=-no-pie",
        )
        .status()
        .expect("could not build the init program");

    if !status.success() {
        panic!("the init program failed to build");
    }

    for name in ["init", "hello", "probe", "linux"] {
        let binary = target.join("x86_64-unknown-none/release").join(name);
        let data = fs::read(&binary).expect("could not read a user program");
        fs::write(out.join(format!("{name}.elf")), data).expect("could not stage a user program");
    }
}
