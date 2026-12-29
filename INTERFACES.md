# O que falta para um jogo, e que fonte legítima existe

A Fruki só usa interface com documentação pública. Esta lista diz o que falta para carregar um jogo de console e onde a documentação para. Nada aqui foi testado com jogo. Em 29/12/2026 a página de acesso da Microsoft foi relida e diz o mesmo; o documento da AMD não respondeu daqui e não foi reaberto.

O que já roda pela Fruki, sem mudar o programa: exemplos oficiais de [DirectX-Graphics-Samples](https://github.com/microsoft/DirectX-Graphics-Samples) (MIT, commit `6cbc15a`), compilados à parte e só para teste; não estão aqui. Por software:

| Exemplo | Pela Fruki |
|---|---|
| HelloWindow, HelloTriangle, HelloTexture, HelloBundles, HelloFrameBuffering, D3D12DynamicIndexing | a tela inteira igual à do sistema, ponto a ponto |
| HelloConstBuffers, D3D12PredicationQueries | desenham; têm movimento, e a comparação foi só a olho |
| D3D12ExecuteIndirect | abre e fecha, mas aqui não desenha **nem no sistema**: não prova o desenho |
| D3D12Multithreading | **não abre**: pede `ID3D12Device10` |

## Tem fonte pública, falta escrever

| Peça | Fonte | Situação |
|---|---|---|
| `ID3D12Device2` em diante, listas `1` em diante, malhas, traçado de raios, `ExecuteIndirect` completo | documentação do Direct3D 12 e as especificações em [DirectX-Specs](https://github.com/microsoft/DirectX-Specs) | recusado com `E_NOINTERFACE` |
| Shaders DXIL | [DirectXShaderCompiler](https://github.com/microsoft/DirectXShaderCompiler) | o sistema já aceita; a Fruki só repassa |
| TLS, importação adiada e `GetProcAddress` do módulo | especificação "PE Format"; como o Windows liga o TLS de um módulo que não foi ele que carregou não é documentado. Entrar como `d3d12.dll` e `dxgi.dll` ao lado do programa deixa isso com o Windows | recusado com o nome do que faltou; a outra entrada ainda não existe |
| Camada de depuração (`D3D12GetDebugInterface`, `DXGIGetDebugInterface1`), `IDXGIFactory7`, `IDXGISwapChain4` | documentação do Direct3D 12 e do DXGI | recusado com o nome |
| Partes do GDK para PC (entrada, armazenamento, usuário) | [GDK público](https://github.com/microsoft/GDK) | nada escrito |
| Reflex e Frame Generation | os SDKs públicos da NVIDIA, com a licença deles | nada escrito; Frame Gen ainda precisa de profundidade e vetores de movimento, que só o jogo tem |

## Não tem fonte pública

| Peça | O que se sabe | Efeito |
|---|---|---|
| **Direct3D 12 do Xbox (`d3d12_x`)**: tabelas, estruturas, funções próprias | a Microsoft entrega o GDK com as extensões do Xbox [só a parceiros licenciados](https://github.com/microsoft/GDK), e os exemplos dele [ficam sob NDA](https://learn.microsoft.com/en-us/gaming/gdk/docs/gdk-dev/development-downloads/access-resources) | **bloqueia**: sem as tabelas não há como responder ao programa |
| **Shaders já compilados para o console** | o conjunto de instruções RDNA 2 [é público](https://www.amd.com/system/files/TechDocs/rdna2-shader-instruction-set-architecture.pdf); o invólucro, os metadados e a ligação com os recursos não são | **bloqueia**: dá para ler a instrução, não para saber a que recurso ela se refere |
| Bibliotecas de sistema do console | nomes aparecem na tabela de importação de um módulo; o comportamento não é documentado | bloqueia o carregamento |
| Pacote e proteção do jogo | - | **fora do projeto**: a Fruki não abre, não contorna e não procura caminho |

Observar o jogo do dono por fora (o que aparece na tela, tempos, memória, FPS) é autorizado e serve para **comparar qualidade**. Não dá as tabelas nem o invólucro dos shaders.

## O que destrava

Uma destas, e é decisão do dono do projeto:

1. acesso licenciado ao GDK com as extensões do Xbox, dentro do que o contrato dele permitir publicar;
2. documentação que a Microsoft venha a abrir;
3. mudar o alvo para um programa D3D12 de PC, que a Fruki já sabe carregar em parte.

Sem isso a Fruki continua sendo um runtime de D3D12 de PC, e não se deve chamar de jogável.
