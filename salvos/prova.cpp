// Usa a XGameSave como um programa de fora usaria, com dados inventados. Cada falha diz a linha; só sai 0 se tudo passou.
//   prova <pasta vazia>            (caminho inteiro) as conferências
//   prova <pasta> gravar           grava sem parar, dizendo cada geração confirmada (para ser derrubado)
//   prova <pasta> conferir <n>     depois da queda: geração inteira, e n ou mais nova
#include "fruki_salvos.h"
#include "fruki_base.h"
#include "fruki_usuario.h"
#include <atomic>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <string>
#include <thread>
#include <vector>

#define CONFERE(x) do { if (!(x)) { printf("FALHOU linha %d: %s\n", __LINE__, #x); exit(1); } } while (0)
#define DA(x, esperado) do { HRESULT h_ = (x); if (h_ != (HRESULT)(esperado)) { printf("FALHOU linha %d: %s deu %08x\n", __LINE__, #x, (unsigned)h_); exit(1); } } while (0)

static const char* SCID = "00000000-0000-0000-0000-0000F12C1234";
static XUserHandle U1 = reinterpret_cast<XUserHandle>(0x1000), U2 = reinterpret_cast<XUserHandle>(0x2000), DESCONHECIDO = reinterpret_cast<XUserHandle>(0x3000);
static uint64_t quem(XUserHandle u, void*) { return u == U1 ? 1 : u == U2 ? 2 : 0; }

typedef std::vector<std::pair<std::string, std::string>> Dados;
static void gravar(XGameSaveProviderHandle p, const char* r, const char* exibido, const Dados& d, HRESULT esperado = S_OK) {
    XGameSaveContainerHandle c; XGameSaveUpdateHandle u;
    DA(XGameSaveCreateContainer(p, r, &c), S_OK);
    DA(XGameSaveCreateUpdate(c, exibido, &u), S_OK);
    for (auto& x : d) DA(XGameSaveSubmitBlobWrite(u, x.first.c_str(), (const uint8_t*)x.second.data(), x.second.size()), S_OK);
    DA(XGameSaveSubmitUpdate(u), esperado);
    DA(XGameSaveSubmitUpdate(u), E_GS_HANDLE_EXPIRED); // enviada, certa ou não, não serve mais
    XGameSaveCloseUpdate(u); XGameSaveCloseContainer(c);
}
static Dados ler(XGameSaveProviderHandle p, const char* r) {
    XGameSaveContainerHandle c; DA(XGameSaveCreateContainer(p, r, &c), S_OK);
    size_t t = 0; // a conta do exemplo da folha
    DA(XGameSaveEnumerateBlobInfo(c, &t, [](const XGameSaveBlobInfo* i, void* x) { *(size_t*)x += strlen(i->name) + 1 + i->size + sizeof(XGameSaveBlob); return true; }), S_OK);
    std::vector<XGameSaveBlob> b(t / sizeof(XGameSaveBlob) + 1); uint32_t n = 0;
    if (t) DA(XGameSaveReadBlobData(c, nullptr, &n, t - 1, b.data()), E_GS_PROVIDED_BUFFER_TOO_SMALL);
    DA(XGameSaveReadBlobData(c, nullptr, &n, t, b.data()), S_OK);
    Dados d; for (uint32_t i = 0; i < n; i++) d.push_back({b[i].info.name, std::string((char*)b[i].data, b[i].info.size)});
    XGameSaveCloseContainer(c); return d;
}
static int contar(XGameSaveProviderHandle p, const char* prefixo) {
    int n = 0; DA(XGameSaveEnumerateContainerInfoByName(p, prefixo, &n, [](const XGameSaveContainerInfo*, void* x) { ++*(int*)x; return true; }), S_OK); return n;
}

static void sincrono(const char* pasta) {
    XGameSaveProviderHandle p = (XGameSaveProviderHandle)1;
    DA(XGameSaveInitializeProvider(U1, SCID, false, &p), E_GS_NO_ACCESS); CONFERE(!p); // o anfitrião não disse nada ainda
    DA(fruki_salvos_configurar("relativo", quem, nullptr), E_INVALIDARG);
    DA(fruki_salvos_configurar(pasta, quem, nullptr), S_OK);
    DA(XGameSaveInitializeProvider(DESCONHECIDO, SCID, false, &p), E_GS_NO_ACCESS);
    DA(XGameSaveInitializeProvider(nullptr, SCID, false, &p), E_INVALIDARG);
    DA(XGameSaveInitializeProvider(U1, "../../fora", false, &p), E_INVALIDARG);
    DA(XGameSaveInitializeProvider(U1, SCID, false, &p), S_OK);

    XGameSaveContainerHandle c;
    std::string g256(256, 'a'), g257(257, 'a');
    for (const char* n : {"AutoSave", "a/b/c-1.sav", "/x", "Con", "nul", g256.c_str()}) { DA(XGameSaveCreateContainer(p, n, &c), S_OK); XGameSaveCloseContainer(c); }
    for (const char* n : {"", "a/", "fim.", "a..b", "a b", "a-b/c", "a.b/c", "..", "a\\b", "\xc3\xa9", g257.c_str()}) { DA(XGameSaveCreateContainer(p, n, &c), E_GS_INVALID_CONTAINER_NAME); CONFERE(!c); }

    // Só existe depois do primeiro envio.
    CONFERE(contar(p, nullptr) == 0);
    gravar(p, "Con", "Meu jogo \xc3\xa7", {{"Mundo", "abc"}, {"Vazio", ""}, {"nome livre: \xc3\xa9/\\*", std::string("\0\1", 2)}});
    gravar(p, "AutoSave", "", {});
    CONFERE(contar(p, nullptr) == 2 && contar(p, "Auto") == 1 && contar(p, "zz") == 0);
    CONFERE((ler(p, "Con") == Dados{{"Mundo", "abc"}, {"Vazio", ""}, {"nome livre: \xc3\xa9/\\*", std::string("\0\1", 2)}}));
    CONFERE(ler(p, "AutoSave").empty() && ler(p, "NuncaGravado").empty());
    // De dentro do retorno dá para chamar de volta, como no exemplo da folha.
    DA(XGameSaveGetContainerInfo(p, "Con", p, [](const XGameSaveContainerInfo* i, void* x) {
        CONFERE(!strcmp(i->name, "Con") && !strcmp(i->displayName, "Meu jogo \xc3\xa7") && i->blobCount == 3 && i->totalSize == 5 && !i->needsSync);
        CONFERE(llabs((long long)(time(nullptr) - i->lastModifiedTime)) < 120);
        CONFERE(ler((XGameSaveProviderHandle)x, i->name).size() == 3);
        return true; }), S_OK);
    int voltas = 0;
    DA(XGameSaveEnumerateContainerInfo(p, &voltas, [](const XGameSaveContainerInfo*, void* x) { ++*(int*)x; return false; }), S_OK);
    CONFERE(voltas == 1);

    // Tudo ou nada, mesmo se o programa ignorar a recusa do meio.
    XGameSaveUpdateHandle u; DA(XGameSaveCreateContainer(p, "Con", &c), S_OK);
    const uint8_t x[] = {9};
    DA(XGameSaveCreateUpdate(c, "outro", &u), S_OK);
    DA(XGameSaveSubmitBlobWrite(u, "Mundo", x, 1), S_OK);
    DA(XGameSaveSubmitBlobDelete(u, "Mundo"), E_INVALIDARG);
    DA(XGameSaveSubmitUpdate(u), E_INVALIDARG); XGameSaveCloseUpdate(u);
    CONFERE(ler(p, "Con")[0].second == "abc");
    std::vector<uint8_t> grande((16u << 20) + 1, 7);
    DA(XGameSaveCreateUpdate(c, "outro", &u), S_OK);
    DA(XGameSaveSubmitBlobWrite(u, "Mundo", grande.data(), 16u << 20), S_OK);
    DA(XGameSaveSubmitBlobWrite(u, "A", x, 1), E_GS_UPDATE_TOO_BIG);
    DA(XGameSaveSubmitUpdate(u), E_GS_UPDATE_TOO_BIG); XGameSaveCloseUpdate(u);
    DA(XGameSaveCreateUpdate(c, "outro", &u), S_OK);
    DA(XGameSaveSubmitBlobWrite(u, "Mundo", grande.data(), grande.size()), E_GS_UPDATE_TOO_BIG); XGameSaveCloseUpdate(u);
    DA(XGameSaveCreateUpdate(c, "trocado", &u), S_OK);
    DA(XGameSaveSubmitBlobDelete(u, "Mundo"), S_OK);
    DA(XGameSaveSubmitBlobDelete(u, "NaoExiste"), S_OK);
    DA(XGameSaveSubmitBlobWrite(u, "Vazio", x, 1), S_OK);
    DA(XGameSaveSubmitUpdate(u), S_OK); XGameSaveCloseUpdate(u);
    CONFERE(ler(p, "Con").size() == 2 && ler(p, "Con")[0].second == "\x09");

    const char* pedidos[] = {"Vazio", "Mundo"}; uint32_t n = 2; XGameSaveBlob b[8];
    DA(XGameSaveReadBlobData(c, pedidos, &n, sizeof b, b), E_GS_BLOB_NOT_FOUND);
    n = 1; DA(XGameSaveReadBlobData(c, pedidos, &n, sizeof b, b), S_OK);
    CONFERE(n == 1 && !strcmp(b[0].info.name, "Vazio") && b[0].info.size == 1 && b[0].data[0] == 9);

    // Cota: 256 MiB, contando a troca de um dado pelo que muda.
    int64_t resta; DA(XGameSaveGetRemainingQuota(p, &resta), S_OK); CONFERE(resta == (256 << 20) - 3);
    std::string m16(16u << 20, 'q');
    for (int i = 0; i < 15; i++) gravar(p, "Cheio", "", {{"d" + std::to_string(i), m16}});
    gravar(p, "Cheio", "", {{"d15", m16}}, E_GS_QUOTA_EXCEEDED);
    gravar(p, "Cheio", "", {{"d3", m16}});
    DA(XGameSaveGetRemainingQuota(p, &resta), S_OK); CONFERE(resta == (16 << 20) - 3);
    DA(XGameSaveDeleteContainer(p, "Cheio"), S_OK); DA(XGameSaveDeleteContainer(p, "Cheio"), S_OK);
    DA(XGameSaveGetRemainingQuota(p, &resta), S_OK); CONFERE(resta == (256 << 20) - 3);

    // Outro usuário não vê; segundo provedor do mesmo usuário vê o mesmo.
    XGameSaveProviderHandle p2, q; DA(XGameSaveInitializeProvider(U2, SCID, false, &p2), S_OK); CONFERE(contar(p2, nullptr) == 0);
    DA(XGameSaveInitializeProvider(U1, "00000000-0000-0000-0000-0000f12c1234", true, &q), S_OK); CONFERE(contar(q, nullptr) == 2);

    // Alças: fechada é erro, e a do provedor leva as outras.
    DA(XGameSaveCreateUpdate(c, "", &u), S_OK);
    XGameSaveCloseProvider(p); XGameSaveCloseProvider(p);
    DA(XGameSaveGetRemainingQuota(p, &resta), 0x8924010C);
    DA(XGameSaveSubmitBlobWrite(u, "a", x, 1), E_GS_HANDLE_EXPIRED);
    DA(XGameSaveEnumerateBlobInfo(c, nullptr, [](const XGameSaveBlobInfo*, void*) { return true; }), E_GS_HANDLE_EXPIRED);
    XGameSaveCloseUpdate(u); XGameSaveCloseContainer(c); DA(XGameSaveCreateUpdate(c, "", &u), 0x8924010C);
    CONFERE(contar(q, nullptr) == 2);
    XGameSaveCloseProvider(q); XGameSaveCloseProvider(p2);
    puts("sincrono OK");
}

static void assincrono() {
    XTaskQueueHandle fila; DA(XTaskQueueCreate(XTaskQueueDispatchMode::ThreadPool, XTaskQueueDispatchMode::ThreadPool, &fila), S_OK);
    XAsyncBlock a{}; a.queue = fila; XGameSaveProviderHandle p;
    DA(XGameSaveInitializeProviderAsync(DESCONHECIDO, SCID, false, &a), S_OK);
    DA(XAsyncGetStatus(&a, true), E_GS_NO_ACCESS); DA(XGameSaveInitializeProviderResult(&a, &p), E_GS_NO_ACCESS); CONFERE(!p);
    a = {}; a.queue = fila; DA(XGameSaveInitializeProviderAsync(U1, SCID, false, &a), S_OK);
    DA(XAsyncGetStatus(&a, true), S_OK); DA(XGameSaveInitializeProviderResult(&a, &p), S_OK); CONFERE(p);

    // O bloco e o contexto são soltos no retorno, como no exemplo da folha.
    struct Ctx { XAsyncBlock a{}; XGameSaveContainerHandle c; XGameSaveUpdateHandle u; std::atomic<int>* prontos; };
    std::atomic<int> prontos{0};
    std::string nome[8];
    for (int i = 0; i < 8; i++) {
        auto* k = new Ctx; k->a.queue = fila; k->a.context = k; k->prontos = &prontos;
        nome[i] = "R" + std::to_string(i);
        DA(XGameSaveCreateContainer(p, nome[i].c_str(), &k->c), S_OK); DA(XGameSaveCreateUpdate(k->c, "x", &k->u), S_OK);
        std::string dado(1000 + i, char('a' + i)); // some antes do envio
        DA(XGameSaveSubmitBlobWrite(k->u, "dado", (const uint8_t*)dado.data(), dado.size()), S_OK);
        k->a.callback = [](XAsyncBlock* a) {
            auto* k = (Ctx*)a->context; DA(XGameSaveSubmitUpdateResult(a), S_OK);
            XGameSaveCloseUpdate(k->u); XGameSaveCloseContainer(k->c); auto* n = k->prontos; delete k; ++*n;
        };
        DA(XGameSaveSubmitUpdateAsync(k->u, &k->a), S_OK);
    }
    while (prontos < 8) std::this_thread::yield();
    for (int i = 0; i < 8; i++) CONFERE((ler(p, nome[i].c_str()) == Dados{{"dado", std::string(1000 + i, char('a' + i))}}));

    XGameSaveContainerHandle c; DA(XGameSaveCreateContainer(p, "R3", &c), S_OK);
    const char* quais[] = {"dado"}; size_t t;
    a = {}; a.queue = fila; DA(XGameSaveReadBlobDataAsync(c, quais, 1, &a), S_OK); DA(XAsyncGetStatus(&a, true), S_OK);
    DA(XAsyncGetResultSize(&a, &t), S_OK); CONFERE(t == sizeof(XGameSaveBlob) + 5 + 1003);
    auto* b = (XGameSaveBlob*)malloc(t); uint32_t n = 0;
    DA(XGameSaveReadBlobDataResult(&a, t, b, &n), S_OK);
    CONFERE(n == 1 && !strcmp(b[0].info.name, "dado") && std::string((char*)b[0].data, b[0].info.size) == std::string(1003, 'd'));
    CONFERE((char*)b[0].info.name > (char*)b && (char*)b[0].data + b[0].info.size == (char*)b + t); // dentro do que foi dado
    a = {}; a.queue = fila; DA(XGameSaveReadBlobDataAsync(c, nullptr, 0, &a), S_OK); DA(XAsyncGetStatus(&a, true), S_OK);
    DA(XGameSaveReadBlobDataResult(&a, t - 1, b, &n), E_GS_PROVIDED_BUFFER_TOO_SMALL);
    free(b); quais[0] = "outro";
    a = {}; a.queue = fila; DA(XGameSaveReadBlobDataAsync(c, quais, 1, &a), S_OK); DA(XAsyncGetStatus(&a, true), E_GS_BLOB_NOT_FOUND);
    XGameSaveCloseContainer(c);

    a = {}; a.queue = fila; DA(XGameSaveDeleteContainerAsync(p, "R3", &a), S_OK); DA(XAsyncGetStatus(&a, true), S_OK); DA(XGameSaveDeleteContainerResult(&a), S_OK);
    int64_t resta; a = {}; a.queue = fila; DA(XGameSaveGetRemainingQuotaAsync(p, &a), S_OK); DA(XAsyncGetStatus(&a, true), S_OK);
    DA(XGameSaveGetRemainingQuotaResult(&a, &resta), S_OK); int64_t outra; DA(XGameSaveGetRemainingQuota(p, &outra), S_OK); CONFERE(resta == outra);
    XGameSaveCloseProvider(p);
    DA(XTaskQueueTerminate(fila, true, nullptr, nullptr), S_OK); XTaskQueueCloseHandle(fila);
    puts("assincrono OK");
}

// O caminho de um programa de verdade: entra o perfil, abre o espaço dele, grava, e o outro perfil não vê.
static void com_usuario(const char* pasta) {
    DA(fruki_salvos_configurar(pasta, fruki_usuario_numero, nullptr), S_OK);
    XTaskQueueHandle fila; DA(XTaskQueueCreate(XTaskQueueDispatchMode::ThreadPool, XTaskQueueDispatchMode::ThreadPool, &fila), S_OK);
    XUserHandle us[2]; XGameSaveProviderHandle p;
    for (uint64_t k : {0, 1, 0}) { // o primeiro volta
        DA(fruki_usuario_entrar(100 + k, k ? "Segundo" : "Primeiro"), S_OK);
        XAsyncBlock a{}; a.queue = fila; DA(XUserAddAsync(XUserAddOptions::AddDefaultUserSilently, &a), S_OK); DA(XAsyncGetStatus(&a, true), S_OK); DA(XUserAddResult(&a, &us[k]), S_OK);
        DA(XGameSaveInitializeProvider(us[k], SCID, false, &p), S_OK);
        static int volta = 0;
        CONFERE(contar(p, nullptr) == (volta++ == 2 ? 1 : 0));
        XGameSaveContainerHandle c; XGameSaveUpdateHandle u;
        DA(XGameSaveCreateContainer(p, "Dele", &c), S_OK); DA(XGameSaveCreateUpdate(c, "x", &u), S_OK); DA(XGameSaveSubmitBlobWrite(u, "a", (const uint8_t*)"abc", 3), S_OK); DA(XGameSaveSubmitUpdate(u), S_OK);
        XGameSaveCloseUpdate(u); XGameSaveCloseContainer(c); XGameSaveCloseProvider(p);
        fruki_usuario_sair();
        DA(XGameSaveInitializeProvider(us[k], SCID, false, &p), E_GS_NO_ACCESS); // saiu
        XUserCloseHandle(us[k]);
    }
    XTaskQueueCloseHandle(fila);
    puts("com usuario OK");
}

int main(int n, char** v) {
    setvbuf(stdout, nullptr, _IONBF, 0);
    if (n < 2) return 2;
    if (n == 2) {
        // Tudo sob o `base`: cada alça criada é fechada, e só as inválidas são erro.
        static std::atomic<int> abertas{0}, criadas{0}, invalidas{0};
        fruki_salvos_observar(fruki_base_alca, fruki_base_erro);
        DA(XGameRuntimeInitialize(), S_OK);
        XSystemHandleTrack([](XSystemHandle a, XSystemHandleType t, XSystemHandleCallbackReason r, void*) {
            CONFERE(a && (t == User || t == GameSaveProvider || t == GameSaveContainer || t == GameSaveUpdate) && XSystemIsHandleValid(a) == (r == Created));
            abertas += r == Created ? 1 : -1; criadas += r == Created;
        }, nullptr);
        XErrorSetCallback([](HRESULT hr, const char*, void*) { CONFERE(hr == E_GAMERUNTIME_INVALID_HANDLE); invalidas++; return true; }, nullptr);
        sincrono(v[1]); assincrono(); com_usuario(v[1]);
        printf("%d alcas, %d ficaram abertas, %d invalidas\n", criadas.load(), abertas.load(), invalidas.load());
        CONFERE(criadas > 20 && abertas == 0 && invalidas > 0);
        XGameRuntimeUninitialize(); DA(XGameRuntimeInitialize(), S_OK);
        puts("FRUKI_SALVOS_OK");
        return 0;
    }
    XGameSaveProviderHandle p; DA(fruki_salvos_configurar(v[1], quem, nullptr), S_OK); DA(XGameSaveInitializeProvider(U1, SCID, false, &p), S_OK);
    auto d = ler(p, "Q"); long g = d.empty() ? 0 : atol(d[0].second.c_str());
    if (!strcmp(v[2], "gravar")) for (;;) {
        std::string s = std::to_string(++g); s.resize(20000 + g % 7 * 9000, '.');
        gravar(p, "Q", s.substr(0, 9).c_str(), {{"a", s}, {"b", s}, {"c", s}}); printf("%ld\n", g);
    }
    for (auto& x : d) CONFERE(x.second == d[0].second && x.second.size() == size_t(20000 + g % 7 * 9000));
    CONFERE(d.size() == (g ? 3u : 0u) && g >= atol(v[3])); printf("geracao %ld inteira, confirmada %s\n", g, v[3]); return 0;
}
