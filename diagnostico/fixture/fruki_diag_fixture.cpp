#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include <windows.h>
#include <dbghelp.h>
#include <cwchar>

static bool letra(wchar_t c) {
    return (c >= L'A' && c <= L'Z') || (c >= L'a' && c <= L'z');
}

static bool disco_local(const wchar_t* pasta) {
    if (std::wcslen(pasta) < 3 || !letra(pasta[0]) || pasta[1] != L':' || pasta[2] != L'\\')
        return false;
    wchar_t raiz[] = {pasta[0], L':', L'\\', L'\0'};
    return GetDriveTypeW(raiz) == DRIVE_FIXED;
}

static bool destino(const wchar_t* entrada, wchar_t (&saida)[MAX_PATH]) {
    if (!disco_local(entrada)) return false;
    HANDLE pasta = CreateFileW(entrada, FILE_READ_ATTRIBUTES,
        FILE_SHARE_READ | FILE_SHARE_WRITE, nullptr, OPEN_EXISTING,
        FILE_FLAG_BACKUP_SEMANTICS, nullptr);
    if (pasta == INVALID_HANDLE_VALUE) return false;
    BY_HANDLE_FILE_INFORMATION info{};
    wchar_t canonico[MAX_PATH]{};
    const DWORD n = GetFinalPathNameByHandleW(pasta, canonico, MAX_PATH,
        FILE_NAME_NORMALIZED | VOLUME_NAME_DOS);
    const bool diretorio = GetFileInformationByHandle(pasta, &info) != FALSE &&
        (info.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY) != 0;
    CloseHandle(pasta);
    if (!diretorio || n < 7 || n >= MAX_PATH ||
        std::wcsncmp(canonico, L"\\\\?\\", 4) != 0 ||
        !disco_local(canonico + 4)) return false;
    // Prefixo final de volume DOS, nao UNC. Nome fixo, nunca sobrescrever.
    const wchar_t* base = canonico + 4;
    const wchar_t* nome = L"fruki_diag_fixture.dmp";
    const size_t t = std::wcslen(base);
    if (t + 1 + std::wcslen(nome) + 1 > MAX_PATH) return false;
    if (wcscpy_s(saida, MAX_PATH, base) != 0) return false;
    if (base[t - 1] != L'\\' && wcscat_s(saida, MAX_PATH, L"\\") != 0) return false;
    return wcscat_s(saida, MAX_PATH, nome) == 0;
}
static DWORD WINAPI dump_proprio(void* argumento) {
    const HANDLE arquivo = static_cast<HANDLE>(argumento);
    // Instancia propria, cooperante e estavel. Sem dados de excecao, sem
    // OpenProcess, sem privilegios adicionais, sem flags de memoria integral.
    if (!MiniDumpWriteDump(GetCurrentProcess(), GetCurrentProcessId(), arquivo,
            MiniDumpNormal, nullptr, nullptr, nullptr)) return 1;
    return FlushFileBuffers(arquivo) ? 0 : 1;
}
int wmain(int argc, wchar_t** argv) {
    if (argc != 3 || std::wcscmp(argv[1], L"--dump-prova") != 0) return 2;
    wchar_t caminho[MAX_PATH]{};
    if (!destino(argv[2], caminho)) return 2;
    HANDLE arquivo = CreateFileW(caminho, GENERIC_WRITE, 0, nullptr,
        CREATE_NEW, FILE_ATTRIBUTE_NORMAL | FILE_FLAG_OPEN_REPARSE_POINT, nullptr);
    if (arquivo == INVALID_HANDLE_VALUE) return 3;
    // Exatamente uma thread dedicada, sem handler de falha, main aguarda.
    HANDLE trabalho = CreateThread(nullptr, 0, dump_proprio, arquivo, 0, nullptr);
    if (!trabalho) { CloseHandle(arquivo); return 4; }
    if (WaitForSingleObject(trabalho, INFINITE) != WAIT_OBJECT_0)
        return 5; // encerra o processo sem sinalizar sucesso
    DWORD resultado = 1;
    const bool ok = GetExitCodeThread(trabalho, &resultado) != FALSE && resultado == 0;
    CloseHandle(trabalho);
    CloseHandle(arquivo);
    return ok ? 0 : 6;
}
