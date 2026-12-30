#include "heap.hpp"
#include <cassert>
#include <iostream>
#include <thread>
#include <atomic>

using namespace fruki::audio;
int main() {
    auto& heap = Heap::process();
    HeapState state;
    Allocation a, b, replacement;
    assert(heap.state(state) == Error::not_created);
    assert(heap.allocate(4, 4, a) == Error::not_created);
    assert(heap.create(0) == Error::invalid_argument);
    assert(heap.create(65536, Cache::uncached) == Error::unsupported_cache_policy);
    assert(heap.create(65536) == Error::ok);
    assert(heap.create(65536) == Error::already_created);
    assert(heap.state(state, Cache::uncached) == Error::unsupported_cache_policy);
    assert(heap.allocate(1, 3, a) == Error::invalid_argument);
    assert(heap.allocate(1, 2, a) == Error::invalid_argument);
    assert(heap.allocate(0, 4, a) == Error::invalid_argument);
    assert(heap.allocate(16, 4, a, Cache::uncached) == Error::unsupported_cache_policy);
    assert(heap.allocate(13, 256, a) == Error::ok);
    assert(heap.allocate(9, 64, b) == Error::ok);
    assert(a.host.value % 256 == 0 && b.host.value % 64 == 0);
    assert(heap.valid(a.host, 256));
    assert(!heap.valid(a.host, 0));
    AudioAddress interior{a.audio.generation, a.audio.offset + 4};
    auto ah = heap.host_address(interior);
    assert(ah && ah->value == a.host.value + 4);
    assert(heap.audio_address(*ah)->offset == interior.offset);
    assert(heap.valid(*ah, 4) && !heap.valid(*ah, 256));
    std::vector<std::byte> data{std::byte{0x31}, std::byte{0x42}}, read;
    assert(heap.write(interior, data) == Error::ok);
    assert(heap.read(interior, 2, read) == Error::ok && read == data);
    assert(heap.read(interior, 10, read) == Error::invalid_address && read.empty());
    assert(heap.write({a.audio.generation, a.audio.offset + 12}, data) == Error::invalid_address);
    assert(!heap.host_address({a.audio.generation, a.audio.offset + a.size}));
    assert(!heap.audio_address({a.host.generation, 1}));
    assert(!heap.host_address({b.audio.generation, a.audio.offset}));
    assert(heap.release(*ah) == Error::invalid_address);
    assert(heap.state(state) == Error::ok && state.allocations == 2 && state.allocated_bytes == 22);
    assert(state.capacity == state.free_bytes + state.lost_bytes + state.allocated_bytes);
    assert(heap.release(a.host) == Error::ok);
    assert(heap.release(a.host) == Error::invalid_address);
    assert(!heap.host_address(a.audio) && !heap.audio_address(a.host));
    assert(heap.allocate(13, 256, replacement) == Error::ok && replacement.host.value == a.host.value);
    assert(replacement.audio.generation != a.audio.generation);
    assert(!heap.host_address(a.audio));
    assert(heap.read(replacement.audio, 13, read) == Error::ok);
    for (auto byte : read) assert(byte == std::byte{0});
    assert(heap.allocate(65536, 4, a) == Error::out_of_memory && !a.audio.generation);
    assert(heap.release(replacement.host) == Error::ok);
    assert(heap.release(b.host) == Error::ok);
    std::atomic<int> complete{0};
    auto worker = [&] {
        for (int i = 0; i < 100; ++i) {
            Allocation x;
            std::vector<std::byte> bytes{std::byte{static_cast<unsigned char>(i)}}, received;
            assert(heap.allocate(28, 16, x) == Error::ok);
            assert(heap.write(x.audio, bytes) == Error::ok);
            assert(heap.read(x.audio, 1, received) == Error::ok && bytes == received);
            assert(heap.release(x.host) == Error::ok);
            assert(heap.read(x.audio, 1, received) == Error::invalid_address);
            ++complete;
        }
    };
    std::thread t1(worker), t2(worker), t3(worker);
    t1.join(); t2.join(); t3.join();
    assert(complete == 300);
    assert(heap.state(state) == Error::ok && state.allocations == 0 &&
           state.allocated_bytes == 0 && state.free_bytes == 65536 &&
           state.max_free_block == 65536 && state.lost_bytes == 0);
    std::cout << "FRUKI audio host heap: ownership, alignment, roundtrip, range, stale IDs, OOM, accounting, concurrency passed\n";
}
