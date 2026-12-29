# Bancada da Fruki para a RTX 4050

Um programa de teste nosso, com uma cena sintética. **Não roda jogo nenhum** e não traz arquivo de jogo, DLL, instalador nem driver. Só para a RTX 4050; os comandos abaixo recusam qualquer outra placa.

- Fonte: branch `fruki-runtime-original`, commit `803daf791f39a99196f44b2dbda017b3c59c8017`
- Precisa: Windows 10 ou 11 de 64 bits, com o driver que já está lá. Nada a instalar, nem administrador.

## 1. Conferir

Pôr os arquivos numa pasta nova, só deles, nunca na de um jogo. No Prompt de Comando (`cmd`), dentro dela:

    certutil -hashfile fruki.exe SHA256

Tem de dar o mesmo valor do `MANIFESTO-SHA256.txt`. Se não der, não rodar.

O executável não é assinado. Se o Windows avisar ou bloquear, parar e perguntar ao dono do PC: não desligar proteção nenhuma.

Para ver cabeçalho e dependências, quem já tiver o Visual Studio pode usar `dumpbin /headers /dependents fruki.exe`. É opcional; não instalar para isto.

## 2. Rodar

    fruki.exe conferir saida --placa 4050 > conferir.txt
    fruki.exe ensaio telas --placa 4050 > ensaio.txt
    fruki.exe transbordo --placa 4050 > transbordo.txt
    fruki.exe janela --placa 4050

Os três primeiros acabam sozinhos. `conferir` e `ensaio` têm de terminar em `CERTO`. O `transbordo` também, ou em `NÃO PROVADO` com o motivo, que não é defeito mas também não é prova. No `ensaio`, não encostar no teclado. A `janela` fica aberta até fechar.

O que olhar, o que devolver e o que isto não prova: [TESTE-RTX4050.md](TESTE-RTX4050.md).

## 3. Apagar

Apagar a pasta e, se um atalho do controle foi trocado, `%LOCALAPPDATA%\Fruki`. Não fica mais nada.
