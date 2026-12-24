# Guia para o launcher Padre Quevedo: Polar 0.2.6, 0.3.0 e 0.4.0

Para a conversa que cuida do código do launcher no Alienware. Nada do launcher foi mudado aqui. Nenhuma destas versões foi testada dentro do jogo.

## Onde está cada versão

| Versão | Lugar | O que tem |
| --- | --- | --- |
| 0.2.6 | OneDrive, `POLAR/Polar 0.2.6/Polar-0.2.6.zip` | Pacote completo, com as bibliotecas. Sem assinatura ainda. |
| 0.2.6, 0.3.0, 0.4.0 | GitHub `lquevedo11/PQvdo`, um ramo por versão: `polar-<versão>` | `programas/Polar-<versão>-ryzen.zip` e `-intel.zip`, sem as bibliotecas da NVIDIA, AMD, Intel e Microsoft. |

O repositório não tem Releases. Para achar versões, liste os ramos `polar-*` e procure os zips em `programas/` do ramo.

## SHA-256

| Arquivo | SHA-256 |
| --- | --- |
| Polar-0.2.6.zip (OneDrive, 225.707.226 bytes) | `15717f5570cfbc57a04201f6a38aef0a2fa5ae8c9acecd3df8732111f0ed09c6` |
| Polar-0.2.6-ryzen.zip | `8d4b4092e3e35bc41d477e229b9dd116280e9ea4e7249d880f1baa2042a7d1d1` |
| Polar-0.2.6-intel.zip | `9a236bd673f672995d83c0fea513fef91de4a6588d3ae77bae4e3c7241d43312` |
| Polar-0.3.0-ryzen.zip | `1d58523ff5188a9dcd1ecd4d9bde07204d91fa72df62ebf119ee668572cfbc00` |
| Polar-0.3.0-intel.zip | `ffef54d2fba7563aacb9003826da96178f79e7f2eb43c7a57ec47d6d33552a12` |
| Polar-0.4.0-ryzen.zip | `0841d92bf68622f39651d34df07175cbad0e29babc09b933562605af00e2d930` |
| Polar-0.4.0-intel.zip | `ad44dbbc1034843a44ee5d78478366afc51f12ff6bf8810efa49dfc6aeddc61d` |

## Publicar a 0.2.6 para o launcher atualizar sozinho

A chave de assinatura fica no Alienware e não sai de lá.

1. Baixe e extraia o `Polar-0.2.6.zip` do OneDrive e confira o SHA-256.
2. Assine no projeto do launcher:
   `go run ./cmd/empacotar -chave "<caminho da polar.key neste PC>" -versao 0.2.6 -pasta "<pasta Polar 0.2.6>" -saida "<saída>" -notas "<texto>"`
3. Suba primeiro o zip que o `empacotar` gerou, depois `polar.json`, e por último `polar.json.sig`.
4. Só então o launcher enxerga a versão nova. Guarde uma cópia dos dois arquivos antigos antes de trocar.

## 0.2.6 e 0.3.0: iguais à 0.2.5 para o launcher

- Programas `polar-ryzen.exe` e `polar-intel.exe`, chamados com `run`, `precompile` e `nv-profile`.
- Os shaders prontos da 0.2.5 servem nas duas. Não apague nem refaça a cache.
- No zip do GitHub, as bibliotecas vêm de `scripts\get-runtimes.ps1` (parâmetro `-Destination`), que baixa do fabricante e confere.

## 0.4.0: funciona de outro jeito

É o motor do LarpSandwich Native. Não existem `run`, `precompile` nem `nv-profile`.

```
Polar 0.4.0\
  PREPARAR.cmd   JOGAR.cmd   ajustes.ini   game-dir.txt (feito pelo PREPARAR)
  bin\polar-preparar.exe   bin\polar_motor.dll   bin\polar-ambiente.ini
  bin\tools\larp-pack.exe   bin\tools\shader-replace\
  bin\D3D12\  bin\dlss\  bin\xess\          bibliotecas, baixadas pelo PREPARAR
  bin\polar.exe  bin\render.pack  bin\render.pipelines   feitos do jogo de cada um: nunca distribuir
  data\7952987A\   saves e settings.ini       cache\       logs\play.log
```

1. **Preparar sem perguntas:** `PREPARAR.cmd "<pasta do jogo>"`. Código 0 é sucesso. Leva de 5 a 15 minutos na primeira vez e pula o que já está pronto. O andamento sai no texto: `programs: 2000 of 98000, ...`.
2. **Compilar os shaders antes de jogar (opcional):** `bin\polar.exe` com `LARP_PC_RENDER_COMPILE=<processadores>`, `LARP_GAME_DIR`, `LARP_DATA_DIR`, `LARP_CACHE_DIR`, `LARP_NO_MODS=1` e `LARP_LOG=info`. Pode parar e continuar depois.
3. **Jogar:** `JOGAR.cmd`, ou direto `bin\polar.exe -skipToIIS` com as variáveis que o `JOGAR.cmd` monta. Antes, tire do ambiente toda variável `LARP_*` que sobrou.
4. **Está pronta?** Existem `bin\polar.exe`, `bin\render.pack` e `bin\render.pipelines`, e `bin\render.pack.version` diz `7`.
5. **Saves:** o formato é o mesmo. Copie a pasta `7952987A`, com o jogo fechado, em vez de apontar as duas versões para o mesmo lugar.
6. **Cache:** a das outras versões não serve aqui, nem a daqui nas outras.
7. O jogo precisa ser a versão 1.0.2.1. O `polar-preparar.exe` confere e recusa outra.

## Chaves para desligar peças

No `larp-ambiente.ini`, uma por linha.

| Chave | O que desliga | Versões |
| --- | --- | --- |
| `LARP_THIN_THREADS=2` | Volta de 4 para 2 tradutores no Alienware | 0.3.0 |
| `LARP_CARD_HEAP_AHEAD=0` | Memória da placa separada antes da hora | 0.3.0 |
| `LARP_OCCLUSION=0` | Teste de visibilidade em AVX2 | 0.3.0, 0.4.0 |
| `LARP_SPINFIX=0` | Esperas curtas refeitas | 0.3.0, 0.4.0 |
| `LARP_CARD_RESERVE=0` | Memória da placa pedida como mínimo | 0.3.0, 0.4.0 |
| `LARP_DRIVER_THREADS=0` | Trabalho do driver em um núcleo só | 0.3.0, 0.4.0 |
| `LARP_CAS_TO_LOCK_ADD=0`, `LARP_DIV4_PATCH=0`, `LARP_FAST_TANF=0`, `LARP_FAST_SCAN_4DA9EC0=0` | Trechos do jogo trocados, um por um | 0.2.6, 0.3.0, 0.4.0 |

`LARP_RAY_DETAIL=light` liga o ray tracing leve na 0.3.0 e na 0.4.0. É melhor mudar no F10, porque a variável trava a opção no menu.

Teste rápido, sem versão nova: na 0.2.5 ou 0.2.6 do Alienware, `LARP_THIN_THREADS=4` liga os quatro tradutores.
