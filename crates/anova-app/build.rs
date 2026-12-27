fn main() {
    #[cfg(windows)]
    {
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
