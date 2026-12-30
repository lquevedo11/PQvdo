#include "fruki_audio_abi.h"
#include "xapu.hpp"
#include <chrono>
#include <cstring>
#include <limits>
#include <map>
#include <memory>
#include <mutex>
#include <new>
#include <optional>
#include <system_error>
#include <thread>

namespace {
using namespace fruki::xapu;
constexpr uint32_t packet_max=1276, input_capacity=1280, output_capacity=7680;
constexpr size_t max_decoders=32; // Fruki host-only resource budget, not console capacity.
struct Session {
    std::mutex lock;
    XApuHandle xapu{};
    uint8_t* memory=nullptr;
    uint32_t channels=0;
    bool closed=false, pending=false;
    std::optional<XApuResult> completed;
    ~Session() { if(xapu) (void)XApuDisconnect(xapu); }
};
struct Registry {
    std::mutex lock;
    std::map<uint64_t,std::shared_ptr<Session>> sessions;
    uint64_t next_token=0;
    size_t opening=0,closing=0;
    ~Registry(){
        // Underlying XAPU has its own process registry. Do not call into another
        // translation unit's static state during teardown of abandoned handles.
        for(auto& entry:sessions)entry.second->xapu=nullptr;
    }
};
Registry& registry(){static Registry r;return r;}
struct Reservation {
    bool active=false;
    Reservation(){
        auto& reg=registry();
        std::lock_guard<std::mutex> lock(reg.lock);
        if(reg.sessions.size()+reg.opening+reg.closing < max_decoders && reg.next_token != UINT64_MAX) {
            ++reg.opening;active=true;
        }
    }
    ~Reservation(){if(active){auto& reg=registry();std::lock_guard<std::mutex> lock(reg.lock);--reg.opening;}}
};
struct ClosingReservation {
    bool active=false;
    ~ClosingReservation(){if(active){auto& reg=registry();std::lock_guard<std::mutex> lock(reg.lock);--reg.closing;}}
};
std::shared_ptr<Session> find(FrukiOpusHandle h) {
    auto& reg=registry();
    std::lock_guard<std::mutex> lock(reg.lock);
    auto it=reg.sessions.find(h.value);
    return it == reg.sessions.end() ? nullptr : it->second;
}
template<class F> FrukiAudioStatus protect(F f) noexcept {
    try {return f();}
    catch(const std::bad_alloc&) {return E_OUTOFMEMORY_;}
    catch(const std::system_error&) {return XAPU_E_NO_DEVICE_RESOURCES;}
    catch(...) {return XAPU_E_PROCESSING_ERROR;}
}
HRESULT initial_result(Session& s) {
    const auto deadline=std::chrono::steady_clock::now()+std::chrono::seconds(2);
    for (;;) {
        XApuResult r{};
        const auto hr=XApuDequeueResult(s.xapu,&r);
        if(hr==S_OK_) return r.errorCode;
        if(hr!=XAPU_E_PENDING_RESULTS || std::chrono::steady_clock::now()>=deadline) return hr;
        std::this_thread::sleep_for(std::chrono::milliseconds(1));
    }
}
}
extern "C" uint32_t fruki_audio_abi_version(void){return FRUKI_AUDIO_ABI_VERSION;}
extern "C" FrukiAudioStatus fruki_audio_opus_open(uint32_t channels,FrukiOpusHandle* handle){
    if(!handle)return E_POINTER_;
    handle->value=0;
    if(channels<1||channels>2)return E_INVALIDARG_;
    return protect([&]() -> HRESULT {
        Reservation reserve;
        if(!reserve.active)return XAPU_E_NO_DEVICE_RESOURCES;
        auto s=std::make_shared<Session>();
        s->channels=channels;
        XApuConnectInputParameters in{XApuProcessType::DecodeOpus,1,1,input_capacity+output_capacity,0,XApuConnectOptions::None};
        XApuConnectOutputParameters out{};
        auto hr=XApuConnect(&in,&out,&s->xapu);
        if(hr!=S_OK_)return hr;
        if(!s->xapu||!out.baseData)return XAPU_E_PROCESSING_ERROR;
        s->memory=static_cast<uint8_t*>(out.baseData);
        XApuDecodeConvertActivateCommand a{};
        a.id.type=XApuCommandType::Activate;a.channelCount=channels;
        hr=XApuEnqueueCommand(s->xapu,&a.id,nullptr);
        if(hr!=S_OK_)return hr;
        hr=initial_result(*s);
        if(hr!=S_OK_)return hr;
        auto& reg=registry();
        std::lock_guard<std::mutex> lock(reg.lock);
        if(reg.next_token==UINT64_MAX)return XAPU_E_NO_DEVICE_RESOURCES;
        const auto token=reg.next_token+1;
        if(!reg.sessions.emplace(token,s).second)return XAPU_E_NO_DEVICE_RESOURCES;
        reg.next_token=token;
        handle->value=token;
        return S_OK_;
    });
}
extern "C" FrukiAudioStatus fruki_audio_opus_submit(FrukiOpusHandle h,const uint8_t* packet,
    uint32_t bytes,uint32_t first,uint32_t count){
    if(!packet)return E_POINTER_;
    if(!bytes||bytes>packet_max||first>960||(count>960&&count!=UINT32_MAX))return E_INVALIDARG_;
    return protect([&]() -> HRESULT{
        auto s=find(h);if(!s)return E_INVALIDARG_;
        std::lock_guard<std::mutex> lock(s->lock);
        if(s->closed)return E_INVALIDARG_;
        if(s->pending)return XAPU_E_QUEUE_FULL;
        std::memcpy(s->memory,packet,bytes);
        XApuDecodeConvertCommand c{};
        c.id.type=XApuCommandType::Process;c.inputData=s->memory;c.inputDataLength=bytes;
        c.firstFrameIndex=first;c.frameCount=count;
        c.outputData=s->memory+input_capacity;c.maxOutputDataLength=output_capacity;
        const auto hr=XApuEnqueueCommand(s->xapu,&c.id,nullptr);
        if(hr==S_OK_)s->pending=true;
        return hr;
    });
}
extern "C" FrukiAudioStatus fruki_audio_opus_reset(FrukiOpusHandle h){
    return protect([&]() -> HRESULT{
        auto s=find(h);if(!s)return E_INVALIDARG_;
        std::lock_guard<std::mutex> lock(s->lock);
        if(s->closed)return E_INVALIDARG_;
        if(s->pending)return XAPU_E_QUEUE_FULL;
        XApuCommandId id{XApuCommandType::Reset,0,0,XApuCommandOptions::None,nullptr};
        const auto hr=XApuEnqueueCommand(s->xapu,&id,nullptr);
        if(hr==S_OK_)s->pending=true;
        return hr;
    });
}
extern "C" FrukiAudioStatus fruki_audio_opus_poll(FrukiOpusHandle h,float* pcm,uint32_t capacity,
    uint32_t* required,uint32_t* frames){
    if(!required||!frames)return E_POINTER_;
    *required=*frames=0;
    if(!pcm&&capacity)return E_POINTER_;
    if(capacity>1920)return E_INVALIDARG_;
    return protect([&]() -> HRESULT{
        auto s=find(h);if(!s)return E_INVALIDARG_;
        std::lock_guard<std::mutex> lock(s->lock);
        if(s->closed||!s->pending)return E_INVALIDARG_;
        if(!s->completed){
            XApuResult r{};
            const auto hr=XApuDequeueResult(s->xapu,&r);
            if(hr!=S_OK_)return hr;
            s->completed=r;
        }
        const auto& r=*s->completed;
        const auto consume=[&]{s->completed.reset();s->pending=false;};
        if(r.errorCode!=S_OK_){const auto hr=r.errorCode;consume();return hr;}
        if(r.outputFrameCount>960){consume(); return XAPU_E_PROCESSING_ERROR;}
        const auto n=r.outputFrameCount*s->channels;
        if(r.outputDataLength!=n*sizeof(float)||
           (n&&r.outputData!=s->memory+input_capacity)){
            consume();return XAPU_E_PROCESSING_ERROR;
        }
        *required=n;*frames=r.outputFrameCount;
        if(n>capacity)return XAPU_E_BUFFER_TOO_SMALL;
        if(n)std::memcpy(pcm,r.outputData,n*sizeof(float));
        consume();return S_OK_;
    });
}
extern "C" FrukiAudioStatus fruki_audio_opus_close(FrukiOpusHandle h){
    return protect([&]() -> HRESULT{
        ClosingReservation reserve;
        std::shared_ptr<Session> s;
        {
            auto& reg=registry();
            std::lock_guard<std::mutex> lock(reg.lock);
            const auto it=reg.sessions.find(h.value);if(it==reg.sessions.end())return E_INVALIDARG_;
            s=std::move(it->second);reg.sessions.erase(it);
            ++reg.closing;reserve.active=true;
        }
        std::lock_guard<std::mutex> lock(s->lock);
        s->closed=true;
        const bool pending=s->pending;
        const auto hr=XApuDisconnect(s->xapu);
        s->xapu=nullptr;s->memory=nullptr;s->completed.reset();s->pending=false;
        return hr==S_OK_&&pending ? XAPU_E_PENDING_RESULTS : hr;
    });
}
