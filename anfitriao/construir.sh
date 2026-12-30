#!/bin/bash
# Os arquivos nativos do anfitrião, cada módulo em um só, e a prova que os atravessa:
#   construir.sh <checkout da libHttpClient> <saída do http/construir-*> <pasta de saída> [win32]
# Dá base/, perfil/ e ui/ pelas receitas deles, anfitriao/ com o que elas não têm, e prova-anfitriao. A libHttpClient fica só
# em ui/ (no Linux, é a .so). Os salvos em Rust não vão em nenhum: o executável Rust liga o crate, e a prova, a estática dele.
set -euo pipefail
export MSYS2_ARG_CONV_EXCL='*'
repo=$(cd "$1" && pwd); hc=$(cd "$2" && pwd); mkdir -p "$3"; saida=$(cd "$3" && pwd); cd "$(dirname "$0")/.."
export CARGO_TARGET_DIR=$saida/cargo
partes="tela/tela.cpp salvos/assincrono.cpp salvos/local.cpp anfitriao/anfitriao.cpp"
onde="-Ibase -Iui -Iusuario -Itela -Isalvos -Ianfitriao"
o=$saida/anfitriao; mkdir -p "$o"; rm -f "$o"/*fruki_anfitriao.*
bash base/ligar-host.sh "$repo" "$saida/base" ${4:-}
if [ "${4:-}" = win32 ]; then
  bash base/perfil-host/ligar.sh "$repo" "$hc" "$saida/perfil" win32-sem-hc
  bash ui/ligar-host-win64.sh "$repo" "$hc" "$saida/ui"
  (cd salvos && RUSTFLAGS="-C target-feature=+crt-static" cargo build --release --locked --target x86_64-pc-windows-msvc)
  inc=$(realpath --relative-to=. "$repo")/Include; o=$(realpath --relative-to=. "$o"); s=$(realpath --relative-to=. "$saida")
  for p in $partes anfitriao/prova.cpp; do
    clang-cl -nologo -std:c++17 -EHsc -MT -O2 -W4 -WX -DNOMINMAX -D_CRT_SECURE_NO_WARNINGS -utf-8 -imsvc "$inc" $onde -c $p -Fo"$o/$(basename ${p%.cpp}).obj"
  done
  lld-link /lib /nologo /out:"$o/fruki_anfitriao.lib" $(for p in $partes; do echo "$o/$(basename ${p%.cpp}).obj"; done)
  clang-cl -nologo -Fe"$s/prova-anfitriao.exe" "$o/prova.obj" "$o/fruki_anfitriao.lib" "$s/perfil/fruki_perfil_host.lib" "$s/ui/fruki_ui_host.lib" \
    "$s/base/fruki_base_host.lib" "$s/cargo/x86_64-pc-windows-msvc/release/fruki_salvos.lib" \
    -fuse-ld=lld -link winhttp.lib ws2_32.lib crypt32.lib shlwapi.lib advapi32.lib ole32.lib user32.lib dxgi.lib ntdll.lib userenv.lib
else
  bash base/perfil-host/ligar.sh "$repo" "$hc" "$saida/perfil"
  (cd salvos && cargo build --release --locked)
  # A `ui` não tem receita de Linux: aqui vai junto.
  for p in $partes ui/ui.cpp; do g++ -std=c++17 -O1 -g -fPIC ${SAN:-} -Wall -Wextra -Werror -pthread -isystem "$repo/Include" $onde -c $p -o "$o/$(basename ${p%.cpp}).o"; done
  ar rcs "$o/libfruki_anfitriao.a" $(for p in $partes ui/ui.cpp; do echo "$o/$(basename ${p%.cpp}).o"; done)
  g++ -std=c++17 -O1 -g ${SAN:-} -Wall -Wextra -Werror -pthread -isystem "$repo/Include" $onde anfitriao/prova.cpp "$o/libfruki_anfitriao.a" \
    "$saida/perfil/libfruki_perfil_host.a" "$saida/base/libfruki_base_host.a" "$CARGO_TARGET_DIR/release/libfruki_salvos.a" \
    "$hc/libHttpClient.Linux.so" -Wl,-rpath,"$hc" -o "$saida/prova-anfitriao"
fi
