// XGameSave por cima de uma pasta nossa. Escrito a partir das folhas de docs.xbox.com; não é o XGameSave.h do GDK.
#pragma once
#include <stddef.h>
#include <stdint.h>
#include <time.h>
#include <httpClient/pal.h> // libHttpClient, MIT, como o de baixo
#include <XAsync.h>

typedef struct XUser* XUserHandle;
typedef struct XGameSaveProvider* XGameSaveProviderHandle;
typedef struct XGameSaveContainer* XGameSaveContainerHandle;
typedef struct XGameSaveUpdate* XGameSaveUpdateHandle;

struct XGameSaveBlobInfo { const char* name; uint32_t size; };
struct XGameSaveBlob { XGameSaveBlobInfo info; uint8_t* data; };
struct XGameSaveContainerInfo {
    const char* name;
    const char* displayName;
    uint32_t blobCount;
    uint64_t totalSize;
    time_t lastModifiedTime;
    bool needsSync;
};
static_assert(sizeof(void*) == 8 && sizeof(time_t) == 8, "só 64 bits");
static_assert(sizeof(XGameSaveBlob) == 24 && sizeof(XGameSaveContainerInfo) == 48, "a mesma disposição do lado Rust");

#define E_GS_INVALID_CONTAINER_NAME ((HRESULT)0x80830001)
#define E_GS_NO_ACCESS ((HRESULT)0x80830002)
#define E_GS_OUT_OF_LOCAL_STORAGE ((HRESULT)0x80830003)
#define E_GS_UPDATE_TOO_BIG ((HRESULT)0x80830005)
#define E_GS_QUOTA_EXCEEDED ((HRESULT)0x80830006)
#define E_GS_PROVIDED_BUFFER_TOO_SMALL ((HRESULT)0x80830007)
#define E_GS_BLOB_NOT_FOUND ((HRESULT)0x80830008)
#define E_GS_HANDLE_EXPIRED ((HRESULT)0x8083000D)

extern "C" {
typedef bool CALLBACK XGameSaveContainerInfoCallback(const XGameSaveContainerInfo* info, void* context);
typedef bool CALLBACK XGameSaveBlobInfoCallback(const XGameSaveBlobInfo* info, void* context);

// Nossas, para o anfitrião. `quem` devolve 0 para um usuário que não conhece.
HRESULT fruki_salvos_configurar(const char* raiz, uint64_t (*quem)(XUserHandle, void*), void* contexto) noexcept;
// Alças criadas e fechadas, e alça inválida: para o `base`, fruki_salvos_observar(fruki_base_alca, fruki_base_erro).
void fruki_salvos_observar(void (*ao_mudar)(void* alca, uint32_t tipo, uint32_t motivo), void (*ao_errar)(HRESULT erro, const char* mensagem)) noexcept;
HRESULT fruki_salvos_tamanho(XGameSaveContainerHandle container, const char** blobNames, uint32_t* countOfBlobs, size_t* blobsSize) noexcept;

HRESULT XGameSaveInitializeProvider(XUserHandle requestingUser, const char* configurationId, bool syncOnDemand, XGameSaveProviderHandle* provider) noexcept;
HRESULT XGameSaveInitializeProviderAsync(XUserHandle requestingUser, const char* configurationId, bool syncOnDemand, XAsyncBlock* async) noexcept;
HRESULT XGameSaveInitializeProviderResult(XAsyncBlock* async, XGameSaveProviderHandle* provider) noexcept;
void XGameSaveCloseProvider(XGameSaveProviderHandle provider) noexcept;
HRESULT XGameSaveGetRemainingQuota(XGameSaveProviderHandle provider, int64_t* remainingQuota) noexcept;
HRESULT XGameSaveGetRemainingQuotaAsync(XGameSaveProviderHandle provider, XAsyncBlock* async) noexcept;
HRESULT XGameSaveGetRemainingQuotaResult(XAsyncBlock* async, int64_t* remainingQuota) noexcept;
HRESULT XGameSaveDeleteContainer(XGameSaveProviderHandle provider, const char* containerName) noexcept;
HRESULT XGameSaveDeleteContainerAsync(XGameSaveProviderHandle provider, const char* containerName, XAsyncBlock* async) noexcept;
HRESULT XGameSaveDeleteContainerResult(XAsyncBlock* async) noexcept;
HRESULT XGameSaveGetContainerInfo(XGameSaveProviderHandle provider, const char* containerName, void* context, XGameSaveContainerInfoCallback* callback) noexcept;
HRESULT XGameSaveEnumerateContainerInfo(XGameSaveProviderHandle provider, void* context, XGameSaveContainerInfoCallback* callback) noexcept;
HRESULT XGameSaveEnumerateContainerInfoByName(XGameSaveProviderHandle provider, const char* containerNamePrefix, void* context, XGameSaveContainerInfoCallback* callback) noexcept;
HRESULT XGameSaveCreateContainer(XGameSaveProviderHandle provider, const char* containerName, XGameSaveContainerHandle* containerContext) noexcept;
void XGameSaveCloseContainer(XGameSaveContainerHandle context) noexcept;
HRESULT XGameSaveEnumerateBlobInfo(XGameSaveContainerHandle container, void* context, XGameSaveBlobInfoCallback* callback) noexcept;
HRESULT XGameSaveEnumerateBlobInfoByName(XGameSaveContainerHandle container, const char* blobNamePrefix, void* context, XGameSaveBlobInfoCallback* callback) noexcept;
HRESULT XGameSaveReadBlobData(XGameSaveContainerHandle container, const char** blobNames, uint32_t* countOfBlobs, size_t blobsSize, XGameSaveBlob* blobData) noexcept;
HRESULT XGameSaveReadBlobDataAsync(XGameSaveContainerHandle container, const char** blobNames, uint32_t countOfBlobs, XAsyncBlock* async) noexcept;
HRESULT XGameSaveReadBlobDataResult(XAsyncBlock* async, size_t blobsSize, XGameSaveBlob* blobData, uint32_t* countOfBlobs) noexcept;
HRESULT XGameSaveCreateUpdate(XGameSaveContainerHandle container, const char* containerDisplayName, XGameSaveUpdateHandle* updateContext) noexcept;
void XGameSaveCloseUpdate(XGameSaveUpdateHandle context) noexcept;
HRESULT XGameSaveSubmitBlobWrite(XGameSaveUpdateHandle updateContext, const char* blobName, const uint8_t* data, size_t byteCount) noexcept;
HRESULT XGameSaveSubmitBlobDelete(XGameSaveUpdateHandle updateContext, const char* blobName) noexcept;
HRESULT XGameSaveSubmitUpdate(XGameSaveUpdateHandle updateContext) noexcept;
HRESULT XGameSaveSubmitUpdateAsync(XGameSaveUpdateHandle updateContext, XAsyncBlock* async) noexcept;
HRESULT XGameSaveSubmitUpdateResult(XAsyncBlock* async) noexcept;
}
