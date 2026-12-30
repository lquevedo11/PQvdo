// Consumidor da fila própria: TaskDialog modal do HWND do Fruki, nunca global.
#include "fruki_ui_host.h"
#include <windows.h>
#include <commctrl.h>
#include <array>
#include <cwchar>
#include <cstring>
#include <string>

namespace {
struct Contexto { uint64_t g, h; HWND dono; bool cancelou = false; };
constexpr int INICIO = 100;

bool dono_valido(HWND hwnd) {
    DWORD pid = 0;
    return hwnd && IsWindow(hwnd) && GetWindowThreadProcessId(hwnd, &pid) == GetCurrentThreadId() &&
        pid == GetCurrentProcessId() && GetAncestor(hwnd, GA_ROOT) == hwnd && GetForegroundWindow() == hwnd;
}

HRESULT CALLBACK dialogo_callback(HWND hwnd, UINT msg, WPARAM, LPARAM, LONG_PTR param) {
    auto& c = *reinterpret_cast<Contexto*>(param);
    if (msg == TDN_CREATED || msg == TDN_TIMER) {
        HWND frente = GetForegroundWindow();
        // Ao fechar por cancelamento só envia IDCANCEL; nunca simula um dos
        // botões que fornece uma resposta de sucesso ao pedido.
        if (!c.cancelou && (!fruki_ui_host_aberto(c.g, c.h) || !IsWindow(c.dono) ||
            (msg == TDN_TIMER && frente != hwnd && frente != c.dono))) {
            c.cancelou = true;
            if (!PostMessageW(hwnd, TDM_CLICK_BUTTON, IDCANCEL, 0)) SendMessageW(hwnd, TDM_CLICK_BUTTON, IDCANCEL, 0);
        }
    }
    return S_OK;
}
bool largo(const char* s, std::wstring& d) {
    const int n = MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS, s, -1, nullptr, 0);
    if (n <= 0) return false;
    d.resize(static_cast<size_t>(n));
    if (MultiByteToWideChar(CP_UTF8, MB_ERR_INVALID_CHARS, s, -1, d.data(), n) != n) return false;
    d.pop_back();
    return true;
}
struct Modulo {
    HMODULE h;
    ~Modulo() { if (h) FreeLibrary(h); }
};
} // namespace

uint32_t fruki_ui_host_dialogo(uint64_t g, uintptr_t janela) noexcept {
    const HWND dono = reinterpret_cast<HWND>(janela);
    if (!dono_valido(dono)) return 0; // aguarda a nossa própria janela na frente
    FrukiUiPedidoHost p{};
    if (!fruki_ui_host_proximo(g, &p)) return 0;
    try {
        std::wstring titulo, corpo;
        std::array<std::wstring, 3> rotulos;
        std::array<TASKDIALOG_BUTTON, 3> botoes{};
        UINT n = 0;
        bool ok = largo(p.titulo, titulo) && largo(p.corpo, corpo);
        if (p.tipo == FRUKI_UI_ERRO) {
            wchar_t codigo[32]{};
            if (swprintf_s(codigo, 32, L"Erro 0x%08X", static_cast<unsigned>(p.erro)) < 0) ok = false;
            titulo = codigo;
            rotulos[0] = L"Reconhecer erro";
            botoes[n++] = {INICIO, rotulos[0].c_str()};
        } else if (p.tipo == FRUKI_UI_MENSAGEM) {
            for (uint32_t i = 0; i < 3; ++i) if (p.botoes & (1u << i)) {
                ok = ok && largo(p.rotulos[i], rotulos[i]);
                botoes[n++] = {INICIO + static_cast<int>(i), rotulos[i].c_str()};
            }
        } else ok = false;
        if (ok && n && dono_valido(dono) && fruki_ui_host_aberto(g, p.alca)) {
            // O executável opt-in declara comctl32 v6 no manifesto. Carrega
            // dinamicamente para que indisponibilidade aborte o pedido, não
            // quebre o processo inteiro. Nenhuma DLL de um diretório alheio.
            Modulo lib{LoadLibraryExW(L"comctl32.dll", nullptr, LOAD_LIBRARY_SEARCH_SYSTEM32)};
            // Usa a assinatura do próprio SDK; FARPROC é genérico. A cópia
            // da representação x64 não faz cast para uma função incompatível.
            using F = decltype(&TaskDialogIndirect);
            const FARPROC raw = lib.h ? GetProcAddress(lib.h, "TaskDialogIndirect") : nullptr;
            F chamar = nullptr;
            static_assert(sizeof(chamar) == sizeof(raw));
            std::memcpy(&chamar, &raw, sizeof(chamar));
            if (chamar) {
                Contexto ctx{g, p.alca, dono};
                TASKDIALOGCONFIG config{};
                config.cbSize = sizeof(config);
                config.hwndParent = dono;
                config.dwFlags = TDF_ALLOW_DIALOG_CANCELLATION | TDF_CALLBACK_TIMER | TDF_POSITION_RELATIVE_TO_WINDOW;
                config.dwCommonButtons = TDCBF_CANCEL_BUTTON;
                config.pszWindowTitle = L"Fruki";
                config.pszMainInstruction = titulo.c_str();
                config.pszContent = corpo.c_str(); // texto simples, sem links
                config.cButtons = n;
                config.pButtons = botoes.data();
                config.nDefaultButton = IDCANCEL; // não aceita implicitamente a escolha pedida pelo programa
                config.pfCallback = dialogo_callback;
                config.lpCallbackData = reinterpret_cast<LONG_PTR>(&ctx);
                int escolhido = IDCANCEL;
                const HRESULT hr = chamar(&config, &escolhido, nullptr, nullptr);
                if (hr == S_OK && !ctx.cancelou && fruki_ui_host_aberto(g, p.alca) && escolhido >= INICIO && escolhido < INICIO + 3) {
                    const uint32_t escolha = p.tipo == FRUKI_UI_ERRO ? FRUKI_UI_CONFIRMA_ERRO : static_cast<uint32_t>(escolhido-INICIO);
                    if (p.tipo != FRUKI_UI_ERRO || escolhido == INICIO) {
                        if (fruki_ui_host_responder(g, p.alca, escolha) < 0) fruki_ui_host_cancelar(g, p.alca);
                        return 1;
                    }
                }
            }
        }
    } catch (...) { /* erro de apresentação/conversão: cancela de verdade */ }
    fruki_ui_host_cancelar(g, p.alca);
    return 1;
}
