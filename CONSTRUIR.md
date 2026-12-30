# Construir e verificar

Nada compilado fica no repositório. São dois passos: gerar o que o cargo embute, depois compilar.

## Ferramentas de referência

| | versão |
|---|---|
| Rust | 1.97.0, alvo `x86_64-pc-windows-msvc` |
| clang-cl, llvm-lib, lld-link | 18.1.3 |
| DXC | 1.8.2502.11 |
| Bibliotecas e cabeçalhos | SDK do Windows 10/11 e CRT do MSVC, em `INCLUDE` e `LIB` |

No Windows: um "x64 Native Tools Command Prompt", com o LLVM no `PATH`, chamando `bash` do Git. **Só foi rodado no Linux até agora**; o caminho do Windows usa os mesmos argumentos, mas ninguém o rodou.

## Passos

    export DXC=dxc
    bash prova/fazer.sh
    export RUSTFLAGS="-C target-feature=+crt-static -C link-arg=/Brepro -C link-arg=/DEBUG:NONE --remap-path-prefix=$PWD=fruki --remap-path-prefix=$HOME/.cargo/registry/src=crates"
    cargo build --release --locked -p fruki --target x86_64-pc-windows-msvc

Com as ferramentas da tabela, o mesmo commit dá o mesmo `fruki.exe`, byte a byte, em qualquer pasta: `/Brepro` tira a data, `/DEBUG:NONE` tira o arquivo de símbolos, que leva a pasta, e os `remap` tiram os caminhos da máquina.

`fazer.sh` escreve `gerado/` (fora do git) e compara com `prova/gerado.sha256`. Com as versões da tabela os nove arquivos saem idênticos, byte a byte. Com outras o hash muda sem que nada esteja errado, e quem decide é o `conferir`.

## Aceitação

| Comando | Tem de dar |
|---|---|
| `cargo test --release --locked -p fruki-core -p fruki-contrato -p fruki-carregador -p fruki-entrada -p fruki-efeitos` | tudo passa, em qualquer sistema (depois do `fazer.sh`: o carregador é provado com o módulo) |
| `cargo test --release --locked -p fruki-carregador -p fruki-d3d12 -p fruki-efeitos -p fruki --target x86_64-pc-windows-msvc` | tudo passa, no Windows, com um D3D12 qualquer. A prova do TLS diz o que ficou incompleto; no Windows, rodada com o argumento `windows` e o `tls_crt.exe` ao lado, nada pode ficar |
| `python3 prova/padroes_rdna2.py <gfx10SwizzlePattern.h>` | `450 padrões da AMD, 0 diferentes` |
| `cd video && cargo test --release --locked` | 4 testes passam, em qualquer sistema |
| `python3 http/construir-linux.py <libHttpClient> <saída>` | nove `PASS` e `FRUKI_HTTP_LOOPBACK_OK` ([Windows](http/TESTE.md)) |
| `fruki.exe dependencias gerado/tls.bin nomes` | `kernel32.dll` presente, `prova.dll` não comprovada, código 0 |
| `fruki.exe programa excecoes_crt.exe`, feito como diz `prova/excecoes_crt.cpp` | `__except: 1`, depois `ERRO` com o limite, código 1 |
| `fruki.exe programa tls_crt.exe`, feito como diz `prova/tls_crt.cpp` | `161 threads, 160 destrutores, 0 erros`, código 0 |
| `fruki.exe programa efeitos.exe efeitos <pasta>`, feito como diz `prova/efeitos.cpp`, com o [`Kits/FidelityFX` do commit `7539ae8`](https://github.com/GPUOpen-LibrariesAndSDKs/FidelityFX-SDK/tree/7539ae8b6568ad29ed78a753404351daf3b5cca7/Kits/FidelityFX) (2.4.0); a pasta é o `signedbin` | `CERTO`, código 0, e as mesmas somas do `efeitos.exe` sozinho |
| `fruki.exe conferir saida` | última linha `CERTO`, código 0 |
| `fruki.exe transbordo` | `CERTO`, código 0, numa placa com memória própria. Numa que divide a do PC: `NÃO PROVADO`, código 3 |
| `fruki.exe interfaces pso` | `CERTO`, código 0. Num driver sem biblioteca de pipelines, ou que recuse prioridade a um bloco ou recurso: `NÃO PROVADO`, código 3 |
| `fruki.exe device10` | `CERTO`, código 0. Num sistema sem `ID3D12Device10`: `NÃO PROVADO`, código 3 |
| `prova/multithreading/aceitar.sh` | `CERTO`, código 0: 0 pontos diferentes nos três momentos, e 0 objetos da Fruki vivos. O que ele pede está no começo do arquivo; **só foi rodado no Linux**, com o Wine |
| `fruki.exe dxgi` | `CERTO`, código 0 (abre janelas pequenas por alguns segundos) |
| `fruki.exe medir medidas` | `CERTO`, código 0: o instrumento e a igualdade. Os tempos não têm certo nem errado. `NÃO MEDIDO`, código 3: pouca memória livre ou cargas diferentes |
| `fruki.exe cache pso` | `CERTO`, código 0: cada caminho leu e criou o que devia. Os tempos não têm certo nem errado. `NÃO MEDIDO`, código 3: sem versão do driver ou sem biblioteca |
| `fruki.exe teto tetos` | `CERTO`, código 0: os quatro lados fizeram o mesmo trabalho sob o teto. `NÃO MEDIDO`, código 3: não fizeram, uma oferta nunca chegou, ou a pressão não foi a combinada |
| `fruki.exe ensaio telas` | última linha `CERTO`, código 0 (abre uma janela por alguns segundos) |

## Origem desta branch

Nasce do commit `4a8e882` da `fruki-core-original`, com o núcleo inteiro em `nucleo/`, hoje em `a62dc29` **mais** quatro arquivos e duas linhas no `lib.rs`, entregues pelo Foguetero e ainda não levados para lá. Para conferir que não há outra diferença:

    git diff --stat a62dc29^{tree} HEAD:nucleo

Para trazer uma versão nova do núcleo: `git merge -X subtree=nucleo <commit>`.
