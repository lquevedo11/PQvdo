fn main() {
    println!("cargo:rerun-if-env-changed=FRUKI_AUDIO_LIB_DIR");
    let lib = std::env::var("FRUKI_AUDIO_LIB_DIR")
        .expect("build host library first and set FRUKI_AUDIO_LIB_DIR");
    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap();
    let archive = match target_os.as_str() {
        "linux" => "libfruki_audio_host.a",
        "windows" => "fruki_audio_host.lib",
        other => panic!("Fruki host audio not validated for {other}"),
    };
    let path = std::path::Path::new(&lib).join(archive);
    assert!(path.is_file(), "missing native archive: {}", path.display());
    println!("cargo:rerun-if-changed={}", path.display());
    println!("cargo:rustc-link-search=native={lib}");
    println!("cargo:rustc-link-lib=static=fruki_audio_host");
    match target_os.as_str() {
        "linux" => println!("cargo:rustc-link-lib=dylib=stdc++"),
        "windows" => {}
        other => panic!("Fruki host audio not validated for {other}"),
    }
}
