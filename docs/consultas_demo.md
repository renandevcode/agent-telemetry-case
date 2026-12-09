# Consultas para a demo

Consultas revisadas em 08/12/2026. Resultados antigos explicitamente indicados vêm da instalação limpa de 02/12 (`evidence/e10/`) e não são medições da versão atual.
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
sum by (task_status) (increase(atlas_tarefa_finalizadas_total{job="agent"}[30m]))
```

Conclusões confirmadas no registro durável, por resultado. Consulte também `sum(increase(atlas_tarefa_resultados_desconhecidos_total{job="agent"}[30m]))`. Contadores podem perder incrementos antes da exportação; a coorte de referência é `agent --resumo-tarefas`, não essa janela operacional.

## 5. Latência p95 das tarefas com sucesso (Prometheus, PromQL)

```
histogram_quantile(0.95, sum by (le) (rate(atlas_tarefa_duracao_seconds_bucket{job="agent",task_status="ok"}[10m])))
```

Esta é a expressão operacional do A2 sem o limite e o mínimo de volume. Mede o executor entre sucessos; não inclui falhas no denominador. O valor histórico de 9,25 s usava os buckets antigos. Os buckets atuais incluem exatamente 6 s. Sem tráfego, não há percentil válido.

## 6. Respostas cortadas (Prometheus, PromQL)

```
sum(increase(atlas_resposta_final_total{job="agent",llm_finish_reason="length"}[10m]))
  / sum(increase(atlas_resposta_final_total{job="agent"}[10m]))
```

Razão de respostas finais terminadas por limite, usada pelo A3 com mínimo de 10 finais e limiar de 10%. Contagens históricas: B1 54/99, A2 2/100, A3 0/25. O proxy antigo sobre todas as chamadas ao modelo tinha outro denominador; não use seus 20–24% como calibração da regra atual. Sem tráfego, o estado é NoData.

## 7. Log de uma tarefa (Loki, LogQL)

```
{service_name="agent"} | trace_id = "<trace_id>"
```

Resultado medido: 1 linha de log com o mesmo `trace_id` do trace.

## 8. Um alerta em Firing

No Grafana: **Alerting → Alert rules → pasta `Atlas`**. São três regras (A1, A2 e A3), no grupo `atlas-slo`,
carregadas do arquivo de provisionamento montado (`infra/lgtm/alertas-atlas.yaml`).
O estado atual sem tráfego é **NoData**; isso não comprova saúde da cadeia de exportação. A evidência de estados e disparos da E9 corresponde às regras e métricas daquela execução.

Os disparos da E9 são evidência histórica, não uma validação das regras revisadas. A validação
atual inclui 14 cenários controlados no Promtool; condições e resultados estão em
`evidence/integracao-20261208/complemento.json`.

Para conferir se as três regras instaladas coincidem com o arquivo versionado, sem chamar o modelo:

```sh
cargo run --locked --release -p carga --bin alertas -- --conferir
```
