//! Embed the supplied Glint icon in the executable, without runtime asset paths.
use std::{env, fs, path::PathBuf, process::Command};

fn resource_compiler() -> PathBuf {
    if let Some(rc) = env::var_os("RC") {
        return PathBuf::from(rc);
    }
    if let Some(path) = env::var_os("PATH") {
        for dir in env::split_paths(&path) {
            let candidate = dir.join("rc.exe");
            if candidate.is_file() {
                return candidate;
            }
        }
    }
    let sdk = env::var_os("WindowsSdkDir")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(env::var_os("ProgramFiles(x86)").expect("Windows SDK location"))
                .join("Windows Kits/10")
        });
    let arch = match env::var("PROCESSOR_ARCHITECTURE").as_deref() {
        Ok("ARM64") => "arm64",
        Ok("x86") => "x86",
        _ => "x64",
    };
    let mut versions = Vec::new();
    for entry in fs::read_dir(sdk.join("bin"))
        .expect("Windows SDK bin folder")
        .flatten()
    {
        let path = entry.path().join(arch).join("rc.exe");
        if path.is_file() {
            let version: Vec<u32> = entry
                .file_name()
                .to_string_lossy()
                .split('.')
                .filter_map(|n| n.parse().ok())
                .collect();
            versions.push((version, path));
        }
    }
    versions.sort_by(|a, b| a.0.cmp(&b.0));
    versions
        .pop()
        .expect("Install the Windows SDK resource compiler, or set RC")
        .1
}

fn main() {
    println!("cargo:rerun-if-env-changed=RC");
    println!("cargo:rerun-if-env-changed=WindowsSdkDir");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=../glint-platform/assets/icons/glint.ico");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let icon = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap())
        .join("../glint-platform/assets/icons/glint.ico")
        .canonicalize()
        .unwrap();
    let path = icon.to_string_lossy();
    let path = path
        .strip_prefix(r"\\?\")
        .unwrap_or(&path)
        .replace('\\', "/");
    let script = out.join("glint-icon.rc");
    fs::write(&script, format!("1 ICON \"{path}\"\n")).unwrap();
    if env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("gnu") {
        let resource = out.join("glint-icon.o");
        let status = Command::new(env::var_os("WINDRES").unwrap_or_else(|| "windres".into()))
            .args(["-i"])
            .arg(&script)
            .args(["-o"])
            .arg(&resource)
            .status()
            .unwrap();
        assert!(status.success(), "Compiling the Glint icon resource failed");
        println!("cargo:rustc-link-arg-bin=glint={}", resource.display());
    } else {
        let resource = out.join("glint-icon.res");
        let status = Command::new(resource_compiler())
            .args(["/nologo", "/fo"])
            .arg(&resource)
            .arg(&script)
            .status()
            .unwrap();
        assert!(status.success(), "Compiling the Glint icon resource failed");
        println!("cargo:rustc-link-arg-bin=glint={}", resource.display());
    }
}
