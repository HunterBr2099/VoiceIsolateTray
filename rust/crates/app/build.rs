use std::path::PathBuf;

fn main() {
    let manifest_dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let repo_root = manifest_dir
        .parent()
        .and_then(|p| p.parent())
        .and_then(|p| p.parent())
        .expect("repo root");

    let icon_path = repo_root.join("assets/app.ico");
    let app_manifest = manifest_dir.join("app.manifest");

    println!("cargo:rerun-if-changed={}", icon_path.display());
    println!("cargo:rerun-if-changed={}", app_manifest.display());

    let mut res = winres::WindowsResource::new();
    if icon_path.exists() {
        res.set_icon(icon_path.to_str().unwrap());
    }
    res.set_manifest_file(app_manifest.to_str().unwrap());
    res.compile().expect("failed to compile Windows resources");
}
