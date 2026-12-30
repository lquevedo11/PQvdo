// O alicerce que um programa do GDK chama primeiro: XGameRuntimeInit, XGameRuntimeFeature, XError, XThread e XSystem.
// Escrito a partir das folhas de docs.xbox.com; não são os cabeçalhos do GDK.
#pragma once
#include <stddef.h>
#include <stdint.h>
#include <httpClient/pal.h> // libHttpClient, MIT: os tipos do Windows também fora dele

#define E_GAMERUNTIME_UNINITIALIZE_ACTIVEOBJECTS ((HRESULT)0x89240105)
#define E_GAMERUNTIME_OPTIONS_MISMATCH ((HRESULT)0x89240109)
#define E_GAMERUNTIME_INVALID_HANDLE ((HRESULT)0x8924010C)

enum class XGameRuntimeGameConfigSource : uint32_t { Default, Inline, File };
struct XGameRuntimeOptions {
    XGameRuntimeGameConfigSource gameConfigSource;
    const char* gameConfig;
};

enum class XGameRuntimeFeature : uint32_t {
    XAccessibility = 0, XAppCapture = 1, XAsync = 2, XAsyncProvider = 3, XDisplay = 4, XGame = 5, XGameInvite = 6,
    XGameSave = 7, XGameUI = 8, XLauncher = 9, XNetworking = 10, XPackage = 11, XPersistentLocalStorage = 12,
    XSpeechSynthesizer = 13, XStore = 14, XSystem = 15, XTaskQueue = 16, XThread = 17, XUser = 18, XError = 19,
    XGameEvent = 20, XGameStreaming = 21,
};

enum class XErrorOptions : uint32_t { None = 0, OutputDebugStringOnError = 1, DebugBreakOnError = 2, FailFastOnError = 4 };
inline XErrorOptions operator|(XErrorOptions a, XErrorOptions b) { return XErrorOptions(uint32_t(a) | uint32_t(b)); }

typedef struct XVersion {
    union {
        struct { uint16_t major, minor, build, revision; };
        uint64_t Value;
    };
} XVersion;
typedef struct XSystemAnalyticsInfo {
    XVersion osVersion;
    XVersion hostingOsVersion;
    char family[64];
    char form[64];
} XSystemAnalyticsInfo;
struct XSystemRuntimeInfo {
    XVersion runtimeVersion;
    XVersion availableVersion;
};
static_assert(sizeof(XVersion) == 8 && sizeof(XSystemAnalyticsInfo) == 144 && sizeof(XSystemRuntimeInfo) == 16, "a disposição das folhas");

enum class XSystemDeviceType : uint32_t {
    Unknown = 0, Pc = 1, XboxOne = 2, XboxOneS = 3, XboxOneX = 4, XboxOneXDevkit = 5,
    XboxScarlettLockhart = 6, XboxScarlettAnaconda = 7, XboxScarlettDevkit = 8,
};

typedef void* XSystemHandle;
enum XSystemHandleType {
    AppCaptureScreenshotStream = 0x00, DisplayTimeoutDeferral = 0x01, GameSaveContainer = 0x02, GameSaveProvider = 0x03,
    GameSaveUpdate = 0x04, PackageInstallationMonitor = 0x05, PackageMount = 0x06, SpeechSynthesizer = 0x07,
    SpeechSynthesizerStream = 0x08, StoreContext = 0x09, StoreLicense = 0x0a, StoreProductQuery = 0x0b, TaskQueue = 0x0c,
    User = 0x0d, UserSignOutDeferral = 0x0e, GameUiTextEntry = 0x0f,
};
enum XSystemHandleCallbackReason { Created = 0, Destroyed = 1 };

extern "C" {
typedef bool CALLBACK XErrorCallback(HRESULT hr, const char* msg, void* context);
typedef void(CALLBACK* XSystemHandleCallback)(XSystemHandle handle, XSystemHandleType type, XSystemHandleCallbackReason reason, void* context);

// Nossas, para os outros módulos da Fruki, de qualquer thread e sem trava deles na mão.
void fruki_base_oferecer(XGameRuntimeFeature feature) noexcept; // só o que está ligado e funciona
void fruki_base_alca(void* alca, uint32_t tipo, uint32_t motivo) noexcept;
void fruki_base_erro(HRESULT hr, const char* mensagem) noexcept;

HRESULT XGameRuntimeInitialize() noexcept;
HRESULT XGameRuntimeInitializeWithOptions(const XGameRuntimeOptions* options) noexcept;
void XGameRuntimeUninitialize() noexcept;
bool XGameRuntimeIsFeatureAvailable(XGameRuntimeFeature feature) noexcept;

extern volatile bool XErrorDisableDebugBreak;
void XErrorSetCallback(XErrorCallback* callback, void* context) noexcept;
void XErrorSetOptions(XErrorOptions optionsDebuggerPresent, XErrorOptions optionsDebuggerNotPresent) noexcept;

HRESULT XThreadSetTimeSensitive(bool isTimeSensitiveThread) noexcept;
bool XThreadIsTimeSensitive() noexcept;
void XThreadAssertNotTimeSensitive() noexcept;

XSystemDeviceType XSystemGetDeviceType() noexcept;
XSystemAnalyticsInfo XSystemGetAnalyticsInfo() noexcept;
XSystemRuntimeInfo XSystemGetRuntimeInfo() noexcept;
HRESULT XSystemGetConsoleId(size_t consoleIdSize, char* consoleId, size_t* consoleIdUsed) noexcept;
HRESULT XSystemGetAppSpecificDeviceId(size_t appSpecificDeviceIdSize, char* appSpecificDeviceId, size_t* appSpecificDeviceIdUsed) noexcept;
HRESULT XSystemGetXboxLiveSandboxId(size_t sandboxIdSize, char* sandboxId, size_t* sandboxIdUsed) noexcept;
void XSystemAllowFullDownloadBandwidth(bool enable) noexcept;
HRESULT XSystemHandleTrack(XSystemHandleCallback callback, void* context) noexcept;
bool XSystemIsHandleValid(XSystemHandle handle) noexcept;
}
