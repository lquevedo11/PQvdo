# Guia do launcher Padre Quevedo

Para quem for continuar o launcher ou montar uma Polar que ele consiga instalar. Vale para o launcher **1.1.0** (24/12/2026).

Este repositório é público. O código do launcher **não** está aqui: fica no PC do dono, junto com a chave de assinatura. O endereço da pasta de atualização também fica fora daqui. Não publique nenhum dos três sem ele pedir.

O [GUIA-LAUNCHER-POLAR.md](GUIA-LAUNCHER-POLAR.md) explica as versões da Polar, e a parte dele sobre a 0.4.0 é a referência para dar suporte a ela. Onde os dois discordarem sobre o launcher, vale este:

- **Publicar uma Polar não pede mais assinatura.** Basta o zip completo na raiz da pasta de atualização.
- **Não troque o `polar.json` e o `.sig` por um que aponte para a 0.2.6.** Quem os lê é só o launcher de 22/12, que procura `vodka-intel.exe` e `vodka-ryzen.exe` no zip e daria erro. Eles ficam apontando para o `Ponte-launcher-antigo.zip`, que atualiza esse launcher.
- **A 0.2.6 e a 0.3.0 não têm `precompile`.** A preparação delas é `prepare-shaders`.

## Como a atualização funciona

A pasta de atualização fica no OneDrive e só o dono grava nela. O botão "Atualizar Polar for Padre Quevedo":

1. lista os arquivos da pasta;
2. pega o `Polar-X.Y.Z.zip` de versão mais alta e instala, se for mais novo que o instalado;
3. pega o `PadreQuevedo-X.Y.Z.exe` de versão mais alta e troca o próprio launcher, se for mais novo.

| Arquivo na pasta | Para que serve | Assinado |
| --- | --- | --- |
| `Polar-X.Y.Z.zip` | A Polar. Basta subir o zip. | Não |
| `PadreQuevedo-X.Y.Z.exe` | O launcher. | Sim, no fim do próprio arquivo |
| `polar.json`, `polar.json.sig`, `Ponte-launcher-antigo.zip` | Só para o launcher de 22/12/2026, que ainda não se atualiza sozinho. Ficam fixos. | Sim |

Launchers anteriores a 22/12 não têm o botão: abre-se o `PadreQuevedo-X.Y.Z.exe` uma vez e ele toma o lugar do antigo.

## Como o zip da Polar precisa ser

- Nome exato: `Polar-0.3.0.zip`. Com sufixo (`-intel`, `-ryzen`, `-teste`) o launcher ignora.
- Tudo na raiz do zip ou dentro de **uma** pasta só (`Polar 0.3.0/`).
- Os dois programas, lado a lado: `polar-intel.exe` e `polar-ryzen.exe`. O launcher fica com o do processador e apaga o outro. Um `polar.exe` único também serve, e aí vale para todos.
- As bibliotecas junto: `D3D12`, `dlss`, `fsr`, `mfg`, `streamline`, `xess`, `SDL3.dll` e `shader-replace`. Pelo botão, o launcher não roda o `get-runtimes.ps1`.
- Nada de `cache`, `data`, `logs`, `mods` nem arquivo do jogo.

Os zips da pasta `programas` deste repositório são por processador e sem bibliotecas. Eles servem para baixar à mão, não para o botão.

Processadores aceitos: Intel Core de 12ª geração em diante e Core 5 210H (programa `intel`); Ryzen de mesa 5000, 7000 e 9000 (programa `ryzen`). Nos outros o launcher recusa.

## O que o launcher faz ao instalar

1. Baixa o zip, retomando se a conexão cair, e confere o tamanho.
2. Faz backup dos saves.
3. Extrai em `versoes\polar-vX.Y.Z` e renomeia o programa para `vodka.exe`. O nome é fixo porque o ajuste da NVIDIA e o reaproveitamento dos shaders dependem dele.
4. Reaproveita o cache de shaders das versões anteriores com hard links. São mais de 200 mil arquivos: leva alguns minutos.
5. Ativa a versão. A anterior continua instalada, para voltar.

O launcher usa estes comandos do programa: `run`, `prepare-shaders` e `nvprofile`. Também lê do próprio exe a tabela de opções do F10. Se um deles mudar, o launcher precisa mudar junto.

O nome mostrado é só "Polar X.Y.Z", nunca com a base entre parênteses.

## Situação de cada versão

| Polar | No botão do launcher |
| --- | --- |
| 0.2.5 | Funciona. Instalação testada para Intel e Ryzen. |
| 0.2.6 | Funciona. Instalação testada para Intel e Ryzen. |
| 0.3.0 | Mesmo formato da 0.2.6. Falta montar o zip completo e testar. |
| 0.4.0 | **Não funciona ainda.** O motor é outro. |

**Não suba `Polar-0.4.0.zip` na pasta por enquanto.** O launcher pegaria essa por ser a mais alta e daria erro, sem cair na 0.3.0.

## O que falta para a 0.4.0

O funcionamento está no outro guia. No launcher, falta:

- Reconhecer o pacote novo, sem `polar-<processador>.exe`. Hoje há um zip por processador, então falta decidir como escolher o certo.
- Depois de extrair, chamar `PREPARAR.cmd "<pasta do jogo>"`, mostrar o andamento e avisar do espaço (o LEIA-ME pede uns 30 GB).
- Jogar pelo `bin\polar.exe -skipToIIS` com o ambiente que o `JOGAR.cmd` monta, no lugar de `run <jogo>`.
- Copiar o save antes do `PREPARAR`, sem levar o `settings.ini` antigo, para valerem os ajustes de fábrica.
- Não reaproveitar o cache das outras versões.
- Tratar as opções do F10 à parte. O launcher lê a tabela do exe da camada, e aqui isso não foi verificado.

`bin\polar.exe`, `bin\render.pack` e `bin\render.pipelines` saem do jogo de cada um. Nunca entram em zip nem em repositório.

## Mudar a versão do launcher

O launcher é um programa em Go com a interface em HTML (WebView2). No PC do dono:

1. Aumentar `versaoLauncher` em `src/exe/atualizar.go`.
2. A página se edita em `src/modelo.html`, `src/app.js` e `src/estilo.css`. Rodar `python build.py` em `src` e copiar `index.html` e `Installer.html` para `src/exe/web/`.
3. Em `src/exe`: `go test ./...` e `go build -trimpath -ldflags "-H windowsgui -s -w" -o PadreQuevedo.exe .`
4. Assinar: `go run ./cmd/empacotar -chave <chave> -launcher PadreQuevedo.exe -saida PadreQuevedo-X.Y.Z.exe`. Ele recusa se o nome não bater com a versão.
5. O dono sobe o `PadreQuevedo-X.Y.Z.exe` na pasta.

Sem a chave não dá para lançar um launcher novo: os instalados recusam o arquivo.

## Regras da casa

- Quem testa o jogo é o dono.
- Fazer backup antes de mexer em saves e ajustes.
- Textos do launcher em português do Brasil, curtos.
