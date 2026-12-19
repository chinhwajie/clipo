fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        println!("cargo:rerun-if-changed=packaging/windows/clipo.rc");
        println!("cargo:rerun-if-changed=packaging/windows/clipo.ico");
        println!("cargo:rerun-if-changed=packaging/windows/clipo.manifest");
        // Keep the resource manifest instead of generating a second one in link.exe.
        if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
            println!("cargo:rustc-link-arg-bin=clipo=/MANIFEST:NO");
        }
        embed_resource::compile("packaging/windows/clipo.rc", embed_resource::NONE)
            .manifest_required()
            .unwrap();
    }
}
