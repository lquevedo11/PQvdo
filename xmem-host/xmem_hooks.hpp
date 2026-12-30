#pragma once

#include <cstddef>
#include <cstdint>
#include <optional>
#include <variant>

namespace fruki::xmem {

// Internal C++ callback contract only. No guest import handlers or exports.
// Target integration must use the ABI of the validated module (Windows x64).
using AllocRoutine = void* (*)(std::size_t, std::uint64_t);
using FreeRoutine = void (*)(void*, std::uint64_t);

// Construct from typed callbacks. Do not interpret raw module memory here.
struct RawHooks {
    AllocRoutine alloc;
    FreeRoutine free;
};

// Tag of intent, NOT validation: the caller already proved these callbacks
// are the proper default for the selected environment and own their lifetime.
struct VerifiedDefault {
    RawHooks pair;
};

enum class BindError {
    malformed_export_pair,
    no_verified_default,
    malformed_default_pair,
};

class Hooks;
struct BindResult;
BindResult bind(std::optional<RawHooks> validated_export,
                std::optional<VerifiedDefault> verified_default) noexcept;

class Hooks final {
public:
    // No setter/replacement. Caller keeps module and bound pair alive until
    // all allocations and calls using it have ended. No callback validation,
    // exception interception, pointer validation, or default heap emulation.
    Hooks(const Hooks&) = default;
    Hooks(Hooks&&) = default;
    Hooks& operator=(const Hooks&) = delete;
    Hooks& operator=(Hooks&&) = delete;

    [[nodiscard]] void* allocate(std::size_t size, std::uint64_t attrs) const {
        return alloc_(size, attrs);
    }

    // ptr must be a live, matching allocation from this pair, and attrs
    // must satisfy the callback's contract. No null/free misuse guarantees.
    void release(void* ptr, std::uint64_t attrs) const {
        free_(ptr, attrs);
    }

private:
    Hooks(AllocRoutine a, FreeRoutine f) noexcept : alloc_(a), free_(f) {}
    AllocRoutine alloc_;
    FreeRoutine free_;
    friend BindResult bind(std::optional<RawHooks>,
                           std::optional<VerifiedDefault>) noexcept;
};

struct BindResult {
    std::variant<Hooks, BindError> value;
};

inline BindResult bind(std::optional<RawHooks> validated_export,
                       std::optional<VerifiedDefault> verified_default) noexcept {
    if (validated_export) {
        const auto p = *validated_export;
        if (!p.alloc || !p.free)
            return {BindError::malformed_export_pair};
        return {Hooks(p.alloc, p.free)};
    }
    if (!verified_default)
        return {BindError::no_verified_default};
    const auto p = verified_default->pair;
    if (!p.alloc || !p.free)
        return {BindError::malformed_default_pair};
    return {Hooks(p.alloc, p.free)};
}
}  // namespace fruki::xmem
