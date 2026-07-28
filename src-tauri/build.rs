fn main() {
    #[cfg(target_os = "macos")]
    {
        println!("cargo:rerun-if-changed=native/macos_process_tap.mm");
        println!("cargo:rerun-if-changed=native/macos_encoded_output.mm");
        cc::Build::new()
            .cpp(true)
            .file("native/macos_process_tap.mm")
            .file("native/macos_encoded_output.mm")
            .flag("-std=c++17")
            .flag("-fobjc-arc")
            .flag("-mmacosx-version-min=14.2")
            .compile("soundmixer_macos_process_tap");
        println!("cargo:rustc-link-lib=framework=CoreAudio");
        println!("cargo:rustc-link-lib=framework=AudioToolbox");
        println!("cargo:rustc-link-lib=framework=Foundation");
    }
    tauri_build::build()
}
