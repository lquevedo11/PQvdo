#include "fruki_usuario.h"
#include "fruki_base.h"
#include <XAsyncProvider.h>
#include <condition_variable>
#include <deque>
#include <map>
#include <memory>
#include <mutex>
#include <new>
#include <string.h>
#include <string>
#include <vector>

namespace {
struct Perfil {
    uint64_t numero, local;
    std::string nome;
    bool dentro = true;
    int alcas = 0;
};
using RefPerfil = std::shared_ptr<Perfil>;

struct Registro {
    XTaskQueueHandle fila = nullptr;
    void* contexto;
    XUserChangeEventCallback* chamar;
    std::deque<std::pair<XUserLocalId, XUserChangeEvent>> eventos;
    bool entregando = false, fora = false;
    ~Registro() { if (fila) XTaskQueueCloseHandle(fila); }
};
using RefRegistro = std::shared_ptr<Registro>;

std::mutex trava; // nunca presa ao chamar o programa, a fila ou o `base`
std::condition_variable acabou;
std::vector<RefPerfil> perfis; // todos os desta sessão: o identificador local não muda quando o perfil volta
RefPerfil atual;
std::map<XUserHandle, RefPerfil> alcas;
std::map<uint64_t, RefRegistro> registros;
uint64_t ultima_alca = 0, ultimo_registro = 0;
thread_local const Registro* nesta_thread = nullptr;

HRESULT sem_alca() {
    fruki_base_erro(E_GAMERUNTIME_INVALID_HANDLE, "XUser: alça que não existe ou já foi fechada");
    return E_GAMERUNTIME_INVALID_HANDLE;
}

RefPerfil de(XUserHandle a) {
    std::lock_guard<std::mutex> g(trava);
    const auto i = alcas.find(a);
    return i == alcas.end() ? nullptr : i->second;
}

// O tipo vai no número: as alças dos salvos também são números, e o `base` as rastreia juntas.
HRESULT nova_alca(const RefPerfil& p, XUserHandle* saida) try {
    XUserHandle a;
    {
        std::lock_guard<std::mutex> g(trava);
        a = reinterpret_cast<XUserHandle>(uint64_t(User) << 40 | ++ultima_alca);
        alcas.emplace(a, p);
        p->alcas++;
    }
    fruki_base_alca(a, User, Created);
    *saida = a;
    return S_OK;
} catch (const std::bad_alloc&) {
    return E_OUTOFMEMORY;
}

// `f` lê o perfil com a trava na mão.
template <class T, class F> HRESULT ler(XUserHandle user, T* saida, F f) {
    if (!saida) return E_INVALIDARG;
    const RefPerfil p = de(user);
    if (!p) return sem_alca();
    std::lock_guard<std::mutex> g(trava);
    *saida = f(*p);
    return S_OK;
}

// Entrega na ordem, um de cada vez, mesmo numa fila que roda tudo ao mesmo tempo.
void CALLBACK entregar(void* contexto, bool cancelado) {
    const std::unique_ptr<RefRegistro> dono(static_cast<RefRegistro*>(contexto));
    Registro& r = **dono;
    std::unique_lock<std::mutex> g(trava);
    if (r.entregando) return; // quem está entregando leva estes também
    r.entregando = true;
    while (!r.eventos.empty() && !r.fora && !cancelado) {
        const auto e = r.eventos.front();
        r.eventos.pop_front();
        g.unlock();
        nesta_thread = &r;
        r.chamar(r.contexto, e.first, e.second);
        nesta_thread = nullptr;
        g.lock();
    }
    r.eventos.clear();
    r.entregando = false;
    if (r.fora) // saiu no meio da entrega, e ninguém é obrigado a perguntar outra vez
        for (auto i = registros.begin(); i != registros.end(); ++i)
            if (i->second == *dono) { registros.erase(i); break; }
    acabou.notify_all();
}

struct Avisos {
    std::vector<std::pair<XUserLocalId, XUserChangeEvent>> eventos;
    // Só de quem o programa tem alça: dos outros ele nunca soube.
    void juntar(const Perfil& p, XUserChangeEvent e) { if (p.alcas) eventos.push_back({{p.local}, e}); }
};

// Com a trava na mão: põe os eventos em cada registro e devolve a quem falta chamar.
std::vector<RefRegistro> distribuir(const Avisos& a) {
    std::vector<RefRegistro> quem;
    if (a.eventos.empty()) return quem;
    for (auto& r : registros) {
        if (r.second->fora) continue;
        r.second->eventos.insert(r.second->eventos.end(), a.eventos.begin(), a.eventos.end());
        quem.push_back(r.second);
    }
    return quem;
}

void enviar(const std::vector<RefRegistro>& quem) {
    for (const auto& r : quem) {
        std::unique_ptr<RefRegistro> dono(new RefRegistro(r));
        if (SUCCEEDED(XTaskQueueSubmitCallback(r->fila, XTaskQueuePort::Completion, dono.get(), entregar))) dono.release();
    }
}

void tirar_atual(Avisos& a) {
    if (!atual) return;
    atual->dentro = false;
    a.juntar(*atual, XUserChangeEvent::SigningOut);
    a.juntar(*atual, XUserChangeEvent::SignedOut);
    atual = nullptr;
}

struct Entrada { RefPerfil perfil; bool calado; };

HRESULT CALLBACK provedor(XAsyncOp op, const XAsyncProviderData* d) {
    auto* const e = static_cast<Entrada*>(d->context);
    switch (op) {
    case XAsyncOp::Begin: return XAsyncSchedule(d->async, 0);
    case XAsyncOp::DoWork: {
        bool ha;
        {
            std::lock_guard<std::mutex> g(trava);
            e->perfil = atual;
            ha = atual != nullptr;
        }
        // Só existe um perfil, então não há o que escolher; sem ele, é como o usuário fechar o seletor.
        XAsyncComplete(d->async, ha ? S_OK : e->calado ? E_GAMEUSER_NO_DEFAULT_USER : E_ABORT, sizeof(XUserHandle));
        return E_PENDING;
    }
    case XAsyncOp::GetResult: return nova_alca(e->perfil, static_cast<XUserHandle*>(d->buffer));
    case XAsyncOp::Cancel: XAsyncComplete(d->async, E_ABORT, 0); break;
    case XAsyncOp::Cleanup: delete e; break;
    }
    return S_OK;
}

const void* identidade() { return reinterpret_cast<const void*>(XUserAddAsync); }
} // namespace

HRESULT fruki_usuario_entrar(uint64_t numero, const char* nome) noexcept try {
    if (!numero || !nome) return E_INVALIDARG;
    const std::string n = nome;
    if (n.empty() || n.size() > 15) return E_INVALIDARG;
    for (const char c : n)
        if (!((c >= '0' && c <= '9') || (c >= 'A' && c <= 'Z') || (c >= 'a' && c <= 'z') || c == ' ')) return E_INVALIDARG;
    std::vector<RefRegistro> quem;
    {
        std::lock_guard<std::mutex> g(trava);
        RefPerfil p;
        for (const auto& x : perfis) if (x->numero == numero) p = x;
        const bool novo = !p;
        if (novo) {
            p = std::make_shared<Perfil>(Perfil{numero, perfis.size() + 1, n});
            perfis.push_back(p);
        }
        Avisos a;
        if (atual != p) tirar_atual(a);
        if (!p->dentro) a.juntar(*p, XUserChangeEvent::SignedInAgain);
        if (p->nome != n) a.juntar(*p, XUserChangeEvent::Gamertag);
        p->dentro = true;
        p->nome = n;
        atual = p;
        quem = distribuir(a);
    }
    enviar(quem);
    return S_OK;
} catch (const std::bad_alloc&) {
    return E_OUTOFMEMORY;
}

void fruki_usuario_sair() noexcept {
    std::vector<RefRegistro> quem;
    {
        std::lock_guard<std::mutex> g(trava);
        Avisos a;
        tirar_atual(a);
        quem = distribuir(a);
    }
    enviar(quem);
}

uint64_t fruki_usuario_numero(XUserHandle user, void*) noexcept {
    std::lock_guard<std::mutex> g(trava);
    const auto i = alcas.find(user);
    return i != alcas.end() && i->second->dentro ? i->second->numero : 0;
}

HRESULT XUserAddAsync(XUserAddOptions options, XAsyncBlock* async) noexcept {
    const uint32_t o = uint32_t(options);
    const bool calado = o & uint32_t(XUserAddOptions::AddDefaultUserSilently);
    if (!async || o > 7 || (calado && (o & uint32_t(XUserAddOptions::AllowGuests)))) return E_INVALIDARG;
    std::unique_ptr<Entrada> e(new (std::nothrow) Entrada{nullptr, calado});
    if (!e) return E_OUTOFMEMORY;
    const HRESULT hr = XAsyncBegin(async, e.get(), identidade(), "XUserAddAsync", provedor);
    if (SUCCEEDED(hr)) e.release(); // daqui em diante é o Cleanup que o solta
    return hr;
}

HRESULT XUserAddResult(XAsyncBlock* async, XUserHandle* newUser) noexcept {
    if (!async || !newUser) return E_INVALIDARG;
    *newUser = nullptr;
    return XAsyncGetResult(async, identidade(), sizeof(*newUser), newUser, nullptr);
}

HRESULT XUserDuplicateHandle(XUserHandle handle, XUserHandle* duplicatedHandle) noexcept {
    if (!duplicatedHandle) return E_INVALIDARG;
    *duplicatedHandle = nullptr;
    const RefPerfil p = de(handle);
    return p ? nova_alca(p, duplicatedHandle) : sem_alca();
}

void XUserCloseHandle(XUserHandle user) noexcept {
    if (!user) return;
    {
        std::lock_guard<std::mutex> g(trava);
        const auto i = alcas.find(user);
        if (i == alcas.end()) user = nullptr;
        else {
            i->second->alcas--;
            alcas.erase(i);
        }
    }
    if (user) fruki_base_alca(user, User, Destroyed); else sem_alca();
}

int32_t XUserCompare(XUserHandle user1, XUserHandle user2) noexcept {
    if (user1 == user2) return 0;
    const RefPerfil a = de(user1), b = de(user2);
    if (a && b) return a->local < b->local ? -1 : a->local > b->local;
    return user1 < user2 ? -1 : 1;
}

HRESULT XUserFindUserById(uint64_t, XUserHandle* handle) noexcept {
    if (!handle) return E_INVALIDARG;
    *handle = nullptr;
    return E_GAMEUSER_USER_NOT_FOUND; // ninguém aqui tem XUID
}

HRESULT XUserFindUserByLocalId(XUserLocalId userLocalId, XUserHandle* handle) noexcept {
    if (!handle) return E_INVALIDARG;
    *handle = nullptr;
    RefPerfil p;
    {
        std::lock_guard<std::mutex> g(trava);
        for (const auto& x : perfis) if (x->local == userLocalId.value && x->alcas) p = x;
    }
    return p ? nova_alca(p, handle) : static_cast<HRESULT>(0x80070490); // ERROR_NOT_FOUND
}

HRESULT XUserGetMaxUsers(uint32_t* maxUsers) noexcept {
    if (!maxUsers) return E_INVALIDARG;
    *maxUsers = 1;
    return S_OK;
}

HRESULT XUserGetId(XUserHandle user, uint64_t* userId) noexcept {
    const HRESULT hr = ler(user, userId, [](const Perfil&) { return uint64_t(0); });
    return FAILED(hr) ? hr : E_GAMEUSER_RESOLVE_USER_ISSUE_REQUIRED; // o XUID vem da conta, e não há conta
}

HRESULT XUserGetLocalId(XUserHandle user, XUserLocalId* userLocalId) noexcept {
    return ler(user, userLocalId, [](const Perfil& p) { return XUserLocalId{p.local}; });
}

HRESULT XUserGetState(XUserHandle user, XUserState* state) noexcept {
    return ler(user, state, [](const Perfil& p) { return p.dentro ? XUserState::SignedIn : XUserState::SignedOut; });
}

HRESULT XUserGetIsGuest(XUserHandle user, bool* isGuest) noexcept {
    return ler(user, isGuest, [](const Perfil&) { return false; });
}

HRESULT XUserGetAgeGroup(XUserHandle user, XUserAgeGroup* ageGroup) noexcept {
    return ler(user, ageGroup, [](const Perfil&) { return XUserAgeGroup::Unknown; });
}

HRESULT XUserGetGamertag(XUserHandle user, XUserGamertagComponent gamertagComponent, size_t gamertagSize, char* gamertag, size_t* gamertagUsed) noexcept try {
    if (gamertagUsed) *gamertagUsed = 0;
    if (!gamertag || gamertagComponent > XUserGamertagComponent::UniqueModern) return E_INVALIDARG;
    std::string nome;
    const HRESULT hr = ler(user, &nome, [](const Perfil& p) { return p.nome; });
    if (FAILED(hr)) return hr;
    // Só há o nome clássico: as folhas dizem que os outros são iguais a ele, e que não tem sufixo.
    if (gamertagComponent == XUserGamertagComponent::ModernSuffix) nome.clear();
    if (gamertagSize <= nome.size()) return static_cast<HRESULT>(0x8007007A); // ERROR_INSUFFICIENT_BUFFER
    memcpy(gamertag, nome.c_str(), nome.size() + 1);
    if (gamertagUsed) *gamertagUsed = nome.size() + 1;
    return S_OK;
} catch (const std::bad_alloc&) {
    return E_OUTOFMEMORY;
}

// Todos os privilégios são da conta Xbox e dos serviços dela.
HRESULT XUserCheckPrivilege(XUserHandle user, XUserPrivilegeOptions options, XUserPrivilege, bool* hasPrivilege, XUserPrivilegeDenyReason* reason) noexcept {
    if (options > XUserPrivilegeOptions::AllUsers) return E_INVALIDARG;
    const HRESULT hr = ler(user, hasPrivilege, [](const Perfil&) { return false; });
    if (SUCCEEDED(hr) && reason) *reason = XUserPrivilegeDenyReason::Unknown;
    return hr;
}

HRESULT XUserRegisterForChangeEvent(XTaskQueueHandle queue, void* context, XUserChangeEventCallback* callback, XTaskQueueRegistrationToken* token) noexcept try {
    if (!callback || !token) return E_INVALIDARG;
    token->token = 0;
    const auto r = std::make_shared<Registro>();
    r->contexto = context;
    r->chamar = callback;
    if (queue) {
        const HRESULT hr = XTaskQueueDuplicateHandle(queue, &r->fila);
        if (FAILED(hr)) return hr;
    } else if (!XTaskQueueGetCurrentProcessTaskQueue(&r->fila)) {
        return E_NO_TASK_QUEUE;
    }
    std::lock_guard<std::mutex> g(trava);
    registros.emplace(ultimo_registro + 1, r);
    token->token = ++ultimo_registro;
    return S_OK;
} catch (const std::bad_alloc&) {
    return E_OUTOFMEMORY;
}

bool XUserUnregisterForChangeEvent(XTaskQueueRegistrationToken token, bool wait) noexcept {
    std::unique_lock<std::mutex> g(trava);
    const auto i = registros.find(token.token);
    if (i == registros.end()) return true;
    const RefRegistro r = i->second;
    r->fora = true;
    // De dentro do próprio retorno, esperar seria esperar por si mesmo.
    if (wait && nesta_thread != r.get()) acabou.wait(g, [&] { return !r->entregando; });
    if (r->entregando) return false;
    registros.erase(token.token);
    g.unlock(); // soltar o registro fecha a fila
    return true;
}

bool XUserIsSignOutPresent() noexcept { return false; } // quem sai é o anfitrião

HRESULT XUserGetSignOutDeferral(XUserSignOutDeferralHandle* deferral) noexcept {
    if (!deferral) return E_INVALIDARG;
    *deferral = nullptr;
    return E_GAMEUSER_DEFERRAL_NOT_AVAILABLE;
}
