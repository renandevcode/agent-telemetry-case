# E7: tabelas (análise e carga direta)

Origem de cada tabela entre parênteses. Nada aqui é estimado, exceto onde está escrito "estimativa".
Sem chamada de modelo na E7. Dados da linha de base (E6) são os mesmos 25 + 25 do `evidence/e6/`.

## 1. Carga direta na busca (sem modelo; 200 requisições por nível; 50 usuários, 8 perfis de filtro)

(`carga-busca/*/requisicoes.jsonl`, `carga-busca/*/etapas.jsonl`, `carga_busca_resumo.json`, `carga-busca/resumo_etapas.json`)

| Nível | Req | OK | Erros | Duração (s) | Vazão (req/s) | Cliente p50/p95/máx (s) | Pedido no servidor p50/p95/máx (ms) | Check médio/p95 (ms) | Autorização / pedido | Busca CPU máx % | OpenFGA CPU máx % | Postgres CPU máx % |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| 1 | 200 | 200 | 0 | 241.8 | 0.83 | 0.170 / 0.969 / 1.342 | 169 / 968 / 1339 | 2.30 / 3.59 | 97.4% | 16 | 148 | 49 |
| 5 | 200 | 200 | 0 | 112.7 | 1.77 | 0.248 / 1.263 / 1.331 | 245 / 1260 / 1328 | 3.12 / 4.88 | 97.1% | 64 | 436 | 143 |
| 10 | 200 | 200 | 0 | 110.0 | 1.82 | 0.389 / 2.050 / 2.248 | 384 / 2048 / 2245 | 5.06 / 9.02 | 97.6% | 74 | 494 | 153 |
| 25 | 200 | 200 | 0 | 106.5 | 1.88 | 0.948 / 4.796 / 5.141 | 945 / 4788 / 5133 | 11.80 / 21.74 | 98.7% | 71 | 496 | 164 |
| 50 | 200 | 200 | 0 | 106.2 | 1.88 | 1.777 / 9.366 / 9.687 | 1761 / 9358 / 9669 | 21.64 / 43.16 | 99.0% | 68 | 488 | 179 |

| Nível | Chamadas por consulta ao banco (média, ms): acquire / usuario_existe / candidatos | p95 candidatos (ms) |
|---|---|---|
| 1 | 0.22 / 0.32 / 3.68 | 18.34 |
| 5 | 0.47 / 0.55 / 5.76 | 31.52 |
| 10 | 0.78 / 0.90 / 7.07 | 38.05 |
| 25 | 1.22 / 0.97 / 8.16 | 44.38 |
| 50 | 3.36 / 1.21 / 9.77 | 53.06 |

Checks por pedido (média): {'c1': 159.82, 'c5': 159.82, 'c10': 159.82, 'c25': 159.82, 'c50': 159.82}
Checks totais por nível: {'c1': 31965, 'c5': 31965, 'c10': 31965, 'c25': 31965, 'c50': 31965}
Negados (fração): {'c1': 0.7189, 'c5': 0.7189, 'c10': 0.7189, 'c25': 0.7189, 'c50': 0.7189}
Traces ausentes: {'c1': 0, 'c5': 0, 'c10': 0, 'c25': 0, 'c50': 0}
Interrompidas: {'c1': 0, 'c5': 0, 'c10': 0, 'c25': 0, 'c50': 0}
Registros médios: {'c1': 44.92, 'c5': 44.92, 'c10': 44.92, 'c25': 44.92, 'c50': 44.92}

Notas:
- 0 erros e 0 buscas interrompidas pelo orçamento em todos os níveis. Cada busca examina 160 candidatos em média (orçamento 500: não atingido).
- Candidatos por requisição: 160 (fixo, porque a carga é determinística: mesmos pedidos, mesmos usuários). Negados: 71,9%.
- Vazão satura em ~1,9 req/s a partir de c=5. Acima disso a latência cresce, e a vazão não cresce.
- Busca (`search-api`) usa 16% a 74% de CPU de pico; OpenFGA chega a ~490% (a partir de c=5). O gargalo é a autorização, não a aplicação de busca.
- Latência de check: 2,3 ms em c=1 e 21,6 ms em c=50 (média). O p95 vai de 3,6 para 43 ms.
- Consultas do banco aumentam com a concorrência, mas são pequenas: `candidatos` 3,7 ms → 9,8 ms; `acquire` 0,2 → 3,4 ms.
- Concorrência máxima (conferida pelos horários de início e fim, com margem de 5 ms) da linha de base: c=1 → 1; c=5 → 5.

Limitação do Prometheus nesta carga: o exportador envia a cada 60 s e a janela de cada nível é de ~2 min. Os deltas por nível não fecham de forma confiável (o c=1 saiu zerado numa rodada). Por isso as etapas por nível vêm dos traces (Tempo), e o Prometheus só serve para conferência do total: 6 × 31 965 = 191 790 checks acumulados desde o último restart da busca (15:15:05 UTC), que bate com 6 níveis de 31 965: 5 da primeira série e 1 da rodada anterior, interrompida depois de completar seus 200 pedidos. A consulta foi feita antes da segunda série.

## 2. Linha de base (E6): vazão, concorrência, custo e tokens

(`analise.json`, `analise_b.json`, `analise_c.json`)

| Métrica | c=1 | c=5 |
|---|---|---|
| Tarefas | 25 | 25 |
| Duração da rodada (s) | 95 | 22 |
| Vazão (tarefas/min) | 15,79 | 68,18 |
| Pico de concorrência (margem 5 ms) | 1 | 5 |
| Chamadas ao modelo | 61 | 61 |
| Entrada não cacheada (tokens) | 125 527 | 8 775 |
| Entrada cacheada (tokens) | 129 360 | 228 832 |
| Saída (tokens) | 9 451 | 9 324 |
| Cache / entrada total | 50,8% | 96,3% |
| Custo (US$) | 0,026440 | 0,010343 |
| Chamadas com saída = 512 (cortadas) | 14 | 14 |
| Tarefas com resposta final cortada | 14 de 25 | 14 de 25 |

Preços derivados por ajuste exato (resíduo de 1e-18 US$, 122 chamadas): entrada não cacheada US$ 0,15/M; cacheada US$ 0,015/M; saída US$ 0,60/M. O custo registrado é exatamente essa combinação linear.

Decomposição da diferença de custo entre c=1 e c=5 (US$ 0,016097):

| Fonte | US$ | Parcela |
|---|---|---|
| Cache nas 24 tarefas com argumentos idênticos (59 chamadas pareadas) | 0,013494 | 84% |
| Limite 100 vs 20 na tarefa 23 (ordem 23) | 0,002603 | 16% |

Argumentos das buscas: 24 tarefas com mesma sequência de filtros e tamanho de página nas duas rodadas; 1 diferente (ordem 23). O limite escolhido pelo modelo: 20 em 20 buscas (c=1) e 22 (c=5); 100 em 6 (c=1) e 4 (c=5).

## 3. Tempo e custo: o que vem da escrita do modelo

(`analise_c.json`, regressão em duas variáveis com intercepto; n = 122 chamadas)

| Modelo | n | ms por token de saída | ms por token de entrada | Intercepto (ms) | R² |
|---|---|---|---|---|---|
| Saída | 122 | 4,20 | — | 795,5 | 0,872 |
| Entrada | 122 | — | 0,0134 | 1387,7 | 0,013 |
| Saída + entrada | 122 | 4,19 | 0,0104 | 755,4 | 0,880 |
| Só chamadas que viram tool_call | 72 | 6,38 | — | 692,9 | 0,547 |
| Só resposta final | 50 | 4,16 | — | 790,1 | 0,891 |

Composição do tempo de modelo (soma das 122 chamadas, 175,9 s):

| Tipo | Chamadas | Tempo total (s) | Tempo médio (ms) | Saída média (tokens) | Entrada média (tokens) | Custo (US$) | Fração do custo na saída | Cortadas |
|---|---|---|---|---|---|---|---|---|
| tool_call (busca vem depois) | 72 | 74,3 (42%) | 1 032 | 53,2 | 3 567 | 0,01448 | 15,9% | 0 |
| resposta final | 50 | 101,6 (58%) | 2 032 | 298,9 | 4 713 | 0,02230 | 40,2% | 28 (56%) |

Divisão do tempo de modelo pela regressão (sobre o total): saída ≈ 45%, custo fixo por chamada (intercepto) ≈ 52%, entrada ≈ 3%. A parte fixa por chamada é a maior: ~0,8 s por chamada, sem depender do tamanho.

Fração do custo na saída: 21% em c=1 e 54% em c=5 (a entrada cacheada reduz o custo da entrada, então a saída pesa mais). Na soma das duas rodadas: 31%.

## 4. Cache: primeira chamada x demais chamadas da tarefa

(`analise_c.json`, campo `cache_por_posicao`)

| Rodada | Posição | Chamadas | Entrada total | Cache total | Cache / entrada |
|---|---|---|---|---|---|
| c=1 | primeira | 25 | 10 156 | 9 232 | 90,9% |
| c=1 | demais | 36 | 244 731 | 120 128 | 49,1% |
| c=5 | primeira | 25 | 10 156 | 9 392 | 92,5% |
| c=5 | demais | 36 | 227 451 | 219 440 | 96,5% |

Na primeira chamada, o cache é o mesmo prefixo fixo (368 ou 384 tokens) nas duas rodadas, em 49 de 50 tarefas. A entrada da primeira chamada é idêntica nas duas rodadas (25 de 25 tarefas), então as perguntas são as mesmas. A hipótese "a c=5 reaproveitou o prompt inteiro porque repetiu as perguntas" não se sustenta: o reuso entre rodadas é só do prefixo fixo, que já existe no c=1. A diferença real está nas chamadas seguintes da mesma tarefa (49% x 96%). O mecanismo não está identificado: não dá para dizer se é estado do cache no provedor, roteamento, ou crescimento do contexto dentro da tarefa.

## 5. Respostas cortadas e critério de parada (finish_reason)

(API de geração do OpenRouter, sem custo de modelo; IDs gravados em `llm.generation_id` nos traces da E6)

| Grupo | Chamadas | finish_reason |
|---|---|---|
| Respostas finais cortadas em 512 | 28 | 28 × `length` |
| Respostas finais não cortadas | 22 | 22 × `stop` |
| Chamadas com tool_call | 72 | `tool_calls` (amostra conferida) |

Taxa de `stop` nas respostas finais: 22 de 50 (44%). Limite de qualidade proposto na seção de candidatas: ≥ 95%.

Conferência: o span registra 512 tokens de saída, e a API confirma `native_tokens_completion = 512` nos casos cortados. O campo `tokens_completion` da API é outra contagem normalizada (267 nesse exemplo) e não é o que o agente grava.

## 6. Candidata A2 (resposta curta): estimativa

(estimativa a partir de dados medidos; NÃO medida com o modelo)

| Item | Valor |
|---|---|
| Respostas finais não cortadas (n = 22): saída p50 / p95 / máx (tokens) | 7 / 163 / 273 |
| Cortadas (n = 28): hoje 512 tokens cada | 512 |
| Economia de saída, se as cortadas ficassem no p95 (163): tokens | 349 × 28 = 9 772 |
| Economia de tempo de modelo (4,19 ms por token) | ~41 s nas duas rodadas (~0,8 s por tarefa, ~23% do tempo de modelo das 50 tarefas) |
| Economia de custo (US$ 0,60/M de saída) | ~US$ 0,0059 nas duas rodadas (~16% do custo das duas rodadas da linha de base) |

Premissa da estimativa: que a resposta curta mantenha o conteúdo pedido. Isso não foi medido. É exatamente o que a E8 precisa testar.

## 7. Candidata A (subir AGENT_MAX_TOKENS para 1024): estimativa

Cada chamada cortada passaria a usar até 512 tokens a mais de saída: ~2,1 s e ~US$ 0,0003 por chamada cortada, se a resposta chegar ao novo teto. Por rodada de 25 tarefas, 14 cortadas: ~30 s e ~US$ 0,004 no pior caso. Não reduz o corte se a resposta continuar longa. Por isso não é recomendada antes de A2.
