// O módulo de prova do TLS: variáveis por thread e avisos como o "PE Format" os
// descreve, sem CRT. Conta a quem o carregou cada aviso que recebe.
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
extern "C" IMAGE_DOS_HEADER __ImageBase; // Do linker: onde o módulo está.

// O aviso (0: do corpo da thread), o motivo, e o que ele viu nas variáveis.
extern "C" __declspec(dllimport) void anota(int quem, DWORD motivo, int valor);
// 0: tudo e volta. 1: deixa uma thread viva. 2: é ela perguntando se já pode acabar.
extern "C" __declspec(dllimport) int modo(int pergunta);

extern "C" ULONG _tls_index = 0;
#pragma data_seg(".tls")
extern "C" char _tls_start = 0;
#pragma data_seg(".tls$ZZZ")
extern "C" char _tls_end = 0;
#pragma data_seg()

static int global = 5;
__declspec(thread) int numero = 41;
__declspec(thread) int* endereco = &global; // O modelo também é relocado.
__declspec(thread) char zeros[300];
__declspec(thread) __declspec(align(16)) int alinhado = 9; // Mais do que 16 o Wine 9 não alinha.
__declspec(thread) int construido;
// A última do modelo: depois dela vêm os zeros que só o diretório declara.
#pragma section(".tls$ZZY", read, write)
__declspec(allocate(".tls$ZZY")) __declspec(thread) char cauda[16] = {1};
extern "C" const IMAGE_TLS_DIRECTORY64 _tls_used;

static bool depois(char quer, char poe) {
    volatile char* z = cauda + sizeof cauda;
    DWORD n = *(const volatile DWORD*)&_tls_used.SizeOfZeroFill;
    for (DWORD i = 0; i < n; i++) {
        if (z[i] != quer) return false;
        z[i] = poe;
    }
    return cauda[0] == 1;
}

static bool intactas(int n) {
    for (char z : zeros) if (z) return false;
    return numero == n && endereco == &global && *endereco == 5 && alinhado == 9 && !((ULONG_PTR)&alinhado & 15);
}
// O primeiro faz o papel do construtor e do destrutor; o segundo vê o que ele fez.
static void NTAPI primeiro(void* modulo, DWORD motivo, void* reservado) {
    bool nasce = motivo == DLL_PROCESS_ATTACH || motivo == DLL_THREAD_ATTACH;
    int viu = nasce ? (intactas(41) && !construido && depois(0, 0) ? 1 : -1) : construido;
    if (modulo != (void*)((char*)&__ImageBase) || reservado) viu = -2;
    construido = nasce ? 77 : 0;
    anota(1, motivo, viu);
}
static void NTAPI segundo(void*, DWORD motivo, void*) { anota(2, motivo, construido); }

#pragma const_seg(".rdata$T")
extern "C" const PIMAGE_TLS_CALLBACK avisos[] = {primeiro, segundo, 0};
extern "C" const IMAGE_TLS_DIRECTORY64 _tls_used = {
    (ULONGLONG)&_tls_start, (ULONGLONG)&_tls_end, (ULONGLONG)&_tls_index, (ULONGLONG)avisos, 0, {0}};
#pragma const_seg()

static DWORD WINAPI fio(void* p) {
    int n = (int)(INT_PTR)p;
    bool bom = intactas(41) && construido == 77;
    numero = n;
    bom = bom && depois(0, (char)n);
    Sleep(2); // As outras escrevem nas delas.
    bom = bom && intactas(n) && depois((char)n, 0);
    if (n == 1000) while (!modo(2)) Sleep(1);
    construido = n; // O destrutor tem de ver isto.
    anota(0, 0, bom ? n : -1);
    return 0;
}

extern "C" int Principal() {
    if (!intactas(41) || construido != 77) return __LINE__;
    numero = 7;
    if (modo(0) == 1) {
        HANDLE t = CreateThread(0, 0, fio, (void*)1000, 0, 0);
        if (!t) return __LINE__;
        CloseHandle(t);
        return 0;
    }
    for (int volta = 0; volta < 4; volta++) {
        HANDLE t[8];
        for (int i = 0; i < 8; i++) if (!(t[i] = CreateThread(0, 0, fio, (void*)(INT_PTR)(100 + volta * 8 + i), 0, 0))) return __LINE__;
        if (WaitForMultipleObjects(8, t, TRUE, INFINITE) != WAIT_OBJECT_0) return __LINE__;
        for (HANDLE h : t) CloseHandle(h);
    }
    return numero == 7 && construido == 77 ? 0 : __LINE__;
}
