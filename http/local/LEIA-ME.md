# Prova HTTP presa a 127.0.0.1, Windows x64

Só a prova HTTP, num programa de console. **Não roda jogo e não diz nada de jogo.** Não usa a placa, não instala, não pede administrador, não abre janela, não escreve em disco. Não lê nem muda a configuração de rede do Windows.

**Os remendos são só desta prova.** O `prova-http-local.exe` usa a libHttpClient da Microsoft com o `fruki-loopback-only.patch` e o `fruki-timeout.patch`. A Fruki e o `prova-http.exe` normais usam a oficial, sem mudança, que obedece ao proxy do sistema e **não cumpre o tempo limite**. O que passar aqui vale para o cliente da Fruki e para o WinHTTP ligando direto; **não prova a biblioteca oficial com proxy**.

## Rodar

Só com a autorização do dono do PC. Os executáveis **não são assinados**: se o Windows bloquear, parar e perguntar, sem desligar proteção nenhuma.

1. Conferir o SHA-256 do zip com o que veio à parte (`certutil -hashfile fruki-prova-http-local-x64.zip SHA256`) e extraí-lo numa pasta vazia.
2. No Prompt de Comando, dentro da pasta, uma vez:

       provar-http-local.exe > resultado.txt 2>&1
       echo %ERRORLEVEL% >> resultado.txt

Leva segundos; passando de 60, é encerrado. Código 0: tudo passou. 1: algo falhou; não repetir, trazer o texto inteiro. Se só o tempo limite falhar, os outros casos rodam na mesma e o código é 1. 2: o pacote não confere, nada rodou.

## Por que pode rodar com a detecção de proxy ligada

O remendo, com `FRUKI_LOOPBACK_ONLY`:

- abre o WinHTTP com `WINHTTP_ACCESS_TYPE_NO_PROXY` e não pergunta ao Windows por proxy, PAC nem WPAD;
- recusa, antes de abrir qualquer coisa, toda URL que não seja `http://127.0.0.1:PORTA/caminho`, com letras, números, `-`, `_` e `/`: não há nome para o DNS resolver;
- manda o WinHTTP nunca seguir redirecionamento; se não conseguir mandar, o pedido não sai.

WebSocket fica fora da compilação, e o remendo se recusa a compilar com ele ou para o GDK.

## O tempo limite

O pacote anterior, num Windows de verdade, parou aqui: com limite de 1 s, aceitou uma resposta que só começou aos 3 s. O `fruki-timeout.patch` põe no pedido, e só nele, `WINHTTP_OPTION_RECEIVE_TIMEOUT` e `WINHTTP_OPTION_RECEIVE_RESPONSE_TIMEOUT`, e lê as duas de volta. Se o Windows recusar uma ou devolver outro valor, o pedido não sai e a linha `Fruki WinHTTP timeout option=` diz qual e o erro.

**Não há garantia de que baste.** A Microsoft avisa que o limite dos cabeçalhos [só é conferido quando chegam dados](https://learn.microsoft.com/en-us/windows/win32/winhttp/option-flags), e que o aviso pode atrasar outro tanto. Por isso sai sempre uma linha com o que se mediu:

    TIMEOUT diagnostic elapsed_ms=… http=… async=0x… network=0x… platform=0x… attempts=…

Passa com falha de rede, sem resposta, uma tentativa, entre 500 e 2750 ms, e erro 12002 (`0x2ee2`), que é o `ERROR_WINHTTP_TIMEOUT`. Outro código, mesmo no tempo certo, é falha.

## O que é provado

- Os 9 casos de sempre: trace, GET, POST binário e de texto, 404, conexão recusada, tempo limite, 503 e nova tentativa, fechar e reabrir.
- **302 não seguido**, para outra rota e para outra porta daqui. O servidor conta quem chega ao destino: tem de ser zero.
- **Proxy recusado:** `HCSetGlobalProxy` devolve `E_NOTIMPL` para qualquer valor. É assim na própria biblioteca oficial de Win32, nesta revisão: a chamada pública não chega ao WinHTTP. O trecho do remendo que recusaria o proxy existe, mas nada o alcança.
- **Outras URLs recusadas:** treze formas de dizer "este PC", como `localhost`, `127.1`, `https`, com usuário ou com `?`, apontadas para uma porta que também conta e tem de ficar em zero. As de fora só se perguntam ao filtro, nunca à biblioteca.

## O que se sabe hoje

| | Por software (Linux, Wine 9) | Windows de verdade |
|---|---|---|
| Os 9 casos | 8 passam. O tempo limite corta em 1003 ms, mas com o erro 10060 do Wine em vez de 12002: **conta como falha** | pacote anterior: 6 passaram, o tempo limite falhou, 2 não rodaram. Este: não provado |
| As 3 recusas | passam | não provado |
| Detecção automática, PAC e proxy fixo ligados | passa igual, e só há ligação a `127.0.0.1`, na porta do servidor. A biblioteca nem consulta o proxy; a oficial, no mesmo teste, procura um a cada pedido | não provado |

A prova pega o erro: sem a opção dos cabeçalhos, a resposta volta a ser aceita, aos 3010 ms; com uma opção inválida, nenhum pedido sai e o erro aparece; com a biblioteca oficial, o destino do 302 é alcançado; com o remendo sem o filtro de URL, a porta proibida é. Em todos ela falha.

Sobra o que não é do programa: o Windows pode ter tráfego próprio na hora, e o que ele faz por dentro do WinHTTP só um Windows mostra. Não é provado aqui: HTTPS, proxy, Xbox, o GDK.

## De onde vem

`http/local/montar.sh`; branch e commit estão no manifesto. A libHttpClient é compilada da fonte pública, na revisão do manifesto. As licenças do que não é nosso estão em `AVISOS/`.
