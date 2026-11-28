fn main() {
    println!("cargo:rerun-if-changed=assets/logo.ico");

    #[cfg(windows)]
    {
        let ico_path = std::path::Path::new("assets").join("logo.ico");
        if ico_path.exists() {
            let mut res = winresource::WindowsResource::new();
            res.set_icon("assets/logo.ico");
            res.set("ProductName", "Fluent Media Player");
            res.set("FileDescription", "Fluent Media Player - Modern Windows Video Player");
            res.set("CompanyName", "Fluent Media Player");
            res.set("LegalCopyright", "Copyright (c) 2026 Fluent Media Player");
            res.set("OriginalFilename", "FluentMediaPlayer.exe");
            if let Err(err) = res.compile() {
                println!("cargo:warning=Failed to embed Windows icon resource: {err}");
            }
        }
    }
}
