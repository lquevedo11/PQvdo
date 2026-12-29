# Roteiro para a RTX 4050

Só a cena de prova da Fruki. Não abre jogo, não instala nada, não mexe em driver nem em configuração do Windows. Não precisa de administrador. Só escreve nas pastas `saida` e `telas`, onde for chamado, e, se trocar um atalho na `janela`, em `%LOCALAPPDATA%\Fruki\controle.txt`.

Construir antes, como no [CONSTRUIR.md](CONSTRUIR.md). Num notebook com duas placas a Fruki escolhe a de maior desempenho; a linha `placa:` diz qual. Para forçar: `--placa 4050`.

    fruki.exe conferir saida --placa 4050 > conferir.txt
    fruki.exe ensaio telas --placa 4050 > ensaio.txt
    fruki.exe janela --placa 4050

| Passo | Certo | O que só esta placa responde |
|---|---|---|
| `conferir` | `memória: própria da placa`, as três linhas `fruki, …: imagem idêntica`, `envios: 33 recursos idênticos`, e `CERTO` | criar textura na memória do PC numa placa com memória própria, e cópia assíncrona de verdade |
| `ensaio` (não encostar no teclado) | `CERTO`. `VSync ligado` perto da taxa da tela, `desligado` bem acima | se o VSync muda mesmo a taxa: por software ele não muda |
| `janela`, teclado | F9 e F10 abrem e fecham; Espaço abre a gaveta; Esc fecha primeiro a gaveta | leitura e FPS exibido num monitor real |
| `janela`, controle | o direcional esquerdo gira a cena. Com o painel completo não gira; com o rápido continua girando. No DualSense o touchpad abre o completo; no Xbox, F10 e escolher um botão | **nenhum controle físico foi testado até hoje** |

Com controle, vale olhar: trocar um atalho, usar o novo, fechar, abrir de novo e ver se ficou; Xbox e DualSense ligados juntos, um de cada vez; fechar o painel com B segurado; tirar e pôr o cabo com um botão apertado; Alt+Tab com o direcional empurrado; DualSense por cabo com e sem o Steam aberto. Em nenhum caso a cena pode girar ou o painel abrir sozinho.

O que devolver: `conferir.txt` e `ensaio.txt`. Têm nome da placa, memória e versão do driver, e nada de caminho, usuário ou conta. Se der `ERRO`, a linha diz onde.
