#[cfg(windows)]
fn main() {
    let mut res = winres::WindowsResource::new();
    res.set_icon("assets/app.ico");
    res.set("FileDescription", "QR Studio");
    res.set("ProductName", "QR Studio");
    res.set("CompanyName", "Berkay");
    res.set("LegalCopyright", "Copyright (c) 2026 Berkay");
    let _ = res.compile();
}

#[cfg(not(windows))]
fn main() {}