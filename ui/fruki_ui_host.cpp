#include "fruki_ui_host.h"
#include "fruki_ui.h"
#include "fruki_base.h"
#include <array>
#include <cstring>
#include <limits>
#include <mutex>
#include <optional>

namespace {
static_assert(sizeof(uintptr_t) == 8, "host próprio x64");
std::mutex trava;
uint64_t geracao = 0, ultima = 0;
std::array<FrukiUiPedidoHost, FRUKI_UI_MAXIMO> fila{};
size_t inicio = 0, quantos = 0;
std::optional<FrukiUiPedidoHost> ativo;

uint64_t valor(XGameUiCallbackHandle a) { return reinterpret_cast<uintptr_t>(a); }
XGameUiCallbackHandle alca(uint64_t a) { return reinterpret_cast<XGameUiCallbackHandle>(static_cast<uintptr_t>(a)); }
void* cookie(uint64_t g) { return reinterpret_cast<void*>(static_cast<uintptr_t>(g)); }

// Os textos vêm do std::string do próprio módulo ui.cpp durante a callback.
// Limite rígido: recusa em vez de truncar, nunca guarda ponteiros dos textos.
template <size_t N> bool copiar(char (&d)[N], const char* s) {
    if (!s) return true;
    size_t n = 0;
    while (n < N && s[n]) ++n;
    if (n == N) return false;
    std::memcpy(d, s, n + 1);
    return true;
}

// Defesa secundária para prompts explícitos em título/corpo/botão. Não é
// classificador semântico de todas as línguas; o host nunca aceita entrada
// de texto, abre autenticação, segue link ou envia credencial.
unsigned char minuscula(unsigned char c) { return c >= 'A' && c <= 'Z' ? static_cast<unsigned char>(c + ('a'-'A')) : c; }
bool marcador(const char* s, const char* termo) {
    for (; *s; ++s) {
        const char* p = s;
        const char* t = termo;
        while (*p && *t && minuscula(static_cast<unsigned char>(*p)) == static_cast<unsigned char>(*t)) { ++p; ++t; }
        if (!*t) return true;
    }
    return false;
}
bool sensivel(const char* s) {
    for (const char* termo : {"password", "passwd", "senha", "credential", "credencial", "sign in", "sign-in", "log in", "login", "oauth", "authentication", "autentica", "one-time code"}) {
        if (marcador(s, termo)) return true;
    }
    return false;
}

void receber(const FrukiUiPedidoHost& p, void* ctx, bool valido) noexcept {
    bool aceito = false;
    if (valido && p.alca && fruki_ui_aberto(alca(p.alca))) {
        std::lock_guard<std::mutex> g(trava);
        if (geracao && cookie(geracao) == ctx && quantos + size_t(ativo.has_value()) < fila.size()) {
            fila[(inicio + quantos) % fila.size()] = p;
            ++quantos;
            aceito = true;
        }
    }
    // Nunca completa sob a trava. Cheio, fechado, inválido ou callback
    // tardio não recebe resposta de faz-de-conta.
    if (!aceito && p.alca) fruki_ui_desistir(alca(p.alca));
}

void CALLBACK mensagem(XGameUiCallbackHandle h, XTaskQueueHandle, const char* t, const char* c,
                        const char* b1, const char* b2, const char* b3,
                        XGameUiMessageDialogButton, XGameUiMessageDialogButton, void* ctx) {
    FrukiUiPedidoHost p{};
    p.alca = valor(h); p.tipo = FRUKI_UI_MENSAGEM;
    const char* b[] = {b1, b2, b3};
    bool ok = t && c && copiar(p.titulo, t) && copiar(p.corpo, c);
    for (uint32_t i = 0; i < 3; ++i) {
        if (!b[i]) continue;
        p.botoes |= 1u << i;
        ok = ok && b[i][0] && copiar(p.rotulos[i], b[i]);
    }
    // A folha não oferece resposta para mensagem sem botão; não inventa OK.
    ok = ok && !sensivel(p.titulo) && !sensivel(p.corpo);
    for (const auto& rotulo : p.rotulos) ok = ok && !sensivel(rotulo);
    receber(p, ctx, ok && p.botoes != 0);
}
void CALLBACK erro(XGameUiCallbackHandle h, XTaskQueueHandle, HRESULT e, const char* c, void* ctx) {
    FrukiUiPedidoHost p{};
    p.alca = valor(h); p.tipo = FRUKI_UI_ERRO; p.erro = static_cast<int32_t>(e);
    receber(p, ctx, copiar(p.corpo, c) && !sensivel(p.corpo));
}
void CALLBACK recusar_texto(XGameUiCallbackHandle h, XTaskQueueHandle, const char*, const char*, const char*,
                            XGameUiTextEntryInputScope, uint32_t, void*) {
    // Não recebe, copia, imprime ou apresenta texto. Todo escopo é recusado,
    // especialmente senha, email, URL e autenticação.
    fruki_ui_desistir(h);
}
bool mesmo(uint64_t g, uint64_t h) {
    return geracao == g && g && ativo && ativo->alca == h;
}
} // namespace

uint64_t fruki_ui_host_abrir() noexcept {
    std::lock_guard<std::mutex> g(trava);
    if (geracao || ultima == std::numeric_limits<uint64_t>::max()) return 0;
    geracao = ++ultima;
    XGameUiUiCallbacks cb{};
    cb.context = cookie(geracao);
    cb.showMessageDialogCallback = mensagem;
    cb.showErrorDialogCallback = erro;
    cb.showTextEntryCallback = recusar_texto;
    fruki_ui_configurar(&cb);
    return geracao;
}
void fruki_ui_host_fechar(uint64_t g) noexcept {
    {
        std::lock_guard<std::mutex> lock(trava);
        if (!g || g != geracao) return;
        fruki_ui_configurar(nullptr);
        geracao = 0;
        inicio = quantos = 0;
        ativo.reset();
        fila = {}; // não conserva textos da geração encerrada
    }
    // Inclui pedidos que escolheram o callback mas cuja fila ainda não o
    // despachou; o próprio módulo identifica a geração do anfitrião.
    fruki_ui_desistir_anfitriao(cookie(g));
}
bool fruki_ui_host_pendente(uint64_t g) noexcept {
    std::lock_guard<std::mutex> lock(trava);
    return g && g == geracao && !ativo && quantos;
}
bool fruki_ui_host_proximo(uint64_t g, FrukiUiPedidoHost* s) noexcept {
    if (!s) return false;
    for (;;) {
        FrukiUiPedidoHost p{};
        {
            std::lock_guard<std::mutex> lock(trava);
            if (!g || g != geracao || ativo || !quantos) return false;
            p = fila[inicio];
            fila[inicio] = {};
            inicio = (inicio + 1) % fila.size();
            --quantos;
            ativo = p;
        }
        if (fruki_ui_aberto(alca(p.alca))) {
            std::lock_guard<std::mutex> lock(trava);
            if (mesmo(g, p.alca)) { *s = p; return true; }
            return false;
        }
        std::lock_guard<std::mutex> lock(trava);
        if (!mesmo(g, p.alca)) return false;
        ativo.reset(); // cancelado enquanto aguardava a janela
    }
}
bool fruki_ui_host_aberto(uint64_t g, uint64_t h) noexcept {
    { std::lock_guard<std::mutex> lock(trava); if (!mesmo(g, h)) return false; }
    return fruki_ui_aberto(alca(h));
}
int32_t fruki_ui_host_responder(uint64_t g, uint64_t h, uint32_t escolha) noexcept {
    uint32_t tipo;
    {
        std::lock_guard<std::mutex> lock(trava);
        if (!mesmo(g, h)) return E_GAMERUNTIME_INVALID_HANDLE;
        tipo = ativo->tipo;
        if ((tipo == FRUKI_UI_MENSAGEM && (escolha >= 3 || !(ativo->botoes & (1u << escolha)))) ||
            (tipo == FRUKI_UI_ERRO && escolha != FRUKI_UI_CONFIRMA_ERRO)) return E_INVALIDARG;
        ativo.reset();
    }
    // O clique e cancelamento podem concorrer. O módulo XGameUi decide o
    // único vencedor; nenhum HRESULT é substituído por sucesso falso.
    const HRESULT hr = tipo == FRUKI_UI_MENSAGEM ?
        XGameUiSetMessageDialogUiResponse(alca(h), static_cast<XGameUiMessageDialogButton>(escolha)) :
        XGameUiSetErrorDialogUiResponse(alca(h));
    // Se a conclusão falhou mas o pedido ainda existir (p.ex. uma falha de
    // alocação), fecha explicitamente. Não deixa solicitação sem dono.
    if (FAILED(hr)) fruki_ui_desistir(alca(h));
    return hr;
}
bool fruki_ui_host_cancelar(uint64_t g, uint64_t h) noexcept {
    {
        std::lock_guard<std::mutex> lock(trava);
        if (!mesmo(g, h)) return false;
        ativo.reset();
    }
    return fruki_ui_desistir(alca(h));
}
