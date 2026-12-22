fn main() {
    println!("cargo:rerun-if-changed=icon.ico");
    println!("cargo:rerun-if-changed=launcher.manifest");
    winresource::WindowsResource::new()
        .set_icon("icon.ico")
        .set_manifest_file("launcher.manifest")
        .set("ProductName", "Duomp Launcher")
        .set("FileDescription", "Duomp Launcher")
        .compile()
        .expect("the icon and manifest");
}
