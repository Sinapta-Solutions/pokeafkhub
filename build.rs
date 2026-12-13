use std::{env, path::PathBuf, process::Command};

fn build_decoder() {
    println!("cargo:rustc-check-cfg=cfg(hub_vulkan)");
    println!("cargo:rerun-if-changed=runtime/gstreamer/pokehub.c");
    println!("cargo:rerun-if-env-changed=PKG_CONFIG_PATH");
    if env::var_os("CARGO_FEATURE_LIVES_MEDIA").is_none()
        || env::var_os("CARGO_FEATURE_DEV_LOGS").is_none()
        || env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("linux")
        || env::var("HOST") != env::var("TARGET")
    {
        return;
    }
    let flags = Command::new("pkg-config")
        .args(["--cflags", "--libs", "gstreamer-1.0"])
        .output();
    let Some(flags) = flags.ok().filter(|output| output.status.success()) else {
        println!(
            "cargo:warning=GStreamer headers unavailable. Using the packaged software decoder."
        );
        return;
    };
    let output = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("libgsthubvk.so");
    let status = Command::new("cc")
        .args([
            "-shared",
            "-O2",
            "-fPIC",
            "-fvisibility=hidden",
            "-Wall",
            "-Wextra",
            "-Werror",
            "-Wl,-z,relro,-z,now,-z,defs",
            "-o",
        ])
        .arg(output)
        .arg("runtime/gstreamer/pokehub.c")
        .args(
            std::str::from_utf8(&flags.stdout)
                .unwrap()
                .split_whitespace(),
        )
        .status()
        .expect("compile the H.264 decoder adapter");
    assert!(
        status.success(),
        "could not build the H.264 decoder adapter"
    );
    println!("cargo:rustc-cfg=hub_vulkan");
}

fn main() {
    build_decoder();
    println!("cargo:rerun-if-env-changed=POKEAFK_WEBKIT_LIB");
    let packaged = "$ORIGIN/webkit-runtime/lib";
    if let Some(path) = std::env::var_os("POKEAFK_WEBKIT_LIB")
        && let Some(path) = path.to_str()
    {
        println!("cargo:rustc-link-arg=-Wl,--disable-new-dtags,-rpath,{packaged}:{path}");
    } else {
        println!("cargo:rustc-link-arg=-Wl,--disable-new-dtags,-rpath,{packaged}");
    }
}
