# Bancada de medição da Fruki, com o parser defensivo

Um programa de teste nosso, com uma cena sintética. **Não roda jogo nenhum** e não traz arquivo de jogo, DLL, instalador nem driver.

- Fonte: branch `fruki-parser-medicao-exp`, commit `c84438fe8fe88f55f8e9b4c5a3bddbb1e869ec49`
- Só rodou por software (D3D12 emulado). **Em placa física, ainda não.** A bancada já provada na Iris Xe é outra: `fruki-bancada-rtx4050`.
- Para uma comparação A/B, cada `fruki.exe` numa pasta só dele.

## Rodar

Conferir antes o SHA-256 com o `MANIFESTO-SHA256.txt` (`certutil -hashfile fruki.exe SHA256`). O executável não é assinado: se o Windows bloquear, parar e perguntar ao dono do PC, sem desligar proteção nenhuma.

    fruki.exe conferir saida > conferir.txt
    fruki.exe ensaio telas > ensaio.txt
    fruki.exe transbordo > transbordo.txt
    fruki.exe interfaces cache > interfaces.txt
    fruki.exe medir medidas1 > medir1.txt
    fruki.exe medir medidas2 > medir2.txt
    fruki.exe medir medidas3 > medir3.txt

O certo é acabar em `CERTO`, código 0. `NÃO PROVADO`, código 3, não é defeito nem prova: é o `transbordo` numa placa que divide a memória do PC, ou o `interfaces` num driver sem biblioteca de pipelines. Com duas placas, `--placa <parte do nome>` escolhe. O `interfaces cache` escreve na pasta `cache` só pipelines da própria Fruki.

## O `medir`

Fechar os outros programas e, em notebook, ligar na tomada. São três vezes de propósito: não mexer no PC enquanto roda. Só vale a diferença que sai `acima do ruído` nas três. A placa e o driver têm de ser os mesmos.

- Compara a Fruki com e sem o controlador de memória, quase sem pressão: mede o custo dele, não o que ele faz com a memória cheia. Não compara com o D3D12 do sistema, e os FPS **não dizem nada de jogo**.
- `NÃO MEDIDO`, código 3: pouca memória livre, ou os dois lados não fizeram o mesmo trabalho. Não é defeito nem resultado.
- O que trazer de volta: os `.txt` e o `quadros.csv` de cada pasta. Têm o nome da placa, o driver e os tempos, sem caminho nem nome de usuário.

## Repetir o `cargo check` sem DXC nem clang

`gerado/` é o que o `prova/fazer.sh` faz a partir dos fontes da branch (`prova/cena.hlsl`, `prova/interfaces.hlsl`, `prova/prova.cpp` e `d3d12/src/painel.hlsl`): seis shaders e tabelas, e o módulo PE de prova. O PE usa os cabeçalhos e as bibliotecas de importação do SDK do Windows. Copiar a pasta para a raiz do fonte e rodar ali:

    sha256sum -c prova/gerado.sha256
    cargo check --release --locked --tests -p fruki-d3d12 -p fruki --target x86_64-pc-windows-msvc
