# FRUKI

Runtime próprio para programas Direct3D 12. **Protótipo: não roda jogo nenhum.**

| Pasta | O que é | Quem mantém |
|---|---|---|
| `nucleo/` | `fruki-core`: memória, fila de streaming, telemetria, menu, ajustes, pacotes (subtree da branch `fruki-core-original`) | Foguetero |
| `contrato/` | o que o runtime promete a quem decide a memória, e a ponte com a `fruki-core` | os dois |
| `carregador/` | leitor e mapeador de módulos PE x64 | runtime |
| `d3d12/` | objetos COM com a disposição pública do `d3d12.h`, e o apresentador com o painel | runtime |
| `entrada/` | controles: o que é do menu, o que é do jogo, e nunca os dois | runtime |
| `efeitos/` | confere os pedidos à FidelityFX e os passa às DLLs oficiais da AMD, que não estão aqui ([como](INTERFACES.md#fidelityfx)) | runtime |
| `http/` | cliente HTTP em C++ por cima da libHttpClient oficial; experimental, o `fruki.exe` não usa ([como](http/README.md)) | runtime |
| `video/` | leitor de Bink 2 à parte, sem som nem tela; o `fruki.exe` não usa ([como](video/README.md)) | runtime |
| `app/` | `fruki.exe`: conferência, janela e menu | runtime |
| `prova/` | a cena de teste, em C++ e HLSL nossos | runtime |

## Contrato

`fruki_contrato::Politica`, uma por dispositivo, dada em `fruki_d3d12::usar_politica`:

- `colocar(&Pedido, medir) -> Option<Onde>`: só para buffer ou textura que a placa apenas lê. `medir()` pergunta ao sistema na hora e deve ser chamada com a trava de quem decide na mão, depois de ler o `committed_sequence`.
- `None` em `colocar` é "agora não", e só vale para um pedido `adiavel`, que só a própria Fruki faz. O que o programa cria nunca é adiado, recusado nem diminuído.
- `Some(Onde::Pc)` já é uma reserva de memória do PC.
- `pc(medir)`: como está a memória do PC. Sem resposta, `Prefetch` não anda.
- depois vem sempre `criado(&Pedido, Onde)` ou `desfeito(id)`. Alvos, escrita e blocos vão direto ao `criado`.
- `liberado(id)`: depois que a memória voltou ao sistema.
- `enviado(&Epocas, &Epocas)`: até onde foi enviado e concluído, por tipo de fila. Várias filas do mesmo tipo dividem um relógio que nunca adianta.
- Um pânico tira a política de cena, e tudo volta a nascer na placa.

`Admissao` liga isto ao `FrukiMemory` e ao `FrukiSpill`, com uma trava só, e lê a hora já com ela na mão. O que não cabe no orçamento nasce na memória do PC, com a mesma imagem, se o `FrukiSpill` reservar:

| Situação | Recurso do programa | Envio da Fruki |
|---|---|---|
| cabe na placa | placa | placa |
| placa cheia, PC medido, saudável e com folga | PC, reservado | PC, reservado (adiantado: espera) |
| placa cheia, PC sem medida, sob pressão ou sem folga | placa, e o Windows se vira como sem a Fruki | espera |
| orçamento da placa sumiu depois de já ter vindo | placa, sem crédito no livro | adiantado: espera; visível: espera até 250 ms e vai para a placa sem crédito; essencial: vai já |

- A folga é a menor entre RAM livre, commit livre e orçamento não local do DXGI. Falha em qualquer consulta invalida as três.
- **O watermark nunca anda.** A RAM e o commit são do sistema todo e o uso não local é do processo todo: nenhum contador diz que uma queda foi de um recurso certo. Então a reserva conta até o recurso ser liberado, mesmo depois de já aparecer na medida. O que está no PC conta em dobro, o transbordo para mais ou menos na metade da folga real. Só um sinal por recurso permitiria avançar.
- `Admissao::com_teto` é só de diagnóstico: recusa na placa o que passar de um tanto, sem tocar nas medidas. Só o `fruki.exe transbordo` usa. `decisao()` e `retrato()` contam o que foi decidido e o que os livros guardam.
- `recusado(id, onde, HRESULT)` avisa quando foi o driver, e não a política, que disse não.
- Buffers de envio e leitura do programa vão para o PC porque ele pede; não são transbordo e não passam por reserva.

O runtime **não** sabe que recurso cada lista usa (tabelas de descritores não dizem), então `note_use` só serve a recursos da própria Fruki; nos do programa vale a regra do D3D12, de soltar só o que a placa já largou.

### Envios

`fruki_d3d12::Envios` executa o `FrukiStreamScheduler`: `pedir(chave, classe, descrição, dados)` e, a cada quadro, `quadro()`.

- Cria o recurso, passando pela `Politica` com a classe do pedido, e enche-o pela fila de cópia. No máximo `por_vez` bytes por chamada.
- `complete` só quando `quadro` entrega, depois de a placa **terminar** a cópia, e não no envio como o núcleo permite: até lá a chave não repete e ninguém recebe um recurso pela metade.
- Sem lugar, ou sem memória, o pedido volta com `retry` e nada se perde. Recusado pelo D3D12, é entregue como erro e os outros seguem.
- Com a fila cheia o `pedir` recusa e **devolve os dados**, para pedir de novo. O núcleo guarda um lugar para o essencial e um para o visível (com três ou mais), então os adiantados parados por pressão no PC não barram o que se vê.
- Se o sinal da cerca falhar depois de a cópia já ter ido, `quadro` devolve o erro, nada se perde e o sinal é tentado de novo na chamada seguinte. Ao soltar, os `Envios`, o apresentador e `executar` só devolvem memória com a cerca no valor ou com a perda que `GetDeviceRemovedReason` confirma; a cerca em `u64::MAX` sozinha não basta.
- Ao soltar, e só ali, a espera tem prazo: 5 s. Uma placa que não anda e não é dada por perdida não prende o programa. A espera de cada quadro segue sem prazo.
- Sem nenhuma das duas provas **a memória fica presa até o fim do programa**, de propósito, e continua contada como viva. `fruki_d3d12::retidas()` diz quantas vezes, e o `fruki.exe` mostra e acaba em `ERRO`. O normal é zero.
- O recurso chega em `COMMON`, sem precisar de barreira.

Quem chama hoje é só o `conferir`. Um programa carregado faz as próprias cópias, e a Fruki não tem como saber a prioridade delas.

`FrukiContent` ainda não tem quem o chame: falta um manifesto de verdade.

### Medição

`fruki.exe medir <pasta>` repete uma carga nossa, sempre a mesma, com e sem o controlador de memória (`Admissao`), numa ordem em que os dois lados pegam cada momento por igual. Cada quadro sobe recursos pelos `Envios`, faz uma computação, oito desenhos e oito cópias. Escreve na pasta `quadros.csv`, com cada quadro de cada corrida, e o cache dos nossos dois pipelines.

- **Tempos separados:** CPU no envio, CPU no desenho, CPU parada esperando a placa, e a placa por carimbos de tempo da fila gráfica. A cópia da fila de cópia não tem carimbo: sai o tempo do pedido à entrega, que inclui a espera de um quadro para o outro.
- **Só compara o que é igual:** os bytes enviados, a imagem e os últimos buffers têm de ser idênticos em todas as corridas, e iguais ao que foi pedido. Se o controlador adiou e a carga mudou, dá `NÃO MEDIDO`, código 3.
- **O ruído vai ao lado da diferença:** é a maior distância entre corridas do mesmo lado. Diferença menor que ele, ou que 5%, sai como `não se distingue`. São muitas linhas, e uma pode passar por acaso: só vale o que se repete rodando de novo.
- **O lado "sem" ainda é a Fruki**, só que com tudo na placa e nada esperando. Isto não mede a Fruki contra o D3D12 do sistema.
- **Cache frio é sem o nosso arquivo.** O do próprio driver não se apaga daqui.
- Usa poucas dezenas de MB. Com menos de 1 GB livre na RAM ou no orçamento da placa não começa.
- Sem janela nem VSync: os FPS são de quadros prontos, não exibidos. **Não dizem nada de jogo**, e por software só provam que o instrumento funciona.

### Teto inventado

`fruki.exe teto <pasta>` mede o que o `medir` não alcança: a admissão sob pressão, sem encher memória nenhuma. O teto de 5 MB só existe na conta que a política ouve. Uma cena nossa pede, a cada 5 ms e em rajadas, recursos essenciais, visíveis e adiantados, e cada um fica 12 quadros. São quatro lados, com as mesmas ofertas nos mesmos instantes:

- **sem teto**, a referência;
- **teto cego**, em que o que não cabe espera, seja o que for. É a base da comparação;
- **admissão**, a `Admissao` de verdade ouvindo o mesmo teto, com 512 KB guardados para o essencial;
- **segura**, a mesma admissão e a mesma reserva, com o adiantado parado enquanto um visível espera lugar. Só existe neste teste: a política da Fruki não mudou.

O que vale é a **oferta entregue no prazo**. As ofertas são as linhas do calendário, e não o que chegou; o prazo corre do instante marcado nele, e não de quando se pediu. Num corte fixo, com fila ainda, cada uma está em um só estado: no prazo, tarde, pendente vencida, pendente a vencer ou recusada. Esvaziar e ler de volta vêm depois e não mudam a conta. Perder ou atrasar uma oferta nunca melhora a conta da classe dela.

Pode melhorar a de outra, porque abre lugar: por isso as classes se leem juntas, e uma oferta que nunca chega, nem depois do corte, dá `NÃO MEDIDO`.

- Os prazos são 17,5 ms para o essencial, 52,5 para o visível e 102,5 para o adiantado. **São escolha nossa**, e a resposta depende deles: por isso saem também outros três de cada um. Caem no meio de um passo de 5 ms, porque as entregas só se veem no começo de cada um.
- Um prazo maior deixa mais ofertas `a vencer` no corte. É igual para todos os lados, mas as porcentagens de prazos diferentes não se comparam entre si.
- O p95 e o p99 são **secundários**: só veem o que chegou até o corte, e melhoram se o que demora se perder.
- `ofertas.csv` tem uma linha por oferta e corrida: chave, classe, bytes, oferta, limite, corte, vezes que pediu, vezes que achou a fila cheia, adiamentos, quando foi admitida, entregue ou recusada de vez, e como estava no corte e no fim.
- **Ruído zero não é certeza.** É o mesmo calendário repetido, e por software quase nada varia. Outro calendário, outro teto ou outros tamanhos podem dar outra resposta.
- **Só compara trabalho igual.** Cada recurso é lido de volta e conferido, e bytes, cópias e imagem final têm de ser os mesmos nas 16 corridas. Se uma oferta nunca chegar, os quadros atrasarem, o teto não apertar ou o PC ficar sem folga, dá `NÃO MEDIDO`, código 3.
- **O essencial nunca espera**, em lado nenhum: os `Envios` não deixam. Este teste não pode mostrar essencial mais rápido, só se ele cabe no teto.
- **Passar do teto aqui não custa nada.** Numa placa cheia custaria, e este teste não diz quanto. Um lado que espera menos porque passou do teto não ganhou.
- **Ninguém transborda para o PC**, em placa nenhuma, para o trabalho ser o mesmo. Disso trata o `transbordo`.
- O tempo de CPU dos lados não é comparado: só a admissão mede a memória.
- `adiantado na frente de visível` conta os adiantados que entraram enquanto um visível maior esperava lugar.

### Controle

`fruki_entrada::Entrada` recebe a leitura crua e devolve o que é do menu e o que é do jogo. O programa carregado só tem o `XInputGetState` da Fruki, que mostra o segundo.

- O painel rápido (F9) só mostra: o jogo continua recebendo tudo. O completo (F10) e a troca de atalho tomam o controle, e o jogo o vê parado, como sem foco.
- O que estava apertado nesse momento só volta a valer depois de solto, botão por botão, inclusive ao religar o controle, voltar o foco ou mudar de fonte.
- Atalho é **um botão**. Pares são recusados: o jogo veria o primeiro antes do segundo, ou todo aperto do primeiro teria atraso. O botão escolhido some para o jogo, e o painel avisa. Os que o menu usa também são recusados.
- De fábrica: no DualSense o touchpad abre o painel completo, porque nenhum jogo o vê pelo XInput. **Num controle de Xbox não há atalho de fábrica**: todo botão que o XInput mostra é do jogo. F10 no teclado, e lá se escolhe um.
- Trocar: conflito, par, desistência, 10 s sem apertar, ou perder foco ou controle guardam o antigo. F10 no teclado abre e fecha sempre.
- Os atalhos ficam em `%LOCALAPPDATA%\Fruki\controle.txt`, um por família de controle, só com nomes de botão. O arquivo é trocado de uma vez; estragado, vale o de fábrica e ele só é substituído na próxima troca.
- Um aparelho de cada vez, o que está em uso. Outro só toma a vez depois de 100 ms usado com o atual parado, o que a cópia de um emulador (Steam Input) não faz. Assim um aperto nunca chega em dobro, e um Xbox parado não cala o DualSense.

Limites: não há como saber pelo Windows que dois aparelhos são o mesmo, só que se mexem juntos; uma cópia com mais de 100 ms de atraso passaria por outro aparelho; com a cópia XInput valendo, o touchpad não aparece e F10 é o caminho; um programa que carregue o XInput por conta própria escapa do filtro; sem vibração; o DualSense por Bluetooth só funciona no modo simples, em que ele começa.

## Interfaces do Direct3D 12

| Interface | Estado |
|---|---|
| `ID3D12Device1` | os três métodos, repassados ao sistema com os objetos dele. Num sistema que não a tem (Windows 10 antes da 1607) a criação do dispositivo falha com `E_NOINTERFACE`, em vez de anunciar o que não funcionaria |
| `ID3D12PipelineLibrary` | inteira. Os bytes que o programa dá a `CreatePipelineLibrary` têm de durar o que durar a biblioteca, como no sistema: ele não copia, e a Fruki também não. Se o driver não tem, o erro dele (`DXGI_ERROR_UNSUPPORTED`) chega ao programa |
| `ID3D12Device2` a `ID3D12Device10`, `ID3D12GraphicsCommandList1` a `8` | por nível máximo realmente obtido por QI no sistema; os níveis acima dele são recusados. Dispositivo 1 continua obrigatório. O que falta dentro delas está abaixo |
| `ID3D12Fence1` | se o hospedeiro tiver a interface, expõe as flags reais de criação; senão recusa por QI com `E_NOINTERFACE` |
| `ID3D12Device11` em diante, lista `9` em diante, `ID3D12PipelineLibrary1`, `ID3D12Resource1`, `ID3D12Heap1` | recusadas com `E_NOINTERFACE` |
| `IDXGIFactory` a `IDXGIFactory6`, `IDXGISwapChain` a `IDXGISwapChain3` | inteiras, repassadas ao sistema com a fila dele; as telas voltam com a nossa casca |
| `IDXGIFactory7`, `IDXGISwapChain4` | oferecidas só se o sistema as tem; senão, `E_NOINTERFACE`. Outra falha dele ao consultar sobe ao programa. O aviso de placa que entra ou sai e os metadados de HDR vão ao sistema como vieram, e o código dele volta |

- **Negociação de níveis de interface:** em cada criação, a Fruki começa pelo topo e desce somente se o QI devolve `E_NOINTERFACE`. Guarda a maior interface tipada obtida em um enum: os métodos dos níveis anteriores usam só o prefixo herdado, sem QI, AddRef nem alocação a cada comando. O nível é fixo por objeto; tabelas de QI separadas por nível também filtram consultas pela identidade e pela interface privada da Fruki. Não confundir nível de interface com feature level: as limitações de recursos abaixo continuam. Referências: [regras públicas de QueryInterface](https://learn.microsoft.com/en-us/windows/win32/com/rules-for-implementing-queryinterface) e [herança de ID3D12Device10](https://learn.microsoft.com/en-us/windows/win32/api/d3d12/nn-d3d12-id3d12device10). Os testes Windows simulam hosts com níveis intermediários, verificam chamadas, identidade e recusa pelo filho, e contam as consultas; a execução deles precisa de um D3D12 de PC que ofereça as interfaces topo para a simulação.
- **Cerca 1:** consulta uma vez a interface do host no nascimento e guarda apenas o retorno imutável de [GetCreationFlags](https://learn.microsoft.com/en-us/windows/win32/api/d3d12/nf-d3d12-id3d12fence1-getcreationflags), não os argumentos pedidos pelo programa. Sem QI nem nova referência por Signal/Wait/consulta de valor. Sem Fence1, recusa inclusive pela identidade e pela interface privada; outras falhas de QI não são convertidas em ausência de suporte. Os testes Windows comparam flags e sinal da fila no host real e simulam uma cerca antiga (sem Fence1), incluindo identidade, remoção de referências, contagem de QI e propagação de erro. Abrir/compartilhar handles continua sem implementação.
- **Dentro do `ID3D12Device10`, não existe:** objeto de estado e traçado de raios, metacomando, sessão protegida, sessão de cache de shader, rastreador de vida, bloco de memória já existente, sampler feedback. Criar responde `E_NOTIMPL` com a saída nula, e `CheckFeatureSupport` diz que não há, mesmo que o driver tenha.
- **Comando de lista não devolve código.** Gravar um que não existe marca a lista, e o `Close` dela responde `E_NOTIMPL`. `Reset` limpa.
- **Pipeline em fluxo** (`CreatePipelineState`) com um pedaço que a Fruki não conhece é recusado com `E_NOTIMPL`: sem o tamanho dele, um objeto nosso poderia chegar ao driver.
- **Um dispositivo por placa.** Criar de novo com o primeiro ainda vivo devolve o mesmo objeto, com a política com que ele nasceu.
- **Nulos numa lista** de cercas ou de objetos são recusados com `E_INVALIDARG` antes do driver, que pode não aguentar. Isto passou a valer também em `MakeResident` e `Evict`.
- **`SetResidencyPriority` não tem resposta que se leia.** Provado é que o driver recebe os objetos e valores certos, não que ele faça algo com isso. A política de memória da Fruki também não olha para essa prioridade.

### Apresentação e programas de PC

`fruki.exe dxgi` abre janelas e percorre a apresentação no sistema e na Fruki com a mesma função: criar pelas duas formas, 59 quadros lidos de volta, quatro deles com dez bits por cor, mudar de tamanho 42 vezes, metadados de HDR, recusas e quem é dono de quem. Os códigos têm de ser os mesmos.

Isto **não é prova de HDR na tela**. Metadado não se lê de volta, a Microsoft [não promete que chegue ao monitor](https://learn.microsoft.com/en-us/windows/win32/api/dxgi1_5/nf-dxgi1_5-idxgiswapchain4-sethdrmetadata) e hoje aconselha a não usá-lo; a Fruki só o repassa a quem ainda o usa. O espaço de cor do HDR10 só é ligado no teste se a tela disser que o aceita: na RTX 4050 ela disse, e ele foi ligado igual nos dois lados. Do aviso de placa está provado o registro, também nela; um aviso chegando, nunca.

Pedir a mesma tela duas vezes dá o mesmo objeto COM enquanto alguém o segura, também com vários fios pedindo juntos. A Fruki só o lembra por referência fraca: soltas as telas, `ResizeBuffers` é aceito, e com uma na mão é recusado, como no sistema. O próprio comando confere primeiro que o sistema se comporta assim; se numa máquina não for, ele para no lado do sistema.

`fruki.exe programa <exe>` abre um programa D3D12 de PC pela Fruki. É um diagnóstico, **não um jeito de jogar**:

- Roda código nativo com os direitos de quem chamou: só um programa em que se confia.
- Só serve o que o nosso carregador aceita, sem importação adiada e com TLS nos [limites de hoje](INTERFACES.md#tls-do-módulo), provado também num Windows 11 com módulos nossos. Exceção de C++ não é suportada: o programa para com o motivo ([o porquê](INTERFACES.md#exceções-do-módulo)).
- Para o Windows o programa ainda é o `fruki.exe`: `GetModuleFileName(NULL)` e os recursos do módulo são os dele. Quem procura arquivos ao lado de si só os acha se o `fruki.exe` estiver na mesma pasta.
- O que ele pede por `GetProcAddress` vem do sistema, sem passar pela Fruki. O menu ainda não aparece por cima.
- As placas (`IDXGIAdapter`) são as do sistema, e a fábrica que se pede a uma delas também. Uma cadeia criada por essa fábrica não reconhece a nossa fila.
- Falta alguma função: sai a lista, com os nomes, e nada roda.

### Cache de pipelines

`app/src/cache.rs`, **desligado sem uma pasta**, e hoje só os testes `interfaces <pasta>`, `medir` e `cache` o ligam. Guarda apenas pipelines da própria Fruki, criados por ele com shader nosso: o runtime não passa por ali, e nada de um programa carregado vai para o disco.

- A chave do arquivo é a placa, a versão do driver e a da Fruki. Sem versão do driver não há cache. A de cada pipeline é o nome com a soma dos shaders, da assinatura e de todo o estado da descrição: mudou um deles, é outro pipeline. O que usa disposição de vértices ou saída de fluxo, que a soma não cobre, fica fora do cache; nada nosso usa. O Direct3D ainda recusa por conta própria o que for de outro driver, placa ou versão dele.
- Arquivo de outra chave, cortado, estragado ou recusado pelo sistema nunca é erro: começa vazio e é trocado inteiro. A soma pega estrago, não má-fé.
- Os bytes do nosso cache ficam presos à biblioteca do sistema (`fruki_d3d12::biblioteca`), e só somem quando ela sumir, mesmo que ele a segure além da nossa última referência.
- O arquivo vai até 64 MB, com o cabeçalho, na escrita e na leitura. O que passaria disso é recusado antes de ser alocado, e o arquivo anterior fica.
- Sem biblioteca no sistema, ou com cada leitura recusada, os pipelines são criados toda vez e nada mais muda.
- **O arquivo não compensa.** Três corridas do `cache` na RTX 4050 (driver 32.0.16.2147, cache do driver já cheio), 36 pares cada, mediana do par:

  | Comparação | Diferença | Mais lento em |
  |---|---|---|
  | do arquivo contra direto | +209, +173, +238 us | 24, 20 e 24 de 36: pelo nosso critério (27), sem diferença que se afirme |
  | do arquivo contra sem arquivo | +714, +724, +917 us | 25, 31 e 31 de 36 |
  | sem arquivo contra direto | -686, -794, -643 us | 8, 8 e 6 de 36: mais rápido nas três |

  A última linha **não é um cache de memória que acertou**: nesse caminho a biblioteca nasce vazia, os dois pipelines são criados do mesmo jeito e nenhum é lido. Por que ainda assim sai antes, não se sabe; pode ser só a ordem em que o driver acorda. Um modo só de memória só ganharia ao pedir o mesmo pipeline duas vezes no mesmo processo, e nada na Fruki faz isso. Por isso ele não existe, e o cache segue desligado.
- `fruki.exe cache <pasta>` diz em que passo o tempo vai (ler, conferir, abrir a biblioteca, pedir, criar) e compara com criar direto, sem cache nenhum, que é a referência. Escreve `cache.csv` na pasta. Não mede o primeiro uso da vida de um pipeline.

## O que o runtime recusa

Interfaces além das de cima (`E_NOINTERFACE`), objetos divididos entre processos (`E_NOTIMPL`); no carregador, TLS fora dos [limites](INTERFACES.md#tls-do-módulo), importação adiada e .NET. O que falta de importação vem numa lista só, e o que um módulo adia também, só para informar.

## O que funciona e o que falta

Por software quer dizer: provado no D3D12 emulado, sem placa física. A primeira placa física:

| Placa | Programa | `conferir` | `ensaio` | `transbordo` |
|---|---|---|---|---|
| Intel Iris Xe (`8086:9a49`, divide a memória do PC), driver 32.0.101.7085, Windows 11 | o da `fruki-bancada-rtx4050`, commit `803daf7` | `CERTO`, 0 | `CERTO`, 0. VSync: 61 e 66 FPS ligado, 400 desligado | `NÃO PROVADO`, 3, como tem de ser: não há para onde transbordar |

Só a cena sintética, com teclas e controle simulados: 400 FPS ali não dizem nada de jogo.

A segunda, com memória própria: RTX 4050 Laptop, driver 621.47 (32.0.16.2147), Windows. Resultados informados por quem rodou:

| Fonte | Comando | Resultado |
|---|---|---|
| `803daf7` | `conferir`, `transbordo`, `ensaio` | `CERTO`. 256 KiB foram para a RAM sob um teto de admissão de 64 KiB, voltaram idênticos e a reserva foi a zero |
| `c229121` | `conferir`, `transbordo`, `ensaio` | `CERTO` |
| `c229121` | `interfaces cache` | `ERRO` no lado do sistema, antes de chegar à Fruki: a premissa era do teste, e estava errada (abaixo) |
| `b5a2d77` | `device10`, `dxgi` | `CERTO` |
| `4050f67` | `device10` | `CERTO`: 10 códigos iguais, 5 recursos, 0 vivos |
| `4050f67` | `dxgi` | `CERTO`: 36 códigos iguais, 59 quadros certos e 40 mudanças de tamanho de cada lado, 0 vivos. O registro do aviso de placa e `SetColorSpace1` do HDR10 deram `S_OK` nos dois |
| `4050f67` | `interfaces` | `ERRO` no lado do sistema, antes de chegar à Fruki: outra vez o defeito era do teste (abaixo) |
| `4050f67` | `cache`, três vezes | `CERTO`; os tempos estão em [Cache de pipelines](#cache-de-pipelines) |
| `b8ef231` | `interfaces` | `ERRO`, na comparação: o sistema anuncia a sessão de cache de shader (`0x7f`) e a Fruki, que não a tem, não (`0x3f`). É o que ela deve fazer; o teste é que exigia igualdade. Antes disso, 9 prioridades e 10 controladores de diagnóstico deram `S_OK` nos dois lados, sem dispositivo removido |
| `f780e66` | `interfaces` | `CERTO`: 39 respostas como se espera, computação e desenho idênticos, 0 vivos. Recusas certas, um dispositivo só com 8 fios, biblioteca de 3164 bytes, cache estragado ou de outro driver recusado e refeito; no fim, 2 lidos e 0 criados |
| `c84438f` | `medir`, três vezes | `CERTO`. Sem diferença entre com e sem o controlador que passe do ruído |
| `4b47f90` | a cena de traçado de raios do [pacote](transporte/LEIA-ME.md) | código 0 em 0,66 s: os 64 raios certos |
| `4b47f90` | `programa efeitos.exe efeitos` | código 0, e o mesmo programa sozinho também: FSR 3.1.6 e 2.3.4, imagens iguais dos dois lados. Alocador do programa e descritor repetido recusados, 0 vivos, nada retido ([detalhes](INTERFACES.md#fidelityfx)) |
| `4b47f90` | a prova HTTP do pacote | **não rodada**: a detecção automática de proxy estava ligada, e não se mudou nada no PC |

O programa da cena de raios e o do FSR sozinho não dizem em que placa rodaram; a RTX foi identificada pela Fruki, no lado dela.

O `interfaces` pedia prioridade de residência para tudo o que herda `ID3D12Pageable`. Na RTX, bloco e recurso próprio deram `S_OK`; descritores, consultas, pipeline e os lotes com eles deram `E_INVALIDARG`, e no fim `GetDeviceRemovedReason` era `0x887a0001` (`DXGI_ERROR_INVALID_CALL`): **o próprio teste derrubou o dispositivo**. Qual das chamadas foi, não se sabe, porque ele só perguntava no fim. A [documentação](https://learn.microsoft.com/en-us/windows/win32/direct3d12/residency) só fala de prioridade de blocos e recursos. Agora o teste só pede para esses dois, com os quatro valores que ela garante (`MAXIMUM` não é), e pergunta o motivo depois de cada chamada: se o dispositivo cair, para ali e diz em qual. Assim corrigido, passou por essa parte na RTX sem derrubar nada. Um programa que peça o que o sistema não aceita recebe pela Fruki o mesmo erro, e pode perder o dispositivo do mesmo jeito.

O teste compara tudo por igualdade, menos um campo: em `D3D12_FEATURE_SHADER_CACHE` a Fruki tem de dizer o que o sistema diz sem `SHADER_SESSION_DELETE`, bit por bit, e a diferença sai escrita. Na RTX passou inteiro, com as recusas e o cache em arquivo, que vêm depois da comparação. Com isso a bancada sintética está encerrada.

| Opção | Estado | Onde aparece |
|---|---|---|
| VSync | **operacional**, por software e na Iris Xe: vale o intervalo que o `Present` recebeu | menu |
| API gráfica | **operacional**, só DirectX 12. Vulkan não existe | menu |
| Atalhos do controle, guardados no PC | **operacional** com controle simulado; nenhum físico testado | menu |
| Transbordo para a memória do PC com reserva | **aconteceu na RTX 4050**, com uma textura de 256 KiB e um teto de admissão inventado; nunca com a memória da placa cheia de verdade | - |
| FPS nativo e exibido, tempos, memória | **operacional**, por software | painéis |
| Painel rápido, painel completo e gaveta | **operacional**, por software | F9, F10, Espaço |
| Leitura de Xbox (XInput) e DualSense (Raw Input) | escrita, **nunca ligada a um aparelho** | - |
| Envios com prioridade | **operacional**, por software; sem jogo que os use | - |
| Programa D3D12 de PC simples, sem mudar nada nele | **operacional**, por software, com exemplos oficiais da Microsoft: lista em [INTERFACES.md](INTERFACES.md) | - |
| Frame Gen, NVIDIA Reflex | pendente: nada escrito | fora do menu |
| Distância, veículos, pedestres | pendente: dependem de um jogo carregado | fora do menu |
| Resolução, texturas, perfil de memória | pendente | fora do menu |
| Pacotes e edição Ultimate | pendente: só com manifesto e direito legítimos | fora do menu |

O que impede carregar um jogo: [INTERFACES.md](INTERFACES.md). O que fazer a seguir: [PLANO.md](PLANO.md). Roteiro da primeira placa física: [TESTE-RTX4050.md](TESTE-RTX4050.md).

## Verificar

    fruki.exe conferir            a cena pelo D3D12 do sistema e pela Fruki, byte a byte
    fruki.exe ensaio <pasta>      usa o menu com teclas e confere a tela
    fruki.exe transbordo          reserva, cria, lê e libera uma textura na memória do PC
    fruki.exe interfaces [pasta]  o ID3D12Device1 no sistema e na Fruki, com os mesmos códigos e bytes
    fruki.exe device10            o ID3D12Device10 e a lista 8 no sistema e na Fruki, e o que ela recusa
    fruki.exe medir <pasta>       a mesma carga com e sem o controlador de memória, com os tempos e o ruído
    fruki.exe programa <exe> efeitos <pasta>  abre um programa que usa a FidelityFX, com as DLLs oficiais da AMD da pasta
    fruki.exe dependencias <exe> [nomes]  conta as bibliotecas que um executável declara; não o mapeia nem as carrega
    fruki.exe teto <pasta>        ofertas entregues no prazo sob um teto de memória inventado
    fruki.exe cache <pasta>       onde vai o tempo de criar pipelines, com e sem o nosso cache
    fruki.exe janela              a cena com o menu: F9 e F10

Como construir, com que versões, e o que tem de dar certo: [CONSTRUIR.md](CONSTRUIR.md).
