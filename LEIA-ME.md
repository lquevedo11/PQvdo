# Bancada do Device10 e do DXGI da Fruki

Um programa de teste nosso, com cenas sintéticas. **Não roda jogo nenhum** e não traz arquivo de jogo, DLL, SDK, exemplo da Microsoft, instalador nem driver.

- Fonte: branch `fruki-device10-identidade-exp`, commit `b5a2d7797aa04ac4130bf93c73728be36eec191a`
- Só rodou por software (D3D12 emulado). **Em placa física, ainda não.**
- Rodar **depois** das bancadas congeladas (`fruki-bancada-rtx4050` primeiro), numa pasta só dela.

## Rodar

Conferir antes o SHA-256 com o `MANIFESTO-SHA256.txt` (`certutil -hashfile fruki.exe SHA256`). O executável não é assinado: se o Windows bloquear, parar e perguntar ao dono do PC, sem desligar proteção nenhuma. Não pôr DLL nem pasta `D3D12` ao lado.

    fruki.exe device10 > device10.txt
    echo %ERRORLEVEL% >> device10.txt
    fruki.exe dxgi > dxgi.txt
    echo %ERRORLEVEL% >> dxgi.txt

As linhas são do Prompt de Comando (cmd). O `dxgi` abre janelas pequenas e leva segundos; passando de 60 s ele se encerra sozinho, com erro. Com duas placas, `--placa <parte do nome>` escolhe.

## Ler o resultado

Os dois fazem a mesma coisa primeiro no D3D12 do Windows e depois na Fruki.

| Saída | Quer dizer |
|---|---|
| `CERTO`, código 0 | os dois lados responderam igual, e não sobrou objeto da Fruki vivo |
| `NÃO PROVADO`, código 3, no `device10` | este Windows não tem `ID3D12Device10`. Não é defeito nem prova |
| `ERRO: sistema: ...` | quem não fez o esperado foi o Windows ou o driver: a premissa do teste não vale nesta máquina. Não é defeito da Fruki, e não se corrige à força |
| `ERRO: fruki: ...` | defeito nosso |

O `dxgi` confere que pedir a mesma tela duas vezes dá o mesmo objeto COM, também com quatro fios juntos; que `ResizeBuffers` é recusado com uma tela na mão e aceito depois de soltá-la; e repete isso em 40 ciclos.

`CERTO` aqui vale para esta placa e este driver. **Não mede desempenho e não diz nada de jogo.**

Trazer de volta os dois `.txt`, o nome da placa, a versão do driver e a do Windows.

## Repetir o `cargo check` sem DXC nem clang

`gerado/` é o que o `prova/fazer.sh` faz a partir dos fontes da branch: seis shaders e tabelas, e o módulo PE de prova, todos nossos. O PE usa os cabeçalhos e as bibliotecas de importação do SDK do Windows. Copiar a pasta para a raiz do fonte e rodar ali:

    sha256sum -c prova/gerado.sha256
    cargo check --release --locked --tests -p fruki-d3d12 -p fruki --target x86_64-pc-windows-msvc
