#include "heap.hpp"
#include <algorithm>
#include <cstring>
#include <limits>
#include <new>
#include <stdexcept>

namespace fruki::audio {
Heap& Heap::process() {
    static Heap heap;
    return heap;
}
bool Heap::alignment_valid(uint32_t n) {
    return n >= 4 && (n & (n - 1)) == 0;
}
uintptr_t Heap::base() const { return reinterpret_cast<uintptr_t>(arena_.get()); }
bool Heap::align(uintptr_t base, uint64_t offset, uint32_t alignment, uint64_t& result) {
    const uint64_t mask = alignment - 1;
    // Compute alignment padding without overflowing uintptr_t.
    const uint64_t remainder = ((base & mask) + (offset & mask)) & mask;
    result = offset + ((alignment - remainder) & mask);
    return result >= offset;
}
Error Heap::create(uint32_t capacity, Cache policy) {
    if (policy != Cache::normal) return Error::unsupported_cache_policy;
    if (!capacity) return Error::invalid_argument;
    std::lock_guard<std::mutex> lock(mutex_);
    if (arena_) return Error::already_created;
    if (uint64_t(capacity) > std::numeric_limits<std::ptrdiff_t>::max())
        return Error::out_of_memory;
    try { arena_.reset(new std::byte[capacity]); }
    catch (const std::bad_alloc&) { return Error::out_of_memory; }
    capacity_ = capacity;
    return Error::ok;
}
Error Heap::allocate(uint32_t size, uint32_t alignment, Allocation& out, Cache policy) {
    out = {};
    if (policy != Cache::normal) return Error::unsupported_cache_policy;
    if (!size || !alignment_valid(alignment)) return Error::invalid_argument;
    std::lock_guard<std::mutex> lock(mutex_);
    if (!arena_) return Error::not_created;
    if (last_generation_ == UINT64_MAX) return Error::exhausted_identity;
    uint64_t start = 0, offset = 0;
    bool found = false;
    for (const auto& [at, block] : blocks_) {
        if (align(base(), start, alignment, offset) && offset <= at && size <= at - offset) {
            found = true;
            break;
        }
        start = uint64_t(at) + block.size;
    }
    if (!found)
        found = align(base(), start, alignment, offset) &&
                offset <= capacity_ && size <= capacity_ - offset;
    if (!found) return Error::out_of_memory;
    const auto generation = last_generation_ + 1;
    try {
        const auto result = blocks_.emplace(uint32_t(offset), Block{size, generation});
        if (!result.second) return Error::invalid_address;
    } catch (const std::bad_alloc&) { return Error::out_of_memory; }
    last_generation_ = generation;
    // Newly allocated bytes are initialized; a recycled region never exposes its old data.
    std::memset(arena_.get() + offset, 0, size);
    out = {{generation, base() + uintptr_t(offset)}, {generation, uint32_t(offset)}, size};
    return Error::ok;
}
Heap::Blocks::const_iterator Heap::locate(AudioAddress address) const {
    if (!arena_ || !address.generation || address.offset >= capacity_) return blocks_.end();
    auto it = blocks_.upper_bound(address.offset);
    if (it == blocks_.begin()) return blocks_.end();
    --it;
    if (it->second.generation != address.generation ||
        uint64_t(address.offset) - it->first >= it->second.size)
        return blocks_.end();
    return it;
}
Heap::Blocks::const_iterator Heap::locate(HostAddress address) const {
    if (!arena_ || address.value < base() || address.value - base() >= capacity_)
        return blocks_.end();
    return locate(AudioAddress{address.generation, uint32_t(address.value - base())});
}
Error Heap::release(HostAddress address) {
    std::lock_guard<std::mutex> lock(mutex_);
    auto it = locate(address);
    if (it == blocks_.end() || address.value != base() + it->first)
        return Error::invalid_address;
    blocks_.erase(it);
    return Error::ok;
}
std::optional<HostAddress> Heap::host_address(AudioAddress address) const {
    std::lock_guard<std::mutex> lock(mutex_);
    if (locate(address) == blocks_.end()) return std::nullopt;
    return HostAddress{address.generation, base() + address.offset};
}
std::optional<AudioAddress> Heap::audio_address(HostAddress address) const {
    std::lock_guard<std::mutex> lock(mutex_);
    if (locate(address) == blocks_.end()) return std::nullopt;
    return AudioAddress{address.generation, uint32_t(address.value - base())};
}
bool Heap::valid(HostAddress address, uint32_t alignment) const {
    if (!alignment_valid(alignment)) return false;
    std::lock_guard<std::mutex> lock(mutex_);
    return locate(address) != blocks_.end() && (address.value & (alignment - 1)) == 0;
}
Error Heap::state(HeapState& out, Cache policy) const {
    out = {};
    if (policy != Cache::normal) return Error::unsupported_cache_policy;
    std::lock_guard<std::mutex> lock(mutex_);
    if (!arena_) return Error::not_created;
    out.capacity = capacity_;
    uint64_t start = 0;
    const auto gap = [&](uint64_t end) {
        uint64_t usable = 0;
        align(base(), start, 4, usable);
        const uint64_t total = end - start;
        // Padding may not contain a starting address, but a later smaller
        // allocation can use any address aligned to four. Account disjointly.
        const uint64_t lost = std::min(total, usable - start);
        out.lost_bytes += lost;
        out.free_bytes += total - lost;
        out.max_free_block = std::max(out.max_free_block, total - lost);
    };
    for (const auto& [at, block] : blocks_) {
        gap(at);
        out.allocated_bytes += block.size;
        ++out.allocations;
        start = uint64_t(at) + block.size;
    }
    gap(capacity_);
    return Error::ok;
}
Error Heap::read(AudioAddress address, uint32_t count, std::vector<std::byte>& out) const {
    out.clear();
    std::lock_guard<std::mutex> lock(mutex_);
    auto it = locate(address);
    if (it == blocks_.end() || count > uint64_t(it->first) + it->second.size - address.offset)
        return Error::invalid_address;
    try { out.assign(arena_.get() + address.offset, arena_.get() + address.offset + count); }
    catch (const std::bad_alloc&) { return Error::out_of_memory; }
    catch (const std::length_error&) { return Error::out_of_memory; }
    return Error::ok;
}
Error Heap::write(AudioAddress address, const std::vector<std::byte>& input) {
    std::lock_guard<std::mutex> lock(mutex_);
    auto it = locate(address);
    if (it == blocks_.end() || input.size() > uint64_t(it->first) + it->second.size - address.offset)
        return Error::invalid_address;
    if (!input.empty()) std::memcpy(arena_.get() + address.offset, input.data(), input.size());
    return Error::ok;
}
} // namespace fruki::audio
