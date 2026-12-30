#include "heap.hpp"
#include "fruki_audio.hpp"
#include <cmath>
#include <cstring>
#include <iostream>
#include <limits>
#include <stdexcept>
#include <type_traits>
using namespace fruki::audio;

namespace {
void check(bool ok,const char* s){if(!ok)throw std::runtime_error(s);}
bool near(float a,float b){return std::abs(a-b)<1e-4f;}
static_assert(sizeof(float)==4 && std::numeric_limits<float>::is_iec559,"32-bit IEEE PCM host");
std::uint32_t bytes_for(std::size_t n) {
    check(n<=std::numeric_limits<std::uint32_t>::max()/sizeof(float),"size overflow");
    return static_cast<std::uint32_t>(n*sizeof(float));
}
// No raw guest or host pointers: the heap permits only owned generation/range copies.
Error write_pcm(Heap& heap,AudioAddress dest,const std::vector<float>& samples) {
    std::vector<std::byte> bytes(bytes_for(samples.size()));
    if(!bytes.empty())std::memcpy(bytes.data(),samples.data(),bytes.size());
    return heap.write(dest,bytes);
}
std::vector<float> read_pcm(Heap& heap,AudioAddress source,std::size_t n) {
    std::vector<std::byte> bytes;
    check(heap.read(source,bytes_for(n),bytes)==Error::ok,"heap read range/generation");
    std::vector<float> pcm(n);
    if(!bytes.empty())std::memcpy(pcm.data(),bytes.data(),bytes.size());
    return pcm;
}
Job control(Command c,Mode mode=Mode::fft) {
    Job j;j.command=c;j.mode=mode;j.frames=512;j.channels=2;return j;
}
Result run(Host& host,Job j) {
    auto sub=host.submit(std::move(j));
    check(sub.status==Status::ok,"audio admitted");
    auto result=host.wait();
    check(result&&result->sequence==sub.sequence&&result->status==Status::ok,"audio result");
    return std::move(*result);
}
Result process(Host& host,Heap& heap,AudioAddress source,std::size_t n) {
    Job work=control(Command::process);work.samples=read_pcm(heap,source,n);
    return run(host,std::move(work));
}
}
int main(){
 try{
    auto& heap=Heap::process();
    check(heap.create(64*1024)==Error::ok,"create heap");
    Allocation input{},output{};
    check(heap.allocate(bytes_for(1024),16,input)==Error::ok,"allocate PCM");
    check(heap.allocate(bytes_for(2048),16,output)==Error::ok,"allocate output");
    std::vector<float> pulse(1024);pulse[0]=1.0f; // neutral impulse left channel, no playback
    check(write_pcm(heap,input.audio,pulse)==Error::ok,"write PCM");
    check(write_pcm(heap,input.audio,std::vector<float>(1025))==Error::invalid_address,"overflow rejects");
    auto stale=input.audio;
    Host host(4);
    run(host,control(Command::activate,Mode::fft));
    auto fft=process(host,heap,input.audio,1024);
    check(fft.frames==512&&fft.channels==2&&fft.samples.size()==2048,"FFT shape");
    check(write_pcm(heap,output.audio,fft.samples)==Error::ok,"write spectrum");
    auto spec=read_pcm(heap,output.audio,2048);
    for(std::size_t k=0;k<512;++k)
      check(near(spec[4*k],1)&&near(spec[4*k+1],0)&&near(spec[4*k+2],0)&&near(spec[4*k+3],0),"FFT stereo impulse");
    run(host,control(Command::deactivate));
    run(host,control(Command::activate,Mode::ifft));
    auto ret=process(host,heap,output.audio,2048);
    check(write_pcm(heap,input.audio,ret.samples)==Error::ok,"write reconstructed PCM");
    auto restored=read_pcm(heap,input.audio,1024);
    for(std::size_t k=0;k<restored.size();++k)check(near(restored[k],pulse[k]),"reconstructed PCM");
    run(host,control(Command::deactivate));
    auto c=control(Command::activate,Mode::convolution);c.samples={1,0.5f};run(host,std::move(c));
    std::fill(pulse.begin(),pulse.end(),0);pulse[1022]=1;
    check(write_pcm(heap,input.audio,pulse)==Error::ok,"FIR input");
    auto first=process(host,heap,input.audio,1024);check(write_pcm(heap,output.audio,first.samples)==Error::ok,"FIR output");
    check(near(read_pcm(heap,output.audio,1024)[1022],1),"FIR impulse");
    check(write_pcm(heap,input.audio,std::vector<float>(1024))==Error::ok,"FIR next input");
    auto next=process(host,heap,input.audio,1024);
    check(write_pcm(heap,output.audio,next.samples)==Error::ok,"FIR next output");
    auto tail=read_pcm(heap,output.audio,1024);check(near(tail[0],0.5f)&&near(tail[1],0),"FIR tail");
    run(host,control(Command::deactivate));host.close();
    check(heap.release(input.host)==Error::ok,"release PCM");
    std::vector<std::byte> unused;
    check(heap.read(stale,4,unused)==Error::invalid_address,"stale read");
    check(write_pcm(heap,stale,{0})==Error::invalid_address,"stale write");
    Allocation reused{};
    check(heap.allocate(bytes_for(1024),16,reused)==Error::ok,"reuse");
    check(reused.audio.generation!=stale.generation,"generation changes");
    check(heap.read(stale,4,unused)==Error::invalid_address,"stale after reuse");
    check(heap.release(reused.host)==Error::ok&&heap.release(output.host)==Error::ok,"release all");
    HeapState state{};check(heap.state(state)==Error::ok&&state.allocations==0&&state.allocated_bytes==0,"no live allocation");
    std::cout<<"PASS heap -> PCM -> FFT/IFFT -> heap -> FIR across blocks -> free/stale/reuse; zero live allocations\n";
 }catch(std::exception const& e){std::cerr<<e.what()<<'\n';return 1;}
}
