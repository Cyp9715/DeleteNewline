fn main() {
    println!("cargo:rerun-if-changed=Delete Newline/Assets/favicon_64x64.ico");
    winresource::WindowsResource::new()
        .set_icon("Delete Newline/Assets/favicon_64x64.ico")
        .set("ProductName", "Delete Newline")
        .set("CompanyName", "Cyp Soft")
        .set("FileDescription", "Delete Newline · GPUI")
        .compile()
        .expect("Windows SDK resource compiler");
}
