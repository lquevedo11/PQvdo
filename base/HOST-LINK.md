# Ligação explícita à janela Fruki

O alicerce C++ original de 625b4a4 (base/), compilado com os tipos públicos
MIT do libHttpClient 6240847ef7aeef195baa87f1d0927bbb64f8c855, entra por
biblioteca estática privada; o shim é C ABI própria Fruki. Nenhuma DLL ou
importação binária Xbox, nenhuma simulação da fronteira xgameruntime.lib,
nenhuma carga de jogo. A feature não é habilitada por padrão.

    bash base/ligar-host.sh /checkout/libHttpClient /absolute/native-linux
    FRUKI_BASE_LIB_DIR=/absolute/native-linux cargo test --locked -p fruki-core --features base-host fruki_base_host::tests::exclusive_lifecycle_and_supported_features

    # Em ambiente clang-cl/lld-link + SDK x64 autorizado:
    bash base/ligar-host.sh /checkout/libHttpClient /absolute/native-win64 win32
    FRUKI_BASE_LIB_DIR=/absolute/native-win64 cargo build --locked --release -p fruki --features base-host --target x86_64-pc-windows-msvc

A janela Fruki (inclusive a cena própria de ensaio) abre e mantém uma sessão
RAII até terminar; falhas de init impedem abertura. O alicerce não possui
refcount, por isso só um dono Rust é permitido, sem misturar chamadas nativas
diretas de outros componentes. A API Rust expõe somente as três famílias
ligadas: XError, XThread e XSystem. Isso não indica implementação completa de
cada família, nem de Xbox/console. Não registra salvos, UI, HTTP ou outras
capacidades ainda não ligadas. Não consulta identificadores do dispositivo,
não grava arquivos, não habilita callbacks nem opções de interrupção.
