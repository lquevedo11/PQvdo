#!/bin/bash
# Monta o pacote da prova nativa, do zero, a partir de um commit limpo:
#   transporte/montar.sh <libHttpClient> <Kits/FidelityFX> <saída>
# Pede no PATH e no ambiente o mesmo que `prova/fazer.sh`, mais python3.
# Os dois primeiros são os checkouts públicos nas revisões de http/README.md e
# INTERFACES.md; da AMD só se usam os cabeçalhos e a biblioteca de importação.
# A mesma fonte e as mesmas ferramentas dão o mesmo zip, em qualquer pasta.
set -euo pipefail
aqui=$(cd "$(dirname "$0")/.." && pwd); lhc=$(cd "$1" && pwd); ffx=$(cd "$2" && pwd)
mkdir "$3"; saida=$(cd "$3" && pwd); cd "$aqui"
[ -z "$(git status --porcelain)" ] || { echo "a árvore tem mudanças"; exit 1; }
fonte=$(git rev-parse HEAD); p=$saida/fruki-prova-nativa-x64; o=$saida/obra
mkdir -p "$p/AVISOS" "$o/efeitos"

bash prova/fazer.sh
alvo=x86_64-pc-windows-msvc
export CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-$saida/target}
# Com várias unidades, a compilação dá às vezes outro executável da mesma fonte.
export CARGO_PROFILE_RELEASE_CODEGEN_UNITS=1
export RUSTFLAGS="-C target-feature=+crt-static -C link-arg=/Brepro -C link-arg=/DEBUG:NONE --remap-path-prefix=$aqui=fruki --remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}/registry/src=crates"
cargo build --release --locked -p fruki --target $alvo
(cd transporte && cargo build --release --locked --target $alvo)
dxr=$(cargo test --release --locked --no-run -p fruki-d3d12 --lib --target $alvo --message-format=json |
  python3 -c 'import json,sys; print([e for e in (json.loads(l).get("executable") for l in sys.stdin) if e][-1])')
cp "$CARGO_TARGET_DIR/$alvo/release/fruki.exe" "$CARGO_TARGET_DIR/$alvo/release/provar.exe" "$p"
cp "$dxr" "$p/prova-dxr.exe"

# O lld-link lê as opções desta variável; sem isto, a hora entra no executável.
export LINK="/Brepro ${LINK:-}"
bash http/construir-win32.sh "$lhc" "$o/http"
cp "$o/http/prova-http.exe" "$p"; cp "$o"/http/Microsoft-* "$p/AVISOS"
cp prova/efeitos.cpp "$o/efeitos"; cd "$o/efeitos"
clang-cl -nologo -O2 -MT -EHsc ${OPCOES:-} -I"$(realpath --relative-to=. "$ffx")" efeitos.cpp -Feefeitos.exe -fuse-ld=lld \
  -link "$(realpath --relative-to=. "$ffx")/signedbin/amd_fidelityfx_loader_dx12.lib" d3d12.lib dxgi.lib
cp efeitos.exe "$p"; cd "$aqui"

cp LICENCAS/* "$p/AVISOS"; cp transporte/AVISOS/* "$p/AVISOS"; cp transporte/LEIA-ME.md "$p"
cd "$p"
{ echo "# Fruki, prova nativa dos componentes novos. Teste sintético; não roda jogo."
  echo "# fonte: branch fruki-transporte-modulos-exp, commit $fonte"
  echo "# código provado: o do b323a0dab61bc6a32ccec9c588ed278907a486ab, sem mudança"
  find . -type f ! -name MANIFESTO-SHA256.txt | sed 's#^\./##' | LC_ALL=C sort | xargs -d '\n' sha256sum --text
} > "$o/manifesto"; mv "$o/manifesto" MANIFESTO-SHA256.txt
cd "$saida"
python3 - <<'P'
import pathlib, zipfile
with zipfile.ZipFile("fruki-prova-nativa-x64.zip", "w", zipfile.ZIP_DEFLATED) as z:
    for f in sorted(pathlib.Path("fruki-prova-nativa-x64").rglob("*")):
        if f.is_file():
            i = zipfile.ZipInfo(f.as_posix(), (2026, 1, 1, 0, 0, 0)); i.compress_type = zipfile.ZIP_DEFLATED
            z.writestr(i, f.read_bytes())
P
sha256sum fruki-prova-nativa-x64.zip | tee fruki-prova-nativa-x64.zip.sha256
