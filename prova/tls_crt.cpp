// TLS como um programa C++ comum o usa, com a CRT estática: construtor,
// destrutor, valor inicial, zeros e `static` local. À mão, porque o binário muda
// com a versão da CRT:
//   clang-cl -nologo -O2 -MT -EHsc prova/tls_crt.cpp -Fe:tls_crt.exe
//   fruki.exe programa tls_crt.exe      -> "161 threads, 160 destrutores, 0 erros"
#include <windows.h>
#include <stdio.h>
#include <atomic>

static std::atomic<int> feitas, soltas, erros;
struct Dela {
    int v;
    Dela() : v(7) {}
    ~Dela() { soltas++; }
};
thread_local Dela dela;
thread_local int numero = 41;
thread_local char zeros[300];
static Dela& unica() { static Dela d; return d; }

static DWORD WINAPI usar(void* p) {
    int n = (int)(INT_PTR)p;
    if (numero != 41 || dela.v != 7 || zeros[299] || unica().v != 7) erros++;
    numero = dela.v = n;
    zeros[299] = 1;
    Sleep(5);
    if (numero != n || dela.v != n) erros++;
    feitas++;
    return 0;
}
int main() {
    for (int volta = 0; volta < 20; volta++) {
        HANDLE t[8];
        for (int i = 0; i < 8; i++) t[i] = CreateThread(0, 0, usar, (void*)(INT_PTR)(100 + i), 0, 0);
        WaitForMultipleObjects(8, t, TRUE, INFINITE);
        for (HANDLE h : t) CloseHandle(h);
    }
    usar((void*)3);
    printf("%d threads, %d destrutores, %d erros\n", (int)feitas, (int)soltas, (int)erros);
    return erros != 0;
}
