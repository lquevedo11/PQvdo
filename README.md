# FRUKI

Runtime próprio para programas Direct3D 12. **Protótipo: não roda jogo nenhum.**

| Pasta | O que é | Quem mantém |
|---|---|---|
| `nucleo/` | `fruki-core`: memória, fila de streaming, telemetria, menu, ajustes, pacotes (subtree da branch `fruki-core-original`) | Foguetero |
| `contrato/` | o que o runtime promete a quem decide a memória, e a ponte com a `fruki-core` | os dois |
| `carregador/` | leitor e mapeador de módulos PE x64 | runtime |
| `d3d12/` | objetos COM com a disposição pública do `d3d12.h`, e o apresentador com o painel | runtime |
| `entrada/` | controles: o que é do menu, o que é do jogo, e nunca os dois | runtime |
| `app/` | `fruki.exe`: conferência, janela e menu | runtime |
| `prova/` | a cena de teste, em C++ e HLSL nossos | runtime |

## Contrato

`fruki_contrato::Politica`, uma por dispositivo, dada em `fruki_d3d12::usar_politica`:

- `colocar(&Pedido, medir) -> Option<Onde>`: só para buffer ou textura que a placa apenas lê. `medir()` pergunta ao sistema na hora e deve ser chamada com a trava de quem decide na mão, depois de ler o `committed_sequence`.
- `None` em `colocar` é "agora não", e só vale para `Prefetch`. O que o programa cria é sempre `Visible`.
- `pc(medir)`: como está a memória do PC. Sem resposta, `Prefetch` não anda.
- depois vem sempre `criado(&Pedido, Onde)` ou `desfeito(id)`. Alvos, escrita e blocos vão direto ao `criado`.
- `liberado(id)`: depois que a memória voltou ao sistema.
- `enviado(&Epocas, &Epocas)`: até onde foi enviado e concluído, por tipo de fila. Várias filas do mesmo tipo dividem um relógio que nunca adianta.
- Um pânico tira a política de cena, e tudo volta a nascer na placa.

`Admissao` liga isto ao `FrukiMemory`: o que não cabe no orçamento nasce na memória do PC, com a mesma imagem. O runtime **não** sabe que recurso cada lista usa (tabelas de descritores não dizem), então `note_use` só serve a recursos da própria Fruki; nos do programa vale a regra do D3D12, de soltar só o que a placa já largou.

### Envios

`fruki_d3d12::Envios` executa o `FrukiStreamScheduler`: `pedir(chave, classe, descrição, dados)` e, a cada quadro, `quadro()`.

- Cria o recurso, passando pela `Politica` com a classe do pedido, e enche-o pela fila de cópia. No máximo `por_vez` bytes por chamada.
- `complete` só depois de a placa **terminar** a cópia, e não no envio como o núcleo permite: até lá a chave não repete e ninguém recebe um recurso pela metade.
- Sem lugar, ou sem memória, o pedido volta com `retry` e nada se perde. Recusado pelo D3D12, é entregue como erro e os outros seguem.
- O recurso chega em `COMMON`, sem precisar de barreira.

Quem chama hoje é só o `conferir`. Um programa carregado faz as próprias cópias, e a Fruki não tem como saber a prioridade delas.

`FrukiContent` ainda não tem quem o chame: falta um manifesto de verdade.

### Controle

`fruki_entrada::Entrada` recebe a leitura crua e devolve o que é do menu e o que é do jogo. O programa carregado só tem o `XInputGetState` da Fruki, que mostra o segundo.

- Com painel aberto, trocando atalho, sem foco ou com um atalho apertado, o jogo vê o controle parado.
- O que estava apertado nesse momento só volta a valer depois de solto, botão por botão, inclusive ao religar o controle, voltar o foco ou mudar de fonte.
- Trocar atalho: conflito, desistência, 10 s sem apertar, ou perder foco ou controle guardam o antigo. F10 no teclado abre e fecha sempre.
- Uma fonte só. Se há algum controle XInput, o DualSense direto não conta: com o Steam Input o mesmo aparelho aparece nos dois.

Limites: num par, o jogo vê o primeiro botão até o segundo chegar (um botão só não tem isso); com um Xbox e um DualSense ligados sem Steam, só o Xbox vale; um programa que carregue o XInput por conta própria escapa do filtro; sem vibração; atalhos não são guardados entre execuções; o DualSense por Bluetooth só funciona no modo simples, em que ele começa.

## O que o runtime recusa

Interfaces além de `ID3D12Device` e `ID3D12GraphicsCommandList` (`E_NOINTERFACE`), objetos divididos entre processos (`E_NOTIMPL`); no carregador, TLS, importação adiada e .NET. O que falta de importação vem numa lista só.

## O que funciona e o que falta

Por software quer dizer: provado no D3D12 emulado, sem placa física.

| Opção | Estado | Onde aparece |
|---|---|---|
| VSync | **operacional**, por software: vale o intervalo que o `Present` recebeu | menu |
| API gráfica | **operacional**, só DirectX 12. Vulkan não existe | menu |
| Atalhos do controle | **operacional** com controle simulado; nenhum físico testado | menu |
| FPS nativo e exibido, tempos, memória | **operacional**, por software | painéis |
| Painel rápido, painel completo e gaveta | **operacional**, por software | F9, F10, Espaço |
| Leitura de Xbox (XInput) e DualSense (Raw Input) | escrita, **nunca ligada a um aparelho** | - |
| Envios com prioridade | **operacional**, por software; sem jogo que os use | - |
| Frame Gen, NVIDIA Reflex | pendente: nada escrito | fora do menu |
| Distância, veículos, pedestres | pendente: dependem de um jogo carregado | fora do menu |
| Resolução, texturas, perfil de memória | pendente | fora do menu |
| Pacotes e edição Ultimate | pendente: só com manifesto e direito legítimos | fora do menu |

O que impede carregar um jogo: [INTERFACES.md](INTERFACES.md). Roteiro da primeira placa física: [TESTE-RTX4050.md](TESTE-RTX4050.md).

## Verificar

    fruki.exe conferir            a cena pelo D3D12 do sistema e pela Fruki, byte a byte
    fruki.exe ensaio <pasta>      usa o menu com teclas e confere a tela
    fruki.exe janela              a cena com o menu: F9 e F10

Como construir, com que versões, e o que tem de dar certo: [CONSTRUIR.md](CONSTRUIR.md).
