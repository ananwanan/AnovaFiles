fn main() {
    #[cfg(windows)]
    {
        // Keep browsing and recovery available without optional media support.
        // The preview worker checks both libraries before the first media call.
        println!("cargo:rustc-link-arg-bins=delayimp.lib");
        println!("cargo:rustc-link-arg-bins=/DELAYLOAD:mfplat.dll");
        println!("cargo:rustc-link-arg-bins=/DELAYLOAD:mfreadwrite.dll");
        println!("cargo:rerun-if-changed=app.rc");
        println!("cargo:rerun-if-changed=../../assets/AnovaFiles.ico");
        embed_resource::compile(
            "app.rc",
            [
                concat!("MAJOR=", env!("CARGO_PKG_VERSION_MAJOR")),
                concat!("MINOR=", env!("CARGO_PKG_VERSION_MINOR")),
                concat!("PATCH=", env!("CARGO_PKG_VERSION_PATCH")),
            ],
        )
        .manifest_required()
        .expect("Windows SDK resource compilation failed");
    }
}
