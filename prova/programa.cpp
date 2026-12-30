// O que um programa de PC pergunta sobre si ao abrir. À mão, com a CRT estática e o D3D12 pela tabela, o DXGI adiado:
//   llvm-rc /fo programa.res prova/programa.rc
//   clang-cl -nologo -O2 -MT -EHsc prova/programa.cpp programa.res -Fe:programa.exe -link d3d12.lib dxgi.lib delayimp.lib user32.lib shell32.lib -delayload:dxgi.dll
//   programa.exe                      -> 14 linhas com 1, código 0 (no Wine, "arquivo cortado" dá 0)
//   fruki.exe programa programa.exe   -> as mesmas, e o fim da Fruki
#include <windows.h>
#include <d3d12.h>
#include <dxgi1_4.h>
#include <shellapi.h>
#include <exception>
#include <stdexcept>
#include <stdio.h>
#include <string.h>
#include <thread>

extern "C" IMAGE_DOS_HEADER __ImageBase;
extern "C" void* __imp_D3D12CreateDevice; // o que o carregador ligou
static int falhas;
static void diz(const char* o_que, bool certo) { printf("%s: %d\n", o_que, certo); fflush(stdout); falhas += !certo; }
static const wchar_t* fim_de(const wchar_t* p) { const wchar_t* b = wcsrchr(p, L'\\'); return b ? b + 1 : p; }
struct Antes { int v = 0; Antes() { try { throw 5; } catch (int x) { v = x; } } } antes; // antes do main

int main(int n, char** v) {
    const HMODULE eu = GetModuleHandleW(nullptr);
    wchar_t w[MAX_PATH]; char a[MAX_PATH]; HMODULE ex = nullptr;
    diz("modulo", eu == reinterpret_cast<HMODULE>(&__ImageBase) && GetModuleHandleA(nullptr) == eu);
    diz("modulo ex", GetModuleHandleExW(0, nullptr, &ex) && ex == eu);
    diz("arquivo", GetModuleFileNameW(nullptr, w, MAX_PATH) && !_wcsicmp(fim_de(w), L"programa.exe") && GetFileAttributesW(w) != INVALID_FILE_ATTRIBUTES);
    diz("arquivo pela alca", GetModuleFileNameA(eu, a, MAX_PATH) == wcslen(w));
    diz("arquivo cortado", GetModuleFileNameW(nullptr, w, 4) == 4 && GetLastError() == ERROR_INSUFFICIENT_BUFFER && wcslen(w) == 3);
    int nl = 0; wchar_t** l = CommandLineToArgvW(GetCommandLineW(), &nl);
    diz("linha de comando", n == 1 && nl == 1 && strstr(v[0], "programa.exe") && wcsstr(l[0], L"programa.exe"));
    HRSRC r = FindResourceW(eu, MAKEINTRESOURCEW(7), MAKEINTRESOURCEW(10));
    diz("recurso", r && SizeofResource(eu, r) == 6 && !memcmp(LockResource(LoadResource(eu, r)), "fruki!", 6));
    diz("texto do recurso", LoadStringA(eu, 9, a, MAX_PATH) == 5 && !strcmp(a, "texto"));

    diz("throw antes do main", antes.v == 5);
    bool apanhou = false; std::exception_ptr guardada;
    try { try { throw std::runtime_error("nossa"); } catch (...) { guardada = std::current_exception(); throw; } } catch (const std::exception& e) { apanhou = e.what()[0] == 'n'; }
    diz("throw", apanhou);
    int certas = 0;
    std::thread([&] { try { std::rethrow_exception(guardada); } catch (const std::runtime_error&) { certas++; } try { throw 7L; } catch (long x) { certas += x == 7; } }).join();
    diz("throw noutra thread", certas == 2);

    const HMODULE d3d = LoadLibraryW(L"d3d12.dll");
    auto criar = reinterpret_cast<decltype(&D3D12CreateDevice)>(GetProcAddress(d3d, "D3D12CreateDevice"));
    diz("GetProcAddress e a tabela dao o mesmo", criar && reinterpret_cast<void*>(criar) == __imp_D3D12CreateDevice);
    IDXGIFactory4* f = nullptr; IDXGIAdapter1* p = nullptr; ID3D12Device* d = nullptr;
    diz("DXGI adiado", CreateDXGIFactory1(__uuidof(IDXGIFactory4), reinterpret_cast<void**>(&f)) == S_OK && f->EnumAdapters1(0, &p) == S_OK);
    diz("dispositivo", criar(p, D3D_FEATURE_LEVEL_11_0, __uuidof(ID3D12Device), reinterpret_cast<void**>(&d)) == S_OK);
    if (d) d->Release();
    if (p) p->Release();
    if (f) f->Release();
    return falhas;
}
