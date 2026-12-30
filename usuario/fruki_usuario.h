// O núcleo local da XUser: um perfil desta máquina, sem conta Xbox. Escrito a partir das folhas de docs.xbox.com; não é
// o cabeçalho do GDK.
#pragma once
#include <stddef.h>
#include <stdint.h>
#include <httpClient/pal.h> // libHttpClient, MIT, como os de baixo
#include <XAsync.h>
#include <XTaskQueue.h>

#define E_GAMEUSER_RESOLVE_USER_ISSUE_REQUIRED ((HRESULT)0x89245102)
#define E_GAMEUSER_DEFERRAL_NOT_AVAILABLE ((HRESULT)0x89245103)
#define E_GAMEUSER_USER_NOT_FOUND ((HRESULT)0x89245104)
#define E_GAMEUSER_NO_DEFAULT_USER ((HRESULT)0x89245106)

typedef struct XUser* XUserHandle;
typedef struct XUserSignOutDeferral* XUserSignOutDeferralHandle;
typedef struct XUserLocalId { uint64_t value; } XUserLocalId;

enum class XUserAddOptions : uint32_t { None = 0, AddDefaultUserSilently = 1, AllowGuests = 2, AddDefaultUserAllowingUI = 4 };
inline XUserAddOptions operator|(XUserAddOptions a, XUserAddOptions b) { return XUserAddOptions(uint32_t(a) | uint32_t(b)); }
enum class XUserState : uint32_t { SignedIn = 0, SigningOut = 1, SignedOut = 2 };
enum class XUserChangeEvent : uint32_t { SignedInAgain = 0, SigningOut = 1, SignedOut = 2, Gamertag = 3, GamerPicture = 4, Privileges = 5 };
enum class XUserGamertagComponent : uint32_t { Classic = 0, Modern = 1, ModernSuffix = 2, UniqueModern = 3 };
enum class XUserAgeGroup : uint32_t { Unknown = 0, Child = 1, Teen = 2, Adult = 3 };
enum class XUserPrivilegeOptions : uint32_t { None = 0, AllUsers = 1 };
enum class XUserPrivilege : uint32_t {
    CrossPlay = 185, Clubs = 188, Sessions = 189, Broadcast = 190, ManageProfilePrivacy = 196, GameDvr = 198,
    MultiplayerParties = 203, CloudManageSession = 207, CloudJoinSession = 208, CloudSavedGames = 209,
    SocialNetworkSharing = 220, UserGeneratedContent = 247, Communications = 252, Multiplayer = 254, AddFriends = 255,
};
enum class XUserPrivilegeDenyReason : uint32_t { None = 0, PurchaseRequired = 1, Restricted = 2, Banned = 3, Unknown = 0xFFFFFFFF };

extern "C" {
typedef void CALLBACK XUserChangeEventCallback(void* context, XUserLocalId userLocalId, XUserChangeEvent event);

// Nossas, para o anfitrião.

// Quem está jogando. `numero`: do perfil, o mesmo em todas as sessões, e nunca 0. `nome`: de 1 a 15 letras, números ou
// espaços, sem acento, que é o que cabe num gamertag clássico. Chamar outra vez troca o nome ou o perfil; quem estava sai.
HRESULT fruki_usuario_entrar(uint64_t numero, const char* nome) noexcept;
void fruki_usuario_sair() noexcept;
// O número do perfil de uma alça, ou 0 se ele saiu ou a alça não existe. Tem a forma que fruki_salvos_configurar pede.
uint64_t fruki_usuario_numero(XUserHandle user, void*) noexcept;

HRESULT XUserAddAsync(XUserAddOptions options, XAsyncBlock* async) noexcept;
HRESULT XUserAddResult(XAsyncBlock* async, XUserHandle* newUser) noexcept;
HRESULT XUserDuplicateHandle(XUserHandle handle, XUserHandle* duplicatedHandle) noexcept;
void XUserCloseHandle(XUserHandle user) noexcept;
int32_t XUserCompare(XUserHandle user1, XUserHandle user2) noexcept;
HRESULT XUserFindUserById(uint64_t userId, XUserHandle* handle) noexcept;
HRESULT XUserFindUserByLocalId(XUserLocalId userLocalId, XUserHandle* handle) noexcept;

HRESULT XUserGetMaxUsers(uint32_t* maxUsers) noexcept;
HRESULT XUserGetId(XUserHandle user, uint64_t* userId) noexcept;
HRESULT XUserGetLocalId(XUserHandle user, XUserLocalId* userLocalId) noexcept;
HRESULT XUserGetState(XUserHandle user, XUserState* state) noexcept;
HRESULT XUserGetIsGuest(XUserHandle user, bool* isGuest) noexcept;
HRESULT XUserGetAgeGroup(XUserHandle user, XUserAgeGroup* ageGroup) noexcept;
HRESULT XUserGetGamertag(XUserHandle user, XUserGamertagComponent gamertagComponent, size_t gamertagSize, char* gamertag, size_t* gamertagUsed) noexcept;
HRESULT XUserCheckPrivilege(XUserHandle user, XUserPrivilegeOptions options, XUserPrivilege privilege, bool* hasPrivilege, XUserPrivilegeDenyReason* reason) noexcept;

HRESULT XUserRegisterForChangeEvent(XTaskQueueHandle queue, void* context, XUserChangeEventCallback* callback, XTaskQueueRegistrationToken* token) noexcept;
bool XUserUnregisterForChangeEvent(XTaskQueueRegistrationToken token, bool wait) noexcept;
bool XUserIsSignOutPresent() noexcept;
HRESULT XUserGetSignOutDeferral(XUserSignOutDeferralHandle* deferral) noexcept;
}
