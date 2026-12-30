# Anfitrião: os módulos do GDK ligados uns aos outros

Uma chamada liga [`base`](../base/README.md), [`salvos`](../salvos/README.md), [armazenamento local](../salvos/README-local.md), [`usuario`](../usuario/README.md), [`ui`](../ui/README.md) e [`tela`](../tela/README.md). **O `fruki.exe` ainda não a chama:** nenhum programa que ele roda usa estes módulos.

    FrukiAnfitriao a{pasta_salvos, pasta_local, sizeMB, growableToMB, &telas, &tela};
    fruki_anfitriao_ligar(&a);             // antes de o programa rodar
    fruki_usuario_entrar(numero, "Nome");  // quando o menu souber quem joga

As alças de todos passam pelo rastreio da `XSystem`, os salvos ficam separados por perfil, e só são anunciadas as famílias inteiras. `XGameUI` e `XUser` não o são; `XDisplay`, só se o anfitrião der o HDR e o adiamento. `telas` ou `tela` nulas deixam as que já houver: não tiram as da sessão de UI do host.

## Um só de cada

| Arquivo | Leva |
|---|---|
| `base/fruki_base_host` | o `base` e a sessão única dele |
| `perfil/fruki_perfil_host` | `usuario` e o perfil local |
| `ui/fruki_ui_host` | `ui`, o diálogo do host e **a única libHttpClient** |
| `anfitriao/fruki_anfitriao` | o que os outros não têm: `tela`, a camada assíncrona dos salvos, o armazenamento local e a ligação |

No Linux a libHttpClient é a `.so`, e a `ui`, que não tem receita lá, vai em `fruki_anfitriao`. Os salvos em Rust vêm sempre do crate.

`rust/` tem `ligar`, que pede a sessão do `base` já aberta e devolve quem a segura, e `entrar`. A sessão de UI convive com ela. A do perfil local (`perfil-host`) não: as duas configuram os mesmos salvos, e o compilador recusa as duas ao mesmo tempo.

## Construir e provar

    ./construir.sh <libHttpClient> <saída do http/construir-*> <saída> [win32]
    prova-anfitriao <pasta vazia, caminho inteiro>
    export FRUKI_BASE_LIB_DIR=<saída>/base FRUKI_PERFIL_LIB_DIR=<saída>/perfil FRUKI_UI_LIB_DIR=<saída>/ui FRUKI_ANFITRIAO_LIB_DIR=<saída>/anfitriao
    cd rust && cargo test     # no Linux, LD_LIBRARY_PATH com a pasta da libHttpClient

A prova é um programa inteiro: inicia, entra o perfil, pede um nome, pergunta se salva, grava, confere, usa a pasta local e sai sem deixar alça aberta. Não abre janela. Em 30/12/2026, Linux e Windows x64 por Wine; ASan e UBSan sem aviso, e no TSan só o contador da própria libHttpClient (`TaskQueue.cpp:135`). O teste em Rust põe os quatro arquivos no mesmo executável. **Falta** Windows real.
