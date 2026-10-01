use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

fn main() {
    println!("cargo:rerun-if-changed=desktopbox-native.rc");
    println!("cargo:rerun-if-changed=desktopbox-native.manifest");
    println!("cargo:rerun-if-changed=assets/desktopbox.ico");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows")
        || env::var_os("CARGO_FEATURE_WINDOWS_PLATFORM").is_none()
    {
        return;
    }

    let rc = find_resource_compiler().expect("找不到 Windows SDK rc.exe");
    let output = PathBuf::from(env::var_os("OUT_DIR").expect("OUT_DIR 未设置"))
        .join("desktopbox-native.res");
    let source = Path::new(&env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR 未设置"))
        .join("desktopbox-native.rc");
    let status = Command::new(rc)
        .arg("/nologo")
        .arg("/fo")
        .arg(&output)
        .arg(source)
        .status()
        .expect("启动 rc.exe 失败");
    assert!(status.success(), "编译 Windows 资源失败");
    println!("cargo:rustc-link-arg-bins={}", output.display());
}

fn find_resource_compiler() -> Option<PathBuf> {
    if let Some(root) = env::var_os("WindowsSdkVerBinPath") {
        let candidate = PathBuf::from(root).join(target_sdk_arch()).join("rc.exe");
        if candidate.is_file() {
            return Some(candidate);
        }
    }

    let program_files = env::var_os("ProgramFiles(x86)")?;
    let sdk_bin = PathBuf::from(program_files)
        .join("Windows Kits")
        .join("10")
        .join("bin");
    let mut versions = fs::read_dir(sdk_bin)
        .ok()?
        .filter_map(Result::ok)
        .filter(|entry| entry.path().is_dir())
        .collect::<Vec<_>>();
    versions.sort_by_key(|entry| entry.file_name());
    versions.reverse();
    versions
        .into_iter()
        .map(|entry| entry.path().join(target_sdk_arch()).join("rc.exe"))
        .find(|candidate| candidate.is_file())
}

fn target_sdk_arch() -> &'static str {
    match env::var("CARGO_CFG_TARGET_ARCH").as_deref() {
        Ok("x86") => "x86",
        Ok("aarch64") => "arm64",
        _ => "x64",
    }
}
