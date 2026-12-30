# Plano até a integração autorizada

O alvo não mudou, e nada aqui promete um jogo jogável. A bancada sintética de PC está encerrada: o que ela podia provar, provou ([README](README.md)). O que falta está em [INTERFACES.md](INTERFACES.md#o-bloqueio-que-permanece).

A ordem é a da importância. **A parte 1 decide se há jogo; a parte 2 não a substitui.**

## 1. Depende de licença ou do titular

| Passo | De quem | O que resolve | Pronto quando |
|---|---|---|---|
| **1.1 Autorização do titular do jogo**, por escrito | quem tem os direitos do jogo | o pacote protegido. A licença do GDK é da Microsoft e trata das ferramentas dela; não contar com ela para o conteúdo de outra empresa | o papel diz qual versão, em que máquinas e o que pode ser publicado |
| **1.2 Entregável do titular** | o mesmo | depende do que vier (abaixo) | um módulo que se possa carregar sem contornar nada |
| **1.3 GDK com as extensões do Xbox** | Microsoft | as tabelas do `d3d12_xs.h` e o comportamento das bibliotecas do console | acesso concedido e as perguntas de baixo respondidas |

O que pedir ao titular, do melhor para o pior:

1. uma versão de PC: os bloqueios 2, 3 e 4 deixam de existir, e 1.3 deixa de ser preciso;
2. uma versão de desenvolvimento sem proteção, com os shaders em HLSL ou DXIL: sobram o 2 e o 3, e 1.3 é obrigatório;
3. o mesmo, só com shaders já compilados para o console: sobra também o 4. Antes de aceitar, confirmar que o GDK documenta o invólucro deles.

O que a Microsoft pede, pelas páginas públicas dela: [18 anos, assinar um NDA e estar num país com que ela negocie](https://developer.microsoft.com/en-US/games/partner); e que a pessoa faça parte de uma [organização já aceita como parceira, com contrato do GDK](https://learn.microsoft.com/en-us/gaming/gdk/docs/gdk-dev/development-downloads/access-resources), não uma conta pessoal (página arquivada: confirmar). Os contratos **não foram lidos**; convém alguém da área ler antes de assinar.

Perguntar à Microsoft **antes** de assinar:

- o contrato permite implementar essas interfaces num programa de PC que não é da Microsoft?
- o que for escrito a partir da documentação sob NDA pode ser publicado, e como?
- quem leu essa documentação pode continuar escrevendo o código público?

Este repositório é público. Até haver resposta por escrito, nada sob NDA entra aqui, nem resumido, e quem o ler não escreve código aqui.

**Se 1.1 for negado, a execução do jogo para.** Não há caminho técnico no lugar dela.

## 2. Dá para fazer com documentação pública

Só o carregador. Serve a programas de PC já, e qualquer módulo que venha a ser autorizado pode precisar.

| Passo | Estado de hoje | Como | Pronto quando |
|---|---|---|---|
| **2.1 Variáveis por thread (TLS)** | recusado antes de reservar memória | o [formato PE](https://learn.microsoft.com/en-us/windows/win32/debug/pe-format#the-tls-section) descreve modelo, índice e avisos. O `fruki.exe` reserva um pedaço do próprio TLS e o empresta ao módulo; o Windows cuida das threads. Um só módulo, com tamanho máximo; acima disso, recusa | valores iniciais, destrutores e avisos certos em threads do programa, e recusa testada |
| **2.2 Exceções de C++** | **defeito**: um programa que lança uma exceção morre sem aviso | `RtlPcToFileHeader` [só procura entre os módulos que o Windows carregou](https://learn.microsoft.com/en-us/windows/win32/api/winnt/nf-winnt-rtlpctofileheader), e o nosso não é um. Responder a essa importação com a base do módulo; com a CRT em DLL não basta, e isso tem de ser recusado ou resolvido | lançar e apanhar funciona com a CRT estática; com a outra, o limite está escrito |

O 2.1 foi experimentado num rascunho, por software: 160 threads, 160 destrutores, nenhum erro. **Não está no runtime.** No 2.2, a causa é inferida: a função devolve nulo para o nosso módulo e a morte é silenciosa; a correção não foi experimentada.

Importação adiada continua recusada com os nomes. `GetProcAddress` e a identidade do módulo ficam para quando um programa autorizado pedir.

## 3. O que não fazer

- mais interfaces ou bancadas de D3D12 de PC sem um programa autorizado que precise delas;
- adivinhar tabelas do `d3d12_xs.h`, ou responder com as de PC;
- traduzir shader do console sem documentação do invólucro;
- abrir pacote, contornar proteção, usar material vazado ou código de outros ports.

## Ordem

1. O dono do projeto decide se pede 1.1, e a quem. Só isso aproxima do jogo.
2. Em paralelo, 2.1 e depois 2.2, um de cada vez.
3. Com 1.1 e 1.2 respondidos, decide-se 1.3 e se refaz este plano: até lá, prazo ou desempenho seria invenção.
