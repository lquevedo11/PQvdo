#include "fruki_base.h"
#include <mutex>
#include <set>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#ifdef _WIN32
#include <intrin.h>
#endif

volatile bool XErrorDisableDebugBreak = false;

namespace {
constexpr uint32_t bit(XGameRuntimeFeature f) { return uint32_t(f) < 32 ? 1u << uint32_t(f) : 0; }

std::mutex trava; // nunca presa durante um retorno ao programa
bool iniciada = false;
HRESULT morta = S_OK; // sair com alças abertas é definitivo
uint32_t oferecidos = bit(XGameRuntimeFeature::XError) | bit(XGameRuntimeFeature::XThread) | bit(XGameRuntimeFeature::XSystem);
std::set<void*> alcas;
XSystemHandleCallback ao_mudar = nullptr;
void* de_ao_mudar = nullptr;
XErrorCallback* ao_errar = nullptr;
void* de_ao_errar = nullptr;
XErrorOptions com_depurador = XErrorOptions::OutputDebugStringOnError, sem_depurador = XErrorOptions::None;
thread_local bool sensivel = false;

bool tem(XErrorOptions o, XErrorOptions qual) { return (uint32_t(o) & uint32_t(qual)) != 0; }

#ifdef _WIN32
bool depurador() { return IsDebuggerPresent() != 0; }
void dizer(const char* t) { OutputDebugStringA(t); }
void parar() { DebugBreak(); }
[[noreturn]] void morrer() { __fastfail(FAST_FAIL_FATAL_APP_EXIT); }
unsigned long thread_atual() { return GetCurrentThreadId(); }
#else // só para as provas
bool depurador() { return false; }
void dizer(const char*) {}
void parar() {}
[[noreturn]] void morrer() { abort(); }
unsigned long thread_atual() { return 0; }
#endif

HRESULT entregar(const char* texto, size_t tamanho, char* saida, size_t* usados) {
    if (usados) *usados = 0;
    if (!saida) return E_INVALIDARG;
    const size_t n = strlen(texto) + 1;
    if (tamanho < n) return static_cast<HRESULT>(0x8007007A); // ERROR_INSUFFICIENT_BUFFER
    memcpy(saida, texto, n);
    if (usados) *usados = n;
    return S_OK;
}
} // namespace

void fruki_base_oferecer(XGameRuntimeFeature feature) noexcept {
    std::lock_guard<std::mutex> g(trava);
    oferecidos |= bit(feature);
}

void fruki_base_alca(void* alca, uint32_t tipo, uint32_t motivo) noexcept {
    XSystemHandleCallback chamar;
    void* contexto;
    {
        std::lock_guard<std::mutex> g(trava);
        if (motivo == Created) alcas.insert(alca); else alcas.erase(alca);
        chamar = ao_mudar;
        contexto = de_ao_mudar;
    }
    if (chamar) chamar(alca, XSystemHandleType(tipo), XSystemHandleCallbackReason(motivo), contexto);
}

void fruki_base_erro(HRESULT hr, const char* mensagem) noexcept {
    XErrorCallback* chamar;
    void* contexto;
    {
        std::lock_guard<std::mutex> g(trava);
        chamar = ao_errar;
        contexto = de_ao_errar;
    }
    if (chamar && !chamar(hr, mensagem, contexto)) return;
    const bool ha = depurador();
    XErrorOptions o;
    { // o retorno pode ter mudado as opções
        std::lock_guard<std::mutex> g(trava);
        o = ha ? com_depurador : sem_depurador;
    }
    if (ha && tem(o, XErrorOptions::OutputDebugStringOnError | XErrorOptions::DebugBreakOnError)) {
        char t[512];
        snprintf(t, sizeof(t), "XError 0x%08X, thread %lu: %s\n", unsigned(hr), thread_atual(), mensagem);
        dizer(t);
    }
    // Sem depurador não há onde parar: a exceção derrubaria o programa, e para isso existe FailFastOnError.
    if (ha && tem(o, XErrorOptions::DebugBreakOnError) && !XErrorDisableDebugBreak) parar();
    if (tem(o, XErrorOptions::FailFastOnError)) morrer();
}

HRESULT XGameRuntimeInitialize() noexcept {
    std::lock_guard<std::mutex> g(trava);
    if (SUCCEEDED(morta)) iniciada = true;
    return morta;
}

HRESULT XGameRuntimeInitializeWithOptions(const XGameRuntimeOptions* options) noexcept {
    if (!options || options->gameConfigSource > XGameRuntimeGameConfigSource::File) return E_INVALIDARG;
    const bool padrao = options->gameConfigSource == XGameRuntimeGameConfigSource::Default;
    if (padrao != !options->gameConfig) return E_INVALIDARG;
    if (padrao) return XGameRuntimeInitialize();
    std::lock_guard<std::mutex> g(trava);
    if (FAILED(morta)) return morta;
    return iniciada ? E_GAMERUNTIME_OPTIONS_MISMATCH : E_NOTIMPL; // a Fruki não lê o MicrosoftGame.config
}

void XGameRuntimeUninitialize() noexcept {
    {
        std::lock_guard<std::mutex> g(trava);
        if (!iniciada) return;
        iniciada = false;
        if (alcas.empty()) return;
        morta = E_GAMERUNTIME_UNINITIALIZE_ACTIVEOBJECTS;
    }
    fruki_base_erro(E_GAMERUNTIME_UNINITIALIZE_ACTIVEOBJECTS, "XGameRuntimeUninitialize com alças abertas");
}

bool XGameRuntimeIsFeatureAvailable(XGameRuntimeFeature feature) noexcept {
    std::lock_guard<std::mutex> g(trava);
    return iniciada && (oferecidos & bit(feature));
}

void XErrorSetCallback(XErrorCallback* callback, void* context) noexcept {
    std::lock_guard<std::mutex> g(trava);
    ao_errar = callback;
    de_ao_errar = context;
}

void XErrorSetOptions(XErrorOptions optionsDebuggerPresent, XErrorOptions optionsDebuggerNotPresent) noexcept {
    std::lock_guard<std::mutex> g(trava);
    com_depurador = optionsDebuggerPresent;
    sem_depurador = optionsDebuggerNotPresent;
}

HRESULT XThreadSetTimeSensitive(bool isTimeSensitiveThread) noexcept {
    sensivel = isTimeSensitiveThread;
    return S_OK;
}

bool XThreadIsTimeSensitive() noexcept { return sensivel; }

void XThreadAssertNotTimeSensitive() noexcept {
    if (!sensivel || !depurador()) return;
    dizer("XThread: chamada que pode demorar numa thread marcada como sensível ao tempo\n");
    parar();
}

XSystemDeviceType XSystemGetDeviceType() noexcept { return XSystemDeviceType::Pc; }

XSystemAnalyticsInfo XSystemGetAnalyticsInfo() noexcept {
    XSystemAnalyticsInfo i{};
#ifdef _WIN32
    memcpy(i.family, "Windows", sizeof("Windows"));
    // GetVersionEx responde pelo manifesto do programa, e não pelo sistema.
    using Versao = LONG(WINAPI*)(OSVERSIONINFOW*);
    const HMODULE m = GetModuleHandleW(L"ntdll.dll");
    const auto versao = m ? reinterpret_cast<Versao>(reinterpret_cast<void*>(GetProcAddress(m, "RtlGetVersion"))) : nullptr;
    OSVERSIONINFOW v{};
    v.dwOSVersionInfoSize = sizeof(v);
    if (versao && versao(&v) == 0) {
        DWORD ubr = 0, n = sizeof(ubr);
        RegGetValueW(HKEY_LOCAL_MACHINE, L"SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion", L"UBR", RRF_RT_REG_DWORD, nullptr, &ubr, &n);
        i.osVersion.major = uint16_t(v.dwMajorVersion);
        i.osVersion.minor = uint16_t(v.dwMinorVersion);
        i.osVersion.build = uint16_t(v.dwBuildNumber);
        i.osVersion.revision = uint16_t(ubr);
        i.hostingOsVersion = i.osVersion;
    }
#endif
    return i;
}

// Zeros são o que a folha dá a quem não tem o serviço da Microsoft, e este não é ele.
XSystemRuntimeInfo XSystemGetRuntimeInfo() noexcept { return {}; }

// Os três textos são os que as folhas dão para um PC, ou para quando não há o que dizer. Nada identifica a máquina.
HRESULT XSystemGetConsoleId(size_t n, char* saida, size_t* usados) noexcept {
    return entregar("00000000.00000000.00000000.00000000.00", n, saida, usados);
}
HRESULT XSystemGetAppSpecificDeviceId(size_t n, char* saida, size_t* usados) noexcept {
    return entregar("00000000000000000000000000000000000000000000", n, saida, usados);
}
HRESULT XSystemGetXboxLiveSandboxId(size_t n, char* saida, size_t* usados) noexcept { return entregar("RETAIL", n, saida, usados); }

void XSystemAllowFullDownloadBandwidth(bool) noexcept {} // conselho ao sistema do console; aqui não há a quem dar

HRESULT XSystemHandleTrack(XSystemHandleCallback callback, void* context) noexcept {
    std::lock_guard<std::mutex> g(trava);
    ao_mudar = callback;
    de_ao_mudar = context;
    return S_OK;
}

bool XSystemIsHandleValid(XSystemHandle handle) noexcept {
    std::lock_guard<std::mutex> g(trava);
    return alcas.count(handle) != 0;
}
