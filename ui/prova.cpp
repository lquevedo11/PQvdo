// prova-ui: o anfitrião é uma thread à parte que faz o papel do menu: recebe a tela, segue nos próprios quadros, fecha a
// que o programa cancelou e responde como o usuário responderia. Não abre janela nem lê aparelho nenhum.
#include "fruki_ui.h"
#include "../base/fruki_base.h"
#include <atomic>
#include <chrono>
#include <functional>
#include <mutex>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <string>
#include <thread>
#include <vector>

#define CERTO(c) do { if (!(c)) { printf("FALHOU linha %d: %s\n", __LINE__, #c); fflush(stdout); exit(1); } } while (0)
#define DA(e, v) do { HRESULT h_ = (e); if (h_ != (HRESULT)(v)) { printf("FALHOU linha %d: %s deu %08X\n", __LINE__, #e, (unsigned)h_); fflush(stdout); exit(1); } } while (0)
using Botao = XGameUiMessageDialogButton;
using Escopo = XGameUiTextEntryInputScope;
static const HRESULT PEQUENO = (HRESULT)0x8007007A;

struct Tela { XGameUiCallbackHandle alca; std::string tudo; uint32_t maximo; };
struct Menu {
    std::mutex m;
    std::vector<Tela> telas;
    std::function<void(const Tela&)> usuario; // responde a uma tela
    std::atomic<int> mostradas{0}, fechadas{0};
    std::atomic<bool> parado{false}, fim{false};
    std::thread quadros;
    void nova(Tela t) { std::lock_guard<std::mutex> g(m); telas.push_back(std::move(t)); mostradas++; }
    void rodar() {
        while (!fim) {
            std::vector<Tela> agora;
            std::function<void(const Tela&)> u;
            { std::lock_guard<std::mutex> g(m);
              for (auto i = telas.begin(); i != telas.end();) if (fruki_ui_aberto(i->alca)) ++i; else { i = telas.erase(i); fechadas++; }
              agora = telas; u = usuario; }
            if (!parado) for (auto& t : agora) u(t);
            std::this_thread::sleep_for(std::chrono::milliseconds(1));
        }
    }
    void responde(std::function<void(const Tela&)> u) { std::lock_guard<std::mutex> g(m); usuario = std::move(u); }
};

static std::string ou(const char* t) { return t ? t : "(nada)"; }
static void CALLBACK mensagem(XGameUiCallbackHandle a, XTaskQueueHandle q, const char* t, const char* c, const char* b1, const char* b2, const char* b3, Botao p, Botao x, void* m) {
    CERTO(q);
    ((Menu*)m)->nova({a, ou(t) + "|" + ou(c) + "|" + ou(b1) + "|" + ou(b2) + "|" + ou(b3) + "|" + std::to_string((int)p) + std::to_string((int)x), 0});
}
static void CALLBACK erro(XGameUiCallbackHandle a, XTaskQueueHandle q, HRESULT hr, const char* c, void* m) {
    CERTO(q);
    char n[16]; snprintf(n, sizeof(n), "%08X", (unsigned)hr);
    ((Menu*)m)->nova({a, n + ("|" + ou(c)), 0});
}
static void CALLBACK texto(XGameUiCallbackHandle a, XTaskQueueHandle q, const char* t, const char* d, const char* i, Escopo e, uint32_t maximo, void* m) {
    CERTO(q);
    ((Menu*)m)->nova({a, ou(t) + "|" + ou(d) + "|" + ou(i) + "|" + std::to_string((int)e), maximo});
}

static std::atomic<int> invalidas{0};
static HRESULT botao(XAsyncBlock* a, Botao* b) { const HRESULT hr = XAsyncGetStatus(a, true); return FAILED(hr) ? hr : XGameUiShowMessageDialogResult(a, b); }
static HRESULT simples(XAsyncBlock* a) { return XGameUiShowMessageDialogAsync(a, "t", "c", "1", nullptr, "3", Botao::First, Botao::Third); }

int main() {
    XTaskQueueHandle fila; DA(XTaskQueueCreate(XTaskQueueDispatchMode::ThreadPool, XTaskQueueDispatchMode::ThreadPool, &fila), S_OK);
    DA(XGameRuntimeInitialize(), S_OK);
    XErrorSetCallback([](HRESULT hr, const char*, void*) { CERTO(hr == E_GAMERUNTIME_INVALID_HANDLE); invalidas++; return true; }, nullptr);
    Botao b = Botao::Second;
    auto bloco = [&] { XAsyncBlock a{}; a.queue = fila; return a; };

    // Sem anfitrião não há tela, e isso se diz.
    { XAsyncBlock a = bloco(); DA(simples(&a), E_NOTIMPL); DA(XGameUiShowErrorDialogAsync(&a, E_FAIL, nullptr), E_NOTIMPL); DA(XGameUiShowTextEntryAsync(&a, nullptr, nullptr, nullptr, Escopo::Default, 0), E_NOTIMPL); }

    Menu menu;
    menu.usuario = [](const Tela&) {};
    menu.quadros = std::thread([&] { menu.rodar(); });
    XGameUiUiCallbacks telas{}; telas.context = &menu; telas.showMessageDialogCallback = mensagem; telas.showErrorDialogCallback = erro; telas.showTextEntryCallback = texto;
    fruki_ui_configurar(&telas);

    // Mensagem, esperando como no exemplo da folha. Os textos do programa somem logo depois da chamada.
    menu.responde([](const Tela& t) {
        CERTO(t.tudo == "Título|corpo|(nada)|dois|(nada)|12");
        DA(XGameUiSetMessageDialogUiResponse(t.alca, Botao::First), E_INVALIDARG); // esse botão não foi oferecido
        DA(XGameUiSetMessageDialogUiResponse(t.alca, Botao(3)), E_INVALIDARG);
        CERTO(fruki_ui_aberto(t.alca));
        DA(XGameUiSetErrorDialogUiResponse(t.alca), E_GAMERUNTIME_INVALID_HANDLE); // de outro tipo
        DA(XGameUiSetMessageDialogUiResponse(t.alca, Botao::Second), S_OK);
        DA(XGameUiSetMessageDialogUiResponse(t.alca, Botao::Second), E_GAMERUNTIME_INVALID_HANDLE);
    });
    { XAsyncBlock a = bloco(); std::string t = "Título", c = "corpo", d = "dois";
      DA(XGameUiShowMessageDialogAsync(&a, t.c_str(), c.c_str(), nullptr, d.c_str(), nullptr, Botao::Second, Botao::Third), S_OK);
      t.assign(t.size(), '#'); c.assign(c.size(), '#'); d.assign(d.size(), '#');
      b = Botao::First; DA(botao(&a, &b), S_OK); CERTO(b == Botao::Second); while (invalidas < 2) std::this_thread::yield(); CERTO(invalidas == 2);
      DA(XGameUiShowMessageDialogAsync(nullptr, "", "", "", "", "", b, b), E_INVALIDARG); DA(XGameUiShowMessageDialogAsync(&a, nullptr, "", "", "", "", b, b), E_INVALIDARG);
      DA(XGameUiShowMessageDialogAsync(&a, "", "", "", "", "", Botao(3), b), E_INVALIDARG); }
    // sem botão nenhum, sobra o primeiro
    menu.responde([](const Tela& t) { DA(XGameUiSetMessageDialogUiResponse(t.alca, Botao::Third), E_INVALIDARG); DA(XGameUiSetMessageDialogUiResponse(t.alca, Botao::First), S_OK); });
    { XAsyncBlock a = bloco(); DA(XGameUiShowMessageDialogAsync(&a, "", "", nullptr, nullptr, nullptr, Botao::First, Botao::First), S_OK); DA(botao(&a, &b), S_OK); CERTO(b == Botao::First); }

    // Erro.
    menu.responde([](const Tela& t) { CERTO(t.tudo == "80004005|serviço"); DA(XGameUiSetErrorDialogUiResponse(t.alca), S_OK); });
    { XAsyncBlock a = bloco(); DA(XGameUiShowErrorDialogAsync(&a, E_FAIL, "serviço"), S_OK); DA(XAsyncGetStatus(&a, true), S_OK); DA(XGameUiShowErrorDialogResult(&a), S_OK); }

    // Texto: o limite é em caracteres, o tamanho é em bytes com o zero.
    menu.responde([](const Tela& t) {
        CERTO(t.tudo == "nome|(nada)|Zé|0" && t.maximo == 4);
        DA(XGameUiSetTextEntryUiResponse(t.alca, nullptr), E_INVALIDARG);
        DA(XGameUiSetTextEntryUiResponse(t.alca, "José!"), E_INVALIDARG);
        DA(XGameUiSetTextEntryUiResponse(t.alca, "Jo\xC3\xA3\xF0\x9F\x8E\xAE"), S_OK);
    });
    { XAsyncBlock a = bloco(); DA(XGameUiShowTextEntryAsync(&a, "nome", nullptr, "Zé", Escopo::Default, 4), S_OK); DA(XAsyncGetStatus(&a, true), S_OK);
      uint32_t n = 0, usados = 9; char s[32]; memset(s, '#', sizeof(s));
      DA(XGameUiShowTextEntryResultSize(&a, &n), S_OK); CERTO(n == 9);
      DA(XGameUiShowTextEntryResult(&a, n, s, &usados), S_OK); CERTO(usados == n && !strcmp(s, "Jo\xC3\xA3\xF0\x9F\x8E\xAE") && s[n] == '#'); }
    // Espaço pequeno. Na libHttpClient isso também gasta o resultado: não há segunda leitura.
    menu.responde([](const Tela& t) { DA(XGameUiSetTextEntryUiResponse(t.alca, "abc"), S_OK); });
    { XAsyncBlock a = bloco(); DA(XGameUiShowTextEntryAsync(&a, "", "", "", Escopo::Default, 0), S_OK); DA(XAsyncGetStatus(&a, true), S_OK); char s[4] = "##"; uint32_t usados = 9;
      DA(XGameUiShowTextEntryResult(&a, 3, s, &usados), PEQUENO); CERTO(s[0] == '#' && usados == 0); }
    menu.responde([](const Tela& t) { CERTO(t.maximo == 1024); DA(XGameUiSetTextEntryUiResponse(t.alca, std::string(1025, 'a').c_str()), E_INVALIDARG); DA(XGameUiSetTextEntryUiResponse(t.alca, ""), S_OK); });
    for (auto e : {Escopo::Password, Escopo::Default}) {
        XAsyncBlock a = bloco(); uint32_t n; char s[1];
        DA(XGameUiShowTextEntryAsync(&a, nullptr, nullptr, nullptr, e, e == Escopo::Password ? 4 : 0), S_OK); DA(XAsyncGetStatus(&a, true), S_OK);
        DA(XGameUiShowTextEntryResultSize(&a, &n), S_OK); CERTO(n == 1); DA(XGameUiShowTextEntryResult(&a, 1, s, nullptr), S_OK); CERTO(!s[0]);
    }

    // O usuário fecha sem responder.
    menu.responde([](const Tela& t) { CERTO(fruki_ui_desistir(t.alca)); CERTO(!fruki_ui_desistir(t.alca)); });
    { XAsyncBlock a = bloco(); uint32_t n = 5; char s[4]; DA(XGameUiShowTextEntryAsync(&a, "", "", "", Escopo::Search, 9), S_OK); DA(XAsyncGetStatus(&a, true), E_ABORT);
      DA(XGameUiShowTextEntryResultSize(&a, &n), E_ABORT); CERTO(n == 0); DA(XGameUiShowTextEntryResult(&a, 4, s, &n), E_ABORT); }

    // O programa cancela com a tela aberta: o menu a fecha sozinho no quadro seguinte.
    menu.responde([](const Tela&) {});
    { XAsyncBlock a = bloco(); const int antes = menu.mostradas; DA(simples(&a), S_OK); while (menu.mostradas == antes) std::this_thread::yield();
      const int fechadas = menu.fechadas; XAsyncCancel(&a); DA(botao(&a, &b), E_ABORT); while (menu.fechadas == fechadas) std::this_thread::yield(); }

    // Fila que o programa despacha à mão: a tela só aparece ali; cancelada antes, não aparece.
    { XTaskQueueHandle mao; DA(XTaskQueueCreate(XTaskQueueDispatchMode::Manual, XTaskQueueDispatchMode::Immediate, &mao), S_OK);
      XAsyncBlock a{}; a.queue = mao; const int antes = menu.mostradas; DA(simples(&a), S_OK);
      std::this_thread::sleep_for(std::chrono::milliseconds(20)); CERTO(menu.mostradas == antes);
      CERTO(XTaskQueueDispatch(mao, XTaskQueuePort::Work, 0)); CERTO(menu.mostradas == antes + 1);
      menu.responde([](const Tela& t) { DA(XGameUiSetMessageDialogUiResponse(t.alca, Botao::Third), S_OK); }); DA(botao(&a, &b), S_OK); CERTO(b == Botao::Third);
      a = {}; a.queue = mao; DA(simples(&a), S_OK); XAsyncCancel(&a); DA(botao(&a, &b), E_ABORT); XTaskQueueDispatch(mao, XTaskQueuePort::Work, 0); CERTO(menu.mostradas == antes + 1);
      DA(XTaskQueueTerminate(mao, false, nullptr, nullptr), S_OK); while (XTaskQueueDispatch(mao, XTaskQueuePort::Work, 0)) {} XTaskQueueCloseHandle(mao); }
    // sem fila no bloco, a do processo
    { XAsyncBlock a{}; DA(simples(&a), S_OK); DA(botao(&a, &b), S_OK); CERTO(b == Botao::Third); }

    // As telas do programa. Esta responde ali mesmo, e o retorno solta o bloco.
    struct Meu { XAsyncBlock a{}; std::atomic<int>* prontos; };
    std::atomic<int> prontos{0};
    XGameUiUiCallbacks minhas{};
    minhas.showMessageDialogCallback = [](XGameUiCallbackHandle a, XTaskQueueHandle, const char*, const char* c, const char*, const char*, const char*, Botao, Botao, void*) {
        DA(XGameUiSetMessageDialogUiResponse(a, Botao::First), S_OK);
        CERTO(!strcmp(c, "c")); // o texto dura até a tela voltar
    };
    DA(XGameUiSetUiCallbacks(nullptr, false), E_INVALIDARG);
    DA(XGameUiSetUiCallbacks(&minhas, false), S_OK);
    const int do_menu = menu.mostradas;
    for (int i = 0; i < 50; i++) {
        auto* m = new Meu; m->a.queue = fila; m->a.context = m; m->prontos = &prontos;
        m->a.callback = [](XAsyncBlock* a) { auto* m = (Meu*)a->context; Botao b; DA(XGameUiShowMessageDialogResult(a, &b), S_OK); CERTO(b == Botao::First); auto* p = m->prontos; delete m; ++*p; };
        DA(simples(&m->a), S_OK);
    }
    while (prontos < 50) std::this_thread::yield();
    CERTO(menu.mostradas == do_menu);
    DA(XGameUiSetUiCallbacks(&minhas, true), S_OK); // o anfitrião primeiro
    { XAsyncBlock a = bloco(); DA(simples(&a), S_OK); DA(botao(&a, &b), S_OK); CERTO(b == Botao::Third && menu.mostradas == do_menu + 1); }
    fruki_ui_configurar(nullptr); // sem ele, a do programa; e o que o programa não tem, ninguém tem
    { XAsyncBlock a = bloco(); DA(simples(&a), S_OK); DA(botao(&a, &b), S_OK); CERTO(b == Botao::First); a = bloco(); DA(XGameUiShowErrorDialogAsync(&a, E_FAIL, ""), E_NOTIMPL); }
    minhas.showMessageDialogCallback = nullptr; DA(XGameUiSetUiCallbacks(&minhas, false), S_OK);
    fruki_ui_configurar(&telas);

    // Resposta e cancelamento ao mesmo tempo: vale um só, e o bloco termina sempre.
    std::atomic<int> aceitas{0}; int ok = 0, abortadas = 0;
    XErrorSetCallback(nullptr, nullptr);
    menu.responde([&](const Tela& t) { if (SUCCEEDED(XGameUiSetMessageDialogUiResponse(t.alca, Botao::Third))) aceitas++; });
    for (int i = 0; i < 300; i++) {
        XAsyncBlock a = bloco(); const int antes = menu.mostradas; DA(simples(&a), S_OK);
        if (i % 3) while (menu.mostradas == antes) std::this_thread::yield(); // um terço cancela já na saída
        if (i % 3 == 2) std::this_thread::sleep_for(std::chrono::microseconds(i * 7 % 1500));
        XAsyncCancel(&a);
        const HRESULT hr = botao(&a, &b); CERTO(hr == S_OK || hr == E_ABORT); (hr == S_OK ? ok : abortadas)++;
    }
    menu.fim = true; menu.quadros.join();
    printf("%d respondidas, %d canceladas\n", ok, abortadas);
    CERTO(ok == aceitas && ok && abortadas);
    fruki_ui_configurar(nullptr);
    DA(XTaskQueueTerminate(fila, true, nullptr, nullptr), S_OK); XTaskQueueCloseHandle(fila);
    XGameRuntimeUninitialize(); DA(XGameRuntimeInitialize(), S_OK);
    puts("FRUKI_UI_OK");
}
