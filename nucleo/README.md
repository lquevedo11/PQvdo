# FRUKI Core — primeira implementação independente

29/12/2026. Requisito explícito: **nenhum código herdado** de Polar, VODKA, Tequila, Beddie ou outros ports. Esta árvore é uma implementação original escrita para Fruki; não inclui fonte, patch, fixture, binário ou licença copiados de outro port. Não depende de outras crates. A Polar 0.3.5-fg1 é somente referência qualitativa de aceitação (20 FPS nativos na cidade, 30 fora, FG fluido e decalques corretos), não uma dependência de build.

## Contrato de integração para o runtime D3D12 próprio
- `fruki_memory::FrukiMemory`: `update_budget(FrukiBudget)` recebe orçamento e uso medidos e watermark das alocações efetivamente visíveis à consulta, monotonamente. `reserve(FrukiRequest, FrukiHostState)` retorna identificador, **não cria recurso**; o executor chama `commit(id)` apenas depois de sucesso real ou `cancel(id)` se falhou. `note_use(id, FrukiFences)` informa a maior fence de cada fila na submissão. `retire`, `collect_releasable`, `confirm_release` separam aposentadoria, confirmação de conclusão em todas as filas e liberação efetiva. Orçamentos e reservas são bytes reais; memória não confirmada permanece contabilizada, sem somar de novo após watermark.
- `FrukiHostGuard`: update de RAM física e limite de commit a cada >=250 ms, entrada imediata em pressão, recuperação após quatro amostras distintas acima da margem, se ausente fica desconhecida. Prefetch é suspenso, nunca reduz textura automaticamente. Essenciais têm reserva própria e nunca ignoram limite real.
- `fruki_stream::FrukiStreamScheduler`: três filas FIFO, `enqueue` com chave única e limite de trabalho, `schedule(bytes,max_jobs,host)` devolve trabalhos COMPLETOS sem truncar/mip-drop, `complete(key)` após sucesso de submissão ou `retry(key)` para preservar o trabalho. O executor deve ligar as fences à memória real. Não promete produzir streaming sem o contrato do jogo.
- `fruki_telemetry::FrukiFrameWindow`: amostras separadas de intervalos nativos e exibidos em microssegundos, FPS, p50/p95/p99 e pausas >100ms. Sem amostra = None. Não inferir quadros gerados nem hardware real a partir do harness. Atualizar janelas a partir de pontos de instrumentação distintos do executor.
- `fruki_menu::FrukiMenu`: F9 painel rápido, F10 avançado, exclusividade, supressão de repetição, navegação de controle e captura remapeável de um botão ou combinação para abrir o menu. O backend mapeia Xbox/DualSense para ações normalizadas, consome a ativação/soltura e toda navegação enquanto aberto. É estado de menu, não overlay desenhado ainda. UI grafite/turquesa/âmbar, “For Padre Quevedo”, painel translúcido, VSync, Frame Gen, NVIDIA Reflex e opções que o backend realmente suporta; diagnóstico com gráfico de frametime, amostras acessíveis sem copias por quadro.
- `fruki_content::FrukiContent`: descoberta dinâmica de pacotes instalados e autorizados, pedido Ultimate habilitado se autorizado, preferências por ID, sem alterar entitlement/DRM. O pedido não é confirmação de conteúdo ativo; só o executor legítimo informa isso.

- `fruki_settings::FrukiSettings`: typed metadata/intent; app must register only implemented and verified capability, its true default and domain, `Immediate` or `Restart`, and report actual values after application. DrawDistance, VehicleDensity, PedestrianDensity, VSync, FrameGen and Reflex are distinct IDs, not proof of a working backend. Seletor de API previsto por contrato: D3D12 primeiro, Vulkan permanece experimental até existir backend independente testado. A gaveta contextual direita informa descrição de cada ajuste, padrão, valor anterior, efetivo/solicitado e estado imediato ou pendente. F9/F10 e navegação/back fecham primeiro a gaveta, depois o menu principal.

## Verificações
`cargo test --release --locked`: 29 testes passaram, incluindo validade de orçamento, watermark, reserva essencial, fences múltiplas e confirmação de release, pressão/recuperação, fila sem duplicação e reenvio, prioridades e telemetria independente. `cargo check --release --locked --target x86_64-pc-windows-gnu`: passou. Não houve teste em jogo ou na GPU neste componente. O backend precisa confirmar contadores e sincronização nos pontos reais. Nenhuma versão Polar foi alterada. Não é pacote jogável.

## Admissão de transbordo para RAM — revisão
`fruki_spill::FrukiSpill` limita exclusivamente a decisão opcional do runtime de criar recursos na memória não local. Recebe uma amostra atual e medida de RAM física, commit do sistema e orçamento/uso DXGI não local. A menor folga, descontadas margens e reservas não observadas, é o teto. Sem medida válida ou sob pressão, não autoriza transbordo. O backend deve serializar consulta/reserva/commit, invalidar se a consulta falhar, chamar `commit` só após criar, `cancel` se falhar e `confirm_release` só após fences e destruição reais. O watermark só avança se os três contadores de fato refletirem a alocação; se incerto, manter o anterior. Uma liberação já contabilizada não concede crédito até nova amostra. O custo de verificar folga não varre os recursos por pedido. O backend não deve alterar resolução nem introduzir falha artificial de recursos essenciais para usar esta política; adiar apenas streaming de propriedade da Fruki, quando possível. Este é código puro, ainda não integrado ao runtime.

Verificação: 33 testes release aprovados (4 novos de transbordo) e check Windows x64 aprovado.

## Experimento de custo CPU — sem mudar a bancada validada
Ramo experimental baseado em 48db576. As reservas passam a descontar apenas a faixa de commits recém-contabilizada; a coleta visita só recursos em aposentadoria; a medição de spill sem avanço de watermark não revarre recursos vivos. Não altera a regra de prioridade, qualidade, limites, fences ou confirmação de release. A ordenação de pedidos seguros é preservada. A estrutura adicional usa memória O(commits ainda não medidos + aposentadorias aguardando fence).

Microbenchmark isolado na nuvem, sem GPU ou jogo: 1.024 ciclos de remoção/realocação e atualização do orçamento, mais 1.024 amostras de spill sem watermark novo; 7 pares alternados de builds release, mediana em microssegundos totais. A assinatura de estados do cenário coincidiu em todas as 56 execuções. O benchmark é sintético, não corresponde a FPS no jogo.

| Recursos lógicos vivos | Ciclo misto original | Ciclo misto experimental | Poll spill original | Poll spill experimental |
|---:|---:|---:|---:|---:|
| 64 | 748,64 | 205,38 | 179,26 | 16,80 |
| 1.024 | 11.046,15 | 349,91 | 3.273,53 | 16,40 |
| 4.096 | 41.770,97 | 337,79 | 14.191,43 | 16,46 |
| 16.384 | 214.058,02 | 302,90 | 71.587,38 | 16,49 |

Rodar `cargo run --release --locked --example fruki_hot_paths -- 4096` nas duas revisões para medir; o resultado inclui a assinatura da sequência lógica, não só tempo. 35 testes passaram (33 antigos, 2 aleatorizados de equivalência com varredura de referência), mais check Windows x64. A base 48db576 e a bancada Iris/RTX continuam intactas; requer integração e teste A/B real antes de escolher a otimização.

### Experimental priority reserves
A prefetch-only queue could occupy every pending slot while host pressure stopped
prefetch progress, leaving no admission path for incoming visible or essential
jobs. An isolated test reproduced the failure (Full even for an Essential job).
Default capacities of at least 3 now reserve one outstanding slot for Essential
and one additional slot for Visible. For a capacity of 2 only Essential gets one
reserved slot; capacity 1 retains its behavior. Explicit
`with_priority_reserves` configures larger reservations or disables them. The
total bound is unchanged, and queued plus in-flight jobs share the accounting.
Rejected lower-priority producers must retry; no accepted job is silently
discarded. This is admission liveness protection, not a claim of gameplay
quality or frame rate; byte/RAM pressure is managed separately.
38 release tests passed, including three new priority-reservation regressions.
Windows x64 cargo check passed. Baseline and previous CPU branch are unchanged.
