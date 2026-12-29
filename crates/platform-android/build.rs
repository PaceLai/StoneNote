use std::{env, path::PathBuf, process::Command};

fn main() {
    if env::var("CARGO_CFG_TARGET_OS").unwrap() != "android" {
        return;
    }
    println!("cargo:rerun-if-changed=src/buffer.c");
    let triple = env::var("TARGET").unwrap();
    let tool = |name: &str| {
        env::var(format!("{name}_{triple}"))
            .or_else(|_| env::var(format!("{name}_{}", triple.replace('-', "_"))))
            .or_else(|_| env::var(format!("TARGET_{name}")))
            .or_else(|_| env::var(name))
            .expect("build Android targets with cargo ndk")
    };
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("buffer.o");
    let status = Command::new(tool("CC"))
        .args(tool("CFLAGS").split_whitespace())
        .args(["-O2", "-fPIC", "-c", "src/buffer.c", "-o"])
        .arg(&out)
        .status()
        .expect("NDK clang");
    assert!(status.success());
    println!("cargo:rustc-link-arg={}", out.display());
    println!("cargo:rustc-link-lib=android");
    println!("cargo:rustc-link-lib=log");
}
