#include "xmem_hooks.hpp"

#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <type_traits>

using namespace fruki::xmem;
static_assert(sizeof(std::size_t) == 8, "x64 test only");
static_assert(sizeof(std::uint64_t) == 8);
static_assert(std::is_standard_layout_v<RawHooks>);
static_assert(sizeof(RawHooks) == 16);
static_assert(alignof(RawHooks) == 8);
static_assert(offsetof(RawHooks, alloc) == 0);
static_assert(offsetof(RawHooks, free) == 8);
static_assert(!std::is_copy_assignable_v<Hooks>);
static_assert(!std::is_move_assignable_v<Hooks>);

struct Trace {
    std::size_t count_alloc = 0, count_free = 0, seen_size = 0;
    std::uint64_t alloc_attrs = 0, free_attrs = 0;
    std::uintptr_t free_ptr = 0;
};
static Trace title_trace, default_trace;

static void* synthetic_allocate(Trace& t, std::size_t n, std::uint64_t a) {
    ++t.count_alloc;
    t.seen_size = n;
    t.alloc_attrs = a;
    // Intentionally fail all requests except the one supported by this
    // synthetic callback. No Xbox allocation-attribute semantics modeled.
    return n == 1 ? std::malloc(1) : nullptr;
}
static void synthetic_release(Trace& t, void* p, std::uint64_t a) {
    ++t.count_free;
    t.free_ptr = reinterpret_cast<std::uintptr_t>(p);
    t.free_attrs = a;
    std::free(p);
}
static void* title_alloc(std::size_t n, std::uint64_t a) {
    return synthetic_allocate(title_trace, n, a);
}
static void title_free(void* p, std::uint64_t a) {
    synthetic_release(title_trace, p, a);
}
static void* default_alloc(std::size_t n, std::uint64_t a) {
    return synthetic_allocate(default_trace, n, a);
}
static void default_free(void* p, std::uint64_t a) {
    synthetic_release(default_trace, p, a);
}

#define CHECK(X) do { if (!(X)) { std::fprintf(stderr, "FAIL %s:%d: %s\n", __FILE__, __LINE__, #X); return 1; } } while (false)

static bool is_error(const BindResult& r, BindError e) {
    const auto* actual = std::get_if<BindError>(&r.value);
    return actual && *actual == e;
}

int main() {
    constexpr std::uint64_t attrs = UINT64_C(0xFEDCBA9876543210);
    const VerifiedDefault test_default{{default_alloc, default_free}};
    const RawHooks title{title_alloc, title_free};

    // Pair selection, binding has no side effects; explicit refusal.
    CHECK(is_error(bind(std::nullopt, std::nullopt), BindError::no_verified_default));
    CHECK(is_error(bind(RawHooks{nullptr, nullptr}, test_default), BindError::malformed_export_pair));
    CHECK(is_error(bind(RawHooks{title_alloc, nullptr}, test_default), BindError::malformed_export_pair));
    CHECK(is_error(bind(RawHooks{nullptr, title_free}, test_default), BindError::malformed_export_pair));
    CHECK(is_error(bind(std::nullopt, VerifiedDefault{{default_alloc, nullptr}}), BindError::malformed_default_pair));
    CHECK(is_error(bind(std::nullopt, VerifiedDefault{{nullptr, nullptr}}), BindError::malformed_default_pair));
    CHECK(title_trace.count_alloc == 0 && default_trace.count_alloc == 0);
    CHECK(title_trace.count_free == 0 && default_trace.count_free == 0);
    std::puts("PASS: six explicit refusal paths, no callbacks on bind");

    const auto bound = bind(title, test_default); // title wins over default
    const auto* hooks = std::get_if<Hooks>(&bound.value);
    CHECK(hooks);
    void* mem = hooks->allocate(1, attrs);
    CHECK(mem);
    *static_cast<unsigned char*>(mem) = 73;
    CHECK(*static_cast<unsigned char*>(mem) == 73);
    const auto address = reinterpret_cast<std::uintptr_t>(mem);
    CHECK(title_trace.count_alloc == 1 && title_trace.seen_size == 1);
    CHECK(title_trace.alloc_attrs == attrs && default_trace.count_alloc == 0);
    hooks->release(mem, attrs);
    CHECK(title_trace.count_free == 1 && default_trace.count_free == 0);
    CHECK(title_trace.free_ptr == address && title_trace.free_attrs == attrs);
    std::puts("PASS: typed title callback wins, 64-bit attributes/pointer preserved");

    constexpr std::size_t large = static_cast<std::size_t>(UINT64_C(0x100000001));
    CHECK(hooks->allocate(large, attrs) == nullptr);
    CHECK(title_trace.seen_size == large && title_trace.alloc_attrs == attrs);
    CHECK(title_trace.count_alloc == 2 && title_trace.count_free == 1);
    CHECK(default_trace.count_alloc == 0);
    std::puts("PASS: SIZE_T > 32 bits and null failure preserved; no fallback");

    // Second independent binding does not mutate the first.
    const auto fallback = bind(std::nullopt, test_default);
    const auto* def = std::get_if<Hooks>(&fallback.value);
    CHECK(def);
    void* dm = def->allocate(1, attrs);
    CHECK(dm);
    const auto da = reinterpret_cast<std::uintptr_t>(dm);
    def->release(dm, attrs);
    CHECK(default_trace.count_alloc == 1 && default_trace.count_free == 1);
    CHECK(default_trace.seen_size == 1 && default_trace.alloc_attrs == attrs);
    CHECK(default_trace.free_ptr == da && default_trace.free_attrs == attrs);
    CHECK(title_trace.count_alloc == 2 && title_trace.count_free == 1);
    CHECK(hooks->allocate(large, attrs) == nullptr);
    CHECK(title_trace.count_alloc == 3 && default_trace.count_alloc == 1);
    std::puts("PASS: explicitly supplied default pair; independent immutable bindings");
    std::puts("PASS: source-side xmem callback dispatcher; not Xbox runtime compatibility");
    return 0;
}
