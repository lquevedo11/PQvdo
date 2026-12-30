#ifndef FRUKI_AUDIO_ABI_H
#define FRUKI_AUDIO_ABI_H
/* FRUKI internal host ABI v1. Not an Xbox ABI or guest pointer interface. */
#include <stdint.h>
#ifdef __cplusplus
extern "C" {
#endif
typedef struct FrukiOpusHandle { uint64_t value; } FrukiOpusHandle;
typedef int32_t FrukiAudioStatus;
#define FRUKI_AUDIO_ABI_VERSION 1u
/* One stream/command in flight; 1276 input bytes, 960 frames, 1-2 channels.
   Pointers are valid caller-owned process memory for the duration of the call.
   No raw borrowed pointer returns. output samples are interleaved float32.
   Submit and reset are asynchronous; poll consumes a terminal result once.
   On BUFFER_TOO_SMALL, required_samples is set and result remains pending.
   Close invalidates the handle even when pending work is discarded. */
uint32_t fruki_audio_abi_version(void);
FrukiAudioStatus fruki_audio_opus_open(uint32_t channels, FrukiOpusHandle* handle);
FrukiAudioStatus fruki_audio_opus_submit(FrukiOpusHandle handle, const uint8_t* packet,
    uint32_t packet_bytes, uint32_t first_frame, uint32_t frame_count);
FrukiAudioStatus fruki_audio_opus_reset(FrukiOpusHandle handle);
FrukiAudioStatus fruki_audio_opus_poll(FrukiOpusHandle handle, float* pcm,
    uint32_t capacity_samples, uint32_t* required_samples, uint32_t* output_frames);
FrukiAudioStatus fruki_audio_opus_close(FrukiOpusHandle handle);
#ifdef __cplusplus
}
#endif
#endif
