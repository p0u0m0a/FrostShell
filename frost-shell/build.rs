use std::path::PathBuf;

fn main() {
    let out_dir = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR not set"));
    let profile = std::env::var("PROFILE").unwrap_or_else(|_| "release".to_string());

    let profile_dir = out_dir
        .ancestors()
        .find(|p| p.file_name().and_then(|n| n.to_str()) == Some(profile.as_str()))
        .expect("Failed to locate profile output dir")
        .to_path_buf();
    let dll_path = profile_dir.join("frostshell_tap.dll");

    println!("cargo:rerun-if-changed={}", dll_path.display());
    println!("cargo:rerun-if-changed=FrostShell.exe.manifest");

    if !dll_path.exists() {
        panic!(
            "frostshell_tap.dll not found at {}. Please build `frost-tap` first: cargo build --release -p frost-tap",
            dll_path.display()
        );
    }

    println!("cargo:rustc-env=FROSTSHELL_TAP_DLL_PATH={}", dll_path.display());
}
