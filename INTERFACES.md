# O que falta para um jogo, e que fonte legítima existe

A Fruki só usa interface com documentação pública. Esta lista diz o que falta para carregar um jogo de console e onde a documentação para. Nada aqui foi testado com jogo. Em 29/12/2026 a página de acesso da Microsoft foi relida, e a linha do `d3d12_x` abaixo corrigida: ela dizia que todo exemplo de console é fechado, e há públicos; o documento da AMD não respondeu daqui e não foi reaberto.

O que já roda pela Fruki, sem mudar o programa: exemplos oficiais de [DirectX-Graphics-Samples](https://github.com/microsoft/DirectX-Graphics-Samples) (MIT, commit `6cbc15a`), compilados à parte e só para teste; não estão aqui. Por software:

| Exemplo | Pela Fruki |
|---|---|
| HelloWindow, HelloTriangle, HelloTexture, HelloBundles, HelloFrameBuffering, D3D12DynamicIndexing | a tela inteira igual à do sistema, ponto a ponto |
| HelloConstBuffers, D3D12PredicationQueries | desenham; têm movimento, e a comparação foi só a olho |
| D3D12ExecuteIndirect | abre e fecha, mas aqui não desenha **nem no sistema**: não prova o desenho |
| D3D12Multithreading | igual à do sistema, ponto a ponto, em três momentos do movimento, com o relógio do exemplo parado por fora |

### D3D12Multithreading

É o que usa `ID3D12Device10`, `ID3D12GraphicsCommandList8`, `CreateCommittedResource3` e as barreiras novas, com três fios gravando. A prova é `prova/multithreading/aceitar.sh`:

- Exemplo no commit `6cbc15a09be3cfda26a02791e9f9321ba5e62b4e`, com a fonte intacta. Compilado contra os cabeçalhos do Agility SDK **1.618.3**; ele exporta `D3D12SDKVersion = 618` e `D3D12SDKPath = ".\\D3D12\\"`.
- **O mesmo EXE e as mesmas DLLs nos dois lados**, com o SHA-256 de cada um na saída. O `D3D12Core.dll` do Agility **não rodou**: por software, `d3d12.dll`, `d3d12core.dll` (vkd3d-proton) e `dxgi.dll` (DXVK) são de teste, não estão aqui e não são entregues. No Windows, não ponha a pasta `D3D12` ao lado: o exemplo sozinho a usaria, e pela Fruki não, porque quem a pede ao Windows é o EXE do processo.
- As luzes andam com o relógio. `relogio.c`, nosso, entra só na ligação e responde por ele: passo fixo e, depois de N consultas, parado. Compara-se com o tempo parado em 3, 90 e 270 consultas (1, 30 e 90 quadros), e o teste exige que a imagem mude de um momento para o outro.
- Fica **de fora**: os quadros entre esses momentos, o ritmo, e tudo o que é de placa e driver físicos.

## Tem fonte pública, falta escrever

| Peça | Fonte | Situação |
|---|---|---|
| Traçado de raios por consulta no shader | [especificação do DXR](https://microsoft.github.io/DirectX-Specs/d3d/Raytracing.html) | a Fruki monta a **sua** cena com `construir_raios` e o shader a lê: 64 raios certos, por software e no PC da RTX 4050. O programa de fora continua sem: montar estrutura por ele é recusado |
| Traçado de raios (objetos de estado), sampler feedback, metacomandos, sessão protegida, sessão de cache de shader, `ID3D12Device11` em diante, listas `9` em diante | documentação do Direct3D 12 e as especificações em [DirectX-Specs](https://github.com/microsoft/DirectX-Specs) | recusado: interface com `E_NOINTERFACE`, método com `E_NOTIMPL`, e a consulta de recursos diz que não tem |
| Malhas (`DispatchMesh`) e taxa de sombreamento | idem | repassadas ao sistema; **nenhum programa de prova as desenhou** |
| Shaders DXIL | [DirectXShaderCompiler](https://github.com/microsoft/DirectXShaderCompiler) | o sistema já aceita; a Fruki só repassa |
| TLS, importação adiada, `GetProcAddress` e identidade do programa | [PE Format](https://learn.microsoft.com/en-us/windows/win32/debug/pe-format#delay-load-import-tables-image-only) | **operacionais**, com um módulo por vez: [TLS](#tls-do-módulo), [o resto](#o-que-o-programa-pergunta-sobre-si). Falta o `GetProcAddress` do que o próprio programa exporta |
| Camada de depuração (`D3D12GetDebugInterface`) | [documentação pública](https://learn.microsoft.com/en-us/windows/win32/api/d3d12/nf-d3d12-d3d12getdebuginterface) | controladores de configuração de Debug e DRED do sistema; detalhes abaixo |
| `DXGIGetDebugInterface1` | documentação pública do DXGI | recusado com o nome |
| `XGameSave`, os salvos | [docs.xbox.com](https://docs.xbox.com/reference/system/xgamesave/xgamesave_members) | [`salvos/`](salvos/README.md): pronta para quem compila a fonte; um programa já compilado ainda não chega nela |
| `XPersistentLocalStorage`, o armazenamento local | [docs.xbox.com](https://docs.xbox.com/reference/system/xpersistentlocalstorage/xpersistentlocalstorage_members) | [`salvos/`](salvos/README-local.md): idem |
| Iniciar, erros, threads e sistema do GDK | [docs.xbox.com](https://docs.xbox.com/reference/system/xgameruntimeinit/xgameruntimeinit_members) | [`base/`](base/README.md): idem |
| Mensagem, erro e texto na tela (`XGameUi`) | [docs.xbox.com](https://docs.xbox.com/reference/system/xgameui/xgameui_members) | [`ui/`](ui/README.md): idem; quem desenha é o anfitrião |
| Perfil local (`XUser`, sem conta) | [docs.xbox.com](https://docs.xbox.com/reference/system/xuser/xuser_members) | [`usuario/`](usuario/README.md): idem |
| HDR e apagar da tela (`XDisplay`) | [docs.xbox.com](https://docs.xbox.com/reference/system/xdisplay/xdisplay_members) | [`tela/`](tela/README.md): só informa; adiar é escolha do anfitrião |
| Controle do programa PC (`XInput` 1.3, 1.4, 9.1.0 e UAP) | [Microsoft Learn](https://learn.microsoft.com/windows/win32/xinput/xinput-game-controller-apis-portal) | `fruki programa`: estado, vibração, capacidades, bateria, teclas e áudio vão todos ao controle ativo, que o programa vê na posição 0, e só com a janela dele na frente. O que ficou vibrando para na próxima consulta. Falta provar com controle ligado |
| Outras partes do GDK para PC (entrada) | [GDK público](https://github.com/microsoft/GDK) | nada escrito |
| Reflex e Frame Generation | os SDKs públicos da NVIDIA, com a licença deles | nada escrito; Frame Gen ainda precisa de profundidade e vetores de movimento, que só o jogo tem |

### Controladores de diagnóstico de PC

A Fruki oferece `D3D12GetDebugInterface` por nome e ordinal 102, apenas para os IIDs de `ID3D12Debug` até 6 e `ID3D12DeviceRemovedExtendedDataSettings` até 2. Os controladores independentes do dispositivo são os do sistema, com referência COM e HRESULT preservados. A ausência das SDK Layers ou de uma versão devolve o erro real do sistema, sem instalar nada, sem criar objeto fictício. Outros IIDs, incluindo configuração de SDK e fábrica de dispositivo, são recusados. Não há chamada automática a métodos de ativação ou alteração de configurações. O programa que optar pelo diagnóstico deve configurar os controladores **antes de criar o dispositivo**, e pode incorrer no custo documentado do debug/DRED, conforme [Microsoft: Use DRED to diagnose GPU faults](https://learn.microsoft.com/en-us/windows/win32/direct3d12/use-dred).

Isso não expõe ainda `ID3D12InfoQueue` ou `ID3D12DeviceRemovedExtendedData` no dispositivo da Fruki; não recolhe breadcrumbs, não induz falhas, não prova diagnóstico de remoção nem ativa DRED por padrão. `GetDeviceRemovedReason` continua a devolver o resultado do sistema. Os testes novos comparam o HRESULT e a referência do controlador (sem ativação) e usam controladores sintéticos para simular sucesso, ausência de SDK Layers, IID indisponível e saída malformada. Sem lugar de saída (ela é opcional), a Fruki pergunta ao sistema com um lugar dela, solta a referência e devolve o código; o que o Windows responde nesse caso não foi conferido.

Para que serve hoje: um programa compilado em modo de depuração importa essa função, e sem ela nem abria. O HelloTriangle oficial, compilado com `_DEBUG`, parava em `d3d12.dll!#102`; agora desenha a tela inteira igual à do sistema, por software e sem as SDK Layers.

### Importação adiada de PC

`Imagem::ler` lê o diretório 13 só do arquivo e confere limites, nomes e ordinais. Quem liga as funções é o [próprio programa](https://learn.microsoft.com/en-us/cpp/build/reference/understanding-the-helper-function), na primeira chamada, com `LoadLibrary` e `GetProcAddress`; por isso só é aceita por quem responde também pelo `GetProcAddress`, como `fruki programa`. Os outros continuam a recusar antes de haver memória, com os nomes. Recusados sempre: endereços VA legados, mais de 1024 funções e a tabela já amarrada a uma DLL (`/BIND`), que daria ao programa os endereços do sistema sem perguntar.

## O que o programa pergunta sobre si

O Windows só conhece o `fruki.exe`. As respostas abaixo são nossas nas chamadas que o programa importa ou procura; as outras seguem para o Windows.

| Função | Resposta |
|---|---|
| `GetProcAddress` | a mesma que a tabela de importação daria. Antes, um programa que procurasse o `D3D12CreateDevice` assim recebia o do sistema, **sem aviso** |
| `GetModuleHandle(NULL)`, `GetModuleHandleEx` sem nome | a base do programa, e com ela os recursos dele |
| `GetModuleFileName(NULL)` | o caminho do programa: ele acha o que está ao lado de si |
| `GetCommandLine` | só o programa, entre aspas |
| `RtlPcToFileHeader` | a base do programa, para um endereço dele ([porquê](#exceções-do-módulo)) |

Não cobre o que uma DLL pergunta por ele: com a CRT em DLL, `argv` e `_pgmptr` ainda são os do `fruki.exe`. `GetModuleHandleEx` por endereço continua com o Windows, que não o acha: quem pergunta assim costuma devolver a alça a ele. Uma DLL que não seja do sistema é procurada ao lado do `fruki.exe`, e o D3D12 que ela pedir é o do Windows.

`prova/programa.cpp` faz 14 perguntas destas e dá 1 em todas quando carregado. Sozinho no Wine dá 13: ali o corte do nome não marca o erro que a folha manda. **Falta** o Windows real, sobretudo os recursos: a folha não diz que `FindResource` aceite uma imagem que o Windows não carregou.

## Dependências de um executável

`fruki.exe dependencias <exe>` lê a tabela de importação só do arquivo: não o mapeia, não o executa e não carrega nenhuma das bibliotecas. É para executáveis nossos ou autorizados. Mostra contagens; os nomes, só com `nomes` no fim, para a saída poder ser contada a outros sem dizer de que programa é.

| Grupo | Como se sabe | O que não prova |
|---|---|---|
| conjuntos de API | [`IsApiSetImplemented`](https://learn.microsoft.com/en-us/windows/win32/api/apiquery2/nf-apiquery2-isapisetimplemented) | a Microsoft avisa: nem arquivo, nem função, nem que a chamada dê certo |
| pasta do sistema | o arquivo existe | que seja da Microsoft, nem função, ordinal ou ABI |
| não comprovadas | o resto, e todo nome que seja um caminho | que falte: só que ninguém respondeu por ela |

As dos dois primeiros grupos já são do Windows: o `programa` as pede a ele, e a Fruki não as refaz. Os limites do carregador valem aqui também: o que ele não lê (.NET, importação adiada) sai como `ERRO`.

## FidelityFX

`fruki.exe programa <exe> efeitos <pasta>` atende os programas de PC que importam a [FidelityFX API](https://gpuopen.com/manuals/fidelityfx_sdk/getting-started/ffx-api/) da `amd_fidelityfx_loader_dx12.dll`. Quem calcula é a DLL oficial da AMD, por cima do Direct3D 12 da Fruki. Sem a pasta, as funções ficam faltando, com o nome, mesmo que haja uma DLL ao lado.

| | |
|---|---|
| Versão | [SDK 2.4.0](https://github.com/GPUOpen-LibrariesAndSDKs/FidelityFX-SDK/tree/v2.4.0), commit `7539ae8`. Só carregam as duas DLLs do `signedbin` dela com o SHA-256 escrito em `efeitos/src/dll.rs`; outra versão é recusada até ser provada |
| Funções | `ffxCreateContext(contexto, descritor, memória)`, `ffxDestroyContext(contexto, memória)`, `ffxQuery`, `ffxDispatch` e `ffxConfigure(contexto, descritor)`; devolvem 32 bits, zero é certo |
| Descritor | tipo de 64 bits e ponteiro para o próximo. A Fruki lê a corrente inteira antes de a passar |
| Aceitos | só o aumento de imagem: criar, consultas, imagem, máscara de reatividade e ajustes, com o backend de Direct3D 12, a versão escolhida e a versão dos cabeçalhos |
| Recusados, com o motivo no terminal | geração de quadros, redutor de ruído, cache de radiância, Vulkan, **Xbox**, funções de alocação do programa, tipo desconhecido ou repetido e corrente em círculo. O programa recebe o código da própria API: 2 pelo tipo, 6 pelo resto. Recusar tipo repetido é regra nossa: o contrato da AMD não diz qual deles vale, e a DLL dela, no caso provado, também recusou (código 1) |
| O que não se confere | os ponteiros. Supõe-se um programa de PC que cumpre o `ffx_api.h`; um ponteiro inválido derruba o processo, como com a DLL sozinha. **Não é proteção contra um programa desconhecido** |
| Licença | o `license.md` da SDK põe os cabeçalhos e o `signedbin` da 2.4.0 sob a MIT; redistribuir pede só o aviso. Mesmo assim nada da AMD está aqui: os números e a disposição foram escritos por nós a partir dos cabeçalhos, e `prova/efeitos.cpp` os confere contra eles |

**Provado por software**, com um programa nosso e os cabeçalhos oficiais: as versões 3.1.6 e 2.3.4 do FSR, escolhidas uma a uma, de 320x180 para 640x360, com quatro quadros cada. A imagem sai igual, byte a byte, com o Direct3D 12 do sistema e com o da Fruki, e a no máximo 1/255 da cena esperada. Não sobra objeto nenhum.

**Provado também na RTX 4050 Laptop** (driver 32.0.16.2147), com o pacote do `4b47f90`; resultado informado por quem rodou. As mesmas duas versões, com e sem a Fruki: somas `4b6dca7232e2787a` (3.1.6) e `eb50f54b34daeaf1` (2.3.4), iguais nos dois lados, e erro máximo de 1/255. As somas diferem das do Direct3D emulado, o que não é defeito: o que se compara são os dois lados na mesma máquina. Alocador do programa recusado com 6, sem ser chamado; descritor repetido, 6; 0 objetos vivos e nenhuma memória retida.

**Não provado:** HDR, movimento, a máscara de reatividade, desempenho, e o FSR 4, que a AMD não ofereceu a nenhuma das duas placas.

### O que falta para o Xbox

Os cabeçalhos públicos dizem que o Xbox existe na API, e pouco mais: o número `FFX_API_BACKEND_ID_XBOX`, separado do Direct3D 12 de PC, e a compilação com o GDK. As quatro funções e o cabeçalho dos descritores são comuns; que o binário do console os use sem mudança **não está provado**. Falta receber, com o GDK:

1. os descritores do backend do Xbox e a versão da SDK usada: o repositório público não os traz;
2. o que são, no console, o dispositivo, a lista de comandos e os recursos que vão nesses descritores. É o [bloqueio](#o-bloqueio-que-permanece) do `d3d12_xs.h`: sem ele a Fruki não os sabe passar à DLL de PC;
3. que efeitos o programa pede. Aqui só há o aumento de imagem.

Por isso o nome da biblioteca do console não é aceito como se fosse a de PC, e o número do Xbox é recusado.

## TLS do módulo

O Windows só dá um bloco de TLS por thread a quem ele mesmo carregou, e não há função pública para pedir um. O `fruki.exe` então reserva o começo do bloco **dele** e o empresta ao módulo, com o índice dele. O Windows continua criando e soltando os blocos; a Fruki copia o modelo do módulo em cada thread nova e repassa os avisos. Nenhum bloco de outra DLL é tocado, e o TEB não é lido.

| Apoio | De onde vem |
|---|---|
| diretório, modelo, índice, ordem e motivos dos avisos | [PE Format, ".tls Section"](https://learn.microsoft.com/en-us/windows/win32/debug/pe-format#the-tls-section) |
| `_tls_used` nosso, no lugar do da CRT | o mesmo texto: é o que quem usa TLS com o linker da Microsoft tem de fazer |
| a reserva cair no byte 0 | "Grouped Sections" do mesmo texto: a ordem é a do nome da seção |
| os avisos da CRT e do Rust continuarem na lista | **convenção das ferramentas, e não do Windows**: as seções `.CRT$XLA` a `.CRT$XLZ`. Não está no texto da Microsoft |

Por causa da última linha, o carregador lê o diretório que o Windows usou e confere começo, fim, índice, alinhamento e as duas pontas da lista. Se algo não for o esperado, recusa. Isso é da compilação do `fruki.exe`, e não muda com a versão do Windows.

Recusado com o motivo, antes de haver memória: mais de 64 KiB por thread, alinhamento acima de 64 bytes, um segundo módulo com TLS, e carregar com outras threads já criadas ou fora da inicial (as que existem não teriam o modelo). Um módulo que rodou fica na memória até o fim do processo: uma thread dele pode ainda não ter chegado ao primeiro aviso, e não há como saber.

Provado com módulos nossos, por software e num Windows de verdade: `carregador/tests/tls.rs` e `prova/tls_crt.cpp`. No Windows 11 Pro (build 26200), com o argumento `windows` e os binários do `2cb49c1`, deu código 0 e nada incompleto. Ali se provaram as duas coisas que o Wine 9 não faz: o alinhamento a 64 bytes, que [a Microsoft promete](https://learn.microsoft.com/en-us/cpp/cpp/align-cpp), e o aviso de fim do processo vindo do sistema. O `tls_crt.exe` deu o mesmo sozinho e carregado: 161 threads, 160 destrutores, 0 erros. É prova sintética: não diz nada de jogo.

## Exceções do módulo

| O que o programa faz | Resultado, por software |
|---|---|
| `__try`, `__except`, `__finally`, falta de página, `RaiseException`, em qualquer thread | **operacional**: a tabela de desempilhamento chega ao Windows por [`RtlAddFunctionTable`](https://learn.microsoft.com/en-us/windows/win32/api/winnt/nf-winnt-rtladdfunctiontable), feita para código que não veio do carregador dele |
| `throw` de C++, `exception_ptr` e `std::thread`, com a CRT estática | **operacional**, por software, também antes do `main` e entre threads |
| `throw` com a CRT em DLL | **para com `ERRO` e o motivo**, código 1 |
| `std::thread` com a CRT em DLL | funciona, se nada for lançado |

A pergunta é [`RtlPcToFileHeader`](https://learn.microsoft.com/en-us/windows/win32/api/winnt/nf-winnt-rtlpctofileheader), "the base address of the image that contains the specified PC value". O `throw` soma a base que volta aos endereços do tipo lançado. O Windows só procura entre os módulos que ele carregou, e para o programa volta nulo. Até 30/12/2026 a Fruki parava ali. Agora responde a base, porque é a verdade: o programa é uma imagem mapeada no processo, e o endereço está nela. As listas internas do Windows não são tocadas, e para outro endereço a resposta é a dele.

Com a CRT em DLL a pergunta sai de dentro da DLL e não passa por nós. Lançar no lugar dela exigiria um valor que a Microsoft [mostra mas chama de interno](https://devblogs.microsoft.com/oldnewthing/20100730-00/?p=13273), e a Fruki não o faz.

Provado com `carregador/tests/excecoes.rs` e, à mão, `prova/excecoes_crt.cpp` e `prova/programa.cpp`; todos também rodam sozinhos, como controle. Não provado: apanhar no programa uma exceção lançada dentro de uma DLL do sistema.

## Não tem fonte pública

Em novembro de 2026 a Microsoft abriu folhas de várias famílias do console. O mapa do que cada uma dá e do que lhe falta está em [contratos/CONTRATOS.md](contratos/CONTRATOS.md). Só uma tinha o contrato inteiro, a decodificação de Opus da XAPU, e está [escrita](audio-host/README-xapu.md). O que bloqueia, abaixo, continua.

| Peça | O que se sabe | Efeito |
|---|---|---|
| **Direct3D 12 do Xbox (`d3d12_x`)**: tabelas, estruturas, funções próprias | a Microsoft entrega o GDK com as extensões do Xbox [só a parceiros licenciados](https://github.com/microsoft/GDK), e a documentação dessas APIs gráficas [fica sob NDA](https://learn.microsoft.com/en-us/gaming/gdk/docs/gdk-dev/development-downloads/access-resources). Há [exemplos públicos](https://github.com/microsoft/Xbox-GDK-Samples) (MIT) que rodam no console: mostram a fonte que chama a API, mas incluem `d3d12_xs.h` e `gxdk.h`, que não vêm no repositório (commit `b1e77b6`) | **bloqueia**: sem as tabelas não há como responder ao programa |
| **Shaders já compilados para o console** | o conjunto de instruções RDNA 2 [é público](https://www.amd.com/system/files/TechDocs/rdna2-shader-instruction-set-architecture.pdf); o invólucro, os metadados e a ligação com os recursos não são | **bloqueia**: dá para ler a instrução, não para saber a que recurso ela se refere |
| Bibliotecas de sistema do console | [parte tem folha pública](contratos/CONTRATOS.md); a forma de exportar, não; o nome da DLL, só o da `xgameruntime.dll` | bloqueia o carregamento |
| Pacote e proteção do jogo | - | **fora do projeto**: a Fruki não abre, não contorna e não procura caminho |

Observar o jogo do dono por fora (o que aparece na tela, tempos, memória, FPS) é autorizado e serve para **comparar qualidade**. Não dá as tabelas nem o invólucro dos shaders.

## O bloqueio que permanece

Nada do que a Fruki oferece muda isto: `ID3D12Device10`, listas novas, `Fence1`, DXGI e diagnóstico são API de PC. Mais bancada sintética também não. Um programa compilado para o console para em quatro pontos, nesta ordem. Eles vêm da documentação e dos exemplos públicos. No jogo, só a dependência de bibliotecas do console foi confirmada, pelos metadados declarados; **proteção e shaders não foram examinados**, e nada se conclui sobre eles:

1. o pacote é protegido, e abri-lo está fora do projeto;
2. o módulo importa bibliotecas do console (`d3d12_xs` e as do sistema dele), sem comportamento documentado;
3. as chamadas gráficas seguem o `d3d12_xs.h`, que não é público: sem ele não se sabe em que tabelas e estruturas diferem das do `d3d12.h`, e responder com as de PC seria chute;
4. shader já compilado para a placa do console não entra: o Direct3D do PC só aceita DXIL e DXBC. Se os do jogo vêm assim, não se sabe.

Os quatro têm a mesma saída legítima, a de baixo. Num jogo **de PC** nenhum existe; ali o que falta ao carregador é pouco (`throw` com a CRT em DLL, as DLLs do próprio programa), e quem carrega um programa protegido tem de ser o Windows, não a Fruki.

## O que destrava

O plano, passo a passo, está em [PLANO.md](PLANO.md). Uma destas, e é decisão do dono do projeto:

1. acesso licenciado ao GDK com as extensões do Xbox, dentro do que o contrato dele permitir publicar;
2. documentação que a Microsoft venha a abrir.

O alvo continua a ser o Xbox.

Sem isso a Fruki continua sendo um runtime de D3D12 de PC, e não se deve chamar de jogável.
