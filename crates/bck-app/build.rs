//! Puts the icon and the program's name into the exe, for Windows' Explorer and taskbar.

fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_WINDOWS").is_ok() {
        let mut exe = winresource::WindowsResource::new();
        exe.set_icon_with_id("assets/icon.ico", "1");
        exe.set("ProductName", "Bloodlines Creation Kit").set("FileDescription", "Bloodlines Creation Kit");
        // without the Windows SDK the program is built all the same, only plainer
        if let Err(e) = exe.compile() {
            println!("cargo:warning=no icon: {e}");
        }
    }
}
