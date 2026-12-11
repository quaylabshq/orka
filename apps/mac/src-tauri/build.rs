use std::{env, path::PathBuf, process::Command};

fn main() {
    let manifest_dir = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap());
    // Windows has no bundled connector, so its build does not need archive tools.
    if !matches!(env::var("CARGO_CFG_TARGET_OS").as_deref(), Ok("windows")) {
        let repository = manifest_dir.join("../../..");
        let plugin = repository.join("plugins/orka");
        let out_dir = PathBuf::from(env::var_os("OUT_DIR").unwrap());
        for input in [
            plugin.clone(),
            repository.join("LICENSE"),
            repository.join("licenses/Orka-MIT.txt"),
        ] {
            println!("cargo:rerun-if-changed={}", input.display());
        }
        let mut package = Command::new("node");
        package
            .arg(plugin.join("scripts/package.mjs"))
            .arg(out_dir.join("orka-plugin.zip"));
        if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("linux") {
            let bridge = "/usr/bin/orka";
            package.arg(bridge);
            println!("cargo:rustc-env=ORKA_LINUX_PLUGIN_BRIDGE={bridge}");
        }
        let status = package
            .status()
            .expect("Node.js is required to build the bundled Orka plugin");
        assert!(status.success(), "Bundled Orka plugin packaging failed");
    }

    tauri_build::build();
    println!("cargo:rerun-if-changed=icons");
}
