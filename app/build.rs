fn main() {
    // A feature é opt-in; v6 é dependência do manifesto deste EXE, não ajuste
    // de sistema. O consumidor ainda resolve TaskDialogIndirect dinamicamente
    // e cancela o pedido se ela estiver indisponível.
    if std::env::var_os("CARGO_FEATURE_UI_HOST").is_some() && std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        assert_eq!(std::env::var("CARGO_CFG_TARGET_ARCH").as_deref(), Ok("x86_64"));
        println!("cargo:rustc-link-arg=/MANIFEST:EMBED");
        println!("cargo:rustc-link-arg=/MANIFESTDEPENDENCY:type='win32' name='Microsoft.Windows.Common-Controls' version='6.0.0.0' processorArchitecture='amd64' publicKeyToken='6595b64144ccf1df' language='*'");
    }
}
