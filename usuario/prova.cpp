// prova-usuario: perfis inventados, só na memória. Não lê conta, perfil nem pasta do Windows.
#include "fruki_usuario.h"
#include "fruki_base.h"
#include <atomic>
#include <chrono>
#include <mutex>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <string>
#include <thread>
#include <vector>

#define CERTO(c) do { if (!(c)) { printf("FALHOU linha %d: %s\n", __LINE__, #c); fflush(stdout); exit(1); } } while (0)
#define DA(e, v) do { HRESULT h_ = (e); if (h_ != (HRESULT)(v)) { printf("FALHOU linha %d: %s deu %08X\n", __LINE__, #e, (unsigned)h_); fflush(stdout); exit(1); } } while (0)
using Op = XUserAddOptions;
using Ev = XUserChangeEvent;
static const HRESULT SEM = E_GAMERUNTIME_INVALID_HANDLE;
static XTaskQueueHandle fila;
static std::atomic<int> abertas{0}, invalidas{0};

static HRESULT somar(Op o, XUserHandle* u) {
    XAsyncBlock a{}; a.queue = fila; DA(XUserAddAsync(o, &a), S_OK);
    const HRESULT hr = XAsyncGetStatus(&a, true); const HRESULT r = XUserAddResult(&a, u); CERTO(FAILED(hr) ? r == hr && !*u : SUCCEEDED(r)); return hr;
}
static std::string tag(XUserHandle u, XUserGamertagComponent c) { char b[101]; size_t n; DA(XUserGetGamertag(u, c, sizeof(b), b, &n), S_OK); CERTO(n == strlen(b) + 1); return b; }

struct Visto {
    std::mutex m; std::vector<std::pair<uint64_t, Ev>> v; std::atomic<int> dentro{0}; std::atomic<bool> segura{false};
    std::string texto() { std::lock_guard<std::mutex> g(m); std::string s; for (auto& e : v) s += std::to_string(e.first) + ":" + std::to_string((int)e.second) + " "; v.clear(); return s; }
    void espera(size_t n) { for (;;) { { std::lock_guard<std::mutex> g(m); if (v.size() >= n) return; } std::this_thread::yield(); } }
};
static void CALLBACK mudou(void* c, XUserLocalId l, Ev e) {
    auto* v = (Visto*)c; CERTO(v->dentro++ == 0); // nunca dois ao mesmo tempo
    { std::lock_guard<std::mutex> g(v->m); v->v.push_back({l.value, e}); }
    while (v->segura) std::this_thread::yield();
    v->dentro--;
}

int main() {
    DA(XTaskQueueCreate(XTaskQueueDispatchMode::ThreadPool, XTaskQueueDispatchMode::ThreadPool, &fila), S_OK);
    DA(XGameRuntimeInitialize(), S_OK);
    XSystemHandleTrack([](XSystemHandle, XSystemHandleType t, XSystemHandleCallbackReason r, void*) { CERTO(t == User); abertas += r == Created ? 1 : -1; }, nullptr);
    XErrorSetCallback([](HRESULT hr, const char*, void*) { CERTO(hr == SEM); invalidas++; return true; }, nullptr);
    XUserHandle a = (XUserHandle)1, b, c;

    // Sem perfil ninguém entra, calado ou não.
    DA(somar(Op::AddDefaultUserSilently, &a), E_GAMEUSER_NO_DEFAULT_USER);
    DA(somar(Op::AddDefaultUserAllowingUI, &a), E_ABORT); DA(somar(Op::None | Op::AllowGuests, &a), E_ABORT);
    { XAsyncBlock x{}; DA(XUserAddAsync(Op::AddDefaultUserSilently | Op::AllowGuests, &x), E_INVALIDARG); DA(XUserAddAsync(Op(8), &x), E_INVALIDARG); DA(XUserAddAsync(Op::None, nullptr), E_INVALIDARG); }
    for (const char* n : {"", "1234567890123456", "Jo\xC3\xA3o", "a\nb", "a#1"}) DA(fruki_usuario_entrar(7, n), E_INVALIDARG);
    DA(fruki_usuario_entrar(0, "a"), E_INVALIDARG); DA(fruki_usuario_entrar(7, nullptr), E_INVALIDARG);
    DA(fruki_usuario_entrar(7, "Jogador 1"), S_OK);

    Visto v; XTaskQueueRegistrationToken t; DA(XUserRegisterForChangeEvent(fila, &v, mudou, &t), S_OK); CERTO(t.token);
    DA(XUserRegisterForChangeEvent(fila, &v, nullptr, &t), E_INVALIDARG);

    // Cada entrada dá uma alça nova da mesma pessoa.
    DA(somar(Op::AddDefaultUserSilently, &a), S_OK); DA(somar(Op::None, &b), S_OK); DA(XUserDuplicateHandle(a, &c), S_OK);
    CERTO(a != b && b != c && XUserCompare(a, b) == 0 && XUserCompare(b, c) == 0 && XUserCompare(a, nullptr) != 0 && XUserCompare(nullptr, nullptr) == 0);
    CERTO(abertas == 3 && XSystemIsHandleValid(c));
    XUserLocalId la, lc; DA(XUserGetLocalId(a, &la), S_OK); DA(XUserGetLocalId(c, &lc), S_OK); CERTO(la.value && la.value == lc.value);
    XUserCloseHandle(c); XUserCloseHandle(nullptr); CERTO(abertas == 2 && invalidas == 0);
    XUserCloseHandle(c); CERTO(invalidas == 1); DA(XUserDuplicateHandle(c, &c), SEM); CERTO(!c && invalidas == 2);
    DA(XUserFindUserByLocalId(la, &c), S_OK); CERTO(XUserCompare(a, c) == 0); XUserCloseHandle(c);
    DA(XUserFindUserByLocalId({99}, &c), 0x80070490); CERTO(!c); DA(XUserFindUserById(7, &c), E_GAMEUSER_USER_NOT_FOUND);

    // Quem ele é, sem fingir conta.
    uint64_t id = 5; DA(XUserGetId(a, &id), E_GAMEUSER_RESOLVE_USER_ISSUE_REQUIRED); CERTO(id == 0);
    XUserState e; DA(XUserGetState(a, &e), S_OK); CERTO(e == XUserState::SignedIn); DA(XUserGetState(a, nullptr), E_INVALIDARG); DA(XUserGetState(nullptr, &e), SEM);
    bool sim = true; DA(XUserGetIsGuest(a, &sim), S_OK); CERTO(!sim);
    XUserAgeGroup g; DA(XUserGetAgeGroup(a, &g), S_OK); CERTO(g == XUserAgeGroup::Unknown);
    for (auto p : {XUserPrivilege::Multiplayer, XUserPrivilege::Communications, XUserPrivilege::CloudSavedGames}) { sim = true; XUserPrivilegeDenyReason r; DA(XUserCheckPrivilege(a, XUserPrivilegeOptions::None, p, &sim, &r), S_OK); CERTO(!sim && r == XUserPrivilegeDenyReason::Unknown); }
    uint32_t m; DA(XUserGetMaxUsers(&m), S_OK); CERTO(m == 1);
    CERTO(tag(a, XUserGamertagComponent::Classic) == "Jogador 1" && tag(a, XUserGamertagComponent::Modern) == "Jogador 1" && tag(a, XUserGamertagComponent::ModernSuffix).empty() && tag(a, XUserGamertagComponent::UniqueModern) == "Jogador 1");
    char s[10]; size_t n = 3; memset(s, '#', 10); DA(XUserGetGamertag(a, XUserGamertagComponent::Classic, 9, s, &n), 0x8007007A); CERTO(s[0] == '#' && n == 0);
    DA(XUserGetGamertag(a, XUserGamertagComponent::Classic, 10, s, nullptr), S_OK); DA(XUserGetGamertag(a, XUserGamertagComponent(4), 10, s, nullptr), E_INVALIDARG);
    XUserSignOutDeferralHandle d; DA(XUserGetSignOutDeferral(&d), E_GAMEUSER_DEFERRAL_NOT_AVAILABLE); CERTO(!XUserIsSignOutPresent());
    CERTO(fruki_usuario_numero(a, nullptr) == 7 && fruki_usuario_numero((XUserHandle)3, nullptr) == 0);

    // Os avisos, na ordem, e só de quem o programa conhece.
    const std::string eu = std::to_string(la.value) + ":";
    DA(fruki_usuario_entrar(7, "Jogador 1"), S_OK); DA(fruki_usuario_entrar(7, "Outro nome"), S_OK); v.espera(1); CERTO(v.texto() == eu + "3 ");
    CERTO(tag(b, XUserGamertagComponent::Classic) == "Outro nome");
    DA(fruki_usuario_entrar(8, "Visita"), S_OK); v.espera(2); CERTO(v.texto() == eu + "1 " + eu + "2 ");
    DA(XUserGetState(a, &e), S_OK); CERTO(e == XUserState::SignedOut && fruki_usuario_numero(a, nullptr) == 0);
    XUserCloseHandle(b); b = nullptr;
    fruki_usuario_sair(); fruki_usuario_sair(); // a visita nunca entrou no programa
    DA(fruki_usuario_entrar(7, "De volta"), S_OK); v.espera(2); CERTO(v.texto() == eu + "0 " + eu + "3 ");
    CERTO(fruki_usuario_numero(a, nullptr) == 7); DA(XUserGetLocalId(a, &lc), S_OK); CERTO(lc.value == la.value);
    DA(somar(Op::None, &b), S_OK); CERTO(XUserCompare(a, b) == 0); XUserCloseHandle(b);

    // Muitas mudanças de uma vez continuam uma por vez e em ordem.
    std::string certo; for (int i = 0; i < 100; i++) { fruki_usuario_sair(); DA(fruki_usuario_entrar(7, "De volta"), S_OK); certo += eu + "1 " + eu + "2 " + eu + "0 "; }
    v.espera(300); CERTO(v.texto() == certo);

    // Tirar o aviso no meio dele: sem esperar, diz que falta; esperando, volta quando acabou.
    v.segura = true; fruki_usuario_sair(); v.espera(1);
    CERTO(!XUserUnregisterForChangeEvent(t, false));
    std::thread solta([&] { std::this_thread::sleep_for(std::chrono::milliseconds(30)); v.segura = false; });
    CERTO(XUserUnregisterForChangeEvent(t, true) && v.dentro == 0); solta.join();
    CERTO(v.texto() == eu + "1 "); // o segundo já não foi entregue
    CERTO(XUserUnregisterForChangeEvent(t, true) && XUserUnregisterForChangeEvent({12345}, false));
    DA(fruki_usuario_entrar(7, "De volta"), S_OK);
    // de dentro do próprio aviso não trava, e na fila do processo
    struct Eu { XTaskQueueRegistrationToken t; std::atomic<int> n{0}; } meu;
    DA(XUserRegisterForChangeEvent(nullptr, &meu, [](void* c, XUserLocalId, Ev) { auto* m = (Eu*)c; CERTO(!XUserUnregisterForChangeEvent(m->t, true)); m->n++; }, &meu.t), S_OK);
    fruki_usuario_sair(); while (!meu.n) std::this_thread::yield(); CERTO(XUserUnregisterForChangeEvent(meu.t, true) && meu.n == 1);
    DA(fruki_usuario_entrar(7, "De volta"), S_OK); std::this_thread::sleep_for(std::chrono::milliseconds(20)); CERTO(meu.n == 1 && v.texto().empty());

    // Registrar, tirar, entrar e sair, tudo junto.
    std::vector<std::thread> ts;
    for (int i = 0; i < 3; i++) ts.emplace_back([&] { for (int k = 0; k < 200; k++) { Visto w; XTaskQueueRegistrationToken x; DA(XUserRegisterForChangeEvent(fila, &w, mudou, &x), S_OK); XUserHandle h; if (SUCCEEDED(XUserDuplicateHandle(a, &h))) XUserCloseHandle(h); CERTO(XUserUnregisterForChangeEvent(x, true)); } }); // depois disto `w` some
    for (int k = 0; k < 400; k++) { fruki_usuario_sair(); DA(fruki_usuario_entrar(7, k % 2 ? "Um" : "Dois"), S_OK); }
    for (auto& x : ts) x.join();

    XUserCloseHandle(a); CERTO(abertas == 0);
    // sem alça nenhuma, o programa já não o conhece
    v.texto(); DA(XUserRegisterForChangeEvent(fila, &v, mudou, &t), S_OK); fruki_usuario_sair(); std::this_thread::sleep_for(std::chrono::milliseconds(20));
    CERTO(v.texto().empty() && XUserUnregisterForChangeEvent(t, true)); DA(XUserFindUserByLocalId(la, &c), 0x80070490);
    DA(XTaskQueueTerminate(fila, true, nullptr, nullptr), S_OK); XTaskQueueCloseHandle(fila);
    XGameRuntimeUninitialize(); DA(XGameRuntimeInitialize(), S_OK);
    puts("FRUKI_USUARIO_OK");
}
