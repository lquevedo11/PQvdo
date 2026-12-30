// XDisplay: diz se a tela está em HDR e leva a quem hospeda o pedido de não apagar. Escrito a partir das folhas de
// docs.xbox.com; não é o cabeçalho do GDK. Nada aqui muda a tela, a energia ou o Windows.
#pragma once
#include <stdint.h>
#include <httpClient/pal.h> // libHttpClient, MIT, só pelos tipos

enum class XDisplayHdrModePreference : uint32_t { PreferHdr = 0, PreferRefreshRate = 1 };
enum class XDisplayHdrModeResult : uint32_t { Unknown = 0, Enabled = 1, Disabled = 2 };
typedef struct XDisplayHdrModeInfo {
    float minToneMapLuminance;
    float maxToneMapLuminance;
    float maxFullFrameToneMapLuminance;
} XDisplayHdrModeInfo;
typedef struct XDisplayTimeoutDeferral* XDisplayTimeoutDeferralHandle;

struct IDXGISwapChain3;

extern "C" {
// Nossas, para o anfitrião. Sem `hdr` a resposta é Unknown; sem `adiar` o adiamento não existe, e o programa ouve E_NOTIMPL.
struct FrukiTela {
    void* contexto;
    // O estado de agora. Com a cadeia do programa na mão, é fruki_tela_da_cadeia que responde.
    XDisplayHdrModeResult(CALLBACK* hdr)(XDisplayHdrModePreference preferencia, XDisplayHdrModeInfo* info, void* contexto);
    // Verdadeiro na primeira alça, falso quando fecha a última. Devolve falso se não pôde. Não pode chamar o XDisplay.
    bool(CALLBACK* adiar)(bool ligar, void* contexto);
};
void fruki_tela_configurar(const FrukiTela* tela) noexcept; // antes de o programa rodar; nulo tira

// Enabled só se o monitor onde a cadeia está usa HDR10 agora, e ela pode apresentar nesse espaço de cor. Só pergunta: quem
// escolhe o espaço de cor (SetColorSpace1) continua a ser o dono da cadeia.
#ifdef _WIN32
XDisplayHdrModeResult fruki_tela_da_cadeia(IDXGISwapChain3* cadeia, XDisplayHdrModeInfo* info) noexcept;
#endif

XDisplayHdrModeResult XDisplayTryEnableHdrMode(XDisplayHdrModePreference displayModePreference, XDisplayHdrModeInfo* displayHdrModeInfo) noexcept;
HRESULT XDisplayAcquireTimeoutDeferral(XDisplayTimeoutDeferralHandle* handle) noexcept;
void XDisplayCloseTimeoutDeferralHandle(XDisplayTimeoutDeferralHandle handle) noexcept;
}
