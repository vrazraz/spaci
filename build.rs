fn main() {
    #[cfg(windows)]
    {
        let mut res = winres::WindowsResource::new();
        // Prefer a custom icon if provided by the maintainer, otherwise fall back
        // to the Rust default. Place an .ico at assets/icon.ico to override.
        let icon_path = std::path::Path::new("assets/icon.ico");
        if icon_path.exists() {
            res.set_icon(icon_path.to_str().unwrap());
        }
        // Metadata visible in Explorer → Properties → Details
        res.set("FileDescription", "Spaci — disk space visualizer");
        res.set("ProductName", "Spaci");
        res.set("LegalCopyright", "MIT");
        let _ = res.compile();
    }
}
