#include "fruki_tela.h"
#include "fruki_base.h"
#include <mutex>
#include <new>
#include <set>
#ifdef _WIN32
#include <dxgi1_6.h>
#include <string.h>
#include <wrl/client.h>
using Microsoft::WRL::ComPtr;
#endif

namespace {
std::mutex trava; // presa ao chamar `adiar`, para ligar e desligar não trocarem de ordem
FrukiTela tela{};
std::set<XDisplayTimeoutDeferralHandle> adiamentos;
uint64_t ultimo = 0;
} // namespace

void fruki_tela_configurar(const FrukiTela* nova) noexcept {
    std::lock_guard<std::mutex> g(trava);
    tela = nova ? *nova : FrukiTela{};
}

XDisplayHdrModeResult XDisplayTryEnableHdrMode(XDisplayHdrModePreference displayModePreference, XDisplayHdrModeInfo* displayHdrModeInfo) noexcept {
    if (displayHdrModeInfo) *displayHdrModeInfo = {};
    FrukiTela t;
    {
        std::lock_guard<std::mutex> g(trava);
        t = tela;
    }
    if (!t.hdr || displayModePreference > XDisplayHdrModePreference::PreferRefreshRate) return XDisplayHdrModeResult::Unknown;
    XDisplayHdrModeInfo info{};
    const auto r = t.hdr(displayModePreference, &info, t.contexto);
    if (r == XDisplayHdrModeResult::Enabled && displayHdrModeInfo) *displayHdrModeInfo = info;
    return r;
}

HRESULT XDisplayAcquireTimeoutDeferral(XDisplayTimeoutDeferralHandle* handle) noexcept try {
    if (!handle) return E_INVALIDARG;
    *handle = nullptr;
    XDisplayTimeoutDeferralHandle a;
    {
        std::lock_guard<std::mutex> g(trava);
        if (!tela.adiar) return E_NOTIMPL;
        // O tipo vai no número, como nas outras alças que o `base` rastreia.
        a = reinterpret_cast<XDisplayTimeoutDeferralHandle>(uint64_t(DisplayTimeoutDeferral) << 40 | ++ultimo);
        adiamentos.insert(a);
        if (adiamentos.size() == 1 && !tela.adiar(true, tela.contexto)) {
            adiamentos.clear();
            return E_FAIL;
        }
    }
    fruki_base_alca(a, DisplayTimeoutDeferral, Created);
    *handle = a;
    return S_OK;
} catch (const std::bad_alloc&) {
    return E_OUTOFMEMORY;
}

void XDisplayCloseTimeoutDeferralHandle(XDisplayTimeoutDeferralHandle handle) noexcept {
    if (!handle) return; // o exemplo da folha fecha mesmo quando não conseguiu
    bool havia;
    {
        std::lock_guard<std::mutex> g(trava);
        havia = adiamentos.erase(handle) != 0;
        if (havia && adiamentos.empty() && tela.adiar) tela.adiar(false, tela.contexto);
    }
    if (havia) fruki_base_alca(handle, DisplayTimeoutDeferral, Destroyed);
    else fruki_base_erro(E_GAMERUNTIME_INVALID_HANDLE, "XDisplay: adiamento que não existe ou já foi fechado");
}

#ifdef _WIN32
XDisplayHdrModeResult fruki_tela_da_cadeia(IDXGISwapChain3* cadeia, XDisplayHdrModeInfo* info) noexcept {
    const auto NAO_SEI = XDisplayHdrModeResult::Unknown;
    if (info) *info = {};
    ComPtr<IDXGIOutput> saida;
    ComPtr<IDXGIOutput6> saida6;
    ComPtr<IDXGIFactory1> fabrica;
    DXGI_OUTPUT_DESC1 d;
    UINT apoio = 0;
    if (!cadeia || FAILED(cadeia->GetContainingOutput(&saida)) || FAILED(saida.As(&saida6)) || FAILED(saida6->GetDesc1(&d)) || FAILED(cadeia->GetParent(IID_PPV_ARGS(&fabrica)))) return NAO_SEI;
    if (!fabrica->IsCurrent()) {
        // O HDR foi ligado ou desligado, ou mudou o monitor: a fábrica velha continua a dar o estado de antes.
        wchar_t nome[sizeof(d.DeviceName) / sizeof(wchar_t)];
        memcpy(nome, d.DeviceName, sizeof(nome));
        if (FAILED(CreateDXGIFactory1(IID_PPV_ARGS(fabrica.ReleaseAndGetAddressOf())))) return NAO_SEI;
        bool achou = false;
        ComPtr<IDXGIAdapter1> placa;
        for (UINT i = 0; !achou && SUCCEEDED(fabrica->EnumAdapters1(i, placa.ReleaseAndGetAddressOf())); i++)
            for (UINT k = 0; !achou && SUCCEEDED(placa->EnumOutputs(k, saida.ReleaseAndGetAddressOf())); k++)
                achou = SUCCEEDED(saida.As(&saida6)) && SUCCEEDED(saida6->GetDesc1(&d)) && !wcscmp(d.DeviceName, nome);
        if (!achou) return NAO_SEI;
    }
    const auto HDR10 = DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020;
    if (FAILED(cadeia->CheckColorSpaceSupport(HDR10, &apoio))) return NAO_SEI;
    if (d.ColorSpace != HDR10 || !(apoio & DXGI_SWAP_CHAIN_COLOR_SPACE_SUPPORT_FLAG_PRESENT)) return XDisplayHdrModeResult::Disabled;
    // Monitor que não diz a luz que tem: os valores que a folha dá por omissão.
    if (info) *info = d.MaxLuminance > d.MinLuminance ? XDisplayHdrModeInfo{d.MinLuminance, d.MaxLuminance, d.MaxFullFrameLuminance} : XDisplayHdrModeInfo{0.01f, 1000, 1000};
    return XDisplayHdrModeResult::Enabled;
}
#endif
