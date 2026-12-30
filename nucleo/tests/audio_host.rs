#![cfg(feature = "audio-host")]
// Only an integration smoke: the existing audio-host crate has the deep tests.
// The packet is an original 20 ms mono silence encoded by pinned libopus 1.5.2
// with default OPUS_APPLICATION_AUDIO, 48000 Hz. Not game or protected content.
use fruki_core::fruki_audio::{Decoder, Poll};
use std::time::{Duration, Instant};

#[test]
fn core_exposes_real_host_decoder() {
    let mut decoder = Decoder::new(1).expect("host Opus decoder");
    let packet = [248,255,254];
    decoder.submit(&packet, 0, None).expect("submit own packet");
    let mut pcm = [f32::NAN; 960];
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        match decoder.poll(&mut pcm).expect("poll host result") {
            Poll::Pending => {
                assert!(Instant::now() < deadline, "host decoder deadline");
                std::thread::sleep(Duration::from_millis(1));
            }
            Poll::Ready { frames: 960, samples: 960 } => break,
            other => panic!("unexpected audio result: {other:?}"),
        }
    }
    assert!(pcm.iter().all(|v| v.is_finite()));
    decoder.close().expect("close host decoder");
}
