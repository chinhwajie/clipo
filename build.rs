fn main() {
    println!("cargo:rerun-if-changed=migrations");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        println!("cargo:rerun-if-changed=packaging/windows/clipo.rc");
        println!("cargo:rerun-if-changed=packaging/windows/clipo.ico");
        println!("cargo:rerun-if-changed=packaging/windows/clipo-tray.ico");
        // GPUI provides the application manifest. This resource supplies the icons.
        embed_resource::compile("packaging/windows/clipo.rc", embed_resource::NONE)
            .manifest_required()
            .unwrap();
    }
}
