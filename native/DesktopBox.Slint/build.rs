fn main() {
    slint_build::compile_with_config(
        "ui/desktop-box.slint",
        slint_build::CompilerConfiguration::new().with_style("fluent".into()),
    )
    .expect("Slint UI 编译失败");
    println!("cargo:rerun-if-changed=desktopbox-slint.manifest");
    // Set awareness before our first monitor query, not only when Winit
    // eventually creates a window. Embed directly with the MSVC linker.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows")
        && std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc")
    {
        let manifest = std::path::PathBuf::from(
            std::env::var_os("CARGO_MANIFEST_DIR").expect("缺少 CARGO_MANIFEST_DIR"),
        )
        .join("desktopbox-slint.manifest");
        println!("cargo:rustc-link-arg-bins=/MANIFEST:EMBED");
        println!(
            "cargo:rustc-link-arg-bins=/MANIFESTINPUT:{}",
            manifest.display()
        );
    }
}
