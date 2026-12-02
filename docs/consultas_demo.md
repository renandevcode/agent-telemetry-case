# Consultas para a demo

Todas foram rodadas na instalação limpa (ver `evidence/e10/instalacao/tempos.log`), em 02/12/2026.
Abra o Grafana em `http://127.0.0.1:3000`, em **Explore**. Fontes padrão: `prometheus`, `loki`, `tempo`.
O `trace_id` de cada tarefa sai de `carga/demo.sh`.

## 1. Uma tarefa de ponta a ponta (Tempo, TraceQL)

Cole o `trace_id` impresso pela demo:

```
{ trace:id = "<trace_id>" }
```

Resultado medido: o trace tem `agent.task`, `llm.call` (3), `search.request`, `tool.search_records`,
`busca.registros`, `authorization.phase` (2), `openfga.check` (72), `db.acquire`/`db.query` (3) e `retry.wait`.

## 2. Gargalo no modelo (Tempo, TraceQL)

```
{ name = "llm.call" && duration > 2s }
```

Chamadas ao modelo acima de 2 s. Na linha de base medida (E6), o modelo leva cerca de 93% do tempo de cada tarefa:
ver `docs/tabela_etapas.md`.

## 3. Autorização (Tempo, TraceQL)

```
{ name = "authorization.phase" }
```

e, para ver cada checagem no OpenFGA:

```
{ name = "openfga.check" }
```

## 4. Tarefas por resultado (Prometheus, PromQL)

```
sum by (task_status) (increase(atlas_tarefa_total{job="agent"}[30m]))
```

Os status já aparecem com valor 0 no arranque (`ok`, `falha_dependencia`, `timeout_total`, ...). Sem isso, a primeira
falha de cada processo não entrava no `increase()` (ver `docs/slo.md`).

## 5. Latência p95 das tarefas com sucesso (Prometheus, PromQL)

```
histogram_quantile(0.95, sum by (le) (rate(atlas_tarefa_duracao_seconds_bucket{job="agent",task_status="ok"}[10m])))
```

Esta é a expressão do alerta A2 sem o limite. Depois do smoke test (10 tarefas), o valor medido foi **9,25 s**,
e ele volta a vazio quando não há tarefas na janela de 10 minutos.

## 6. Respostas cortadas (Prometheus, PromQL)

```
sum(increase(atlas_llm_finalizacao_total{job="agent",llm_finish_reason="length"}[10m]))
  / sum(increase(atlas_llm_finalizacao_total{job="agent"}[10m]))
```

Esta é a expressão do alerta A3. Na instalação limpa, sem respostas cortadas, o resultado foi vazio.
Com a variante B1 da E8, o valor ficou entre 0,20 e 0,24 (ver `docs/slo.md`).

## 7. Log de uma tarefa (Loki, LogQL)

```
{service_name="agent"} | trace_id = "<trace_id>"
```

Resultado medido: 1 linha de log com o mesmo `trace_id` do trace.

## 8. Um alerta em Firing

No Grafana: **Alerting → Alert rules → pasta `Atlas`**. São três regras (A1, A2 e A3), no grupo `atlas-slo`,
carregadas do arquivo de provisionamento montado (`infra/lgtm/alertas-atlas.yaml`).
Na instalação limpa as três estavam em **inactive**, sem tráfego que as disparasse.

Para mostrar um Firing de verdade, a receita medida na E9 é: parar `search-api` (`docker compose stop search-api`,
sem recriar), rodar 25 tarefas com c=5 e esperar os 5 minutos do `for`. O gasto foi de US$ 0,0008.
Religue com `docker compose start search-api`.
