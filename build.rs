fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon_with_id("assets/icon.ico", "1");
        res.set("ProductName", "Gravity");
        res.set("FileDescription", "Gravity by BOX\u{b2} Studio");
        res.compile().expect("could not embed the icon");
    }
}
