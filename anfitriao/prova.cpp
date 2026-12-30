// prova-anfitriao <pasta vazia, caminho inteiro>: um programa pequeno que atravessa os módulos todos, com um anfitrião que
// responde sozinho. Não cria janela, não muda a tela nem a energia: o "adiar" daqui só conta.
#include "fruki_anfitriao.h"
#include <atomic>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <string>
#include <thread>
#include <vector>
#ifdef _WIN32
#include <dxgi1_6.h>
#endif

#define CERTO(c) do { if (!(c)) { printf("FALHOU linha %d: %s\n", __LINE__, #c); fflush(stdout); exit(1); } } while (0)
#define DA(e, v) do { HRESULT h_ = (e); if (h_ != (HRESULT)(v)) { printf("FALHOU linha %d: %s deu %08X\n", __LINE__, #e, (unsigned)h_); fflush(stdout); exit(1); } } while (0)
using F = XGameRuntimeFeature;
using Hdr = XDisplayHdrModeResult;
static const auto PREFERE = XDisplayHdrModePreference::PreferHdr;

struct Anfitriao { Hdr hdr = Hdr::Disabled; bool pode = true; std::atomic<int> ligou{0}, desligou{0}; };
static Hdr CALLBACK hdr(XDisplayHdrModePreference, XDisplayHdrModeInfo* i, void* c) { *i = {0.5f, 800, 400}; return ((Anfitriao*)c)->hdr; }
static bool CALLBACK adiar(bool ligar, void* c) { auto* a = (Anfitriao*)c; if (ligar && !a->pode) return false; (ligar ? a->ligou : a->desligou)++; CERTO(a->ligou - a->desligou == (ligar ? 1 : 0)); return true; }

static void tela(Anfitriao& a) {
    XDisplayHdrModeInfo i{9, 9, 9};
    CERTO(XDisplayTryEnableHdrMode(PREFERE, &i) == Hdr::Disabled && i.maxToneMapLuminance == 0); // sem HDR não há luz a dizer
    a.hdr = Hdr::Enabled; CERTO(XDisplayTryEnableHdrMode(PREFERE, &i) == Hdr::Enabled && i.minToneMapLuminance == 0.5f && i.maxToneMapLuminance == 800 && i.maxFullFrameToneMapLuminance == 400);
    CERTO(XDisplayTryEnableHdrMode(PREFERE, nullptr) == Hdr::Enabled && XDisplayTryEnableHdrMode(XDisplayHdrModePreference(2), &i) == Hdr::Unknown);

    XDisplayTimeoutDeferralHandle x, y;
    DA(XDisplayAcquireTimeoutDeferral(nullptr), E_INVALIDARG);
    a.pode = false; DA(XDisplayAcquireTimeoutDeferral(&x), E_FAIL); CERTO(!x); XDisplayCloseTimeoutDeferralHandle(x); a.pode = true;
    DA(XDisplayAcquireTimeoutDeferral(&x), S_OK); DA(XDisplayAcquireTimeoutDeferral(&y), S_OK); CERTO(a.ligou == 1 && x != y && XSystemIsHandleValid(x));
    XDisplayCloseTimeoutDeferralHandle(x); CERTO(a.desligou == 0 && !XSystemIsHandleValid(x)); XDisplayCloseTimeoutDeferralHandle(y); CERTO(a.desligou == 1);
    XDisplayCloseTimeoutDeferralHandle(y); CERTO(a.desligou == 1);
    std::vector<std::thread> t; for (int k = 0; k < 4; k++) t.emplace_back([] { for (int j = 0; j < 500; j++) { XDisplayTimeoutDeferralHandle z; DA(XDisplayAcquireTimeoutDeferral(&z), S_OK); XDisplayCloseTimeoutDeferralHandle(z); } });
    for (auto& k : t) k.join();
    CERTO(a.ligou == a.desligou);
}

#ifdef _WIN32
// Uma cadeia, um monitor e uma fábrica de mentira, só com o que a pergunta usa: é a única forma de ver HDR ligado sem um.
struct Falso { void** tabela; int refs; };
static struct { Falso cadeia, saida, fabrica; DXGI_OUTPUT_DESC1 d; UINT apoio; bool atual, sem6; } f;
static ULONG WINAPI mais(Falso* o) { return ++o->refs; }
static ULONG WINAPI menos(Falso* o) { return --o->refs; }
static HRESULT dar(Falso& o, void** s) { o.refs++; *s = &o; return S_OK; }
static HRESULT WINAPI qi(Falso*, REFIID id, void** s) { *s = nullptr; return id == __uuidof(IDXGIOutput6) && !f.sem6 ? dar(f.saida, s) : E_NOINTERFACE; }
static HRESULT WINAPI pai(Falso*, REFIID, void** s) { return dar(f.fabrica, s); }
static HRESULT WINAPI monitor(Falso*, void** s) { return dar(f.saida, s); }
static HRESULT WINAPI desc1(Falso*, DXGI_OUTPUT_DESC1* d) { *d = f.d; return S_OK; }
static HRESULT WINAPI apoio(Falso*, DXGI_COLOR_SPACE_TYPE c, UINT* a) { CERTO(c == DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020); *a = f.apoio; return S_OK; }
static BOOL WINAPI atual(Falso*) { return f.atual; }

static void cadeia() {
    static void *tc[40]{}, *ts[28]{}, *tf[14]{};
    for (void** t : {tc, ts, tf}) { t[0] = (void*)qi; t[1] = (void*)mais; t[2] = (void*)menos; }
    tc[6] = (void*)pai; tc[15] = (void*)monitor; tc[37] = (void*)apoio; ts[27] = (void*)desc1; tf[13] = (void*)atual;
    f.cadeia.tabela = tc; f.saida.tabela = ts; f.fabrica.tabela = tf;
    f.d.ColorSpace = DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020; f.d.MinLuminance = 0.02f; f.d.MaxLuminance = 650; f.d.MaxFullFrameLuminance = 300; f.apoio = DXGI_SWAP_CHAIN_COLOR_SPACE_SUPPORT_FLAG_PRESENT; f.atual = true;
    wcscpy(f.d.DeviceName, L"\\\\.\\NENHUM");
    XDisplayHdrModeInfo i; auto* c = (IDXGISwapChain3*)&f.cadeia;
    CERTO(fruki_tela_da_cadeia(c, &i) == Hdr::Enabled && i.minToneMapLuminance == 0.02f && i.maxToneMapLuminance == 650 && i.maxFullFrameToneMapLuminance == 300);
    f.d.MaxLuminance = f.d.MinLuminance = 0; CERTO(fruki_tela_da_cadeia(c, &i) == Hdr::Enabled && i.minToneMapLuminance == 0.01f && i.maxToneMapLuminance == 1000);
    f.apoio = DXGI_SWAP_CHAIN_COLOR_SPACE_SUPPORT_FLAG_OVERLAY_PRESENT; CERTO(fruki_tela_da_cadeia(c, &i) == Hdr::Disabled && i.maxToneMapLuminance == 0); f.apoio = DXGI_SWAP_CHAIN_COLOR_SPACE_SUPPORT_FLAG_PRESENT;
    f.d.ColorSpace = DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709; CERTO(fruki_tela_da_cadeia(c, &i) == Hdr::Disabled);
    f.d.ColorSpace = DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020;
    f.atual = false; CERTO(fruki_tela_da_cadeia(c, &i) == Hdr::Unknown); f.atual = true; // monitor que já não existe
    f.sem6 = true; CERTO(fruki_tela_da_cadeia(c, &i) == Hdr::Unknown); CERTO(fruki_tela_da_cadeia(nullptr, nullptr) == Hdr::Unknown);
    CERTO(f.cadeia.refs == 0 && f.saida.refs == 0 && f.fabrica.refs == 0);
    puts("cadeia OK");
}
#endif

static XTaskQueueHandle fila;
static void esperar(XAsyncBlock& a) { DA(XAsyncGetStatus(&a, true), S_OK); }

int main(int n, char** v) {
    setvbuf(stdout, nullptr, _IONBF, 0);
    if (n != 2) return 2;
    const std::string raiz = v[1], salvos = raiz + "/salvos", local = raiz + "/local";
#ifdef _WIN32
    cadeia();
#endif
    // Sem anfitrião.
    CERTO(XDisplayTryEnableHdrMode(PREFERE, nullptr) == Hdr::Unknown); XDisplayTimeoutDeferralHandle d; DA(XDisplayAcquireTimeoutDeferral(&d), E_NOTIMPL); CERTO(!d);
    DA(fruki_anfitriao_ligar(nullptr), E_INVALIDARG);
    FrukiAnfitriao a{"relativo", local.c_str(), 16, 0, nullptr, nullptr}; CERTO(FAILED(fruki_anfitriao_ligar(&a)));
    DA(XGameRuntimeInitialize(), S_OK); CERTO(!XGameRuntimeIsFeatureAvailable(F::XGameSave));

    Anfitriao meu;
    XGameUiUiCallbacks telas{};
    telas.showMessageDialogCallback = [](XGameUiCallbackHandle h, XTaskQueueHandle, const char*, const char*, const char*, const char*, const char*, XGameUiMessageDialogButton p, XGameUiMessageDialogButton, void*) { std::thread([=] { DA(XGameUiSetMessageDialogUiResponse(h, p), S_OK); }).detach(); };
    telas.showTextEntryCallback = [](XGameUiCallbackHandle h, XTaskQueueHandle, const char*, const char*, const char*, XGameUiTextEntryInputScope, uint32_t, void*) { DA(XGameUiSetTextEntryUiResponse(h, "Mina"), S_OK); };
    FrukiTela t{&meu, hdr, nullptr};
    a = {salvos.c_str(), local.c_str(), 16, 0, &telas, &t};
    DA(fruki_anfitriao_ligar(&a), S_OK); CERTO(!XGameRuntimeIsFeatureAvailable(F::XDisplay)); DA(XDisplayAcquireTimeoutDeferral(&d), E_NOTIMPL); // o adiamento é escolha do anfitrião
    t.adiar = adiar; DA(fruki_anfitriao_ligar(&a), S_OK);
    a.telas = nullptr; a.tela = nullptr; DA(fruki_anfitriao_ligar(&a), S_OK); // não tira as que já estão
    for (F f : {F::XAsync, F::XTaskQueue, F::XGameSave, F::XPersistentLocalStorage, F::XDisplay, F::XError}) CERTO(XGameRuntimeIsFeatureAvailable(f));
    for (F f : {F::XUser, F::XGameUI, F::XStore, F::XNetworking}) CERTO(!XGameRuntimeIsFeatureAvailable(f));
    DA(fruki_usuario_entrar(1, "Jogador"), S_OK);
    tela(meu);

    // O programa.
    static std::atomic<int> abertas{0}, erros{0};
    XSystemHandleTrack([](XSystemHandle, XSystemHandleType, XSystemHandleCallbackReason r, void*) { abertas += r == Created ? 1 : -1; }, nullptr);
    XErrorSetCallback([](HRESULT, const char*, void*) { erros++; return true; }, nullptr);
    DA(XTaskQueueCreate(XTaskQueueDispatchMode::ThreadPool, XTaskQueueDispatchMode::ThreadPool, &fila), S_OK);
    auto bloco = [] { XAsyncBlock b{}; b.queue = fila; return b; };
    XUserHandle eu; { auto b = bloco(); DA(XUserAddAsync(XUserAddOptions::AddDefaultUserSilently, &b), S_OK); esperar(b); DA(XUserAddResult(&b, &eu), S_OK); }
    DA(XDisplayAcquireTimeoutDeferral(&d), S_OK);
    char nome[8]; { auto b = bloco(); DA(XGameUiShowTextEntryAsync(&b, "Nome do save", nullptr, nullptr, XGameUiTextEntryInputScope::Default, 7), S_OK); esperar(b); DA(XGameUiShowTextEntryResult(&b, sizeof(nome), nome, nullptr), S_OK); }
    { auto b = bloco(); XGameUiMessageDialogButton r; DA(XGameUiShowMessageDialogAsync(&b, "Salvar?", nome, "Sim", "Não", nullptr, XGameUiMessageDialogButton::First, XGameUiMessageDialogButton::Second), S_OK); esperar(b); DA(XGameUiShowMessageDialogResult(&b, &r), S_OK); CERTO(r == XGameUiMessageDialogButton::First); }
    XGameSaveProviderHandle p; { auto b = bloco(); DA(XGameSaveInitializeProviderAsync(eu, "00000000-0000-0000-0000-0000697eb6c6", false, &b), S_OK); esperar(b); DA(XGameSaveInitializeProviderResult(&b, &p), S_OK); CERTO(abertas == 3 && XSystemIsHandleValid(p)); }
    XGameSaveContainerHandle c; XGameSaveUpdateHandle u; DA(XGameSaveCreateContainer(p, nome, &c), S_OK); DA(XGameSaveCreateUpdate(c, nome, &u), S_OK); DA(XGameSaveSubmitBlobWrite(u, "mundo", (const uint8_t*)"abc", 3), S_OK);
    { auto b = bloco(); DA(XGameSaveSubmitUpdateAsync(u, &b), S_OK); esperar(b); DA(XGameSaveSubmitUpdateResult(&b), S_OK); }
    int achados = 0; DA(XGameSaveGetContainerInfo(p, "Mina", &achados, [](const XGameSaveContainerInfo* i, void* x) { *(int*)x += i->totalSize == 3 && i->blobCount == 1; return true; }), S_OK); CERTO(achados == 1);
    char pasta[1024]; size_t usados; DA(XPersistentLocalStorageGetPath(sizeof(pasta), pasta, &usados), S_OK);
    { FILE* q = fopen((std::string(pasta) + "/cache.bin").c_str(), "wb"); CERTO(q); fputs("oi", q); fclose(q); XPersistentLocalStorageSpaceInfo i; DA(XPersistentLocalStorageGetSpaceInfo(&i), S_OK); CERTO(i.usedBytes >= 2); }
    XGameSaveCloseUpdate(u); XGameSaveCloseContainer(c); XGameSaveCloseProvider(p); XDisplayCloseTimeoutDeferralHandle(d); XUserCloseHandle(eu);
    CERTO(abertas == 0 && erros == 0 && meu.ligou == meu.desligou);
    DA(XTaskQueueTerminate(fila, true, nullptr, nullptr), S_OK); XTaskQueueCloseHandle(fila);
    XGameRuntimeUninitialize(); DA(XGameRuntimeInitialize(), S_OK);
    puts("FRUKI_ANFITRIAO_OK");
}
