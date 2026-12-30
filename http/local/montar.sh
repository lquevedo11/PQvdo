#!/bin/bash
# Monta o pacote só da prova HTTP presa a 127.0.0.1, do zero, a partir de um commit limpo:
#   http/local/montar.sh <libHttpClient> <saída>
# Pede no PATH e no ambiente o mesmo que o http/construir-win32.sh, mais cargo e python3.
# A mesma fonte e as mesmas ferramentas dão o mesmo zip, em qualquer pasta.
set -euo pipefail
aqui=$(cd "$(dirname "$0")/../.." && pwd); lhc=$(cd "$1" && pwd)
mkdir "$2"; saida=$(cd "$2" && pwd); cd "$aqui"
[ -z "$(git status --porcelain)" ] || { echo "a árvore tem mudanças"; exit 1; }
nome=fruki-prova-http-local-x64; p=$saida/$nome; alvo=x86_64-pc-windows-msvc
mkdir -p "$p/AVISOS"

export CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-$saida/target} CARGO_PROFILE_RELEASE_CODEGEN_UNITS=1
export RUSTFLAGS="-C target-feature=+crt-static -C link-arg=/Brepro -C link-arg=/DEBUG:NONE --remap-path-prefix=$aqui=fruki --remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}/registry/src=crates"
(cd transporte && cargo build --release --locked --bin provar-http-local --target $alvo)
cp "$CARGO_TARGET_DIR/$alvo/release/provar-http-local.exe" "$p"
export LINK="/Brepro ${LINK:-}"
bash http/construir-win32.sh "$lhc" "$saida/http" local
cp "$saida/http/prova-http-local.exe" "$p"; cp "$saida"/http/Microsoft-* transporte/AVISOS/{Microsoft-windows-rs,Rust}-MIT.txt "$p/AVISOS"
cp http/local/LEIA-ME.md http/local/fruki-loopback-only.patch "$p"
cd "$p"
{ echo "# Fruki, prova HTTP presa a 127.0.0.1. Teste sintético; não roda jogo."
  echo "# fonte: branch fruki-http-local-exp, commit $(git -C "$aqui" rev-parse HEAD)"
  echo "# libHttpClient 6240847ef7aeef195baa87f1d0927bbb64f8c855 com o remendo daqui, só para este teste"
  find . -type f ! -name MANIFESTO-SHA256.txt | sed 's#^\./##' | LC_ALL=C sort | xargs -d '\n' sha256sum --text
} > "$saida/manifesto"; mv "$saida/manifesto" MANIFESTO-SHA256.txt
cd "$saida"
python3 - $nome <<'P'
import pathlib, sys, zipfile
with zipfile.ZipFile(sys.argv[1] + ".zip", "w", zipfile.ZIP_DEFLATED) as z:
    for f in sorted(pathlib.Path(sys.argv[1]).rglob("*")):
        if f.is_file():
            i = zipfile.ZipInfo(f.as_posix(), (2026, 1, 1, 0, 0, 0)); i.compress_type = zipfile.ZIP_DEFLATED
            z.writestr(i, f.read_bytes())
P
sha256sum $nome.zip | tee $nome.zip.sha256
