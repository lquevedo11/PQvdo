// prova-local <pasta vazia, caminho inteiro>: o cabeçalho e o pedido de espaço. A conta é provada no cargo test.
#include "fruki_local.h"
#include <atomic>
#include <chrono>
#include <stdio.h>
#include <stdlib.h>
#include <string>
#include <thread>

#define CERTO(c) do { if (!(c)) { printf("FALHOU linha %d: %s\n", __LINE__, #c); exit(1); } } while (0)
#define DA(e, v) do { HRESULT h_ = (e); if (h_ != (HRESULT)(v)) { printf("FALHOU linha %d: %s deu %08X\n", __LINE__, #e, (unsigned)h_); exit(1); } } while (0)

static std::atomic<uint64_t> numero{0}, pedido_de{0};
static int resposta = -1; // -1: responde-se depois
static void CALLBACK perguntar(uint64_t n, uint64_t bytes, void* contexto) {
    CERTO(contexto == &resposta);
    pedido_de = bytes;
    if (resposta >= 0) CERTO(fruki_local_respondeu(n, resposta != 0));
    numero = n;
}
static std::atomic<int> avisos{0};
static void CALLBACK aviso(XAsyncBlock*) { avisos++; }
static HRESULT esperar(XAsyncBlock& b) {
    const HRESULT hr = XAsyncGetStatus(&b, true);
    DA(XPersistentLocalStoragePromptUserForSpaceResult(&b), hr);
    return hr;
}

int main(int n, char** v) {
    if (n < 2) return 2;
    const std::string nome = v[1];
    size_t tam = 9, usado = 9;
    char letras[4096];
    DA(XPersistentLocalStorageGetPathSize(&tam), 0x80070003); CERTO(tam == 0);
    DA(XPersistentLocalStorageGetPath(sizeof letras, letras, &usado), 0x80070003); CERTO(usado == 0 && !*letras);

    // o caminho, como no exemplo da folha
    DA(fruki_local_configurar(nullptr, 10, 0), E_INVALIDARG);
    DA(fruki_local_configurar(v[1], 10, 20), S_OK);
    DA(XPersistentLocalStorageGetPathSize(&tam), S_OK); CERTO(tam == nome.size() + 1);
    DA(XPersistentLocalStorageGetPath(tam - 1, letras, &usado), E_FAIL); CERTO(usado == 0 && !*letras);
    letras[tam] = '#';
    DA(XPersistentLocalStorageGetPath(tam, letras, &usado), S_OK); CERTO(usado == tam && letras == nome && letras[tam] == '#');
    DA(XPersistentLocalStorageGetPath(sizeof letras, letras, nullptr), S_OK);
    DA(XPersistentLocalStorageGetPath(0, letras, &usado), E_FAIL); CERTO(*letras);
    DA(XPersistentLocalStorageGetPath(0, nullptr, &usado), E_INVALIDARG);
    DA(XPersistentLocalStorageGetPathSize(nullptr), E_INVALIDARG);
    DA(XPersistentLocalStorageGetSpaceInfo(nullptr), E_INVALIDARG);
    XPersistentLocalStorageSpaceInfo e{};
    DA(XPersistentLocalStorageGetSpaceInfo(&e), S_OK);
    CERTO(e.usedBytes == 0 && e.totalBytes == 20 << 20 && e.totalFreeBytes == 20 << 20 && e.availableFreeBytes == 20 << 20);

    // a pergunta
    { XAsyncBlock b{}; DA(XPersistentLocalStoragePromptUserForSpaceAsync(1, &b), S_OK); DA(esperar(b), E_ABORT); } // sem a quem perguntar
    fruki_local_ao_faltar(perguntar, &resposta);
    XTaskQueueHandle fila;
    DA(XTaskQueueCreate(XTaskQueueDispatchMode::ThreadPool, XTaskQueueDispatchMode::ThreadPool, &fila), S_OK);
    for (int r : {1, 0}) { // respondida na hora
        resposta = r;
        XAsyncBlock b{}; b.queue = fila; b.callback = aviso;
        DA(XPersistentLocalStoragePromptUserForSpaceAsync(77, &b), S_OK);
        DA(esperar(b), r ? S_OK : E_ABORT); CERTO(pedido_de == 77);
    }
    resposta = -1;
    { // depois, de outra thread; a segunda resposta não vale
        XAsyncBlock b{}; b.queue = fila; b.callback = aviso;
        DA(XPersistentLocalStoragePromptUserForSpaceAsync(5, &b), S_OK);
        DA(XAsyncGetStatus(&b, false), E_PENDING);
        DA(XPersistentLocalStoragePromptUserForSpaceResult(&b), E_PENDING);
        std::thread([] { std::this_thread::sleep_for(std::chrono::milliseconds(20)); CERTO(fruki_local_respondeu(numero, true)); }).join();
        DA(esperar(b), S_OK); CERTO(!fruki_local_respondeu(numero, true));
    }
    { // cancelada com a pergunta na tela
        XAsyncBlock b{}; b.queue = fila; b.callback = aviso;
        DA(XPersistentLocalStoragePromptUserForSpaceAsync(5, &b), S_OK);
        XAsyncCancel(&b);
        DA(esperar(b), E_ABORT); CERTO(!fruki_local_respondeu(numero, true));
    }
    for (int i = 0; i < 300; i++) { // resposta e cancelamento juntos: um só conclui
        XAsyncBlock b{}; b.queue = fila; b.callback = aviso;
        DA(XPersistentLocalStoragePromptUserForSpaceAsync(5, &b), S_OK);
        bool valeu = false;
        std::thread t([&] { valeu = fruki_local_respondeu(numero, true); });
        XAsyncCancel(&b);
        t.join();
        DA(esperar(b), valeu ? S_OK : E_ABORT);
    }
    XTaskQueueTerminate(fila, true, nullptr, nullptr);
    XTaskQueueCloseHandle(fila);
    CERTO(avisos == 304);
    CERTO(!fruki_local_respondeu(0, true));
    DA(XPersistentLocalStoragePromptUserForSpaceAsync(1, nullptr), E_INVALIDARG);
    DA(XPersistentLocalStoragePromptUserForSpaceResult(nullptr), E_INVALIDARG);

    // o de outro programa não existe
    auto* alca = reinterpret_cast<XPackageMountHandle>(&fila);
    DA(XPersistentLocalStorageMountForPackage("outro", &alca), 0x80070002); CERTO(!alca);
    DA(XPersistentLocalStorageMountForPackage(nullptr, &alca), E_INVALIDARG);
    puts("FRUKI_LOCAL_OK");
}
