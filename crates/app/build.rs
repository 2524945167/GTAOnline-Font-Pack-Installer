fn main() {
    // tauri-build only watches the config, so a changed icon would otherwise keep the old one.
    println!("cargo:rerun-if-changed=icons");
    tauri_build::build();
}
