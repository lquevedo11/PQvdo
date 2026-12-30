// O percurso da página "Single-stream Opus audio decoding with the XAPU API", com
// um sinal nosso, comparado amostra a amostra com a libopus chamada diretamente.
#include "xapu.hpp"
#include <algorithm>
#include <atomic>
#include <cmath>
#include <cstring>
#include <iostream>
#include <stdexcept>
#include <thread>
#include <vector>
#ifdef FRUKI_HAVE_OPUS
#include <opus/opus.h>
#endif
using namespace fruki::xapu;
namespace {
void exigir(bool ok, const char* s) { if (!ok) throw std::runtime_error(s); }
#define EXIGIR(c) exigir((c), #c)
#ifdef FRUKI_HAVE_OPUS
XApuResult esperar(XApuHandle h) {
    XApuResult r{};
    HRESULT hr;
    while ((hr = XApuDequeueResult(h, &r)) == XAPU_E_PENDING_RESULTS) std::this_thread::yield();
    EXIGIR(hr == S_OK_);
    return r;
}
std::vector<std::vector<std::uint8_t>> codificar(int canais, int quadros, int n) {
    int e = 0;
    auto* enc = opus_encoder_create(48000, canais, OPUS_APPLICATION_AUDIO, &e);
    EXIGIR(enc && e == OPUS_OK);
    std::vector<std::vector<std::uint8_t>> v;
    for (int k = 0; k < n; ++k) {
        std::vector<float> pcm(std::size_t(quadros * canais));
        for (int i = 0; i < quadros; ++i)
            for (int c = 0; c < canais; ++c) pcm[std::size_t(i * canais + c)] = 0.3f * std::sin(0.03f * float(1 + c) * float(k * quadros + i));
        std::vector<std::uint8_t> p(1276);
        const int b = opus_encode_float(enc, pcm.data(), quadros, p.data(), 1276);
        EXIGIR(b > 0);
        p.resize(std::size_t(b));
        v.push_back(p);
    }
    opus_encoder_destroy(enc);
    return v;
}
void prova(std::uint32_t canais) {
    constexpr std::uint32_t ENT = 1280, SAI = 7680;
    const auto pacotes = codificar(int(canais), 960, 12);
    XApuConnectInputParameters in{XApuProcessType::DecodeOpus, 1, 1, ENT + SAI, 0, XApuConnectOptions::None};
    XApuConnectOutputParameters out{};
    XApuHandle h{};
    EXIGIR(XApuConnect(&in, &out, &h) == S_OK_ && h && out.baseData && !out.resultReadyEvent);
    auto* base = static_cast<std::uint8_t*>(out.baseData);
    EXIGIR(reinterpret_cast<std::uintptr_t>(base) % 16 == 0);
    int marca = 0;
    XApuDecodeConvertActivateCommand a{};
    a.id = {XApuCommandType::Activate, 0, 7, XApuCommandOptions::None, &marca};
    a.channelCount = canais;
    std::uint32_t total = 0, prontos = 0;
    EXIGIR(XApuEnqueueCommand(h, &a.id, &total) == S_OK_ && total == 1);
    EXIGIR(XApuEnqueueCommand(h, &a.id, nullptr) == XAPU_E_QUEUE_FULL);
    auto r = esperar(h);
    EXIGIR(r.errorCode == S_OK_ && r.id.type == XApuCommandType::Activate && r.id.sequence == 7 && r.id.context == &marca);

    int e = 0;
    auto* dec = opus_decoder_create(48000, int(canais), &e);
    EXIGIR(dec);
    std::vector<float> certo(960 * canais), primeiro;
    double energia = 0;
    XApuDecodeConvertCommand c{};
    c.id.type = XApuCommandType::Process;
    c.inputData = base;
    c.outputData = base + ENT;
    c.maxOutputDataLength = SAI;
    const auto pedir = [&](const std::vector<std::uint8_t>& p, std::uint32_t de, std::uint32_t n) {
        std::memcpy(base, p.data(), p.size());
        std::fill(base + ENT, base + ENT + SAI, std::uint8_t(0xCD));
        c.inputDataLength = std::uint32_t(p.size());
        c.firstFrameIndex = de;
        c.frameCount = n;
        EXIGIR(XApuEnqueueCommand(h, &c.id, &total) == S_OK_);
        return esperar(h);
    };
    for (std::size_t k = 0; k < pacotes.size(); ++k) {
        EXIGIR(opus_decode_float(dec, pacotes[k].data(), int(pacotes[k].size()), certo.data(), 960, 0) == 960);
        // O quarto é cortado dos dois lados; o quinto é só de preparo.
        const std::uint32_t de = k == 3 ? 100 : k == 4 ? 960 : 0, n = k == 3 ? 200 : 0xFFFFFFFF, esperado = k == 3 ? 200 : k == 4 ? 0 : 960;
        r = pedir(pacotes[k], de, n);
        EXIGIR(r.errorCode == S_OK_ && r.outputFrameCount == esperado && r.outputDataLength == esperado * canais * 4);
        EXIGIR(r.outputData == base + ENT && r.inputData == base && r.inputDataLength == pacotes[k].size());
        EXIGIR(!std::memcmp(base + ENT, certo.data() + de * canais, r.outputDataLength));
        EXIGIR(r.outputDataLength == SAI || base[ENT + r.outputDataLength] == 0xCD);
        for (float f : certo) energia += double(f) * double(f);
        if (!k) primeiro = certo;
    }
    opus_decoder_destroy(dec);
    EXIGIR(energia > 100);

    XApuCommandId id{XApuCommandType::Reset, 0, 0, XApuCommandOptions::None, nullptr};
    EXIGIR(XApuEnqueueCommand(h, &id, nullptr) == S_OK_ && esperar(h).errorCode == S_OK_);
    EXIGIR(pedir(pacotes[0], 0, 960).errorCode == S_OK_ && !std::memcmp(base + ENT, primeiro.data(), primeiro.size() * 4));

    r = pedir({255}, 0, 960);
    EXIGIR(r.errorCode == XAPU_E_BAD_OPUS_PACKET && !r.outputFrameCount && base[ENT] == 0xCD);
    EXIGIR(pedir(codificar(int(canais), 1920, 1)[0], 0, 960).errorCode == XAPU_E_BAD_OPUS_PACKET); // 40 ms
    c.maxOutputDataLength = 16;
    EXIGIR(pedir(pacotes[0], 0, 960).errorCode == XAPU_E_BUFFER_TOO_SMALL && base[ENT] == 0xCD);
    c.maxOutputDataLength = SAI;
    EXIGIR(XApuEnqueueCommand(h, &a.id, nullptr) == S_OK_ && esperar(h).errorCode == XAPU_E_ALREADY_ACTIVE);

    // Recusas na entrada: nada fica na fila.
    const auto recusa = [&](XApuDecodeConvertCommand x, HRESULT hr) { return XApuEnqueueCommand(h, &x.id, nullptr) == hr; };
    auto x = c; x.inputData = base + 8; EXIGIR(recusa(x, E_INVALIDARG_));
    x = c; x.inputData = reinterpret_cast<void*>(reinterpret_cast<std::uintptr_t>(base) - 16); EXIGIR(recusa(x, E_INVALIDARG_));
    x = c; x.outputData = base + ENT + 16; EXIGIR(recusa(x, E_INVALIDARG_));
    x = c; x.inputData = nullptr; EXIGIR(recusa(x, E_INVALIDARG_));
    x = c; x.maxOutputDataLength = 0xFFFFFFF0; EXIGIR(recusa(x, E_INVALIDARG_));
    x = c; x.inputDataLength = 0; EXIGIR(recusa(x, E_INVALIDARG_));
    x = c; x.inputDataLength = 1277; EXIGIR(recusa(x, E_INVALIDARG_));
    x = c; x.outputData = base + ENT + SAI; x.maxOutputDataLength = 0; EXIGIR(recusa(x, E_INVALIDARG_));
    // A full queue must refuse before reading/copying the would-be packet.
    EXIGIR(XApuEnqueueCommand(h, &a.id, nullptr) == S_OK_);
    EXIGIR(recusa(x, XAPU_E_QUEUE_FULL));
    EXIGIR(esperar(h).errorCode == XAPU_E_ALREADY_ACTIVE);
    x = c; x.id.streamIndex = 1; EXIGIR(recusa(x, XAPU_E_INVALID_STREAM_INDEX));
    x = c; x.id.type = XApuCommandType::Notify; EXIGIR(recusa(x, XAPU_E_INVALID_COMMAND));
    x = c; x.id.options = XApuCommandOptions::SignalOnCompletion; EXIGIR(recusa(x, E_INVALIDARG_));
    EXIGIR(XApuGetResultCount(h, nullptr) == 0);

    id.type = XApuCommandType::Deactivate;
    EXIGIR(XApuEnqueueCommand(h, &id, &total) == S_OK_ && esperar(h).errorCode == S_OK_);
    EXIGIR(XApuEnqueueCommand(h, &c.id, &total) == S_OK_ && esperar(h).errorCode == E_INVALIDARG_);
    EXIGIR(XApuGetResultCount(h, &prontos) == 0 && prontos == total);
    EXIGIR(XApuDisconnect(h) == S_OK_ && XApuDisconnect(h) == E_INVALIDARG_);
    EXIGIR(XApuEnqueueCommand(h, &c.id, nullptr) == E_INVALIDARG_ && XApuDequeueResult(h, &r) == E_INVALIDARG_);
}
void desconectar_concorrente() {
    for (unsigned round = 0; round < 30; ++round) {
        XApuConnectInputParameters in{XApuProcessType::DecodeOpus, 1, 1, 4096, 0, XApuConnectOptions::None};
        XApuConnectOutputParameters out{};
        XApuHandle h{};
        EXIGIR(XApuConnect(&in, &out, &h) == S_OK_);
        std::atomic<bool> started{false}, done{false}, failed{false};
        std::thread t([&] {
            XApuCommandId id{XApuCommandType::Reset, 0, 0, XApuCommandOptions::None, nullptr};
            started = true;
            while (!done.load()) {
                auto hr = XApuEnqueueCommand(h, &id, nullptr);
                if (hr != S_OK_ && hr != E_INVALIDARG_ && hr != XAPU_E_QUEUE_FULL) failed = true;
                XApuResult result{};
                hr = XApuDequeueResult(h, &result);
                if (hr != S_OK_ && hr != E_INVALIDARG_ && hr != XAPU_E_PENDING_RESULTS) failed = true;
            }
            // Fresh calls begun after disconnect are always rejected.
            XApuResult result{};
            if (XApuEnqueueCommand(h, &id, nullptr) != E_INVALIDARG_ ||
                XApuDequeueResult(h, &result) != E_INVALIDARG_) failed = true;
            std::uint32_t total = 99;
            if (XApuGetResultCount(h, &total) != 0 || total != 0) failed = true;
        });
        while (!started.load()) std::this_thread::yield();
        const auto hr = XApuDisconnect(h);
        done = true;
        t.join();
        EXIGIR(hr == S_OK_ || hr == XAPU_E_PENDING_RESULTS);
        EXIGIR(!failed.load());
    }
}
void varios_fluxos(XApuConnectOptions opcoes) {
    constexpr std::uint32_t N = 3, FILA = 4, SAI = 7680;
    const auto pacotes = codificar(2, 960, 3);
    XApuConnectInputParameters in{XApuProcessType::DecodeOpus, N, FILA, 3 * 1280 + N * FILA * SAI, 0, opcoes};
    XApuConnectOutputParameters out{};
    XApuHandle h{};
    EXIGIR(XApuConnect(&in, &out, &h) == S_OK_);
    auto* base = static_cast<std::uint8_t*>(out.baseData);
    for (std::uint32_t k = 0; k < 3; ++k) std::memcpy(base + k * 1280, pacotes[k].data(), pacotes[k].size());
    std::uint32_t seq = 0;
    for (std::uint32_t k = 0; k < FILA; ++k)
        for (std::uint32_t f = 0; f < N; ++f) {
            XApuDecodeConvertActivateCommand a{};
            XApuDecodeConvertCommand c{};
            a.id = c.id = {k ? XApuCommandType::Process : XApuCommandType::Activate, f, seq++, XApuCommandOptions::None, nullptr};
            a.channelCount = 2;
            if (k) {
                c.inputData = base + (k - 1) * 1280;
                c.inputDataLength = std::uint32_t(pacotes[k - 1].size());
                c.outputData = base + 3 * 1280 + (f * FILA + k) * SAI;
                c.maxOutputDataLength = SAI;
                c.frameCount = 0xFFFFFFFF;
            }
            EXIGIR(XApuEnqueueCommand(h, k ? &c.id : &a.id, nullptr) == S_OK_);
        }
    std::vector<std::uint32_t> ultimo(N);
    for (std::uint32_t i = 0; i < seq; ++i) {
        const auto r = esperar(h);
        EXIGIR(r.errorCode == S_OK_);
        EXIGIR(opcoes != XApuConnectOptions::None || r.id.sequence == i);
        EXIGIR(r.id.sequence >= ultimo[r.id.streamIndex]); // dentro do fluxo, sempre em ordem
        ultimo[r.id.streamIndex] = r.id.sequence;
    }
    for (std::uint32_t f = 1; f < N; ++f) EXIGIR(!std::memcmp(base + 3 * 1280 + SAI, base + 3 * 1280 + (f * FILA + 1) * SAI, (FILA - 1) * SAI));
    XApuCommandId id{XApuCommandType::Reset, 0, 0, XApuCommandOptions::None, nullptr};
    EXIGIR(XApuEnqueueCommand(h, &id, nullptr) == S_OK_ && XApuDisconnect(h) == XAPU_E_PENDING_RESULTS && XApuDisconnect(h) == E_INVALIDARG_);
}
#endif
} // namespace
int main() {
    try {
        XApuConnectInputParameters in{XApuProcessType::ConvertPCM, 1, 1, 4096, 512, XApuConnectOptions::None};
        XApuConnectOutputParameters out{};
        XApuHandle h{};
        EXIGIR(XApuConnect(nullptr, &out, &h) == E_POINTER_);
        EXIGIR(XApuConnect(&in, &out, &h) == E_NOTIMPL_ && !h && !out.baseData);
        in.processType = XApuProcessType::DecodeConvertOpus;
        EXIGIR(XApuConnect(&in, &out, &h) == E_NOTIMPL_);
        XApuUtilization u{};
        EXIGIR(XApuGetUtilization(XApuProcessType::DecodeOpus, 2, &u) == E_NOTIMPL_);
        in = {XApuProcessType::DecodeOpus, 1, 1, 4096, 0, XApuConnectOptions::None};
#ifdef FRUKI_HAVE_OPUS
        in.options = static_cast<XApuConnectOptions>(8); EXIGIR(XApuConnect(&in, &out, &h) == E_NOTIMPL_);
        in.options = XApuConnectOptions::None;
        in.maxStreamCount = 501; EXIGIR(XApuConnect(&in, &out, &h) == E_INVALIDARG_);
        in.maxStreamCount = 1; in.maxQueuedCommandsPerStream = 17; EXIGIR(XApuConnect(&in, &out, &h) == E_INVALIDARG_);
        prova(1);
        prova(2);
        varios_fluxos(XApuConnectOptions::None);
        varios_fluxos(XApuConnectOptions::DisableFifoOrdering);
        desconectar_concorrente();
        std::cout << "PASS XAPU DecodeOpus = libopus, corte, reset, erros, ordem, fluxos\n";
#else
        EXIGIR(XApuConnect(&in, &out, &h) == E_NOTIMPL_ && !h);
        std::cout << "PASS XAPU sem Opus: tudo recusado\n";
#endif
    } catch (const std::exception& e) { std::cerr << "FALHOU " << e.what() << '\n'; return 1; }
}
