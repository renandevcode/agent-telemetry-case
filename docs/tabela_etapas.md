# Tabela por etapa: linha de base da E6

Números copiados de `evidence/e6/base-c1/tabela.md` e `evidence/e6/base-c5/tabela.md`, gerados por
`carga/tabela.py` a partir de `evidence/e6/<rodada>/etapas.jsonl` (uma linha por tarefa, extraída dos traces do Tempo). Conjunto `base` (25 tarefas por nível), agente sem as melhorias
da E8 (variante B1). Nada aqui foi recalculado para este documento.

## Concorrência 1

| Etapa | p50 (ms) | p95 (ms, indicativo) | máx (ms) | fração do total |
|---|---|---|---|---|
| modelo (`llm.call`) | 3420,5 | 7430,1 | 7931,1 | 93,0% |
| busca (`tool.search_records`) | 112,8 | 1253,4 | 2479,5 | 7,0% |
| autorização (`authorization.phase`) | 107,1 | 1224,9 | 2379,8 | 6,6% |
| `openfga.check`, dentro da autorização | 105,6 | 1207,2 | 2345,9 | 6,5% |
| banco (`db.acquire` + `db.query`) | 4,2 | 25,6 | 93,1 | 0,3% |
| espera de retentativa | 0,0 | 0,0 | 0,0 | 0,0% |
| total (`agent.task`) | 3582,2 | 8486,8 | 9166,6 | 100,0% |

Duração do cliente p50 / p95 / máx: **3,59 s / 8,49 s / 9,17 s**. Custo informado (soma das 25 tarefas): **US$ 0,02644**.
Candidatos examinados p50 / máx: 65 / 1404. Páginas de busca p50 / máx: 1 / 4. Retentativas: 0.

## Concorrência 5

| Etapa | p50 (ms) | p95 (ms, indicativo) | máx (ms) | fração do total |
|---|---|---|---|---|
| modelo (`llm.call`) | 3422,7 | 7316,6 | 8238,7 | 93,9% |
| busca (`tool.search_records`) | 122,9 | 589,9 | 2309,9 | 6,1% |
| autorização (`authorization.phase`) | 118,5 | 573,8 | 2210,4 | 5,7% |
| `openfga.check`, dentro da autorização | 116,8 | 566,2 | 2178,8 | 5,6% |
| banco (`db.acquire` + `db.query`) | 4,0 | 20,9 | 91,8 | 0,3% |
| espera de retentativa | 0,0 | 0,0 | 0,0 | 0,0% |
| total (`agent.task`) | 3580,3 | 8090,5 | 8830,0 | 100,0% |

Duração do cliente p50 / p95 / máx: **3,58 s / 8,09 s / 8,83 s**. Custo informado (soma das 25 tarefas): **US$ 0,01034**.
Candidatos examinados p50 / máx: 65 / 1404. Páginas de busca p50 / máx: 1 / 4. Retentativas: 0.

## Como ler

- O modelo responde por cerca de 93% do tempo nos dois níveis. A busca (autorização no OpenFGA) é
  pequena no p50 (cerca de 7%), mas tem cauda: o p95 de `openfga.check` chega a 1,2 s em c=1.
- A autorização domina a busca: o banco fica em 0,3% do total. O gargalo é a chamada ao OpenFGA, não o SQL.
- Os dois custos não são comparáveis entre si por si só: o custo informado depende de quanto cache de
  entrada o provedor aproveitou em cada rodada. A comparação justa de custo está em `docs/antes_depois.md`.
- A tabela mede a variante de linha de base. A melhoria da E8 (A2) reduz o tempo de modelo; ver o documento
  de antes e depois.
