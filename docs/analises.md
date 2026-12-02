# Análises do projeto: o que cada uma faz e com quais parâmetros

Este documento lista todas as análises que rodam sobre a evidência, com a pergunta que responde, a entrada, a saída
e cada parâmetro com o valor e a origem. Ninguém precisa abrir o código para ver isso.

**Legenda de estado:**
- **medido**: calculado direto dos traces, das métricas ou das tarefas gravadas.
- **derivado**: parâmetro calculado a partir de outra medição (cita a origem).
- **escolha**: valor fixado por decisão, com a justificativa dada.
- **heurística**: regra de texto ou de contagem. Não é medição, e a leitura humana é o critério.

Todos os caminhos são relativos à raiz do repositório.

## Visão geral

| # | Análise | Etapa | Pergunta | Estado |
|---|---|---|---|---|
| 1 | `carga/tabela.py` | E6 | Quanto tempo cada etapa leva, em p50, p95 e máximo? | medido |
| 2 | `carga/etapas.py` | E6 | Extrai, por tarefa, o tempo de cada etapa dos traces | medido |
| 3 | `carga/promql.py` | E6 | Quanto cada contador mudou durante a rodada? | medido |
| 4 | `carga/arvore.py` | E6 | Como é a árvore de spans de um trace? | medido |
| 5 | `carga/analise_e7.py` | E7 | Concorrência, vazão e correlações sobre a E6 | medido |
| 6 | `carga/analise_e7_b.py` | E7 | Decomposição de tokens e custo | derivado (preços) |
| 7 | `carga/analise_e7_c.py` | E7 | Regressão de duração, respostas cortadas, cenário da A2 | derivado |
| 8 | `carga/carga_busca.py` e `resumo_*`, `etapas_busca.py` | E7 | Vazão e latência da busca sem modelo | medido |
| 9 | `carga/analise_e8.py` | E8 | A2 contra a B1: diferença pareada, IC 95%, custo | medido + derivado |
| 10 | `carga/revisao_e8.py` | E8 | Números sem fonte nas respostas | heurística |
| 11 | `carga/uso_chave.py` | E8 | Quanto a chave da API gastou | medido (com atraso) |
| 12 | `carga/alertas_e9.py --validar` | E9 | As regras de alerta disparam nas rodadas certas? | medido |
| 13 | Limiares dos alertas (`infra/lgtm/alertas-atlas.yaml`) | E9 | Quando o alerta dispara | escolha, com dados |
| 14 | Alvos dos SLOs (`docs/slo.md`) | E9 | O que é "bom" para o agente | escolha |

## 1. Tempo por etapa (`carga/tabela.py`, E6)

- **Entrada:** `etapas.jsonl` de cada rodada (uma linha por tarefa, extraída pelo item 2).
- **Saída:** `tabela.md` em cada pasta de rodada.
- **Percentil:** o de posição mais próxima. Para `q` e `n` tarefas, o índice é `round(q·n + 0,5) − 1`, limitado ao intervalo.
  Com 25 tarefas, o p95 é o 24º valor. Esse método está copiado em 7 scripts (ver a seção de achados).
- **Etapas:** `llm.call`, `tool.search_records`, `authorization.phase`, `openfga.check`, `db.acquire` + `db.query`, `retry.wait`.
- **Parâmetros:** nenhum além do percentil. Os tamanhos de amostra estão nos dados (25 por nível).

## 2. Extração dos traces (`carga/etapas.py`, E6)

- **Entrada:** `tarefas.jsonl` da rodada, com o `trace_id` de cada tarefa.
- **Saída:** `etapas.jsonl` e `traces/<trace_id>.json`.
- **Como busca:** `GET /api/traces/<id>` no Tempo, dentro do contêiner `lgtm`.
- **Parâmetros:** nenhum. Não interpreta nada: é a leitura bruta por tarefa.

## 3. Contadores em uma janela (`carga/promql.py`, E6)

- **Pergunta:** quanto cada contador cumulativo subiu entre o início da rodada e o fim.
- **Janela:** de `t0` (início da primeira rodada) até `t1` (fim da última + **90 s**). A margem de 90 s cobre a
  exportação de métricas, que é a cada **60 s**.
- **Limite:** rodadas próximas não se separam pelo exportador. Por isso a conferência é aproximada.
- **Saída:** `evidence/e6/promql-bloco.json`.

## 4. Árvore de um trace (`carga/arvore.py`, E6)

- **Entrada:** um arquivo `traces/<id>.json`.
- **Saída:** texto com a árvore, serviço, duração e status de cada span. Sem parâmetros.

## 5. Concorrência, vazão e correlações (`carga/analise_e7.py`, E7)

- **Pergunta:** quantas tarefas rodam ao mesmo tempo, e quanto as variáveis se relacionam.
- **Parâmetros:**
  - `margem=0,005` em `pico_concorrencia`: intervalos que se sobrepõem por menos de 0,5% não contam como concorrência.
  - `RODADAS = ["base-c1", "base-c5"]`: as duas rodadas da E6.
  - Vazão em tarefas por minuto: `n / (duração da rodada em min)`.
- **Saída:** `evidence/e7/analise.json`.

## 6. Tokens e custo (`carga/analise_e7_b.py`, E7)

- **Pergunta:** quanto de cada tarefa é entrada não cacheada, entrada cacheada e saída.
- **Preços:** o ajuste exato usado em `analise_e7_c.py` dá **US$ 1,5e-7** por token de entrada não cacheada,
  **US$ 1,5e-8** de entrada cacheada e **US$ 6e-7** de saída. Isso é **US$ 0,15 / 0,015 / 0,60 por milhão**.
  Está **derivado** do ajuste, e confere com a tabela de preços adotada.
- **Saída:** `evidence/e7/analise_b.json`.

## 7. Regressão e respostas cortadas (`carga/analise_e7_c.py`, E7)

- **Regressão de duração:** de cada chamada ao modelo, ajuste linear com `n = 122` chamadas.
  Resultado: **4,20 ms por token de saída** (R² 0,872) e intercepto de **795 ms** por chamada.
  Esse coeficiente é o que a E8 usa como estimativa mecânica (ver item 9).
- **Resposta cortada:** `truncada = saída ≥ 512`. O 512 é o `AGENT_MAX_TOKENS` da época. Se o limite mudar, a regra muda junto.
- **Cache por posição:** conta quantas chamadas têm cache igual a 368 ou 384 tokens (o prefixo fixo).
- **Cenário da A2:** simula o efeito de uma resposta curta sobre o custo de saída.
- **Saída:** `evidence/e7/analise_c.json`.

## 8. Carga direta na busca, sem modelo (E7)

- **Níveis de concorrência:** os que forem passados em linha de comando (ex.: `5`, `10`, `25`, `50`).
- **Quantidade:** 200 requisições por nível, se for passada essa.
- **Espera de exportação:** `ESPERA_EXPORTACAO_S = 70` s antes de ler os contadores (exportação a cada 60 s).
- **Contêineres amostrados:** `search-api`, `openfga` e `postgres`, com `docker stats` a cada ~1 s.
- **Memória mínima:** `MEMORIA_MINIMA_MB = 1200` no `etapas_busca.py`. Abaixo disso, o script para e salva o que tem.
- **Percentis:** o de posição mais próxima (item 1).
- **Saídas:** `evidence/e7/carga-busca/c<N>/`, `resumo_etapas.json` e `carga_busca_resumo.json`.

## 9. A2 contra B1, pareado (`carga/analise_e8.py`, E8)

- **Pergunta:** a A2 é mais rápida e mais barata que a B1?
- **Pareamento:** tarefas da mesma ordem, nas duas variantes, ambas `ok`, com a mesma sequência de buscas
  (`retornados` e `examinados`). A diferença é A2 menos B1.
- **Intervalo de confiança:** bootstrap com **2000** reamostragens, **semente 42**, e os percentis 2,5% e 97,5%
  da distribuição das médias.
- **Estimativa mecânica:** `Δ tokens de saída × 4,19 ms`. O 4,19 vem da regressão da E7 (4,20 ms, item 7), e não é
  medido na E8. Está marcado como **derivado** no texto desta seção.
- **Custo equivalente:** tokens somados sem desconto de cache, a **US$ 0,15/M de entrada** e **US$ 0,60/M de saída**
  (fixados em código, `PRECO_ENTRADA_POR_MILHAO` e `PRECO_SAIDA_POR_MILHAO`, e batem com o item 6).
- **Saída:** `evidence/e8/analise.json`.
- **Ausente:** a A3 não entra neste script. Sua comparação foi feita à parte (ver `docs/antes_depois.md`, uma rodada só).

## 10. Números sem fonte (`carga/revisao_e8.py`, E8)

- **Pergunta:** a resposta inventou um número de registros?
- **Heurística:** procura padrões de texto (número seguido de "registros", "oportunidades", "resultados", "itens" ou "casos";
  por extenso até cem; "há mais", "existem mais"). Compara com `busca.registros` do trace.
- **Parâmetros:** `LIMITE_PADRAO = 20`, `LIMITES_DE_PAGINA = (20, 100)`, 4 perguntas por estrato (`listagem`, `sem_resultado`,
  `multipágina`), 4 tentativas de leitura do trace.
- **Limite:** a regra erra nos dois sentidos (subconjunto contado como invenção; número por extenso não coberto).
  A leitura humana é o critério. **O script imprime na tela e não grava arquivo.**
- **Porta:** `AGENTE = "http://127.0.0.1:8090"` está fixa no código (ver achados).

## 11. Gasto da chave (`carga/uso_chave.py`, E8/E9/E10)

- **Pergunta:** quanto a chave gastou até um momento.
- **Fonte:** `GET /key` do OpenRouter. Não imprime a chave.
- **Limite:** o `/key` atrasa minutos. Leituras perto de uma rodada não batem exatamente com o custo dela.
- **Saída:** uma linha por leitura em `evidence/e8/gasto.jsonl`.

## 12. Validação dos alertas (`carga/alertas_e9.py --validar`, E9)

- **Pergunta:** as três expressões disparam nas rodadas certas e não disparam nas boas?
- **Como:** consulta de intervalo, passo de **60 s**, desde **28/11 23:10 UTC** (início do Prometheus).
- **Regra de disparo:** um intervalo verdadeiro só conta como "dispara" se durar pelo menos o `for` da regra (5 ou 10 min).
- **Saída:** `evidence/e9/validacao-alertas.json` e o texto na tela.

## 13. Limiares dos alertas (`infra/lgtm/alertas-atlas.yaml`)

| Alerta | Expressão (resumo) | Limiar | Janela | `for` | Guarda de volume | Estado |
|---|---|---|---|---|---|---|
| A1 falha de tarefa | falhas ÷ total | **> 0,144** | 1 h **e** 5 min | 5 min | ≥ 20 tarefas na hora | escolha |
| A2 latência p95 | p95 de `atlas_tarefa_duracao_seconds`, sucesso | **> 6 s** | 10 min | 10 min | ≥ 5 tarefas ok | escolha |
| A3 truncamento | `length` ÷ todas as chamadas | **> 0,10** | 10 min | 5 min | ≥ 10 chamadas | escolha |

- **0,144 (A1):** é 14,4 vezes o orçamento de 1% de falha (SLO de 99%). Consome 2% do orçamento de 28 dias em uma hora.
- **6 s (A2):** é o alvo de latência. O medido em rodadas saudáveis foi de 4,1 a 4,7 s; a linha de base ruim, 8 a 12 s.
- **10% (A3):** a variante B1 deu 20 a 24%; A2 e A3 deram 0 a 2%. O limiar separa as duas com folga.
- **Guardas:** existem para uma rajada pequena não disparar sozinha.

## 14. Alvos dos SLOs (`docs/slo.md`)

- **Sucesso de tarefa:** 99%. Medido: 1 falha em 290 tarefas normais (99,66%).
- **Latência p95:** ≤ 6 s em c=1 e c=5. Medido: 4,1 a 4,7 s nas rodadas saudáveis.
- **Completude:** ≥ 95%. Medido: B1 44 de 99; A2 98 de 100; A3 25 de 25 (uma rodada).
- **Autorização:** 0 registros fora da permissão. É invariante testada, não alerta.

Os alvos são **escolhas**, justificadas em `docs/slo.md`. Eles não são resultado de nenhuma análise.

## Achados ao montar este inventário

1. **Porta do agente em três lugares:** `carga.py` tem `8090` como padrão, `revisao_e8.py` tem `8090` fixo no código,
   e o README diz `8080`. Os comandos atuais passam `--agente` explicitamente, mas o padrão continua errado.
2. **Percentil copiado em 7 scripts:** `tabela.py`, `analise_e7.py`, `analise_e7_c.py`, `analise_e8.py`, `etapas_busca.py`,
   `resumo_etapas_busca.py` e `resumo_carga_busca.py`. Se um for corrigido, os outros não mudam.
3. **O 4,19 ms por token tem três rótulos diferentes:** "hipótese" no comentário, "estimativa da E8" no código e
   "derivado" aqui. O valor vem da regressão da E7. O código deveria dizer isso.
4. **`revisao_e8.py` só imprime.** Não grava arquivo, então o resultado da heurística não tem registro próprio.
5. **Os preços estão fixados em código** (dois scripts). Não há um lugar único com a data e a fonte da tabela de preços.
6. **O limite de 512 tokens** em `analise_e7_c.py` é o da época. Não está ligado ao `AGENT_MAX_TOKENS` atual.

Próximo passo, se você quiser: fazer cada script gravar um bloco `parametros` junto da saída, com os valores usados e a origem,
e levar os limiares e os alvos para um painel no Grafana. Os alertas já estão no Grafana (pasta `Atlas`).
