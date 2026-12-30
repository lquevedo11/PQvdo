fn main() {
    if std::env::var_os("CARGO_FEATURE_BASE_HOST").is_none() {
        return;
    }
    println!("cargo:rerun-if-env-changed=FRUKI_BASE_LIB_DIR");
    let lib = std::env::var("FRUKI_BASE_LIB_DIR")
        .expect("build native Fruki base archive and set FRUKI_BASE_LIB_DIR");
    let os = std::env::var("CARGO_CFG_TARGET_OS").unwrap();
    let archive = match os.as_str() {
        "linux" => "libfruki_base_host.a",
        "windows" => "fruki_base_host.lib",
        _ => panic!("Fruki host base not validated for {os}"),
    };
    let path = std::path::Path::new(&lib).join(archive);
    assert!(path.is_file(), "missing native archive: {}", path.display());
    println!("cargo:rerun-if-changed={}", path.display());
    println!("cargo:rustc-link-search=native={lib}");
    println!("cargo:rustc-link-lib=static=fruki_base_host");
    if os == "linux" {
        println!("cargo:rustc-link-lib=dylib=stdc++");
    } else {
        println!("cargo:rustc-link-lib=advapi32");
        if std::env::var_os("CARGO_FEATURE_UI_HOST").is_some() {
            println!("cargo:rerun-if-env-changed=FRUKI_UI_LIB_DIR");
            let ui = std::env::var("FRUKI_UI_LIB_DIR")
                .expect("build native Fruki UI/XAsync archive and set FRUKI_UI_LIB_DIR");
            let path = std::path::Path::new(&ui).join("fruki_ui_host.lib");
            assert!(path.is_file(), "missing native archive: {}", path.display());
            println!("cargo:rerun-if-changed={}", path.display());
            println!("cargo:rustc-link-search=native={ui}");
            println!("cargo:rustc-link-lib=static=fruki_ui_host");
            // Dependências Win32 do XAsync/libHttpClient fixado. Nenhum
            // componente Fruki HTTP é ligado e nenhuma conexão é executada.
            for lib in ["user32", "winhttp", "ws2_32", "crypt32", "shlwapi", "ole32"] {
                println!("cargo:rustc-link-lib={lib}");
            }
        }
    }
}
