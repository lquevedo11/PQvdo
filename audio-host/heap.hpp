#pragma once
// FRUKI, implementation written from public semantic documentation.
// Internal host API only; not an Xbox ABI, physical mapping, or hardware cache API.
#include <cstddef>
#include <cstdint>
#include <map>
#include <memory>
#include <mutex>
#include <optional>
#include <vector>

namespace fruki::audio {
enum class Error {
    ok, invalid_argument, not_created, already_created, out_of_memory,
    unsupported_cache_policy, invalid_address, exhausted_identity
};
enum class Cache { normal, uncached };
struct HostAddress { uint64_t generation{}; uintptr_t value{}; };
struct AudioAddress { uint64_t generation{}; uint32_t offset{}; };
struct Allocation { HostAddress host; AudioAddress audio; uint32_t size{}; };
struct HeapState {
    uint64_t capacity{}, free_bytes{}, allocated_bytes{}, lost_bytes{};
    uint64_t max_free_block{}, allocations{};
};
class Heap final {
public:
    static Heap& process();
    Error create(uint32_t capacity, Cache policy = Cache::normal);
    Error allocate(uint32_t size, uint32_t alignment, Allocation& out,
                   Cache policy = Cache::normal);
    Error release(HostAddress base);
    std::optional<HostAddress> host_address(AudioAddress address) const;
    std::optional<AudioAddress> audio_address(HostAddress address) const;
    bool valid(HostAddress address, uint32_t alignment) const;
    Error state(HeapState& out, Cache policy = Cache::normal) const;
    Error read(AudioAddress start, uint32_t count, std::vector<std::byte>& out) const;
    Error write(AudioAddress start, const std::vector<std::byte>& input);
private:
    Heap() = default;
    struct Block { uint32_t size; uint64_t generation; };
    using Blocks = std::map<uint32_t, Block>;
    static bool alignment_valid(uint32_t);
    static bool align(uintptr_t base, uint64_t offset, uint32_t alignment, uint64_t& result);
    Blocks::const_iterator locate(AudioAddress address) const;
    Blocks::const_iterator locate(HostAddress address) const;
    uintptr_t base() const;
    mutable std::mutex mutex_;
    std::unique_ptr<std::byte[]> arena_;
    uint32_t capacity_ = 0;
    uint64_t last_generation_ = 0;
    Blocks blocks_;
};
} // namespace fruki::audio
