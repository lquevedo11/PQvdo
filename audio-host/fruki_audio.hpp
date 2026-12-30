#pragma once
#include <cstdint>
#include <memory>
#include <vector>
#include <optional>

namespace fruki::audio {
enum class Mode { fft, ifft, convolution, opus, pcm_conversion, opus_conversion, hardware };
enum class Command { activate, process, reset, deactivate, query };
enum class Status { ok, full, closed, inactive, already_active, invalid, unsupported, decode_error, failure };

struct Job {
    Command command=Command::query;
    Mode mode=Mode::fft;
    unsigned channels=1;
    unsigned frames=512;
    std::vector<float> samples; // PCM interleaved, complex bins interleaved for IFFT; FIR coefficients for activation
    std::vector<std::uint8_t> packet; // one raw Opus packet, not a container
};
struct Result {
    std::uint64_t sequence=0;
    Status status=Status::failure;
    unsigned channels=0;
    unsigned frames=0;
    std::vector<float> samples;
};
struct Submitted { Status status; std::uint64_t sequence; };

// One host stream per instance, bounded outstanding jobs including unconsumed results.
// Threads may submit and take; object's lifetime must outlive all calls.
class Host final {
public:
    explicit Host(unsigned max_outstanding);
    ~Host();
    Host(Host const&)=delete;
    Host& operator=(Host const&)=delete;
    Submitted submit(Job job);
    std::optional<Result> take(); // nonblocking, FIFO
    std::optional<Result> wait(); // waits for result or drained closure
    void close(); // closes admission, drains worker, keeps results readable
private:
    struct Impl;
    std::unique_ptr<Impl> p_;
};
}
