# Guia para o launcher Padre Quevedo: Polar 0.2.6 e 0.3.0

Para a conversa que cuida do código do launcher no Alienware. Nada do launcher foi mudado aqui. Nenhuma destas versões foi testada dentro do jogo.

## Onde está cada versão

| Versão | Lugar | O que tem |
| --- | --- | --- |
| 0.2.6 | OneDrive, `POLAR/Polar 0.2.6/Polar-0.2.6.zip` | Pacote completo, com as bibliotecas. Sem assinatura ainda. |
| 0.2.6, 0.3.0 | GitHub `lquevedo11/PQvdo`, um ramo por versão: `polar-<versão>` | `programas/Polar-<versão>-ryzen.zip` e `-intel.zip`, sem as bibliotecas da NVIDIA, AMD, Intel e Microsoft. |

O repositório não tem Releases. Para achar versões, liste os ramos `polar-*` e procure os zips em `programas/` do ramo.

## SHA-256

| Arquivo | SHA-256 |
| --- | --- |
| Polar-0.2.6.zip (OneDrive, 225.707.226 bytes) | `15717f5570cfbc57a04201f6a38aef0a2fa5ae8c9acecd3df8732111f0ed09c6` |
| Polar-0.2.6-ryzen.zip | `8d4b4092e3e35bc41d477e229b9dd116280e9ea4e7249d880f1baa2042a7d1d1` |
| Polar-0.2.6-intel.zip | `9a236bd673f672995d83c0fea513fef91de4a6588d3ae77bae4e3c7241d43312` |
| Polar-0.3.0-ryzen.zip | `1d58523ff5188a9dcd1ecd4d9bde07204d91fa72df62ebf119ee668572cfbc00` |
| Polar-0.3.0-intel.zip | `ffef54d2fba7563aacb9003826da96178f79e7f2eb43c7a57ec47d6d33552a12` |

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

## Chaves para desligar peças

No `larp-ambiente.ini`, uma por linha.

| Chave | O que desliga | Versões |
| --- | --- | --- |
| `LARP_THIN_THREADS=2` | Volta de 4 para 2 tradutores no Alienware | 0.3.0 |
| `LARP_CARD_HEAP_AHEAD=0` | Memória da placa separada antes da hora | 0.3.0 |
| `LARP_OCCLUSION=0` | Teste de visibilidade em AVX2 | 0.3.0 |
| `LARP_SPINFIX=0` | Esperas curtas refeitas | 0.3.0 |
| `LARP_CARD_RESERVE=0` | Memória da placa pedida como mínimo | 0.3.0 |
| `LARP_DRIVER_THREADS=0` | Trabalho do driver em um núcleo só | 0.3.0 |
| `LARP_CAS_TO_LOCK_ADD=0`, `LARP_DIV4_PATCH=0`, `LARP_FAST_TANF=0`, `LARP_FAST_SCAN_4DA9EC0=0` | Trechos do jogo trocados, um por um | 0.2.6, 0.3.0 |

`LARP_RAY_DETAIL=light` liga o ray tracing leve na 0.3.0. É melhor mudar no F10, porque a variável trava a opção no menu.

Teste rápido, sem versão nova: na 0.2.5 ou 0.2.6 do Alienware, `LARP_THIN_THREADS=4` liga os quatro tradutores.
