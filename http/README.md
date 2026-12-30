# Fruki HTTP — adaptador independente, experimental

A Fruki chama a biblioteca pública **Microsoft libHttpClient** através dos headers oficiais. O código Fruki está somente neste diretório; não exporta nem simula bibliotecas de console e não substitui o carregador do projeto. É uma interface C++ pequena, com posse de handles, política de retry/timeout e resposta binária, código HTTP, erro de transporte e cabeçalhos separados. A requisição usa XAsyncBlock e fila real, sem sucesso inventado. O último handle é fechado após os dados serem copiados; o bloco de encerramento permanece vivo até a fila terminar. Não registra corpos, tokens ou cabeçalhos da operação. Uma instância é usada por uma thread; não há API de cancelamento concorrente neste recorte.

## Dependência externa fixada

- Fonte: https://github.com/microsoft/libHttpClient
- Revisão: `6240847ef7aeef195baa87f1d0927bbb64f8c855` (checkout confirmado no teste).
- Licença MIT e avisos de dependências: `LICENSE.md`, `NOTICE.txt`, `ThirdPartyNotices.txt` da revisão. As receitas copiam essas três referências para o diretório de saída; nenhuma fonte upstream nem binário Microsoft é versionado na Fruki.
- Contratos oficiais: `Include/httpClient/httpClient.h`, `httpProvider.h`, `trace.h`, `Include/XAsync.h`, `Include/XTaskQueue.h`; os exports GDK são definidos por `Build/libHttpClient.GDK/libHttpClient.GDK.def`.
- `HCTraceImplMessage` é usado pelo macro oficial de trace, nunca por assinatura improvisada. ETW é ativável somente na plataforma Microsoft e não se simula no Linux. A operação HTTP desabilita trace do conteúdo.

## Prova reproduzível Linux (executada)

Pré-requisitos: Git, Python 3, g++ C++17, pkg-config, headers/libcurl e zlib do sistema; nenhum jogo, GDK fechado, credencial ou token. Este build limitado usa as unidades HTTP reais da Microsoft, sem WebSockets, com o backend Curl e zlib. Não é um binário Xbox nem uma prova do runtime GDK Windows.

```sh
git clone https://github.com/microsoft/libHttpClient.git /caminho/libHttpClient
git -C /caminho/libHttpClient checkout --detach 6240847ef7aeef195baa87f1d0927bbb64f8c855
python3 http/construir-linux.py /caminho/libHttpClient /caminho/build-fruki-http
```

O cliente conversa com um servidor TCP efêmero em `127.0.0.1`; este confere os cabeçalhos e bytes e solicita uma segunda tentativa após 503. A prova não usa mock provider, não conecta a serviço Xbox e desabilita proxies de ambiente.

## Windows sem o GDK (executada por software)

`http/construir-win32.sh <libHttpClient> <saída>` compila a variante Win32 da mesma revisão, com o WinHTTP do sistema, sem WebSocket e sem gzip; pede `clang-cl`, `lld-link` e o SDK do Windows. O resultado está em [TESTE.md](TESTE.md).

## Receita Windows com o GDK (ainda não executada)

Necessita do [GDK desktop público](https://github.com/microsoft/GDK) versão 2510 ou posterior, Gaming Runtime aplicável, SDK Windows exigido pelo projeto upstream (10.0.19041), VS developer PowerShell x64 com MSBuild/cl/dumpbin, Git e Python. Não instala SDK nem exige GDKX.

```powershell
# Checkout idêntico ao Linux, em árvore separada.
.\http\construir-windows.ps1 -Upstream 'C:\src\libHttpClient' -Saida 'C:\temp\fruki-http' -GdkRoot $env:GameDKCoreLatest
```

O script usa o projeto oficial GDK x64, com alvo sufixado declarado pelo próprio projeto. Confere exports do adaptador via `dumpbin`, liga xgameruntime.lib do SDK público, inicializa/encerra o Gaming Runtime através de XGameRuntimeInitialize/XGameRuntimeUninitialize na prova, e compila a mesma prova em Windows. Não renomeia DLL, não altera executável do jogo. A compatibilidade Xbox ainda depende de ABI, edição e contexto autorizado; o sucesso de um cliente escrito para o PC não comprova binário de console. A presença de exportações por si só não comprova compatibilidade. Se os pré-requisitos faltarem, a receita falha explicitamente.

## Limites

Não representa suporte aos serviços Xbox, licença, armazenamento, áudio, renderização ou a uma pré-alpha jogável. Não implementa uma ABI Xbox nem declara resolvidas as importações de um executável não testado. Este recorte tem valor como cliente de referência real e base da integração autorizada do módulo HTTP; a prova num Windows real e a do GDK permanecem pendentes.
