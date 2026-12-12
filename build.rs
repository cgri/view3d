//! Embeds the application icon and version information into the Windows executable.

fn main() {
    println!("cargo:rerun-if-changed=assets/view3d.ico");
    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        // Resource id 1: also used by the window (see main.rs) and by file associations.
        res.set_icon_with_id("assets/view3d.ico", "1");
        res.set("FileDescription", "view3d 3D model viewer");
        res.set("ProductName", "view3d");
        if let Err(e) = res.compile() {
            println!("cargo:warning=cannot embed Windows resources: {e}");
        }
    }
}
