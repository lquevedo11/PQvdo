//! Internal source-side Fruki host audio. Not an Xbox ABI and no guest imports.
#[repr(C)]
#[derive(Clone,Copy)]
struct Handle { value: u64 }
unsafe extern "C" {
    fn fruki_audio_abi_version() -> u32;
    fn fruki_audio_opus_open(channels:u32, handle:*mut Handle) -> i32;
    fn fruki_audio_opus_submit(handle:Handle, packet:*const u8, bytes:u32, first:u32, count:u32) -> i32;
    fn fruki_audio_opus_reset(handle:Handle) -> i32;
    fn fruki_audio_opus_poll(handle:Handle, pcm:*mut f32, capacity:u32, required:*mut u32, frames:*mut u32) -> i32;
    fn fruki_audio_opus_close(handle:Handle) -> i32;
}
pub const PENDING_RESULTS: i32 = 0x8ac81001_u32 as i32;
pub const QUEUE_FULL: i32 = 0x8ac81000_u32 as i32;
pub const BUFFER_TOO_SMALL: i32 = 0x8ac81006_u32 as i32;
pub const BAD_PACKET: i32 = 0x8ac81008_u32 as i32;
pub const INVALID_ARGUMENT: i32 = 0x80070057_u32 as i32;
const INVALID_VERSION: i32 = 0x80004001_u32 as i32;
#[derive(Debug, PartialEq, Eq)]
pub struct Error(pub i32);
#[derive(Debug, PartialEq, Eq)]
pub enum Poll { Pending, Ready{frames:usize,samples:usize}, BufferTooSmall{required:usize} }
pub struct Decoder { handle:Handle, channels:u32 }
fn status(hr:i32) -> Result<(),Error> { if hr==0 {Ok(())} else {Err(Error(hr))} }
impl Decoder {
    pub fn new(channels:u32) -> Result<Self,Error> {
        if unsafe {fruki_audio_abi_version()} != 1 {return Err(Error(INVALID_VERSION));}
        let mut handle=Handle{value:0};
        status(unsafe {fruki_audio_opus_open(channels,&mut handle)})?;
        if handle.value==0 {return Err(Error(INVALID_VERSION));}
        Ok(Self{handle,channels})
    }
    pub fn channels(&self)->u32 {self.channels}
    pub fn submit(&mut self,packet:&[u8],first_frame:u32,frame_count:Option<u32>)->Result<(),Error> {
        if packet.is_empty()||packet.len()>1276||frame_count.is_some_and(|n|n>960) {
            return Err(Error(INVALID_ARGUMENT));
        }
        status(unsafe {fruki_audio_opus_submit(self.handle,packet.as_ptr(),packet.len() as u32,
            first_frame,frame_count.unwrap_or(u32::MAX))})
    }
    pub fn reset(&mut self)->Result<(),Error> {status(unsafe {fruki_audio_opus_reset(self.handle)})}
    /// Nonblocking. A too-short slice preserves the result for a later poll.
    pub fn poll(&mut self,pcm:&mut [f32])->Result<Poll,Error> {
        let mut req=0;let mut frames=0;
        let cap=pcm.len().min(1920) as u32;
        let hr=unsafe {fruki_audio_opus_poll(self.handle,pcm.as_mut_ptr(),cap,&mut req,&mut frames)};
        match hr {
            0 => Ok(Poll::Ready{frames:frames as usize,samples:req as usize}),
            PENDING_RESULTS => Ok(Poll::Pending),
            BUFFER_TOO_SMALL => Ok(Poll::BufferTooSmall{required:req as usize}),
            _ => Err(Error(hr))
        }
    }
    /// If work is pending, it is discarded and the caller receives its true status.
    pub fn close(mut self)->Result<(),Error> {
        let h=std::mem::replace(&mut self.handle,Handle{value:0});
        status(unsafe {fruki_audio_opus_close(h)})
    }
}
impl Drop for Decoder {
    fn drop(&mut self) {
        if self.handle.value!=0 {let _=unsafe {fruki_audio_opus_close(self.handle)};}
    }
}
