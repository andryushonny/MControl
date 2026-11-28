// The exe's icon on Windows (Explorer, taskbar).
fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    #[cfg(windows)]
    {
        let mut r = winresource::WindowsResource::new();
        r.set_icon("assets/icon.ico");
        if let Err(e) = r.compile() {
            println!("cargo:warning=no icon: {e}");
        }
    }
}
