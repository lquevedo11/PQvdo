// O módulo de prova das exceções estruturadas do Windows, sem CRT: falta de
// página, `RaiseException` por cima de várias funções, a ordem dos `__finally` e
// outra thread. Só importa o kernel32 e o ntdll, e por isso também roda sozinho, como
// controle. Devolve 0, ou a linha que falhou.
#define WIN32_LEAN_AND_MEAN
#include <windows.h>

#define SIM(x) if (!(x)) return __LINE__
static const DWORD NOSSA = 0xE0465255;
static volatile LONG ordem;
static int* volatile nada;

// Fora do `__try`: numa função só, o clang não promete apanhar a falta de página.
__declspec(noinline) static void lancar(DWORD codigo) {
    ULONG_PTR valor = 1234;
    if (codigo) RaiseException(codigo, 0, 1, &valor); else *nada = 1;
}
__declspec(noinline) static void fundo(DWORD codigo) {
    __try {
        lancar(codigo);
        ordem = -1000;
    } __finally { ordem = ordem * 10 + 1; }
}
__declspec(noinline) static void meio(DWORD codigo) {
    __try { fundo(codigo); ordem = -1000; } __finally { ordem = ordem * 10 + 2; }
}
static int filtro(EXCEPTION_POINTERS* e, DWORD quer) {
    ordem = 7; // O filtro roda antes de qualquer `__finally`.
    const EXCEPTION_RECORD& r = *e->ExceptionRecord;
    bool certo = r.ExceptionCode == quer && r.NumberParameters == (quer == NOSSA ? 1u : 2u);
    return certo && (quer != NOSSA || r.ExceptionInformation[0] == 1234) ? EXCEPTION_EXECUTE_HANDLER : EXCEPTION_CONTINUE_SEARCH;
}
__declspec(noinline) static int apanhar(DWORD codigo, DWORD quer) {
    int apanhou = 0;
    __try { meio(codigo); return __LINE__; } __except (filtro(GetExceptionInformation(), quer)) { apanhou = 1; }
    SIM(apanhou && ordem == 712);
    return 0;
}
// A de dentro não serve, e a busca segue para a de fora.
__declspec(noinline) static int por_fora() {
    __try {
        __try { fundo(NOSSA); } __except (EXCEPTION_CONTINUE_SEARCH) { return __LINE__; }
    } __except (GetExceptionCode() == NOSSA ? EXCEPTION_EXECUTE_HANDLER : EXCEPTION_CONTINUE_SEARCH) { return 0; }
    return __LINE__;
}
static int tudo() {
    for (int i = 0; i < 100; i++) {
        if (int l = apanhar(0, EXCEPTION_ACCESS_VIOLATION)) return l;
        if (int l = apanhar(NOSSA, NOSSA)) return l;
        if (int l = por_fora()) return l;
    }
    return 0;
}
// Um endereço absoluto: sem relocação, o módulo só serviria no lugar preferido.
static int (*volatile por_endereco)() = tudo;
static DWORD WINAPI fio(void*) { return por_endereco(); }

extern "C" int Principal() {
    if (int l = tudo()) return l;
    HANDLE t = CreateThread(0, 0, fio, 0, 0, 0);
    DWORD l = __LINE__;
    SIM(t && WaitForSingleObject(t, INFINITE) == WAIT_OBJECT_0 && GetExitCodeThread(t, &l));
    CloseHandle(t);
    return l;
}
