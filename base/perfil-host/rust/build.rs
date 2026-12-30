fn main() {
    let dir = std::env::var("FRUKI_PERFIL_LIB_DIR").expect("compile perfil-host archive first");
    println!("cargo:rerun-if-env-changed=FRUKI_PERFIL_LIB_DIR");
    let os = std::env::var("CARGO_CFG_TARGET_OS").unwrap();
    let archive = match os.as_str() {
        "linux" => "libfruki_perfil_host.a",
        "windows" => "fruki_perfil_host.lib",
        _ => panic!("perfil host not validated for {os}"),
    };
    let path = std::path::Path::new(&dir).join(archive);
    assert!(path.is_file(), "missing {}", path.display());
    println!("cargo:rerun-if-changed={}", path.display());
    println!("cargo:rustc-link-search=native={dir}");
    println!("cargo:rustc-link-lib=static=fruki_perfil_host");
    if os == "linux" {
        println!("cargo:rustc-link-lib=dylib=HttpClient.Linux");
        println!("cargo:rustc-link-lib=dylib=stdc++");
    } else {
        for lib in ["winhttp", "ws2_32", "crypt32", "shlwapi", "advapi32", "ole32", "ntdll", "userenv"] {
            println!("cargo:rustc-link-lib={lib}");
        }
    }
}
