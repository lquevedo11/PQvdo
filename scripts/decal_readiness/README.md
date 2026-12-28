# Polar — prontidão de decalques (diagnóstico experimental)

Este complemento ao `visual_compare.py` existente mede o tempo até uma região fixa recuperar as bordas de uma referência nítida. Não mede VRAM nem prova a causa do desfoque. Também não substitui revisão humana da imagem ou validação real.

## Captura
1. Em um local reproduzível com quadro/cartaz/decalque desfocado, fixe câmera, posição, save, horário, iluminação, resolução, DLSS, AA, sharpening e demais opções. Desative FG durante as capturas de referência para evitar quadros sintetizados interferindo na medição.
2. Capture três execuções independentes: referência 0.3.0, controle repetido 0.3.0, candidata 0.3.3/0.3.5. PNGs de saída com tempo monotônico desde o mesmo evento (ex.: o quadro entra na câmera). Mantenha o intervalo e duração idênticos, idealmente 100 ms por captura. Faça primeiro série com pressão baixa e depois com pressão observada, sem forçar esgotamento do sistema.
3. Escolha manualmente uma captura comprovadamente nítida da referência (não escolha pelo maior score). Se a referência nunca ficou nítida, o resultado é inconclusivo. Recorte as coordenadas fixas [x,y,largura,altura] que cobrem só o decalque, sem HUD ou movimento. Guarde as imagens localmente, não publique conteúdo do jogo.
4. Informe a mesma identidade de hardware/configuração em todos os runs. Cruze o período com os contadores do port: orçamento/uso da VRAM, RAM livre, recusas, espera de streaming e uploads. Uma correlação temporal não prova causalidade.

Exemplo de manifesto (repetir os objetos e amostras reais para todos os runs; não usar os valores ilustrativos em uma medição):
```json
{"scenario_id":"decal-A","settings_sha256":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","hardware_id":"RTX4050-local","reference":"a/sharp.png","roi":[20,30,160,120],"consecutive":3,"max_gap_ms":250,"runs":{"reference":{"scenario_id":"decal-A","settings_sha256":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","hardware_id":"RTX4050-local","samples":[{"ms":0,"png":"a/000.png"},{"ms":100,"png":"a/001.png"},{"ms":200,"png":"a/002.png"}]},"control":{"scenario_id":"decal-A","settings_sha256":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","hardware_id":"RTX4050-local","samples":[{"ms":0,"png":"aa/000.png"},{"ms":100,"png":"aa/001.png"},{"ms":200,"png":"aa/002.png"}]},"candidate":{"scenario_id":"decal-A","settings_sha256":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","hardware_id":"RTX4050-local","samples":[{"ms":0,"png":"b/000.png"},{"ms":100,"png":"b/001.png"},{"ms":200,"png":"b/002.png"}]}}}
```

```sh
python decal_readiness.py captura.json --out prontidao.json
python -m unittest -v
```
Dependências: Python 3.10+, numpy, Pillow. Os limites são heurísticos (razão de gradiente 0,85 a 1,2; correlação de bordas >=0,9; erro médio de luma <=8). A prontidão exige 3 amostras consecutivas sem lacuna maior que a configurada. Não proclame vencedor se referência/controle falharem ou a repetição variar mais que o possível ganho. A ferramenta não certifica alinhamento da cena, captura independente ou identidade de hardware: estas precisam ser verificadas pelo operador. Não usa nenhum arquivo do jogo.

A versão revisada também analisa todo o trecho após a primeira confirmação, identifica novos intervalos de borrão, recuperação observada, lacunas de captura, borrão até o fim e fração de tempo nítido estimada. `first_ms` é chegada da nitidez, não estabilidade. `final_contiguous_ready_ms` só é preenchido se o segmento final contém pelo menos as amostras consecutivas requeridas. Duração de borrão é uma estimativa por amostra anterior, não medição contínua. Lacunas nunca contam como tempo nítido. Se a referência ou o controle também tiverem perda, o status sinaliza revisão dos três em vez de atribuir toda a instabilidade à candidata. Registre a opção experimental deliberadamente variada no campo opcional `experiment` de cada run, fora de `settings_sha256`, que deve representar todas as demais configurações idênticas. Seis testes sintéticos.
