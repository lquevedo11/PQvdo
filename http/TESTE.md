# Resultado

O mesmo cliente contra um servidor TCP de verdade em `127.0.0.1`, com a fonte oficial na revisão fixada e sem o provedor de mentira dela.

| Caso | Linux, libcurl 8.5.0 | Windows x64, WinHTTP, por software (Wine 9) |
|---|---|---|
| trace, GET, POST binário e de texto, 404, conexão recusada, 503 e nova tentativa, fechar e reabrir | passa | passa |
| tempo limite | passa | **falha, também num Windows de verdade** |

**O tempo limite não é cumprido no Windows, nem na versão normal.** Pede-se 1 s, o servidor começa a responder aos 3 s e a resposta é aceita. Este texto culpava o Wine; a prova nativa, num Windows com Iris Xe, em 30/12/2026, deu o mesmo e desmentiu isso. A libHttpClient chama `WinHttpSetTimeouts` e não muda a espera pelos cabeçalhos, que tem [opção própria, de 90 s por omissão](https://learn.microsoft.com/en-us/windows/win32/winhttp/option-flags). Pôr essa opção no pedido corta a espera em 1 s no Wine; está só na [prova local](local/LEIA-ME.md), à espera do Windows. A versão normal continua sem correção. `loopback.py --sem-timeout` pula o caso, o diz, e termina em `INCOMPLETO`, nunca em `OK`.

**Num Windows de verdade, nenhum caso foi rodado.** No PC da RTX 4050 a prova ficou de fora: a detecção automática de proxy estava ligada, e o Windows poderia procurar um na rede. Não se mudou a configuração. Faltam os nove casos. Para isso há agora uma [prova presa a 127.0.0.1](local/LEIA-ME.md), com um remendo que é só dela: a biblioteca normal continua a oficial. A receita do GDK (`construir-windows.ps1`) **nunca foi executada**.
