# Bancada do interfaces e do cache da Fruki

Um programa de teste nosso, com cenas sintéticas. **Não roda jogo nenhum** e não traz arquivo de jogo, DLL, SDK, instalador nem driver.

- Fonte: branch `fruki-interfaces-cache-exp`, commit `d3a24c685dfd6e656c0bd277d090f58059dfa43a`
- Só rodou por software (D3D12 emulado). **Em placa física, ainda não.**
- O que mudou desde a `fruki-bancada-device10-exp`: o teste `interfaces` e o comando `cache`. O runtime é o mesmo.

## Rodar

Conferir antes o SHA-256 com o `MANIFESTO-SHA256.txt` (`certutil -hashfile fruki.exe SHA256`). O executável não é assinado: se o Windows bloquear, parar e perguntar ao dono do PC, sem desligar proteção nenhuma. Numa pasta só dela, sem DLL nem pasta `D3D12` ao lado. Prompt de Comando (cmd):

    fruki.exe interfaces pso > interfaces.txt
    echo %ERRORLEVEL% >> interfaces.txt
    fruki.exe cache perfil1 > cache1.txt
    fruki.exe cache perfil2 > cache2.txt
    fruki.exe cache perfil3 > cache3.txt

Para o `cache`, fechar os outros programas e, em notebook, ligar na tomada. Com duas placas, `--placa <parte do nome>` escolhe. As pastas `pso` e `perfil` recebem só pipelines da própria Fruki e os tempos.

## O `interfaces`

Cada objeto recebe a prioridade sozinho, e o código sai na linha dele. Interessa sobretudo a de `sistema: prioridade de ...`, que diz qual a placa recusa.

| Saída | Quer dizer |
|---|---|
| `CERTO`, código 0 | a Fruki respondeu como o sistema em tudo, também no que ele recusou |
| `NÃO PROVADO`, código 3 | o sistema recusou um objeto que o contrato admite (vai o nome), ou não tem biblioteca de pipelines. Não é defeito da Fruki |
| `ERRO: sistema: ...` | outra premissa do teste não vale nesta máquina |
| `ERRO: fruki: ...`, ou `o sistema deu ... e a Fruki ...` | defeito nosso |

## O `cache`

Cria os nossos dois pipelines por três caminhos, 36 vezes cada, em ordem alternada: **direto** (sem cache nosso, a referência), **sem arquivo** e **do arquivo**. Sai o tempo de cada passo e, no fim, quem foi mais lento nos pares.

- Só vale o que se repete nas três corridas. `CERTO` diz que cada caminho leu e criou o que devia, não que o cache compensa.
- O cache do próprio driver não se apaga daqui e já está cheio. Isto não mede o primeiro uso da vida de um pipeline.
- `NÃO MEDIDO`, código 3: sem versão do driver ou sem biblioteca.

Trazer de volta os `.txt` e o `cache.csv` de cada pasta. Têm o nome da placa, o driver e os tempos, sem caminho nem nome de usuário. **Nada aqui diz algo de jogo.**

## Repetir o `cargo check` sem DXC nem clang

`gerado/` é o que o `prova/fazer.sh` faz a partir dos fontes da branch: seis shaders e tabelas, e o módulo PE de prova, todos nossos. O PE usa os cabeçalhos e as bibliotecas de importação do SDK do Windows. Copiar a pasta para a raiz do fonte e rodar ali:

    sha256sum -c prova/gerado.sha256
    cargo check --release --locked --tests -p fruki-d3d12 -p fruki --target x86_64-pc-windows-msvc
