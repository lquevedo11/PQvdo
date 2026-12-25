#!/bin/bash
# uso: MSVC=<pasta do kit> DXC_EXE=<dxc.exe> scripts/linux/compilar.sh ryzen|intel [medicao|<arquivo.profdata>]
set -e
case $1 in
  ryzen) cpu="-C target-cpu=znver3" ;;
  intel) cpu="-C target-cpu=raptorlake -C target-feature=-kl,-widekl" ;;
  *) sed -n 2p "$0"; exit 1 ;;
esac
export POLAR_BUILD_ID=polar-0.3.2
case $2 in
  "") pgo= ;;
  medicao) pgo="-C profile-generate --cfg polar_pgo_gen" POLAR_BUILD_ID=polar-0.3.2-medicao ;;
  *) pgo="-C profile-use=$(realpath -e "$2") -C llvm-args=-pgo-warn-missing-function" ;;
esac
cd "$(dirname "$0")/../.."
# O log mostra este commit. Com "-alterado", o programa não corresponde a nenhum código publicado.
export POLAR_COMMIT=$(git rev-parse --short=12 HEAD)$(git diff --quiet HEAD || echo -alterado)
export DXC_EXE DXC=$PWD/scripts/linux/dxc.sh
. scripts/linux/ambiente.sh
export RUSTFLAGS="$cpu --remap-path-prefix=$HOME/.cargo/registry/src=crates --remap-path-prefix=$PWD=polar -C link-arg=/PDBALTPATH:polar.pdb $pgo"
export CARGO_TARGET_DIR=$PWD/target/$1${2:+-pgo}
cargo build --release -p larp --target x86_64-pc-windows-msvc
python3 scripts/limpa-exe.py "$CARGO_TARGET_DIR/x86_64-pc-windows-msvc/release/polar.exe"
