# Armazenamento local: a `XPersistentLocalStorage`

As 6 funções de [XPersistentLocalStorage](https://docs.xbox.com/reference/system/xpersistentlocalstorage/xpersistentlocalstorage_members), das folhas públicas e de [Local storage](https://docs.xbox.com/build/console-features/storage/local-storage), lidas em 30/12/2026. É uma pasta comum em que o programa escreve por conta própria, para o que pode ser refeito; os salvos são [outra coisa](README.md), e só a biblioteca é a mesma. Vale o mesmo limite: serve a quem compila a fonte contra `fruki_local.h`; um programa **já compilado** ainda não chega nela, e nada está ligado ao `fruki.exe`.

## O anfitrião

| | |
|---|---|
| `fruki_local_configurar(pasta, sizeMB, growableToMB)` | a pasta só deste programa e o que ele declara no `MicrosoftGame.config`. Sem isto tudo devolve `0x80070003` |
| `fruki_local_ao_faltar(perguntar, contexto)` | para um menu: `perguntar` recebe um número e quantos bytes o programa quer, mostra a pergunta e **volta sem esperar** |
| `fruki_local_respondeu(numero, tentou)` | a resposta, de qualquer thread. Devolve falso se o pedido já acabou |

## O que cada uma faz

| | |
|---|---|
| Caminho | UTF-8, e o tamanho conta o zero final. Lugar de menos dá `E_FAIL`, o do Xbox; a folha pede outro no PC |
| Espaço | `usedBytes` é a soma dos arquivos; `totalBytes`, o maior valor declarado; `totalFreeBytes`, a diferença; `availableFreeBytes`, o menor entre ela e o que o disco tem. Ligações não são seguidas |
| Pedir espaço | `S_OK` se o usuário foi tentar, `E_ABORT` se não quis, se o programa cancelou ou se não há a quem perguntar. Não ocupa a fila do programa |
| `MountForPackage` | sempre `0x80070002`, o que a folha manda quando o outro programa não tem pasta: a Fruki não guarda a de nenhum outro |

## Diferente do console

- **O limite é informado, não imposto.** O programa escreve direto no disco; passar do declarado só faz o livre virar zero.
- `SizeMB` não reserva: ao configurar confere-se que o disco o tem (`0x80070070` se não), e outro programa pode ocupá-lo depois.
- Mudar o que se declara não apaga nada. No console, apaga.
- Não é cifrada nem protegida contra edição.
- As folhas não dizem se o tamanho conta o zero final, a codificação do caminho, nem o erro de quem não declarou o espaço.
- A conta anda pela pasta toda a cada chamada: com muitos arquivos, demora.

## Provas

As dos [salvos](README.md#provas), mais `prova-local <pasta vazia, caminho inteiro>`. Em 30/12/2026, Linux e Windows x64 por Wine: a conta com arquivos e pastas surgindo e sumindo no meio, com ligação para fora e com a pasta apagada; e 300 vezes resposta e cancelamento ao mesmo tempo, com um só valendo. ASan, UBSan e TSan sem nada nosso. **Falta** Windows real.
