fn main() {
    println!("cargo:rerun-if-changed=migrations");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        println!("cargo:rerun-if-changed=packaging/windows/clipo.rc");
        println!("cargo:rerun-if-changed=packaging/windows/clipo.ico");
        println!("cargo:rerun-if-changed=packaging/windows/clipo-tray.ico");
        // GPUI provides the application manifest.
        let version = concat!(
            env!("CARGO_PKG_VERSION_MAJOR"),
            ",",
            env!("CARGO_PKG_VERSION_MINOR"),
            ",",
            env!("CARGO_PKG_VERSION_PATCH"),
            ",0",
        );
        embed_resource::compile(
            "packaging/windows/clipo.rc",
            [
                format!("CLIPO_VERSION={version}"),
                format!("CLIPO_VERSION_TEXT=\"{}\"", env!("CARGO_PKG_VERSION")),
            ],
        )
        .manifest_required()
        .unwrap();
    }
}
