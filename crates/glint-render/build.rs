use std::path::{Path, PathBuf};
use std::process::Command;

fn find_fxc() -> PathBuf {
    let kits_root = Path::new(r"C:\Program Files (x86)\Windows Kits\10\bin");
    if let Ok(entries) = std::fs::read_dir(kits_root) {
        let mut versions: Vec<PathBuf> = entries
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.join("x64").join("fxc.exe").is_file())
            .collect();
        versions.sort();
        if let Some(latest) = versions.pop() {
            return latest.join("x64").join("fxc.exe");
        }
    }
    PathBuf::from("fxc.exe")
}

fn compile_shader(fxc: &Path, src: &Path, entry: &str, profile: &str, out: &Path) {
    let status = Command::new(fxc)
        .args([
            "/nologo",
            "/O3",
            "/T",
            profile,
            "/E",
            entry,
            "/Fo",
            out.to_str().expect("valid UTF-8 out path"),
            src.to_str().expect("valid UTF-8 src path"),
        ])
        .status()
        .unwrap_or_else(|e| panic!("Failed to launch fxc at {}: {e}", fxc.display()));
    assert!(
        status.success(),
        "fxc failed compiling {} ({})",
        src.display(),
        entry
    );
}

fn main() {
    let manifest_dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let shader_src = manifest_dir
        .join("..")
        .join("..")
        .join("shaders")
        .join("liquid_glass.hlsl");
    let canonical = std::fs::canonicalize(&shader_src).unwrap_or(shader_src);
    // Strip Windows extended-length \\?\ prefix so Cargo's rerun-if-changed watcher tracks mtime cleanly
    let clean_path = canonical
        .to_string_lossy()
        .trim_start_matches(r"\\?\")
        .to_string();
    println!("cargo:rerun-if-changed={clean_path}");
    println!("cargo:rerun-if-changed=build.rs");

    let out_dir = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let fxc = find_fxc();
    let src_path = Path::new(&clean_path);
    compile_shader(
        &fxc,
        src_path,
        "VSMain",
        "vs_5_0",
        &out_dir.join("liquid_glass_vs.cso"),
    );
    compile_shader(
        &fxc,
        src_path,
        "PSMain",
        "ps_5_0",
        &out_dir.join("liquid_glass_ps.cso"),
    );
}
