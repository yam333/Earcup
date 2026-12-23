fn main() {
    slint_build::compile("ui/app.slint").expect("the interface does not compile");
    println!("cargo::rerun-if-changed=icon.ico");
    println!("cargo::rerun-if-changed=earcup.manifest");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        winresource::WindowsResource::new()
            .set_icon("icon.ico")
            .set_manifest_file("earcup.manifest")
            .set("ProductName", "Earcup")
            .set("FileDescription", "Earcup")
            .compile()
            .expect("could not add the icon and the manifest");
    }
}
