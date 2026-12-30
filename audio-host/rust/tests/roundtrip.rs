use fruki_audio_host::{Decoder,Error,Poll,QUEUE_FULL,PENDING_RESULTS,INVALID_ARGUMENT,BAD_PACKET};
use std::{ffi::c_void,thread,time::{Duration,Instant}};
static TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
unsafe extern "C" {
    fn opus_encoder_create(freq:i32, channels:i32, application:i32, error:*mut i32)->*mut c_void;
    fn opus_encode_float(enc:*mut c_void, pcm:*const f32, frames:i32, bytes:*mut u8, max:i32)->i32;
    fn opus_encoder_destroy(enc:*mut c_void);
    fn opus_decoder_create(freq:i32, channels:i32, error:*mut i32)->*mut c_void;
    fn opus_decode_float(dec:*mut c_void, packet:*const u8, len:i32, pcm:*mut f32, frames:i32, fec:i32)->i32;
    fn opus_decoder_destroy(dec:*mut c_void);
}
struct Encoder(*mut c_void);
impl Drop for Encoder {fn drop(&mut self){unsafe{opus_encoder_destroy(self.0)}}}
struct RefDecoder(*mut c_void);
impl Drop for RefDecoder {fn drop(&mut self){unsafe{opus_decoder_destroy(self.0)}}}
fn terminal(dec:&mut Decoder,pcm:&mut [f32])->Result<Poll,Error>{
    let deadline=Instant::now()+Duration::from_secs(3);
    loop {
        let r=dec.poll(pcm)?;
        if r!=Poll::Pending{return Ok(r)}
        assert!(Instant::now()<deadline,"poll deadline");
        thread::sleep(Duration::from_millis(1));
    }
}
#[test]
fn real_opus_rust_boundary(){
    let _lock=TEST_LOCK.lock().unwrap();
    assert!(matches!(Decoder::new(0),Err(Error(INVALID_ARGUMENT))));
    for channels in [1,2] {
        let mut err=0;
        let enc=Encoder(unsafe{opus_encoder_create(48000,channels,2049,&mut err)});
        assert!(err==0&&!enc.0.is_null());
        let reference=RefDecoder(unsafe{opus_decoder_create(48000,channels,&mut err)});
        assert!(err==0&&!reference.0.is_null());
        let mut dec=Decoder::new(channels as u32).unwrap();
        let pcm:Vec<f32>=(0..960*channels).map(|i|0.25*((i as f32)*0.024).sin()).collect();
        let mut packet=vec![0;1276];
        let len=unsafe{opus_encode_float(enc.0,pcm.as_ptr(),960,packet.as_mut_ptr(),1276)};
        assert!(len>0);packet.truncate(len as usize);
        let mut expected=vec![0_f32;960*channels as usize];
        assert_eq!(unsafe{opus_decode_float(reference.0,packet.as_ptr(),len,expected.as_mut_ptr(),960,0)},960);
        dec.submit(&packet,0,None).unwrap();
        assert_eq!(dec.submit(&packet,0,None),Err(Error(QUEUE_FULL)));
        assert_eq!(dec.reset(),Err(Error(QUEUE_FULL)));
        let mut too_short=[123_f32;1];
        assert_eq!(terminal(&mut dec,&mut too_short),Ok(Poll::BufferTooSmall{required:expected.len()}));
        assert_eq!(too_short,[123.]);
        let mut actual=vec![0_f32;expected.len()];
        assert_eq!(terminal(&mut dec,&mut actual),Ok(Poll::Ready{frames:960,samples:expected.len()}));
        assert!(actual.iter().zip(&expected).all(|(a,b)|a.to_bits()==b.to_bits()));
        assert_eq!(dec.poll(&mut actual),Err(Error(INVALID_ARGUMENT)));
        dec.reset().unwrap();
        assert_eq!(terminal(&mut dec,&mut []),Ok(Poll::Ready{frames:0,samples:0}));
        dec.submit(&packet,100,Some(200)).unwrap();
        assert_eq!(terminal(&mut dec,&mut actual),Ok(Poll::Ready{frames:200,samples:200*channels as usize}));
        assert!(actual[..200*channels as usize].iter().zip(&expected[100*channels as usize..]).all(|(a,b)|a.to_bits()==b.to_bits()));
        assert_eq!(dec.submit(&[0;1277],0,None),Err(Error(INVALID_ARGUMENT)));
        dec.submit(&[255],0,None).unwrap();
        assert_eq!(terminal(&mut dec,&mut actual),Err(Error(BAD_PACKET)));
        dec.close().unwrap();
        let mut closing=Decoder::new(channels as u32).unwrap();
        closing.submit(&packet,0,None).unwrap();
        assert_eq!(closing.close(),Err(Error(PENDING_RESULTS)));
    }
}
#[repr(C)]
#[derive(Clone,Copy)]
struct RawHandle {value:u64}
unsafe extern "C" {
    fn fruki_audio_opus_open(channels:u32,h:*mut RawHandle)->i32;
    fn fruki_audio_opus_close(h:RawHandle)->i32;
    fn fruki_audio_opus_reset(h:RawHandle)->i32;
}
#[test]
fn stale_tokens_and_budget(){
    let _lock=TEST_LOCK.lock().unwrap();
    let mut handles=Vec::new();
    for _ in 0..32{
        let mut h=RawHandle{value:0};
        assert_eq!(unsafe{fruki_audio_opus_open(1,&mut h)},0);assert_ne!(h.value,0);
        handles.push(h);
    }
    let mut extra=RawHandle{value:99};
    assert_eq!(unsafe{fruki_audio_opus_open(1,&mut extra)},0x8ac81004_u32 as i32);
    assert_eq!(extra.value,0);
    let first=handles.pop().unwrap();
    assert_eq!(unsafe{fruki_audio_opus_close(first)},0);
    assert_eq!(unsafe{fruki_audio_opus_reset(first)},INVALID_ARGUMENT);
    assert_eq!(unsafe{fruki_audio_opus_close(first)},INVALID_ARGUMENT);
    assert_eq!(unsafe{fruki_audio_opus_open(1,&mut extra)},0);
    assert_ne!(extra.value,first.value);
    assert_eq!(unsafe{fruki_audio_opus_close(extra)},0);
    for h in handles {assert_eq!(unsafe{fruki_audio_opus_close(h)},0);}
}
unsafe extern "C" {
    fn fruki_audio_opus_poll(h:RawHandle, pcm:*mut f32, cap:u32, samples:*mut u32, frames:*mut u32)->i32;
}
#[test]
fn close_race_and_pointer_contract(){
    use std::sync::{Arc,atomic::{AtomicBool,Ordering}};
    let _lock=TEST_LOCK.lock().unwrap();
    let null=std::ptr::null_mut();
    assert_eq!(unsafe{fruki_audio_opus_open(1,null)},0x80004003_u32 as i32);
    for _ in 0..30 {
        let mut h=RawHandle{value:0};
        assert_eq!(unsafe{fruki_audio_opus_open(1,&mut h)},0);
        let mut samples=99; let mut frames=99;
        assert_eq!(unsafe{fruki_audio_opus_poll(h,std::ptr::null_mut(),1,&mut samples,&mut frames)},0x80004003_u32 as i32);
        assert_eq!((samples,frames),(0,0));
        let done=Arc::new(AtomicBool::new(false));
        let started=Arc::new(AtomicBool::new(false));
        let worker=thread::spawn({
            let done=done.clone();let started=started.clone();
            move || {
                started.store(true,Ordering::Release);
                while !done.load(Ordering::Acquire) {
                    let hr=unsafe{fruki_audio_opus_reset(h)};
                    assert!(matches!(hr,0|QUEUE_FULL|INVALID_ARGUMENT));
                    let mut n=0;let mut f=0;
                    let hr=unsafe{fruki_audio_opus_poll(h,std::ptr::null_mut(),0,&mut n,&mut f)};
                    assert!(matches!(hr,0|PENDING_RESULTS|INVALID_ARGUMENT));
                }
                assert_eq!(unsafe{fruki_audio_opus_reset(h)},INVALID_ARGUMENT);
            }
        });
        while !started.load(Ordering::Acquire){thread::yield_now()}
        let hr=unsafe{fruki_audio_opus_close(h)};
        done.store(true,Ordering::Release);
        worker.join().unwrap();
        assert!(matches!(hr,0|PENDING_RESULTS));
    }
}
