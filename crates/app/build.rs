//! Embeds the Slater icon and version info into the Windows exe, so Explorer,
//! the taskbar and Alt-Tab show it. Does nothing on other platforms.

fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let mut res = winresource::WindowsResource::new();
    res.set_icon("../../branding/slate.ico");
    res.set("ProductName", "Slater");
    res.set("FileDescription", "Slater");
    if let Err(e) = res.compile() {
        // A missing resource compiler must not break the build; the exe just has no icon.
        println!("cargo:warning=could not embed the icon: {e}");
    }
}
