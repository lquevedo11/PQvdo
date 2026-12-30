#include "xapu.hpp"
#include "fruki_audio.hpp"
#include <algorithm>
#include <cstring>
#include <deque>
#include <map>
#include <limits>
#include <memory>
#include <mutex>
#include <new>
#include <system_error>
#include <vector>

namespace fruki::xapu {
namespace {
using audio::Command;
using audio::Host;
using audio::Job;
using audio::Mode;
using audio::Status;

[[maybe_unused]] constexpr std::uint32_t MAX_FLUXOS = 500, MAX_FILA = 16, QUADROS_20MS = 960, MAX_PACOTE_OPUS = 1276;

struct Bloco { alignas(16) std::byte b[16]; };

struct Fluxo {
    // shortcut: um worker por fluxo usado, até 500 threads; juntar num só se medir pesado.
    std::unique_ptr<Host> host;
    std::uint32_t na_fila = 0;
};
struct Pedido {
    XApuDecodeConvertCommand c{}; // só `id` vale fora de Process
};

HRESULT traduzir(Status s) {
    switch (s) {
    case Status::ok: return S_OK_;
    case Status::already_active: return XAPU_E_ALREADY_ACTIVE;
    case Status::decode_error: return XAPU_E_BAD_OPUS_PACKET;
    case Status::invalid: case Status::inactive: return E_INVALIDARG_;
    case Status::unsupported: return E_NOTIMPL_;
    default: return XAPU_E_PROCESSING_ERROR;
    }
}
} // namespace

struct Cliente {
    std::mutex trava;
    std::vector<Bloco> memoria;
    std::uint32_t tamanho = 0, fila = 0, pedidos_total = 0, prontos_total = 0;
    bool em_ordem = true, fechado = false;
    std::vector<Fluxo> fluxos;
    std::deque<Pedido> pendentes;
    std::deque<XApuResult> prontos;

    bool dentro(const void* p, std::uint32_t n) const {
        const auto base = reinterpret_cast<std::uintptr_t>(memoria.data()), a = reinterpret_cast<std::uintptr_t>(p);
        return p && a % 16 == 0 && a >= base && a - base < tamanho && n <= tamanho - (a - base);
    }
    XApuResult fechar(const Pedido& p, const audio::Result& r) {
        XApuResult x{};
        x.id = p.c.id;
        x.errorCode = traduzir(r.status);
        if (p.c.id.type != XApuCommandType::Process) return x;
        x.inputData = p.c.inputData;
        x.inputDataLength = p.c.inputDataLength;
        x.outputData = p.c.outputData;
        if (x.errorCode != S_OK_) return x;
        if (p.c.firstFrameIndex > r.frames) { x.errorCode = E_INVALIDARG_; return x; }
        const std::uint32_t n = std::min(p.c.frameCount, r.frames - p.c.firstFrameIndex);
        const std::uint32_t bytes = n * r.channels * std::uint32_t(sizeof(float));
        if (bytes > p.c.maxOutputDataLength) { x.errorCode = XAPU_E_BUFFER_TOO_SMALL; return x; }
        if (bytes) std::memcpy(p.c.outputData, r.samples.data() + std::size_t(p.c.firstFrameIndex) * r.channels, bytes);
        x.outputFrameCount = n;
        x.outputDataLength = bytes;
        return x;
    }
    // Passa para `prontos` o que já acabou. Em ordem, um resultado espera os de antes.
    void colher() {
        std::vector<bool> parado(fluxos.size());
        for (auto it = pendentes.begin(); it != pendentes.end();) {
            const auto i = it->c.id.streamIndex;
            // O lugar é aberto antes, para uma falta de memória não perder o resultado.
            prontos.emplace_back();
            auto r = parado[i] ? std::nullopt : fluxos[i].host->take();
            if (!r) {
                prontos.pop_back();
                if (em_ordem) return;
                parado[i] = true;
                ++it;
                continue;
            }
            prontos.back() = fechar(*it, *r);
            ++prontos_total;
            it = pendentes.erase(it);
        }
    }
};

namespace {
std::mutex registro_trava;
std::map<std::uintptr_t, std::shared_ptr<Cliente>> registro;
[[maybe_unused]] std::uintptr_t ultimo = 0;

// O handle é um número que não se repete: um já fechado é recusado, não seguido.
std::shared_ptr<Cliente> achar(XApuHandle h) {
    std::lock_guard<std::mutex> g(registro_trava);
    const auto it = registro.find(reinterpret_cast<std::uintptr_t>(h));
    return it == registro.end() ? nullptr : it->second;
}
template <class F> HRESULT guardar(F f) noexcept {
    try { return f(); }
    catch (const std::bad_alloc&) { return E_OUTOFMEMORY_; }
    catch (const std::system_error&) { return XAPU_E_NO_DEVICE_RESOURCES; }
    catch (...) { return XAPU_E_PROCESSING_ERROR; }
}
} // namespace

HRESULT XApuConnect(XApuConnectInputParameters* p, XApuConnectOutputParameters* saida, XApuHandle* handle) noexcept {
    if (saida) *saida = {};
    if (handle) *handle = nullptr;
    if (!p || !saida || !handle) return E_POINTER_;
    return guardar([&]() -> HRESULT {
        // O filtro do conversor do console não está publicado.
        if (p->processType == XApuProcessType::ConvertPCM || p->processType == XApuProcessType::DecodeConvertOpus) return E_NOTIMPL_;
        if (p->processType != XApuProcessType::DecodeOpus) return E_INVALIDARG_;
#ifndef FRUKI_HAVE_OPUS
        return E_NOTIMPL_;
#else
        if (static_cast<std::uint32_t>(p->options) & ~1u) return E_NOTIMPL_;
        if (!p->maxStreamCount || p->maxStreamCount > MAX_FLUXOS || !p->maxQueuedCommandsPerStream ||
            p->maxQueuedCommandsPerStream > MAX_FILA || !p->baseDataLength || p->maxFrameCountPerOutput)
            return E_INVALIDARG_;
        auto c = std::make_shared<Cliente>();
        c->memoria.resize((std::size_t(p->baseDataLength) + 15) / 16);
        c->tamanho = p->baseDataLength;
        c->fila = p->maxQueuedCommandsPerStream;
        c->em_ordem = p->options != XApuConnectOptions::DisableFifoOrdering;
        c->fluxos.resize(p->maxStreamCount);
        std::lock_guard<std::mutex> g(registro_trava);
        if (ultimo == std::numeric_limits<std::uintptr_t>::max()) return XAPU_E_NO_DEVICE_RESOURCES;
        const auto novo = ultimo + 1;
        if (!registro.emplace(novo, c).second) return XAPU_E_NO_DEVICE_RESOURCES;
        ultimo = novo;
        *handle = reinterpret_cast<XApuHandle>(novo);
        saida->baseData = c->memoria.data();
        return S_OK_;
#endif
    });
}

HRESULT XApuDisconnect(XApuHandle handle) noexcept {
    return guardar([&]() -> HRESULT {
        std::shared_ptr<Cliente> c;
        {
            std::lock_guard<std::mutex> g(registro_trava);
            const auto it = registro.find(reinterpret_cast<std::uintptr_t>(handle));
            if (it == registro.end()) return E_INVALIDARG_;
            c = std::move(it->second);
            registro.erase(it);
        }
        // Os workers só tocam memória deles; soltar com pedidos em voo não a corrompe.
        std::lock_guard<std::mutex> g(c->trava);
        c->fechado = true;
        return c->pendentes.empty() && c->prontos.empty() ? S_OK_ : XAPU_E_PENDING_RESULTS;
    });
}

HRESULT XApuEnqueueCommand(XApuHandle handle, XApuCommandId* id, std::uint32_t* total) noexcept {
    if (!id) return E_POINTER_;
    return guardar([&]() -> HRESULT {
        const auto c = achar(handle);
        if (!c) return E_INVALIDARG_;
        std::lock_guard<std::mutex> g(c->trava);
        if (c->fechado) return E_INVALIDARG_;
        if (id->streamIndex >= c->fluxos.size()) return XAPU_E_INVALID_STREAM_INDEX;
        // Sem evento não há o que sinalizar. Flush e Decoder são do conversor.
        if (id->options != XApuCommandOptions::None) return E_INVALIDARG_;
        auto& f = c->fluxos[id->streamIndex];
        // Check admission before copying any user-supplied payload.
        if (f.na_fila >= c->fila) return XAPU_E_QUEUE_FULL;
        // This API exposes a cumulative uint32 count: do not wrap to zero.
        if (c->pedidos_total == std::numeric_limits<std::uint32_t>::max())
            return XAPU_E_NO_DEVICE_RESOURCES;
        Job j;
        Pedido p;
        p.c.id = *id;
        switch (id->type) {
        case XApuCommandType::Activate: {
            const auto& a = *reinterpret_cast<const XApuDecodeConvertActivateCommand*>(id);
            if (a.channelCount < 1 || a.channelCount > 2 || a.initializeData || a.initializeDataLength) return E_INVALIDARG_;
            j.command = Command::activate;
            j.mode = Mode::opus;
            j.channels = a.channelCount;
            j.frames = QUADROS_20MS;
            break;
        }
        case XApuCommandType::Process: {
            p.c = *reinterpret_cast<const XApuDecodeConvertCommand*>(id);
            if (!p.c.inputDataLength || p.c.inputDataLength > MAX_PACOTE_OPUS || !c->dentro(p.c.inputData, p.c.inputDataLength) || p.c.maxOutputDataLength % 16 ||
                !c->dentro(p.c.outputData, p.c.maxOutputDataLength))
                return E_INVALIDARG_;
            j.command = Command::process;
            const auto* b = static_cast<const std::uint8_t*>(p.c.inputData);
            j.packet.assign(b, b + p.c.inputDataLength);
            break;
        }
        case XApuCommandType::Reset: j.command = Command::reset; break;
        case XApuCommandType::Deactivate: j.command = Command::deactivate; break;
        default: return XAPU_E_INVALID_COMMAND;
        }
        if (!f.host) f.host = std::make_unique<Host>(MAX_FILA);
        c->pendentes.push_back(p);
        Status s = Status::failure;
        try { s = f.host->submit(std::move(j)).status; }
        catch (...) { c->pendentes.pop_back(); throw; }
        if (s != Status::ok) { c->pendentes.pop_back(); return traduzir(s); }
        ++f.na_fila;
        ++c->pedidos_total;
        if (total) *total = c->pedidos_total;
        return S_OK_;
    });
}

HRESULT XApuDequeueResult(XApuHandle handle, XApuResult* saida) noexcept {
    if (!saida) return E_POINTER_;
    return guardar([&]() -> HRESULT {
        const auto c = achar(handle);
        if (!c) return E_INVALIDARG_;
        std::lock_guard<std::mutex> g(c->trava);
        if (c->fechado) return E_INVALIDARG_;
        c->colher();
        if (c->prontos.empty()) return XAPU_E_PENDING_RESULTS;
        *saida = c->prontos.front();
        c->prontos.pop_front();
        --c->fluxos[saida->id.streamIndex].na_fila;
        return S_OK_;
    });
}

std::uint32_t XApuGetResultCount(XApuHandle handle, std::uint32_t* total) noexcept {
    std::uint32_t n = 0, t = 0;
    guardar([&]() -> HRESULT {
        const auto c = achar(handle);
        if (!c) return E_INVALIDARG_;
        std::lock_guard<std::mutex> g(c->trava);
        if (c->fechado) return E_INVALIDARG_;
        c->colher();
        n = std::uint32_t(c->prontos.size());
        t = c->prontos_total;
        return S_OK_;
    });
    if (total) *total = t;
    return n;
}

// Os limites do aparelho não estão publicados; os nossos não os representam.
HRESULT XApuGetUtilization(XApuProcessType, std::uint32_t, XApuUtilization* u) noexcept {
    if (!u) return E_POINTER_;
    *u = {};
    return E_NOTIMPL_;
}
} // namespace fruki::xapu
