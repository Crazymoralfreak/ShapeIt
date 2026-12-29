//! Puts the icon and version into the Windows executable.

fn main() {
    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("icons/icon.ico");
        res.set("ProductName", "ShapeIt");
        res.set("FileDescription", "ShapeIt");
        res.set("LegalCopyright", "Copyright 2026 Mityy, Apache-2.0");
        if let Err(e) = res.compile() {
            // A missing resource compiler must not stop a developer build;
            // the release workflow has one.
            println!("cargo:warning=no icon in the executable: {e}");
        }
    }
    println!("cargo:rerun-if-changed=icons/icon.ico");
}
