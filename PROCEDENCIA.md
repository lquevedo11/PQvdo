# De onde veio

Escrito do zero para a Fruki, com **uma exceção**: o layout de texturas de RDNA2 (`nucleo/src/fruki_texture_layout.rs` e o teste dele) segue regras e vetores da Holy Interoperability, MIT. A origem está em [TEXTURAS-RDNA2.md](TEXTURAS-RDNA2.md) e os avisos em `LICENCAS/`, que acompanham qualquer cópia. Dela não veio mais nada: nem carregador, nem biblioteca de console.

Nenhum arquivo, trecho, tabela, shader ou binário de Polar, VODKA, Tequila ou Beddie, nem de jogo.

Usados de fora, sem estar aqui: a [FidelityFX](INTERFACES.md#fidelityfx) (AMD, MIT), a [libHttpClient](http/README.md) (Microsoft, MIT) e a [bink2-decoder](video/README.md) (Apache-2.0, com ressalva de procedência).

Fontes: a documentação pública do Direct3D 12 e do DXGI, o cabeçalho `d3d12.h` do SDK do Windows (usado para compilar a prova; não está aqui) e a especificação "PE Format" da Microsoft; para os controles, a documentação do XInput, do Raw Input e do HID do Windows. A ordem dos botões do DualSense é a que o descritor HID do próprio aparelho declara, como conhecida publicamente; **falta conferir num aparelho**. Os exemplos do DirectX-Graphics-Samples (MIT) só foram compilados à parte e abertos, para teste: nenhum trecho deles está aqui. O `prova/multithreading/` é nosso: não traz nada deles, só aponta para o commit e os pacotes. Do Xbox-GDK-Samples (MIT) foram vistos a lista de arquivos e os nomes dos cabeçalhos que um exemplo inclui, para dizer o que falta; nada foi usado.

Dependências: as crates `windows` da Microsoft (MIT ou Apache-2.0) e as que elas trazem.

**Ressalva.** Quem escreveu `contrato/`, `carregador/`, `d3d12/`, `entrada/`, `app/` e `prova/` tinha lido antes o código da Polar e de outros ports. Isto é código original, não uma "sala limpa" no sentido jurídico, que pede autores sem esse contato.

O que a Fruki assumiu: carregar o módulo, ligar as importações, os objetos COM, as filas e seus relógios, onde a memória nasce, a apresentação e o painel. O que **não** assumiu: executar os comandos na placa, que é do D3D12 do sistema; e nada do dialeto do console.

Licença: ainda não escolhida.
