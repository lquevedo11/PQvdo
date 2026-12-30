# Anfitrião: os módulos do GDK ligados uns aos outros

Uma chamada liga [`base`](../base/README.md), [`salvos`](../salvos/README.md), [armazenamento local](../salvos/README-local.md), [`usuario`](../usuario/README.md), [`ui`](../ui/README.md) e [`tela`](../tela/README.md), e uma biblioteca leva todos. **Ainda não está ligado ao `fruki.exe`.**

    FrukiAnfitriao a{pasta_salvos, pasta_local, sizeMB, growableToMB, &telas, &tela};
    fruki_anfitriao_ligar(&a);             // uma vez, antes de o programa rodar
    fruki_usuario_entrar(numero, "Nome");  // quando o menu souber quem joga

As alças de todos passam pelo rastreio da `XSystem`, os salvos ficam separados por perfil, e só são anunciadas as famílias inteiras. `XGameUI` e `XUser` não o são; `XDisplay`, só se o anfitrião der o HDR e o adiamento.

## Num executável Rust

`rust/` tem `ligar`, `entrar` e `sair`. A biblioteca **não** leva os salvos, que são Rust: o crate os liga como dependência, porque duas `std` no mesmo executável não se dão. Ela já traz o `base`; ligar o `base` outra vez, à parte, criaria um segundo estado ou símbolos repetidos.

## Construir e provar

    ./construir.sh <libHttpClient> <saída do http/construir-*> <saída> [win32]
    prova-anfitriao <pasta vazia, caminho inteiro>
    cd rust && FRUKI_ANFITRIAO_LIB_DIR=<saída> cargo test     # no Linux, também FRUKI_HTTP_LIB_DIR

A prova é um programa inteiro: inicia, entra o perfil, pede um nome, pergunta se salva, grava, confere, usa a pasta local e sai sem deixar alça aberta. Não abre janela. Em 30/12/2026, Linux e Windows x64 por Wine, com ASan, UBSan e TSan sem aviso. **Falta** Windows real.
