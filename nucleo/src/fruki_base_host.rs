//! Exclusive session for Fruki's own statically linked host base.
//! This does not load a game, implement a console ABI, or expose a DLL.
use std::{fmt, marker::PhantomData, rc::Rc, sync::atomic::{AtomicBool, Ordering}};

unsafe extern "C" {
    fn fruki_host_base_open() -> i32;
    fn fruki_host_base_close();
    fn fruki_host_base_features() -> u32;
}

static LEASE: AtomicBool = AtomicBool::new(false);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    Busy,
    Native(i32),
}
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::Busy => write!(f, "sessão base já aberta"),
            Self::Native(hr) => write!(f, "inicialização falhou: 0x{:08X}", hr as u32),
        }
    }
}
impl std::error::Error for Error {}

/// Capabilities of the source-linked host base, not console compatibility.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Features {
    pub error: bool,
    pub thread: bool,
    pub system: bool,
}

/// The native base is process-global and not reference counted. Fruki permits
/// only a single owner; direct concurrent native calls from outside this
/// boundary are not supported. Keep its lifetime on the initiating thread.
pub struct Session {
    _thread: PhantomData<Rc<()>>,
}
impl Session {
    pub fn open() -> Result<Self, Error> {
        LEASE.compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .map_err(|_| Error::Busy)?;
        // SAFETY: this is the sole Fruki owner; the private C ABI takes no pointer.
        let hr = unsafe { fruki_host_base_open() };
        if hr < 0 {
            LEASE.store(false, Ordering::Release);
            return Err(Error::Native(hr));
        }
        Ok(Self { _thread: PhantomData })
    }

    pub fn features(&self) -> Features {
        // SAFETY: a live session owns the native runtime. No borrowed pointers.
        let flags = unsafe { fruki_host_base_features() };
        Features {
            error: flags & 1 != 0,
            thread: flags & 2 != 0,
            system: flags & 4 != 0,
        }
    }
}
impl Drop for Session {
    fn drop(&mut self) {
        // SAFETY: this owner outlives every shared borrow of its session.
        // Release ownership only after native shutdown has finished.
        unsafe { fruki_host_base_close() };
        LEASE.store(false, Ordering::Release);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exclusive_lifecycle_and_supported_features() {
        assert_eq!(unsafe { fruki_host_base_features() }, 0);
        let s = Session::open().unwrap();
        assert_eq!(s.features(), Features { error: true, thread: true, system: true });
        assert!(matches!(Session::open(), Err(Error::Busy)));
        std::thread::spawn(|| assert!(matches!(Session::open(), Err(Error::Busy))))
            .join().unwrap();
        drop(s);
        assert_eq!(unsafe { fruki_host_base_features() }, 0);
        let again = Session::open().unwrap();
        assert!(again.features().system);
        drop(again);
        assert_eq!(unsafe { fruki_host_base_features() }, 0);
    }
}
