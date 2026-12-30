# FRUKI perfil local + salvos (opt-in, host-side)

O módulo liga os fontes originais de perfil/usuário/base/salvos de
3c339546151e8c5bcbff02699f75cd856de68193, não uma DLL Xbox. O único
componente externo é o libHttpClient MIT do pin
6240847ef7aeef195baa87f1d0927bbb64f8c855 (já autorizado), usado para a fila
e XAsync. Não inicializa HTTP, não envia dados, autentica ou consulta Xbox,
não solicita tokens/XUID/privilégio e não anuncia XUser ou XGameSave completos.

A seleção exige número local estável e não zero, nome local ASCII 1–15
caracteres e pasta absoluta dedicada **já existente** e confiável. No Windows
rejeita UNC e dispositivo; não escolher unidade mapeada/rede, dados ou saves
de jogo, pasta pessoal ou diretório usado por terceiros. A pasta deve estar em
disco local e ser exclusivamente Fruki; não há segurança contra troca
adversária de symlink/reparse point por outro processo. O namespace GUID
privado é do aplicativo Fruki, não de jogo. A consulta real abre o próprio
provider e a cota; o armazenamento original pode criar a pasta interna de
perfil e seu arquivo de trava, mas não escreve blobs nesta operação.
A loja e seu lock permanecem até o processo acabar. Por isso a abertura
nativa é permitida apenas uma vez por processo, inclusive quando ela falha;
não há reset artificial. Não entrega alças cruas nem callbacks ao app.
A sessão toma empréstimo exclusivo do base e fecha provider, user, perfil,
fila e observação antes do base. A fila entra apenas no XAsync local.

## Compilar prova própria

Use os mesmos arquivos estáticos de base/ e objetos do pin HC existentes da
compilação autorizada; o script confere o commit do checkout. Saídas novas
em pastas próprias. Não compilar ou distribuir SDK, CRT, binário de jogo.

    bash base/perfil-host/ligar.sh /checkout/HC /build/linux-hc /out/perfil
    export FRUKI_BASE_LIB_DIR=/out/base
    export FRUKI_PERFIL_LIB_DIR=/out/perfil
    export LD_LIBRARY_PATH=/out/perfil
    cd base/perfil-host/rust
    cargo run --offline --locked --example local_lifecycle -- /tmp/pasta-ficticia-vazia-existente

No Win64, use o quarto argumento `win32` no script, o diretório HC dos objetos
`Source-*.obj`, base x64, perfil x64 e
`cargo build --offline --locked --release --example local_lifecycle --target x86_64-pc-windows-msvc`.
A prova recebe só uma pasta de testes vazia criada e removida por quem a inicia.
Resultado esperado `FRUKI_PERFIL_LOCAL_LIFECYCLE_OK`: quota 256 MiB, entrada
inválida recusada, segunda abertura recusada, base reabre após fechamento
sem alças ativas. O arquivo interno de trava é o único criado; remover a
pasta de prova após a saída do processo.

## Ponto de ligação ao aplicativo (root deve mesclar)

O arquivo novo `app/src/perfil_local.rs` contém o consumidor verdadeiro da
quota local. Sem alterar o default, adicione em app/Cargo.toml sob features:

    perfil-host = ["base-host", "dep:fruki-perfil-host"]

E em target cfg(windows) dependencies:

    fruki-perfil-host = { path = "../base/perfil-host/rust", optional = true }

No Cargo.toml workspace exclude, acrescente `base/perfil-host/rust` e
`salvos` à lista existente; atualize Cargo.lock offline, preservando pins.
No app/src/main.rs junto aos módulos:

    #[cfg(all(windows, feature = "perfil-host"))]
    mod perfil_local;

E no match de argumentos, sem incluir na seleção do adaptador gráfico:

    #[cfg(all(windows, feature = "perfil-host"))]
    ["perfil-local", numero, nome, pasta] => perfil_local::rodar(numero, nome, pasta),

Ajuda opcional: `fruki perfil-local <numero local> <nome> <pasta local absoluta existente>`.
O consumidor não imprime o nome, número, caminho, identificador de máquina,
dados salvos ou outros detalhes pessoais. A operação apenas consulta a quota.
Não inicia GPU; não integra menu, salvar jogo, conteúdo ou login Xbox.

## Ligação conjunta com UI do host

A prova com `ui-host,perfil-host,base-host,audio-host` usa um único
conjunto limpo e fixado de objetos HC Win32 somente nas filas/XAsync. Compile
o arquivo de perfil com quarto argumento `win32-sem-hc` para não duplicar
o arquivo que o módulo UI já carrega, e a biblioteca UI com
`ui/ligar-host-win64.sh`. Para `perfil-host` isolado, continue com o
argumento `win32` e os objetos HC clean. Nunca misture a variante loopback V3
do experimento HTTP com os arquivos de ligação conjunta UI/perfil.
`FRUKI_UI_LIB_DIR` e `FRUKI_PERFIL_LIB_DIR` apontam para as saídas
correspondentes. Nenhum destes consumidores inicia HTTP.
