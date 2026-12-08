fn main() {
    // Fluent on every platform, so the window looks the same everywhere. Text comes from
    // locales/*.json through the T global (src/i18n.rs), not from Slint's @tr.
    let config = slint_build::CompilerConfiguration::new().with_style("fluent".into());
    slint_build::compile_with_config("ui/app.slint", config).expect("compile the Slint UI");
    println!("cargo:rerun-if-changed=../assets/icons/abmpt.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        winresource::WindowsResource::new()
            .set_icon("../assets/icons/abmpt.ico")
            .set("ProductName", "ABMPT")
            .set("FileDescription", "ABMPT desktop status and console")
            .set("OriginalFilename", "abmpt-gui.exe")
            .compile()
            .expect("embed the Windows icon and version resources");
    }
}
