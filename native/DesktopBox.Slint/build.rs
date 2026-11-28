fn main() {
    slint_build::compile_with_config(
        "ui/desktop-box.slint",
        slint_build::CompilerConfiguration::new().with_style("fluent".into()),
    )
    .expect("Slint UI 编译失败");
    println!("cargo:rerun-if-changed=desktopbox-slint.manifest");
    println!("cargo:rerun-if-changed=desktopbox-slint.rc");
    println!("cargo:rerun-if-changed=../DesktopBox.Native/assets/desktopbox.ico");
    // Set awareness before our first monitor query, not only when Winit
    // eventually creates a window. Embed directly with the MSVC linker.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows")
        && std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc")
    {
        let manifest = std::path::PathBuf::from(
            std::env::var_os("CARGO_MANIFEST_DIR").expect("缺少 CARGO_MANIFEST_DIR"),
        )
        .join("desktopbox-slint.manifest");
        let resource =
            std::path::PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR 未设置"))
                .join("desktopbox-slint.res");
        let status = std::process::Command::new("rc.exe")
            .args(["/nologo", "/fo"])
            .arg(&resource)
            .arg("desktopbox-slint.rc")
            .status()
            .expect("缺少 Windows SDK rc.exe，请在 MSVC 开发者环境构建");
        assert!(status.success(), "托盘图标资源编译失败");
        println!("cargo:rustc-link-arg-bins={}", resource.display());
        println!("cargo:rustc-link-arg-bins=/MANIFEST:EMBED");
        println!(
            "cargo:rustc-link-arg-bins=/MANIFESTINPUT:{}",
            manifest.display()
        );
    }
}
