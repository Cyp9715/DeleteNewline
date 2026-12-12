fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let icon = "../Delete Newline/Assets/favicon_64x64.ico";
    let manifest = "../Delete Newline/app.manifest";
    println!("cargo:rerun-if-changed={icon}");
    println!("cargo:rerun-if-changed={manifest}");
    winresource::WindowsResource::new()
        .set_icon(icon)
        .set_manifest_file(manifest)
        .set("ProductName", "Delete Newline")
        .set("CompanyName", "Cyp Soft")
        .set("FileDescription", "Delete Newline")
        .compile()
        .expect("Windows SDK resource compiler");
}
