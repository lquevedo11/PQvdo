# FRUKI

Runtime próprio para programas Direct3D 12. **Protótipo: não roda jogo nenhum.**

| Pasta | O que é | Quem mantém |
|---|---|---|
| `nucleo/` | `fruki-core`: memória, fila de streaming, telemetria, menu, ajustes, pacotes (subtree da branch `fruki-core-original`) | Foguetero |
| `contrato/` | o que o runtime promete a quem decide a memória, e a ponte com a `fruki-core` | os dois |
| `carregador/` | leitor e mapeador de módulos PE x64 | runtime |
| `d3d12/` | objetos COM com a disposição pública do `d3d12.h`, e o apresentador com o painel | runtime |
| `app/` | `fruki.exe`: conferência, janela e menu | runtime |
| `prova/` | a cena de teste, em C++ e HLSL nossos | runtime |

## Contrato

`fruki_contrato::Politica`, uma por dispositivo, dada em `fruki_d3d12::usar_politica`:

- `colocar(&Pedido, medir) -> Onde`: só para buffer ou textura que a placa apenas lê. `medir()` pergunta ao sistema na hora e deve ser chamada com a trava de quem decide na mão, depois de ler o `committed_sequence`.
- depois vem sempre `criado(&Pedido, Onde)` ou `desfeito(id)`. Alvos, escrita e blocos vão direto ao `criado`.
- `liberado(id)`: depois que a memória voltou ao sistema.
- `enviado(&Epocas, &Epocas)`: até onde foi enviado e concluído, por tipo de fila. Várias filas do mesmo tipo dividem um relógio que nunca adianta.
- Um pânico tira a política de cena, e tudo volta a nascer na placa.

`Admissao` liga isto ao `FrukiMemory`: o que não cabe no orçamento nasce na memória do PC, com a mesma imagem. O runtime **não** sabe que recurso cada lista usa (tabelas de descritores não dizem), então `note_use` só serve a recursos da própria Fruki; nos do programa vale a regra do D3D12, de soltar só o que a placa já largou.

`FrukiStreamScheduler` e `FrukiContent` ainda não têm quem os chame: faltam, no runtime, um pedido de streaming e um manifesto de verdade.

## O que o runtime recusa

Interfaces além de `ID3D12Device` e `ID3D12GraphicsCommandList` (`E_NOINTERFACE`), objetos divididos entre processos (`E_NOTIMPL`); no carregador, TLS, importação adiada e .NET. O que falta de importação vem numa lista só.

## Ajustes do menu

| Ajuste | Estado |
|---|---|
| VSync | aplicado e confirmado pelo intervalo que o `Present` recebeu |
| API gráfica | só DirectX 12, que é a que existe |
| Frame Gen, Reflex | sem backend: fora do menu |
| Distância, veículos, pedestres | dependem de um jogo carregado: fora do menu |
| Controle | o modelo existe na `fruki-core`; falta ler o aparelho |

## Verificar

    fruki.exe conferir            a cena pelo D3D12 do sistema e pela Fruki, byte a byte
    fruki.exe ensaio <pasta>      usa o menu com teclas e confere a tela
    fruki.exe janela              a cena com o menu: F9 e F10

Como construir, com que versões, e o que tem de dar certo: [CONSTRUIR.md](CONSTRUIR.md).
