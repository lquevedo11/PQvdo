//! `FRUKI_ANFITRIAO_LIB_DIR`: a pasta de saída do `../construir.sh`. No Linux, `FRUKI_HTTP_LIB_DIR`: a da libHttpClient.
fn main() {
    println!("cargo:rerun-if-env-changed=FRUKI_ANFITRIAO_LIB_DIR");
    println!("cargo:rerun-if-env-changed=FRUKI_HTTP_LIB_DIR");
    let pasta = std::env::var("FRUKI_ANFITRIAO_LIB_DIR").expect("rode antes o ../construir.sh e aponte FRUKI_ANFITRIAO_LIB_DIR");
    let windows = std::env::var("CARGO_CFG_TARGET_OS").unwrap() == "windows";
    let lib = std::path::Path::new(&pasta).join(if windows { "fruki_anfitriao.lib" } else { "libfruki_anfitriao.a" });
    assert!(lib.is_file(), "falta {}", lib.display());
    println!("cargo:rerun-if-changed={}", lib.display());
    println!("cargo:rustc-link-search=native={pasta}");
    println!("cargo:rustc-link-lib=static=fruki_anfitriao");
    if windows {
        for l in ["winhttp", "ws2_32", "crypt32", "shlwapi", "advapi32", "ole32", "dxgi"] {
            println!("cargo:rustc-link-lib=dylib={l}");
        }
    } else {
        let http = std::env::var("FRUKI_HTTP_LIB_DIR").expect("aponte FRUKI_HTTP_LIB_DIR para a saída do http/construir-linux.py");
        println!("cargo:rustc-link-search=native={http}");
        println!("cargo:rustc-link-lib=dylib=HttpClient.Linux");
        println!("cargo:rustc-link-lib=dylib=stdc++");
    }
}
