# Bancada final do interfaces da Fruki

Um programa de teste nosso, com cenas sintéticas. **Não roda jogo nenhum** e não traz arquivo de jogo, DLL, SDK, instalador nem driver.

- Fonte: branch `fruki-paridade-exp`, commit `f780e662f5525915583c24da20673f054ce526a6`
- Esta versão só rodou por software (D3D12 emulado). **Em placa física, ainda não.**
- Fica no lugar da `fruki-bancada-diagnostico-exp`. Só mudou a comparação de um campo; o runtime é o mesmo. É a última prova pedida nesta placa.

## Rodar

Conferir antes o SHA-256 com o `MANIFESTO-SHA256.txt` (`certutil -hashfile fruki.exe SHA256`). O executável não é assinado: se o Windows bloquear, parar e perguntar ao dono do PC, sem desligar proteção nenhuma. Numa pasta só dela, sem DLL nem pasta `D3D12` ao lado. Prompt de Comando (cmd), uma vez:

    fruki.exe interfaces pso > interfaces.txt
    echo %ERRORLEVEL% >> interfaces.txt

Leva segundos. Com duas placas, `--placa <parte do nome>` escolhe. A pasta `pso` recebe só pipelines da própria Fruki.

## O que mudou no teste

A RTX anuncia `0x7f` nas formas de cache de shader e a Fruki `0x3f`, de propósito: ela não cria sessão de cache de shader (`0x40`), e por isso não a anuncia. O teste exigia igualdade e parava ali. Agora exige, só nesse campo, exatamente o valor do sistema sem esse bit; qualquer outro bit a mais ou a menos continua sendo erro. A saída traz a linha `de propósito`.

Depois da comparação ele ainda prova as recusas da Fruki, um dispositivo só com 8 fios juntos e o nosso cache em arquivo, com arquivos estragados de propósito na pasta `pso`. **Essa parte nunca rodou em placa física**: se der `ERRO`, trazer o texto inteiro, sem repetir.

| Saída | Quer dizer |
|---|---|
| `CERTO`, código 0 | a Fruki respondeu como o sistema em tudo |
| `NÃO PROVADO`, código 3 | o sistema recusou prioridade de bloco ou de recurso, ou não tem biblioteca de pipelines. Não é defeito da Fruki |
| `... o dispositivo foi removido` | **não repetir.** Trazer o texto inteiro: a última linha antes dele é a chamada |
| `ERRO: sistema: ...` | outra premissa do teste não vale nesta máquina |
| `ERRO: fruki: ...`, ou `o sistema deu ... e a Fruki ...` | defeito nosso |

Trazer de volta o `interfaces.txt`. Tem o nome da placa e o driver, sem caminho nem nome de usuário. **Nada aqui diz algo de jogo.**

## Repetir o `cargo check` sem DXC nem clang

`gerado/` é o que o `prova/fazer.sh` faz a partir dos fontes da branch: seis shaders e tabelas, e o módulo PE de prova, todos nossos. O PE usa os cabeçalhos e as bibliotecas de importação do SDK do Windows. Copiar a pasta para a raiz do fonte e rodar ali:

    sha256sum -c prova/gerado.sha256
    cargo check --release --locked --tests -p fruki-d3d12 -p fruki --target x86_64-pc-windows-msvc
