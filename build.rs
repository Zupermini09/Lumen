// The icon and version of Lumen.exe.
fn main() {
    println!("cargo:rerun-if-changed=assets/icon/lumen.ico");
    #[cfg(windows)]
    {
        let mut resource = winresource::WindowsResource::new();
        resource.set_icon("assets/icon/lumen.ico").set("ProductName", "Lumen").set("FileDescription", "Lumen");
        resource.compile().expect("Windows resources");
    }
}
