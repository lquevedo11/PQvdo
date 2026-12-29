# Bancada do diagnóstico e do interfaces corrigido da Fruki

Um programa de teste nosso, com cenas sintéticas. **Não roda jogo nenhum** e não traz arquivo de jogo, DLL, SDK, instalador nem driver.

- Fonte: branch `fruki-diagnostico-exp`, commit `b8ef2315a99ef8aed03aabdace106d1d442cf4e2`
- Esta versão só rodou por software (D3D12 emulado). **Em placa física, ainda não.**
- Fica no lugar da `fruki-bancada-niveis-exp`. O `device10`, o `dxgi` e o `cache` dela já foram respondidos na RTX 4050 e não precisam rodar de novo.

## Rodar

Conferir antes o SHA-256 com o `MANIFESTO-SHA256.txt` (`certutil -hashfile fruki.exe SHA256`). O executável não é assinado: se o Windows bloquear, parar e perguntar ao dono do PC, sem desligar proteção nenhuma. Numa pasta só dela, sem DLL nem pasta `D3D12` ao lado. Prompt de Comando (cmd), uma vez:

    fruki.exe interfaces pso > interfaces.txt
    echo %ERRORLEVEL% >> interfaces.txt

Leva segundos. Com duas placas, `--placa <parte do nome>` escolhe. A pasta `pso` recebe só pipelines da própria Fruki.

## O que mudou no teste

O anterior pedia prioridade a descritores, consultas e pipeline, e na RTX o dispositivo acabou removido (`0x887a0001`). O defeito era do teste. Agora:

- só bloco e recurso próprio, com quatro valores que a documentação garante;
- o motivo de remoção é lido depois de **cada** chamada. Se o dispositivo cair, o teste para ali e diz em qual. Nada é feito para derrubá-lo;
- no começo, pede ao sistema e à Fruki os controladores de diagnóstico (`ID3D12Debug` até 6 e DRED até `Settings2`) e os solta. **Nenhum é ligado.** Sem as ferramentas gráficas opcionais do Windows, `0x887a002d` nos `ID3D12Debug` é normal: não instalar nada por causa disto.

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
