#include "fruki_audio.hpp"
#include <algorithm>
#include <cmath>
#include <complex>
#include <condition_variable>
#include <limits>
#include <mutex>
#include <stdexcept>
#include <thread>
#ifdef FRUKI_HAVE_OPUS
#include <opus/opus.h>
#endif

namespace fruki::audio {
namespace {
using Complex=std::complex<double>;
bool finite(const std::vector<float>& v) {
    return std::all_of(v.begin(),v.end(),[](float f){return std::isfinite(f);});
}
bool fft_size(unsigned n) {return n==512 || n==1024 || n==2048;}
void transform(std::vector<Complex>& a, bool inverse) {
    const auto n=a.size();
    for(std::size_t i=1,j=0;i<n;++i) {
        auto bit=n>>1;
        for(;j&bit;bit>>=1) j^=bit;
        j^=bit;
        if(i<j) std::swap(a[i],a[j]);
    }
    for(std::size_t len=2;len<=n;len*=2) {
        const auto angle=(inverse?2.0:-2.0)*std::acos(-1.0)/static_cast<double>(len);
        const Complex step=std::polar(1.0,angle);
        for(std::size_t k=0;k<n;k+=len) {
            Complex w=1;
            for(std::size_t j=0;j<len/2;++j) {
                auto u=a[k+j],v=a[k+j+len/2]*w;
                a[k+j]=u+v; a[k+j+len/2]=u-v; w*=step;
            }
        }
    }
    if(inverse) for(auto& x:a) x/=static_cast<double>(n);
}
}
struct Host::Impl {
    struct Slot {std::optional<Job> job; std::optional<Result> result; std::uint64_t seq=0;};
    std::mutex lock, close_lock;
    std::condition_variable work, ready;
    std::vector<Slot> slots;
    std::size_t write=0, run=0, read=0, occupied=0, queued=0, completed=0;
    std::uint64_t sequence=0;
    bool closing=false, ended=false;

    // Worker-owned state. No borrowed buffers or guest addresses.
    bool active=false;
    Mode mode=Mode::fft;
    unsigned channels=0, frames=0;
    std::vector<float> impulse, history;
    std::size_t cursor=0;
#ifdef FRUKI_HAVE_OPUS
    struct DecoderDelete {void operator()(OpusDecoder* p) const noexcept {opus_decoder_destroy(p);}};
    std::unique_ptr<OpusDecoder,DecoderDelete> decoder;
#endif
    std::thread worker;
    explicit Impl(unsigned cap):slots(cap),worker([this]{loop();}){}
    ~Impl(){close();}
    void close() {
        std::lock_guard<std::mutex> one(close_lock);
        {std::lock_guard<std::mutex> guard(lock);closing=true;}
        work.notify_one();
        if(worker.joinable()) worker.join();
    }
    Result result(std::uint64_t seq, Status s) {Result r;r.sequence=seq;r.status=s;r.channels=channels;r.frames=frames;return r;}
    Status activate(Job const& j) {
        if(active) return Status::already_active;
        if(j.channels<1 || j.channels>2 || !j.packet.empty() || !finite(j.samples)) return Status::invalid;
        switch(j.mode) {
        case Mode::fft: case Mode::ifft:
            if(!fft_size(j.frames)||!j.samples.empty()) return Status::invalid;
            break;
        case Mode::convolution:
            if((j.frames!=512&&j.frames!=1024)||j.samples.empty()||j.samples.size()>4096) return Status::invalid;
            impulse=j.samples;
            history.assign(impulse.size()*j.channels,0.0f);
            cursor=0;
            break;
        case Mode::opus:
#ifdef FRUKI_HAVE_OPUS
            if(j.frames<120||j.frames>5760||!j.samples.empty()) return Status::invalid;
            {
                int err=0;
                decoder.reset(opus_decoder_create(48000,static_cast<int>(j.channels),&err));
                if(err!=OPUS_OK || !decoder) return Status::failure;
            }
            break;
#else
            return Status::unsupported;
#endif
        default: return Status::unsupported;
        }
        mode=j.mode;channels=j.channels;frames=j.frames;active=true;
        return Status::ok;
    }
    Status reset() {
        if(!active)return Status::inactive;
        if(mode==Mode::convolution){std::fill(history.begin(),history.end(),0.0f);cursor=0;}
#ifdef FRUKI_HAVE_OPUS
        if(mode==Mode::opus && opus_decoder_ctl(decoder.get(),OPUS_RESET_STATE)!=OPUS_OK)return Status::failure;
#endif
        return Status::ok;
    }
    void deactivate() {
        active=false;
        impulse.clear();history.clear();cursor=0;channels=frames=0;
#ifdef FRUKI_HAVE_OPUS
        decoder.reset();
#endif
    }
    Result process(Job const& j,std::uint64_t seq) {
        if(!active)return result(seq,Status::inactive);
        if(!finite(j.samples))return result(seq,Status::invalid);
        auto r=result(seq,Status::ok);
#ifdef FRUKI_HAVE_OPUS
        if(mode==Mode::opus) {
            if(j.packet.empty()||j.packet.size()>1276||!j.samples.empty())return result(seq,Status::invalid);
            r.samples.resize(static_cast<std::size_t>(frames)*channels);
            const int got=opus_decode_float(decoder.get(),j.packet.data(),static_cast<opus_int32>(j.packet.size()),r.samples.data(),static_cast<int>(frames),0);
            if(got<0)return result(seq,Status::decode_error);
            r.frames=static_cast<unsigned>(got);
            r.samples.resize(static_cast<std::size_t>(got)*channels);
            return r;
        }
#endif
        const auto n=static_cast<std::size_t>(frames)*channels;
        if(!j.packet.empty()||j.samples.size()!=(mode==Mode::ifft?2*n:n))return result(seq,Status::invalid);
        if(mode==Mode::convolution) {
            r.samples.resize(n);
            const auto taps=impulse.size();
            for(unsigned f=0;f<frames;++f) {
                for(unsigned c=0;c<channels;++c) {
                    history[c*taps+cursor]=j.samples[f*channels+c];
                    double y=0;
                    for(std::size_t k=0;k<taps;++k)
                        y+=static_cast<double>(impulse[k])*history[c*taps+(cursor+taps-k)%taps];
                    r.samples[f*channels+c]=static_cast<float>(y);
                }
                cursor=(cursor+1)%taps;
            }
        } else if(mode==Mode::fft||mode==Mode::ifft) {
            const bool inv=mode==Mode::ifft;
            r.samples.resize(inv?n:2*n);
            std::vector<Complex> a(frames);
            for(unsigned c=0;c<channels;++c) {
                for(unsigned f=0;f<frames;++f) {
                    const auto idx=f*channels+c;
                    a[f]=inv?Complex(j.samples[2*idx],j.samples[2*idx+1]):Complex(j.samples[idx],0);
                }
                transform(a,inv);
                for(unsigned f=0;f<frames;++f) {
                    const auto idx=f*channels+c;
                    if(inv) {
                        if(std::abs(a[f].imag())>1e-4*(1+std::abs(a[f].real())))return result(seq,Status::invalid);
                        r.samples[idx]=static_cast<float>(a[f].real());
                    } else {
                        r.samples[2*idx]=static_cast<float>(a[f].real());
                        r.samples[2*idx+1]=static_cast<float>(a[f].imag());
                    }
                }
            }
        } else return result(seq,Status::unsupported);
        if(!finite(r.samples))return result(seq,Status::failure);
        return r;
    }
    Result execute(Job const& j,std::uint64_t seq) {
        switch(j.command) {
        case Command::activate:return result(seq,activate(j));
        case Command::process:return process(j,seq);
        case Command::reset:return result(seq,reset());
        case Command::deactivate:
            if(!active)return result(seq,Status::inactive);
            deactivate();return result(seq,Status::ok);
        case Command::query:return result(seq,active?Status::ok:Status::inactive);
        default:return result(seq,Status::unsupported);
        }
    }
    void loop() {
        for(;;) {
            Job job;std::uint64_t seq;
            {std::unique_lock<std::mutex> guard(lock);work.wait(guard,[&]{return queued||closing;});
             if(!queued){ended=true;ready.notify_all();return;}
             auto& slot=slots[run];job=std::move(*slot.job);slot.job.reset();seq=slot.seq;--queued;}
            Result r;
            try{r=execute(job,seq);}catch(...){deactivate();r=result(seq,Status::failure);}
            {std::lock_guard<std::mutex> guard(lock);slots[run].result=std::move(r);
             run=(run+1)%slots.size();++completed;}
            ready.notify_one();
        }
    }
    std::optional<Result> take_locked() {
        if(!completed)return std::nullopt;
        auto r=std::move(slots[read].result);slots[read].result.reset();
        read=(read+1)%slots.size();--completed;--occupied;return r;
    }
};
Host::Host(unsigned cap) {
    if(!cap||cap>64)throw std::invalid_argument("Fruki audio queue capacity");
    p_=std::make_unique<Impl>(cap);
}
Host::~Host()=default;
Submitted Host::submit(Job job) {
    // Bound retained payloads. Reject oversized commands before admission.
    if(job.samples.size()>8192||job.packet.size()>1276)return {Status::invalid,0};
    std::lock_guard<std::mutex> g(p_->lock);
    if(p_->closing)return {Status::closed,0};
    if(p_->occupied==p_->slots.size())return {Status::full,0};
    if(p_->sequence==std::numeric_limits<std::uint64_t>::max()) return {Status::failure,0};
    auto& slot=p_->slots[p_->write];slot.seq=++p_->sequence;slot.job=std::move(job);
    p_->write=(p_->write+1)%p_->slots.size();++p_->occupied;++p_->queued;
    p_->work.notify_one();return {Status::ok,slot.seq};
}
std::optional<Result> Host::take(){std::lock_guard<std::mutex> g(p_->lock);return p_->take_locked();}
std::optional<Result> Host::wait(){std::unique_lock<std::mutex> g(p_->lock);p_->ready.wait(g,[&]{return p_->completed||p_->ended;});return p_->take_locked();}
void Host::close(){p_->close();}
}
