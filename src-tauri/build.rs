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
    #[cfg(target_os = "windows")]
    {
        println!("cargo:rerun-if-changed=native/windows_encoded_output.cpp");
        cc::Build::new()
            .cpp(true)
            .static_crt(true)
            .file("native/windows_encoded_output.cpp")
            .flag_if_supported("/std:c++17")
            .flag_if_supported("/utf-8")
            .compile("soundmixer_windows_encoded_output");
        println!("cargo:rustc-link-lib=ole32");
        println!("cargo:rustc-link-lib=uuid");
    }
    tauri_build::build()
}
