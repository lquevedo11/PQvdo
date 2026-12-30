# Resultado

Cliente real da libHttpClient pública (revisão fixada), com servidor TCP em
`127.0.0.1`, não um provedor simulado. Não é integração com o jogo.

| Prova | Resultado observado |
|---|---|
| Linux, libcurl 8.5.0 | 9/9 |
| Windows x64 por software, WinHTTP/Wine 9, pacote de opções por pedido | 8/9 + 3/3 guard; o código de erro do timeout não corresponde ao WinHTTP nativo |
| Windows x64 real (Iris Xe, 30/12/2026), pacote anterior | 6 casos passaram; falha no prazo, os dois últimos não foram executados |
| Windows x64 real (Iris Xe, 30/12/2026), pacote de opções por pedido em `24034f82d5c04fa7ee19ff7d603e7ee9b53a713b` | **8/9 + 3/3 guard.** Opções 6 e 7 lidas de volta como 1000 ms, mas `/slow` devolveu HTTP 200 aos 3001 ms; async/network/platform=0, 1 tentativa. |
| Candidata de deadline Fruki local | **Não compilada ou executada no Windows.** Modelo portátil de sincronização: 4 casos determinísticos e 1000 corridas, todos aprovados. Modelo não prova WinHTTP. |

As opções WinHTTP de recebimento não bastaram para impor a espera de 1 s no
Windows nativo. A candidata fonte-only acrescenta um prazo de parede próprio
e cancelamento assíncrono, somente com `FRUKI_LOOPBACK_ONLY`; não declara
`ERROR_WINHTTP_TIMEOUT` que o Windows não emitiu. Ver
[prova local](local/LEIA-ME.md).

A versão normal fica sem alteração e continua com a questão do prazo em
aberto. A validação na RTX 4050 não foi feita para este HTTP; no teste
anterior a detecção automática de proxy estava ativa. O teste local não
depende de alterar essa configuração.

`loopback.py --sem-timeout` é uma prova incompleta, nunca `OK`. A receita
do GDK (`construir-windows.ps1`) nunca foi executada. O ZIP e o manifesto
publicados em `http/local/pacote/` continuam referentes ao pacote antigo
de opções por pedido, não à candidata nova.
