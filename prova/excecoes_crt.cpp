// `throw` de C++ com a CRT estática; com `-MD` a Fruki para e diz o limite. À mão, como `prova/tls_crt.cpp`:
//   clang-cl -nologo -O2 -MT -EHsc prova/excecoes_crt.cpp -Fe:excecoes_crt.exe
//   excecoes_crt.exe                        -> "__except: 1" e "catch: 1", código 0
//   fruki.exe programa excecoes_crt.exe     -> o mesmo
#include <windows.h>
#include <stdio.h>
#include <stdexcept>

static int* volatile nada;
__declspec(noinline) static void faltar() { *nada = 1; }
static int estruturada() {
    __try { faltar(); } __except (EXCEPTION_EXECUTE_HANDLER) { return 1; }
    return 0;
}
int main() {
    printf("__except: %d\n", estruturada());
    fflush(stdout);
    int apanhou = 0;
    try { throw std::runtime_error("nossa"); } catch (const std::exception& e) { apanhou = e.what()[0] == 'n'; }
    printf("catch: %d\n", apanhou);
    return !apanhou;
}
