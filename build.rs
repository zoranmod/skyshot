// Puts the icon and version details into skyshot.exe.
// The icon file is made by the app itself: `skyshot --make-ico assets\skyshot.ico`.
fn main() {
    println!("cargo:rerun-if-changed=assets/skyshot.ico");
    // (only the Windows program carries these)
    if std::env::var_os("CARGO_CFG_WINDOWS").is_none() {
        return;
    }
    if std::path::Path::new("assets/skyshot.ico").exists() {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/skyshot.ico");
        res.set("ProductName", "Skyshot");
        res.set("FileDescription", "Skyshot");
        if let Err(e) = res.compile() {
            println!("cargo:warning=icon not embedded: {e}");
        }
    }
}
