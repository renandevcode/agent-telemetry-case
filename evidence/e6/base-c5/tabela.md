## evidence/e6/base-c5

n = 25 tarefas com trace

| Etapa | p50 (ms) | p95 (ms, indicativo) | máx (ms) | fração do total |
|---|---|---|---|---|
| llm (llm.call) | 3422.7 | 7316.6 | 8238.7 | 93.9% |
| busca (tool.search_records) | 122.9 | 589.9 | 2309.9 | 6.1% |
|   autorização (authorization.phase) | 118.5 | 573.8 | 2210.4 | 5.7% |
|     openfga.check (dentro de autorização) | 116.8 | 566.2 | 2178.8 | 5.6% |
|   banco (db.acquire+db.query, dentro de busca) | 4.0 | 20.9 | 91.8 | 0.3% |
| retry.wait | 0.0 | 0.0 | 0.0 | 0.0% |
| resto da tarefa (total - llm - busca - retry) | 0.4 | 1.4 | 2.0 | 0.0% |
| total (agent.task) | 3580.3 | 8090.5 | 8830.0 | 100.0% |

| Medida | valor |
|---|---|
| duração do cliente p50 / p95 / máx (s) | 3.58 / 8.09 / 8.83 |
| candidatos examinados p50 / máx | 65 / 1404 |
| páginas de busca p50 / máx | 1 / 4 |
| retentativas (soma) | 0 |
| custo informado, soma (USD) | 0.01034313 |
| status | {'ok': 25} |

