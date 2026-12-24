// Puts the icon and version details into skyshot.exe.
// The icon file is made by the app itself, built with `--features selftest`:
// `skyshot --make-ico assets\skyshot.ico`.
fn main() {
    println!("cargo:rerun-if-changed=assets/skyshot.ico");
    // (only the Windows program carries these)
    if std::env::var_os("CARGO_CFG_WINDOWS").is_none() {
        return;
    }
    // (functions that come out the same are kept once, also those that do only after others
    // were folded: a smaller program, nothing else)
    println!("cargo:rustc-link-arg-bins=/OPT:ICF=5");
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
    // An application manifest that says Skyshot runs at the caller's level. Without one,
    // Windows' installer detection sees "Setup" in "Skyshot-Setup.exe" and asks for
    // administrator rights before the program even starts: a consent prompt that no one
    // answers in winget's unattended checks, which failed again and again ("failed to install
    // without user input", "elevatesSelf"). Where administrator rights are needed, Skyshot
    // asks for them itself (setup.rs, `elevated`).
    res.set_manifest(MANIFEST);
    if let Err(e) = res.compile() {
        if release {
            panic!("the icon and version details could not be put into the program: {e}");
        }
        println!("cargo:warning=icon not embedded: {e}");
    }
}

/// Only the execution level: nothing else changes how Windows treats the program.
const MANIFEST: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3">
    <security>
      <requestedPrivileges>
        <requestedExecutionLevel level="asInvoker" uiAccess="false"/>
      </requestedPrivileges>
    </security>
  </trustInfo>
</assembly>
"#;
