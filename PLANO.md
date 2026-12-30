# Plano até a integração autorizada

O alvo não mudou, e nada aqui promete um jogo jogável. A parte pública está encerrada: o que as bancadas sintéticas podiam provar, provaram ([README](README.md)). O que falta está em [INTERFACES.md](INTERFACES.md#o-bloqueio-que-permanece).

A ordem é a da importância. **A parte 1 decide se há jogo; a parte 2 não a substitui.**

## Direção

Decidida pelo dono do projeto: **o alvo é o Xbox**, com Direct3D 12 nativo e código só da Fruki. Hustler, Suspect, Tequila e Vodka servem de norte pelo que as notas públicas deles descrevem; nenhum código, binário ou tabela deles entrou aqui. É uma decisão de desenho, e não diz que algo já funcione.

"Nativo" quer dizer que os comandos vão para o Direct3D 12 do Windows. A Fruki não redesenha a cena: quem a desenha é o programa.

| Direção | O que já existe | O que falta |
|---|---|---|
| Direct3D 12 nativo | `d3d12/`: objetos nossos por cima dos do sistema, provados com programas de PC | o que o console tem de diferente |
| Preparar antes os recursos autorizados | `Envios` e a fila por prioridade do núcleo; cache de pipelines em arquivo, **desligado** (não ganhou do caminho direto nas medidas) | quem diga o que vem a seguir. Um programa carregado não diz, e hoje só os nossos testes chamam os `Envios` |
| Memória adaptativa em 6 GB | `Politica`, `Admissao` e a reserva na memória do PC. Seguem o orçamento que o Windows dá na hora, sem 6 GB escrito em lugar nenhum | prova com a memória da placa cheia de verdade |
| Renderizador separado da compatibilidade | a separação de baixo | a camada do Xbox |

Fronteiras, pelo que cada pasta importa:

| Fronteira | Estado |
|---|---|
| `nucleo/` não conhece Direct3D, Windows nem jogo | **real** |
| `contrato/`: o `d3d12/` pergunta onde um recurso nasce e não sabe quem decide | **real** |
| `carregador/` e `d3d12/` não se conhecem; só o `app/` os liga, nome por nome | **real** |
| `d3d12/` não tem nada do console | **real** |
| compatibilidade com o Xbox: entre o carregador e o `d3d12/`, traduz as chamadas do console para as públicas | **não existe**, nem vazia. Só nasce com os contratos A e B, e onde o C permitir |

### O próximo marco

Um só, com os contratos A e B assinados e os entregáveis de baixo na mão: **o trecho autorizado do Xbox desenha o quadro de referência pela Fruki, na RTX 4050 de 6 GB.** Está cumprido quando, em duas execuções seguidas:

- toda importação e toda chamada do trecho teve resposta implementada, e nenhuma foi fingida;
- a imagem bate com a de referência, na tolerância combinada **antes** com o titular (são placas diferentes: igualdade exata pode não ser possível);
- o dispositivo não foi removido, e no fim há 0 objetos da Fruki vivos e 0 memória retida;
- o uso da placa ficou dentro do orçamento que o Windows deu.

FPS e tempo de carga não entram neste marco. Se um item falhar, o marco não está cumprido, e o relato diz qual.

## 1. Depende de licença ou do titular

| Passo | De quem | O que resolve | Pronto quando |
|---|---|---|---|
| **1.1 Autorização do titular do jogo**, por escrito | quem tem os direitos do jogo | o pacote protegido. A licença do GDK é da Microsoft e trata das ferramentas dela; não contar com ela para o conteúdo de outra empresa | o papel diz qual versão, em que máquinas e o que pode ser publicado |
| **1.2 Entregável do titular** | o mesmo | depende do que vier (abaixo) | um módulo que se possa carregar sem contornar nada |
| **1.3 GDK com as extensões do Xbox** | Microsoft | as tabelas do `d3d12_xs.h` e o comportamento das bibliotecas do console | acesso concedido e as perguntas de baixo respondidas |

O que pedir ao titular, do melhor para o pior:

1. uma versão de desenvolvimento do programa do Xbox, sem proteção, com os shaders em HLSL ou DXIL: sobram os bloqueios 2 e 3, e 1.3 é obrigatório;
2. o mesmo, só com shaders já compilados para o console: sobra também o 4. Antes de aceitar, confirmar que o GDK documenta o invólucro deles.

O que a Microsoft pede, pelas páginas públicas dela: [18 anos, assinar um NDA e estar num país com que ela negocie](https://developer.microsoft.com/en-US/games/partner); e que a pessoa faça parte de uma [organização já aceita como parceira, com contrato do GDK](https://learn.microsoft.com/en-us/gaming/gdk/docs/gdk-dev/development-downloads/access-resources), não uma conta pessoal (página arquivada: confirmar). Os contratos **não foram lidos**; convém alguém da área ler antes de assinar.

Perguntar à Microsoft **antes** de assinar:

- o contrato permite implementar essas interfaces num programa de PC que não é da Microsoft?
- o que for escrito a partir da documentação sob NDA pode ser publicado, e como?
- quem leu essa documentação pode continuar escrevendo o código público?

Este repositório é público. Até haver resposta por escrito, nada sob NDA entra aqui, nem resumido, e quem o ler não escreve código aqui.

**Se 1.1 for negado, a execução do jogo para.** Não há caminho técnico no lugar dela.

### O que falta receber

Nada disto foi pedido nem recebido. Enquanto a coluna do meio estiver vazia, a integração não começa.

| Contrato | Tem de dizer, por escrito | Sem ele |
|---|---|---|
| **A. Titular do jogo** | que versão pode ser executada e adaptada, para que uso, em que máquinas, por quem, e o que pode ser publicado | não se abre, não se carrega, não se testa |
| **B. GDK com as extensões do Xbox** | acesso às extensões, e permissão para implementar essas interfaces num programa de PC | as chamadas gráficas e as bibliotecas do console ficam sem resposta |
| **C. Publicação** (cláusula de A e de B, ou à parte) | o que do trabalho pode ficar neste repositório público, e se quem leu material sob NDA pode escrever nele | o trabalho autorizado vai para um repositório privado, com outras pessoas |

| Entregável, com A assinado | Vem de | Para quê |
|---|---|---|
| 1. O programa do Xbox sem proteção, na forma que o Windows carregue sozinho e chamando a Fruki por ligação comum | titular, que tem o fonte | tira do caminho o pacote, o carregador e o limite das exceções de C++ |
| 1b. Se não der: um módulo PE x64 com relocações, sem importação adiada, com o TLS nos [limites](INTERFACES.md#tls-do-módulo) e sem `throw` | titular | o que o carregador de hoje aceita |
| 2. Os shaders em HLSL ou DXIL, com as assinaturas de raiz | titular | o Direct3D do PC não aceita os do console |
| 3. A lista das bibliotecas do console que o programa usa, e para quê | titular | saber o tamanho do trabalho antes de prometer |
| 4. Um trecho pequeno que rode sozinho e a imagem certa dele | titular | dizer "certo" com base em alguma coisa |
| 5. `d3d12_xs.h`, a documentação dele e a das bibliotecas da lista | Microsoft, com B | implementar sem adivinhar |

A primeira etapa depois disso é o [próximo marco](#o-próximo-marco), com o item 4. Só então há o que estimar.

## 2. Dá para fazer com documentação pública

Só o carregador. Serve a programas de PC já, e qualquer módulo que venha a ser autorizado pode precisar.

| Passo | Estado de hoje | Como | Pronto quando |
|---|---|---|---|
| **2.1 Variáveis por thread (TLS)** | **feito**, com limites; provado num Windows 11 | [INTERFACES.md](INTERFACES.md#tls-do-módulo) | pronto |
| **2.2 Exceções** | as estruturadas, **feitas, por software**; as de C++, **impedidas** | [INTERFACES.md](INTERFACES.md#exceções-do-módulo) | as de C++, só com uma via documentada ou com o programa carregado pelo próprio Windows |

O 2.2 fecha o que a documentação pública dá ao carregador. As exceções de C++ passam a ser mais um motivo para pedir ao titular uma versão que o Windows carregue sozinho.

Importação adiada continua recusada com os nomes. `GetProcAddress` e a identidade do módulo ficam para quando um programa autorizado pedir.

## 3. O que não fazer

- mais interfaces ou bancadas de D3D12 de PC sem um programa autorizado que precise delas;
- adivinhar tabelas do `d3d12_xs.h`, ou responder com as de PC;
- traduzir shader do console sem documentação do invólucro;
- abrir pacote, contornar proteção, usar material vazado;
- pôr aqui componente de outro projeto, a não ser que a documentação não baste e que a licença pública e a proveniência dele estejam conferidas, com o aviso que a licença pede. Até hoje entrou um: o [layout de texturas de RDNA2](TEXTURAS-RDNA2.md).

## Ordem

1. O dono do projeto decide se pede 1.1, e a quem. Só isso aproxima do jogo.
2. Com 1.1 e 1.2 respondidos, decide-se 1.3 e se refaz este plano: até lá, prazo ou desempenho seria invenção.
