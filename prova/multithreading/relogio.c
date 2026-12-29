// O relógio da prova do exemplo Multithreading: cada consulta anda um passo
// fixo e, depois de FRUKI_PASSOS consultas, o tempo para. O exemplo consulta
// três vezes por quadro. O ligador acha estes símbolos antes dos do kernel32:
// a fonte do exemplo entra sem mudança, e o mesmo EXE roda nos dois lados.
#include <windows.h>

#define POR_SEGUNDO 10000000LL
#define PASSO (POR_SEGUNDO / 180)
// Quadros a mais com o tempo parado, para os três em voo ficarem iguais.
#define SOBRA 60

static LONG64 consultas;

static LONG64 passos(void) {
    char t[24];
    LONG64 n = 0;
    DWORD k = GetEnvironmentVariableA("FRUKI_PASSOS", t, sizeof t);
    for (DWORD i = 0; k < sizeof t && i < k; i++) n = n * 10 + (t[i] - '0');
    return n;
}

static BOOL WINAPI consulta(LARGE_INTEGER *t) {
    LONG64 n = InterlockedIncrement64(&consultas), fim = passos();
    if (n == fim + SOBRA) // Avisa quem fotografa a tela.
        CloseHandle(CreateFileA("parou", GENERIC_WRITE, 0, 0, CREATE_ALWAYS, 0, 0));
    t->QuadPart = (n < fim ? n : fim) * PASSO;
    return TRUE;
}

static BOOL WINAPI frequencia(LARGE_INTEGER *t) {
    // O cronômetro do exemplo pergunta isto ao nascer, e a conta começa aí. O
    // CRT consulta o relógio antes, para o cookie de segurança, só quando o
    // carregador não o preencheu: o do Windows preenche, o da Fruki não.
    consultas = 0;
    t->QuadPart = POR_SEGUNDO;
    return TRUE;
}

BOOL(WINAPI *__imp_QueryPerformanceCounter)(LARGE_INTEGER *) = consulta;
BOOL(WINAPI *__imp_QueryPerformanceFrequency)(LARGE_INTEGER *) = frequencia;
