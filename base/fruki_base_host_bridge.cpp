// FRUKI-owned private host C boundary. No Xbox binary ABI or DLL export.
#include "fruki_base.h"
#include <stdint.h>

extern "C" int32_t fruki_host_base_open() noexcept {
    return static_cast<int32_t>(XGameRuntimeInitialize());
}
extern "C" void fruki_host_base_close() noexcept {
    XGameRuntimeUninitialize();
}
// These are FRUKI-private bit assignments, not XGameRuntimeFeature ordinals.
// Do not offer other families until a real integrated implementation exists.
extern "C" uint32_t fruki_host_base_features() noexcept {
    using F = XGameRuntimeFeature;
    return (XGameRuntimeIsFeatureAvailable(F::XError) ? 1u : 0u) |
           (XGameRuntimeIsFeatureAvailable(F::XThread) ? 2u : 0u) |
           (XGameRuntimeIsFeatureAvailable(F::XSystem) ? 4u : 0u);
}
