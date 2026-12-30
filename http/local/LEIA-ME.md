# Fruki: candidata experimental de deadline, HTTP local Windows x64

**Entrega de fonte para revisão. Não compilada nem executada no Windows.**
O modelo portátil passou, mas não é a prova WinHTTP. Não roda jogo, não usa
GPU, não instala nada, não pede administrador e não muda a configuração de
rede. A aplicação não abre o navegador. Nenhuma alegação de compatibilidade
com Xbox, GDK, HTTPS, proxy, GTA ou runtime completo.

## Por que uma terceira alteração

Na prova nativa de `24034f82d5c04fa7ee19ff7d603e7ee9b53a713b` (Iris Xe),
obtiveram-se 8/9 casos HTTP e 3/3 guard. O caso de prazo falhou:
opções do pedido 6/7 confirmaram 1000 ms, mas HTTP 200 chegou aos 3001 ms,
sem erro de transporte, em uma tentativa. O Windows confirmou os valores;
o limite dos cabeçalhos [é verificado quando chegam dados](https://learn.microsoft.com/en-us/windows/win32/winhttp/option-flags),
e a notificação pode demorar. A opção sozinha não resolveu o prazo.

A candidata desta fonte organiza três remendos (ordem e SHA-256 conferidos
antes de aplicar):

1. `fruki-loopback-only.patch`: restringe endereços.
2. `fruki-timeout.patch`: configura e lê de volta o timeout por pedido.
3. `fruki-wall-deadline.patch`: acrescenta o cancelamento pelo prazo de parede,
   sem interferir no ramo normal.

## Isolamento

Tudo só na variante `FRUKI_LOOPBACK_ONLY`, compilada em Win32, sem GDK
nem WebSocket. A biblioteca normal permanece oficial, sem os remendos.

- WinHTTP abre com `WINHTTP_ACCESS_TYPE_NO_PROXY`: sem PAC, WPAD ou consulta
  de proxy do sistema; o programa não muda a configuração.
- Recusa antes de abrir o pedido qualquer URL salvo a forma literal
  `http://127.0.0.1:PORTA/caminho` aceita pelo filtro. O caminho aceita
  caracteres ASCII restritos; não há DNS.
- Redirecionamento é desativado; se não conseguir desativá-lo, o pedido
  não sai. O servidor verifica que o destino de um 302 não é alcançado.
- Nesta revisão Win32 a API pública `HCSetGlobalProxy` devolve `E_NOTIMPL`
  para qualquer valor; não chega ao trecho do remendo de proxy. Não se
  inventa suporte.

## Deadline e cancelamento

Timer monotônico por pedido, com referência fraca, sinal de encerramento e
arbitragem sob a trava da conexão. Expiração bloqueia novas operações,
incluindo o caso em que ocorre antes do primeiro envio. As chamadas WinHTTP
em execução ficam protegidas pelo guard de setup/callback; o fechamento é
adiado até que saiam. O cancelamento usa
[`WinHttpCloseHandle`](https://learn.microsoft.com/en-us/windows/desktop/api/Winhttp/nf-winhttp-winhttpclosehandle)
e respeita as [regras WinHTTP de concorrência](https://learn.microsoft.com/en-us/windows/win32/winhttp/concurrency-in-winhttp).

Na expiração, a operação não conclui ao disparar o timer:
`HANDLE_CLOSING` (ou a liberação de handles ainda não enviados) comprova
a drenagem. O último dono destrói conexão, buffers e contexto e libera o
slot da requisição antes de concluir o async. A notificação ao provider
de fechamento, se existir, vem por último. A espera pode demorar mais
do que o prazo; não se afirma limite rígido de retorno.

- O código de rede `0x800705B4` é o `ERROR_TIMEOUT` da Fruki por prazo
  efetivamente transcorrido. Não é o erro WinHTTP 12002.
- O código de plataforma é o erro **real** da notificação WinHTTP,
  normalmente `ERROR_WINHTTP_OPERATION_CANCELLED` (12017,
  `0x80072EF1`), ou zero quando não houve notificação de erro.
- `ERROR_WINHTTP_TIMEOUT` (12002, `0x80072EE2`) só é registrado se
  o Windows de fato o devolver. Não há código fabricado.
- A fixture usa filas ThreadPool/ThreadPool, sem callback de conclusão,
  espera de fora do callback e `HCCleanupAsync` seguido de
  `XTaskQueueTerminate`. Não se promete que `HCCleanup` síncrono,
  bloqueante e dentro de callback inline seja seguro; a documentação
  oficial alerta sobre deadlock. Encerramento forçado concorrente
  enquanto a requisição está ativa não foi validado.

Logs da candidata:

    Fruki wall deadline elapsed; cancelling WinHTTP request fired_ms=… source=timer
    Fruki wall deadline close confirmed; fired_ms=… drained_ms=… finalize_ms=… WinHTTP platform=0x…
    TIMEOUT diagnostic elapsed_ms=… http=… async=0x… network=0x… platform=0x… attempts=…

Os três tempos monotônicos do provider têm a mesma origem no início
do prazo: disparo, drenagem real dos handles e preparação da conclusão.
A fixture mede o tempo total do cliente e distingue
`PASS timeout source=fruki_deadline` de `source=native_winhttp`.
Se a conclusão chega tarde demais para o timer, o primeiro log diz
`source=late_terminal`; isso não é sucesso.

A prova continua exigindo falha, HTTP 0, corpo vazio, exatamente uma
tentativa e 500 <= elapsed_ms < 2750, antes da resposta de 3 s. Exige o
erro nativo real ou o código de deadline da Fruki com o resultado de
plataforma real, não aceita sucesso tardio. A ausência de conclusão
segura não produz sucesso; é falha de validação.

## Prova de modelo (Linux)

`lifecycle-model.cpp` é **um modelo**, não a implementação WinHTTP,
e não usa rede. Compila e executa somente lógica de guard, posse e
arbitragem:

    g++ -std=c++17 -Wall -Wextra -Wpedantic -Werror -O2 -pthread http/local/lifecycle-model.cpp -o /tmp/fruki-deadline-model
    /tmp/fruki-deadline-model

Resultado observado: 4 casos determinísticos + 1000 corridas entre
terminação e prazo, exatamente um fechamento/resultado. A verificação
textual `check-normal.py` foi executada com cópias `before/` e `after/`
da fonte oficial após os dois remendos anteriores; a .h e a .cpp
permaneceram idênticas sem `FRUKI_LOOPBACK_ONLY`. É verificação de fonte,
não compilação de qualquer uma das variantes.

## Receita para compilar posteriormente (não executada nesta entrega)

Requer checkout limpo do [libHttpClient oficial](https://github.com/microsoft/libHttpClient)
na revisão `6240847ef7aeef195baa87f1d0927bbb64f8c855` (MIT), compilador
`clang-cl`, `lld-link`, SDK Windows com INCLUDE/LIB, Cargo Rust/MSVC,
Python3 e dependências legítimas. Da raiz de **um commit limpo**, em
uma pasta nova e fora de `http/local/pacote/`:

    http/local/montar.sh /caminho/libHttpClient /caminho/saida-nova

A receita dará um ZIP novo chamado `fruki-prova-http-local-deadline-x64.zip`
com hashes, avisos originais Microsoft/Rust e os três remendos. Manifesto
confere integridade; não constitui aprovação de teste. O pacote antigo
em `http/local/pacote/` fica intacto, com seu ZIP/manifesto históricos.
Esta entrega não inclui nenhum EXE ou ZIP compilado.

## Teste futuro (somente com autorização do dono do PC)

Conferir SHA-256 separado do ZIP novo e extrair em pasta vazia. Os EXEs
não são assinados; se o Windows bloquear, parar, sem desligar proteção:

    provar-http-local.exe > resultado.txt 2>&1
    echo %ERRORLEVEL% >> resultado.txt

O runner encerra em até 60 segundos. Código 0 requer 9/9 casos e 3/3
guards. Um timeout falho ainda deixa os casos seguintes rodarem, mas
o código final será 1. Código 2 significa falha de integridade; não
executou. `sem-timeout` é incompleto, nunca aprovado.

Casos: trace, GET, POST binário/texto, 404, falha de conexão, deadline
antes da resposta, retry 503→200, encerrar/reabrir. Guards: 302 não
seguido, proxy recusado, outras formas de URL local recusadas. O servidor
conta a porta-armadilha e o alvo do redirecionamento: zero conexões.
Conferir o log de prazo e a confirmação de fechamento, resultado de
plataforma, contagem e código final. Não repetir sem investigar a falha.
