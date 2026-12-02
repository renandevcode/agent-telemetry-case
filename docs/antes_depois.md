# Antes e depois: B1 (linha de base da E8) x A2 e A3

Fonte única: `evidence/e8/analise.json` (B1 x A2, pareado; bootstrap de 2000 reamostragens, semente 42)
e a comparação A3 x A2 abaixo (mesmo método, `carga/analise_e8.py`, com uma rodada A3).
Preços para tokens equivalentes, sem desconto de cache: entrada US$ 0,15/M, saída US$ 0,60/M.

## Resposta final (completude, SLI c)

| Variante | Respostas finais | Terminaram em `stop` | Truncadas (`length`) |
|---|---|---|---|
| B1 (linha de base) | 99 | **44** (44,4%) | 54 |
| A2 | 100 | **98** (98,0%) | 2 |
| A3 (uma rodada só, indicativo; c=5) | 25 | **25** (100%) | 0 |

B1 tem 100 tarefas; uma falhou por saldo externo e não entra como resposta final. As rodadas do
`-saldo-falhou` ficam fora desta conta.

## Latência por tarefa (cliente, pareado por ordem)

| Medida | B1 | A2 |
|---|---|---|
| p50 da tarefa (c=1 e c=5 juntos) | 3,64 s | 2,86 s |
| p95 da tarefa (c=1 e c=5 juntos) | 10,63 s | 4,69 s |
| p50 do modelo (`llm.call`) | 1132,6 ms | 946,1 ms |
| p95 do modelo | 3453,9 ms | 2633,4 ms |

Diferença pareada, A2 menos B1 (pares com a mesma sequência de buscas):

| Nível | Pares | Média (IC 95%) | Mediana (IC 95%) |
|---|---|---|---|
| c=1 | 44 | **−0,53 s** (−0,78 a −0,29) | −0,55 s (−0,80 a −0,25) |
| c=5 | 43 | **−0,55 s** (−0,85 a −0,27) | −0,41 s (−0,76 a −0,25) |

## Custo em tokens equivalentes (pareado, sem cache)

| Nível | Diferença por tarefa, A2 menos B1 (IC 95%) | Relativo |
|---|---|---|
| c=1 | **−US$ 0,000080** (−0,000104 a −0,000055) | −12% |
| c=5 | **−US$ 0,000068** (−0,000095 a −0,000038) | −11% |

Custo equivalente médio por tarefa: B1 US$ 0,000689 e A2 US$ 0,000609 em c=1; B1 US$ 0,000607 e
A2 US$ 0,000539 em c=5. O custo medido na chave (leitura antes e depois de cada rodada) não entra
nesta conta: ele tem atraso de minutos.

## A3 (uma rodada só, c=5): indicativo

Pareamento com `evidence/e8/A2-c5-r1` (24 pares, mesma sequência de buscas, ambas `ok`):

- Duração: **−0,46 s** por tarefa (IC 95%: −0,73 a −0,18), A3 menos A2.
- Saída: −17 tokens em média.
- Custo: **−US$ 0,000091** por tarefa em tokens equivalentes, medido sobre os 24 pares (WORKLOG da E8, seção
  "Custo atribuível à A2").

Não há comparação de A3 em c=1: não foi rodada.

## O que isso permite afirmar

- A2 reduziu duração e custo por tarefa em c=1 e c=5, com intervalos que não cruzam zero.
- A2 quase eliminou a resposta cortada (2 em 100, contra 54 em 99 da B1).
- A3 tem o mesmo efeito de duração e custo que a A2, mas com uma rodada. O intervalo reflete só os
  pares dentro dessa rodada, não a variação entre rodadas. Não é replicação.
- Não há intervalo de confiança para a completude: as contagens são pequenas (99 e 100 respostas).
