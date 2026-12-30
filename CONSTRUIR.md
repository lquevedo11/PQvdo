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

Desde a entrega 0853 aparecem também a opção `audio-host` (`Cargo.toml`, `lib.rs`) e `tests/audio_host.rs`.

Para trazer uma versão nova do núcleo: `git merge -X subtree=nucleo <commit>`.

## Áudio host (opt-in, ainda sem entrada do runtime)
A feature `audio-host` do `fruki-core` disponibiliza a API segura
`fruki_core::fruki_audio`; a feature de mesmo nome do app Windows propaga essa
escolha. Sem a feature não há dependência nativa, não se executa o build.rs do
áudio nem se precisa de Opus/CRT adicional. A biblioteca independente
`audio-host/rust` continua fora do workspace padrão; requer o patch Rust
host e a revisão da XAPU. O app não liga imports PE a esse código nem chama
o decoder automaticamente: não existe entrada de áudio comprovada no runtime.

Com o arquivo estático próprio construído como indica `audio-host/rust/README.md`
e Opus 1.5.2 da fonte pública fixada, Linux:
```sh
FRUKI_AUDIO_LIB_DIR=/caminho/lib-linux cargo test --locked -p fruki-core --features audio-host --test audio_host
```
No alvo Windows x64, use CRT estático compatível, SDK/CRT autorizados e
`FRUKI_AUDIO_LIB_DIR` apontando para a biblioteca x64; a prova pode ser
compilada com `--target x86_64-pc-windows-msvc --no-run`, sem executá-la.
A feature não é um decoder Bink, não promete playback e não comprova
compatibilidade Xbox ou jogo.

A pasta do Opus que o `build-host.sh` pede sai do tarball oficial com
`audio-host/construir-opus.sh linux|win64 <opus-1.5.2.tar.gz> <pasta nova>`.

Em 30/12/2026, feito assim: core com áudio 1/1 e fronteira Rust 3/3, em Linux e no
Windows x64 por Wine; `fruki.exe` com a opção compila. Windows real, não.
