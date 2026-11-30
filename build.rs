// Puts the icon and version details into skyshot.exe.
// The icon file is made by the app itself: `skyshot --make-ico assets\skyshot.ico`.
fn main() {
    println!("cargo:rerun-if-changed=assets/skyshot.ico");
    // (only the Windows program carries these)
    if std::env::var_os("CARGO_CFG_WINDOWS").is_none() {
        return;
    }
    // The version these details carry is what an update is recognised by: a release build
    // without them would be refused by every Skyshot that downloads it. So for a release
    // build their absence stops the build; a debug build only warns.
    let release = std::env::var("PROFILE").map(|p| p == "release").unwrap_or(false);
    if !std::path::Path::new("assets/skyshot.ico").exists() {
        if release {
            panic!("assets/skyshot.ico is missing: make it with `skyshot --make-ico assets\\skyshot.ico`");
        }
        println!("cargo:warning=assets/skyshot.ico is missing: no icon and no version details");
        return;
    }
    let mut res = winresource::WindowsResource::new();
    res.set_icon("assets/skyshot.ico");
    res.set("ProductName", "Skyshot");
    res.set("FileDescription", "Skyshot");
    if let Err(e) = res.compile() {
        if release {
            panic!("the icon and version details could not be put into the program: {e}");
        }
        println!("cargo:warning=icon not embedded: {e}");
    }
}
