# Roteiro para a RTX 4050

Só a cena de prova da Fruki. Não abre jogo, não instala nada, não mexe em driver nem em configuração do Windows. Não precisa de administrador. Só escreve nas pastas `saida` e `telas`, onde for chamado, e, se trocar um atalho na `janela`, em `%LOCALAPPDATA%\Fruki\controle.txt`.

Usar o `fruki.exe` pronto da branch `fruki-bancada-rtx4050`, depois de conferir o SHA-256, ou construir como no `CONSTRUIR.md`. Rodar numa pasta só dele, nunca na de um jogo: uma `dxgi.dll` ou `d3d12.dll` de mod ao lado entraria no lugar da do Windows. Usar o Prompt de Comando (`cmd`): o `>` do PowerShell antigo estraga os acentos.

Num notebook com duas placas a Fruki escolhe a de maior desempenho; a linha `placa:` diz qual. Com `--placa 4050`, como abaixo, qualquer outra placa dá `ERRO` e nada roda.

    fruki.exe conferir saida --placa 4050 > conferir.txt
    fruki.exe ensaio telas --placa 4050 > ensaio.txt
    fruki.exe transbordo --placa 4050 > transbordo.txt
    fruki.exe janela --placa 4050

| Passo | Certo | O que só esta placa responde |
|---|---|---|
| `conferir` | `memória: própria da placa`, as três linhas `fruki, …: imagem idêntica`, `envios: 33 recursos idênticos`, e `CERTO` | criar textura na memória do PC numa placa com memória própria, e cópia assíncrona de verdade |
| `transbordo` | `CERTO`; ver abaixo | a reserva de memória do PC de ponta a ponta |
| `ensaio` (não encostar no teclado) | `CERTO`. `VSync ligado` perto da taxa da tela, `desligado` bem acima | se o VSync muda mesmo a taxa: por software ele não muda |
| `janela`, teclado | F9 e F10 abrem e fecham; Espaço abre a gaveta; Esc fecha primeiro a gaveta | leitura e FPS exibido num monitor real |
| `janela`, controle | o direcional esquerdo gira a cena. Com o painel completo não gira; com o rápido continua girando. No DualSense o touchpad abre o completo; no Xbox, F10 e escolher um botão | **nenhum controle físico foi testado até hoje** |

Com controle, vale olhar: trocar um atalho, usar o novo, fechar, abrir de novo e ver se ficou; Xbox e DualSense ligados juntos, um de cada vez; fechar o painel com B segurado; tirar e pôr o cabo com um botão apertado; Alt+Tab com o direcional empurrado; DualSense por cabo com e sem o Steam aberto. Em nenhum caso a cena pode girar ou o painel abrir sozinho.

## O transbordo

`transbordo` usa uma textura de 256 KB, duas vezes, na mesma placa. Leva poucos segundos, e nunca mais de 30. Não enche memória nenhuma e não muda o orçamento do Windows.

1. `[sem teto]`: o controle. Tem de ficar na placa.
2. `[com teto]`: a admissão recusa na placa pedidos de mais de 64 KB. O teto só muda essa resposta: orçamento, uso, RAM e commit que aparecem são os do sistema, e a `folga real` mostra que caberia. Quem decide sobre a RAM é o `FrukiSpill` de sempre.

| Última linha | Código | Quer dizer |
|---|---|---|
| `CERTO` | 0 | reservou, criou na memória do PC (`heap tipo 4, memória 1`, dito pelo sistema), leu idêntico, e só liberou depois das duas cercas |
| `NÃO PROVADO: …` | 3 | a política mandou esperar, com o motivo. Não é defeito, e também não é prova. Fechar programas e repetir |
| `ERRO: …` | 1 | falha do driver, com o código, ou uma regra quebrada |

A reserva pendente tem de ser 0 antes, 262144 com o recurso vivo, mesmo depois de medir de novo, e 0 no fim, com watermark sempre 0. O uso no DXGI pode nem mudar: 256 KB cabem no que o driver já tinha separado.

Isto **não** prova o transbordo com a placa cheia de verdade, nem com muitos recursos, nem o quanto custa em velocidade.

O que devolver: `conferir.txt`, `ensaio.txt` e `transbordo.txt`. Têm nome da placa, memória, versão do driver e o número que o Windows dá à placa até reiniciar (LUID), e nada de caminho, usuário ou conta. Se der `ERRO`, a linha diz onde.
