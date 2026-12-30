# Resultado

O mesmo cliente contra um servidor TCP de verdade em `127.0.0.1`, com a fonte oficial na revisão fixada e sem o provedor de mentira dela.

| Caso | Linux, libcurl 8.5.0 | Windows x64, WinHTTP, por software (Wine 9) |
|---|---|---|
| trace, GET, POST binário e de texto, 404, conexão recusada, 503 e nova tentativa, fechar e reabrir | passa | passa |
| tempo limite | passa | **por provar** |

O tempo limite falha no Wine por causa do Wine: um programa de poucas linhas só com o WinHTTP, sem a biblioteca nem a Fruki, pede 1 s de limite e ainda assim recebe a resposta aos 3 s. Por isso `loopback.py --sem-timeout` pula o caso, o diz, e termina em `INCOMPLETO`, nunca em `OK`.

**Num Windows de verdade, nenhum caso foi rodado.** No PC da RTX 4050 a prova ficou de fora: a detecção automática de proxy estava ligada, e o Windows poderia procurar um na rede. Não se mudou a configuração. Faltam os nove casos. Para isso há agora uma [prova presa a 127.0.0.1](local/LEIA-ME.md), com um remendo que é só dela: a biblioteca normal continua a oficial. A receita do GDK (`construir-windows.ps1`) **nunca foi executada**.
