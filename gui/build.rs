fn main() {
    // Fluent on every platform, so the window looks the same everywhere.
    // Translations: lang/<language>/LC_MESSAGES/abmpt-gui.po, without msgctxt, so one English
    // text has one translation in every component.
    let config = slint_build::CompilerConfiguration::new()
        .with_style("fluent".into())
        .with_bundled_translations("lang")
        .with_default_translation_context(slint_build::DefaultTranslationContext::None);
    slint_build::compile_with_config("ui/app.slint", config).expect("compile the Slint UI");
    println!("cargo:rerun-if-changed=lang");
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
