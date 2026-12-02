# Explorar a pilha: seis comandos prontos

Rode a partir da pasta da instalação (ou da pasta principal: o nome do projeto do Compose é `case-atlas` nas duas,
então os dois enxergam a mesma pilha). Cada comando diz o custo e a saída esperada. Os comandos 2, 4 e 5 chamam o
modelo e gastam crédito; os demais não gastam nada.

Nesta tabela, "rodado em E10b" quer dizer que a saída foi conferida nesta etapa. "Medido na E10" quer dizer que a
saída e o custo vêm de `evidence/e10/`, porque repetir a chamada paga foi evitado.

## 1. Estado da pilha (custo: zero)

```sh
docker compose ps --format '{{.Name}} {{.Status}}'
```

Saída esperada: cinco linhas, `case-atlas-agent-1`, `-lgtm-1`, `-openfga-1`, `-postgres-1` e `-search-api-1`, todas `Up`,
e o `lgtm` e o `postgres` com `(healthy)`. *Rodado em E10b.*

## 2. Uma tarefa por equipe (custo: cerca de US$ 0,0024)

```sh
python3 -I carga/carga.py --conjunto piloto --concorrencia 1 --saida evidence/explorar/equipes --agente http://127.0.0.1:${AGENT_PORT:-8080}
python3 -I -c 'import json; print(sorted(json.loads(l)["equipe"] for l in open("evidence/explorar/equipes/tarefas.jsonl")))'
```

Saída esperada: `[1, 2, 3, 4, 5]`, com todas as tarefas `ok`. A tarefa de ordem `k` cai sempre na equipe `k % 5 + 1`.
*Medido na E10* em `evidence/e10/smoke-c1` (5 de 5 `ok`, US$ 0,00237 pelo uso informado pelas respostas).

## 3. Tentativa de acessar registro de outra equipe (custo: zero, sem modelo)

Escolhe um registro de visibilidade `team` da `time-01`, busca pelo valor exato dele como um usuário da `time-01`
e como um usuário da `time-02`. A busca chega à API de busca direto, sem o agente, e não chama modelo.

```sh
PG() { docker compose exec -T postgres psql -U atlas -d crm -tAc "$1"; }
REG=$(PG "SELECT r.id||'|'||r.company_name||'|'||r.amount FROM crm_records r JOIN teams t ON t.id=r.team_id WHERE r.visibility='team' AND t.name='time-01' ORDER BY r.id LIMIT 1")
RID=$(echo "$REG" | cut -d'|' -f1); EMP=$(echo "$REG" | cut -d'|' -f2); VAL=$(echo "$REG" | cut -d'|' -f3)
for EMAIL in usuario.t01.u01@example.invalid usuario.t02.u01@example.invalid; do
  U=$(PG "SELECT id FROM users WHERE email='$EMAIL'")
  docker run --rm --network case-atlas_internal busybox:1.37 wget -qO- -T 30 \
    --header="x-user-id: $U" --header="content-type: application/json" \
    --post-data "{\"filtros\":{\"texto\":\"$EMP\",\"valor_min\":\"$VAL\",\"valor_max\":\"$VAL\"},\"limite\":100}" \
    http://case-atlas-search-api-1:8081/records/search | python3 -c "import json,sys; d=json.load(sys.stdin); print('$EMAIL', 'resultados', len(d['registros']), 'proximo_cursor', d['proximo_cursor'] is not None)"
done
```

Saída esperada:

```
usuario.t01.u01@example.invalid resultados 1 proximo_cursor False
usuario.t02.u01@example.invalid resultados 0 proximo_cursor False
```

A `time-02` não recebe o registro da `time-01`. A busca é filtrada pelo OpenFGA, e a falha dele aborta a busca sem liberar nada.
*Rodado em E10b.* Os IDs saem do banco a cada execução; o comando não grava nada.

## 4. Carga curta, concorrência 1 (custo: cerca de US$ 0,0024)

```sh
python3 -I carga/carga.py --conjunto piloto --concorrencia 1 --saida evidence/explorar/c1 --agente http://127.0.0.1:${AGENT_PORT:-8080}
```

Saída esperada: `"por_status": {"ok": 5}`, com a duração total em torno de 14 s. *Medido na E10* em `evidence/e10/smoke-c1`.

## 5. Carga curta, concorrência 5 (custo: cerca de US$ 0,0008)

```sh
python3 -I carga/carga.py --conjunto piloto --concorrencia 5 --saida evidence/explorar/c5 --agente http://127.0.0.1:${AGENT_PORT:-8080}
```

Saída esperada: `"por_status": {"ok": 5}`, com a duração total em torno de 4 s. *Medido na E10* em `evidence/e10/smoke-c5`.

## 6. Ler o trace de uma tarefa (custo: zero)

Use o `trace_id` impresso pelo comando 2 ou 4 (ou o de `evidence/e10/smoke-c1/tarefas.jsonl`):

```sh
docker compose exec -T lgtm curl -s localhost:3200/api/traces/<trace_id> | python3 -c "import json,sys,collections; d=json.load(sys.stdin); c=collections.Counter(s['name'] for b in d.get('batches',[]) for ss in b.get('scopeSpans',[]) for s in ss.get('spans',[])); print(dict(c))"
```

Saída esperada: um dicionário com `agent.task` (1), `llm.call` (2 ou 3), `tool.search_records` (1), `authorization.phase` (2) e
`openfga.check` (dezenas). *Rodado em E10b* com o trace de `evidence/e10/smoke-c1`.

Para ver o mesmo trace no Grafana (Explore, fonte `tempo`), cole o `trace_id` em `{ trace:id = "<trace_id>" }`.
Consultas completas em `docs/consultas_demo.md`.
