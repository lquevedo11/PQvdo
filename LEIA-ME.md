# Prova do TLS da Fruki num Windows de verdade

Dois programas de console, nossos. **Sem gráficos, sem janela, sem jogo.** Não abrem Direct3D, não escrevem arquivo nenhum, não pedem administrador e não usam rede. Só leem a si mesmos e o `tls_crt.exe` ao lado.

- Fonte: branch `fruki-excecoes-exp`, commit `2cb49c134c2b1dc7826f983bdc92a4fd14872d14`
- `prova-tls.exe`: `carregador/tests/tls.rs`, com o módulo de `prova/tls.cpp` dentro
- `tls_crt.exe`: `prova/tls_crt.cpp`, um programa C++ comum. É o **controle**: roda sozinho e depois carregado pela Fruki, e as duas saídas têm de ser iguais
- **Só rodou por software (Wine 9), onde duas coisas não dá para provar.** É para elas que serve esta rodada

## Rodar

Conferir antes o SHA-256 dos dois com o `MANIFESTO-SHA256.txt` (`certutil -hashfile prova-tls.exe SHA256`). Não são assinados: se o Windows bloquear, parar e perguntar ao dono do PC, sem desligar proteção nenhuma. Numa pasta só deles, no Prompt de Comando (cmd), uma vez:

    prova-tls.exe windows > tls.txt 2>&1
    echo %ERRORLEVEL% >> tls.txt

Leva segundos, com pouca memória. Pode ser com o PC em uso.

## O que tem de dar

Código 0, sem nenhum `incompleto`:

| Linha | O que prova |
|---|---|
| `inteira` | 32 threads do módulo e uma do Rust: valores, zeros, ordem dos avisos, fim de cada uma |
| `cheia` | o mesmo com a reserva cheia até o último byte, sem tocar nas variáveis do Rust |
| `recusas` | o que não cabe ou não pode é recusado, a reserva volta, e nada do módulo roda |
| `solto` | soltar o módulo com uma thread recém-criada não derruba nada |
| `fim` | o aviso de fim do processo chega ao módulo uma vez só |
| `alinhada` | bloco a 64 bytes, **depois** de conferir que o sistema alinha uma variável do próprio executável (controle) |
| `crt` | `161 threads, 160 destrutores, 0 erros`, sozinho e carregado |

Nas linhas `inteira`, `cheia`, `recusas`, `solto` e `alinhada`, o aviso de fim do processo tem de **vir do sistema**.

| Saída | Quer dizer |
|---|---|
| `test result: ok. (tls)`, código 0 | provado neste Windows |
| `incompleto` e código 1 | o sistema não fez o que a documentação promete; o resto da linha diz o quê |
| `panicked`, código 101 | uma prova falhou. **Não repetir**, trazer o texto inteiro |

Trazer de volta só o `tls.txt`. Antes, olhar se ele tem o caminho da pasta: numa falha pode ter, e é para apagar. **Nada aqui diz algo de jogo.**
