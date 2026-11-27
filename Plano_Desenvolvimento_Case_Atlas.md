# Plano de desenvolvimento — Case Dados & IA Atlas

**Responsável:** Renan  
**Versão:** 1.6 — 27/11/2026 (revisão documental; ver seção 17)  
**Status:** plano revisado; modelo escolhido e aprovado por Renan: Mistral Small 4 (`mistralai/mistral-small-2603`). Validação operacional no piloto e confirmação do endpoint são pendentes. Chave, piloto, sistema e medições não executados.  
**Fonte de requisitos:** “Case Dados & IA - Atlas.pdf” (arquivo lido em 27/11/2026; 3 páginas, título “Telemetria de um agente de IA”).

## 1. Finalidade e instrução de uso pela IA

Use este plano junto ao enunciado original para implementar um pequeno sistema real de agente de CRM com observabilidade. O foco da avaliação é explicar latência e custo com números verificáveis, implementar uma melhoria orientada pelos dados e demonstrar domínio do código.

O enunciado define os requisitos obrigatórios. Este plano registra as decisões de Renan e organiza sua execução. Não tratar hipóteses, exemplos, parâmetros pendentes ou resultados esperados como resultados medidos. Se houver incompatibilidade com o enunciado, apontá-la e resolver antes de alterar o escopo.

### Instruções operacionais à IA de desenvolvimento

1. Leia o enunciado, este plano e as instruções do repositório antes de editar código.
2. Inspecione o estado existente. Preserve trabalho válido; não reinicie o projeto sem necessidade.
3. Implemente por etapas da seção 9. Mantenha um checklist com estado, evidência e pendências de cada etapa.
4. Prefira código pequeno, explícito e explicável. Não adicione frameworks ou serviços sem benefício demonstrável para os requisitos.
5. Verifique documentação oficial e compatibilidade das versões durante a implementação. Fixe dependências e imagens; registre as versões efetivamente usadas.
6. Instrumente desde as primeiras integrações. Não adie toda a observabilidade para o fim.
7. Rode os testes relevantes, registre comandos e resultados e corrija falhas antes de considerar a etapa concluída.
8. Não invente tokens, preços, latências, testes executados ou resultados. Distingua indisponibilidade de zero.
9. Use simulações apenas para testes de desenvolvimento. A demonstração e o experimento principal exigem modelo real com tool calling.
10. Se faltar chave, acesso ou orçamento, conclua o trabalho independente e registre o bloqueio. Não substitua silenciosamente a execução real por mock.
11. Não exponha segredos; forneça apenas os nomes das variáveis necessárias. Não envie contatos ou marque apresentações automaticamente.
12. Ao concluir cada etapa, informe: mudanças, validação, evidências, limitações e próximo passo. Atualize README e decisões quando necessário.
13. Registre o uso de IA e o tempo realmente dedicado. Não fabrique horas retrospectivamente.

## 2. Escopo e decisões consolidadas

### Stack

| Camada | Tecnologia | Responsabilidade |
|---|---|---|
| Linguagem e execução | Rust, Cargo, Tokio | Serviços e concorrência assíncrona |
| APIs | Axum | Entrada do agente e API de busca |
| HTTP cliente | Reqwest | OpenRouter, busca e OpenFGA |
| Serialização | Serde / serde_json | Contratos JSON e argumentos de ferramentas |
| Persistência CRM | SQLx + PostgreSQL | Consultas, migrações e pool |
| Autorização | OpenFGA | Permissões por usuário e registro |
| Modelo | Mistral Small 4 via OpenRouter, escolhido e aprovado por Renan | `mistralai/mistral-small-2603`, com tool calling real; validação no piloto |
| Instrumentação | OpenTelemetry + tracing | Traces, métricas e logs correlacionados |
| Observabilidade local | Grafana LGTM e Collector | Recepção, armazenamento e consulta dos sinais |
| Ambiente | Docker Compose | Inicialização reproduzível |

### Modelo escolhido e configuração experimental

**Escolha concluída:** Mistral Small 4, ID `mistralai/mistral-small-2603`, via OpenRouter, escolhido e aprovado por Renan, por ferramentas, controles de geração e custo baixo. A escolha não é reaberta por um dado pontual de uptime. **Validação operacional pendente:** o piloto verifica o modelo nos cinco cenários do case. **Confirmação pendente:** endpoint disponível e suas condições, verificados na E0; impedimentos reais são relatados antes de qualquer proposta de troca.

- Endpoint: selecionar na E0 uma tag exata do operador Mistral disponível na API de endpoints; a consulta pública de 27/11/2026 retornou três tags: `mistral/zdr` (US$ 0,15 de entrada e US$ 0,60 de saída por milhão de tokens), `mistral/eu` e `mistral/us` (US$ 0,165 e US$ 0,66). Proposta para a E0: `mistral/zdr`, por menor preço e por ser endpoint ZDR (retenção zero) segundo a documentação de roteamento. Confirmar, na resposta real, o endpoint efetivamente usado; não presumir que o alias genérico fixa a mesma região/configuração.
- Restringir o endpoint e desabilitar fallback automático entre modelos e provedores. Parâmetros de roteamento documentados pelo OpenRouter: `provider.only`, `allow_fallbacks: false`, `require_parameters: true` (e `zdr: true` como verificação adicional). Verificar a requisição real. Registrar modelo, endpoint, tier e parâmetros no manifesto.
- Temperatura **0**; seed **42**, se efetivamente suportado pelo endpoint. A semente do modelo é distinta da semente do dataset e da ordem da carga. Nenhuma delas garante determinismo da inferência.
- `tool_choice: auto`. Preferir raciocínio adicional desabilitado. Na API de modelos, consultada em 27/11/2026, o reasoning do modelo não é obrigatório, vem desligado por padrão e aceita `none`. Proposta: enviar `reasoning: {effort: "none"}` explicitamente e confirmar na primeira chamada real que `usage.completion_tokens_details.reasoning_tokens` é zero ou ausente. Ocultar reasoning (`exclude`) não desabilita seu processamento. Se a opção não funcionar, registrar e resolver antes da linha de base.
- Ponto de partida para o piloto: 1.024 tokens máximos de saída por chamada, 6 requisições ao modelo por tarefa incluindo retries, 4 execuções de ferramenta, até 1 retry por chamada transitória, timeout de 30 s por chamada ao modelo e deadline de 120 s por tarefa no servidor (ver Timeouts abaixo). Limite de tokens de entrada por chamada: provisório, a fixar no piloto a partir do maior prompt observado; não há valor definido agora. São limites iniciais ajustáveis no piloto, não resultados observados. Não repetir uma resposta cortada por limite sem diagnosticar a causa.
- Timeouts: o deadline do servidor por tarefa é de 120 s e cancela o trabalho pendente, registrando `timeout`. O cliente de carga usa 150 s de timeout total, margem de 30 s para o retorno, serialização e fila. Timeouts do servidor (tarefa e dependências) e do cliente (espera HTTP do loadgen) são medidos separadamente. Se o cliente perder a resposta, o loadgen envia um `X-Request-Id` gerado por ele; o registro de conclusão do servidor carrega esse ID, permitindo correlacionar a tarefa. Sem esse registro, a tarefa é contada como resultado desconhecido, nunca como sucesso ou erro zero. Timeouts de autorização e de banco ficam provisórios até o piloto.
- Congelar configurações após o piloto. Sem troca silenciosa durante antes/depois. Se o endpoint ficar indisponível, interromper e documentar; mudanças materiais exigem nova linha de base comparável.
- **Validação no piloto (Mistral Small 4).** O piloto roda os cinco cenários do case com um usuário, com critérios de aceite: (a) cinco de cinco cenários concluídos, com tool call real onde o cenário exige busca, argumentos válidos após validação e sem loop; (b) reasoning desligado, confirmado pelo `usage` retornado; (c) endpoint efetivo igual ao fixado, sem fallback; (d) nenhuma resposta cortada sem diagnóstico; (e) falhas transitórias, timeouts e custo observados e registrados por tarefa. Os resultados entram no `WORKLOG.md`.
- **Confirmação do endpoint (E0 e piloto).** Na listagem pública de 27/11/2026, `mistral/zdr`, `mistral/eu` e `mistral/us` aparecem com status 0 e uptime de 30 min em 100%, com os parâmetros necessários suportados. Essa é uma verificação pública, não uma chamada real. A tag usada (proposta: `mistral/zdr`) é confirmada na primeira chamada real. Impedimentos reais (indisponibilidade, parâmetro não aceito, endpoint efetivo diferente) são relatados antes de qualquer proposta de troca. Um dado pontual de uptime antigo não reabre a escolha.
- **Alternativa (Qwen3.8 Flash, `qwen/qwen3.8-flash`).** Só entra se houver problemas recorrentes comprovados com o Mistral, registrados com evidência. Não é comparação obrigatória. Uma troca exige registrar a decisão e repetir o piloto antes da linha de base.
- **Registro e orçamento:** o piloto entra no orçamento, com registro de modelo, endpoint efetivo, uso e falhas. Depende de chave e de autorização de orçamento de Renan; nada é executado antes disso.

Referência consultada em 27/11/2026 (candidato Mistral): US$ 0,15 por milhão de tokens de entrada e US$ 0,60 de saída no endpoint Mistral correspondente, sem cache (referência conservadora); leitura de cache a US$ 0,015 por milhão, sem preço de escrita listado. Fonte: https://openrouter.ai/api/v1/models/mistralai/mistral-small-2603/endpoints . Esses valores são referência de planejamento; reconfirmar na E0 e registrar preços efetivos, cache e uso retornado.
### Orçamento e condição de saída da E0

O modelo será pago; não depender de cotas gratuitas. A E0 deve fechar endpoint, limites efetivos, orçamento e forma de financiamento antes das chamadas reais. Verificar saldo e limites da chave, limites do provedor, compra mínima, taxas e valores em reais no checkout. Fonte operacional: https://openrouter.ai/docs/api/reference/limits . Comprar créditos não elimina todos os limites.

| Item | Planejamento |
|---|---|
| Piloto e antes/depois principal | 105 tarefas; 210 chamadas se houver exatamente duas por tarefa, podendo ultrapassar 250 com trabalho adicional |
| Hipótese ilustrativa de consumo | 6.000 tokens de entrada + 1.000 de saída por tarefa, somadas todas as chamadas |
| Estimativa nessas hipóteses/preços | US$ 0,1575 pelas 105 tarefas, sem cache, taxas ou desenvolvimento |
| Envelope inicial de consumo | Até US$ 3 para piloto, desenvolvimento, cargas e repetições; não é garantia de cobertura; após o piloto, estimar por histórico (abaixo). Aumento só por decisão explícita de Renan, nunca automático |
| Aquisição de créditos | Escolher o menor pacote que cubra o envelope e as condições de saldo/concorrência; US$ 10 somente se necessário e dentro do teto, não como compra automática |
| Teto de desembolso para este plano | Até R$ 70 incluindo câmbio e taxas, alinhado ao limite de reembolso do case; qualquer excesso depende de nova decisão de Renan |

**Ilustrativa versus limite superior.** A linha de US$ 0,1575 é ilustrativa: usa 6.000 tokens de entrada e 1.000 de saída por tarefa e preço sem cache. Ela não é limite superior nem garantia de cobertura. Após o piloto, estimar com histórico real: cada chamada reenvia o contexto acumulado, então a entrada cresce a cada iteração; somar as chamadas com retries (uso incerto marcado) e considerar o máximo de iterações e os limites de entrada e saída efetivamente configurados. Limite superior de planejamento = tarefas × chamadas máximas por tarefa × (limite de entrada por chamada × preço de entrada + limite de saída por chamada × preço de saída), somado às repetições previstas. Registrar a origem de cada número e a margem.

Separar crédito comprado, consumo de inferência e taxa. Limitar gastos na chave quando suportado e no executor; acompanhar saldo e uso, considerando que reservas em voo podem impedir concorrência mesmo com consumo final baixo. Guardar comprovantes. Não comprar créditos nem assumir reembolso de taxas sem confirmação. Ausência de chave/financiamento deixa E0 parcialmente pendente, mas não impede trabalho local independente.

### Prioridade e cortes de escopo

Proteger medidas, números, melhoria e domínio do código, os quatro primeiros critérios do case. Reservar no cronograma real blocos para E6–E8 e revisão de domínio, antes de investir em opcionais. E0 registra horas disponíveis e marcos; não presumir uma quantidade de dias úteis sem conferir o calendário.

**Obrigatório:** três componentes reais; traces, métricas e logs das operações; tokens e custo do modelo; detecção de falhas/perdas de exportação; privacidade; cargas 1/5; análise; melhoria; SLOs/alertas; entrega e domínio.

**Opcional:** CPU/memória detalhadas por serviço e coleta a cada 1 s; bytes, volume e custo da telemetria; exemplares; painel elaborado; amostragem parcial. Esses itens não bloqueiam E5 nem E6–E8. Ativá-los depois do núcleo ou se um diagnóstico específico justificar coleta dirigida.

Se faltar tempo, cortar primeiro todos os opcionais, depois refinamentos sem impacto nos requisitos. Não cortar a segunda carga, a comparação, a revisão de domínio ou os três sinais obrigatórios. HMAC, retenção, cenários, SLOs e alertas permanecem conforme este plano.

### Componentes e fronteiras

Um repositório, com Cargo workspace, agente e API de busca em processos separados. OpenFGA é um serviço separado. PostgreSQL pode compartilhar a instância entre CRM e OpenFGA, mas com bancos, credenciais e migrações separados. Não consultar diretamente as tabelas internas do OpenFGA.

Fluxo: cliente → agente → modelo; modelo solicita ferramenta → agente chama busca → busca consulta candidatos no PostgreSQL → verifica cada candidato no OpenFGA → devolve apenas autorizados → agente envia resultado da ferramenta ao modelo → resposta final.

**Rede Compose:** uma rede interna (`internal: true`) para busca, banco, OpenFGA, Collector, Grafana e loadgen. O agente participa também de uma rede com saída para o OpenRouter. Busca, banco, OpenFGA e Collector não publicam portas no host. Publicar apenas o necessário, vinculado a `127.0.0.1` (por exemplo, API do agente e Grafana). O microbenchmark (seção 12) chama a busca pelo nome do serviço na rede interna. Essas regras são verificadas na E1 e na instalação limpa (E10).

O modelo não acessa o banco diretamente, não escolhe o usuário e não decide permissões. Identidade é estabelecida pelo código a partir do usuário sintético da tarefa. Isso é uma simulação de identidade para o case, não autenticação de produção.

Fora do escopo: frontend elaborado, login real, escrita no CRM pelo agente, múltiplos agentes, memória persistente de conversas, embeddings, banco vetorial, filas de tarefas e Kubernetes. Painel elaborado e amostragem parcial são opcionais, após o básico.

## 3. Modelo de dados e autorização

### Dados sintéticos

| Elemento | Por time | Total |
|---|---:|---:|
| Times | — | 5 |
| Usuários | 10 | 50 |
| Oportunidades privadas | 900 | 4.500 |
| Oportunidades públicas | 100 | 500 |
| Oportunidades sob responsabilidade do time | 1.000 | 5.000 |

Cada usuário acessa 900 privados do seu time e os 500 públicos: **1.400 registros**. Os demais 3.600 são negados. A proporção de 10% públicos é uma escolha do projeto, não imposição do case.

### Esquema CRM

| Tabela | Campos |
|---|---|
| teams | id UUID PK; name TEXT UNIQUE NOT NULL; created_at TIMESTAMPTZ |
| users | id UUID PK; team_id UUID FK NOT NULL; name TEXT NOT NULL; email TEXT UNIQUE NOT NULL; created_at TIMESTAMPTZ |
| crm_records | id UUID PK; team_id UUID FK NOT NULL; title TEXT; company_name TEXT; description TEXT; status TEXT; visibility TEXT; amount NUMERIC(14,2); expected_close_date DATE nullable; created_at e updated_at TIMESTAMPTZ |

Campos de registro essenciais são NOT NULL. CHECK status em open/won/lost; visibility em team/public; amount >= 0. Um usuário pertence a um time. Todo registro, inclusive público, possui time responsável. Definir exclusão restritiva das referências; não há exclusão no fluxo do case.

Índices iniciais: users(team_id), crm_records(team_id), crm_records(status, expected_close_date). O cursor da busca não tem tabela: é um token sem estado no servidor (seção 4). Busca textual simples parametrizada; otimizar apenas se as medições indicarem necessidade. Ordenação estável por chave única e paginação reproduzível.

Gerador determinístico com semente, IDs e datas de referência fixos. Distribuir termos, status, valores e datas entre times. Garantir cenários de poucos candidatos, muitos candidatos, nenhum resultado e permissões mistas. Não usar dados pessoais reais.

### Modelo conceitual OpenFGA

- Tipo user: usuário da aplicação.
- Tipo team: relação member com user.
- Tipo record: relação team com team; relação de acesso público; viewer derivado de membro do time OU acesso público.
- Representar acesso público com o mecanismo de wildcard tipado suportado pelo modelo escolhido. Validar a sintaxe e a semântica no OpenFGA real.
- Inicializar 50 relações de pertencimento, 5.000 relações registro–time e 500 concessões públicas.
- Salvar store_id e authorization_model_id em configuração operacional; registrar versão do modelo no manifesto do experimento.
- Tornar seed repetível sem duplicar dados/relações. Só declarar prontidão após carga e verificação de consistência entre CRM e OpenFGA.
- Falha de autorização encerra a busca com erro; nunca liberar registros por fallback. Uma decisão negada é resultado normal.

Como não há alterações de dados durante os experimentos, não implementar sincronização distribuída de atualizações. Documentar essa limitação.

## 4. Contratos e comportamento mínimo

### Entrada do agente

POST /tasks recebe user_id e question, valida usuário e conteúdo e executa de forma síncrona. Retorna task_id, trace_id, status e resposta final quando houver sucesso. Erros devem ter envelope estruturado e identificadores de correlação quando disponíveis. A resposta ao cliente não é automaticamente registrada na telemetria.

run_id e scenario_id são metadados controlados do executor experimental; não são argumentos escolhidos pelo modelo. Limitar tamanho da entrada. Definir mapeamento de erros HTTP consistente e documentado.

### Ferramenta e busca

search_records aceita texto, status, intervalo de valor, intervalo de data, limite e cursor quando aplicável. Não aceita user_id nem SQL. Validar JSON, enums, intervalos e limites no backend. A API interna recebe a identidade propagada pelo agente em contexto controlado.

A busca consulta candidatos em ordem estável e verifica permissões até preencher a página autorizada, esgotar candidatos ou atingir um orçamento de trabalho. O cursor avança pela posição do último candidato examinado, inclusive negado. É um cursor sem estado no servidor: contém a posição na ordem estável (`id` UUID, aplicada após os filtros) e o fingerprint canônico dos filtros, em base64url, mais um HMAC-SHA256 com chave de configuração separada (`CURSOR_HMAC_KEY`, fora do repositório) calculado sobre o `user_id` e esse conteúdo. A assinatura detecta adulteração e vincula o cursor ao usuário. Ela não oculta o conteúdo, que se limita a posição e ao fingerprint; não se implementa criptografia própria. Não há uso único nem expiração: uma retentativa com o mesmo cursor devolve a mesma página, o que cobre erro transitório, porque cada candidato é checado de novo no OpenFGA. Cursor malformado, com assinatura inválida, de outro usuário ou com fingerprint diferente recebe o mesmo erro genérico “cursor inválido”. O cursor guarda a posição, não o ID do último candidato examinado, porque um ID de candidato negado ficaria legível pelo usuário em base64. Limitação aceita por Renan: a posição revela, indiretamente, quantos candidatos foram negados até a página seguinte. Base64url é codificação, não sigilo: quem recebe o cursor consegue decodificar a posição. Por isso, o modelo não deve receber o valor do cursor no contexto e não precisa dele: o agente guarda o cursor como valor opaco fora do prompt e o devolve à busca na próxima chamada. Isso precisa ser implementado e testado na E3 e na E4. A posição só é estável com dados imutáveis, como prevê o plano. A ordenação é estável pela chave única `id` (UUID), aplicada após os filtros. Nem o cursor nem a resposta expõem ID, data ou chave de ordenação de candidato negado. Com dados imutáveis, a posição é estável; se o CRM mudar entre páginas, a busca pode repetir ou pular registros, o que deve ser documentado; o modelo recebe somente registros autorizados. Não revelar conteúdo ou contagens globais de registros não autorizados ao modelo. Contagens de negados são telemetria técnica.

Retorno: registros autorizados, cursor de continuação quando aplicável e indicação explícita de interrupção por orçamento. Não afirmar que não há resultados adicionais quando a busca foi apenas interrompida. Testar ausência de duplicações e perdas na paginação com dados imutáveis, com negados intercalados. Testes de cursor: assinatura inválida ou adulterada, formato inválido, de outro usuário, com outros filtros, e retentativa com o mesmo cursor devolvendo a mesma página.

### Ciclo do agente

Enviar mensagens e descrição da ferramenta; receber tool calls; validar argumentos; executar e associar resultados ao tool_call_id; reenviar ao modelo até resposta final. Tratar múltiplas tool calls de uma mesma resposta. O histórico de uma tarefa fica em memória somente enquanto necessário.

Definir, registrar e tornar configuráveis: máximo de chamadas/iterações, máximo de buscas, resultados por página, candidatos por busca, timeout total e por dependência, tentativas e espera. Validar no piloto e congelar para comparações. Cancelar trabalho pendente ao expirar a tarefa; não permitir que chamadas continuem invisivelmente.

Tentativas apenas para falhas classificadas como transitórias, com limite e espera registrada. Uma chamada ao modelo repetida pode ter custo mesmo se a anterior não retornou uso; marcar a incerteza. Não repetir a tarefa inteira silenciosamente.

## 5. Tópico 1 — O que medir e por quê

| Escopo | Medidas | Justificativa |
|---|---|---|
| Tarefa | duração, resultado, chamadas ao modelo e buscas | experiência, confiabilidade e repetição |
| Modelo | duração, modelo/provedor, tokens de entrada/saída, tentativas e custo estimado | espera, consumo e gasto |
| Busca | duração, candidatos, permitidos, negados, devolvidos, interrupção por orçamento | volume de trabalho e completude |
| Banco | espera por conexão, consulta e linhas retornadas | separar contenção e execução |
| OpenFGA | duração, decisão e erro por check | custo e falhas de autorização |
| Fase de autorização | duração total, quantidade e concorrência | contribuição da fase ao caminho da busca |
| Falhas | etapa, categoria, tentativas e espera | trabalho adicional e origem dos problemas |
| Infraestrutura — opcional | CPU acumulada/taxa, memória e pico observado por serviço | aprofundar diagnóstico sob carga |
| Saúde da exportação — obrigatório | falhas e dados descartados, com indicadores disponíveis | detectar perda de evidências |
| Volume da telemetria — opcional | spans, logs, pontos de métricas, bytes e filas detalhadas | custo e volume da observabilidade |
| Experimento | concorrência, duração, iniciadas e concluídas por resultado | capacidade e contexto |

Durações em segundos; CPU acumulada em segundos de CPU; bytes para memória/transferência; 100% de CPU equivale a um núcleo. Se habilitada a coleta opcional de recursos, iniciar a cada segundo, com definição de memória registrada. Separar recursos do agente, busca, OpenFGA, banco e observabilidade.

Tokens vêm do provedor. Custo estimado usa categorias e unidades corretas, fonte e data dos preços. **Cache e cobrança observada:** a referência de planejamento usa preço sem cache, como limite conservador. No cálculo observado, cada parcela entra uma vez: entrada não cacheada (`prompt_tokens` − `cached_tokens`, se `cached_tokens` for subconjunto de `prompt_tokens`, a confirmar na documentação de usage na E0); leitura de cache (`cached_tokens` × preço de leitura); escrita de cache (somente se reportada e com preço no endpoint); saída (`completion_tokens`, que já inclui `reasoning_tokens`). Se o provedor retornar custo, registrá-lo como custo cobrado, separado da estimativa; diferenças entre os dois são investigadas, não escondidas. Não equiparar preço estimado à cobrança efetiva. Gratuito: custo zero, tokens mantidos. Uso ausente: indisponível; total parcial identificado. Incluir consumo conhecido de falhas.

Métricas de recursos são por serviço/execução, não atribuídas diretamente a tarefas concorrentes. Volume transmitido não equivale a armazenamento. Telemetria não exige chamadas extras ao modelo; consome CPU, memória, rede e disco.

## 6. Tópico 2 — Instrumentação

### Spans e contexto

Criar agent.task como span principal; descendentes llm.call, tool.search_records, search.request, db.acquire, db.query, authorization.phase, authorization.check e retry.wait. Repetir spans por operação real. Convenções oficiais de HTTP/banco podem complementar esses nomes; documentar o mapeamento.

Propagar W3C traceparent/tracestate no HTTP interno, preservando contexto em tarefas assíncronas. Cada tarefa do executor tem trace próprio, agrupado por run_id. Não colocar todo o experimento em um único trace. Cada check do OpenFGA tem span cliente; integrar spans nativos do OpenFGA quando suportados e registrar qualquer limitação. Não depender de spans internos do OpenRouter.

### Três sinais

- Traces: duração e atributos das operações; erro operacional marcado corretamente; negação de acesso não é erro.
- Métricas: contadores de tarefas/operações/erros/tokens; histogramas de duração; estado de operações e saúde do pipeline. Recursos, filas detalhadas e volume são opcionais.
- Logs: eventos estruturados de conclusão, falha, retry e limite. Evitar duplicar cada check normal em um log.
- Logs em contexto de tarefa têm trace_id e span_id. Traces de tarefa (`agent.task`) e traces de operação real (`ops.startup`, `ops.shutdown`, migração e seed) são separados por atributo explícito: `ops.category=task` ou `ops.category=infra`. Métricas de tarefa filtram `ops.category=task`; operações de infraestrutura não entram em contagens de tarefas. Logs emitidos em contexto real herdam trace_id e span_id. Não criar IDs fictícios: logs sem contexto (antes de o tracing iniciar, ou de bibliotecas de terceiros que não propagam contexto) saem sem trace_id e ficam listados no README como exceção. Enquanto houver exceções, não se declara cumprimento integral do requisito de trace_id em cada linha. Auditar as versões selecionadas.
- Configurar exportação de métricas e logs explicitamente; a ponte tracing-opentelemetry de spans não basta.

Exportar OTLP para Collector com lotes, filas limitadas, flush de encerramento e falhas monitoradas. Grafana consulta os backends. Evitar dupla ingestão de logs por stdout e OTLP. Manter 100% dos traces nos experimentos iniciais. Exemplares são opcionais, somente após o núcleo e quando suportados.

IDs de tarefa, usuário, registro e trace não entram em rótulos de métricas. run_id fica nos resultados/traces; métricas são selecionadas pelo intervalo e instância da execução, sem rótulos ilimitados. Se medidos, bytes exportados devem ter método explícito; indisponibilidade não vira zero. Não bloquear a entrega por essa medida opcional.

## 7. Tópico 3 — Dados guardados, privacidade e retenção

| Dado | Política |
|---|---|
| Pergunta, resposta, histórico e conteúdo CRM | excluir da telemetria |
| Argumentos/resultados completos da ferramenta | excluir |
| Nome, e-mail e ID original do usuário | excluir |
| Referência de usuário | HMAC com chave separada, somente onde necessária nos traces |
| ID de registro | excluir por padrão; usar índice da checagem e decisão |
| Identificadores de correlação e cenário | guardar em traces/logs/resultados apropriados |
| Duração, contagens, tokens, modelo, versão e custo | guardar |
| Filtros | guardar tipos usados; excluir valores livres |
| SQL | nome da operação; não parâmetros ou SQL interpolado |
| Erros | categoria, código, tentativa e mensagem sanitizada |
| Segredos, headers, conexões, corpos brutos de erro | excluir |

Usar lista permitida de campos, não apenas remoção posterior. HMAC não é anonimização; manter chave fora do repositório, estável no antes/depois. Cenários sintéticos ficam versionados fora da telemetria e são recuperáveis por scenario_id e versão.

Retenção proposta: traces/logs 14 dias; métricas 30 dias; evidências selecionadas e sanitizadas preservadas com a entrega. Configurar e verificar os backends; documentar alternativa explícita se a imagem escolhida não suportar algum controle. Grafana local por padrão. Não versionar volumes brutos.

Testar marcadores sintéticos em perguntas e registros; verificar ausência nos sinais exportados e em falhas. Auditar integrações automáticas, bibliotecas e OpenFGA, não apenas logs escritos manualmente.

## 8. Organização sugerida do repositório

| Caminho | Conteúdo esperado |
|---|---|
| Cargo.toml / Cargo.lock | workspace e versões fixadas |
| crates/agent | endpoint, cliente de modelo e loop |
| crates/search-api | consulta, paginação e integração OpenFGA |
| crates/common | tipos e configuração compartilhada estritamente necessária |
| crates/telemetry | configuração dos três sinais e contexto |
| crates/seed | migrações/carga determinística e relações |
| crates/loadgen | piloto e executor de carga |
| migrations | SQL do CRM |
| authz | modelo OpenFGA e fixtures |
| infra | Compose e configurações de observabilidade |
| scenarios | perguntas e usuários sintéticos versionados |
| analysis | agregação reproduzível e tabelas |
| evidence | manifestos, resultados sanitizados e traces selecionados |
| docs | arquitetura, decisões, privacidade, alertas e demonstração |
| README.md / .env.example | execução, configuração e solução de problemas |
| REPORT.md | relatório final de uma página |
| WORKLOG.md | tempo, uso de IA e checkpoints |

Estrutura sugerida, não obrigação de criar abstrações vazias. Preferir Rust também no executor e gerador. Se uma análise auxiliar usar outra linguagem, justificar no README e relatório.

## 9. Etapas de desenvolvimento e critérios de aceite

### Estratégia de build compartilhada

Usar um Dockerfile multi-stage da aplicação: uma única etapa de compilação do workspace (`cargo build --release --workspace --bins --locked`) gera os binários necessários. A imagem runtime compartilhada contém agente, busca, seed e loadgen, e cada serviço Compose seleciona seu comando. Não criar Dockerfiles que recompilam o workspace inteiro por crate. PostgreSQL, OpenFGA e LGTM usam suas imagens próprias.

Preferir SQLx com consultas parametrizadas em runtime (`query`/`query_as`). Se usar macros `query!`, gerar e versionar os metadados offline compatíveis e garantir build sem banco ativo. Não transportar credenciais do banco para a imagem. Aproveitar cache de dependências, mas medir também instalação limpa; cache quente não comprova o limite de 15 minutos.

### E0 — Preparação e decisões executáveis

Ler fontes; registrar requisitos, versões, disponibilidade de Docker e recursos; confirmar disponibilidade e condições do endpoint do Mistral Small 4, preços/limites e configuração da seção 2. Criar checklist, WORKLOG e registro de decisões. Respeitar o pedido do case de um dia de leitura/análise antes de começar; Renan decide a data de apresentação até 08/12/2026. Não contatar ninguém automaticamente.

**Saída obrigatória:** modelo/endpoint, parâmetros iniciais e orçamento da seção 2 fechados; condições de saldo e concorrência verificadas; horas e marcos reservados para E6–E8 e revisão de domínio. Não marcar E0 concluída com orçamento/modelo indefinidos. Ausência de chave não bloqueia etapas locais, mas permanece pendência explícita para chamadas reais.

### E1 — Base do workspace e observabilidade mínima

Criar serviços mínimos com health/readiness, configuração e erros estruturados. Compose com PostgreSQL, OpenFGA e LGTM. Primeiro trace, métrica e log exportados. Fixar versões; nenhuma chave no código. Implementar desde esta etapa a imagem compartilhada e build independente de banco descritos acima.

**Aceite:** ambiente sobe, prontidão é verificável e os três sinais de uma requisição de teste aparecem no backend. Documentar capacidade de hardware necessária e eventuais permissões de coleta de recursos.

### E2 — Migrações, seed e OpenFGA

Implementar esquema, gerador e modelo de autorização. Inicializar relações com IDs reproduzíveis, registrando o modelo escolhido. Aguardar prontidão de banco/OpenFGA antes de carregar dados.

**Aceite:** contagens 5/50/5.000, 500 públicos; constraints válidas; carga repetível; testes privado próprio permitido, privado alheio negado, público permitido e usuário inexistente rejeitado. Verificar conjunto de acesso de 1.400 para cada usuário contra uma referência determinística independente. Testes completos de autorização ficam fora do benchmark.

### E3 — API de busca autorizada

Implementar SQL parametrizado, filtros, ordenação, cursor, orçamento de candidatos e cliente OpenFGA com spans. **Linha de base: checks sequenciais, uma chamada ao OpenFGA por candidato, concorrência de checks igual a 1 dentro de cada busca, sem cache na aplicação e sem BatchCheck.** Buscas de tarefas diferentes podem coexistir na carga 5; isso não altera a regra por busca. Não inserir atrasos artificiais nem desabilitar otimizações normais dos serviços apenas para fabricar gargalo. Registrar caches nativos existentes. Concorrência limitada ou BatchCheck ficam para E8 somente se os dados justificarem.

**Aceite:** resultados somente autorizados; paginação atravessa candidatos negados sem perder registros; nenhum SQL livre; falha de OpenFGA impede devolução; usuário não pode ser substituído por argumentos da ferramenta.

### E4 — Agente real

Implementar POST /tasks e loop de ferramenta. Começar por integração real simples com busca, depois validar múltiplas calls, erros e limites. Configurar cancelamento, deadlines e retries.

**Aceite:** modelo escolhe a busca, ferramenta executa, resultado autorizado volta ao modelo e resposta final chega ao cliente. Funcionam encerramento por limite, argumento inválido, tarefa sem resultado e falha de dependência. Guardar evidência sanitizada de execução real.

### E5 — Instrumentação completa e proteção de dados

Completar o núcleo obrigatório das seções 5–7, correlação distribuída e detecção de falhas/perdas da exportação. Recursos, exemplares e volume da telemetria são opcionais e não podem atrasar E6–E8. Configurar retenção e procedimento de coleta. Validar duas tarefas simultâneas com traces distintos.

**Aceite:** um trace cobre o fluxo inteiro; cada check aparece; tokens conferem com uso conhecido; falha e retry aparecem na etapa correta; marcadores sensíveis ausentes; perda de exportação detectável. Registrar itens opcionais não implementados; não exigir CPU/memória, exemplares ou bytes para aprovar E5.

### E6 — Piloto e linha de base (tópico 4)

Executar protocolo da seção 10. Antes de iniciar, congelar parâmetros e definir tamanho final do experimento conforme piloto. Preservar resultados e configuração da versão inicial.

**Aceite:** dois níveis de carga reais concluídos ou falhas explicitamente contabilizadas; todas as tarefas com estado conhecido; quantidade justificada; orçamento e cobertura dos dados registrados.

### E7 — Análise inicial (tópico 5)

Executar seção 11. Produzir tabela por etapa/carga, investigar traces e selecionar hipótese de melhoria.

**Aceite:** números reproduzíveis, piores casos e falhas explicados, consumo ausente identificado, conclusão separada de hipótese.

### E8 — Melhoria e nova medição (tópico 6)

Executar seção 12. Alterar uma coisa fundamentada nos dados, validar correção e repetir o protocolo completo. Acrescentar microbenchmark direto da busca com argumentos fixos, sem modelo, conforme especificado na seção 12.

**Aceite:** comparação antes/depois, testes de autorização preservados, efeitos negativos e limitações explicitados. Ganho não comprovado ou regressão é resultado válido, nunca ocultado.

### E9 — SLOs e alertas (tópico 7)

Preencher seção 13 com metas e limites numéricos justificados, a partir das medições. Não declarar conformidade em 30 dias com amostra curta. Os valores atuais de SLOs e alertas são provisórios; E9 só se conclui com todos os limites, mínimos de volume e justificativas preenchidos.

**Aceite:** dois SLOs definidos e exatamente três alertas completos; não é necessário configurar alertas.

### Revisão de domínio — bloco obrigatório entre E9 e E10

Preservar a numeração E0–E10. Reservar um bloco inicial de 60–90 minutos para Renan explicar o código sem respostas preparadas pela IA; ampliar se houver lacunas. A IA pode preparar perguntas e revisar depois, mas não responder durante a verificação. Registrar em docs/domain-review.md perguntas, trechos percorridos, lacunas e correções; não marcar domínio por autodeclaração da IA.

Renan deve explicar e percorrer: (1) loop de tool calling, tool_call_id, limites/retries e encerramento; (2) cursor avançando sobre candidatos negados e preservação da paginação; (3) injeção/extração de traceparent e contexto em tarefas Tokio; (4) fórmula de custo com cache, tokens ausentes e tentativas; (5) regra OpenFGA e falha fechada; (6) evidência que sustenta a melhoria e possíveis regressões. Incluir conceitos Rust efetivamente usados: Result/erro, async/await e estado compartilhado.

**Aceite:** explicar cada caminho, relacioná-lo a um teste/trace e responder uma mudança hipotética sem ajuda da IA. Se houver trecho inexplicável, simplificar ou estudar e repetir a parte necessária. Não sacrificar esse bloco por opcionais.

### E10 — Empacotamento e apresentação

Revisar README, gerar relatório de uma página, preparar demonstração e testar instalação limpa. Preferir um comando após configurar chave/modelo. Testar cold start incluindo pull, build único do workspace, migrações e seed; registrar tempo real e pressupostos. Se exceder 15 minutos, corrigir distribuição/build ou declarar limitação e buscar solução antes da entrega.

**Aceite:** código em repositório ou ZIP, execução reproduzível em até 15 minutos nas condições declaradas, relatório e evidências coerentes, demonstração de dez minutos ensaiada. Nunca prometer esse tempo sem medi-lo.

## 10. Tópico 4 — Protocolo de carga

### Cenários

| ID | Intenção | Característica validada no piloto |
|---|---|---|
| specific | empresa específica | poucos candidatos |
| broad | oportunidades abertas | muitos candidatos e possível paginação |
| empty | empresa inexistente | nenhum resultado |
| mixed | termo compartilhado como consultoria | permissões públicas e privadas de vários times |
| comparison | comparar consultoria e treinamento | pode provocar múltiplas buscas; observar, não presumir |

Usar um usuário fixo de cada time: 5 usuários × 5 cenários = 25 tarefas por carga. Justificativa: essas 25 tarefas cobrem os cinco cenários nos cinco times, com orçamento controlado e investigação por trace dos casos extremos. Isso não garante precisão estatística. Cada carga reporta n, mediana, p95 descritivo (posto mais próximo; com n=25 é a 24ª observação ordenada, sem intervalo de confiança), máximo e falhas. Se a variabilidade impedir concluir sobre a melhoria, repetir blocos completos de 25 dentro do orçamento, registrando cada bloco. Todos os 50 usuários são cobertos pelos testes de autorização. Ordem embaralhada com semente fixa, mesma nos grupos comparáveis.

Piloto do Mistral Small 4 (seção 2): 5 tarefas (uma por cenário), seguido de verificação curta de concorrência 5 antes da linha de base. Essa verificação é contabilizada à parte, com no mínimo cinco tarefas adicionais se não puder ser aproveitada de um teste de desenvolvimento já identificado. Repetições diagnósticas e eventual piloto da alternativa são contabilizados separadamente. O critério inicial é concluir os cinco cenários com uso real da ferramenta onde necessário, argumentos válidos, uso observável e sem loops; qualquer falha deve ser diagnosticada antes da aprovação. Uma amostra de cinco não estima uma taxa de confiabilidade de produção. Linha de base: 25 com concorrência 1 e 25 com concorrência 5. Depois: repetir os dois grupos. Total do protocolo principal e piloto básico: 105 tarefas; planejar ao menos 110 incluindo a sonda separada de cinco tarefas, mais desenvolvimento, repetições e falhas controladas. Não ocultar o gasto extra no total de 105. Número de chamadas pode ser muito maior; reservar orçamento para antes/depois e tentativas.

Concorrência 1 repõe tarefa após a anterior terminar; concorrência 5 mantém até cinco tarefas ativas. Não confundir com cinco requisições por segundo. Registrar eventual limitação de taxa e espera. Não apresentar execução serializada como concorrência efetiva 5.

Dimensionar após piloto; se necessário reduzir antes da linha de base, preservando distribuição comparável, ou dividir por dias com registro explícito. Amostra inicial é exploratória, não demonstra p95 estável ou SLO de produção.

Manter dados imutáveis, semente, modelo/endpoint fixados, temperatura 0, seed 42 quando suportado, configuração de raciocínio, limites, ambiente, procedimento de aquecimento e telemetria. Aquecimento identificado e excluído das medições. Registrar cache/estado do ambiente e horários. Desabilitar fallback e registrar o endpoint efetivo quando disponível; alteração imprevista deve ser investigada antes de aceitar a comparação. Parâmetros fixos não garantem as mesmas tool calls.

Registrar espera por vaga no loadgen separada da duração da requisição. Não repetir silenciosamente falhas. Manifesto por run: revisão de código, cenários, configuração sem segredos, recursos, modelo, preços, início/fim e concorrência. Resultados por tarefa: IDs, cenário, referência pseudonimizada, horários, duração cliente e resultado. Sem pergunta/resposta.

Falhas naturais entram no total. Falhas provocadas ficam em runs separados. Prever ao menos timeout de autorização e limite/erro de provedor via teste controlado identificado, sem exigir desperdiçar chamadas reais para forçar erro.

## 11. Tópico 5 — Análise e evidências

Primeiro conferir iniciadas versus concluídas, traces ausentes, perdas de exportação e cobertura de tokens. Nunca eliminar dados faltantes silenciosamente.

### Tabelas a produzir

1. Por etapa e concorrência: n (número de observações), mediana, p95 descritivo, máximo e falhas. Etapas: tarefa, modelo, busca, conexão, consulta, fase de autorização e check. Separar duração de sucessos e falhas. Usar percentil de posto mais próximo nos dados brutos e registrar o método.
2. Por carga: tarefas/resultados, throughput de sucesso e término total, tokens/custo, chamadas/buscas/checks, perdas da exportação; CPU/memória e volume da telemetria somente se coletados como opcionais.
3. Antes/depois por carga e, quando útil, cenário. Não comparar apenas agregados com composições diferentes.

Cada linha identifica run, intervalo, fonte e script/consulta. Latência cliente vem do loadgen; servidor e etapas dos spans; tokens do provedor; custo da fórmula e preços; recursos dos coletores; exportação do pipeline. Não atribuir automaticamente a diferença cliente–servidor à rede.

Selecionar por carga: três sucessos mais lentos, três maiores custos (ou tokens se gratuito), todas as falhas agrupadas por padrão e uma tarefa próxima da mediana como referência. Mesma tarefa pode aparecer em mais de um conjunto. Ficha de evidência: IDs, resultado, trabalho, duração, consumo, spans/logs e limitações.

Não somar pai e filho, durações paralelas ou percentis de etapas. Usar caminho temporal e intervalos reais. Não confundir recursos correlacionados com causa comprovada. Não declarar falhas naturais se só houve falhas provocadas.

Formato da conclusão: observação → evidência → interpretação → limitação. A análise deve produzir hipótese de melhoria sustentada, não confirmação antecipada.

## 12. Tópico 6 — Melhoria orientada por dados

Escolher uma mudança após E7, por impacto, esforço e mensurabilidade. Candidatos: concorrência limitada de checks ou BatchCheck, ajuste SQL/índice, menos campos retornados, redução de chamadas redundantes ou ajuste de pool. Não aplicar todas ao mesmo tempo.

Antes de editar, registrar problema, evidência, mudança, medida principal esperada, efeitos negativos possíveis e invariantes. Preservar autorização e completude declarada das buscas. Reduzir trabalho silenciosamente não conta como otimização.

Repetir os mesmos cenários nos dois níveis, com mesmas configurações exceto a alteração declarada. Preservar versões antes/depois e procedimento de estado inicial; repetir blocos completos se variação impedir conclusão e houver orçamento.

Comparar medida principal, latência total, erros, tokens/custo e operações; CPU/memória somente se coletadas ou necessárias ao diagnóstico, declarando limitação quando ausentes. Redução percentual = (antes − depois) / antes × 100, acompanhada de valores absolutos. Base zero: percentual não aplicável. Texto final não precisa ser idêntico, mas permissões e comportamento funcional precisam continuar corretos.

### Microbenchmark complementar, sem modelo

Criar executor que chama a API de busca diretamente com fixtures fixas de usuário, filtros, limite e cursor, sobre a mesma base e relações. A entrada e o resultado esperado são determinísticos; a duração não é. Não há chamadas ao modelo nem tokens cobrados nesse teste. O microbenchmark roda como serviço na rede interna do Compose e chama a busca pelo nome do serviço, sem porta publicada no host.

Executar nas versões antes/depois, com concorrência 1 e 5, mesmo procedimento de aquecimento, limites e estado de cache documentado. Como ponto inicial, usar 100 requisições por versão/carga, balanceadas entre fixtures; fixar a quantidade antes da comparação e registrar todas as falhas. Se mudar paginação/concorrência, comparar os conjuntos autorizados, ordem e cursores, não só o tempo. Não registrar IDs de usuário/registro em telemetria; fixtures sintéticas de teste ficam separadas.

Medir duração da busca, SQL, autorização, checagens e resultado. Manter runs separados do experimento com modelo, sem misturar amostras ou apresentar esse ganho isolado como ganho ponta a ponta. O experimento completo com modelo real permanece a validação principal. Se a melhoria escolhida estiver exclusivamente no agente, manter o teste da busca como verificação de regressão e adicionar teste isolado da etapa alterada quando útil.

Se escolher BatchCheck, verificar suporte da versão e limites, associar cada decisão ao candidato correto e preservar rastreabilidade. Criar span real da requisição em lote e eventos das decisões; não inventar latência individual para uma decisão sem medição. Avaliar a aderência ao requisito de visualizar cada checagem; concorrência limitada de checks individuais é preferível se o lote reduzir a evidência exigida.

Concluir: melhorou com efeitos descritos; inconclusivo; ou piorou/reverter. Não afirmar significância estatística sem análise adequada. Guardar evidência de uma tentativa malsucedida, se ocorrer, e explicar a decisão.

## 13. Tópico 7 — SLOs e três alertas

### SLOs propostos, a fechar após medições

| SLO | Indicador | Meta/janela |
|---|---|---|
| Conclusão bem-sucedida | tarefas válidas aceitas concluídas com resposta final / tarefas válidas aceitas | pelo menos A%, 30 dias móveis |
| Resposta dentro do prazo | tarefas válidas aceitas concluídas com sucesso em até T segundos / tarefas válidas aceitas | pelo menos B%, 30 dias móveis |

Definir coorte pelo momento de aceitação e esperar o deadline para consolidar tarefas pendentes; nenhuma tarefa aceita pode desaparecer. Rejeições de entrada inválida ficam fora. Erro de provedor, timeout e limite excedido contam como insucesso. Busca vazia pode ser sucesso. Falhas controladas ficam fora dos indicadores normais. Sucesso operacional não comprova precisão factual.

A, B e T serão metas concretas justificadas por experiência desejada e viabilidade observada. Não basta copiar o pior valor medido. A amostra curta calibra propostas; não prova conformidade em 30 dias.

### Alertas: exatamente três (parâmetros provisórios até as medições)

| Alerta | Limite e janela propostos | Quem recebe | Ação | Justificativa |
|---|---|---|---|---|
| Falhas | insucesso > E% em 5 min, mínimo N tarefas | responsável backend/agente | abrir traces, identificar dependência e avaliar mitigação/reversão | detecta falha percebida pelo usuário; mínimo evita oscilação |
| Latência | proporção de sucessos acima de T segundos > L% em 10 min, mínimo Nl sucessos | responsável backend/agente | comparar etapas, recursos e alterações recentes | detecta degradação mesmo sem erros |
| Consumo | média de tokens por tarefa > K vezes referência comparável em 15 min, mínimo Nc tarefas | responsável IA/orçamento | investigar chamadas, retries, contexto e retornos | detecta aumento de consumo mesmo em modelo gratuito |

Referência do terceiro alerta deve considerar modelo e composição dos cenários. Se a segmentação não existir no sistema real, declarar limitação e usar baseline operacional validado. Não usar IDs de cenário sem limite como labels em produção. Ausência de tráfego não é sucesso nem taxa zero calculada artificialmente.

Condição obrigatória para concluir E9: preencher E, N, L, Nl, K e Nc, mínimos de volume e justificativas, com base em medições (nenhum valor é definido antes delas). Cada valor deve incluir comportamento normal, impacto esperado, margem e limitação de baixo volume. Papéis podem pertencer à mesma pessoa no case. Basta descrever; não configurar alertas.

## 14. Matriz de rastreabilidade do case

| Requisito | Etapas | Evidência de conclusão |
|---|---|---|
| Agente real e tool calling | E4 | execução real com chamada e resultado da ferramenta |
| Busca com banco | E2–E3 | migrações, seed e teste de consulta |
| Autorização separada | E2–E3 | modelo OpenFGA, relações e testes |
| 1. Medidas e justificativas | E0/E5, seção 5 | catálogo implementado e documentado |
| 2. Traces/métricas/logs | E1/E5 | trace completo e sinais correlacionados |
| 3. Dados guardados | E5, seção 7 | política, retenção e testes de vazamento |
| 4. Dois níveis de carga | E6 | script, manifestos e resultados reais |
| 5. Explicar demora/custo | E7 | tabelas com origem e traces selecionados |
| 6. Melhorar e comparar | E8 | hipótese, mudança e comparação |
| 7. SLOs/três alertas | E9 | metas numéricas, dono, ação e justificativa |
| Domínio do código | revisão entre E9 e E10 | explicação por Renan, lacunas corrigidas e verificação registrada |
| Código e README, até 15 min | E1/E10 | imagem compartilhada, build offline e execução limpa cronometrada |
| Relatório de uma página | E10 | PDF ou Markdown conciso com todos os itens |
| Conversa de 30 min, demo inicial de 10 min | E10 | roteiro e ensaio |
| Uso de IA e tempo | todas | WORKLOG e síntese no relatório |

## 15. Entregáveis finais e demonstração

### README

Pré-requisitos e recursos; comando de inicialização; chave e modelo; arquivos de configuração; healthchecks; seed; exemplo de pergunta; acesso ao Grafana; comandos de testes/piloto/carga/análise; como reproduzir antes/depois; limitações; limpeza de volumes explicitamente destrutiva e separada do start.

### Relatório de uma página

Reservar espaço para: o que foi construído; medidas e justificativas; tabela principal; melhoria antes/depois e regressões; SLOs e três alertas compactos; próximos passos; linguagem adicional e justificativa, se houver; como IA foi usada; horas reais. Referenciar evidências auxiliares sem transformar o relatório em um documento longo. Este plano não substitui o relatório final.

### Roteiro de dez minutos

| Tempo | Demonstração |
|---|---|
| 0–2 min | arquitetura, dados e pergunta real |
| 2–5 min | trace completo, busca e permissões; logs correlacionados |
| 5–7 min | tabela de carga, caso lento/caro e falha |
| 7–9 min | melhoria antes/depois e efeitos negativos |
| 9–10 min | SLOs, alertas, privacidade e limitações |

Guardar comprovantes de gastos com modelos para o reembolso previsto no enunciado (até R$ 70), sem colocá-los em repositório público. O agendamento e a entrega ao contato da Atlas dependem de ação explícita de Renan.

### Definição final de pronto

- [ ] Os três componentes reais funcionam e são explicáveis.
- [ ] Dados e permissões conferem com o modelo definido.
- [ ] Os três sinais existem e o trace cobre cada operação requerida.
- [ ] Política de dados e retenção foram testadas e documentadas.
- [ ] Cargas 1 e 5 foram executadas com quantidade e orçamento justificados.
- [ ] Números têm fonte e método reproduzíveis; ausências e limitações aparecem.
- [ ] Uma melhoria foi escolhida pelos dados e comparada nas mesmas condições, com microbenchmark separado e validação principal ponta a ponta.
- [ ] Mistral Small 4 validado no piloto nos cinco cenários; endpoint confirmado; modelo/endpoint/parâmetros congelados e orçamento documentado.
- [ ] Renan concluiu a revisão de domínio sem respostas da IA.
- [ ] Build único do workspace funciona sem banco ativo e imagem compartilhada atende os serviços.
- [ ] SLOs e três alertas têm valores concretos e justificativas.
- [ ] README foi validado em instalação limpa e tempo registrado.
- [ ] Relatório de uma página e demonstração estão prontos.
- [ ] Tempo real, uso de IA e eventuais outras linguagens foram declarados.
- [ ] Não há resultados inventados, segredos, dados pessoais reais ou dependência oculta de ambiente.

## 16. Prompt de início para a IA

> Leia o enunciado original do case Atlas e este plano integralmente. Implemente o sistema em etapas E0–E10, preservando a stack, o Mistral Small 4 escolhido e validado no piloto, o modelo de dados e as regras de autorização definidos. Feche endpoint e orçamento na E0; use checks sequenciais na linha de base, temperatura 0 e seed fixa quando suportada. Implemente imagem compartilhada com build único e independente de banco. Proteja E6–E8, trate recursos/volume/exemplares como opcionais, execute o microbenchmark complementar e reserve a revisão de domínio antes da E10. Comece inspecionando o repositório e o ambiente; registre decisões pendentes e avance no trabalho que não depende delas. Priorize funcionamento real, telemetria verificável e código que eu consiga explicar. Não antecipe a melhoria antes da linha de base. Não invente resultados nem trate mocks como experimento real. Mantenha checklist, README, evidências e registro de tempo/uso de IA atualizados. Ao concluir cada etapa, informe o que mudou, como foi testado, quais evidências existem e o que falta. Consulte documentação oficial para fechar versões e integrações. Solicite somente informações indispensáveis que não estejam no material; nunca peça ou imprima segredos em texto aberto.


## 17. Histórico da revisão 1.1

Mantida a estrutura de 16 seções funcionais, sete tópicos e etapas E0–E10. Incorporados: modelo Mistral escolhido e orçamento obrigatório na E0; checks sequenciais explícitos; temperatura/seed fixos e microbenchmark sem modelo; opcionais subordinados às medições e melhoria; revisão de domínio antes da entrega; imagem compartilhada e SQLx sem banco no build. HMAC, retenção, distribuição dos dados, cenários e desenho dos SLOs/alertas permanecem. A revisão não representa implementação, compra de créditos, piloto executado ou resultado comprovado.

Revisão 1.2 (27/11/2026), documental, após apontamentos: amostra de 25 por carga justificada e descrita, com n, mediana, p95 descritivo, máximo e falhas; cursor opaco com estado no servidor, expiração e vínculo a usuário e filtros; separação de traces de tarefa e de infraestrutura por `ops.category`; alertas provisórios com condição de conclusão no E9; orçamento com estimativa ilustrativa separada do limite superior e cálculo observado por histórico; cache sem dupla contagem; timeouts de 120 s no servidor e 150 s no cliente; rede Compose interna; fonte do PDF verificada. Nenhuma funcionalidade foi implementada; piloto, créditos e medições não foram executados.

Revisão 1.3 (27/11/2026), documental, após decisões de Renan: modelo passa a decisão pendente, com piloto de até cinco candidatos de fornecedores diferentes e critérios definidos antes dos resultados, incluindo estabilidade do endpoint; nome do PDF corrigido e sufixo “(1)” removido do arquivo do plano; cursor da busca sem estado no servidor (posição, fingerprint, expiração e HMAC vinculado ao usuário), substituindo o token de uso único da 1.2, que quebrava retentativas; o cursor guarda posição, não ID de candidato, para não expor IDs negados. Nenhuma chamada paga, piloto ou implementação.

Revisão 1.4 (27/11/2026), documental, após correção de Renan: o modelo volta a ser considerado escolhido e aprovado (Mistral Small 4, `mistralai/mistral-small-2603`). Ficam pendentes a validação operacional no piloto e a confirmação do endpoint. Removidas a comparação obrigatória de até cinco candidatos e a afirmação de que nenhum modelo fora escolhido. Qwen3.8 Flash fica como alternativa só diante de problemas recorrentes comprovados. Um dado pontual de uptime não reabre a escolha. Esta revisão substitui a decisão de modelo da 1.3; o restante da 1.3 permanece.

Revisão 1.5 (27/11/2026), documental: cursor sem expiração, por decisão de Renan, já que é sem estado e contém só posição e fingerprint; a posição substitui o ID do último candidato examinado; os testes de cursor deixam de incluir expiração.

Revisão 1.6 (27/11/2026), documental: limitação do cursor por posição registrada na seção 4 (a posição é decodificável por quem tem o cursor; o agente mantém o cursor fora do prompt do modelo, a implementar na E3 e na E4). E1 aceita com provas de backend; o plano não muda de escopo.
