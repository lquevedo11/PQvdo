# uso: MSVC=<pasta do kit> DXC=<compilador de shaders> . ./ambiente.sh
export PATH=$MSVC/bin:$PATH
K=$MSVC/sdk/c/Include/10.0.28000.0
export INCLUDE="$MSVC/vc/lib/native/include;$K/ucrt;$K/shared;$K/um;$K/winrt"
export LIB="$MSVC/lc/lib"
T=x86_64_pc_windows_msvc
export CC_$T=clang-cl CXX_$T=clang-cl AR_$T=llvm-lib
export CFLAGS_$T="-Wno-everything" CXXFLAGS_$T="-Wno-everything -fms-compatibility-version=19.11"
export CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_LINKER=lld-link DXC
