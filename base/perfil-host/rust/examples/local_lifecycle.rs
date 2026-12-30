//! Only a caller-created empty test directory, no game data.
use fruki_core::fruki_base_host::Session as Base;
use fruki_perfil_host::{Error, Session};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::args_os().nth(1).ok_or("pass an empty absolute test directory")?;
    let path = std::path::Path::new(&path);
    assert!(path.is_absolute() && path.is_dir() && path.read_dir()?.next().is_none());
    let mut base = Base::open()?;
    assert!(matches!(Session::open(&mut base, 0, "LocalTeste", path), Err(Error::Invalid)));
    {
        let s = Session::open(&mut base, 123, "LocalTeste", path)?;
        assert_eq!(s.quota_bytes()?, 256 << 20);
    }
    assert!(matches!(Session::open(&mut base, 124, "OutroTeste", path), Err(Error::AlreadyUsed)));
    drop(base);
    // If any native handle leaked into base tracking, uninitialize poisons it.
    let _again = Base::open()?;
    println!("FRUKI_PERFIL_LOCAL_LIFECYCLE_OK");
    Ok(())
}
