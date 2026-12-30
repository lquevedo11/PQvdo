# Vídeo Bink 2, experimental e à parte

Lê um `KB2` inteiro na memória e entrega os quadros em YUV 4:2:0, com alfa e tempo. Só processador, sem `unsafe` no adaptador. O runtime não usa isto, e nada daqui entra no `fruki.exe`.

    cd video && cargo test --release --locked

**Quem decodifica não é a Fruki**: é a [`bink2-decoder`](https://github.com/codingkoala/bink2-decoder/tree/2e709c23023d0af75eead5e93cdeb4e5c19f4128), Apache-2.0, na revisão `2e709c2`. O cargo a traz; a fonte não está aqui, e quem distribuir algo com ela leva a licença junto.

**Procedência dela, a pesar antes de entregar.** Ela se diz "sala limpa", mas a especificação que segue foi escrita estudando um decodificador LGPL do FFmpeg (`docs/SPEC.md`, "Provenance"), e o próprio texto avisa que isso não é parecer jurídico. A licença Apache é dos autores dela; a Fruki não verificou mais que isso.

## O que está provado

- 4 testes nossos, no Linux e no alvo Windows por software: quadro chave e seguinte, tempos, fim, arquivo cortado, índice e dimensões errados, e erro que não vira quadro. O arquivo do teste é montado no próprio teste: 32×32, cinza, mudo.
- Na dependência passam os 90 testes e o exemplo da documentação; 2 pedem vídeo real e ficam de fora.

## O que falta

- **Nenhum vídeo real foi aberto.** Fidelidade de imagem não provada.
- Som: as trilhas são contadas, não decodificadas. Não há apresentação na tela nem sincronia.
- Não substitui a biblioteca de vídeo de console nenhum: tipos, tabelas e alocadores dela não são públicos.
