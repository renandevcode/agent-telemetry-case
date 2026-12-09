# SLIs, SLOs e alertas do agente de CRM

Definições atuais: `crates/agent/src/registro.rs`, `crates/agent/src/metricas.rs` e
`infra/lgtm/alertas-atlas.yaml`. Medições históricas: `evidence/e6` a `evidence/e8`.
Os testes antigos em `evidence/e9` preservam as regras daquela execução; não validam
automaticamente as regras revisadas nem demonstram 28 dias de operação.

## Sucesso e sucesso dentro do prazo

A referência de auditoria é a coorte de aceitações persistidas no PostgreSQL nos últimos
28 dias. Só entram tarefas cujo prazo de execução mais a margem de persistência já venceu,
inclusive quando terminam cedo: isso evita favorecer sucessos rápidos na janela aberta.
Entrada sintaticamente inválida não é aceita; usuário posteriormente rejeitado fica excluído
explicitamente. Falhas de provedor, falta de saldo, timeout e resultados desconhecidos entram
no denominador em operação. Exclusões históricas de um experimento não alteram essa definição.

- Sucesso: conclusões persistidas com resultado `ok` / aceitações consolidadas. Alvo proposto: 99%.
- Sucesso em até 6 s: conclusões `ok` cuja duração da aceitação à conclusão persistida é ≤ 6 s /
  aceitações consolidadas. Alvo proposto: 95%.
- Sem aceitações consolidadas, as frações são `null`, não 100%.

Consulta: `docker compose exec agent agent --resumo-tarefas`. Uma consulta por
`--consultar-tarefa UUID_DO_X_REQUEST_ID` lista todas as execuções correlacionadas.
`request_id` não é chave de idempotência: repetir um pedido pode executar e cobrar de novo.
Não há reconciliação automática pelo executor de carga.

A conclusão persistida mede o servidor; não comprova recebimento pelo cliente nem correção
semântica da resposta. Após interrupção, pendências vencidas viram `resultado_desconhecido`,
com consumo desconhecido. Não se presume que o modelo falhou ou que não houve cobrança.
O registro não guarda pergunta, resposta, usuário ou conteúdo do CRM. Retenção operacional:
35 dias para registros finalizados, com limpeza horária.

## Métricas e seus limites

| Métrica no Prometheus, job `agent` | Interpretação |
|---|---|
| `atlas_tarefa_aceitas_total` | Aceitações confirmadas nesta execução do processo |
| `atlas_tarefa_finalizadas_total{task_status}` | Conclusões confirmadas no registro |
| `atlas_tarefa_em_andamento` | Handlers aceitos ainda ativos na instância |
| `atlas_tarefa_finalizacao_nao_confirmada_total` | Handler encerrado sem confirmação; não prova falha do modelo |
| `atlas_tarefa_resultados_desconhecidos_total` | Pendências vencidas reconciliadas |
| `atlas_tarefa_aceita_ate_final_seconds` | Histograma da aceitação à conclusão persistidas |
| `atlas_tarefa_total{task_status}` | Términos do executor; preserva a série histórica |
| `atlas_tarefa_duracao_seconds{task_status}` | Histograma da execução, sem persistência HTTP |
| `atlas_resposta_final_total{llm_finish_reason}` | Respostas finais por motivo de término |
| `atlas_llm_uso_cobertura_total{uso_campo,uso_disponibilidade,llm_outcome}` | Presença de cada campo de consumo por tentativa |

Contadores em memória podem perder incrementos numa queda antes da exportação; não se
reconstituem do registro ao iniciar. A tabela persistida é a referência da coorte. Exportação
periódica: 10 s. Histogramas em segundos incluem o limite exato de 6 s, mas o p95 continua
interpolado entre buckets. Os percentis por tarefa nas análises brutas usam mediana convencional
para p50 e posto mais próximo para p95; são cálculos distintos do histograma.

Consumo ausente é indisponível. Zero informado é conhecido. Uma tentativa sem uso informado
impede apresentar o total daquela tarefa como completo. O resumo da carga mostra cobertura e
soma conhecida por campo, conservando custos de tarefas com falha quando informados. A soma
conhecida não é estimativa do consumo ausente nem reconciliação com a fatura do provedor.

## Completude e autorização

Completude técnica: respostas finais com `finish_reason=stop` / respostas finais. Alvo
proposto: ≥ 95%. Medido historicamente: B1 44/99 (44,4%), A2 98/100 (98%), A3 25/25 (100%,
uma rodada). `length` indica término por limite; `stop` não comprova resposta correta ou completa
no domínio. Na E6, atingir 512 tokens sem `finish_reason` disponível não confirma truncamento.

Autorização: nenhum registro devolvido fora da permissão. Alvo: zero. É invariante verificada
por testes, não um percentual inferido de métricas. O teste com o modelo real é pago e exige
autorização específica; testes com modelo simulado não o substituem.

## Exatamente três alertas operacionais

Regras completas e runbooks: `infra/lgtm/alertas-atlas.yaml`. Todas usam `NoData` para ausência
de série ou tráfego; volume positivo abaixo do mínimo não aciona. `NoData` não significa
saudável: confira prontidão e perdas de exportação. Erro de avaliação fica `Error`.

| Regra | Condição | Volume mínimo | Persistência |
|---|---|---|---|
| A1 | (Falhas confirmadas + desconhecidos reconciliados) / términos elegíveis > 14,4%, em 1 h e 5 min | 20 términos em 1 h, com tráfego em 5 min | 5 min |
| A2 | p95 da duração do executor entre sucessos > 6 s em 10 min | 5 sucessos | 10 min |
| A3 | Respostas finais `length` / respostas finais > 10% em 10 min | 10 respostas finais | 5 min |

A1 exclui `usuario_invalido`; os términos elegíveis incluem desconhecidos. O fator 14,4 vezes
um orçamento de 1% corresponde a 14,4% de resultados ruins. Sua interpretação como consumo
de orçamento por tempo pressupõe distribuição de tráfego; não é a conta exata da coorte SQL.
A2 localiza lentidão entre sucessos; não substitui a fração de aceitas com sucesso em até 6 s.
Concorrência não é rótulo: c=1 e c=5 são separados pelas rodadas, não pela regra.

A3 foi recalibrado pela unidade correta: B1 54/99 finais por limite (54,5%), A2 2/100 (2%)
e A3 0/25. O limiar de 10% separa essas amostras; é proposta operacional, não validação de
longo prazo. Não é o complemento exato do alvo de 95% de `stop`: motivos `outro` também existem.

## Operação e validação

Antes de atribuir falha ao provedor, veja a etapa com erro no trace. Um 503 da tarefa também
pode vir da busca, do OpenFGA ou do registro. Use prontidão, estado durável e categorias fixas.
Observe `atlas_telemetry_falhas_exportacao_total` e a disponibilidade dos destinos: execução bem-sucedida
não demonstra entrega dos três sinais. Testes OTLP usam busca, banco, OpenFGA e LGTM reais,
com modelo local; os resultados atuais estão no WORKLOG.

Métricas têm retenção de 30 dias; logs e traces, 14 dias. O LGTM persiste `/data`, inclusive o
WAL do Loki, e `/var/tempo`, incluindo o live-store/WAL do Tempo 3; isso não é backup. O disco precisa permanecer abaixo do limite de bloqueio de
90% medido pelo Loki. A prontidão do LGTM verifica esse limite. Notificações dependem de contato
e política no Grafana; testes locais usam silêncio temporário para não enviar avisos externos.
