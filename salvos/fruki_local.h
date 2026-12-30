// XPersistentLocalStorage por cima de uma pasta nossa. Escrito a partir das folhas de docs.xbox.com; não é o cabeçalho do GDK.
#pragma once
#include <stddef.h>
#include <stdint.h>
#include <httpClient/pal.h> // libHttpClient, MIT, como o de baixo
#include <XAsync.h>

typedef struct XPackageMount* XPackageMountHandle;

typedef struct XPersistentLocalStorageSpaceInfo {
    uint64_t availableFreeBytes;
    uint64_t totalFreeBytes;
    uint64_t usedBytes;
    uint64_t totalBytes;
} XPersistentLocalStorageSpaceInfo;
static_assert(sizeof(XPersistentLocalStorageSpaceInfo) == 32, "quatro números de 64 bits");

extern "C" {
// Nossas, para o anfitrião, antes de o programa rodar.

// `pasta`: caminho inteiro, UTF-8, só deste programa; é criada. `sizeMB` e `growableToMB`: o que o programa declarou em
// PersistentLocalStorage no MicrosoftGame.config, com 0 no que não declarou.
HRESULT fruki_local_configurar(const char* pasta, uint32_t sizeMB, uint32_t growableToMB) noexcept;

// `perguntar` pede ao usuário que libere espaço e volta sem esperar. A resposta vem por fruki_local_respondeu, de qualquer
// thread, até de dentro de `perguntar`. Sem isto não há a quem perguntar, e todo pedido acaba em E_ABORT.
typedef void CALLBACK FrukiLocalPerguntar(uint64_t pedido, uint64_t bytes, void* contexto);
void fruki_local_ao_faltar(FrukiLocalPerguntar* perguntar, void* contexto) noexcept;
// `tentou`: o usuário foi liberar espaço. Devolve falso se o pedido já acabou, respondido ou cancelado.
bool fruki_local_respondeu(uint64_t pedido, bool tentou) noexcept;

HRESULT XPersistentLocalStorageGetPathSize(size_t* pathSize) noexcept;
HRESULT XPersistentLocalStorageGetPath(size_t pathSize, char* path, size_t* pathUsed) noexcept;
HRESULT XPersistentLocalStorageGetSpaceInfo(XPersistentLocalStorageSpaceInfo* info) noexcept;
HRESULT XPersistentLocalStoragePromptUserForSpaceAsync(uint64_t requestedBytes, XAsyncBlock* asyncBlock) noexcept;
HRESULT XPersistentLocalStoragePromptUserForSpaceResult(XAsyncBlock* asyncBlock) noexcept;
HRESULT XPersistentLocalStorageMountForPackage(const char* packageIdentifier, XPackageMountHandle* mountHandle) noexcept;
}
