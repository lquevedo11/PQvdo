#include "fruki_audio.hpp"
#include <algorithm>
#include <cmath>
#include <iostream>
#include <stdexcept>
#ifdef FRUKI_HAVE_OPUS
#include <opus/opus.h>
#endif
using namespace fruki::audio;
void check(bool ok,const char* s){if(!ok)throw std::runtime_error(s);}
Job command(Command c){Job j;j.command=c;return j;}
Job activation(Mode m,unsigned frames=512,unsigned channels=1,std::vector<float> coeff={}) {
    Job j=command(Command::activate);j.mode=m;j.frames=frames;j.channels=channels;j.samples=std::move(coeff);return j;
}
Result call(Host& h,Job j,Status expected=Status::ok){
    auto sub=h.submit(std::move(j));check(sub.status==Status::ok,"submit");
    auto r=h.wait();check(r.has_value()&&r->sequence==sub.sequence&&r->status==expected,"result");
    return std::move(*r);
}
Job data(std::vector<float> samples){Job j=command(Command::process);j.samples=std::move(samples);return j;}
bool near(float a,float b){return std::abs(a-b)<1e-4f;}
int main(){
 try{
    Host h(2);
    auto a=h.submit(activation(Mode::fft));auto q=h.submit(command(Command::query));
    check(a.status==Status::ok&&q.status==Status::ok&&q.sequence==a.sequence+1,"fifo submit");
    check(h.submit(command(Command::query)).status==Status::full,"bounded outstanding");
    auto ar=h.wait();auto qr=h.wait();
    check(ar&&qr&&ar->sequence==a.sequence&&qr->sequence==q.sequence&&ar->status==Status::ok&&qr->status==Status::ok,"fifo results");
    call(h,activation(Mode::fft),Status::already_active);
    std::vector<float> impulse(512);impulse[0]=1;
    auto spectrum=call(h,data(impulse));
    check(spectrum.samples.size()==1024,"FFT shape");
    for(unsigned n=0;n<512;n++) check(near(spectrum.samples[2*n],1)&&near(spectrum.samples[2*n+1],0),"impulse FFT");
    call(h,command(Command::deactivate));
    call(h,activation(Mode::ifft));
    auto time=call(h,data(spectrum.samples));
    check(time.samples.size()==512,"IFFT shape");
    for(unsigned n=0;n<512;n++) check(near(time.samples[n],impulse[n]),"IFFT roundtrip");
    call(h,command(Command::deactivate));
    call(h,activation(Mode::convolution,512,2,{1,0.5f}));
    std::vector<float> stereo(1024);stereo[1022]=1; // left-channel impulse at block boundary
    auto first=call(h,data(stereo));auto next=call(h,data(std::vector<float>(1024)));
    check(near(first.samples[1022],1)&&near(next.samples[0],0.5f)&&near(next.samples[1],0),"FIR history/channels");
    call(h,data(stereo));call(h,command(Command::reset));
    auto cleared=call(h,data(std::vector<float>(1024)));
    check(std::all_of(cleared.samples.begin(),cleared.samples.end(),[](float f){return f==0;}),"FIR reset");
    call(h,command(Command::deactivate));
    call(h,activation(Mode::hardware),Status::unsupported);
    call(h,activation(Mode::pcm_conversion),Status::unsupported);
    call(h,data(impulse),Status::inactive);
#ifdef FRUKI_HAVE_OPUS
    int err=0;
    auto* enc=opus_encoder_create(48000,1,OPUS_APPLICATION_AUDIO,&err);
    check(enc&&err==OPUS_OK,"real encoder");
    std::vector<float> pcm(960);pcm[100]=0.5f; // isolated nonmusical pulse
    std::vector<std::uint8_t> packet(1276);
    int bytes=opus_encode_float(enc,pcm.data(),960,packet.data(),static_cast<opus_int32>(packet.size()));
    opus_encoder_destroy(enc);
    check(bytes>0,"encoded packet");
    packet.resize(static_cast<std::size_t>(bytes));
    call(h,activation(Mode::opus,960));
    Job decode=command(Command::process);decode.packet=packet;
    auto result=call(h,decode);
    check(result.frames==960&&result.samples.size()==960&&std::any_of(result.samples.begin(),result.samples.end(),[](float f){return std::isfinite(f)&&std::abs(f)>0.0001f;}),"real Opus decoded signal");
    call(h,command(Command::reset));
    check(call(h,decode).samples==result.samples,"Opus reset exact");
    decode.packet={255};call(h,decode,Status::decode_error);
    call(h,command(Command::deactivate));
    std::cout<<"PASS real Opus encode/decode/reset/corruption\n";
#else
    call(h,activation(Mode::opus),Status::unsupported);
#endif
    auto tail=h.submit(command(Command::query));h.close();auto tr=h.wait();
    check(tr&&tr->sequence==tail.sequence&&tr->status==Status::inactive,"close drains");
    check(!h.wait()&&h.submit(command(Command::query)).status==Status::closed,"close rejects");
    std::cout<<"PASS FIFO/capacity, FFT/IFFT, FIR cross-block/reset, unsupported, close\n";
 }catch(std::exception const& e){std::cerr<<e.what()<<"\n";return 1;}
}
