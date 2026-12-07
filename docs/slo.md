# SLIs, SLOs e alertas do agente de CRM

Fonte única dos números: `evidence/e6` a `evidence/e8` (rodadas medidas) e a validação em
`evidence/e9/validacao-alertas.json`. Regras de alerta: `infra/lgtm/alertas-atlas.yaml`
(aplicadas também pela API do Grafana; conferidas com `cargo run -p carga --bin alertas -- --conferir`).

## Métricas usadas (já existentes no Prometheus, job `agent`)

| Métrica | Rótulos | Uso |
|---|---|---|
| `atlas_tarefa_total` | `task_status` (ok, falha_dependencia, ...) | SLI a |
| `atlas_tarefa_duracao_seconds` (histograma) | `task_status` | SLI b |
| `atlas_llm_finalizacao_total` | `llm_finish_reason` (stop, length, tool_calls, outro) | SLI c (proxy) |

Métrica criada: nenhuma. Só foi corrigida a inicialização das séries de tarefa (commit
`dbe418d` e `86cc55e`): sem ela, a primeira falha de cada processo some do `increase()`
(medido: as 30 falhas de saldo de 30/11 chegaram como série já com valor 1, 4 e 25).

## SLIs e SLOs

**a) Sucesso de tarefa.** Mede: tarefas com `task_status=ok` / total. Fonte: `atlas_tarefa_total`.
Janela: 28 dias. **Alvo: 99%.** Conta: nas 290 tarefas normais de E6 a E8 houve 1 falha
(99,66%). Exclui 50 tarefas de saldo externo (rodadas de 30/11 sem crédito). 1% de 290 tarefas são 2,9 falhas; observamos 1 (0,34%). A amostra é de rodadas de teste,
não de 28 dias de tráfego: o alvo é o limite do orçamento, a medição só mostra que ele é realista.

**b) Latência p95 da tarefa, separada por carga.** Mede: p95 de `atlas_tarefa_duracao_seconds`
com `task_status=ok`, ponta a ponta no agente. Fonte: histograma. Janela: 10 minutos.
**Alvo: p95 ≤ 6 s em c=1 e em c=5.** Medido, rodadas saudáveis (A2 e A3): c=1, 4,1 a 4,3 s;
c=5, 4,1 a 4,7 s (medido no cliente, que inclui a rede; o alerta usa o servidor). Baseline
de E6: 8,1 a 12,1 s. Limite do alerta igual ao alvo. O nível de carga não é um rótulo da
métrica: a separação c=1 e c=5 é feita pelas rodadas da evidência, não pelo Prometheus.

**c) Completude.** Mede: respostas finais com `finish_reason=stop` / respostas finais.
Fonte: traces (`llm.finish_reason` da última chamada de cada tarefa). Medido: B1 44%
(44 de 99 respostas finais; a 100ª tarefa falhou e não tem resposta final; 40 a 48% por rodada), A2 98% (98 de 100; c=1 100%, c=5 96%), A3 100% (25 de 25). **Alvo: ≥ 95%.** Não há
métrica de "resposta final"; o alerta usa o proxy de truncamento (`length` sobre todas as
chamadas ao modelo), que separa as variantes: B1 20 a 24%, A2 e A3 0 a 2%.

**d) Segurança de autorização.** Mede: registros devolvidos fora da permissão. **Alvo: 0.**
É invariante testada, não alerta: o teste real de isolamento (`real_isolamento_...`, com o
modelo) e os testes unitários e de integração. Medido em E8: 0 fora da permissão em A2 e em A3.

**Por que não 100%:** (a) o provedor tem falhas transitórias (503 e saldo) que não são
culpa do agente; 100% acionaria o plantão em cada blip. (c) uma resposta legítima pode
terminar por limite de tokens, e a conta de 95% dá margem para isso sem mascarar a falha.

## Alertas (exatamente três)

Todos: `for` como indicado, `noDataState: OK` (sem tráfego não é incidente), pasta `Atlas`,
grupo `atlas-slo`.

**A1, falha de tarefa (burn rate, SLI a). Severidade: crítica. `for: 5m`.**
Expressão: `falhas/total > 0,144` na última hora **e** `falhas/total > 0,144` nos últimos 5
minutos, com ao menos 20 tarefas na hora. Conta: 14,4 vezes o orçamento de 1% é 14,4% de
falhas; sustentado por 1 hora, consome 14,4 × 1 / 672 ≈ 2,1% do orçamento de 28 dias.
Janela curta: faz o alerta voltar ao normal logo após a recuperação.
Runbook:
1. Em Tempo, veja `task.status` e `llm.erro_categoria` das tarefas com falha.
2. Se for `falha_dependencia` com `llm.http_status` 503, ou saldo: confira `/credits` e a conta do provedor.
3. Se for busca: confira `search-api` e OpenFGA (`docker compose ps`). Não recrie o lgtm.

**A2, latência p95 (SLI b). Severidade: aviso. `for: 10m`.**
Expressão: p95 de `atlas_tarefa_duracao_seconds` (`task_status=ok`, janela de 10 minutos) > 6 s,
com ao menos 5 tarefas ok na janela. Conta: o limite é o alvo; o p95 saudável é 4,1 a 4,7 s,
e o baseline ruim, 8 a 12 s.
Runbook:
1. Separe o gargalo: `atlas_llm_duracao_seconds` (modelo) ou `atlas_busca_duracao_seconds` (busca).
2. Se for o modelo, veja a fila do provedor e o `finish_reason`: respostas longas aumentam a latência.
3. Se for a busca, veja `atlas_db_duracao_seconds` (pool do banco) e o OpenFGA.

**A3, respostas truncadas (SLI c). Severidade: aviso. `for: 5m`.**
Expressão: `length / todas as chamadas` > 10% nos últimos 10 minutos, com ao menos 10 chamadas.
Conta: B1 20 a 24%, A2 e A3 0 a 2%; 10% separa os dois com folga nos dois lados.
Runbook:
1. Confirme a imagem e o commit do prompt em uso (`docker inspect`, `git log`) e compare com a última versão aceita.
2. Se a instrução de resposta curta mudou, restaure e reimplante só o agente (`docker compose up -d --no-deps agent`).
3. Antes de aumentar `AGENT_MAX_TOKENS`, lembre que muda custo e latência.

## Validação em dados reais (E6 a E8)

Expressões avaliadas como consulta de intervalo (passo de 60 s) sobre o histórico do Prometheus,
desde 28/11: `cargo run -p carga --bin alertas -- --validar`. Resumo (detalhe em `evidence/e9/validacao-alertas.json`):

- **A2** fica verdadeira nas rodadas de baseline E6 (10 min, 29/11) e nas janelas da B1
  (11 min, 30/11). Na rodada A2 de 30/11 (17:25) fica verdadeira 9 min, abaixo do `for`: não dispara.
- **A3** dispara nas janelas da B1 (30/11, 16:32 a 16:42) e numa janela de 01/12 sem rodada gravada
  (12:55 a 13:04). A rodada A3 (01/12, 12:39) não dispara.
- **A1**: antes da correção de inicialização, nunca dispara, porque as falhas de saldo não tinham linha
  de base (ver acima). Com o agente novo, o disparo ao vivo está descrito na seção de testes abaixo.
- Há janelas de 01/12 (11:08, 12:50 e 12:55) em que A2 ou A3 ficam verdadeiras sem rodada gravada
  na evidência. A causa não foi verificada: não foi feita nenhuma rodada registrada nesses horários.

## Limitações

- A latência do alerta é do servidor, com buckets padrão do OpenTelemetry (0, 5, 10, 25 s). O
  p95 é interpolado nesses intervalos: resolução grossa perto de 5 s. Não há separação c=1 e c=5 na métrica.
- O proxy da completude não é a métrica da SLI (resposta final). Ele acompanha, mas não é a mesma conta.
- Não há destino de notificação (contact point) configurado: os alertas aparecem como Firing no
  Grafana. Quem recebe o aviso precisa ser definido na E10.
- A montagem do arquivo no compose altera a definição do lgtm: um `docker compose up -d`
  sem `--no-deps` recria o lgtm, que não tem volume. Use `--no-deps` nos serviços da aplicação.
