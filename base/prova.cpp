// prova-base: não escreve em lugar nenhum. Chama a si mesma para as partes que derrubam ou param o processo.
#include "fruki_base.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <string>
#include <thread>
#include <utility>
#include <vector>

#define CERTO(c) do { if (!(c)) { printf("FALHOU linha %d: %s\n", __LINE__, #c); fflush(stdout); exit(1); } } while (0)
#define DA(e, v) do { HRESULT h_ = (e); if (h_ != (HRESULT)(v)) { printf("FALHOU linha %d: %s deu %08X\n", __LINE__, #e, (unsigned)h_); exit(1); } } while (0)

struct Visto { std::vector<HRESULT> erros; bool seguir; std::vector<std::pair<void*, int>> alcas; };
static bool CALLBACK errou(HRESULT hr, const char* m, void* c) {
    auto* v = static_cast<Visto*>(c);
    CERTO(m && *m);
    v->erros.push_back(hr);
    XErrorSetCallback(errou, c); // voltar a nós daqui de dentro não trava
    return v->seguir;
}
static void CALLBACK mudou(XSystemHandle a, XSystemHandleType t, XSystemHandleCallbackReason r, void* c) {
    CERTO(t == GameSaveUpdate && XSystemIsHandleValid(a) == (r == Created));
    static_cast<Visto*>(c)->alcas.push_back({a, r});
}
using F = XGameRuntimeFeature;

#ifdef _WIN32
static int depurado() {
    CERTO(IsDebuggerPresent());
    fruki_base_erro(E_FAIL, "UM"); // o padrão: só o texto
    XErrorSetOptions(XErrorOptions::DebugBreakOnError, XErrorOptions::None);
    fruki_base_erro(E_FAIL, "DOIS");
    XErrorDisableDebugBreak = true;
    fruki_base_erro(E_FAIL, "TRES");
    XThreadAssertNotTimeSensitive();
    XThreadSetTimeSensitive(true);
    XThreadAssertNotTimeSensitive();
    XThreadSetTimeSensitive(false);
    Visto v{{}, false, {}};
    XErrorSetCallback(errou, &v);
    fruki_base_erro(E_FAIL, "NADA");
    return 7;
}

// Um depurador mínimo: recolhe os textos e conta as paradas.
static void depurar(std::string eu) {
    std::string linha = "\"" + eu + "\" depurado";
    STARTUPINFOA s{}; s.cb = sizeof(s);
    PROCESS_INFORMATION p{};
    CERTO(CreateProcessA(nullptr, linha.data(), nullptr, nullptr, FALSE, DEBUG_ONLY_THIS_PROCESS, nullptr, nullptr, &s, &p));
    std::string textos;
    int paradas = 0;
    DWORD fim = STILL_ACTIVE;
    for (DEBUG_EVENT e; fim == STILL_ACTIVE;) {
        CERTO(WaitForDebugEvent(&e, 20000));
        DWORD seguir = DBG_CONTINUE;
        if (e.dwDebugEventCode == OUTPUT_DEBUG_STRING_EVENT) {
            const auto& d = e.u.DebugString;
            std::string t(d.nDebugStringLength, 0);
            SIZE_T n = 0;
            CERTO(!d.fUnicode && ReadProcessMemory(p.hProcess, d.lpDebugStringData, t.data(), t.size(), &n));
            textos += t.c_str();
        } else if (e.dwDebugEventCode == EXCEPTION_DEBUG_EVENT) {
            const DWORD c = e.u.Exception.ExceptionRecord.ExceptionCode;
            if (c == EXCEPTION_BREAKPOINT) paradas++; else seguir = DBG_EXCEPTION_NOT_HANDLED;
        } else if (e.dwDebugEventCode == CREATE_PROCESS_DEBUG_EVENT) {
            CloseHandle(e.u.CreateProcessInfo.hFile);
        } else if (e.dwDebugEventCode == LOAD_DLL_DEBUG_EVENT) {
            CloseHandle(e.u.LoadDll.hFile);
        } else if (e.dwDebugEventCode == EXIT_PROCESS_DEBUG_EVENT) {
            fim = e.u.ExitProcess.dwExitCode;
        }
        ContinueDebugEvent(e.dwProcessId, e.dwThreadId, seguir);
    }
    CloseHandle(p.hThread); CloseHandle(p.hProcess);
    printf("%s%d paradas\n", textos.c_str(), paradas);
    const size_t um = textos.find("0x80004005"), dois = textos.find(": DOIS\n"), tres = textos.find(": TRES\n"), quatro = textos.find("XThread:");
    CERTO(fim == 7 && um < dois && dois < tres && tres < quatro && quatro != std::string::npos);
    CERTO(textos.find("NADA") == std::string::npos && textos.find("XThread:", quatro + 1) == std::string::npos);
    CERTO(paradas == 3); // a do próprio Windows ao abrir, DOIS e a da thread
}
#endif

int main(int n, char** v) {
    const std::string modo = n > 1 ? v[1] : "";
#ifdef _WIN32
    if (modo == "depurado") return depurado();
#endif
    if (modo == "fatal") {
        XErrorSetOptions(XErrorOptions::None, XErrorOptions::FailFastOnError);
        fruki_base_erro(E_FAIL, "fim");
        puts("SOBREVIVEU");
        return 0;
    }

    // antes de iniciar
    CERTO(!XGameRuntimeIsFeatureAvailable(F::XSystem));
    CERTO(XSystemGetDeviceType() == XSystemDeviceType::Pc && XSystemGetRuntimeInfo().runtimeVersion.Value == 0);
    XGameRuntimeUninitialize();
    XGameRuntimeOptions o{XGameRuntimeGameConfigSource::File, "a.config"};
    DA(XGameRuntimeInitializeWithOptions(nullptr), E_INVALIDARG);
    DA(XGameRuntimeInitializeWithOptions(&o), E_NOTIMPL);
    CERTO(!XGameRuntimeIsFeatureAvailable(F::XSystem));
    o.gameConfig = nullptr;
    DA(XGameRuntimeInitializeWithOptions(&o), E_INVALIDARG);
    o = {XGameRuntimeGameConfigSource::Default, "x"};
    DA(XGameRuntimeInitializeWithOptions(&o), E_INVALIDARG);
    o = {XGameRuntimeGameConfigSource(3), "x"};
    DA(XGameRuntimeInitializeWithOptions(&o), E_INVALIDARG);

    // iniciar outra vez não conta; sair uma vez basta
    DA(XGameRuntimeInitialize(), S_OK); DA(XGameRuntimeInitialize(), S_OK);
    o = {XGameRuntimeGameConfigSource::Default, nullptr};
    DA(XGameRuntimeInitializeWithOptions(&o), S_OK);
    o = {XGameRuntimeGameConfigSource::Inline, "<Game/>"};
    DA(XGameRuntimeInitializeWithOptions(&o), E_GAMERUNTIME_OPTIONS_MISMATCH);
    for (uint32_t f = 0; f < 70; f++) CERTO(XGameRuntimeIsFeatureAvailable(F(f)) == (F(f) == F::XSystem || F(f) == F::XThread || F(f) == F::XError));
    CERTO(!XGameRuntimeIsFeatureAvailable(F(0xFFFFFFFF)));
    fruki_base_oferecer(F::XGameSave); fruki_base_oferecer(F(39));
    CERTO(XGameRuntimeIsFeatureAvailable(F::XGameSave) && !XGameRuntimeIsFeatureAvailable(F::XUser) && !XGameRuntimeIsFeatureAvailable(F(39)));
    XGameRuntimeUninitialize();
    CERTO(!XGameRuntimeIsFeatureAvailable(F::XGameSave));
    DA(XGameRuntimeInitialize(), S_OK);
    CERTO(XGameRuntimeIsFeatureAvailable(F::XGameSave));

    // textos: um byte a menos não serve
    struct { HRESULT (*f)(size_t, char*, size_t*); size_t n; } textos[] = {{XSystemGetConsoleId, 39}, {XSystemGetAppSpecificDeviceId, 45}, {XSystemGetXboxLiveSandboxId, 7}};
    for (auto& t : textos) {
        char b[64]; memset(b, '#', sizeof(b));
        size_t usados = 9;
        DA(t.f(t.n - 1, b, &usados), 0x8007007A); CERTO(usados == 0 && b[0] == '#');
        DA(t.f(t.n, b, &usados), S_OK); CERTO(usados == t.n && strlen(b) == t.n - 1 && b[t.n] == '#');
        DA(t.f(sizeof(b), b, nullptr), S_OK);
        DA(t.f(sizeof(b), nullptr, &usados), E_INVALIDARG);
    }
    const XSystemAnalyticsInfo a = XSystemGetAnalyticsInfo();
    CERTO(a.osVersion.Value == a.hostingOsVersion.Value && !a.form[0]);
#ifdef _WIN32
    printf("%s %u.%u.%u.%u\n", a.family, a.osVersion.major, a.osVersion.minor, a.osVersion.build, a.osVersion.revision);
    CERTO(!strcmp(a.family, "Windows") && a.osVersion.major >= 6 && a.osVersion.build);
#endif

    // a marca é de cada thread
    CERTO(!XThreadIsTimeSensitive());
    DA(XThreadSetTimeSensitive(true), S_OK);
    std::thread([] { CERTO(!XThreadIsTimeSensitive()); }).join();
    CERTO(XThreadIsTimeSensitive());
    XThreadAssertNotTimeSensitive();
    XThreadSetTimeSensitive(false); CERTO(!XThreadIsTimeSensitive());

    // erros: quem recusa no retorno não deixa a opção agir
    Visto visto{{}, false, {}};
    XErrorSetOptions(XErrorOptions::FailFastOnError, XErrorOptions::FailFastOnError);
    XErrorSetCallback(errou, &visto);
    fruki_base_erro(E_FAIL, "x");
    XErrorSetOptions(XErrorOptions::None, XErrorOptions::DebugBreakOnError); // sem depurador, segue
    visto.seguir = true;
    fruki_base_erro(E_ABORT, "y");
    XErrorSetCallback(nullptr, nullptr);
    fruki_base_erro(E_ABORT, "z");
    CERTO((visto.erros == std::vector<HRESULT>{E_FAIL, E_ABORT}));
    XErrorSetCallback(errou, &visto);

    // alças
    int x, y;
    DA(XSystemHandleTrack(mudou, &visto), S_OK);
    fruki_base_alca(&x, GameSaveUpdate, Created);
    fruki_base_alca(&x, GameSaveUpdate, Destroyed);
    CERTO(!XSystemIsHandleValid(&x) && !XSystemIsHandleValid(nullptr));
    CERTO((visto.alcas == std::vector<std::pair<void*, int>>{{&x, Created}, {&x, Destroyed}}));
    XGameRuntimeUninitialize(); DA(XGameRuntimeInitialize(), S_OK); CERTO(visto.erros.size() == 2);
    DA(XSystemHandleTrack(nullptr, nullptr), S_OK);
    fruki_base_alca(&y, GameSaveUpdate, Created);
    CERTO(visto.alcas.size() == 2 && XSystemIsHandleValid(&y));
    // sair com uma aberta: avisa, e não se volta mais
    XGameRuntimeUninitialize();
    CERTO(visto.erros.size() == 3 && visto.erros[2] == E_GAMERUNTIME_UNINITIALIZE_ACTIVEOBJECTS);
    DA(XGameRuntimeInitialize(), E_GAMERUNTIME_UNINITIALIZE_ACTIVEOBJECTS);
    o = {XGameRuntimeGameConfigSource::Inline, "<Game/>"};
    DA(XGameRuntimeInitializeWithOptions(&o), E_GAMERUNTIME_UNINITIALIZE_ACTIVEOBJECTS);
    CERTO(!XGameRuntimeIsFeatureAvailable(F::XSystem));

    fflush(stdout);
#ifdef _WIN32
    char eu[MAX_PATH]; CERTO(GetModuleFileNameA(nullptr, eu, MAX_PATH) < MAX_PATH);
    CERTO(system(("\"\"" + std::string(eu) + "\" fatal\"").c_str()) != 0);
    depurar(eu);
#else
    CERTO(system((std::string(v[0]) + " fatal 2>/dev/null").c_str()) != 0);
#endif
    puts("FRUKI_BASE_OK");
}
