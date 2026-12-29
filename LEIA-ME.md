# Bancada da Fruki para a RTX 4050

Um programa de teste nosso, com uma cena sintética. **Não roda jogo nenhum** e não traz arquivo de jogo, DLL, instalador nem driver. Só para a RTX 4050; os comandos abaixo recusam qualquer outra placa.

- Fonte: branch `fruki-runtime-original`, commit `3757e36c3ae4ae54a01757d84e9d8e58245dfd63`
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
    fruki.exe janela --placa 4050

Os dois primeiros acabam sozinhos e têm de terminar em `CERTO`. No `ensaio`, não encostar no teclado. A `janela` fica aberta até fechar.

O que olhar, o que devolver e o que isto não prova: [TESTE-RTX4050.md](TESTE-RTX4050.md).

## 3. Apagar

Apagar a pasta e, se um atalho do controle foi trocado, `%LOCALAPPDATA%\Fruki`. Não fica mais nada.
