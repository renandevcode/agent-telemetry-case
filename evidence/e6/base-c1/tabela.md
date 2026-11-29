## evidence/e6/base-c1

n = 25 tarefas com trace

| Etapa | p50 (ms) | p95 (ms, indicativo) | máx (ms) | fração do total |
|---|---|---|---|---|
| llm (llm.call) | 3420.5 | 7430.1 | 7931.1 | 93.0% |
| busca (tool.search_records) | 112.8 | 1253.4 | 2479.5 | 7.0% |
|   autorização (authorization.phase) | 107.1 | 1224.9 | 2379.8 | 6.6% |
|     openfga.check (dentro de autorização) | 105.6 | 1207.2 | 2345.9 | 6.5% |
|   banco (db.acquire+db.query, dentro de busca) | 4.2 | 25.6 | 93.1 | 0.3% |
| retry.wait | 0.0 | 0.0 | 0.0 | 0.0% |
| resto da tarefa (total - llm - busca - retry) | 0.5 | 1.7 | 2.0 | 0.0% |
| total (agent.task) | 3582.2 | 8486.8 | 9166.6 | 100.0% |

| Medida | valor |
|---|---|
| duração do cliente p50 / p95 / máx (s) | 3.59 / 8.49 / 9.17 |
| candidatos examinados p50 / máx | 65 / 1404 |
| páginas de busca p50 / máx | 1 / 4 |
| retentativas (soma) | 0 |
| custo informado, soma (USD) | 0.02644005 |
| status | {'ok': 25} |

