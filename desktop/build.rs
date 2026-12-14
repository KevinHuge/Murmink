fn main() {
    println!("cargo:rerun-if-changed=../dist");
    #[cfg(target_os = "macos")]
    {
        println!("cargo:rerun-if-changed=../native/Target.m");
        cc::Build::new()
            .file("../native/Target.m")
            .flag("-fobjc-arc")
            .compile("input_target");
        for s in [
            "AppKit",
            "ApplicationServices",
            "AVFoundation",
            "CoreGraphics",
        ] {
            println!("cargo:rustc-link-lib=framework={s}");
        }
    }
    tauri_build::build()
}
