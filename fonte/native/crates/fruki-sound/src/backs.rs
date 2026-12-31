//! 5.1 with the two loudspeakers behind the listener.
//!
//! For 5.1 the engine asks Windows for the loudspeakers at the sides. Most sets of six have none there: Windows knows theirs as those at the back,
//! and spreads what is for the sides over the front and the back. What is behind the player is heard in front of him as well, then. So on such an
//! output the engine's sides are handed over as the back.
//!
//! The engine gets objects of ours in the place of three of Windows': the output, its spatial sound, and the stream. They pass everything on; only the
//! two names change. (The rule is that of the Coroq contributors in VIctory-Bogdy's engine; see `NOTICE.md`.)
use std::ffi::c_void;
use std::mem::ManuallyDrop;

use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::StructuredStorage::{PROPVARIANT, PROPVARIANT_0, PROPVARIANT_0_0, PROPVARIANT_0_0_0};
use windows::Win32::System::Com::{BLOB, CLSCTX, CLSCTX_ALL, CoTaskMemFree, STGM};
use windows::Win32::System::Variant::VT_BLOB;
use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;
use windows::core::{GUID, Interface, PWSTR, Result, implement};

/// Front left and right, centre, bass, back left and right: `KSAUDIO_SPEAKER_5POINT1`.
const BACKS: u32 = 0x3F;
const EXTENSIBLE: u16 = 0xFFFE;
const SIDES: i32 = AudioObjectType_SideLeft.0 | AudioObjectType_SideRight.0;
const BEHIND: i32 = AudioObjectType_BackLeft.0 | AudioObjectType_BackRight.0;

/// `output` as the engine is to have it: one of ours if it is such a set. `None`: as it is. (`FRUKI_MOTOR_SOUND_BACKS=0`: always.)
pub fn turned(output: &IMMDevice) -> Option<IMMDevice> {
    let off = std::env::var("FRUKI_MOTOR_SOUND_BACKS").is_ok_and(|v| matches!(v.trim(), "0" | "off" | "false" | "no"));
    (!off && has_backs(output)).then(|| Output(output.clone()).into())
}

fn has_backs(output: &IMMDevice) -> bool {
    // SAFETY: Windows' interfaces; the format is Windows' own, as long as it says itself, and is freed.
    unsafe {
        let Ok(format) = output.Activate::<IAudioClient>(CLSCTX_ALL, None).and_then(|client| client.GetMixFormat()) else { return false };
        let plain = format.read_unaligned();
        let mask = (plain.wFormatTag == EXTENSIBLE && plain.cbSize >= 22).then(|| format.cast::<WAVEFORMATEXTENSIBLE>().read_unaligned().dwChannelMask);
        CoTaskMemFree(Some(format.cast()));
        is_such(plain.nChannels, mask)
    }
}

fn is_such(channels: u16, mask: Option<u32>) -> bool {
    channels == 6 && mask == Some(BACKS)
}

/// The loudspeakers to ask for in the place of those in `mask`; `None` if it has no sides, or the back already.
fn asked(mask: i32) -> Option<i32> {
    (mask & SIDES == SIDES && mask & BEHIND == 0).then_some(mask & !SIDES | BEHIND)
}

#[allow(non_upper_case_globals, reason = "Windows' own names")]
fn named(kind: AudioObjectType) -> AudioObjectType {
    match kind {
        AudioObjectType_SideLeft => AudioObjectType_BackLeft,
        AudioObjectType_SideRight => AudioObjectType_BackRight,
        other => other,
    }
}

#[implement(IMMDevice)]
struct Output(IMMDevice);

impl IMMDevice_Impl for Output_Impl {
    fn Activate(&self, iid: *const GUID, context: CLSCTX, params: *const PROPVARIANT, out: *mut *mut c_void) -> Result<()> {
        // SAFETY: the caller's own arguments, handed on; what came is the interface it asked for, and is the caller's: it is taken and given again.
        unsafe {
            (Interface::vtable(&self.0).Activate)(self.0.as_raw(), iid, context, params, out).ok()?;
            if *iid == ISpatialAudioClient::IID && !(*out).is_null() {
                let ours: ISpatialAudioClient = Spatial(ISpatialAudioClient::from_raw(*out)).into();
                *out = ours.into_raw();
            }
        }
        Ok(())
    }

    fn OpenPropertyStore(&self, access: STGM) -> Result<IPropertyStore> {
        // SAFETY: Windows' interface.
        unsafe { self.0.OpenPropertyStore(access) }
    }

    fn GetId(&self) -> Result<PWSTR> {
        // SAFETY: Windows' interface.
        unsafe { self.0.GetId() }
    }

    fn GetState(&self) -> Result<DEVICE_STATE> {
        // SAFETY: Windows' interface.
        unsafe { self.0.GetState() }
    }
}

#[implement(ISpatialAudioClient)]
struct Spatial(ISpatialAudioClient);

impl ISpatialAudioClient_Impl for Spatial_Impl {
    fn GetStaticObjectPosition(&self, kind: AudioObjectType, x: *mut f32, y: *mut f32, z: *mut f32) -> Result<()> {
        // SAFETY: the caller's own arguments, handed on.
        unsafe { self.0.GetStaticObjectPosition(kind, x, y, z) }
    }

    fn GetNativeStaticObjectTypeMask(&self) -> Result<AudioObjectType> {
        // SAFETY: Windows' interface.
        unsafe { self.0.GetNativeStaticObjectTypeMask() }
    }

    fn GetMaxDynamicObjectCount(&self) -> Result<u32> {
        // SAFETY: Windows' interface.
        unsafe { self.0.GetMaxDynamicObjectCount() }
    }

    fn GetSupportedAudioObjectFormatEnumerator(&self) -> Result<IAudioFormatEnumerator> {
        // SAFETY: Windows' interface.
        unsafe { self.0.GetSupportedAudioObjectFormatEnumerator() }
    }

    fn GetMaxFrameCount(&self, format: *const WAVEFORMATEX) -> Result<u32> {
        // SAFETY: the caller's own argument, handed on.
        unsafe { self.0.GetMaxFrameCount(format) }
    }

    fn IsAudioObjectFormatSupported(&self, format: *const WAVEFORMATEX) -> Result<()> {
        // SAFETY: the caller's own argument, handed on.
        unsafe { self.0.IsAudioObjectFormatSupported(format) }
    }

    fn IsSpatialAudioStreamAvailable(&self, stream: *const GUID, about: *const PROPVARIANT) -> Result<()> {
        // SAFETY: the caller's own arguments, handed on; Windows takes a null here.
        unsafe { (Interface::vtable(&self.0).IsSpatialAudioStreamAvailable)(self.0.as_raw(), stream, about).ok() }
    }

    fn ActivateSpatialAudioStream(&self, params: *const PROPVARIANT, iid: *const GUID, out: *mut *mut c_void) -> Result<()> {
        let begin = |params| {
            // SAFETY: the caller's own arguments, or a copy of its description that lives until this is over.
            unsafe { (Interface::vtable(&self.0).ActivateSpatialAudioStream)(self.0.as_raw(), params, iid, out).ok() }
        };
        // SAFETY: by the interface's contract.
        let wanted = if unsafe { *iid } == ISpatialAudioObjectRenderStream::IID { unsafe { wanted(params) } } else { None };
        let Some(mut wanted) = wanted else { return begin(params) };
        let blob = BLOB { cbSize: size_of_val(&wanted) as u32, pBlobData: (&raw mut wanted).cast() };
        // (It points at `wanted`, and what that points at is the engine's: nothing of it is to be freed.)
        let value = ManuallyDrop::new(PROPVARIANT {
            Anonymous: PROPVARIANT_0 {
                Anonymous: ManuallyDrop::new(PROPVARIANT_0_0 { vt: VT_BLOB, Anonymous: PROPVARIANT_0_0_0 { blob }, ..Default::default() }),
            },
        });
        if let Err(e) = begin(&*value) {
            tracing::warn!("sound: no stream for the loudspeakers at the back ({e}); the engine's own for the sides is asked for");
            return begin(params);
        }
        // SAFETY: it worked, so this is the stream, and the caller's: it is taken and given again.
        unsafe {
            if !(*out).is_null() {
                let ours: ISpatialAudioObjectRenderStream = Stream(ISpatialAudioObjectRenderStream::from_raw(*out)).into();
                *out = ours.into_raw();
            }
        }
        tracing::info!("sound: six loudspeakers, two of them at the back: they play what the engine has for the sides");
        Ok(())
    }
}

/// The engine's description of a stream with the back in the place of the sides, if that is to be.
///
/// # Safety
/// `params` is null or what [`ISpatialAudioClient::ActivateSpatialAudioStream`] takes.
unsafe fn wanted(params: *const PROPVARIANT) -> Option<ManuallyDrop<SpatialAudioObjectRenderStreamActivationParams>> {
    // SAFETY: by contract; a blob says how long it is.
    unsafe {
        let value = &params.as_ref()?.Anonymous.Anonymous;
        if value.vt != VT_BLOB {
            return None;
        }
        let blob = value.Anonymous.blob;
        if blob.pBlobData.is_null() || blob.cbSize as usize != size_of::<SpatialAudioObjectRenderStreamActivationParams>() {
            return None;
        }
        let mut wanted = ManuallyDrop::new(blob.pBlobData.cast::<SpatialAudioObjectRenderStreamActivationParams>().read_unaligned());
        wanted.StaticObjectTypeMask = AudioObjectType(asked({ wanted.StaticObjectTypeMask }.0)?);
        Some(wanted)
    }
}

#[implement(ISpatialAudioObjectRenderStream)]
struct Stream(ISpatialAudioObjectRenderStream);

impl ISpatialAudioObjectRenderStreamBase_Impl for Stream_Impl {
    fn GetAvailableDynamicObjectCount(&self) -> Result<u32> {
        // SAFETY: Windows' interface.
        unsafe { self.0.GetAvailableDynamicObjectCount() }
    }

    fn GetService(&self, iid: *const GUID, service: *mut *mut c_void) -> Result<()> {
        // SAFETY: the caller's own arguments, handed on.
        unsafe { (Interface::vtable(&self.0).base__.GetService)(self.0.as_raw(), iid, service).ok() }
    }

    fn Start(&self) -> Result<()> {
        // SAFETY: Windows' interface.
        unsafe { self.0.Start() }
    }

    fn Stop(&self) -> Result<()> {
        // SAFETY: Windows' interface.
        unsafe { self.0.Stop() }
    }

    fn Reset(&self) -> Result<()> {
        // SAFETY: Windows' interface.
        unsafe { self.0.Reset() }
    }

    fn BeginUpdatingAudioObjects(&self, dynamic: *mut u32, frames: *mut u32) -> Result<()> {
        // SAFETY: the caller's own arguments, handed on.
        unsafe { self.0.BeginUpdatingAudioObjects(dynamic, frames) }
    }

    fn EndUpdatingAudioObjects(&self) -> Result<()> {
        // SAFETY: Windows' interface.
        unsafe { self.0.EndUpdatingAudioObjects() }
    }
}

impl ISpatialAudioObjectRenderStream_Impl for Stream_Impl {
    fn ActivateSpatialAudioObject(&self, kind: AudioObjectType) -> Result<ISpatialAudioObject> {
        // SAFETY: Windows' interface.
        unsafe { self.0.ActivateSpatialAudioObject(named(kind)) }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use windows::Win32::Foundation::{E_NOTIMPL, HANDLE};
    use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};

    use super::*;

    #[test]
    fn only_six_loudspeakers_with_two_at_the_back_are_such_a_set() {
        assert!(is_such(6, Some(0x3F)));
        // At the sides, seven and one, two, and one that does not say where they are.
        assert!(![(6, Some(0x60F)), (8, Some(0x63F)), (2, Some(3)), (6, None)].into_iter().any(|(channels, mask)| is_such(channels, mask)));
    }

    #[test]
    fn the_sides_are_asked_for_as_the_back_and_nothing_else_changes() {
        // What the engine asks for with six loudspeakers, and for two and with eight.
        assert_eq!([0x7E, 0x06, 0x1FE].map(asked), [Some(0x19E), None, None]);
        let kinds = [0x02, 0x04, 0x08, 0x10, 0x20, 0x40, 0x80, 0x100, 0x200].map(|kind| named(AudioObjectType(kind)).0);
        assert_eq!(kinds, [0x02, 0x04, 0x08, 0x10, 0x80, 0x100, 0x80, 0x100, 0x200]);
    }

    type Seen = Rc<RefCell<Vec<i32>>>;

    /// Stands in for Windows' spatial sound: writes down what it is asked for, and refuses the back if it is told to.
    #[implement(ISpatialAudioClient)]
    struct Fake(Seen, bool);

    impl ISpatialAudioClient_Impl for Fake_Impl {
        fn GetStaticObjectPosition(&self, _: AudioObjectType, _: *mut f32, _: *mut f32, _: *mut f32) -> Result<()> {
            Err(E_NOTIMPL.into())
        }
        fn GetNativeStaticObjectTypeMask(&self) -> Result<AudioObjectType> {
            Err(E_NOTIMPL.into())
        }
        fn GetMaxDynamicObjectCount(&self) -> Result<u32> {
            Ok(7)
        }
        fn GetSupportedAudioObjectFormatEnumerator(&self) -> Result<IAudioFormatEnumerator> {
            Err(E_NOTIMPL.into())
        }
        fn GetMaxFrameCount(&self, _: *const WAVEFORMATEX) -> Result<u32> {
            Err(E_NOTIMPL.into())
        }
        fn IsAudioObjectFormatSupported(&self, _: *const WAVEFORMATEX) -> Result<()> {
            Err(E_NOTIMPL.into())
        }
        fn IsSpatialAudioStreamAvailable(&self, _: *const GUID, _: *const PROPVARIANT) -> Result<()> {
            Ok(())
        }
        fn ActivateSpatialAudioStream(&self, params: *const PROPVARIANT, _: *const GUID, out: *mut *mut c_void) -> Result<()> {
            // SAFETY: the test's own description.
            unsafe {
                let of = (&*params).Anonymous.Anonymous.Anonymous.blob.pBlobData.cast::<SpatialAudioObjectRenderStreamActivationParams>();
                let of = ManuallyDrop::new(of.read_unaligned());
                assert_eq!(({ of.EventHandle }.0 as usize, { of.MaxDynamicObjectCount }), (0x44, 3), "the rest is the engine's");
                let mask = { of.StaticObjectTypeMask }.0;
                self.0.borrow_mut().push(mask);
                if self.1 && mask & BEHIND != 0 {
                    return Err(E_NOTIMPL.into());
                }
                let stream: ISpatialAudioObjectRenderStream = FakeStream(self.0.clone()).into();
                *out = stream.into_raw();
            }
            Ok(())
        }
    }

    #[implement(ISpatialAudioObjectRenderStream)]
    struct FakeStream(Seen);

    impl ISpatialAudioObjectRenderStreamBase_Impl for FakeStream_Impl {
        fn GetAvailableDynamicObjectCount(&self) -> Result<u32> {
            Ok(5)
        }
        fn GetService(&self, _: *const GUID, _: *mut *mut c_void) -> Result<()> {
            Err(E_NOTIMPL.into())
        }
        fn Start(&self) -> Result<()> {
            Ok(())
        }
        fn Stop(&self) -> Result<()> {
            Ok(())
        }
        fn Reset(&self) -> Result<()> {
            Ok(())
        }
        fn BeginUpdatingAudioObjects(&self, _: *mut u32, frames: *mut u32) -> Result<()> {
            // SAFETY: the test's own number.
            unsafe { *frames = 480 };
            Ok(())
        }
        fn EndUpdatingAudioObjects(&self) -> Result<()> {
            Ok(())
        }
    }

    impl ISpatialAudioObjectRenderStream_Impl for FakeStream_Impl {
        fn ActivateSpatialAudioObject(&self, kind: AudioObjectType) -> Result<ISpatialAudioObject> {
            self.0.borrow_mut().push(kind.0);
            Err(E_NOTIMPL.into())
        }
    }

    /// The engine's way through it: a stream for `mask`, then an object for the left side. What Windows was asked for.
    fn asks(mask: i32, refuses: bool) -> Vec<i32> {
        let seen = Seen::default();
        let ours: ISpatialAudioClient = Spatial(Fake(seen.clone(), refuses).into()).into();
        let mut of = ManuallyDrop::new(SpatialAudioObjectRenderStreamActivationParams {
            StaticObjectTypeMask: AudioObjectType(mask),
            MaxDynamicObjectCount: 3,
            EventHandle: HANDLE(0x44 as _),
            ..Default::default()
        });
        let blob = BLOB { cbSize: size_of_val(&of) as u32, pBlobData: (&raw mut of).cast() };
        let value = ManuallyDrop::new(PROPVARIANT {
            Anonymous: PROPVARIANT_0 {
                Anonymous: ManuallyDrop::new(PROPVARIANT_0_0 { vt: VT_BLOB, Anonymous: PROPVARIANT_0_0_0 { blob }, ..Default::default() }),
            },
        });
        // SAFETY: descriptions and numbers that live here.
        unsafe {
            assert_eq!(ours.GetMaxDynamicObjectCount(), Ok(7));
            let stream = ours.ActivateSpatialAudioStream::<ISpatialAudioObjectRenderStream>(&*value).unwrap();
            assert_eq!({ of.StaticObjectTypeMask }.0, mask, "the engine's own description stays as it is");
            let (mut dynamic, mut frames) = (0, 0);
            stream.Start().and_then(|()| stream.BeginUpdatingAudioObjects(&mut dynamic, &mut frames)).unwrap();
            assert_eq!((frames, stream.GetAvailableDynamicObjectCount()), (480, Ok(5)));
            assert!(stream.ActivateSpatialAudioObject(AudioObjectType_SideLeft).is_err());
        }
        drop(ours);
        assert_eq!(Rc::strong_count(&seen), 1, "everything is given back");
        seen.take()
    }

    #[test]
    fn the_engine_asks_for_the_sides_and_windows_hears_the_back() {
        assert_eq!(asks(0x7E, false), [0x19E, 0x80]);
        // Refused: as the engine has it, the object too.
        assert_eq!(asks(0x7E, true), [0x19E, 0x7E, 0x20]);
        // Eight loudspeakers have both.
        assert_eq!(asks(0x1FE, false), [0x1FE, 0x20]);
    }

    /// (Nothing is heard of it.)
    #[test]
    #[ignore = "asks this PC's output"]
    fn an_output_of_ours_answers_as_windows_own() {
        // SAFETY: this thread has not used COM yet; Windows' interfaces.
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).unwrap();
            let all: IMMDeviceEnumerator = windows::Win32::System::Com::CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).unwrap();
            let own = all.GetDefaultAudioEndpoint(eRender, eConsole).unwrap();
            let ours: IMMDevice = Output(own.clone()).into();
            assert_eq!(ours.GetId().unwrap().to_string().unwrap(), own.GetId().unwrap().to_string().unwrap());
            assert_eq!(ours.GetState(), own.GetState());
            assert!(ours.Activate::<IAudioClient>(CLSCTX_ALL, None).is_ok());
            let count = |of: &IMMDevice| of.Activate::<ISpatialAudioClient>(CLSCTX_ALL, None).unwrap().GetMaxDynamicObjectCount();
            assert_eq!(count(&ours), count(&own));
            println!("such a set: {}", has_backs(&own));
        }
    }
}
