//! `FRUKI_ANFITRIAO_LIB_DIR`: a pasta `anfitriao` da saída do `../construir.sh`. As outras três são dos crates de que este depende.
fn main() {
    println!("cargo:rerun-if-env-changed=FRUKI_ANFITRIAO_LIB_DIR");
    let pasta = std::env::var("FRUKI_ANFITRIAO_LIB_DIR").expect("rode antes o ../construir.sh e aponte FRUKI_ANFITRIAO_LIB_DIR");
    let windows = std::env::var("CARGO_CFG_TARGET_OS").unwrap() == "windows";
    let lib = std::path::Path::new(&pasta).join(if windows { "fruki_anfitriao.lib" } else { "libfruki_anfitriao.a" });
    assert!(lib.is_file(), "falta {}", lib.display());
    println!("cargo:rerun-if-changed={}", lib.display());
    println!("cargo:rustc-link-search=native={pasta}");
    println!("cargo:rustc-link-lib=static=fruki_anfitriao");
    if windows {
        println!("cargo:rustc-link-lib=dylib=dxgi");
    }
}
