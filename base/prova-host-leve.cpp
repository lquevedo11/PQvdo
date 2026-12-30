#include "fruki_base.h"
#include <atomic>
#include <thread>
#include <cstdio>
static std::atomic<unsigned> events{0};
static void CALLBACK mudou(XSystemHandle a, XSystemHandleType t, XSystemHandleCallbackReason r, void*) {
    if (t==GameSaveUpdate && XSystemIsHandleValid(a)==(r==Created)) ++events;
}
#define CHECK(e) do { if (!(e)) { std::printf("falha linha %d\n",__LINE__); return 1; } } while(0)
int main() {
    using F = XGameRuntimeFeature;
    CHECK(!XGameRuntimeIsFeatureAvailable(F::XSystem));
    CHECK(XGameRuntimeInitialize()==S_OK);
    CHECK(XGameRuntimeIsFeatureAvailable(F::XSystem));
    CHECK(!XGameRuntimeIsFeatureAvailable(F::XUser));
    CHECK(XSystemGetDeviceType()==XSystemDeviceType::Pc);
    CHECK(XThreadSetTimeSensitive(true)==S_OK);
    std::atomic<bool> independente{false};
    std::thread([&]{ independente=!XThreadIsTimeSensitive(); }).join();
    CHECK(independente && XThreadIsTimeSensitive());
    CHECK(XThreadSetTimeSensitive(false)==S_OK);
    CHECK(XSystemHandleTrack(mudou,nullptr)==S_OK);
    int token=0; fruki_base_alca(&token,GameSaveUpdate,Created);
    CHECK(XSystemIsHandleValid(&token));
    fruki_base_alca(&token,GameSaveUpdate,Destroyed);
    CHECK(!XSystemIsHandleValid(&token) && events==2);
    CHECK(XSystemHandleTrack(nullptr,nullptr)==S_OK);
    XGameRuntimeUninitialize();
    CHECK(!XGameRuntimeIsFeatureAvailable(F::XSystem));
    std::puts("FRUKI_BASE_HOST_LEVE_OK");
}
