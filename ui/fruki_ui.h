// XGameUi: mensagem, erro e pedido de texto, mostrados por quem hospeda. Escrito a partir das folhas de docs.xbox.com;
// não é o cabeçalho do GDK.
#pragma once
#include <stdint.h>
#include <httpClient/pal.h> // libHttpClient, MIT, como os de baixo
#include <XAsync.h>
#include <XTaskQueue.h>

typedef struct XUser* XUserHandle;
typedef struct XGameUiCallbackObject* XGameUiCallbackHandle;

enum class XGameUiMessageDialogButton : uint32_t { First = 0, Second = 1, Third = 2 };
enum class XGameUiTextEntryInputScope : uint32_t {
    Default = 0, Url = 1, EmailSmtpAddress = 5, Number = 29, Password = 31, TelephoneNumber = 32, Alphanumeric = 40,
    Search = 50, ChatWithoutEmoji = 68,
};

struct XGameUiPlayerPickerInfo {
    XUserHandle requestingUser;
    const char* promptText;
    uint32_t selectFromPlayersCount;
    const uint64_t* selectFromPlayers;
    uint32_t preSelectedPlayersCount;
    const uint64_t* preSelectedPlayers;
    uint32_t minSelectionCount;
    uint32_t maxSelectionCount;
};

extern "C" {
typedef void CALLBACK XGameUiShowPlayerProfileCardUiCallback(XGameUiCallbackHandle callbackHandle, XTaskQueueHandle queue, XUserHandle requestingUser, uint64_t targetPlayer, void* context);
typedef void CALLBACK XGameUiShowPlayerPickerUiCallback(XGameUiCallbackHandle callbackHandle, XTaskQueueHandle queue, XGameUiPlayerPickerInfo* info, void* context);
typedef void CALLBACK XGameUiShowSendGameInviteUiCallback(XGameUiCallbackHandle callbackHandle, XTaskQueueHandle queue, XUserHandle requestingUser, const char* sessionConfigurationId, const char* sessionTemplateName, const char* sessionId, const char* invitationText, const char* customActivationContext, void* context);
typedef void CALLBACK XGameUiShowAchievementsUiCallback(XGameUiCallbackHandle callbackHandle, XTaskQueueHandle queue, XUserHandle requestingUser, uint32_t titleId, void* context);
typedef void CALLBACK XGameUiShowMultiplayerActivityGameInviteUiCallback(XGameUiCallbackHandle callbackHandle, XTaskQueueHandle queue, XUserHandle requestingUser, void* context);
typedef void CALLBACK XGameUiShowMessageDialogUiCallback(XGameUiCallbackHandle callbackHandle, XTaskQueueHandle queue, const char* titleText, const char* contentText, const char* firstButtonText, const char* secondButtonText, const char* thirdButtonText, XGameUiMessageDialogButton defaultButton, XGameUiMessageDialogButton cancelButton, void* context);
typedef void CALLBACK XGameUiShowErrorDialogUiCallback(XGameUiCallbackHandle callbackHandle, XTaskQueueHandle queue, HRESULT errorCode, const char* serviceContext, void* context);
typedef void CALLBACK XGameUiShowTextEntryUiCallback(XGameUiCallbackHandle callbackHandle, XTaskQueueHandle queue, const char* titleText, const char* descriptionText, const char* defaultText, XGameUiTextEntryInputScope inputScope, uint32_t maxTextLength, void* context);
}

// A Fruki só chama os três últimos: os outros falam de contas Xbox, e ela não tem nenhuma.
struct XGameUiUiCallbacks {
    void* context;
    XGameUiShowPlayerProfileCardUiCallback* showPlayerProfileCardCallback;
    XGameUiShowPlayerPickerUiCallback* showPlayerPickerCallback;
    XGameUiShowSendGameInviteUiCallback* showSendGameInviteCallback;
    XGameUiShowAchievementsUiCallback* showAchievementsCallback;
    XGameUiShowMultiplayerActivityGameInviteUiCallback* showMultiplayerActivityGameInviteCallback;
    XGameUiShowMessageDialogUiCallback* showMessageDialogCallback;
    XGameUiShowErrorDialogUiCallback* showErrorDialogCallback;
    XGameUiShowTextEntryUiCallback* showTextEntryCallback;
};
static_assert(sizeof(XGameUiUiCallbacks) == 72 && sizeof(XGameUiPlayerPickerInfo) == 56, "a disposição das folhas");

extern "C" {
// Nossas, para o anfitrião.

// As telas do anfitrião fazem o papel das "do sistema". Cada uma é chamada na fila do programa: guarda o que precisa
// (os textos só valem até ela voltar), devolve logo, e responde quando o usuário decidir, de qualquer thread, por
// XGameUiSet…UiResponse. Nulo tira todas.
void fruki_ui_configurar(const XGameUiUiCallbacks* telas) noexcept;
// Falso quando já acabou, respondido ou cancelado pelo programa: a tela confere a cada quadro e fecha.
bool fruki_ui_aberto(XGameUiCallbackHandle alca) noexcept;
// O usuário fechou sem responder, ou o anfitrião vai sair: o programa recebe E_ABORT. Falso se já tinha acabado.
bool fruki_ui_desistir(XGameUiCallbackHandle alca) noexcept;
// Cancela somente pedidos que escolheram as telas do anfitrião desta geração (inclusive antes de DoWork).
// O host primeiro retira seus callbacks; nunca usa um contexto de programa.
void fruki_ui_desistir_anfitriao(void* contexto) noexcept;

HRESULT XGameUiSetUiCallbacks(const XGameUiUiCallbacks* callbacks, bool useSystemUiIfAvailable) noexcept;
HRESULT XGameUiSetMessageDialogUiResponse(XGameUiCallbackHandle callbackHandle, XGameUiMessageDialogButton response) noexcept;
HRESULT XGameUiSetErrorDialogUiResponse(XGameUiCallbackHandle callbackHandle) noexcept;
HRESULT XGameUiSetTextEntryUiResponse(XGameUiCallbackHandle callbackHandle, const char* response) noexcept;

HRESULT XGameUiShowMessageDialogAsync(XAsyncBlock* async, const char* titleText, const char* contentText, const char* firstButtonText, const char* secondButtonText, const char* thirdButtonText, XGameUiMessageDialogButton defaultButton, XGameUiMessageDialogButton cancelButton) noexcept;
HRESULT XGameUiShowMessageDialogResult(XAsyncBlock* async, XGameUiMessageDialogButton* resultButton) noexcept;
HRESULT XGameUiShowErrorDialogAsync(XAsyncBlock* async, HRESULT errorCode, const char* context) noexcept;
HRESULT XGameUiShowErrorDialogResult(XAsyncBlock* async) noexcept;
HRESULT XGameUiShowTextEntryAsync(XAsyncBlock* async, const char* titleText, const char* descriptionText, const char* defaultText, XGameUiTextEntryInputScope inputScope, uint32_t maxTextLength) noexcept;
HRESULT XGameUiShowTextEntryResultSize(XAsyncBlock* async, uint32_t* resultTextBufferSize) noexcept;
HRESULT XGameUiShowTextEntryResult(XAsyncBlock* async, uint32_t resultTextBufferSize, char* resultTextBuffer, uint32_t* resultTextBufferUsed) noexcept;
}
