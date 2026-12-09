# Tabela por etapa: linha de base da E6

Recalculada em memória a partir dos traces brutos por `carga/tabela.py`; evidências históricas não foram regravadas. p50 é a mediana convencional e p95 usa posto mais próximo. Cada amostra é uma tarefa; autorização, checks e banco são somas dentro dela.

O conjunto base tem 25 tarefas: 6 estreitas, 7 amplas, 5 sem resultado e 7 multipágina.

## Concorrência 1

n = 25 tarefas com trace

p50: mediana convencional; p95: posto mais próximo. Cada amostra é uma tarefa.
Autorização, checks e banco são somas internas por tarefa; não são medidas por chamada.
Somente llm fora da busca + busca + retry fora das etapas + resto decompõem o total.

| Etapa | p50 (ms) | p95 (ms, indicativo) | máx (ms) | fração do total |
|---|---|---|---|---|
| llm fora da busca (união temporal) | 3420.5 | 7430.1 | 7931.1 | 93.0% |
| busca (união de tool.search_records) | 112.8 | 1253.4 | 2479.5 | 7.0% |
|   autorização (authorization.phase) | 107.1 | 1224.9 | 2379.8 | 6.6% |
|     openfga.check (dentro de autorização) | 105.6 | 1207.2 | 2345.9 | 6.5% |
|   banco (db.acquire+db.query, dentro de busca) | 4.2 | 25.6 | 93.1 | 0.3% |
| retry.wait (inclusivo; não aditivo) | 0.0 | 0.0 | 0.0 | 0.0% |
| retry fora de llm/busca | 0.0 | 0.0 | 0.0 | 0.0% |
| resto da tarefa (total - união llm/busca/retry) | 0.5 | 1.7 | 2.0 | 0.0% |
| total (agent.task) | 3582.2 | 8486.8 | 9166.6 | 100.0% |

| Medida | valor |
|---|---|
| duração do cliente p50 / p95 / máx (s) | 3.59 / 8.49 / 9.17 |
| candidatos examinados p50 / máx | 65 / 1404 |
| páginas de busca p50 / máx | 1 / 4 |
| retentativas (soma) | 0 |
| custo informado, soma (USD) | 0.02644005 |
| status | {'ok': 25} |

## Concorrência 5

n = 25 tarefas com trace

p50: mediana convencional; p95: posto mais próximo. Cada amostra é uma tarefa.
Autorização, checks e banco são somas internas por tarefa; não são medidas por chamada.
Somente llm fora da busca + busca + retry fora das etapas + resto decompõem o total.

| Etapa | p50 (ms) | p95 (ms, indicativo) | máx (ms) | fração do total |
|---|---|---|---|---|
| llm fora da busca (união temporal) | 3422.7 | 7316.6 | 8238.7 | 93.9% |
| busca (união de tool.search_records) | 122.9 | 589.9 | 2309.9 | 6.1% |
|   autorização (authorization.phase) | 118.5 | 573.8 | 2210.4 | 5.7% |
|     openfga.check (dentro de autorização) | 116.8 | 566.2 | 2178.8 | 5.6% |
|   banco (db.acquire+db.query, dentro de busca) | 4.0 | 20.9 | 91.8 | 0.3% |
| retry.wait (inclusivo; não aditivo) | 0.0 | 0.0 | 0.0 | 0.0% |
| retry fora de llm/busca | 0.0 | 0.0 | 0.0 | 0.0% |
| resto da tarefa (total - união llm/busca/retry) | 0.4 | 1.4 | 2.0 | 0.0% |
| total (agent.task) | 3580.3 | 8090.5 | 8830.0 | 100.0% |

| Medida | valor |
|---|---|
| duração do cliente p50 / p95 / máx (s) | 3.58 / 8.09 / 8.83 |
| candidatos examinados p50 / máx | 65 / 1404 |
| páginas de busca p50 / máx | 1 / 4 |
| retentativas (soma) | 0 |
| custo informado, soma (USD) | 0.01034313 |
| status | {'ok': 25} |

## Como ler

As etapas aninhadas não são parcelas adicionais: autorização e banco estão dentro da busca; retries internos também. A decomposição exclusiva é modelo fora da busca + busca + espera fora dessas etapas + restante. O p95 dos checks somados por tarefa não é o p95 de um check individual. Os custos informados dependem do cache; a comparação com preços normalizados está em `antes_depois.md`.
