#!/bin/bash
# uso: MSVC=<pasta do kit> DXC_EXE=<dxc.exe> scripts/linux/compilar.sh ryzen|intel
set -e
case $1 in
  ryzen) cpu="-C target-cpu=znver3" ;;
  intel) cpu="-C target-cpu=raptorlake -C target-feature=-kl,-widekl" ;;
  *) sed -n 2p "$0"; exit 1 ;;
esac
export HUSTLER_BUILD_ID=polar-0.4.0
cd "$(dirname "$0")/../.."
export DXC_EXE DXC=$PWD/scripts/linux/dxc.sh
. scripts/linux/ambiente.sh
export RUSTFLAGS="$cpu --remap-path-prefix=$HOME/.cargo/registry/src=crates --remap-path-prefix=$PWD=polar -C link-arg=/PDBALTPATH:polar.pdb"
export CARGO_TARGET_DIR=$PWD/target/$1
cargo build --release --locked -p hustler-game -p larp-pack --target x86_64-pc-windows-msvc
python3 scripts/linux/shaders.py shaders/replace target/shader-replace
