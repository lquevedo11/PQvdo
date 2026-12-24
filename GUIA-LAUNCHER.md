# Guia do launcher Padre Quevedo

Para quem for continuar o launcher ou montar uma Polar que ele consiga instalar. Vale para o launcher **1.2.0** (24/12/2026).

Este repositório é público. O código do launcher **não** está aqui: fica no PC do dono, junto com a chave de assinatura. Não publique nenhum dos dois sem ele pedir.

O [GUIA-LAUNCHER-POLAR.md](GUIA-LAUNCHER-POLAR.md) explica as versões da Polar, e a parte dele sobre a 0.4.0 é a referência para dar suporte a ela. Onde os dois discordarem sobre o launcher, vale este:

- **Publicar uma Polar não pede mais assinatura.** Basta subir os zips no ramo da versão.
- **O OneDrive parou em 24/12/2026.** Ele só guarda a passagem dos launchers antigos para o 1.2.0. Não troque nada lá, nem o `polar.json`.
- **A 0.2.6 e a 0.3.0 não têm `precompile`.** A preparação delas é `prepare-shaders`.

## Como a atualização funciona

**A regra:** o que está neste repositório chega a todo launcher 1.2.0 ou mais novo. Nada é trocado à mão nos PCs.

| O quê | Onde subir | Assinado |
| --- | --- | --- |
| Polar | ramo `polar-X.Y.Z`, pasta `programas`: `Polar-X.Y.Z-intel.zip` e `Polar-X.Y.Z-ryzen.zip` | Não |
| Launcher | ramo `main`, pasta `launcher`: `PadreQuevedo-X.Y.Z.exe` | Sim, no fim do próprio arquivo |

Em Versões, a pessoa escolhe a Polar numa lista com todas as deste repositório que servem no processador dela, a mais nova primeiro. O botão instala a escolhida e, se houver launcher mais novo, troca o launcher também. Apagar o ramo tira a versão da lista; quem já instalou continua com ela.

A versão do nome do zip precisa ser a mesma do ramo. O GitHub recusa arquivo de mais de 100 MB, então os zips vão sem as bibliotecas.

Launchers antigos: o de 22/12 e o 1.1.0 ainda olham o OneDrive, onde o mesmo botão os troca pelo 1.2.0. Os anteriores a 22/12 não têm o botão: abre-se o `PadreQuevedo-1.2.0.exe` uma vez e ele toma o lugar do antigo.

## Como o zip da Polar precisa ser

- Nome exato: `Polar-0.3.0.zip`, com os dois processadores, ou `Polar-0.3.0-intel.zip` e `Polar-0.3.0-ryzen.zip`, um para cada. O launcher pega o do processador do PC. Qualquer outro sufixo ele ignora.
- Tudo na raiz do zip ou dentro de **uma** pasta só (`Polar 0.3.0/`).
- O programa se chama `polar-intel.exe` ou `polar-ryzen.exe`. No zip com os dois, o launcher fica com o do processador e apaga o outro.
- As bibliotecas (`D3D12`, `dlss`, `fsr`, `mfg`, `streamline`, `xess`, `SDL3.dll`) podem vir junto. Se faltar a pasta `D3D12`, o launcher roda o `scripts/get-runtimes.ps1` do pacote.
- Nada de `cache`, `data`, `logs`, `mods` nem arquivo do jogo.

Processadores aceitos: Intel Core de 12ª geração em diante e Core 5 210H (programa `intel`); Ryzen de mesa 5000, 7000 e 9000 (programa `ryzen`). Nos outros o launcher recusa.

## O que o launcher faz ao instalar

1. Baixa o zip do GitHub, retomando se a conexão cair, e confere o tamanho.
2. Faz backup dos saves.
3. Extrai em `versoes\polar-vX.Y.Z` e renomeia o programa para `vodka.exe`. O nome é fixo porque o ajuste da NVIDIA e o reaproveitamento dos shaders dependem dele.
4. Aponta a versão para os shaders e pipelines que já existem no PC (ver abaixo).
5. Ativa a versão. A anterior continua instalada, para voltar.

O launcher usa estes comandos do programa: `run`, `prepare-shaders` e `nvprofile`. Também lê do próprio exe a tabela de opções do F10. Se um deles mudar, o launcher precisa mudar junto.

O nome mostrado é só "Polar X.Y.Z", nunca com a base entre parênteses.

## Situação de cada versão

| Polar | Instalação pelo launcher 1.2.0 |
| --- | --- |
| 0.2.5 | Testada para Intel e Ryzen. Neste repositório só há o zip do Ryzen: falta o `Polar-0.2.5-intel.zip`. |
| 0.2.6 | Testada para Intel e Ryzen, a partir deste repositório. |
| 0.3.0 | Testada para Intel. |
| 0.4.0 | Testada para Intel, do zip ao programa pronto: 10 minutos. |

Isso é a instalação. No jogo, quem confirma é o dono.

## Shaders e pipelines: o launcher aponta, a versão decide

A versão nova sempre recebe o que já existe no PC, e é ela que confere e recompila só o que não serve.

- **0.2.x e 0.3.0:** o launcher passa o cache e as listas da versão com mais pipelines, com hard links. Na primeira vez são mais de 200 mil arquivos: leva alguns minutos.
- **Motor novo (0.4.0 em diante):** todas usam a mesma pasta de cache. O programa confere placa, driver, Direct3D e programas de cada pipeline guardado.
- **Das antigas para a 0.4.0:** só a lista `created-pipelines.bin` serve, e o launcher a passa. Os shaders já compilados são de outro formato.
- **Pacote gráfico (`render.pack`):** o launcher entrega o da versão anterior, e o `PREPARAR.cmd` compara o número dele com o `PACOTE` que a versão pede.

**Regra para quem monta a Polar:** mudou o `larp-pack` ou a pasta `shader-replace`? Aumente o `PACOTE` no `PREPARAR.cmd`. Sem isso, a versão nova usa o pacote gráfico antigo. Não mudou? Deixe o número igual, e ninguém espera os 10 minutos de novo.

## Como o launcher trata a 0.4.0

Ele reconhece o motor novo pelo `bin\polar_motor.dll`.

- Ao instalar, pede a pasta do jogo e 30 GB livres, e roda `PREPARAR.cmd "<pasta do jogo>"`. O registro fica em `preparar.log`, nos logs do launcher.
- **O `bin\polar.exe` é o próprio jogo.** Não tem `run` nem `--help`: qualquer chamada abre o jogo. O launcher nunca pergunta nada a ele.
- Para jogar, chama `bin\polar.exe -skipToIIS` com o ambiente do `JOGAR.cmd`. Valem, nesta ordem, `bin\polar-ambiente.ini`, o `larp-ambiente.ini` da pasta da Polar e o do launcher.
- Os saves são copiados uma vez, na primeira instalação, e seguem separados dos das outras versões. O `settings.ini` começa pelo `ajustes.ini` do pacote. Tudo isso fica fora da pasta da versão, e apagar a versão não leva os saves.
- As opções do F10 são lidas da tabela dentro do `polar_motor.dll`.
- O ajuste automático por máquina não mexe nela: valem os ajustes de fábrica do pacote.

`bin\polar.exe`, `bin\render.pack` e `bin\render.pipelines` saem do jogo de cada um. Nunca entram em zip nem em repositório.

## Mudar a versão do launcher

O launcher é um programa em Go com a interface em HTML (WebView2). No PC do dono:

1. Aumentar `versaoLauncher` em `src/exe/atualizar.go`.
2. A página se edita em `src/modelo.html`, `src/app.js` e `src/estilo.css`. Rodar `python build.py` em `src` e copiar `index.html` e `Installer.html` para `src/exe/web/`.
3. Em `src/exe`: `go test ./...` e `go build -trimpath -ldflags "-H windowsgui -s -w" -o PadreQuevedo.exe .`
4. Assinar: `go run ./cmd/empacotar -chave <chave> -launcher PadreQuevedo.exe -saida PadreQuevedo-X.Y.Z.exe`. Ele recusa se o nome não bater com a versão.
5. O `PadreQuevedo-X.Y.Z.exe` vai para a pasta `launcher` do ramo `main`.

Sem a chave não dá para lançar um launcher novo: os instalados recusam o arquivo.

## Regras da casa

- Quem testa o jogo é o dono.
- Fazer backup antes de mexer em saves e ajustes.
- Textos do launcher em português do Brasil, curtos.
