# FRUKI: interface de áudio interna Rust/C++ opt-in

Este crate não usa o renderer, não é parte do workspace principal e não registra DLLs/imports de console. Não altera `app`, `carregador`, `d3d12` ou o launcher. A revisão de `cdb4a1262d695737440e27a50a1a3f8b5d108f0e` mostra que o `app/src/main.rs` só chama os caminhos gráficos/PE; não existe entrada de áudio autorizada por onde integrar automaticamente. Esta biblioteca disponibiliza um contrato host de fonte para o runtime usar explicitamente quando houver tal entrada; não a inventa.

## Contrato v1 próprio
- Handle estrutural C `uint64_t value`, zero inválido, IDs não reciclados (recusa ao esgotar), sem ponteiro de hardware/guest. Registro mantém ref compartilhada e trava por decoder; liberar tira handle do registro, fecha sob trava e invalida. Operações que chegam à trava após fechamento recusam. O uso de memória subjacente ocorre apenas sob trava por sessão.
- Quota própria de 32 decoders, incluindo abertura/fechamento. Cada decoder tem um fluxo, um pedido pendente e capacidade fixa de memória XAPU host (8960 bytes mais objetos/worker Opus). Não equivale ao limite de hardware Xbox. Nenhum dado arbitrário de processo é mapeado.
- Input máximo 1276 bytes de pacote Opus copiado de memória válida do chamador, output até 960 frames mono/estéreo float32 intercalado. Sem empréstimo de ponteiros. C ABI exige buffers válidos e não sobrepostos (trusted host); ponteiros nulos, argumentos e tamanhos incorretos são recusados. Não é sandbox de código ou ponteiros inválidos de módulos desconhecidos.
- `submit`/reset assíncronos, `poll` não espera o codec; se buffer insuficiente, conserva resultado para tentativa posterior e informa número de amostras. Não duplica resultados. Erro de processamento é devolvido, não escondido. `close` informa pendência descartada e invalida o identificador.
- O open faz ativação e espera até dois segundos de polling, fora de path realtime; teardown subjacente aguarda o worker terminar. Esse prazo não é promessa de latência de teardown nem garantia de escalonamento. No encerramento do processo, handles explicitamente fechados são liberados; handles abandonados não invocam outro registro estático destruído (o XAPU host cuida dos seus próprios recursos).
- Exceções C++ operacionais são convertidas em HRESULT de falha; não há callbacks Rust pela fronteira. Rust usa `unsafe` apenas nas declarações e chamadas FFI, ponteiros vindos de slices válidos, contagens limitadas e propriedade única do handle, Drop para fechamento. Não há panic Rust atravessando o C ABI. A prova é host x64; sem ABI Xbox, segurança para código hostil, driver, renderização, playback, acesso a jogos ou sincronização de áudio por hardware.

## Integrar quando houver fonte legítima
O crate `fruki-audio-host` é uma dependência Rust local opt-in. O consumidor futuro pode declarar uma dependência de path explícita (sem habilitar por omissão). Exemplo de uso em processo confiável: `Decoder::new(2)`, `submit(&packet, 0, None)`, poll de um slice `&mut [f32]` de 1920 amostras, e `close()`. Trate `Poll::Pending`, `BufferTooSmall{required}`, `Ready{frames,samples}` e `Err(Error(hr))`; não bloqueie uma thread de apresentação/áudio realtime esperando Open/Close. A API nunca registra os símbolos na tabela de importações PE.

## Construir e testar
Requer fontes XAPU de cdb4a126 com `fruki-xapu-host-review.patch` aplicada (SHA b42b56b91a698bf1b590af1ec2afc996485849d883712323805af54feca9d089). Este patch é exclusivamente aditivo e depende daquele. A entrega anterior FRUKI-XAPU-Opus-1.5.2-Win64-prova.zip contém a receita e tarball BSD de Opus 1.5.2; SHA oficial do tarball 65c1d2f78b9f2fb20082c38cbe47c951ad5839345876e46941612ee87f9a7ce1 (https://www.opus-codec.org/release/stable/2024/04/12/libopus-1_5_2.html). Reuse a árvore de build resultante, com `public/opus`, `opus-source-list.txt`, e os objetos da receita oficial pinada. Nenhum SDK/CRT ou arquivo protegido será distribuído. Preserve o aviso BSD original.

A partir da raiz da Fruki, com Rust 1.97.0/compiladores no PATH:
```sh
bash audio-host/build-host.sh linux /caminho/opus-proof /caminho/lib-linux
(cd audio-host/rust && FRUKI_AUDIO_LIB_DIR=/caminho/lib-linux cargo test --offline)
# Windows x64 cross: SDK/CRT autorizados em INCLUDE/LIB, clang-cl/lld-link no PATH.
bash audio-host/build-host.sh win64 /caminho/opus-proof /caminho/lib-win64
(cd audio-host/rust && CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_LINKER=lld-link \
 CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS="-C target-feature=+crt-static" \
 FRUKI_AUDIO_LIB_DIR=/caminho/lib-win64 cargo test --offline --release --target x86_64-pc-windows-msvc --no-run)
```
A receita junta 137 objetos Opus e 3 próprios em arquivo estático, valida SHA do tarball e contagem de membros; o build.rs re-liga quando o arquivo nativo muda. O teste Rust gera sinais sintéticos por Opus oficial, compara mono/stereo bit a bit frente a decodificador direto, valida backpressure, recuperação do buffer insuficiente, corte, reset, erro de pacote, fechamento pendente, 32 decoders/recusa, handles obsoletos e 30 ciclos de close concorrente. Linux x64: 3/3 PASS na versão final. Windows x64 Rust Release: compilou/ligou (avisos de PDB CRT não distribuído), não executado nesta entrega. Kernel32, NTDLL, api-ms-win-core-synch, USERENV e bcryptprimitives são imports do executável de prova Rust; nada de rede, áudio físico ou jogo. Prova nativa somente com autorização específica de execução. Esperado `test result: ok. 3 passed; 0 failed`, código 0, timeout externo 60s.
